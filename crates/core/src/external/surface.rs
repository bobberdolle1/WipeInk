//! Match artwork against achievable surface colors and preview physical brush sweeps.

use std::collections::HashMap;
use std::collections::hash_map::Entry;

use image::{Rgba, RgbaImage};

use super::{Prepared, Swatch, brush_diameter};
use crate::{art, plan};

/// One coat of ink over an opaque surface, in captured RGB channel values.
pub fn blend(ink: [u8; 3], background: [u8; 3], opacity: u8) -> [u8; 3] {
    let alpha = u16::from(opacity);
    std::array::from_fn(|i| {
        let sum = u16::from(ink[i]) * alpha + u16::from(background[i]) * (255 - alpha);
        ((sum + 127) / 255) as u8
    })
}

/// Decodes an 8-bit sRGB channel value to linear light in `[0.0, 1.0]` per IEC 61966-2-1.
pub fn srgb_to_linear(channel: u8) -> f32 {
    let v = f32::from(channel) / 255.0;
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

/// Encodes a linear-light value in `[0.0, 1.0]` to 8-bit sRGB per IEC 61966-2-1.
pub fn linear_to_srgb(linear: f32) -> u8 {
    let c = if linear.is_finite() {
        linear.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let srgb = if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (srgb * 255.0).round().clamp(0.0, 255.0) as u8
}

/// Multiplicative linear-light skin tattoo model with erythema irritation tint.
pub fn blend_skin_linear(ink: [u8; 3], skin_srgb: [u8; 3], light_ink_opacity: f32) -> [u8; 3] {
    let ink_lin = ink.map(srgb_to_linear);
    let skin_lin = skin_srgb.map(srgb_to_linear);
    let opacity = if light_ink_opacity.is_finite() {
        light_ink_opacity.clamp(0.0, 1.0)
    } else {
        0.5
    };
    let max_c = ink_lin[0].max(ink_lin[1]).max(ink_lin[2]);
    let light_weight = opacity + (1.0 - max_c) * (1.0 - opacity);
    let eff_ink: [f32; 3] = std::array::from_fn(|c| 1.0 + (ink_lin[c] - 1.0) * light_weight);
    let skin_lum = 0.2126 * skin_lin[0] + 0.7152 * skin_lin[1] + 0.0722 * skin_lin[2];
    let irrit_srgb = if skin_lum > 0.35 {
        [0xBA, 0x10, 0x20]
    } else {
        [0xFF, 0x79, 0x86]
    };
    let irrit_tint: [f32; 3] =
        std::array::from_fn(|c| 1.0 + (srgb_to_linear(irrit_srgb[c]) - 1.0) * (0.95 * 0.72));
    std::array::from_fn(|c| {
        let final_mul = 0.05 * irrit_tint[c] + 0.95 * eff_ink[c];
        let visible_lin = (skin_lin[c] * final_mul).clamp(0.0, 1.0);
        linear_to_srgb(visible_lin)
    })
}

/// One coat of ink modulated by underlying skin tone (`skin_tint` in `0..=255`).
pub fn blend_with_skin(ink: [u8; 3], background: [u8; 3], opacity: u8, skin_tint: u8) -> [u8; 3] {
    if skin_tint == 0 {
        return blend(ink, background, opacity);
    }
    let light_ink_opacity = (f32::from(opacity) / 255.0).clamp(0.35, 0.95);
    blend_skin_linear(ink, background, light_ink_opacity)
}

#[cfg(test)]
pub(super) fn quantize(
    artwork: &RgbaImage,
    swatches: &[Swatch],
    substrate: Option<([u8; 3], u8)>,
    skin_tint: u8,
    dither: bool,
) -> RgbaImage {
    let dither_mode = if dither {
        art::DitherMode::FloydSteinberg
    } else {
        art::DitherMode::None
    };
    quantize_with_mode(artwork, swatches, substrate, skin_tint, dither_mode)
}

pub(super) fn quantize_with_mode(
    artwork: &RgbaImage,
    swatches: &[Swatch],
    substrate: Option<([u8; 3], u8)>,
    skin_tint: u8,
    dither_mode: art::DitherMode,
) -> RgbaImage {
    let mut palette = art::Palette {
        name: String::new(),
        colors: Vec::with_capacity(swatches.len()),
    };
    let Some((background, opacity)) =
        substrate.filter(|&(_, opacity)| opacity < 255 || skin_tint > 0)
    else {
        palette.colors.extend(swatches.iter().map(|s| s.color));
        return art::quantize_with_mode(artwork, &palette, dither_mode);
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
    let mut matched = art::quantize_with_mode(artwork, &palette, dither_mode);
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
            let half = match prepared.plan.brush_shape {
                plan::BrushShape::Disk => {
                    let dy = y as f64 - (y as f64).clamp(top, bottom);
                    (radius * radius - dy * dy).sqrt()
                }
                plan::BrushShape::Square => radius,
            };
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

    #[test]
    fn linear_skin_model_never_brightens_and_degrades_smoothly_across_opacities() {
        for c in 0..=255 {
            assert_eq!(linear_to_srgb(srgb_to_linear(c)), c);
        }

        let skins = [[70, 45, 36], [166, 110, 87], [230, 192, 168]];
        let inks = [
            [0, 0, 0],
            [255, 255, 255],
            [220, 40, 40],
            [40, 180, 90],
            [90, 140, 230],
        ];
        for skin in skins {
            for ink in inks {
                for opacity in [60, 120, 153, 200, 245] {
                    let visible = blend_with_skin(ink, skin, opacity, 166);
                    for ch in 0..3 {
                        assert!(
                            visible[ch] <= skin[ch],
                            "skin brightened at ink={ink:?} skin={skin:?} opacity={opacity}: {visible:?}"
                        );
                    }
                }
            }
            // Black ink darkens strongly.
            let black_on_skin = blend_with_skin([0, 0, 0], skin, 153, 166);
            assert!(
                black_on_skin[0] * 3 < skin[0],
                "expected black ink to darken strongly: {black_on_skin:?} on {skin:?}"
            );
            // Light ink stays semi-translucent (close to skin tone, not opaque white).
            let white_on_skin = blend_with_skin([255, 255, 255], skin, 153, 166);
            assert!(
                white_on_skin[0] > white_on_skin[2] || skin[0] == skin[2],
                "expected warm skin hue preserved under light ink: {white_on_skin:?} on {skin:?}"
            );
            // Smooth monotonic progression across probed opacities (not table-locked to 153).
            let low_op = blend_with_skin([180, 180, 180], skin, 100, 166);
            let mid_op = blend_with_skin([180, 180, 180], skin, 153, 166);
            let high_op = blend_with_skin([180, 180, 180], skin, 230, 166);
            assert!(low_op[0] >= mid_op[0] && mid_op[0] >= high_op[0]);
        }
    }

    #[test]
    fn square_brush_simulation_fills_square_corners() {
        let canvas = Canvas {
            first: [0, 0],
            last: [20, 20],
        };
        let mapping = Mapping::new(canvas, 2).unwrap();
        let stroke = Stroke {
            start: [4, 4],
            end: [4, 4],
            radius: 2,
            color: [0, 0, 0, 255],
        };
        let prepared = Prepared {
            mapping,
            plan: Arc::new(
                Plan::replay_with_shape(mapping.size(), vec![stroke], 25, plan::BrushShape::Square)
                    .unwrap(),
            ),
            swatches: SWATCHES.to_vec(),
            brush_range: None,
            skin_tint: 0,
        };
        let background = RgbaImage::from_pixel(21, 21, Rgba([255; 4]));
        let sim = simulate(&prepared, &background, [0, 0], 255, 1.0);
        // Center at (9, 9) with radius 2*pitch+1 = 5px (half = 2.5): corners at (7,7) and (11,11) are covered.
        assert_eq!(sim.get_pixel(7, 7).0, [0, 0, 0, 255]);
        assert_eq!(sim.get_pixel(11, 11).0, [0, 0, 0, 255]);
    }
}
