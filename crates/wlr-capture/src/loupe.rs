//! The colour picker's loupe: a crosshair, the pixels around the cursor magnified, and
//! the colour under it in hex. Painted by every tool that picks a colour off the screen
//! — `wlr-peek color` through `overlay::pick_point`, over a frozen capture ([`Still`]),
//! and `wlr-draw`'s eyedropper over the live screen ([`Live`]) — so they look and read
//! the same. It samples the captured pixels themselves, so its zoom is exact whatever
//! the backdrop texture's filtering.

use crate::sampler::Patch;
use crate::theme::Theme;

/// Half the side of the magnified grid, in source pixels: the loupe shows `2R+1` squared.
pub const RADIUS: isize = 6;
const R: isize = RADIUS;
/// Side of one magnified pixel, in logical points.
const Z: f32 = 11.0;
/// Gap between the cursor and the loupe.
const OFFSET: f32 = 20.0;
/// Height kept under the loupe for the readout.
const READOUT: f32 = 26.0;

/// One output's frozen pixels, as captured (RGBA, physical size), seen through a surface
/// of logical size `surface`.
#[derive(Clone, Copy)]
pub struct Still<'a> {
    /// Pixels, row-major RGBA.
    pub rgba: &'a [u8],
    /// Image width in pixels.
    pub width: usize,
    /// Image height in pixels.
    pub height: usize,
    /// Logical size of the surface the image fills.
    pub surface: egui::Vec2,
}

/// The pixels a loupe magnifies, seen through a surface.
pub trait Pixels {
    /// Logical size of the surface the image fills.
    fn surface(&self) -> egui::Vec2;
    /// Size of the whole image, in pixels.
    fn image(&self) -> (usize, usize);
    /// The image pixel the loupe centres on for a cursor at surface-local `cursor`.
    fn centre(&self, cursor: egui::Pos2) -> (isize, isize);
    /// The colour of image pixel (`ix`, `iy`), if known.
    fn sample(&self, ix: isize, iy: isize) -> Option<[u8; 3]>;

    /// The colour the loupe outlines for a cursor at `cursor`: the one a click there
    /// picks.
    fn color_at(&self, cursor: egui::Pos2) -> Option<[u8; 3]> {
        let (ix, iy) = self.centre(cursor);
        self.sample(ix, iy)
    }
}

/// The image pixel under surface-local `at`, for an image of `image` pixels filling a
/// surface of logical size `surface`.
fn pixel_index(at: egui::Pos2, surface: egui::Vec2, (w, h): (usize, usize)) -> (isize, isize) {
    (
        ((at.x / surface.x) * w as f32).floor() as isize,
        ((at.y / surface.y) * h as f32).floor() as isize,
    )
}

impl Pixels for Still<'_> {
    fn surface(&self) -> egui::Vec2 {
        self.surface
    }

    fn image(&self) -> (usize, usize) {
        (self.width, self.height)
    }

    fn centre(&self, cursor: egui::Pos2) -> (isize, isize) {
        pixel_index(cursor, self.surface, (self.width, self.height))
    }

    fn sample(&self, ix: isize, iy: isize) -> Option<[u8; 3]> {
        if ix < 0 || iy < 0 || ix >= self.width as isize || iy >= self.height as isize {
            return None;
        }
        let idx = ((iy as usize) * self.width + ix as usize) * 4;
        self.rgba.get(idx..idx + 3).map(|c| [c[0], c[1], c[2]])
    }
}

/// The live screen around the cursor, as a [`crate::sampler::Sampler`] last read it.
///
/// The capture shows our own surface too, so the loupe must never be drawn where it
/// reads: it keeps clear of the cursor, and its crosshair leaves a gap there. A fast
/// move can still bring the point onto where the loupe was a frame ago, which the
/// capture may not have caught up with: pixels under `masked` are left out.
#[derive(Clone, Copy)]
pub struct Live<'a> {
    /// The pixels around the point last aimed at.
    pub patch: &'a Patch,
    /// Logical size of the surface the image fills.
    pub surface: egui::Vec2,
    /// Surface-local rectangles the loupe was lately drawn in.
    pub masked: &'a [egui::Rect],
}

impl Pixels for Live<'_> {
    fn surface(&self) -> egui::Vec2 {
        self.surface
    }

    fn image(&self) -> (usize, usize) {
        self.patch.image
    }

    /// The patch's own centre: it is what the loupe shows until the next one comes.
    fn centre(&self, _cursor: egui::Pos2) -> (isize, isize) {
        self.patch.centre
    }

    fn sample(&self, ix: isize, iy: isize) -> Option<[u8; 3]> {
        let (w, h) = self.patch.image;
        let at = egui::pos2(
            (ix as f32 + 0.5) * self.surface.x / w as f32,
            (iy as f32 + 0.5) * self.surface.y / h as f32,
        );
        if self.masked.iter().any(|r| r.contains(at)) {
            return None;
        }
        self.patch.get(ix, iy)
    }
}

/// How a picked colour is written out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorFormat {
    /// `#RRGGBB`
    Hex,
    /// `rgb(R, G, B)`
    Rgb,
    /// `R G B`
    Plain,
}

impl ColorFormat {
    /// `[r, g, b]` in this format.
    pub fn format(self, [r, g, b]: [u8; 3]) -> String {
        match self {
            ColorFormat::Hex => format!("#{r:02X}{g:02X}{b:02X}"),
            ColorFormat::Rgb => format!("rgb({r}, {g}, {b})"),
            ColorFormat::Plain => format!("{r} {g} {b}"),
        }
    }
}

/// Paint the crosshair, the loupe and the readout for a cursor at `cursor` (surface-local),
/// with `hint` under the readout. Any backdrop is the caller's. Returns the rectangle
/// the loupe and its labels cover, `None` when the cursor is off the surface.
pub fn paint(
    p: &egui::Painter,
    t: &Theme,
    pixels: &impl Pixels,
    cursor: egui::Pos2,
    hint: &str,
) -> Option<egui::Rect> {
    let surface = pixels.surface();
    let (w, h) = (surface.x, surface.y);
    if !((0.0..=w).contains(&cursor.x) && (0.0..=h).contains(&cursor.y)) {
        return None;
    }
    let (px, py) = pixels.centre(cursor);
    let rgb = |c: [u8; 3]| egui::Color32::from_rgb(c[0], c[1], c[2]);

    // The crosshair stops short of the pixels the loupe reads, so a live capture never
    // sees it there.
    let (iw, ih) = pixels.image();
    let gap = egui::vec2(
        (R as f32 + 1.5) * w / iw.max(1) as f32,
        (R as f32 + 1.5) * h / ih.max(1) as f32,
    );
    let stroke = egui::Stroke::new(1.0, Theme::with_alpha(t.text, 120));
    for [a, b] in [
        [
            egui::pos2(0.0, cursor.y),
            egui::pos2(cursor.x - gap.x, cursor.y),
        ],
        [
            egui::pos2(cursor.x + gap.x, cursor.y),
            egui::pos2(w, cursor.y),
        ],
        [
            egui::pos2(cursor.x, 0.0),
            egui::pos2(cursor.x, cursor.y - gap.y),
        ],
        [
            egui::pos2(cursor.x, cursor.y + gap.y),
            egui::pos2(cursor.x, h),
        ],
    ] {
        p.line_segment([a, b], stroke);
    }

    // Offset from the cursor, flipped to stay on-screen.
    let side = (2 * R + 1) as f32 * Z;
    let mut origin = cursor + egui::vec2(OFFSET, OFFSET);
    if origin.x + side > w {
        origin.x = cursor.x - OFFSET - side;
    }
    if origin.y + side + READOUT > h {
        origin.y = cursor.y - OFFSET - side - READOUT;
    }
    origin.x = origin.x.clamp(2.0, (w - side).max(2.0));
    origin.y = origin.y.clamp(2.0, (h - side - READOUT).max(2.0));

    let frame = egui::Rect::from_min_size(origin, egui::vec2(side, side));
    p.rect_filled(
        frame.expand(3.0),
        t.radius(4.0),
        Theme::with_alpha(t.card, 220),
    );
    for dy in -R..=R {
        for dx in -R..=R {
            let c = pixels.sample(px + dx, py + dy).map_or(t.thumb, rgb);
            let cell = egui::Rect::from_min_size(
                origin + egui::vec2((dx + R) as f32 * Z, (dy + R) as f32 * Z),
                egui::vec2(Z, Z),
            );
            p.rect_filled(cell, 0.0, c);
        }
    }
    let centre = egui::Rect::from_min_size(
        origin + egui::vec2(R as f32 * Z, R as f32 * Z),
        egui::vec2(Z, Z),
    );
    p.rect_stroke(
        centre,
        0.0,
        egui::Stroke::new(1.5, t.accent),
        egui::StrokeKind::Outside,
    );

    let covered = frame.expand(3.0);
    let Some(c) = pixels.sample(px, py) else {
        return Some(covered);
    };
    let at = egui::pos2(origin.x, origin.y + side + 4.0);
    let galley = p.layout_no_wrap(
        ColorFormat::Hex.format(c),
        egui::FontId::monospace(t.text_size(15.0)),
        t.text,
    );
    let bg = egui::Rect::from_min_size(
        at - egui::vec2(4.0, 2.0),
        galley.size() + egui::vec2(30.0, 6.0),
    );
    p.rect_filled(bg, t.radius(4.0), Theme::with_alpha(t.card, 220));
    let swatch = egui::Rect::from_min_size(
        egui::pos2(bg.max.x - 20.0, bg.min.y + 3.0),
        egui::vec2(14.0, bg.height() - 6.0),
    );
    p.rect_filled(swatch, t.radius(2.0), rgb(c));
    p.galley(at, galley, t.text);

    let hint_colour = Theme::with_alpha(t.text, 200);
    let hint = p.layout_no_wrap(
        hint.to_owned(),
        egui::FontId::proportional(t.text_size(12.0)),
        hint_colour,
    );
    let hat = egui::pos2(bg.min.x + 2.0, bg.max.y + 4.0);
    let hbg = egui::Rect::from_min_size(
        hat - egui::vec2(4.0, 2.0),
        hint.size() + egui::vec2(8.0, 4.0),
    );
    p.rect_filled(hbg, t.radius(4.0), Theme::with_alpha(t.card, 200));
    p.galley(hat, hint, hint_colour);
    Some(covered.union(bg).union(hbg))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(ColorFormat::Hex.format([0x4d, 0x9a, 0xff]), "#4D9AFF");
        assert_eq!(ColorFormat::Rgb.format([77, 154, 255]), "rgb(77, 154, 255)");
        assert_eq!(ColorFormat::Plain.format([0, 128, 255]), "0 128 255");
    }

    #[test]
    fn color_at_maps_logical_points_to_physical_pixels() {
        // A 2×1 logical surface over a 4×2 image (scale 2): the right half is blue.
        let mut rgba = vec![0u8; 4 * 2 * 4];
        for y in 0..2 {
            for x in 2..4 {
                let i = (y * 4 + x) * 4;
                rgba[i..i + 4].copy_from_slice(&[0, 0, 255, 255]);
            }
        }
        let still = Still {
            rgba: &rgba,
            width: 4,
            height: 2,
            surface: egui::vec2(2.0, 1.0),
        };
        assert_eq!(still.color_at(egui::pos2(0.4, 0.5)), Some([0, 0, 0]));
        assert_eq!(still.color_at(egui::pos2(1.6, 0.5)), Some([0, 0, 255]));
        assert_eq!(still.color_at(egui::pos2(2.5, 0.5)), None);
    }

    /// A 3×3 patch centred on pixel (10, 20) of a 100×50 image, each pixel `[dx, dy, 0]`.
    fn patch() -> Patch {
        Patch {
            centre: (10, 20),
            radius: 1,
            image: (100, 50),
            rgb: (0..3)
                .flat_map(|dy| (0..3).map(move |dx| Some([dx, dy, 0])))
                .collect(),
        }
    }

    #[test]
    fn live_centres_on_its_patch_wherever_the_cursor_is() {
        let patch = patch();
        let live = Live {
            patch: &patch,
            surface: egui::vec2(50.0, 25.0),
            masked: &[],
        };
        assert_eq!(live.centre(egui::pos2(40.0, 3.0)), (10, 20));
        assert_eq!(live.color_at(egui::pos2(40.0, 3.0)), Some([1, 1, 0]));
        assert_eq!(live.sample(9, 19), Some([0, 0, 0]));
        assert_eq!(live.sample(12, 20), None);
    }

    #[test]
    fn live_leaves_out_pixels_under_a_masked_rectangle() {
        let patch = patch();
        // Pixel (11, 20) spans logical x 5.5..6.0 at scale 2: mask only that column.
        let masked = [egui::Rect::from_min_max(
            egui::pos2(5.6, 0.0),
            egui::pos2(6.0, 25.0),
        )];
        let live = Live {
            patch: &patch,
            surface: egui::vec2(50.0, 25.0),
            masked: &masked,
        };
        assert_eq!(live.sample(11, 20), None);
        assert_eq!(live.sample(10, 20), Some([1, 1, 0]));
    }
}
