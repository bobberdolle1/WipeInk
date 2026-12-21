//! Match artwork against achievable surface colors and preview physical brush sweeps.

use std::collections::HashMap;
use std::collections::hash_map::Entry;

use image::{Rgba, RgbaImage};

use super::{ExternalError, Mode, PrepareOptions, Prepared, Swatch, brush_diameter, tattoo};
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
    art::LINEAR_SRGB[channel as usize]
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

// A faint probe measures a single soft dab, not the opacity of a filled area.
pub(super) fn faint_probe(opacity: u8) -> bool {
    f32::from(opacity) / 255.0 < 0.35
}

/// Fraction of the local skin RGB retained by a dense fill, in capture space.
/// Approximate the measured ratios with a quadratic per channel. The brightest
/// channel also lifts the others: saturated ink isn't an RGB multiply mask.
fn transmission(ink: [u8; 3]) -> [f32; 3] {
    let rgb = ink.map(|v| f32::from(v) / 255.0);
    let peak = rgb[0].max(rgb[1]).max(rgb[2]);
    let response = [
        [0.23, 0.59, 0.31, 0.12],
        [0.19, 0.58, 0.24, 0.14],
        [0.20, 0.67, 0.30, 0.07],
    ];
    std::array::from_fn(|i| {
        let [base, gain, chroma, light] = response[i];
        let gap = peak - rgb[i];
        base + gain * rgb[i] + chroma * gap * gap + light * peak * peak
    })
}

fn tint(background: [u8; 3], factors: [f32; 3]) -> [u8; 3] {
    std::array::from_fn(|i| (f32::from(background[i]) * factors[i]).round() as u8)
}

/// A soft sweep deposits only part of the density at its rim. Sample both
/// edges of the pixel so adjacent passes one pitch apart add up to one fill
/// even for an odd nib. Multiplication keeps a resumed suffix composable.
fn sweep_factors(full: [f32; 3], distance: f32, pitch: f32, alpha: u8) -> [f32; 3] {
    let tent = |d: f32| (1.0 - d.abs() / pitch).max(0.0);
    let coverage = (tent(distance - 0.5) + tent(distance + 0.5)) * (f32::from(alpha) / 510.0);
    full.map(|t| t.powf(coverage))
}

/// Expected filled color, or a plain alpha blend when skin modulation is off.
pub fn blend_with_skin(ink: [u8; 3], background: [u8; 3], opacity: u8, skin_tint: u8) -> [u8; 3] {
    if skin_tint == 0 || opacity == 0 {
        return blend(ink, background, opacity);
    }
    if faint_probe(opacity) {
        return tint(background, transmission(ink));
    }
    blend_skin_linear(ink, background, (f32::from(opacity) / 255.0).min(0.95))
}

/// A soft nib fills a cross-shaped gap from its corners. Reserve a single
/// ring of pale midtones around strict peaks, not along flat lettering.
fn protect_glints(artwork: &mut RgbaImage, floor: u8, pale: impl Fn([u8; 3], u8) -> bool) {
    let light = |p: &Rgba<u8>| art::luma([p[0], p[1], p[2]]);
    let (width, height) = artwork.dimensions();
    for y in 1..height.saturating_sub(1) {
        for x in 1..width.saturating_sub(1) {
            let p = artwork.get_pixel(x, y);
            let peak = light(p);
            if p[3] == 0 || peak.saturating_sub(floor) < 32 || !pale([p[0], p[1], p[2]], peak) {
                continue;
            }
            let ring = [
                (x - 1, y - 1),
                (x, y - 1),
                (x + 1, y - 1),
                (x - 1, y),
                (x + 1, y),
                (x - 1, y + 1),
                (x, y + 1),
                (x + 1, y + 1),
            ];
            // Only alpha changes. A reserved shoulder cannot become a new peak.
            if ring
                .iter()
                .any(|&(u, v)| light(artwork.get_pixel(u, v)) >= peak)
            {
                continue;
            }
            for (u, v) in ring {
                let p = artwork.get_pixel_mut(u, v);
                let value = light(p);
                if p[3] != 0
                    && (floor / 2..floor).contains(&value)
                    && pale([p[0], p[1], p[2]], value)
                {
                    p[3] = 0;
                }
            }
        }
    }
}

/// Reserve highlights before dithering. A saturated yellow can be the brightest
/// ink, but it is not the next step down from bare skin in a pale gradient.
fn reserve_highlights(
    artwork: &mut RgbaImage,
    colors: &[[u8; 3]],
    skin: [u8; 3],
    ceiling: Option<u8>,
    overlapping: bool,
) -> Result<(), ExternalError> {
    // Channel spread ignores a common brightness offset. Limit both the
    // saturation and the color shift relative to skin to keep cool reflections.
    let spread = |[r, g, b]: [i16; 3]| r.max(g).max(b) - r.min(g).min(b);
    let skin_light = art::luma(skin);
    let skin = skin.map(i16::from);
    let tolerance = spread(skin).max(64);
    let pale = |rgb: [u8; 3], light: u8| {
        let rgb = rgb.map(i16::from);
        spread(rgb) <= i16::from(light / 2)
            && spread(std::array::from_fn(|i| rgb[i] - skin[i])) <= tolerance
    };
    // Use the midpoint to the lightest pale ink, but don't erase midtones
    // just because the surface is dark.
    let mut floor = 160;
    let mut low = [255; 3];
    let mut high = [0; 3];
    for &color in colors {
        if skin_light > floor {
            let light = art::luma(color);
            if pale(color, light) {
                floor = floor.max(light.midpoint(skin_light).saturating_add(1));
            }
        }
        if ceiling.is_some() {
            for i in 0..3 {
                low[i] = low[i].min(color[i]);
                high[i] = high[i].max(color[i]);
            }
        }
    }
    if overlapping && ceiling.is_some() {
        protect_glints(artwork, floor, pale);
    }
    let mut reserved = false;
    let mut paintable = false;
    for p in artwork.pixels_mut() {
        if p[3] == 0 {
            *p = Rgba([0; 4]);
            continue;
        }
        let rgb = [p[0], p[1], p[2]];
        let light = art::luma(rgb);
        if light >= floor && pale(rgb, light) {
            *p = Rgba([0; 4]);
            reserved = true;
            continue;
        }
        paintable = true;
        let Some(ceiling) = ceiling else { continue };
        if light > ceiling {
            // Compress bright midtones proportionally. Subtracting a constant
            // on dark skin clips blue first and turns warm shadows orange.
            let l = u16::from(light);
            for c in &mut p.0[..3] {
                *c = ((u16::from(*c) * u16::from(ceiling) + l / 2) / l) as u8;
            }
        } else {
            // A saturated shadow can exceed both ends of the skin's gamut:
            // e.g. less red AND more blue than any ink can produce. Preserve
            // some of the bright channel rather than matching only the shadow.
            let mut below = 0;
            let mut above = 0;
            for i in 0..3 {
                below = below.max(low[i].saturating_sub(rgb[i]));
                above = above.max(rgb[i].saturating_sub(high[i]));
            }
            let lift = (below.min(above) / 2).min(ceiling - light);
            if lift != 0 {
                for c in &mut p.0[..3] {
                    *c = c.saturating_add(lift);
                }
            }
        }
    }
    if reserved && !paintable {
        return Err(ExternalError::OnlySkinHighlights);
    }
    Ok(())
}

pub(super) fn quantize_with_mode(
    artwork: &mut RgbaImage,
    swatches: &[Swatch],
    options: &PrepareOptions<'_>,
) -> Result<(), ExternalError> {
    let source = matches!(
        options.mode,
        Mode::Artwork | Mode::SkinHighlights | Mode::BlackGrey
    );
    let dither_mode = if !source || !options.dither {
        art::DitherMode::None
    } else if options.ordered_dither {
        art::DitherMode::OrderedBayer
    } else {
        art::DitherMode::FloydSteinberg
    };
    let adaptive = options.picker.is_some();
    let skin_tint = options.skin_tint;
    if options.mode == Mode::BlackGrey {
        return tattoo::black_grey(artwork, swatches, options, dither_mode);
    }
    let mut colors = Vec::with_capacity(swatches.len());
    let Some((background, opacity)) = options
        .substrate
        .filter(|&(_, opacity)| source && (opacity < 255 || skin_tint > 0))
    else {
        colors.extend(swatches.iter().map(|s| s.color));
        art::quantize_inks(artwork, &colors, dither_mode, adaptive);
        return Ok(());
    };

    // Rounding can collapse several swatches onto one color. Keep the first, just
    // as the uncalibrated quantizer does. Diffuse error in visible colors only.
    let mut inks = HashMap::with_capacity(swatches.len());
    for swatch in swatches {
        let visible = blend_with_skin(swatch.color, background, opacity, skin_tint);
        if let Entry::Vacant(slot) = inks.entry(visible) {
            slot.insert(swatch.color);
            colors.push(visible);
        }
    }
    if skin_tint != 0 && opacity != 0 {
        let ceiling = (faint_probe(opacity) && colors.len() > 1)
            .then(|| colors.iter().copied().map(art::luma).max().unwrap());
        if options.mode == Mode::SkinHighlights && !adaptive {
            let overlapping = options.fixed_diameter.is_some_and(|d| d > options.diameter)
                && options.brush_shape == plan::BrushShape::Disk;
            reserve_highlights(artwork, &colors, background, ceiling, overlapping)?;
        } else if let Some(ceiling) = ceiling {
            art::map_colors(artwork, |rgb| {
                let excess = art::luma(rgb).saturating_sub(ceiling);
                rgb.map(|c| c.saturating_sub(excess))
            });
        }
        if !adaptive && let Some(capture) = options.skin_capture {
            tattoo::compensate(artwork, options.mapping()?, capture, background);
        }
    }
    art::quantize_inks(artwork, &colors, dither_mode, adaptive);
    art::map_colors(artwork, |rgb| inks[&rgb]);
    Ok(())
}

/// Replay ordered brush sweeps over a captured canvas crop. `origin` is
/// the screen position of its first pixel. `overlap` is base diameter / pitch.
/// The logical preview's alpha is the available mask at grid resolution.
pub fn simulate(
    prepared: &Prepared,
    background: &RgbaImage,
    origin: [i32; 2],
    opacity: u8,
    overlap: f32,
) -> RgbaImage {
    simulate_from(prepared, background, origin, opacity, overlap, 0)
}

/// Replay only unacknowledged strokes over a surface captured at resume time.
pub fn simulate_from(
    prepared: &Prepared,
    background: &RgbaImage,
    origin: [i32; 2],
    opacity: u8,
    overlap: f32,
    cursor: usize,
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
    // A fixed stamp physically extends beyond its logical cell. The mask
    // already constrained its full bounds at planning time; show real edges.
    let masked = mapping.fixed_diameter.is_none()
        && prepared.plan.metrics.painted_pixels < preview.len() / 4;
    let soft = prepared.skin_tint != 0
        && faint_probe(opacity)
        && mapping.fixed_diameter.is_some_and(|d| d > mapping.pitch)
        && prepared.plan.brush_shape == plan::BrushShape::Disk;
    for stroke in prepared.plan.strokes.iter().skip(cursor) {
        let [r, g, b, a] = stroke.color;
        let fill = soft.then(|| transmission([r, g, b]));
        let alpha = ((u16::from(a) * u16::from(opacity) + 127) / 255) as u8;
        let diameter = mapping.fixed_diameter.map_or_else(
            || brush_diameter(mapping.pitch, stroke.radius, overlap),
            f64::from,
        );
        let radius = diameter / 2.0;
        // Center even diameters between pixels so touching opaque rows don't
        // acquire a spurious extra pixel of overlap when opacity is reduced.
        let offset = if diameter % 2.0 == 0.0 { 0.5 } else { 0.0 };
        let [first, last] = prepared
            .screen_stroke(stroke)
            .expect("prepared stroke in grid");
        let bounds = |axis: usize| {
            let base = f64::from(origin[axis]) + offset;
            (
                f64::from(first[axis].min(last[axis])) - base,
                f64::from(first[axis].max(last[axis])) - base,
            )
        };
        let (left, right) = bounds(0);
        let (top, bottom) = bounds(1);
        let first = ((top - radius).ceil() as i64).max(0);
        let last = ((bottom + radius).floor() as i64).min(i64::from(height) - 1);
        // Each scanline cuts a single span through an axis-aligned sweep. Blend
        // once per stroke, not repeatedly at intermediate positions of a drag.
        for y in first..=last {
            let dy = y as f64 - (y as f64).clamp(top, bottom);
            let half = match prepared.plan.brush_shape {
                plan::BrushShape::Disk => (radius * radius - dy * dy).sqrt(),
                plan::BrushShape::Square => radius,
            };
            let start = ((left - half).ceil() as i64).max(0);
            let end = ((right + half).floor() as i64).min(i64::from(width) - 1);
            if let Some(full) = fill {
                // All pixels along the straight part share the same density.
                let mut middle = None;
                for x in start..=end {
                    let dx = x as f64 - (x as f64).clamp(left, right);
                    let factors = if dx == 0.0 {
                        *middle.get_or_insert_with(|| {
                            sweep_factors(full, dy.abs() as f32, pitch as f32, a)
                        })
                    } else {
                        sweep_factors(full, (dx * dx + dy * dy).sqrt() as f32, pitch as f32, a)
                    };
                    let pixel = output.get_pixel_mut(x as u32, y as u32);
                    let [br, bg, bb, _] = pixel.0;
                    pixel.0[..3].copy_from_slice(&tint([br, bg, bb], factors));
                }
                continue;
            }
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
                    prepared.skin_tint,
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
    use crate::external::{Canvas, Mapping, prepare_with_options};
    use crate::plan::{Plan, Stroke};

    const CANVAS: Canvas = Canvas {
        first: [-50, -30],
        last: [-30, -10],
    };
    fn quantize(
        artwork: &RgbaImage,
        swatches: &[Swatch],
        substrate: Option<([u8; 3], u8)>,
        skin_tint: u8,
        dither: bool,
    ) -> RgbaImage {
        let mut opts = PrepareOptions::new(CANVAS, 2, swatches, Mode::Artwork, 0);
        opts.substrate = substrate;
        opts.skin_tint = skin_tint;
        opts.dither = dither;
        let mut matched = artwork.clone();
        quantize_with_mode(&mut matched, swatches, &opts).unwrap();
        matched
    }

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
            offset_px: [0; 2],
            radius: 1,
            color: [0, 0, 0, 128],
        };
        let prepared = Prepared {
            mapping,
            plan: Arc::new(Plan::replay(mapping.size(), vec![stroke], 8).unwrap()),
            verification_ink: None,
            joins: Default::default(),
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
    fn same_visible_ink_is_matched_and_previewed_on_different_skin_tones() {
        let canvas = Canvas {
            first: [0; 2],
            last: [15; 2],
        };
        let swatches = [[46, 160, 66], [0; 3], [255; 3]];
        let palette: Vec<_> = swatches
            .iter()
            .enumerate()
            .map(|(i, &color)| Swatch {
                point: [20, i as i32],
                color,
            })
            .collect();
        // One coat, independently evaluated in linear light and rounded to sRGB.
        for (skin, expected) in [
            ([166, 110, 87], [[79, 74, 38], [38, 11, 8], [166, 109, 86]]),
            (
                [230, 192, 168],
                [[108, 132, 78], [45, 23, 19], [228, 189, 165]],
            ),
            ([70, 45, 36], [[29, 28, 12], [10, 2, 1], [70, 44, 35]]),
        ] {
            let mut opts = PrepareOptions::new(canvas, 2, &palette, Mode::Artwork, 0);
            opts.substrate = Some((skin, 153));
            opts.skin_tint = 166;
            let [r, g, b] = skin;
            let background = RgbaImage::from_pixel(16, 16, Rgba([r, g, b, 255]));
            for (color, visible) in swatches.into_iter().zip(expected) {
                let mut image = RgbaImage::new(7, 7);
                let [r, g, b] = visible;
                image.put_pixel(3, 3, Rgba([r, g, b, 255]));
                let prepared = prepare_with_options(Some(&image), &opts).unwrap();
                assert_eq!(prepared.plan.strokes[0].color[..3], color);
                let sim = simulate(&prepared, &background, canvas.first, 153, 1.0);
                assert_eq!(sim.get_pixel(7, 7).0[..3], visible);
                assert_eq!(sim.get_pixel(5, 7), background.get_pixel(5, 7));
            }
            opts.mode = Mode::Solid(swatches[0]);
            let solid = prepare_with_options(None, &opts).unwrap();
            let sim = simulate(&solid, &background, canvas.first, 153, 1.0);
            assert_eq!(sim.get_pixel(1, 1).0[..3], expected[0]);
        }
    }

    #[test]
    fn chair_palette_preserves_all_32_inks_and_follows_local_shading() {
        let palette: [Swatch; 32] = std::array::from_fn(|i| Swatch {
            point: [50, i as i32],
            color: [
                ((i % 4) * 85) as u8,
                ((i / 4 % 4) * 85) as u8,
                ((i / 16) * 255) as u8,
            ],
        });
        let visible = [
            [38, 11, 8],
            [72, 24, 17],
            [123, 46, 35],
            [166, 71, 55],
            [50, 41, 17],
            [72, 41, 17],
            [123, 55, 35],
            [166, 75, 55],
            [79, 79, 35],
            [91, 79, 35],
            [123, 79, 35],
            [166, 88, 55],
            [113, 109, 55],
            [119, 109, 55],
            [137, 109, 55],
            [166, 109, 55],
            [113, 71, 86],
            [119, 71, 86],
            [137, 71, 86],
            [166, 71, 86],
            [113, 75, 86],
            [119, 75, 86],
            [137, 75, 86],
            [166, 75, 86],
            [113, 88, 86],
            [119, 88, 86],
            [137, 88, 86],
            [166, 88, 86],
            [113, 109, 86],
            [119, 109, 86],
            [137, 109, 86],
            [166, 109, 86],
        ];
        let canvas = Canvas {
            first: [0; 2],
            last: [33, 2],
        };
        let mut opts = PrepareOptions::new(canvas, 1, &palette, Mode::Artwork, 0);
        opts.substrate = Some(([166, 110, 87], 153));
        opts.skin_tint = 166;
        opts.fixed_diameter = Some(1);
        let target = RgbaImage::from_fn(32, 1, |x, _| {
            let [r, g, b] = visible[x as usize];
            Rgba([r, g, b, 255])
        });
        let prepared = prepare_with_options(Some(&target), &opts).unwrap();
        for (x, _, p) in prepared.plan.preview().enumerate_pixels() {
            assert_eq!(p.0[..3], palette[x as usize].color);
        }
        let shaded = RgbaImage::from_fn(34, 3, |x, _| {
            let i = x.saturating_sub(1) as u8;
            Rgba([100 + 3 * i, 78 + i, 69 + i, 255])
        });
        let preview = simulate(&prepared, &shaded, canvas.first, 153, 1.0);
        for (i, color) in [
            (0, [19, 6, 5]),
            (5, [47, 29, 13]),
            (12, [92, 89, 51]),
            (17, [108, 61, 85]),
            (26, [147, 83, 94]),
            (31, [193, 108, 99]),
        ] {
            assert_eq!(preview.get_pixel(i + 1, 1).0[..3], color);
        }
    }

    #[test]
    fn faint_ink_matches_saturated_fields_without_turning_warm_highlights_yellow() {
        // Synthetic primaries, two near-neutral pigments and competing hues.
        let colors = [
            [240, 16, 24],
            [210, 42, 164],
            [8, 90, 225],
            [24, 56, 112],
            [176, 184, 184],
            [255, 245, 0],
            [20, 205, 225],
            [32, 32, 32],
        ];
        let swatches = std::array::from_fn::<_, 8, _>(|i| Swatch {
            point: [0, i as i32],
            color: colors[i],
        });
        let mut target = RgbaImage::new(5, 1);
        target.put_pixel(0, 0, Rgba([224, 37, 29, 255]));
        target.put_pixel(1, 0, Rgba([25, 70, 165, 255]));
        target.put_pixel(2, 0, Rgba([218, 178, 154, 255]));
        target.put_pixel(3, 0, Rgba([182, 129, 66, 255]));
        let matched = quantize(&target, &swatches, Some(([194, 145, 115], 31)), 166, false);
        for (x, i) in [0, 2, 4, 5].into_iter().enumerate() {
            assert_eq!(matched.get_pixel(x as u32, 0).0[..3], colors[i]);
        }
        assert_eq!(matched.get_pixel(4, 0)[3], 0);
        // Touch-up data contains the actual ink, not a new artwork target.
        assert_eq!(quantize(&matched, &swatches, None, 166, false), matched);
    }

    #[test]
    fn a_saturated_blue_shadow_keeps_blue_over_a_warm_surface() {
        let swatches = [
            [28, 48, 116],
            [16, 96, 220],
            [32; 3],
            [8, 220, 248],
            [248, 240, 8],
        ]
        .map(|color| Swatch {
            point: [0; 2],
            color,
        });
        let mut opts = PrepareOptions::new(CANVAS, 2, &swatches, Mode::SkinHighlights, 0);
        opts.skin_tint = 166;
        let skin = [204, 152, 112];
        opts.substrate = Some((skin, 31));
        let dark = blend_with_skin(swatches[0].color, skin, 31, 166);
        let mut strip = RgbaImage::from_fn(2, 1, |x, _| {
            let [r, g, b] = if x == 0 { [24, 64, 176] } else { dark };
            Rgba([r, g, b, 255])
        });
        quantize_with_mode(&mut strip, &swatches, &opts).unwrap();
        assert_eq!(strip.get_pixel(0, 0).0[..3], swatches[1].color);
        assert_eq!(strip.get_pixel(1, 0).0[..3], swatches[0].color);
    }

    #[test]
    fn glint_support_stops_at_dark_or_saturated_neighbors_and_does_not_spread() {
        let swatches = [[20; 3], [190; 3]].map(|color| Swatch {
            point: [0; 2],
            color,
        });
        let mut opts = PrepareOptions::new(CANVAS, 2, &swatches, Mode::SkinHighlights, 0);
        opts.skin_tint = 166;
        opts.substrate = Some(([192, 139, 110], 31));
        let source = RgbaImage::from_fn(13, 7, |x, y| {
            Rgba(match (x, y) {
                (4, 3) | (9..=10, 3) => [248, 240, 235, 255],
                (5..=6, 3) | (4, 2) | (9, 2) => [146, 137, 123, 255],
                (3 | 5, 2 | 4) => [101, 92, 83, 255],
                (3, 3) => [32, 148, 242, 255],
                _ => [33, 21, 16, 255],
            })
        });
        for (diameter, support) in [(2, 255), (4, 0), (5, 0)] {
            opts.fixed_diameter = Some(diameter);
            let mut image = source.clone();
            quantize_with_mode(&mut image, &swatches, &opts).unwrap();
            assert_eq!(image.get_pixel(4, 3).0, [0; 4]);
            for (x, y) in [(5, 3), (4, 2), (3, 2), (5, 2), (3, 4), (5, 4)] {
                assert_eq!(image.get_pixel(x, y)[3], support);
            }
            for (x, y) in [(6, 3), (3, 3), (4, 4), (9, 2)] {
                assert_eq!(image.get_pixel(x, y)[3], 255);
            }
        }
    }

    #[test]
    fn skin_highlights_preserve_cool_light_saturated_ink_and_midtone_detail() {
        let canvas = Canvas {
            first: [0; 2],
            last: [18; 2],
        };
        let colors = [[0; 3], [175; 3], [255, 242, 0], [20, 120, 255]];
        let swatches = std::array::from_fn::<_, 4, _>(|i| Swatch {
            point: [30, i as i32],
            color: colors[i],
        });
        let source = RgbaImage::from_fn(8, 8, |x, _| {
            Rgba(match x {
                0 => [255, 255, 255, 127],
                1 => [75, 58, 42, 255],
                2 => [175, 140, 123, 255],
                3 => [210, 170, 148, 255],
                4 => [255; 4],
                5 => [160, 200, 247, 255],
                6 => [255, 242, 0, 255],
                _ => [20, 20, 20, 255],
            })
        });
        for (skin, warm) in [
            ([86, 54, 38], false),
            ([182, 136, 108], false),
            ([241, 213, 192], true),
        ] {
            for (dither, ordered) in [(false, false), (true, false), (true, true)] {
                let mut opts = PrepareOptions::new(canvas, 2, &swatches, Mode::Artwork, 0);
                opts.skin_tint = 166;
                opts.substrate = Some((skin, 31));
                opts.fixed_diameter = Some(4);
                opts.dither = dither;
                opts.ordered_dither = ordered;
                let prepare =
                    |opts: &PrepareOptions<'_>| prepare_with_options(Some(&source), opts).unwrap();
                let full = prepare(&opts);
                assert_eq!(full.plan.metrics.painted_pixels, 56);
                opts.mode = Mode::SkinHighlights;
                let mut reserved = prepare(&opts);
                let target = reserved.take_verification_ink();
                assert_eq!(reserved.plan.metrics.missed_pixels, 0);
                for (x, _, pixel) in target.enumerate_pixels() {
                    let painted = match x {
                        0 | 4 => false,
                        3 => warm,
                        _ => true,
                    };
                    assert_eq!(pixel[3] != 0, painted, "column {x} on {skin:?}");
                }
                opts.skin_tint = 0;
                let plain = prepare(&opts);
                opts.mode = Mode::Artwork;
                assert_eq!(plain.plan.preview(), prepare(&opts).plan.preview());
            }
        }
    }

    #[test]
    fn a_lighter_neutral_ink_retains_detail_below_the_bare_skin_highlight() {
        let skin = [228, 197, 173];
        let swatches = [[0; 3], [175; 3], [255, 242, 0], [240; 3]].map(|color| Swatch {
            point: [0, i32::from(color[0])],
            color,
        });
        let mut strip = RgbaImage::new(4, 1);
        strip.put_pixel(0, 0, Rgba([55, 38, 35, 255]));
        strip.put_pixel(1, 0, Rgba([207, 176, 152, 255]));
        strip.put_pixel(2, 0, Rgba([229, 200, 178, 255]));
        strip.put_pixel(3, 0, Rgba([255, 235, 0, 255]));
        for (limit, covered) in [(3, false), (4, true)] {
            let palette = &swatches[..limit];
            let mut opts = PrepareOptions::new(CANVAS, 2, palette, Mode::SkinHighlights, 0);
            opts.skin_tint = 166;
            opts.substrate = Some((skin, 31));
            let mut matched = strip.clone();
            quantize_with_mode(&mut matched, palette, &opts).unwrap();
            assert_eq!(matched.get_pixel(1, 0)[3] != 0, covered);
            assert_eq!(matched.get_pixel(2, 0)[3], 0);
            assert_eq!(matched.get_pixel(3, 0).0[..3], [255, 242, 0]);
        }
    }

    #[test]
    fn a_white_only_tattoo_reports_the_reservation_instead_of_an_empty_run() {
        let white = RgbaImage::from_pixel(9, 9, Rgba([255; 4]));
        let mut opts = PrepareOptions::new(CANVAS, 2, &SWATCHES, Mode::SkinHighlights, 0);
        opts.skin_tint = 166;
        opts.substrate = Some(([186, 126, 112], 153));
        opts.fixed_diameter = Some(4);
        assert_eq!(
            prepare_with_options(Some(&white), &opts).unwrap_err(),
            ExternalError::OnlySkinHighlights
        );
        opts.mode = Mode::Solid([255; 3]);
        assert_eq!(
            prepare_with_options(None, &opts).unwrap().plan.preview(),
            &white
        );
    }

    #[test]
    fn faint_sweeps_build_one_shaded_fill_across_rows_and_resume_at_the_soft_edge() {
        let skin = RgbaImage::from_fn(21, 21, |x, _| {
            if x < 10 {
                Rgba([180, 140, 110, 255])
            } else {
                Rgba([90, 70, 55, 255])
            }
        });
        for d in [4, 5] {
            let mapping =
                Mapping::with_brush(CANVAS, 2, 1.0, Some(d), plan::BrushShape::Disk).unwrap();
            let lines = (1..=6)
                .map(|y| Stroke {
                    start: [1, y],
                    end: [6, y],
                    offset_px: [0; 2],
                    radius: 0,
                    color: [32, 32, 32, 255],
                })
                .collect();
            let mut ink = Prepared {
                mapping,
                plan: Arc::new(Plan::replay(mapping.size(), lines, 36).unwrap()),
                verification_ink: None,
                joins: Default::default(),
                swatches: Vec::new(),
                brush_range: None,
                skin_tint: 166,
            };
            let full = simulate(&ink, &skin, CANVAS.first, 31, 1.0);
            for (x, expected) in [(7, [55, 37, 31]), (12, [28, 19, 16])] {
                for y in 7..12 {
                    let pixel = full.get_pixel(x, y);
                    for i in 0..3 {
                        assert!(
                            pixel[i].abs_diff(expected[i]) <= 1,
                            "{d}px: {x},{y} {pixel:?}"
                        );
                    }
                }
            }
            assert_eq!(full.get_pixel(7, 1), skin.get_pixel(7, 1));
            assert!(full.get_pixel(7, 2)[0] > full.get_pixel(7, 3)[0]);
            let tail = Arc::get_mut(&mut ink.plan).unwrap().strokes.split_off(3);
            let half = simulate(&ink, &skin, CANVAS.first, 31, 1.0);
            Arc::get_mut(&mut ink.plan).unwrap().strokes.extend(tail);
            assert_eq!(simulate_from(&ink, &half, CANVAS.first, 31, 1.0, 3), full);
        }
    }

    #[test]
    fn fixed_nib_replays_each_physical_pixel_once_per_drag_at_even_and_odd_sizes() {
        let canvas = Canvas {
            first: [-80, -40],
            last: [-33, 7],
        };
        let background = RgbaImage::from_pixel(48, 48, Rgba([255; 4]));
        for (diameter, area) in [(4, 12), (5, 21)] {
            let mut opts = PrepareOptions::new(canvas, 2, &SWATCHES, Mode::Artwork, 8);
            opts.fixed_diameter = Some(diameter);
            let mapping =
                Mapping::with_brush(canvas, 2, 1.0, Some(diameter), plan::BrushShape::Disk)
                    .unwrap();
            let [w, h] = mapping.size();
            let mut target = RgbaImage::new(w, h);
            target.put_pixel(3, 3, Rgba([0, 0, 0, 255]));
            let point = prepare_with_options(Some(&target), &opts).unwrap();
            assert_eq!(point.physical_diameter(0), diameter);
            let sim = simulate(&point, &background, canvas.first, 128, 1.0);
            let painted: Vec<_> = sim
                .enumerate_pixels()
                .filter(|(_, _, p)| p[0] == 127)
                .collect();
            assert_eq!(painted.len(), area);
            assert_eq!(painted.last().unwrap().1 - painted[0].1 + 1, diameter);

            for x in 3..w - 3 {
                target.put_pixel(x, 3, Rgba([0, 0, 0, 255]));
                target.put_pixel(x, 4, Rgba([0, 0, 0, 255]));
            }
            let rows = prepare_with_options(Some(&target), &opts).unwrap();
            let before = simulate(&rows, &background, canvas.first, 128, 1.0);
            let [cx, cy] = rows.mapping.screen([3, 3]).unwrap();
            let x = cx.abs_diff(canvas.first[0]);
            let y = cy.abs_diff(canvas.first[1]);
            for i in x + 2..x + 2 * (w - 8) {
                assert_eq!(before.get_pixel(i, y - 1)[0], 127);
                assert_eq!(before.get_pixel(i, y + 1)[0], 63);
            }
            let mut prefix = rows;
            let suffix = Arc::get_mut(&mut prefix.plan).unwrap().strokes.split_off(1);
            let partial = simulate(&prefix, &background, canvas.first, 128, 1.0);
            Arc::get_mut(&mut prefix.plan)
                .unwrap()
                .strokes
                .extend(suffix);
            assert_eq!(
                simulate_from(&prefix, &partial, canvas.first, 128, 1.0, 1),
                before
            );
        }
    }

    #[test]
    fn shoulder_and_back_preserve_holes_and_keep_whole_fixed_stamps_inside_the_mask() {
        let canvas = Canvas {
            first: [-2400, 31],
            last: [-2305, 158],
        };
        let background = RgbaImage::from_pixel(96, 128, Rgba([205, 156, 122, 255]));
        let swatches = [
            Swatch {
                point: [0, 0],
                color: [0; 3],
            },
            Swatch {
                point: [0, 1],
                color: [46, 160, 66],
            },
        ];
        for (left, right) in [(12, 72), (4, 92)] {
            let inside = |x: u32, y: u32| {
                (left..right).contains(&x)
                    && y > 6
                    && y < 120
                    && x + y > 42
                    && !(y > 85 && (42..47).contains(&x))
            };
            let mask = crate::vision::Mask {
                bounds: crate::vision::PixelRect::new(0, 0, 96, 128),
                size: [96, 128],
                marked: (0..96 * 128).map(|i| inside(i % 96, i / 96)).collect(),
            };
            let mut opts = PrepareOptions::new(canvas, 2, &swatches, Mode::Artwork, 0);
            opts.fixed_diameter = Some(4);
            opts.skin_tint = 166;
            opts.layer_stroke_limit = Some(plan::MAX_STROKES);
            opts.body_mask = Some(super::super::BodyMask {
                mask: &mask,
                space: super::super::MaskSpace::Capture {
                    origin: canvas.first,
                },
            });
            let image = RgbaImage::from_fn(46, 62, |x, y| {
                if (18..26).contains(&x) && (21..35).contains(&y) {
                    Rgba([0; 4])
                } else if x < 22 {
                    Rgba([0, 0, 0, 255])
                } else {
                    Rgba([46, 160, 66, 255])
                }
            });
            let prepared = prepare_with_options(Some(&image), &opts).unwrap();
            let sim = simulate(&prepared, &background, canvas.first, 153, 1.0);
            for (x, y, p) in sim.enumerate_pixels() {
                if !inside(x, y) || ((40..50).contains(&x) && (47..67).contains(&y)) {
                    assert_eq!(p, background.get_pixel(x, y), "spill at {x},{y}");
                }
            }
            for x in 19..68 {
                assert_ne!(
                    sim.get_pixel(x, 80),
                    background.get_pixel(x, 80),
                    "gap at {x}"
                );
            }
            assert!(sim.get_pixel(27, 60)[1] < sim.get_pixel(60, 60)[1]);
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
            offset_px: [0; 2],
            radius: 2,
            color: [0, 0, 0, 255],
        };
        let prepared = Prepared {
            mapping,
            plan: Arc::new(
                Plan::replay_with_shape(mapping.size(), vec![stroke], 25, plan::BrushShape::Square)
                    .unwrap(),
            ),
            verification_ink: None,
            joins: Default::default(),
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
