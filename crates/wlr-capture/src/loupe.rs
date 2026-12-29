//! The colour picker's loupe: a crosshair, the pixels around the cursor magnified, and
//! the colour under it in hex. Painted over a frozen capture by every tool that picks a
//! colour off the screen — `wlr-peek color` through `overlay::pick_point` and
//! `wlr-draw`'s eyedropper on its own surfaces — so they look and read the same. It
//! samples the captured pixels themselves, so its zoom is exact whatever the backdrop
//! texture's filtering.

use crate::theme::Theme;

/// Half the side of the magnified grid, in source pixels: the loupe shows `2R+1` squared.
const R: isize = 6;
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

impl Still<'_> {
    /// The image pixel under a surface-local point.
    fn pixel_index(&self, at: egui::Pos2) -> (isize, isize) {
        (
            ((at.x / self.surface.x) * self.width as f32).floor() as isize,
            ((at.y / self.surface.y) * self.height as f32).floor() as isize,
        )
    }

    fn sample(&self, ix: isize, iy: isize) -> Option<[u8; 3]> {
        if ix < 0 || iy < 0 || ix >= self.width as isize || iy >= self.height as isize {
            return None;
        }
        let idx = ((iy as usize) * self.width + ix as usize) * 4;
        self.rgba.get(idx..idx + 3).map(|c| [c[0], c[1], c[2]])
    }

    /// The colour the loupe outlines for a surface-local point: the one a click there
    /// picks.
    pub fn color_at(&self, at: egui::Pos2) -> Option<[u8; 3]> {
        let (ix, iy) = self.pixel_index(at);
        self.sample(ix, iy)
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
/// with `hint` under the readout. The frozen backdrop itself is the caller's.
pub fn paint(p: &egui::Painter, t: &Theme, still: Still<'_>, cursor: egui::Pos2, hint: &str) {
    let (w, h) = (still.surface.x, still.surface.y);
    if !((0.0..=w).contains(&cursor.x) && (0.0..=h).contains(&cursor.y)) {
        return;
    }
    let (px, py) = still.pixel_index(cursor);
    let rgb = |c: [u8; 3]| egui::Color32::from_rgb(c[0], c[1], c[2]);

    let line = Theme::with_alpha(t.text, 120);
    p.line_segment(
        [egui::pos2(0.0, cursor.y), egui::pos2(w, cursor.y)],
        egui::Stroke::new(1.0, line),
    );
    p.line_segment(
        [egui::pos2(cursor.x, 0.0), egui::pos2(cursor.x, h)],
        egui::Stroke::new(1.0, line),
    );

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
            let c = still.sample(px + dx, py + dy).map_or(t.thumb, rgb);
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

    let Some(c) = still.sample(px, py) else {
        return;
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
}
