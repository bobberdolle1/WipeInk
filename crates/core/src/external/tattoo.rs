//! Tone matching for one calibrated Tattoo Chair capture.
use image::{Rgba, RgbaImage};

use super::{ExternalError, Mapping, PrepareOptions, Swatch, surface};
use crate::art::{self, DitherMode, luma};

// Use the median by brightness, not an average across a sharp shadow edge.
// A minority of old ink or bright samples must not shift the whole stamp.
fn local_skin(frame: &RgbaImage, center: [i32; 2], radius: i32, min_red: u8) -> Option<[u8; 3]> {
    let mut samples = [[0; 3]; 9];
    let mut n = 0;
    for dy in [-radius, 0, radius] {
        for dx in [-radius, 0, radius] {
            let x = center[0].saturating_add(dx) as u32;
            let y = center[1].saturating_add(dy) as u32;
            let Some(&Rgba([r, g, b, a])) = frame.get_pixel_checked(x, y) else {
                continue;
            };
            if a != 0 && crate::vision::is_skin_sample_at([r, g, b], min_red) {
                samples[n] = [r, g, b];
                n += 1;
            }
        }
    }
    (n >= 5).then(|| {
        *samples[..n]
            .select_nth_unstable_by_key(n / 2, |&p| luma(p))
            .1
    })
}

/// The pigment model attenuates the local background. Express the target in
/// the reference lighting instead of rebuilding a palette for every cell.
/// Bound the gain near deep shadows, where the model cannot recover color.
pub(super) fn compensate(
    artwork: &mut RgbaImage,
    mapping: Mapping,
    (frame, origin): (&RgbaImage, [i32; 2]),
    reference: [u8; 3],
) {
    let radius = mapping.pitch().clamp(1, 4) as i32;
    // Only extend the shadow range for a warm, already measured substrate.
    // Keep global chair detection and the three-quarter gain bound independent.
    let min_red = if crate::vision::is_skin_sample_at(reference, 64) {
        (reference[0] - reference[0] / 4).clamp(64, 96)
    } else {
        96
    };
    for (x, y, p) in artwork.enumerate_pixels_mut() {
        if p[3] == 0 {
            continue;
        }
        let point = mapping.screen([x, y]).expect("fitted artwork");
        let center = std::array::from_fn(|i| point[i].saturating_sub(origin[i]));
        let Some(local) = local_skin(frame, center, radius, min_red) else {
            continue;
        };
        for c in 0..3 {
            let gain =
                (f32::from(reference[c]) / f32::from(local[c].max(1))).clamp(0.75, 1.333_333_4);
            p[c] = (f32::from(p[c]) * gain).round() as u8;
        }
    }
}

// Fit the central 96% of visible tones. Don't turn a flat fill or scanner
// noise into black and white just because the histogram is very narrow.
fn tone_range(image: &RgbaImage) -> (u8, u8) {
    let mut histogram = [0usize; 256];
    let mut count = 0;
    for p in image.pixels().filter(|p| p[3] != 0) {
        histogram[luma([p[0], p[1], p[2]]) as usize] += 1;
        count += 1;
    }
    let tail = || {
        let mut sum = 0;
        move |&n: &usize| {
            sum += n;
            sum > count / 50
        }
    };
    let low = histogram.iter().position(tail()).unwrap_or(0) as u8;
    let high = histogram.iter().rposition(tail()).unwrap_or(255) as u8;
    if high - low < 32 {
        (0, 255)
    } else {
        (low, high)
    }
}

pub(super) fn black_grey(
    artwork: &mut RgbaImage,
    swatches: &[Swatch],
    options: &PrepareOptions<'_>,
    dither: DitherMode,
) -> Result<(), ExternalError> {
    let (skin, opacity) = options
        .substrate
        .filter(|&(_, opacity)| options.skin_tint != 0 && opacity != 0 && options.picker.is_none())
        .ok_or(ExternalError::MissingGreyRange)?;
    // Use measured brightness, not the order of the buttons. Bare skin is a
    // real fourth tone on the 4x8 palette, never a click on the palest swatch.
    let white = luma(skin);
    let mut inks = [None; 256];
    let mut tones = Vec::new();
    let mut black = white;
    for swatch in swatches {
        let [r, g, b] = swatch.color;
        if r.max(g).max(b) - r.min(g).min(b) > 12 {
            continue;
        }
        let level = luma(surface::blend_with_skin(
            swatch.color,
            skin,
            opacity,
            options.skin_tint,
        ));
        if level < white && inks[level as usize].is_none() {
            inks[level as usize] = Some(swatch.color);
            tones.push([level; 3]);
            black = black.min(level);
        }
    }
    if tones.len() < 2 {
        return Err(ExternalError::MissingGreyRange);
    }
    tones.push([white; 3]);
    let (low, high) = tone_range(artwork);
    let span = u16::from(high - low);
    art::map_colors(artwork, |rgb| {
        let value = u16::from(luma(rgb).clamp(low, high) - low);
        let level = black + ((value * u16::from(white - black) + span / 2) / span) as u8;
        [level; 3]
    });
    art::quantize_inks(artwork, &tones, dither, false);
    for p in artwork.pixels_mut().filter(|p| p[3] != 0) {
        if let Some(color) = inks[p[0] as usize] {
            p.0[..3].copy_from_slice(&color);
        } else {
            *p = Rgba([0; 4]);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::external::{Canvas, Mode, prepare_with_options};

    // A one-pixel margin around the 20x4 logical grid on a secondary display.
    const CANVAS: Canvas = Canvas {
        first: [-90, 13],
        last: [-69, 18],
    };
    const INKS: [Swatch; 4] = [
        Swatch {
            point: [0, 0],
            color: [38, 38, 43],
        },
        Swatch {
            point: [1, 0],
            color: [117, 121, 123],
        },
        Swatch {
            point: [2, 0],
            color: [202, 207, 207],
        },
        Swatch {
            point: [3, 0],
            color: [255, 0, 26],
        },
    ];

    #[test]
    fn muted_portrait_uses_only_neutral_inks_and_leaves_light_and_alpha_open() {
        let art = RgbaImage::from_fn(20, 4, |x, _| {
            let v = [94, 112, 132, 150, 0][x as usize / 4];
            Rgba([v, v, v, if x < 16 { 255 } else { 0 }])
        });
        let mut opts = PrepareOptions::new(CANVAS, 1, &INKS, Mode::BlackGrey, 0);
        opts.substrate = Some(([210, 150, 110], 31));
        opts.skin_tint = 166;
        for (dither, ordered) in [(false, false), (true, false), (true, true)] {
            opts.dither = dither;
            opts.ordered_dither = ordered;
            let mut p = prepare_with_options(Some(&art), &opts).unwrap();
            let ink = p.take_verification_ink();
            assert_eq!(ink.get_pixel(0, 0).0[..3], INKS[0].color);
            assert!(ink.pixels().any(|p| p.0[..3] == INKS[1].color));
            assert!(ink.pixels().any(|p| p.0[..3] == INKS[2].color));
            assert!(ink.pixels().all(|p| p.0[..3] != INKS[3].color));
            assert!((12..20).all(|x| ink.get_pixel(x, 0)[3] == 0));
        }
        opts.swatches = &INKS[2..];
        assert_eq!(
            prepare_with_options(Some(&art), &opts).unwrap_err(),
            ExternalError::MissingGreyRange
        );
    }

    #[test]
    fn shadow_boundaries_keep_each_sides_tone_on_light_and_dark_skin() {
        let mapping = Mapping::new(CANVAS, 1).unwrap();
        for (reference, shadow, lit) in [
            ([180, 132, 108], [135, 99, 81], [240, 176, 144]),
            ([88, 64, 48], [66, 48, 36], [110, 80, 60]),
        ] {
            let frame = RgbaImage::from_fn(22, 6, |x, _| {
                let [r, g, b] = if x < 11 { shadow } else { lit };
                Rgba([r, g, b, 255])
            });
            let mut art = RgbaImage::from_pixel(20, 4, Rgba([60, 40, 30, 255]));
            compensate(&mut art, mapping, (&frame, CANVAS.first), reference);
            assert_eq!(art.get_pixel(9, 2), art.get_pixel(3, 2));
            assert_eq!(art.get_pixel(10, 2), art.get_pixel(17, 2));
            assert_eq!(art.get_pixel(9, 2).0, [80, 53, 40, 255]);
            assert!(art.get_pixel(10, 2)[0] < 60);
        }
    }

    #[test]
    fn illuminated_and_shaded_cells_choose_different_inks_without_using_background() {
        let frame = RgbaImage::from_fn(40, 16, |x, _| {
            Rgba(match x {
                0..=16 => [235, 182, 146, 255],
                17..=23 => [40, 39, 38, 255],
                _ => [134, 97, 75, 255],
            })
        });
        let art = RgbaImage::from_pixel(20, 4, Rgba([97, 67, 55, 255]));
        let mut opts = PrepareOptions::new(CANVAS, 1, &INKS[..3], Mode::Artwork, 0);
        opts.substrate = Some(([190, 140, 110], 31));
        opts.skin_tint = 166;
        let baseline = prepare_with_options(Some(&art), &opts)
            .unwrap()
            .take_verification_ink();
        opts.skin_capture = Some((&frame, [-100, 8]));
        let ink = prepare_with_options(Some(&art), &opts)
            .unwrap()
            .take_verification_ink();
        assert_eq!(ink.get_pixel(10, 2), baseline.get_pixel(10, 2));
        assert!(ink.get_pixel(3, 2)[0] < ink.get_pixel(17, 2)[0]);
    }
}
