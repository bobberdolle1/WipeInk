//! Match artwork against achievable surface colors and preview physical brush sweeps.

use std::collections::HashMap;
use std::collections::hash_map::Entry;

use image::{Rgba, RgbaImage};

use super::{Prepared, Swatch, brush_diameter};
use crate::art;

/// One coat of ink over an opaque surface, in captured RGB channel values.
pub fn blend(ink: [u8; 3], background: [u8; 3], opacity: u8) -> [u8; 3] {
    let alpha = u16::from(opacity);
    std::array::from_fn(|i| {
        let sum = u16::from(ink[i]) * alpha + u16::from(background[i]) * (255 - alpha);
        ((sum + 127) / 255) as u8
    })
}

// Median painted / bare RGB at the same skin coordinates, scaled to 255.
// Measured with a 4 px nib and 2 px pitch in the Tattoo Chair. Key by ink,
// not palette index: selection borders and custom palettes can change the grid.
fn chair_transmission(ink: [u8; 3]) -> Option<[u8; 3]> {
    Some(match ink {
        [34, 34, 38] => [88, 77, 89],
        [106, 110, 112] => [134, 123, 120],
        [179, 183, 183] => [198, 192, 190],
        [73, 42, 28] => [110, 70, 65],
        [106, 46, 34] => [140, 87, 78],
        [164, 71, 28] => [192, 124, 112],
        [192, 138, 79] => [212, 165, 133],
        [110, 34, 88] => [137, 81, 111],
        [110, 13, 34] => [137, 82, 90],
        [163, 22, 28] => [186, 103, 102],
        [227, 22, 34] => [237, 141, 137],
        [240, 64, 42] => [246, 156, 148],
        [238, 95, 13] => [245, 163, 143],
        [242, 138, 13] => [247, 181, 144],
        [246, 178, 28] => [249, 201, 144],
        [249, 221, 13] => [250, 228, 143],
        [201, 220, 42] => [218, 225, 123],
        [125, 194, 66] => [168, 204, 119],
        [46, 160, 66] => [123, 172, 106],
        [13, 106, 42] => [95, 121, 80],
        [28, 73, 42] => [87, 89, 72],
        [22, 191, 160] => [140, 202, 180],
        [13, 127, 134] => [116, 150, 160],
        [22, 181, 201] => [151, 203, 222],
        [86, 192, 255] => [182, 214, 255],
        [28, 91, 198] => [141, 144, 214],
        [28, 42, 106] => [99, 84, 125],
        [59, 42, 143] => [129, 107, 166],
        [95, 64, 158] => [144, 115, 177],
        [154, 98, 201] => [196, 150, 216],
        [194, 34, 138] => [221, 136, 177],
        [212, 91, 136] => [234, 163, 185],
        _ => return None,
    })
}

/// One coat of ink modulated by underlying skin tone (`skin_tint` in `0..=255`).
pub fn blend_with_skin(ink: [u8; 3], background: [u8; 3], opacity: u8, skin_tint: u8) -> [u8; 3] {
    if skin_tint == 0 {
        return blend(ink, background, opacity);
    }
    // Keep the continuous model for custom calibration and unknown inks.
    if skin_tint == 166
        && opacity == 153
        && let Some(scale) = chair_transmission(ink)
    {
        return std::array::from_fn(|i| {
            ((u16::from(background[i]) * u16::from(scale[i]) + 127) / 255) as u8
        });
    }
    let tint = u32::from(skin_tint);
    let modulated = std::array::from_fn(|i| {
        let scale = (255 - tint) * 255 + tint * u32::from(background[i]);
        ((u32::from(ink[i]) * scale + 32_512) / 65_025) as u8
    });
    blend(modulated, background, opacity)
}

pub(super) fn quantize(
    artwork: &RgbaImage,
    swatches: &[Swatch],
    substrate: Option<([u8; 3], u8)>,
    skin_tint: u8,
    dither: bool,
) -> RgbaImage {
    let mut palette = art::Palette {
        name: String::new(),
        colors: Vec::with_capacity(swatches.len()),
    };
    let Some((background, opacity)) =
        substrate.filter(|&(_, opacity)| opacity < 255 || skin_tint > 0)
    else {
        palette.colors.extend(swatches.iter().map(|s| s.color));
        return art::quantize(artwork, &palette, dither);
    };

    // Rounding can collapse several swatches onto one color. Keep the first, just
    // as the uncalibrated quantizer does. Diffuse error in visible colors only.
    let mut inks = HashMap::with_capacity(swatches.len());
    for swatch in swatches {
        let visible = blend_with_skin(swatch.color, background, opacity, skin_tint);
        if let Entry::Vacant(slot) = inks.entry(visible) {
            slot.insert(swatch.color);
            palette.colors.push(visible);
        }
    }
    let mut matched = art::quantize(artwork, &palette, dither);
    for pixel in matched.pixels_mut() {
        let [r, g, b, alpha] = pixel.0;
        if alpha != 0 {
            pixel.0[..3].copy_from_slice(&inks[&[r, g, b]]);
        }
    }
    matched
}

/// Replay ordered hard-brush sweeps over a captured canvas crop. `origin` is
/// the screen position of its first pixel. `overlap` is base diameter / pitch.
/// The logical preview's alpha is the available mask at grid resolution.
pub fn simulate(
    prepared: &Prepared,
    background: &RgbaImage,
    origin: [i32; 2],
    opacity: u8,
    overlap: f32,
) -> RgbaImage {
    simulate_with_tint(prepared, background, origin, opacity, 0, overlap)
}

/// Same as `simulate`, applying `skin_tint` modulation on skin surfaces.
pub fn simulate_with_tint(
    prepared: &Prepared,
    background: &RgbaImage,
    origin: [i32; 2],
    opacity: u8,
    skin_tint: u8,
    overlap: f32,
) -> RgbaImage {
    let (width, height) = background.dimensions();
    let mut output = RgbaImage::from_fn(width, height, |x, y| {
        let [r, g, b, _] = background.get_pixel(x, y).0;
        Rgba([r, g, b, 255])
    });
    if opacity == 0 {
        return output;
    }

    let mapping = prepared.mapping;
    let pitch = i64::from(mapping.pitch);
    let grid: [i64; 2] =
        std::array::from_fn(|i| i64::from(mapping.origin[i]) - i64::from(origin[i]));
    let cell = |p: i64, axis: usize| {
        ((p - grid[axis] + pitch / 2) / pitch).clamp(0, i64::from(mapping.size[axis]) - 1) as u32
    };
    let preview = prepared.plan.preview();
    let masked = prepared.plan.metrics.painted_pixels < preview.len() / 4;
    for stroke in &prepared.plan.strokes {
        let [r, g, b, a] = stroke.color;
        let alpha = ((u16::from(a) * u16::from(opacity) + 127) / 255) as u8;
        let diameter = brush_diameter(mapping.pitch, stroke.radius, overlap);
        let radius = diameter / 2.0;
        // Center even diameters between pixels so touching opaque rows don't
        // acquire a spurious extra pixel of overlap when opacity is reduced.
        let offset = if diameter % 2.0 == 0.0 { 0.5 } else { 0.0 };
        let bounds = |axis: usize| {
            let center = |p: u32| (grid[axis] + i64::from(p) * pitch) as f64 - offset;
            let a = center(stroke.start[axis]);
            let b = center(stroke.end[axis]);
            (a.min(b), a.max(b))
        };
        let (left, right) = bounds(0);
        let (top, bottom) = bounds(1);
        let first = ((top - radius).ceil() as i64).max(0);
        let last = ((bottom + radius).floor() as i64).min(i64::from(height) - 1);
        // Each scanline cuts a single span through an axis-aligned sweep. Blend
        // once per stroke, not repeatedly at intermediate positions of a drag.
        for y in first..=last {
            let dy = y as f64 - (y as f64).clamp(top, bottom);
            let half = (radius * radius - dy * dy).sqrt();
            let start = ((left - half).ceil() as i64).max(0);
            let end = ((right + half).floor() as i64).min(i64::from(width) - 1);
            let row = cell(y, 1);
            for x in start..=end {
                if masked && preview.get_pixel(cell(x, 0), row)[3] == 0 {
                    continue;
                }
                let pixel = output.get_pixel_mut(x as u32, y as u32);
                let [br, bg, bb, _] = pixel.0;
                pixel.0[..3].copy_from_slice(&blend_with_skin(
                    [r, g, b],
                    [br, bg, bb],
                    alpha,
                    skin_tint,
                ));
            }
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::external::{Canvas, Mapping, Mode, PrepareOptions, prepare_with_options};
    use crate::plan::{Plan, Stroke};

    const CANVAS: Canvas = Canvas {
        first: [-50, -30],
        last: [-30, -10],
    };
    const SWATCHES: [Swatch; 2] = [
        Swatch {
            point: [0, 0],
            color: [255; 3],
        },
        Swatch {
            point: [1, 0],
            color: [0; 3],
        },
    ];

    #[test]
    fn rounded_matches_recover_the_first_swatch_and_leave_holes_clear() {
        let mut swatches = SWATCHES;
        swatches[1].color = [254; 3];
        let mut image = RgbaImage::new(2, 1);
        image.put_pixel(0, 0, Rgba([1, 1, 1, 255]));
        let matched = quantize(&image, &swatches, Some(([0; 3], 1)), 0, true);
        assert_eq!(matched.get_pixel(0, 0).0, [255; 4]);
        assert_eq!(matched.get_pixel(1, 0)[3], 0);
    }

    #[test]
    fn circular_dabs_show_the_captured_grain_and_gaps_until_they_overlap() {
        let mut image = RgbaImage::from_fn(2, 2, |x, y| {
            if x == y {
                Rgba([255; 4])
            } else {
                Rgba([0, 0, 0, 255])
            }
        });
        let background =
            RgbaImage::from_fn(21, 21, |x, y| Rgba([2 * x as u8, 2 * y as u8, 128, 0]));
        let mut options = PrepareOptions::new(CANVAS, 8, &SWATCHES, Mode::Artwork, 0);
        let prepared = prepare_with_options(Some(&image), &options).unwrap();
        let preview = simulate(&prepared, &background, CANVAS.first, 128, 1.0);
        assert_eq!(preview.get_pixel(6, 6).0, [134, 134, 192, 255]);
        assert_eq!(preview.get_pixel(6, 5).0, [134, 133, 192, 255]);
        assert_eq!(preview.get_pixel(10, 10).0, [20, 20, 128, 255]);
        assert_eq!(preview.get_pixel(2, 2).0, [4, 4, 128, 255]);

        options.overlap = 1.5;
        let wide = prepare_with_options(Some(&image), &options).unwrap();
        let preview = simulate(&wide, &background, CANVAS.first, 255, 1.5);
        assert!(matches!(preview.get_pixel(10, 10)[2], 0 | 255));

        image.put_pixel(1, 0, Rgba([0; 4]));
        let masked = prepare_with_options(Some(&image), &options).unwrap();
        let preview = simulate(&masked, &background, CANVAS.first, 255, 1.5);
        assert_eq!(preview.get_pixel(11, 6).0, [22, 12, 128, 255]);
    }

    #[test]
    fn clipped_coarse_drag_blends_stroke_alpha_once_across_a_reversed_run() {
        let canvas = Canvas {
            first: [-100; 2],
            last: [-64, -72],
        };
        let mapping = Mapping::with_overlap(canvas, 8, 1.5).unwrap();
        let stroke = Stroke {
            start: [2, 1],
            end: [1, 1],
            radius: 1,
            color: [0, 0, 0, 128],
        };
        let prepared = Prepared {
            mapping,
            plan: Arc::new(Plan::replay(mapping.size(), vec![stroke], 8).unwrap()),
            swatches: SWATCHES.to_vec(),
            brush_range: None,
            skin_tint: 0,
        };
        // Crop starts inside the run. The right endpoint is 4 px in, with a radius
        // of 8 + 6 px, so the final covered column is 17.
        let background = RgbaImage::from_pixel(19, 1, Rgba([255; 4]));
        let preview = simulate(&prepared, &background, [-82, -86], 128, 1.5);
        assert_eq!(preview.get_pixel(0, 0).0, [191, 191, 191, 255]);
        assert_eq!(preview.get_pixel(17, 0).0, [191, 191, 191, 255]);
        assert_eq!(preview.get_pixel(18, 0).0, [255; 4]);
    }

    #[test]
    fn skin_tint_avoids_muddy_brown_swatches_for_green_camo_on_warm_skin() {
        let skin = [166, 110, 87];
        let dark_pine = [28, 73, 42];
        let dark_green = [13, 106, 42];
        let bright_green = [46, 160, 66];
        let lime_green = [125, 194, 66];
        let grey = [106, 110, 112];
        let swatches =
            [dark_pine, dark_green, bright_green, lime_green, grey].map(|color| Swatch {
                point: [0, 0],
                color,
            });
        let camo = RgbaImage::from_fn(2, 1, |x, _| {
            if x == 0 {
                Rgba([38, 128, 43, 255])
            } else {
                Rgba([108, 116, 73, 255])
            }
        });
        let matched = quantize(&camo, &swatches, Some((skin, 153)), 166, false);
        assert_eq!(matched.get_pixel(0, 0).0[..3], bright_green);
        assert!(
            matches!(
                matched.get_pixel(1, 0).0[..3],
                [46, 160, 66] | [125, 194, 66]
            ),
            "expected vivid green swatch instead of muddy pine/grey, got {:?}",
            matched.get_pixel(1, 0).0
        );
    }
}
