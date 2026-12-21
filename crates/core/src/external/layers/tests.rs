use image::{Rgba, RgbaImage};

use crate::external::{
    Canvas, Mode, PrepareOptions, Prepared, Swatch, prepare_with_options, surface,
};
use crate::plan::MAX_STROKES;

const BLACK: Rgba<u8> = Rgba([0, 0, 0, 255]);
const PINE: Rgba<u8> = Rgba([46, 160, 66, 255]);
const CLEAR: Rgba<u8> = Rgba([0; 4]);
const INKS: [Swatch; 2] = [
    Swatch {
        point: [10, 0],
        color: [0; 3],
    },
    Swatch {
        point: [10, 8],
        color: [46, 160, 66],
    },
];

fn options(d: u32, pitch: u32) -> PrepareOptions<'static> {
    let span = 63 * pitch + 2 * d.div_ceil(2);
    let canvas = Canvas {
        first: [-600, 51],
        last: [-600 + span as i32, 51 + span as i32],
    };
    let mut opts = PrepareOptions::new(canvas, pitch, &INKS, Mode::Artwork, 0);
    opts.fixed_diameter = Some(d);
    opts.skin_tint = 166;
    opts
}

// Integer distance to the original axis-aligned segments, in doubled physical
// pixels. Count coats separately for each pigment, including the extreme caps.
fn coats(p: &Prepared, d: u32, pitch: u32) -> Vec<[u16; 2]> {
    let side = 63 * pitch + 2 * d.div_ceil(2) + 1;
    let mut hits = vec![[0; 2]; (side * side) as usize];
    let distance = |v: u32, lo: u32, hi: u32| {
        let at = 2 * v + 1 - d % 2;
        at.abs_diff(at.clamp(2 * lo, 2 * hi))
    };
    for s in &p.plan.strokes {
        let [a, b] = [s.start, s.end].map(|point| {
            [0, 1].map(|i| d.div_ceil(2) + point[i] * pitch + u32::from(s.offset_px[i]))
        });
        let [left, top] = [0, 1].map(|k| a[k].min(b[k]));
        let [right, bottom] = [0, 1].map(|k| a[k].max(b[k]));
        for y in top - d / 2..=bottom + d / 2 {
            for x in left - d / 2..=right + d / 2 {
                if distance(x, left, right).pow(2) + distance(y, top, bottom).pow(2) <= d * d {
                    hits[(y * side + x) as usize][usize::from(s.color == PINE.0)] += 1;
                }
            }
        }
    }
    hits
}

fn compare(image: &RgbaImage, mut opts: PrepareOptions<'_>) -> (usize, usize) {
    let d = opts.fixed_diameter.unwrap();
    let original = prepare_with_options(Some(image), &opts).unwrap();
    let before = coats(&original, d, opts.diameter);
    opts.layer_stroke_limit = Some(MAX_STROKES);
    let mut reduced = prepare_with_options(Some(image), &opts).unwrap();
    let after = coats(&reduced, d, opts.diameter);
    assert_eq!(&reduced.take_verification_ink(), original.plan.preview());
    assert_eq!(
        original.plan.metrics.color_changes,
        reduced.plan.metrics.color_changes
    );
    compare_coats(&before, &after)
}

fn compare_coats(before: &[[u16; 2]], after: &[[u16; 2]]) -> (usize, usize) {
    for (i, (a, b)) in before.iter().zip(after).enumerate() {
        assert_eq!(a.map(|n| n != 0), b.map(|n| n != 0), "coverage at {i}");
        assert!(
            b[0] <= a[0] && b[1] <= a[1],
            "new coat at {i}: {a:?} -> {b:?}"
        );
    }
    let repeated = |hits: &[[u16; 2]]| hits.iter().filter(|h| h[0] + h[1] > 1).count();
    (repeated(before), repeated(after))
}

#[test]
fn fewer_coats_preserve_eyelet_crossbar_and_every_ink_boundary() {
    let anchor = RgbaImage::from_fn(64, 64, |x, y| {
        let x = x.abs_diff(32);
        let eye = x * x + y.abs_diff(10).pow(2);
        let arc = x * x + y.abs_diff(30).pow(2);
        if (16..=49).contains(&eye)
            || (x <= 2 && (16..=58).contains(&y))
            || (x < 14 && (21..25).contains(&y))
            || (y >= 39 && (529..=729).contains(&arc))
            || ((15..=25).contains(&x) && (35..=44).contains(&y) && x + y >= 59 && 2 * x < y + 16)
            || (y >= 53 && x + y <= 60)
        {
            BLACK
        } else {
            CLEAR
        }
    });
    let badge = RgbaImage::from_fn(64, 64, |x, y| match x.abs_diff(32) + y.abs_diff(32) {
        0..=13 => PINE,
        16..=29 => BLACK,
        _ => CLEAR,
    });
    let cross = RgbaImage::from_fn(64, 64, |x, y| {
        if x.abs_diff(32) < 3 || y.abs_diff(32) < 3 {
            BLACK
        } else {
            CLEAR
        }
    });
    for (d, pitch) in [(4, 2), (5, 2), (6, 3), (7, 3), (8, 4), (9, 4)] {
        for image in [&anchor, &badge, &cross] {
            let (before, after) = compare(image, options(d, pitch));
            assert!(after < before, "d={d}: {before} -> {after}");
        }
    }
}

#[test]
fn faint_crossing_gets_one_pass_per_center_without_cutting_the_arms() {
    // At the crossbar the longest horizontal run crosses several columns
    // already filled from the top. A second pass leaves a dark seam.
    for d in [4, 5] {
        let mut opts = options(d, 2);
        opts.substrate = Some(([180, 140, 110], 31));
        opts.layer_stroke_limit = Some(MAX_STROKES);
        let cross = RgbaImage::from_fn(64, 64, |x, y| {
            if (26..38).contains(&x) || (30..34).contains(&y) {
                BLACK
            } else {
                CLEAR
            }
        });
        let plan = prepare_with_options(Some(&cross), &opts).unwrap();
        assert_eq!(plan.plan.preview(), &cross);
        opts.substrate = None;
        opts.mode = Mode::TouchUp { opacity: 31 };
        let repair = prepare_with_options(Some(&cross), &opts).unwrap();
        assert_eq!(repair.plan.strokes, plan.plan.strokes);
        let visits: u32 = plan
            .plan
            .strokes
            .iter()
            .map(|s| 1 + s.start[0].abs_diff(s.end[0]) + s.start[1].abs_diff(s.end[1]))
            .sum();
        assert_eq!(
            visits as usize,
            cross.pixels().filter(|p| **p == BLACK).count()
        );
    }
}

#[test]
fn faint_dabs_do_not_leave_edge_only_stripes_inside_solid_ink() {
    // A soft nib's outer pixel gets less ink than its center. Every interior
    // pixel must see a central pass, not just the rim of a full-width sweep.
    for d in [4, 5] {
        let mut opts = options(d, 2);
        opts.substrate = Some(([205, 153, 114], 31));
        opts.layer_stroke_limit = Some(MAX_STROKES);
        for vertical in [false, true] {
            let image = RgbaImage::from_fn(64, 64, |x, y| {
                if (16..48).contains(&if vertical { x } else { y }) {
                    BLACK
                } else {
                    CLEAR
                }
            });
            let p = prepare_with_options(Some(&image), &opts).unwrap();
            let mut covered = [[false; 128]; 128];
            for s in &p.plan.strokes {
                let [a, b] = [s.start, s.end].map(|pt| p.mapping.screen(pt).unwrap());
                let [x, y] = [0, 1].map(|i| {
                    let local = |v| v - opts.canvas.first[i] + i32::from(s.offset_px[i]);
                    let lo = local(a[i].min(b[i]));
                    let hi = local(a[i].max(b[i]));
                    (lo - 1).max(0) as usize..(hi + 1 + d as i32 % 2).min(128) as usize
                });
                for row in &mut covered[y] {
                    row[x.clone()].fill(true);
                }
            }
            for (y, row) in covered.iter().enumerate() {
                for (x, &hit) in row.iter().enumerate() {
                    let (u, v) = if vertical { (y, x) } else { (x, y) };
                    if (10..118).contains(&u) && (42..88).contains(&v) {
                        assert!(hit, "only the soft rim at {x},{y}, diameter {d}");
                    }
                    if !(28..104).contains(&v) {
                        assert!(!hit, "transparent margin at {x},{y}");
                    }
                }
            }
        }
    }
}

#[test]
fn measured_flat_fill_approaches_one_coat_on_a_uniform_or_shaded_surface() {
    let image = RgbaImage::from_pixel(64, 64, PINE);
    for d in [4, 5] {
        let mut opts = options(d, 2);
        let base = prepare_with_options(Some(&image), &opts).unwrap();
        opts.layer_stroke_limit = Some(MAX_STROKES);
        let thin = prepare_with_options(Some(&image), &opts).unwrap();
        for shaded in [false, true] {
            let bg = RgbaImage::from_fn(136, 136, |x, _| {
                if shaded {
                    Rgba([94 + x as u8, 60 + x as u8 / 2, 45 + x as u8 / 2, 255])
                } else {
                    Rgba([166, 110, 87, 255])
                }
            });
            let error = |plan| {
                let pixels = surface::simulate(plan, &bg, opts.canvas.first, 153, 1.0);
                let mut sum = 0u64;
                for y in 8..124 {
                    for x in 8..124 {
                        let actual = pixels.get_pixel(x, y);
                        let [r, g, b, _] = bg.get_pixel(x, y).0;
                        let want = if shaded {
                            surface::blend_with_skin(INKS[1].color, [r, g, b], 153, 166)
                        } else {
                            [79, 74, 38]
                        };
                        for c in 0..3 {
                            sum += u64::from(actual[c].abs_diff(want[c]));
                        }
                    }
                }
                sum
            };
            assert!(error(&thin) * 2 < error(&base));
        }
    }
}

#[test]
fn even_nib_keeps_both_ink_edges_without_extra_presses_or_off_grid_centers() {
    // The bands meet along a two-coat seam. With an even lane count the
    // last half-strip must still reach the edge, including its rounded caps.
    for split in [31, 32] {
        for vertical in [false, true] {
            let image = RgbaImage::from_fn(64, 64, |x, y| {
                let lane = if vertical { x } else { y };
                if lane < split { BLACK } else { PINE }
            });
            let mut opts = options(4, 2);
            let original = prepare_with_options(Some(&image), &opts).unwrap();
            opts.layer_stroke_limit = Some(original.plan.strokes.len());
            let reduced = prepare_with_options(Some(&image), &opts).unwrap();
            assert!(reduced.plan.strokes.len() < original.plan.strokes.len());
            for s in &reduced.plan.strokes {
                assert!(reduced.mapping.screen_stroke(s).is_some());
            }
            let (before, after) = compare_coats(&coats(&original, 4, 2), &coats(&reduced, 4, 2));
            assert!(after * 4 < before);
        }
    }
}

#[test]
fn odd_nib_preserves_both_caps_in_every_packing_phase_and_axis() {
    // All five residues, starting on either side of the final inset. Use
    // disjoint colors at opposite corners so the second pass can start reversed.
    for depth in 5..=20 {
        for vertical in [false, true] {
            let image = RgbaImage::from_fn(64, 64, |x, y| {
                let (u, v) = if vertical { (y, x) } else { (x, y) };
                if u >= 7 && (3..3 + depth).contains(&v) {
                    BLACK
                } else if u < 53 && (31..31 + depth).contains(&v) {
                    PINE
                } else {
                    CLEAR
                }
            });
            let (before, after) = compare(&image, options(5, 2));
            assert!(after < before, "depth={depth}, vertical={vertical}");
        }
    }
}

#[test]
fn wide_fill_does_not_repeat_a_full_scanline_or_double_the_crossing() {
    let mut opts = options(5, 2);
    opts.layer_stroke_limit = Some(MAX_STROKES);
    for cross in [false, true] {
        let image = RgbaImage::from_fn(64, 64, |x, y| {
            if !cross || x.abs_diff(32) < 9 || y.abs_diff(32) < 9 {
                PINE
            } else {
                CLEAR
            }
        });
        let plan = prepare_with_options(Some(&image), &opts).unwrap();
        let hits = coats(&plan, 5, 2);
        let full = prepare_with_options(Some(&image), &options(5, 2)).unwrap();
        let original = coats(&full, 5, 2);
        for (&[_, a], [_, b]) in hits.iter().zip(original) {
            assert_eq!(a > 0, b > 0);
            assert!(a <= b);
        }
        let mut repeat = 0;
        let mut runs = [0; 133];
        let (rows, remainder) = hits.as_chunks::<133>();
        assert!(remainder.is_empty());
        for (y, row) in rows.iter().enumerate() {
            let mut horizontal = 0;
            for (x, &[_, n]) in row.iter().enumerate() {
                if n > 1 {
                    horizontal += 1;
                    runs[x] += 1;
                    if (49..86).contains(&x) && (49..86).contains(&y) {
                        repeat += 1;
                    }
                    if !cross {
                        assert!(horizontal < 32 && runs[x] < 32, "stripe at {x},{y}");
                        assert!(
                            !(18..115).contains(&x) || !(18..115).contains(&y),
                            "unexpected interior seam at {x},{y}"
                        );
                    }
                } else {
                    horizontal = 0;
                    runs[x] = 0;
                }
            }
        }
        assert!(repeat < 37 * 37 / 2, "repeated center: {repeat}");
        if !cross {
            assert!(plan.plan.strokes.len() <= 64);
            assert!(hits.iter().filter(|h| h[1] > 1).count() < 500);
        }
    }
}

#[test]
fn dithered_gradients_keep_their_per_ink_footprints() {
    let gradient = RgbaImage::from_fn(64, 64, |x, y| {
        if x.abs_diff(30) < 3 && y.abs_diff(22) < 7 {
            return CLEAR;
        }
        let level = x as u8;
        Rgba([38 + level * 2 / 3, 11 + level, 8 + level / 2, 255])
    });
    for (dither, ordered) in [(false, false), (true, false), (true, true)] {
        let mut opts = options(4, 2);
        opts.dither = dither;
        opts.ordered_dither = ordered;
        opts.substrate = Some(([166, 110, 87], 153));
        compare(&gradient, opts);
    }
}

#[test]
fn band_edges_keep_one_guard_row_at_both_ends_for_every_grid_phase() {
    for d in 3..=9 {
        for height in d + 2..=d + 17 {
            let mut opts = options(d, d / 2);
            opts.stacked_band = true;
            opts.layer_stroke_limit = Some(MAX_STROKES);
            opts.canvas.first = [-610, -140];
            opts.canvas.last = [-580, -140 + height as i32 - 1];
            opts.mode = Mode::Solid(INKS[0].color);
            let plan = prepare_with_options(None, &opts).unwrap();
            let [w, h] = plan.mapping.size();
            let first = plan.mapping.screen([0, 0]).unwrap();
            let last = plan.mapping.screen([w - 1, h - 1]).unwrap();
            assert_eq!(first[0] - (d / 2) as i32, opts.canvas.first[0]);
            assert_eq!(last[0] + ((d - 1) / 2) as i32, opts.canvas.last[0]);
            assert_eq!(first[1] - (d / 2) as i32, opts.canvas.first[1] + 1);
            assert_eq!(last[1] + ((d - 1) / 2) as i32, opts.canvas.last[1] - 1);
            let bg = RgbaImage::from_pixel(31, height, Rgba([166, 110, 87, 255]));
            let actual = surface::simulate(&plan, &bg, opts.canvas.first, 153, 1.0);
            for y in 0..height {
                assert_eq!(
                    actual.get_pixel(15, y) == bg.get_pixel(15, y),
                    y == 0 || y == height - 1,
                    "d={d}, height={height}, row={y}"
                );
            }
        }
    }
}

#[test]
fn tight_stroke_budget_preserves_crossing_without_partial_tiles() {
    let image = RgbaImage::from_fn(64, 64, |x, y| {
        if (20..25).contains(&x) || (28..33).contains(&y) {
            PINE
        } else {
            CLEAR
        }
    });
    let mut opts = options(5, 2);
    let base = prepare_with_options(Some(&image), &opts).unwrap();
    opts.layer_stroke_limit = Some(base.plan.strokes.len());
    let limited = prepare_with_options(Some(&image), &opts).unwrap();
    assert!(limited.plan.strokes.len() <= base.plan.strokes.len());
    for (a, b) in coats(&limited, 5, 2).into_iter().zip(coats(&base, 5, 2)) {
        assert_eq!(a[1] != 0, b[1] != 0);
        assert!(a[1] <= b[1]);
    }
}

#[test]
fn no_splits_without_room_or_when_swept_caps_could_leave_gaps() {
    // A band too shallow for a frame can only lose its middle by splitting.
    for (d, pitch, depth, limit) in [
        (3, 2, 64, MAX_STROKES),
        (10, 5, 64, MAX_STROKES),
        (4, 2, 3, 3),
    ] {
        let image = RgbaImage::from_fn(64, 64, |_, y| if y < depth { BLACK } else { CLEAR });
        let mut opts = options(d, pitch);
        let before = prepare_with_options(Some(&image), &opts).unwrap();
        opts.layer_stroke_limit = Some(limit);
        let after = prepare_with_options(Some(&image), &opts).unwrap();
        assert_eq!(before.plan.strokes, after.plan.strokes);
    }
}
