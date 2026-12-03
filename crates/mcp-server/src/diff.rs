//! `browser_diff`: where a page looks different from a screenshot taken
//! before, as boxes in CSS pixels of the screenshot and the new picture
//! with them outlined.

use std::io::Cursor;

/// Square cells compared at once, in pixels.
const CELL: usize = 16;
/// A channel differs by more than this to count: anti-aliasing and
/// colour noise stay below it.
const NOISE: u8 = 24;
/// At most this many boxes, the largest.
const MAX_AREAS: usize = 20;
/// Larger pictures are refused before decoding: 16 Mpx is 64 MiB as RGBA.
const MAX_PIXELS: u64 = 16 * 1024 * 1024;
/// The outline drawn around each box.
const OUTLINE: [u8; 4] = [229, 72, 77, 255];

/// A decoded picture, RGBA8.
pub(crate) struct Picture {
    pub(crate) width: usize,
    pub(crate) height: usize,
    rgba: Vec<u8>,
}

/// A changed area, in pixels of the pictures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub(crate) struct Area {
    pub(crate) x: usize,
    pub(crate) y: usize,
    pub(crate) width: usize,
    pub(crate) height: usize,
}

/// The width and height a PNG says it has, refused above [`MAX_PIXELS`],
/// read from its header only.
pub(crate) fn size(png: &[u8]) -> Result<(usize, usize), String> {
    let mut decoder = png::Decoder::new(Cursor::new(png));
    let info = decoder
        .read_header_info()
        .map_err(|e| format!("a screenshot: {e}"))?;
    if u64::from(info.width) * u64::from(info.height) > MAX_PIXELS {
        return Err("the screenshot is too large to compare; take it without full_page".to_owned());
    }
    Ok((info.width as usize, info.height as usize))
}

pub(crate) fn decode(png: &[u8]) -> Result<Picture, String> {
    size(png)?;
    let mut decoder = png::Decoder::new(Cursor::new(png));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder
        .read_info()
        .map_err(|e| format!("a screenshot: {e}"))?;
    let size = reader
        .output_buffer_size()
        .ok_or("a screenshot too large to compare")?;
    let mut buf = vec![0; size];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| format!("a screenshot: {e}"))?;
    let (width, height) = (info.width as usize, info.height as usize);
    let channels = match info.color_type {
        png::ColorType::Rgba => 4,
        png::ColorType::Rgb => 3,
        png::ColorType::GrayscaleAlpha => 2,
        png::ColorType::Grayscale => 1,
        png::ColorType::Indexed => return Err("a screenshot in an odd format".to_owned()),
    };
    let mut rgba = Vec::with_capacity(width * height * 4);
    for px in buf[..info.buffer_size()].chunks_exact(channels) {
        rgba.extend_from_slice(&match *px {
            [r, g, b, a] => [r, g, b, a],
            [r, g, b] => [r, g, b, 255],
            [v, a] => [v, v, v, a],
            [v] => [v, v, v, 255],
            _ => [0, 0, 0, 0],
        });
    }
    Ok(Picture {
        width,
        height,
        rgba,
    })
}

/// The boxes where `after` differs from `before` (same size), the largest
/// first, and the share of cells that changed.
pub(crate) fn changed(before: &Picture, after: &Picture) -> (Vec<Area>, f64) {
    assert_eq!(
        (before.width, before.height),
        (after.width, after.height),
        "compare pictures of one size"
    );
    let (cols, rows) = (after.width.div_ceil(CELL), after.height.div_ceil(CELL));
    let mut cells = vec![false; cols * rows];
    for y in 0..after.height {
        let row = y * after.width * 4;
        for x in 0..after.width {
            let at = row + x * 4;
            let (a, b) = (&before.rgba[at..at + 4], &after.rgba[at..at + 4]);
            if a.iter().zip(b).any(|(p, q)| p.abs_diff(*q) > NOISE) {
                cells[(y / CELL) * cols + x / CELL] = true;
            }
        }
    }
    let share = cells.iter().filter(|c| **c).count() as f64 / cells.len().max(1) as f64;
    // Touching changed cells (and those one apart) make one box.
    let mut seen = vec![false; cells.len()];
    let mut areas = Vec::new();
    for start in 0..cells.len() {
        if !cells[start] || seen[start] {
            continue;
        }
        let (mut x0, mut y0, mut x1, mut y1) = (cols, rows, 0, 0);
        let mut stack = vec![start];
        seen[start] = true;
        while let Some(i) = stack.pop() {
            let (cx, cy) = (i % cols, i / cols);
            (x0, y0, x1, y1) = (x0.min(cx), y0.min(cy), x1.max(cx), y1.max(cy));
            for ny in cy.saturating_sub(2)..(cy + 3).min(rows) {
                for nx in cx.saturating_sub(2)..(cx + 3).min(cols) {
                    let j = ny * cols + nx;
                    if cells[j] && !seen[j] {
                        seen[j] = true;
                        stack.push(j);
                    }
                }
            }
        }
        let (x, y) = (x0 * CELL, y0 * CELL);
        areas.push(Area {
            x,
            y,
            width: ((x1 + 1) * CELL).min(after.width) - x,
            height: ((y1 + 1) * CELL).min(after.height) - y,
        });
    }
    areas.sort_by_key(|a| std::cmp::Reverse(a.width * a.height));
    areas.truncate(MAX_AREAS);
    (areas, share)
}

/// `picture` with a 2-pixel outline around each area, as a PNG.
pub(crate) fn outlined(mut picture: Picture, areas: &[Area]) -> Result<Vec<u8>, String> {
    let (w, h) = (picture.width, picture.height);
    let mut paint = |x: usize, y: usize| {
        if x < w && y < h {
            let at = (y * w + x) * 4;
            picture.rgba[at..at + 4].copy_from_slice(&OUTLINE);
        }
    };
    for a in areas {
        let (right, bottom) = (a.x + a.width, a.y + a.height);
        for t in 0..2 {
            for x in a.x..right {
                paint(x, a.y + t);
                paint(x, bottom.saturating_sub(1 + t));
            }
            for y in a.y..bottom {
                paint(a.x + t, y);
                paint(right.saturating_sub(1 + t), y);
            }
        }
    }
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, w as u32, h as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer
        .write_image_data(&picture.rgba)
        .map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(width: usize, height: usize, mark: &[(usize, usize)]) -> Picture {
        let mut rgba = vec![255; width * height * 4];
        for &(x, y) in mark {
            let at = (y * width + x) * 4;
            rgba[at..at + 3].copy_from_slice(&[0, 0, 0]);
        }
        Picture {
            width,
            height,
            rgba,
        }
    }

    #[test]
    fn changed_cells_join_into_boxes_and_noise_does_not_count() {
        let before = picture(100, 60, &[]);
        let after = picture(100, 60, &[(1, 1), (20, 5), (90, 50)]);
        let (areas, share) = changed(&before, &after);
        let boxes: Vec<_> = areas
            .iter()
            .map(|a| (a.x, a.y, a.width, a.height))
            .collect();
        assert_eq!(boxes, [(0, 0, 32, 16), (80, 48, 16, 12)]);
        assert!(share > 0.0 && share < 0.2, "{share}");
        let mut faint = picture(100, 60, &[]);
        faint.rgba[0] = 240;
        assert_eq!(changed(&before, &faint).0, []);
    }

    #[test]
    fn the_outlined_picture_is_a_png_of_the_same_size() {
        let after = picture(40, 30, &[(5, 5)]);
        let area = Area {
            x: 0,
            y: 0,
            width: 16,
            height: 16,
        };
        let png = outlined(after, &[area]).unwrap_or_else(|e| panic!("{e}"));
        let back = decode(&png).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!((back.width, back.height), (40, 30));
        assert_eq!(&back.rgba[..4], &OUTLINE);
    }

    #[test]
    fn a_picture_above_the_pixel_cap_is_refused_from_its_header() {
        let mut header = Vec::new();
        let mut encoder = png::Encoder::new(&mut header, 20_000, 20_000);
        encoder.set_color(png::ColorType::Rgba);
        drop(encoder.write_header().unwrap_or_else(|e| panic!("{e}")));
        let refused = decode(&header).err().unwrap_or_default();
        assert!(refused.contains("too large"), "{refused}");
    }

    #[test]
    fn gray_and_rgb_pictures_decode_to_rgba() {
        for (color, data) in [
            (png::ColorType::Grayscale, vec![7, 9]),
            (png::ColorType::Rgb, vec![1, 2, 3, 4, 5, 6]),
        ] {
            let mut out = Vec::new();
            let mut encoder = png::Encoder::new(&mut out, 2, 1);
            encoder.set_color(color);
            let mut writer = encoder.write_header().unwrap_or_else(|e| panic!("{e}"));
            writer
                .write_image_data(&data)
                .unwrap_or_else(|e| panic!("{e}"));
            drop(writer);
            let back = decode(&out).unwrap_or_else(|e| panic!("{e}"));
            let want: &[u8] = match color {
                png::ColorType::Grayscale => &[7, 7, 7, 255, 9, 9, 9, 255],
                _ => &[1, 2, 3, 255, 4, 5, 6, 255],
            };
            assert_eq!(back.rgba, want);
        }
    }
}
