//! The menu-bar icon's pictures, drawn in code: Ovra's mark (the app icon
//! in one colour: a rounded square with the ring cut out) and, while
//! something goes on, a coloured dot at its corner, the same dots the window
//! uses (warm: needs you; green: ready to review; a blue ring: working).
//! Without a dot the mark is a template image macOS tints itself; with one,
//! it is drawn for the menu bar's light or dark look.

/// What the dot at the mark's corner says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Dot {
    Needs,
    Review,
    Working,
}

/// Pixels per unit: the mark is drawn on an 18-unit-high grid, as 18 points
/// at 2x, the menu bar's height.
const SCALE: f32 = 2.0;
/// Width with room for the dot, in units.
const WIDE: f32 = 21.0;
const HIGH: f32 = 18.0;
/// The dot's centre, the gap cut around it and its own size, in units.
const DOT: (f32, f32) = (15.6, 13.6);
const DOT_GAP: f32 = 4.4;
const DOT_R: f32 = 3.2;
/// The working dot is a ring: its middle radius and line width.
const RING_R: f32 = 2.8;
const RING_W: f32 = 1.5;

/// An RGBA picture.
pub(crate) struct Picture {
    pub(crate) rgba: Vec<u8>,
    pub(crate) width: u32,
    pub(crate) height: u32,
}

/// How much of a pixel a shape covers from its signed distance (negative
/// inside), in pixels: a one-pixel soft edge.
fn cover(distance_px: f32) -> f32 {
    (0.5 - distance_px).clamp(0.0, 1.0)
}

fn circle(x: f32, y: f32, (cx, cy): (f32, f32), r: f32) -> f32 {
    ((x - cx).hypot(y - cy) - r) * SCALE
}

/// The rounded square from (1.5, 1.5) to (16.5, 16.5), corner radius 3.5.
fn square(x: f32, y: f32) -> f32 {
    let (half, r) = (7.5, 3.5);
    let qx = (x - 9.0).abs() - half + r;
    let qy = (y - 9.0).abs() - half + r;
    let outside = qx.max(0.0).hypot(qy.max(0.0));
    (outside + qx.max(qy).min(0.0) - r) * SCALE
}

/// How much of the mark covers the point: the square less the ring.
fn mark(x: f32, y: f32) -> f32 {
    let ring = cover(circle(x, y, (9.0, 9.0), 4.4)) * (1.0 - cover(circle(x, y, (9.0, 9.0), 2.1)));
    cover(square(x, y)) * (1.0 - ring)
}

/// The dot's colours for a light and a dark menu bar.
fn colour(dot: Dot, dark: bool) -> [f32; 3] {
    let rgb: [u8; 3] = match (dot, dark) {
        (Dot::Needs, false) => [0xc9, 0x86, 0x2c],
        (Dot::Needs, true) => [0xe0, 0xa8, 0x5a],
        (Dot::Review, false) => [0x3f, 0x9a, 0x57],
        (Dot::Review, true) => [0x7f, 0xbf, 0x8f],
        (Dot::Working, false) => [0x3d, 0x78, 0xd0],
        (Dot::Working, true) => [0x8f, 0xb3, 0xe8],
    };
    rgb.map(f32::from)
}

/// How much of the dot covers the point.
fn dot_cover(dot: Dot, x: f32, y: f32) -> f32 {
    if dot == Dot::Working {
        let d = (x - DOT.0).hypot(y - DOT.1) - RING_R;
        cover((d.abs() - RING_W / 2.0) * SCALE)
    } else {
        cover(circle(x, y, DOT, DOT_R))
    }
}

/// The menu-bar picture: the mark alone (black, for a template image), or
/// the mark in the menu bar's text colour with `dot` at its corner.
pub(crate) fn menu_bar(dot: Option<Dot>, dark: bool) -> Picture {
    let (wide, ink) = match (dot, dark) {
        (None, _) => (HIGH, [0.0; 3]),
        (Some(_), false) => (WIDE, [0.0; 3]),
        (Some(_), true) => (WIDE, [255.0; 3]),
    };
    // The template's own alpha is its tint; a drawn one copies macOS's 85% black.
    let ink_alpha = if dot.is_some() && !dark { 0.85 } else { 1.0 };
    draw(wide, HIGH, |x, y| {
        let mut out = [ink[0], ink[1], ink[2], mark(x, y) * ink_alpha];
        if let Some(dot) = dot {
            out[3] *= 1.0 - cover(circle(x, y, DOT, DOT_GAP));
            let c = dot_cover(dot, x, y);
            if c > 0.0 {
                let [r, g, b] = colour(dot, dark);
                out = blend(out, [r, g, b, c]);
            }
        }
        out
    })
}

/// A menu row's dot, on a 16-unit square.
pub(crate) fn row_dot(dot: Dot, dark: bool) -> Picture {
    let [r, g, b] = colour(dot, dark);
    draw(16.0, 16.0, |x, y| {
        let c = if dot == Dot::Working {
            let d = (x - 8.0).hypot(y - 8.0) - 3.4;
            cover((d.abs() - 0.8) * SCALE)
        } else {
            cover(circle(x, y, (8.0, 8.0), 4.0))
        };
        [r, g, b, c]
    })
}

/// `top` over `under`, both with alpha 0..1 in the last place.
fn blend(u: [f32; 4], t: [f32; 4]) -> [f32; 4] {
    let a = t[3] + u[3] * (1.0 - t[3]);
    if a <= 0.0 {
        return [0.0; 4];
    }
    let mix = |i: usize| (t[i] * t[3] + u[i] * u[3] * (1.0 - t[3])) / a;
    [mix(0), mix(1), mix(2), a]
}

/// Samples `at` at each pixel's centre; colours 0..255, alpha 0..1.
fn draw(wide: f32, high: f32, at: impl Fn(f32, f32) -> [f32; 4]) -> Picture {
    let (width, height) = ((wide * SCALE) as u32, (high * SCALE) as u32);
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for py in 0..height {
        for px in 0..width {
            let p = at((px as f32 + 0.5) / SCALE, (py as f32 + 0.5) / SCALE);
            let alpha = p[3].clamp(0.0, 1.0);
            rgba.extend([p[0], p[1], p[2]].map(|c| c.round().clamp(0.0, 255.0) as u8));
            rgba.push((alpha * 255.0).round() as u8);
        }
    }
    Picture {
        rgba,
        width,
        height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(p: &Picture, x: f32, y: f32) -> [u8; 4] {
        let (px, py) = ((x * SCALE) as u32, (y * SCALE) as u32);
        let at = ((py * p.width + px) * 4) as usize;
        [p.rgba[at], p.rgba[at + 1], p.rgba[at + 2], p.rgba[at + 3]]
    }

    #[test]
    fn the_mark_is_a_square_with_the_ring_cut_out() {
        let p = menu_bar(None, true);
        assert_eq!((p.width, p.height), (36, 36));
        // The square's body, the ring cut out of it, the centre left in, the corner outside.
        assert_eq!(pixel(&p, 3.0, 9.0), [0, 0, 0, 255]);
        assert_eq!(pixel(&p, 9.0, 5.8)[3], 0);
        assert_eq!(pixel(&p, 9.0, 9.0)[3], 255);
        assert_eq!(pixel(&p, 1.0, 1.0)[3], 0);
    }

    #[test]
    fn the_dot_has_its_colour_and_a_gap_around_it() {
        for (dot, dark, rgb) in [
            (Dot::Needs, true, [0xe0, 0xa8, 0x5a]),
            (Dot::Review, false, [0x3f, 0x9a, 0x57]),
        ] {
            let p = menu_bar(Some(dot), dark);
            assert_eq!((p.width, p.height), (42, 36));
            let [r, g, b, a] = pixel(&p, DOT.0, DOT.1);
            assert_eq!(([r, g, b], a), (rgb, 255));
            // Between the dot and the mark: nothing.
            assert_eq!(pixel(&p, DOT.0 - 3.9, DOT.1)[3], 0);
        }
        // The mark in the menu bar's text colour.
        assert_eq!(
            pixel(&menu_bar(Some(Dot::Needs), true), 3.0, 9.0),
            [255, 255, 255, 255]
        );
        assert_eq!(pixel(&menu_bar(Some(Dot::Needs), false), 3.0, 9.0)[3], 217);
    }

    #[test]
    fn working_is_a_ring_not_a_dot() {
        let p = menu_bar(Some(Dot::Working), false);
        assert_eq!(pixel(&p, DOT.0, DOT.1)[3], 0);
        assert_eq!(pixel(&p, DOT.0 + RING_R, DOT.1)[3], 255);
        let row = row_dot(Dot::Working, true);
        assert_eq!(pixel(&row, 8.0, 8.0)[3], 0);
        assert_eq!(
            pixel(&row_dot(Dot::Needs, true), 8.0, 8.0),
            [0xe0, 0xa8, 0x5a, 255]
        );
    }
}
