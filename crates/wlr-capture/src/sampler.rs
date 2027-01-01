//! A live view of the pixels around a point of one output, for a colour picker whose
//! loupe follows the screen as it changes.
//!
//! A [`Sampler`] streams the output on its own thread and, on every new frame and
//! every time it is [aimed](Sampler::aim) somewhere else, hands on the small square
//! of pixels around that point as a [`Patch`]. On the GPU path the frame stays a
//! dma-buf and only the square is read back; without it (no GPU, or an import that
//! fails) the stream falls back to shm frames. The capture never includes the cursor.

use crate::error::Result;
use crate::gl::GpuReadback;
use crate::stream::{Source, Stream};
use crate::wl::{Client, Frame};
use std::io::{Read, Write};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

/// Longest wait for a frame: the thread is woken early by a frame, a new aim or a stop.
const ROUND: Duration = Duration::from_secs(1);
/// How long the output may take to appear before the sampler gives up.
const GRACE: Duration = Duration::from_secs(2);

/// The square of pixels around an image point, as last captured.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Patch {
    /// The image pixel at the centre of the square.
    pub centre: (isize, isize),
    /// Half the side of the square: it holds `2 * radius + 1` pixels a side.
    pub radius: isize,
    /// Size of the captured image, in pixels.
    pub image: (usize, usize),
    /// The pixels, row-major; `None` where the square leaves the image.
    pub rgb: Vec<Option<[u8; 3]>>,
}

impl Patch {
    /// The pixel at image point (`ix`, `iy`), if the square holds it.
    pub fn get(&self, ix: isize, iy: isize) -> Option<[u8; 3]> {
        let side = 2 * self.radius + 1;
        let (dx, dy) = (
            ix - self.centre.0 + self.radius,
            iy - self.centre.1 + self.radius,
        );
        if !(0..side).contains(&dx) || !(0..side).contains(&dy) {
            return None;
        }
        self.rgb[(dy * side + dx) as usize]
    }

    /// Cut the square around `centre` out of a `width`×`height` image. `read` returns
    /// the RGBA rows of the in-image rectangle it is given as `(x, y, w, h)`.
    fn cut(
        centre: (isize, isize),
        radius: isize,
        (width, height): (usize, usize),
        read: impl FnOnce(u32, u32, u32, u32) -> Result<Vec<u8>>,
    ) -> Result<Patch> {
        let side = 2 * radius + 1;
        let mut rgb = vec![None; (side * side) as usize];
        let x0 = (centre.0 - radius).max(0);
        let y0 = (centre.1 - radius).max(0);
        let x1 = (centre.0 + radius + 1).min(width as isize);
        let y1 = (centre.1 + radius + 1).min(height as isize);
        if x0 < x1 && y0 < y1 {
            let (w, h) = ((x1 - x0) as usize, (y1 - y0) as usize);
            let rgba = read(x0 as u32, y0 as u32, w as u32, h as u32)?;
            for row in 0..h {
                for col in 0..w {
                    let i = (row * w + col) * 4;
                    let (dx, dy) = (
                        x0 + col as isize - centre.0 + radius,
                        y0 + row as isize - centre.1 + radius,
                    );
                    rgb[(dy * side + dx) as usize] = Some([rgba[i], rgba[i + 1], rgba[i + 2]]);
                }
            }
        }
        Ok(Patch {
            centre,
            radius,
            image: (width, height),
            rgb,
        })
    }
}

/// What a [`Sampler`] reports.
#[derive(Debug)]
pub enum Event {
    /// The square around the aimed point, from the latest frame.
    Patch(Patch),
    /// The sampler stopped for good: the output went away or could not be captured.
    Ended,
}

/// State the owner and the sampling thread share.
struct Shared {
    /// Where to sample, as a fraction of the output's width and height.
    aim: Mutex<Option<(f32, f32)>>,
    stop: AtomicBool,
}

/// Samples one output around a point, live, until dropped.
pub struct Sampler {
    shared: Arc<Shared>,
    /// Written to wake the thread; the thread's Wayland waits poll the other end.
    poke: UnixStream,
    thread: Option<JoinHandle<()>>,
}

impl Sampler {
    /// Start sampling the output named `output`, in squares of `2 * radius + 1` pixels.
    /// `sink` receives every [`Event`] on the sampling thread, and stops it by
    /// returning `false`.
    pub fn start(
        output: String,
        radius: isize,
        sink: impl FnMut(Event) -> bool + Send + 'static,
    ) -> std::io::Result<Sampler> {
        let (poke, wake) = UnixStream::pair()?;
        wake.set_nonblocking(true)?;
        let shared = Arc::new(Shared {
            aim: Mutex::new(None),
            stop: AtomicBool::new(false),
        });
        let thread = {
            let shared = shared.clone();
            std::thread::Builder::new()
                .name("wlr-sampler".into())
                .spawn(move || run(&output, radius, &shared, &wake, sink))?
        };
        Ok(Sampler {
            shared,
            poke,
            thread: Some(thread),
        })
    }

    /// Sample around the point at fractions `fx`, `fy` of the output's width and
    /// height (the same point whatever the output's scale).
    pub fn aim(&self, fx: f32, fy: f32) {
        let mut aim = self.shared.aim.lock().unwrap_or_else(|e| e.into_inner());
        if *aim != Some((fx, fy)) {
            *aim = Some((fx, fy));
            drop(aim);
            self.wake();
        }
    }

    fn wake(&self) {
        let _ = (&self.poke).write(&[1]);
    }
}

impl Drop for Sampler {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        self.wake();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// The image point a fractional aim falls on.
fn centre_of((fx, fy): (f32, f32), (w, h): (usize, usize)) -> (isize, isize) {
    (
        (fx * w as f32).floor() as isize,
        (fy * h as f32).floor() as isize,
    )
}

/// The sampling thread: stream, then cut a patch whenever the frame or the aim changes.
/// A dma-buf that cannot be read back restarts the stream on shm.
fn run(
    output: &str,
    radius: isize,
    shared: &Shared,
    wake: &UnixStream,
    mut sink: impl FnMut(Event) -> bool,
) {
    let mut gpu = true;
    loop {
        match stream(output, radius, shared, wake, &mut sink, gpu) {
            Outcome::Stopped => return,
            Outcome::Ended => {
                sink(Event::Ended);
                return;
            }
            Outcome::GpuFailed if gpu => gpu = false,
            Outcome::GpuFailed => {
                sink(Event::Ended);
                return;
            }
        }
    }
}

enum Outcome {
    /// The owner stopped the sampler.
    Stopped,
    /// The output is gone or cannot be captured.
    Ended,
    /// A dma-buf frame could not be read back.
    GpuFailed,
}

fn stream(
    output: &str,
    radius: isize,
    shared: &Shared,
    wake: &UnixStream,
    sink: &mut impl FnMut(Event) -> bool,
    gpu: bool,
) -> Outcome {
    let mut client = match Client::connect() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("wlr-capture: sampler: {e:#}");
            return Outcome::Ended;
        }
    };
    if !gpu {
        client.disable_gpu();
    }
    match wake.try_clone() {
        Ok(w) => client.set_interrupt(OwnedFd::from(w)),
        Err(e) => {
            eprintln!("wlr-capture: sampler: {e}");
            return Outcome::Ended;
        }
    }
    let mut stream = Stream::new(Source::Output(output.to_owned()), GRACE);
    let mut readback: Option<GpuReadback> = None;
    let mut latest: Option<Frame> = None;
    // The last patch handed on: an unchanged one is not sent again, or the redraw it
    // causes would be captured as a new frame, and so on for ever.
    let mut sent: Option<Patch> = None;
    loop {
        if shared.stop.load(Ordering::Relaxed) {
            return Outcome::Stopped;
        }
        let step = stream.step_ready(&mut client, ROUND);
        drain(wake);
        if step.end.is_some() {
            return Outcome::Ended;
        }
        let fresh = !step.frames.is_empty();
        if let Some(frame) = step.frames.into_iter().last() {
            latest = Some(frame);
        }
        let Some(frame) = &latest else { continue };
        let Some(aim) = *shared.aim.lock().unwrap_or_else(|e| e.into_inner()) else {
            continue;
        };
        let size = match frame {
            Frame::Shm(img) => (img.width as usize, img.height as usize),
            Frame::Dmabuf(d) => (d.width as usize, d.height as usize),
        };
        let centre = centre_of(aim, size);
        if !fresh && sent.as_ref().is_some_and(|p| p.centre == centre) {
            continue;
        }
        let patch = match frame {
            Frame::Shm(img) => Patch::cut(centre, radius, size, |x, y, w, h| {
                let mut rgba = Vec::with_capacity((w * h * 4) as usize);
                for row in y..y + h {
                    let start = ((row * img.width + x) * 4) as usize;
                    rgba.extend_from_slice(&img.rgba[start..start + (w * 4) as usize]);
                }
                Ok(rgba)
            }),
            Frame::Dmabuf(d) => {
                let rb = match &mut readback {
                    Some(rb) => Ok(rb),
                    None => GpuReadback::new().map(|rb| readback.insert(rb)),
                };
                rb.and_then(|rb| {
                    Patch::cut(centre, radius, size, |x, y, w, h| {
                        rb.readback_region(d, x, y, w, h)
                    })
                })
            }
        };
        match patch {
            Ok(patch) if sent.as_ref() == Some(&patch) => {}
            Ok(patch) => {
                sent = Some(patch.clone());
                if !sink(Event::Patch(patch)) {
                    return Outcome::Stopped;
                }
            }
            Err(e) if matches!(frame, Frame::Dmabuf(_)) => {
                eprintln!(
                    "wlr-capture: sampler: dma-buf readback failed ({e}); falling back to shm"
                );
                return Outcome::GpuFailed;
            }
            Err(e) => {
                eprintln!("wlr-capture: sampler: {e}");
                return Outcome::Ended;
            }
        }
    }
}

/// Empty the wake socket, so the next wait blocks until something new happens.
fn drain(wake: &UnixStream) {
    let mut buf = [0u8; 64];
    while matches!((&*wake).read(&mut buf), Ok(n) if n > 0) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 4×3 image whose pixel (x, y) is `[x, y, 7]`, read as the sampler reads shm.
    fn cut(centre: (isize, isize), radius: isize) -> Patch {
        let (w, h) = (4usize, 3usize);
        Patch::cut(centre, radius, (w, h), |x, y, rw, rh| {
            let mut rgba = Vec::new();
            for yy in y..y + rh {
                for xx in x..x + rw {
                    rgba.extend_from_slice(&[xx as u8, yy as u8, 7, 255]);
                }
            }
            Ok(rgba)
        })
        .unwrap()
    }

    #[test]
    fn patch_holds_the_square_around_its_centre() {
        let p = cut((1, 1), 1);
        assert_eq!(p.get(1, 1), Some([1, 1, 7]));
        assert_eq!(p.get(0, 0), Some([0, 0, 7]));
        assert_eq!(p.get(2, 2), Some([2, 2, 7]));
        assert_eq!(p.get(3, 1), None);
    }

    #[test]
    fn patch_is_empty_past_the_image_edge() {
        let p = cut((3, 0), 1);
        assert_eq!(p.get(3, 0), Some([3, 0, 7]));
        assert_eq!(p.get(4, 0), None);
        assert_eq!(p.get(3, -1), None);
        assert_eq!(p.get(2, 1), Some([2, 1, 7]));
    }

    #[test]
    fn aim_maps_fractions_to_pixels() {
        assert_eq!(centre_of((0.5, 0.5), (3840, 2160)), (1920, 1080));
        assert_eq!(centre_of((0.0, 0.999), (10, 10)), (0, 9));
    }
}
