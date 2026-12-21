use super::*;
use image::Rgba;
use wipeink_core::creative::{CamoBiome, CamoPattern, CamoSpec, generate_camo};
use wipeink_core::external::{Mapping, surface};

use Band::{Hips, Legs, Upper};
use TattooView::{Back, Front, Left, Right};

const SIDEBAR: u32 = 160;
const ORIGIN: Point = [-241, 17];
const BACKDROP: Rgba<u8> = Rgba([42, 42, 42, 255]);

// Expected half-open placements, before grazing-edge erosion. The first pair
// of hands reaches both window edges; passes 9 and 11 show separated legs.
const PASSES: [(Band, TattooView, PixelRect); 12] = [
    (Upper, Front, PixelRect::new(2, 24, 158, 152)),
    (Upper, Right, PixelRect::new(65, 24, 95, 152)),
    (Upper, Back, PixelRect::new(8, 24, 152, 152)),
    (Upper, Left, PixelRect::new(67, 24, 97, 152)),
    (Hips, Front, PixelRect::new(60, 65, 100, 112)),
    (Hips, Right, PixelRect::new(68, 65, 92, 112)),
    (Hips, Back, PixelRect::new(62, 65, 102, 112)),
    (Hips, Left, PixelRect::new(70, 65, 94, 112)),
    (Legs, Front, PixelRect::new(56, 16, 104, 152)),
    (Legs, Right, PixelRect::new(72, 16, 88, 152)),
    (Legs, Back, PixelRect::new(58, 16, 106, 152)),
    (Legs, Left, PixelRect::new(74, 16, 90, 152)),
];

fn block(frame: &mut RgbaImage, rect: PixelRect, color: Rgba<u8>) {
    for y in rect.top..rect.bottom {
        for x in rect.left..rect.right {
            frame.put_pixel(x, y, color);
        }
    }
}

fn scene(view: usize) -> RgbaImage {
    let mut image = RgbaImage::from_pixel(200, 160, BACKDROP);
    let color = match view % 4 {
        0 => Rgba([135, 96, 72, 255]),
        1 => Rgba([176, 132, 90, 255]),
        2 => Rgba([142, 103, 63, 255]),
        _ => Rgba([191, 134, 85, 255]),
    };
    let mut skin = |l, t, r, b| block(&mut image, PixelRect::new(l, t, r, b), color);
    match view {
        0 | 2 => {
            skin(70, 24, 90, 50);
            skin(60, 50, 100, 152);
            let edge = if view == 0 { 0 } else { 8 };
            skin(edge, 50, 160 - edge, 62);
        }
        1 | 3 => {
            let x = if view == 1 { 65 } else { 67 };
            skin(x + 7, 24, x + 23, 50);
            skin(x, 50, x + 30, 152);
        }
        4 => skin(60, 46, 100, 127),
        5 => skin(68, 46, 92, 127),
        6 => skin(62, 46, 102, 127),
        7 => skin(70, 46, 94, 127),
        8 | 10 => {
            let x = if view == 8 { 56 } else { 58 };
            skin(x, 12, x + 16, 152);
            skin(x + 32, 12, x + 48, 152);
        }
        9 => skin(72, 12, 88, 152),
        11 => skin(74, 12, 90, 152),
        _ => unreachable!(),
    }
    image
}

#[test]
fn twelve_views_have_distinct_placements_and_keep_only_visible_skin() {
    let mut sequence = OrbitSequence::default();
    let mut before = scene(0); // A reset may already show the first view.
    let mut previous = None;
    for (index, (band, axis, rect)) in PASSES.into_iter().enumerate() {
        let pass = index + 1;
        assert!(sequence.band() == band && sequence.axis() == axis, "{pass}");
        let pan = match pass {
            1 => Some(58),
            5 => Some(368),
            9 => Some(392),
            _ => None,
        };
        assert_eq!(sequence.pan(1440), pan, "pass {pass}");
        let frame = scene(index);
        let fit = sequence
            .inspect(&before, &frame, SIDEBAR, previous.as_ref())
            .unwrap_or_else(|error| panic!("pass {pass}: {error}"));
        assert_eq!(fit.rect, rect, "pass {pass}");
        for y in 0..160 {
            for x in 0..200 {
                // Independent visible scanlines, including the cut between legs.
                let visible = match (pass, y) {
                    (1 | 3, 24..50) => (70..90).contains(&x),
                    (1, 50..62) => (11..149).contains(&x),
                    (3, 50..62) => (17..143).contains(&x),
                    (1 | 3, 62..152) => (62..98).contains(&x),
                    (2 | 4, 24..50) => (rect.left + 7..rect.right - 7).contains(&x),
                    (2 | 4, 50..152) | (5..=8, 65..112) => {
                        (rect.left + 2..rect.right - 2).contains(&x)
                    }
                    (9 | 11, 16..152) => {
                        (rect.left..rect.left + 16).contains(&x)
                            || (rect.right - 16..rect.right).contains(&x)
                    }
                    (10 | 12, 16..152) => (rect.left..rect.right).contains(&x),
                    _ => false,
                };
                assert_eq!(
                    fit.mask.at_screen([x as i32, y]),
                    visible,
                    "pass {pass}, ({x}, {y})"
                );
            }
        }
        previous = Some(fit.mask);
        before = frame;
        assert_eq!(sequence.advance(), pass < 12);
    }
    assert_eq!(sequence.fraction(1.0), 1.0);
}

#[test]
fn invalid_views_stop_at_the_failed_pass_without_claiming_its_strokes() {
    let mut sequence = OrbitSequence::default();
    let mut before = scene(0);
    let mut previous = None;
    let skin = Rgba([125, 92, 68, 255]);
    let ink = Rgba([10, 25, 30, 255]);
    let patch = PixelRect::new(72, 40, 88, 80);
    for index in 0..12 {
        let pass = index + 1;
        let mut bad = scene(index);
        let reason = match pass {
            1..=4 => {
                block(&mut bad, PixelRect::new(0, 40, 85, 148), skin);
                BAD_FRAMING
            }
            5..=8 => {
                block(&mut bad, PixelRect::new(0, 0, 160, 92), BACKDROP);
                BAD_FRAMING
            }
            9 => {
                // The camera is at the feet. A stray foreground patch above
                // them must not turn a short outline into full-height legs.
                block(&mut bad, PixelRect::new(0, 0, 160, 117), BACKDROP);
                block(&mut bad, PixelRect::new(75, 18, 83, 24), skin);
                BAD_FRAMING
            }
            10 => {
                assert_eq!(
                    sequence
                        .inspect(&before, &before, SIDEBAR, previous.as_ref())
                        .err(),
                    Some(UNCHANGED_VIEW.into())
                );
                bad = before.clone();
                // The measured sidebar boundary can be inside the panel.
                block(&mut bad, PixelRect::new(136, 0, 200, 160), Rgba([200; 4]));
                UNCHANGED_VIEW
            }
            11 => {
                bad = scene(8);
                REPEATED_VIEW
            }
            12 => {
                bad = scene(9);
                block(&mut bad, patch, ink);
                REPEATED_VIEW
            }
            _ => unreachable!(),
        };
        let error = sequence
            .inspect(&before, &bad, SIDEBAR, previous.as_ref())
            .err()
            .unwrap_or_else(|| panic!("accepted bad pass {pass}"));
        assert_eq!(error, reason, "pass {pass}");
        let elapsed = Duration::from_secs(index as u64);
        let stopped = sequence.stopped(error, index * 3, elapsed);
        assert_eq!(stopped.state, ExecutionState::Stopped);
        assert_eq!(stopped.orbit_fraction, Some(index as f32 / 12.0));
        assert_eq!((stopped.sent, stopped.elapsed), (index * 3, elapsed));
        let message = stopped.guidance(Lang::En, "");
        assert!(message.contains(&format!("pass {pass}/12")));
        assert!(message.contains(reason));
        let russian = stopped.guidance(Lang::Ru, "");
        assert!(russian.contains(&format!("{pass}/12")));
        assert!(russian.contains(error_text(Lang::Ru, reason).as_ref()));

        // Advance the good control sequence, not the failed capture.
        let mut frame = scene(index);
        let fit = sequence
            .inspect(&before, &frame, SIDEBAR, previous.as_ref())
            .unwrap();
        if pass == 10 {
            block(&mut frame, patch, ink);
        }
        before = frame;
        previous = Some(fit.mask);
        sequence.advance();
    }
}

#[test]
fn orbit_excludes_new_ink_without_cutting_old_tattoos_or_reframing_the_design() {
    let mut clean = scene(4);
    let old = PixelRect::new(72, 81, 80, 90);
    let overlap = PixelRect::new(81, 66, 94, 78);
    let ink = Rgba([50, 37, 24, 255]);
    block(&mut clean, old, ink);
    let fit = OrbitFrame::for_pass(&clean, SIDEBAR, Hips).unwrap();
    let canvas = fit.canvas(ORIGIN, true).unwrap();
    let mask = Arc::new(fit.mask);
    let reference = OrbitReference::new(&mask, &clean);
    let mut current = clean;
    block(&mut current, overlap, ink);
    block(
        &mut current,
        PixelRect::new(83, 90, 91, 98),
        Rgba([134, 97, 73, 255]),
    );
    let live = OrbitFrame::for_pass(&current, SIDEBAR, Hips).unwrap();
    let remaining = reference.unpainted(&live.mask, &current).unwrap();
    let inks = [Swatch {
        color: [0; 3],
        point: [190, 130],
    }];
    let mut opts = PrepareOptions::new(canvas, 2, &inks, Mode::Solid([0; 3]), 0);
    opts.fixed_diameter = Some(4);
    opts.stacked_band = true;
    let space = MaskSpace::Capture { origin: ORIGIN };
    opts.body_mask = Some(BodyMask {
        mask: &live.mask,
        space,
    });
    opts.unpainted = Some(BodyMask {
        mask: &remaining,
        space,
    });
    let plan = external::prepare_with_options(None, &opts).unwrap();
    let painted = surface::simulate(&plan, &current, ORIGIN, 153, 1.0);
    assert_ne!(painted.get_pixel(75, 85), current.get_pixel(75, 85));
    assert_ne!(painted.get_pixel(86, 94), current.get_pixel(86, 94));
    for y in overlap.top..overlap.bottom {
        for x in overlap.left..overlap.right {
            assert_eq!(painted.get_pixel(x, y), &ink);
        }
    }
    // A soft pass can meet the old band at y=78 without painting its core.
    // The full nib must still clear the outside of the live silhouette.
    opts.skin_tint = 166;
    opts.substrate = Some(([135, 96, 72], 26));
    let soft = external::prepare_with_options(None, &opts).unwrap();
    let joined = surface::simulate(&soft, &current, ORIGIN, 26, 1.0);
    assert_ne!(joined.get_pixel(86, 78), current.get_pixel(86, 78));
    assert_eq!(joined.get_pixel(86, 73), &ink);
    for (x, y, pixel) in joined.enumerate_pixels() {
        if !live.mask.at_screen([x as i32, y as i32]) {
            assert_eq!(pixel, current.get_pixel(x, y));
        }
    }
    assert!(live.mask.at_screen([85, 72]));
    assert_eq!(live.canvas(ORIGIN, true).unwrap(), canvas);
    let wrong = OrbitFrame::for_pass(&scene(5), SIDEBAR, Hips).unwrap();
    assert!(
        OrbitReference::new(&mask, &current)
            .unpainted(&wrong.mask, &current)
            .is_err()
    );
}

// Orthographic test strip. Adjacent cameras see some of the same points.
// The horizontal segment rounds the shoulder, then descends the side. Waist
// and thigh landmarks are 85 and 179 pixels higher in their respective crops.
fn project(view: usize, t: i32) -> Point {
    match view {
        0 => [11 - t, 55],
        1 if t <= 13 => [93 - t, 55],
        1 => [80, 42 + t],
        5 => [80, 42 + t - 85],
        9 => [80, 42 + t - 179],
        _ => unreachable!(),
    }
}

// Each front/right and back/left pair shares an 8x12 patch under the same
// lighting. The calf moves sideways when the two legs line up in profile.
const SHARED_SKIN: Rgba<u8> = Rgba([180, 122, 92, 255]);

fn shared_patch(view: usize) -> PixelRect {
    let (band, _, rect) = PASSES[view];
    let (x, y) = match band {
        Upper => (rect.left + rect.width() / 2, 50),
        Hips => (rect.left + rect.width() / 2, 84),
        Legs => (rect.left + 8, 70),
    };
    PixelRect::new(x - 4, y, x + 4, y + 12)
}

fn camo_scene(view: usize) -> RgbaImage {
    let mut frame = scene(view);
    block(&mut frame, shared_patch(view), SHARED_SKIN);
    frame
}

fn camo_pass(
    frame: &RgbaImage,
    fit: &OrbitFrame,
    remaining: &Mask,
    artwork: &RgbaImage,
    inks: &[Swatch],
    diameter: u32,
) -> RgbaImage {
    const OPACITY: u8 = 26;
    let canvas = fit.canvas(ORIGIN, true).unwrap();
    let mut opts = PrepareOptions::new(canvas, 2, inks, Mode::Artwork, 0);
    opts.artwork_fit = ArtworkFit::Stretch;
    opts.fixed_diameter = Some(diameter);
    opts.stacked_band = true;
    opts.layer_stroke_limit = Some(super::super::session::MAX_CHECKPOINT_STROKES);
    opts.skin_tint = 166;
    opts.skin_capture = Some((frame, ORIGIN));
    opts.substrate = Some(([166, 110, 87], OPACITY));
    let space = MaskSpace::Capture { origin: ORIGIN };
    opts.body_mask = Some(BodyMask {
        mask: &fit.mask,
        space,
    });
    opts.unpainted = Some(BodyMask {
        mask: remaining,
        space,
    });
    let plan = external::prepare_with_options(Some(artwork), &opts).unwrap();
    let strokes = &plan.plan.strokes;
    assert!(strokes.iter().any(|s| s.color != strokes[0].color));
    surface::simulate(&plan, frame, ORIGIN, OPACITY, 1.0)
}

fn all_biome_camo() -> (RgbaImage, [Swatch; 4]) {
    let colors = CamoBiome::AllBiome.default_colors();
    let artwork = generate_camo(&CamoSpec {
        pattern: CamoPattern::RustDisruptive,
        biome: CamoBiome::AllBiome,
        colors,
        scale: 1.0,
        seed: 1337,
        width: 128,
        height: 128,
    });
    let inks = std::array::from_fn(|i| Swatch {
        color: colors[i],
        point: [190, 100 + 10 * i as i32],
    });
    (artwork, inks)
}

fn join_camo_band(
    painted: &RgbaImage,
    view: usize,
    rise: u32,
    artwork: &RgbaImage,
    inks: &[Swatch],
    diameter: u32,
) -> RgbaImage {
    let (band, direction, rect) = PASSES[view];
    let prior = PASSES[view - 4].2;
    let center = rect.left + rect.width() / 2;
    let prev_center = prior.left + prior.width() / 2;
    let cut = prior.bottom - rise;
    let mut live = camo_scene(view);
    let skin = *live.get_pixel(rect.left, rect.top);
    let fit = OrbitFrame::for_pass(&live, SIDEBAR, band).unwrap();
    let reference = OrbitReference::new(&Arc::new(fit.mask), &live);
    // Reproject the full overlap, including the previous nib's fading edge.
    // Don't transfer background or bridge the channel between the legs.
    for y in rect.top..cut {
        for x in rect.left..rect.right {
            let ink = *painted.get_pixel(x + prev_center - center, y + rise);
            if ink != BACKDROP && *live.get_pixel(x, y) != BACKDROP {
                live.put_pixel(x, y, ink);
            }
        }
    }
    let fit = OrbitFrame::for_pass(&live, SIDEBAR, band).unwrap();
    let remaining = reference.unpainted(&fit.mask, &live).unwrap();
    let joined = camo_pass(&live, &fit, &remaining, artwork, inks, diameter);

    // Independent common spans, three pixels clear of either silhouette's
    // sides. The front and back must join both thighs, not just one leg.
    let spans: &[_] = match (band, direction) {
        (Hips, Front | Back) => &[(-15, 15)],
        (Hips, Right | Left) => &[(-7, 7)],
        (Legs, Front | Back) => &[(-15, -11), (11, 15)],
        (Legs, Right | Left) => &[(-5, 5)],
        _ => unreachable!(),
    };
    for &(left, right) in spans {
        for dx in left..right {
            let x = center.checked_add_signed(dx).unwrap();
            for y in rect.top..cut {
                let old = *live.get_pixel(x, y);
                let new = *joined.get_pixel(x, y);
                assert!(
                    new[0] < skin[0],
                    "gap: nib {diameter}, view {view}, {x},{y}"
                );
                // At a two-row join the guarded passes meet without overlap.
                // With a wider overlap, allow a soft rim but protect the core.
                let core = y + 3 < cut && (left + 2..right - 2).contains(&dx);
                if core || (cut == rect.top + 2 && old != skin) {
                    assert_eq!(new, old, "recoat: nib {diameter}, view {view}, {x},{y}");
                }
            }
        }
    }
    joined
}

#[test]
fn dense_camo_joins_both_bands_across_each_visible_limb() {
    let (artwork, inks) = all_biome_camo();
    for diameter in [4, 5] {
        for axis in 0..4 {
            let frame = camo_scene(axis);
            let fit = OrbitFrame::for_pass(&frame, SIDEBAR, Upper).unwrap();
            let upper = camo_pass(&frame, &fit, &fit.mask, &artwork, &inks, diameter);
            // Same vertical landmarks as project(): two common rows per cut.
            let hips = join_camo_band(&upper, axis + 4, 85, &artwork, &inks, diameter);
            join_camo_band(&hips, axis + 8, 179 - 85, &artwork, &inks, diameter);
            if axis == 0 {
                // A ten-row overlap puts dark pigment on the hip crop's top
                // edge, but the wider frame still shows skin around that ink.
                join_camo_band(&upper, 4, 77, &artwork, &inks, diameter);
            }
        }
    }
}

#[test]
fn all_biome_camo_covers_twelve_views_without_recoating_shared_skin() {
    const STRIP: std::ops::Range<i32> = -69..288;
    let (artwork, inks) = all_biome_camo();
    // Union of the disks on the synthetic silhouettes, including the shared
    // patch once. The two leg runs leave an unpainted channel down the middle.
    for (diameter, covered) in [
        (
            4,
            [
                4900, 2958, 4780, 2958, 1616, 896, 1616, 896, 4280, 2140, 4280, 2140,
            ],
        ),
        (
            5,
            [
                5119, 2984, 4987, 2984, 1616, 896, 1616, 896, 4146, 2140, 4146, 2140,
            ],
        ),
    ] {
        let mut survey = OrbitSequence::default();
        let mut references = Vec::with_capacity(PASSES.len());
        let mut previous = None;
        let mut before = camo_scene(0);
        for view in 0..PASSES.len() {
            let frame = camo_scene(view);
            let fit = survey
                .inspect(&before, &frame, SIDEBAR, previous.as_deref())
                .unwrap();
            let mask = Arc::new(fit.mask);
            references.push(OrbitReference::new(&mask, &frame));
            previous = Some(mask);
            before = frame;
            survey.advance();
        }

        let mut hits = [0; (STRIP.end - STRIP.start) as usize];
        let mut sequence = OrbitSequence::default();
        for (view, reference) in references.into_iter().enumerate() {
            let mut frame = camo_scene(view);
            let patch = shared_patch(view);
            let side = view % 2 == 1;
            if side {
                // Reproject the actual preceding sweeps, not a solid test color.
                let src = shared_patch(view - 1);
                for y in 0..patch.height() {
                    for x in 0..patch.width() {
                        let ink = *before.get_pixel(src.left + x, src.top + y);
                        frame.put_pixel(patch.left + x, patch.top + y, ink);
                    }
                }
            }
            let fit = sequence
                .inspect(&before, &frame, SIDEBAR, previous.as_deref())
                .unwrap();
            let remaining = reference.unpainted(&fit.mask, &frame).unwrap();
            let painted = camo_pass(&frame, &fit, &remaining, &artwork, &inks, diameter);
            let shared = |x, y| {
                side && (patch.left..patch.right).contains(&x)
                    && (patch.top..patch.bottom).contains(&y)
            };
            let clean = |x, y| {
                if shared(x, y) {
                    SHARED_SKIN
                } else {
                    *frame.get_pixel(x, y)
                }
            };
            let mut total = 0;
            for (x, y, &pixel) in painted.enumerate_pixels() {
                let at = [x as i32, y as i32];
                if !fit.mask.at_screen(at) {
                    assert_eq!(pixel, *frame.get_pixel(x, y), "spill {view} at {x},{y}");
                    continue;
                }
                assert_eq!(
                    remaining.at_screen(at),
                    !shared(x, y),
                    "ink {view} at {x},{y}"
                );
                // Only the two-pixel soft rim may meet the earlier sweeps.
                if side
                    && (patch.left + 2..patch.right - 2).contains(&x)
                    && (patch.top + 2..patch.bottom - 2).contains(&y)
                {
                    assert_eq!(pixel, *frame.get_pixel(x, y), "recoat {view} at {x},{y}");
                }
                let base = clean(x, y);
                if (-3..=3)
                    .all(|dy| (-3..=3).all(|dx| fit.mask.at_screen([at[0] + dx, at[1] + dy])))
                {
                    // The interior must receive visible pigment, not just a
                    // one-level RGB change at the edge of a fading sweep.
                    assert!(
                        base[0].saturating_sub(pixel[0]) >= 8,
                        "faint gap, nib {diameter}, view {view} at {x},{y}"
                    );
                }
                total += usize::from(pixel != base);
            }
            assert_eq!(total, covered[view], "nib {diameter}, view {view}");
            if matches!(view, 0 | 1 | 5 | 9) {
                for (hit, t) in hits.iter_mut().zip(STRIP) {
                    let [x, y] = project(view, t).map(|p| p as u32);
                    if let Some(&pixel) = painted.get_pixel_checked(x, y)
                        && pixel != clean(x, y)
                    {
                        *hit += 1;
                    }
                }
            }
            previous = Some(Arc::new(fit.mask));
            before = painted;
            sequence.advance();
        }
        for (hit, t) in hits.into_iter().zip(STRIP) {
            assert_eq!(hit, 1, "nib {diameter}, landmark {t}");
        }
    }
}

fn arm_scene(view: usize, arms_down: bool) -> RgbaImage {
    let mut frame = scene(view);
    if view == 0 && arms_down {
        block(&mut frame, PixelRect::new(0, 50, 160, 62), BACKDROP);
        let skin = *frame.get_pixel(80, 70);
        block(&mut frame, PixelRect::new(51, 50, 109, 117), skin);
    }
    frame
}

#[test]
fn fixed_nibs_preserve_landmarks_and_never_add_a_layer_across_views() {
    const STRIP: std::ops::Range<i32> = -69..295;
    const SKIN: Rgba<u8> = Rgba([166, 110, 87, 255]);
    const INK: Swatch = Swatch {
        color: [0; 3],
        point: [190, 130],
    };
    let blank = RgbaImage::from_pixel(200, 160, SKIN);
    for diameter in [4, 5] {
        for arms_down in [false, true] {
            let mut views = [0; (STRIP.end - STRIP.start) as usize];
            for view in [0, 1, 5, 9] {
                let frame = arm_scene(view, arms_down);
                let fit = OrbitFrame::for_pass(&frame, SIDEBAR, PASSES[view].0).unwrap();
                let canvas = fit.canvas(ORIGIN, true).unwrap();
                let mut opts = PrepareOptions::new(canvas, 2, &[INK], Mode::Artwork, 0);
                opts.body_mask = Some(BodyMask {
                    mask: &fit.mask,
                    space: MaskSpace::Capture { origin: ORIGIN },
                });
                opts.fixed_diameter = Some(diameter);
                opts.skin_tint = 166;
                opts.stacked_band = true;
                let mapping = opts.mapping().unwrap();
                let [w, h] = mapping.size();
                let first = mapping.screen([0, 0]).unwrap();
                let mut stripe = RgbaImage::new(w, h);
                // A band around the same landmarks, sampled in each camera's
                // own grid, not a rescaled copy of the preceding view.
                for t in STRIP {
                    let [x, y] = project(view, t);
                    let u = x + ORIGIN[0] - first[0];
                    let v = y + ORIGIN[1] - first[1];
                    for j in (v - 4).div_euclid(2)..=(v + 4).div_euclid(2) {
                        for i in (u - 4).div_euclid(2)..=(u + 4).div_euclid(2) {
                            if let Some(p) = stripe.get_pixel_mut_checked(i as u32, j as u32) {
                                *p = Rgba([0, 0, 0, 255]);
                            }
                        }
                    }
                }
                let paint = |options: &PrepareOptions<'_>| {
                    let plan = external::prepare_with_options(Some(&stripe), options).unwrap();
                    surface::simulate(&plan, &blank, ORIGIN, 153, 1.0)
                };
                let original = paint(&opts);
                opts.layer_stroke_limit = Some(super::super::session::MAX_CHECKPOINT_STROKES);
                let reduced = paint(&opts);
                for (x, y, p) in reduced.enumerate_pixels() {
                    let old = original.get_pixel(x, y);
                    assert_eq!(*p == SKIN, *old == SKIN, "view {view} at {x},{y}");
                    assert!(p[0] >= old[0], "new darkening at {x},{y}");
                    if *p != SKIN {
                        assert!(fit.mask.at_screen([x as i32, y as i32]));
                    }
                }
                for (hit, t) in views.iter_mut().zip(STRIP) {
                    let [x, y] = project(view, t);
                    if reduced
                        .get_pixel_checked(x as u32, y as u32)
                        .is_some_and(|&p| p != SKIN)
                    {
                        *hit += 1;
                    }
                }
            }
            for (hit, t) in views.into_iter().zip(STRIP) {
                let hidden = t > 287 || (arms_down && (-42..=0).contains(&t));
                assert_eq!(
                    hit,
                    i32::from(!hidden),
                    "diameter={diameter}, arms_down={arms_down}, landmark={t}"
                );
            }
        }
    }
}

#[test]
fn foreshortened_shoulder_keeps_a_stripe_split_across_two_grid_cells() {
    for view in [1, 3] {
        let frame = scene(view);
        let fit = OrbitFrame::for_pass(&frame, SIDEBAR, Upper).unwrap();
        let canvas = fit.canvas(ORIGIN, true).unwrap();
        let inks = [Swatch {
            color: [0; 3],
            point: [190, 130],
        }];
        let mut opts = PrepareOptions::new(canvas, 2, &inks, Mode::Artwork, 0);
        opts.fixed_diameter = Some(4);
        opts.stacked_band = true;
        opts.artwork_fit = ArtworkFit::Stretch;
        opts.body_mask = Some(BodyMask {
            mask: &fit.mask,
            space: MaskSpace::Capture { origin: ORIGIN },
        });
        let [w, h] = opts.mapping().unwrap().size();
        let stripe = RgbaImage::from_fn(w * 4, h, |x, _| {
            let mid = 4 * (w / 2);
            Rgba([0, 0, 0, if x == mid - 1 || x == mid { 255 } else { 0 }])
        });
        let pass = external::prepare_with_options(Some(&stripe), &opts).unwrap();
        let painted = surface::simulate(&pass, &frame, ORIGIN, 171, 1.0);
        for y in 46..70 {
            let hits = (0..SIDEBAR).filter(|&x| painted.get_pixel(x, y) != frame.get_pixel(x, y));
            assert_eq!(hits.count(), 4, "view {view} at shoulder row {y}");
        }
        for (x, y, p) in painted.enumerate_pixels() {
            if !fit.mask.at_screen([x as i32, y as i32]) {
                assert_eq!(p, frame.get_pixel(x, y));
            }
        }
    }
}

#[test]
fn projected_stripe_crosses_shoulder_waist_and_thigh_once_where_visible() {
    const PAPER: Rgba<u8> = Rgba([200, 150, 100, 255]);
    const ONCE: Rgba<u8> = Rgba([80, 60, 40, 255]); // 60% black, not twice (32, 24, 16).
    const SWATCH: Swatch = Swatch {
        color: [0; 3],
        point: [190, 130],
    };
    const STRIP: std::ops::Range<i32> = -69..295;
    let blank = RgbaImage::from_pixel(200, 160, PAPER);
    for arms_down in [false, true] {
        let mut hits = [0; (STRIP.end - STRIP.start) as usize];
        for view in [0, 1, 5, 9] {
            let frame = arm_scene(view, arms_down);
            let fit = OrbitFrame::for_pass(&frame, SIDEBAR, PASSES[view].0).unwrap();
            let canvas = fit.canvas(ORIGIN, false).unwrap();
            let mapping = Mapping::new(canvas, 1).unwrap();
            let [w, h] = mapping.size();
            let first = mapping.screen([0, 0]).unwrap();
            let mut stripe = RgbaImage::new(w, h);
            for t in STRIP {
                let [x, y] = project(view, t);
                let x = (x + ORIGIN[0] - first[0]) as u32;
                let y = (y + ORIGIN[1] - first[1]) as u32;
                if x < w && y < h {
                    stripe.put_pixel(x, y, Rgba([0, 0, 0, 255]));
                }
            }
            let mut options = PrepareOptions::new(canvas, 1, &[SWATCH], Mode::Artwork, 0);
            options.body_mask = Some(BodyMask {
                mask: &fit.mask,
                space: MaskSpace::Capture { origin: ORIGIN },
            });
            let plan = external::prepare_with_options(Some(&stripe), &options).unwrap();
            let painted = surface::simulate(&plan, &blank, ORIGIN, 153, 1.0);
            for (hit, t) in hits.iter_mut().zip(STRIP) {
                let [x, y] = project(view, t);
                if let Some(&pixel) = painted.get_pixel_checked(x as u32, y as u32)
                    && pixel != PAPER
                {
                    assert_eq!(pixel, ONCE, "view {}, landmark {t}", view + 1);
                    *hit += 1;
                }
            }
        }
        for (hit, t) in hits.into_iter().zip(STRIP) {
            // No camera reaches the far end. Lowering the arm also hides a
            // section of the shoulder: neither counts as verified coverage.
            let hidden = t > 287 || (arms_down && (-42..=0).contains(&t));
            assert_eq!(hit, i32::from(!hidden), "arms_down={arms_down}, point {t}");
        }
    }
}
