//! A click coordinate or a flat fill cannot prove selection.
//! Tattoo Chair 4x8 swatches draw a 3px white frame around the active swatch,
//! Sign Editor 4x16 swatches draw no grid frame at all, and the active brush
//! draws a green circular halo behind its icon.
use super::{Point, RgbaImage, Swatch, vision};

pub(super) fn swatch(
    frame: &RgbaImage,
    swatches: &[Swatch],
    origin: Point,
    wanted: Swatch,
) -> bool {
    if swatches.len() < 5 {
        return false;
    }
    // The guard has already matched every center to the live four-column grid.
    // Use pitch, not the detector's color sample patch, for the search band.
    let pitch = [
        swatches[1].point[0] - swatches[0].point[0],
        swatches[4].point[1] - swatches[0].point[1],
    ];
    if pitch.iter().any(|&p| p < 10) {
        return false;
    }

    let mut wanted_framed = false;
    let mut wanted_present = false;
    for &s in swatches {
        let local = std::array::from_fn(|axis| s.point[axis] - origin[axis]);
        let (sides, consistent) = frame_sides(frame, local, pitch);
        if s == wanted {
            wanted_present = true;
            if sides == 4 && consistent {
                wanted_framed = true;
            } else if sides >= 3 {
                return false;
            }
        } else if sides >= 3 {
            // Even a partly obscured competing outline makes selection ambiguous.
            return false;
        }
    }

    if wanted_framed {
        return true;
    }

    // Real Rust Sign Editor 4x16 palettes draw no selection outline on the swatch grid.
    // Confirm the requested swatch and calibrated 64-swatch grid remain visible.
    if swatches.len() == 64 && wanted_present {
        let pixel_matches = |s: &Swatch| {
            let x = s.point[0] - origin[0];
            let y = s.point[1] - origin[1];
            x >= 0
                && y >= 0
                && frame
                    .get_pixel_checked(x as u32, y as u32)
                    .is_some_and(|p| p[3] >= 224 && (0..3).all(|c| p[c].abs_diff(s.color[c]) <= 35))
        };
        let matching = swatches.iter().filter(|s| pixel_matches(s)).count();
        return pixel_matches(&wanted) && matching * 10 >= swatches.len() * 9;
    }

    false
}

pub(super) fn hard_brush(frame: &RgbaImage, third: vision::PixelPoint, pitch: f32) -> bool {
    brush_slot(frame, third, pitch, 0)
}

pub(super) fn square_brush(frame: &RgbaImage, third: vision::PixelPoint, pitch: f32) -> bool {
    brush_slot(frame, third, pitch, 1)
}

fn brush_slot(frame: &RgbaImage, third: vision::PixelPoint, pitch: f32, slot_offset: i32) -> bool {
    if pitch < 10.0 {
        return false;
    }
    let r_in = (pitch * 0.31).round().max(4.0) as i32;
    let r_out = (pitch * 0.43).round().max(6.0) as i32;
    let outer_y = (pitch * 0.54).round().max(8.0) as i32;
    let mut found = false;

    for offset in -2..=4 {
        let center = [
            third.x as i32 + (offset as f32 * pitch).round() as i32,
            third.y as i32,
        ];
        let stats = halo_ring_stats(frame, center, r_in, r_out);
        if offset == slot_offset {
            if stats.total == 0
                || stats.total * 2 < stats.expected
                || stats.green * 100 < stats.total * 65
                || !stats.all_halves_covered()
                || !non_green_outer_vertical(frame, center, outer_y)
            {
                return false;
            }
            found = true;
        } else if stats.total > 0 && stats.green * 4 >= stats.total {
            // Reject when any other brush slot carries the active green halo.
            return false;
        }
    }
    found
}

#[derive(Default)]
struct RingStats {
    expected: usize,
    total: usize,
    green: usize,
    north_total: usize,
    north_green: usize,
    south_total: usize,
    south_green: usize,
    west_total: usize,
    west_green: usize,
    east_total: usize,
    east_green: usize,
}

impl RingStats {
    fn all_halves_covered(&self) -> bool {
        [
            (self.north_total, self.north_green),
            (self.south_total, self.south_green),
            (self.west_total, self.west_green),
            (self.east_total, self.east_green),
        ]
        .into_iter()
        .all(|(t, g)| t > 0 && g * 2 >= t)
    }
}

fn is_halo_green(px: [u8; 4]) -> bool {
    px[3] >= 224
        && px[1] >= 65
        && px[1].saturating_sub(px[0]) >= 16
        && px[1].saturating_sub(px[2]) >= 18
}

fn halo_ring_stats(frame: &RgbaImage, center: Point, r_in: i32, r_out: i32) -> RingStats {
    let mut stats = RingStats::default();
    let r_in2 = r_in * r_in;
    let r_out2 = r_out * r_out;
    for dy in -r_out..=r_out {
        for dx in -r_out..=r_out {
            let d2 = dx * dx + dy * dy;
            if d2 < r_in2 || d2 > r_out2 {
                continue;
            }
            stats.expected += 1;
            let px = center[0] + dx;
            let py = center[1] + dy;
            if px < 0 || py < 0 {
                continue;
            }
            let Some(pixel) = frame.get_pixel_checked(px as u32, py as u32) else {
                continue;
            };
            stats.total += 1;
            let green = is_halo_green(pixel.0);
            if green {
                stats.green += 1;
            }
            if dy < 0 {
                stats.north_total += 1;
                if green {
                    stats.north_green += 1;
                }
            } else if dy > 0 {
                stats.south_total += 1;
                if green {
                    stats.south_green += 1;
                }
            }
            if dx < 0 {
                stats.west_total += 1;
                if green {
                    stats.west_green += 1;
                }
            } else if dx > 0 {
                stats.east_total += 1;
                if green {
                    stats.east_green += 1;
                }
            }
        }
    }
    stats
}

fn non_green_outer_vertical(frame: &RgbaImage, center: Point, outer_y: i32) -> bool {
    let mut total = 0usize;
    let mut non_green = 0usize;
    for sy in [-outer_y, outer_y] {
        for dx in -2..=2 {
            let px = center[0] + dx;
            let py = center[1] + sy;
            if px < 0 || py < 0 {
                continue;
            }
            if let Some(pixel) = frame.get_pixel_checked(px as u32, py as u32) {
                total += 1;
                if !is_halo_green(pixel.0) {
                    non_green += 1;
                }
            }
        }
    }
    total > 0 && non_green * 2 >= total
}

fn frame_sides(frame: &RgbaImage, center: Point, pitch: Point) -> (u8, bool) {
    let mut sides = 0u8;
    let mut color = None;
    let mut consistent = true;
    for (axis, sign) in [(0, -1), (0, 1), (1, -1), (1, 1)] {
        if let Some(line) = edge(frame, center, pitch, axis, sign) {
            if color.is_some_and(|c| contrast(c, line) > 30) {
                consistent = false;
            }
            color = Some(line);
            sides += 1;
        }
    }
    (sides, consistent)
}

fn contrast(a: [u8; 4], b: [u8; 4]) -> u8 {
    a[0].abs_diff(b[0])
        .max(a[1].abs_diff(b[1]))
        .max(a[2].abs_diff(b[2]))
}

fn edge(frame: &RgbaImage, center: Point, pitch: Point, axis: usize, sign: i32) -> Option<[u8; 4]> {
    let normal = pitch[axis];
    let span = pitch[1 - axis] / 4;
    let inset = (normal / 10).max(2);
    let sample = |distance: i32, offset: i32| {
        let mut p = center;
        p[axis] += sign * distance;
        p[1 - axis] += offset;
        if p[0] < 0 || p[1] < 0 {
            return None;
        }
        frame
            .get_pixel_checked(p[0] as u32, p[1] as u32)
            .filter(|pixel| pixel[3] >= 224)
            .map(|pixel| pixel.0)
    };
    for distance in normal * 3 / 10..=normal * 11 / 20 {
        let Some(line) = sample(distance, 0) else {
            continue;
        };
        let min_ch = line[0].min(line[1]).min(line[2]);
        let max_ch = line[0].max(line[1]).max(line[2]);
        if min_ch < 200 || max_ch - min_ch > 30 {
            continue;
        }
        // A broad bright icon, a white swatch or a neighbor's flat edge
        // lacks contrast on both sides of the same thin line.
        let hits = (-span..=span)
            .filter(|&offset| {
                sample(distance, offset).is_some_and(|p| contrast(p, line) <= 24)
                    && [distance - inset, distance + inset]
                        .into_iter()
                        .all(|d| sample(d, offset).is_some_and(|p| contrast(p, line) >= 36))
            })
            .count();
        if hits * 5 >= (2 * span + 1) as usize * 4 {
            return Some(line);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn draw_rust_brush_halo(frame: &mut RgbaImage, cx: i32, cy: i32) {
        for dy in -22_i32..=22 {
            for dx in -22_i32..=22 {
                let d2 = dx * dx + dy * dy;
                if d2 <= 21 * 21 {
                    let px = (cx + dx) as u32;
                    let py = (cy + dy) as u32;
                    if d2 <= 13 * 13 {
                        frame.put_pixel(px, py, Rgba([255, 255, 255, 255]));
                    } else if d2 <= 20 * 20 {
                        frame.put_pixel(px, py, Rgba([115, 166, 69, 255]));
                    } else {
                        frame.put_pixel(px, py, Rgba([87, 125, 51, 255]));
                    }
                }
            }
        }
    }

    #[test]
    fn hard_brush_detects_real_green_circular_halo_and_rejects_other_slots() {
        let mut frame = RgbaImage::from_pixel(420, 100, Rgba([21, 21, 12, 255]));
        let third = vision::PixelPoint::new(156, 50);
        let pitch = 48.0;
        // Draw 7 white brush icons (slot #1 dim grey like real Rust).
        for slot in 0..7 {
            let cx = third.x as i32 + (slot - 2) * 48;
            let color = if slot == 0 {
                Rgba([96, 96, 95, 255])
            } else {
                Rgba([255, 255, 255, 255])
            };
            for dy in -9..=9 {
                for dx in -9..=9 {
                    if dx * dx + dy * dy <= 9 * 9 {
                        frame.put_pixel((cx + dx) as u32, (50 + dy) as u32, color);
                    }
                }
            }
        }
        assert!(!hard_brush(&frame, third, pitch));

        // Active slot #2 (default Soft Airbrush) must reject.
        let mut slot2 = frame.clone();
        draw_rust_brush_halo(&mut slot2, 108, 50);
        assert!(!hard_brush(&slot2, third, pitch));

        // Active slot #3 (Hard Brush) must pass.
        let mut slot3 = frame.clone();
        draw_rust_brush_halo(&mut slot3, 156, 50);
        assert!(hard_brush(&slot3, third, pitch));

        // Competing halo on slot #2 + #3 must reject.
        draw_rust_brush_halo(&mut slot3, 108, 50);
        assert!(!hard_brush(&slot3, third, pitch));

        // Flat green background without localized halo must reject.
        let flat_green = RgbaImage::from_pixel(420, 100, Rgba([115, 166, 69, 255]));
        assert!(!hard_brush(&flat_green, third, pitch));
    }

    #[test]
    fn square_brush_accepts_slot4_halo_and_rejects_slot3_halo() {
        let mut frame = RgbaImage::from_pixel(420, 100, Rgba([21, 21, 12, 255]));
        let third = vision::PixelPoint::new(156, 50);
        let pitch = 48.0;
        for slot in 0..7 {
            let cx = third.x as i32 + (slot - 2) * 48;
            let color = if slot == 0 {
                Rgba([96, 96, 95, 255])
            } else {
                Rgba([255, 255, 255, 255])
            };
            for dy in -9..=9 {
                for dx in -9..=9 {
                    if dx * dx + dy * dy <= 9 * 9 {
                        frame.put_pixel((cx + dx) as u32, (50 + dy) as u32, color);
                    }
                }
            }
        }
        assert!(!square_brush(&frame, third, pitch));

        // Slot #3 halo must fail square_brush.
        let mut slot3 = frame.clone();
        draw_rust_brush_halo(&mut slot3, 156, 50);
        assert!(!square_brush(&slot3, third, pitch));

        // Slot #4 halo (third.x + pitch = 204) must pass square_brush.
        let mut slot4 = frame.clone();
        draw_rust_brush_halo(&mut slot4, 204, 50);
        assert!(square_brush(&slot4, third, pitch));
        assert!(!hard_brush(&slot4, third, pitch));

        // Competing halo on slot #3 + #4 must fail.
        draw_rust_brush_halo(&mut slot4, 156, 50);
        assert!(!square_brush(&slot4, third, pitch));
    }

    #[test]
    fn swatch_handles_real_tattoo_white_frame_and_unframed_sign_palette() {
        // 1. Real 4x8 Tattoo Chair: 93x45 swatches with 3px gutter [21, 21, 12] and 3px white frame.
        let mut tat = RgbaImage::from_pixel(500, 450, Rgba([21, 21, 12, 255]));
        let mut tat_swatches = Vec::new();
        for r in 0..8 {
            for c in 0..4 {
                let x0 = 50 + c * 96;
                let y0 = 30 + r * 48;
                let color = match (r, c) {
                    (0, 0) => [34, 34, 38],
                    (0, 2) => [179, 183, 183],
                    (4, 3) => [13, 106, 42],
                    _ => [(40 + c * 50) as u8, (30 + r * 25) as u8, 90],
                };
                for y in y0..y0 + 45 {
                    for x in x0..x0 + 93 {
                        tat.put_pixel(x, y, Rgba([color[0], color[1], color[2], 255]));
                    }
                }
                tat_swatches.push(Swatch {
                    point: [x0 as i32 + 46, y0 as i32 + 22],
                    color,
                });
            }
        }
        assert!(!swatch(&tat, &tat_swatches, [0, 0], tat_swatches[0]));
        // Draw 3px pure white border around dark, mid, and light-grey swatches one at a time.
        for idx in [0usize, 2, 19] {
            let mut framed = tat.clone();
            let r = idx as u32 / 4;
            let c = idx as u32 % 4;
            let x0 = 50 + c * 96;
            let y0 = 30 + r * 48;
            for y in y0 - 3..y0 + 48 {
                for x in x0 - 3..x0 + 96 {
                    if x < x0 || x >= x0 + 93 || y < y0 || y >= y0 + 45 {
                        framed.put_pixel(x, y, Rgba([255, 255, 255, 255]));
                    }
                }
            }
            assert!(swatch(&framed, &tat_swatches, [0, 0], tat_swatches[idx]));
            let other = if idx == 0 { 19 } else { 0 };
            assert!(!swatch(&framed, &tat_swatches, [0, 0], tat_swatches[other]));
        }

        // 2. Real 4x16 Sign Editor: 93x25 swatches with 2-3px dark gaps and NO border.
        let mut sign = RgbaImage::from_pixel(500, 500, Rgba([21, 21, 12, 255]));
        let mut sign_swatches = Vec::new();
        for r in 0..16 {
            for c in 0..4 {
                let x0 = 50 + c * 96;
                let y0 = 20 + r * 27;
                let color = match (r, c) {
                    (0, 0) => [0, 0, 0],
                    (0, 3) => [255, 255, 255],
                    (4, 0) => [20, 48, 22],
                    (4, 2) => [56, 137, 27],
                    _ => [
                        (15 + c * 55) as u8,
                        (15 + r * 14) as u8,
                        (20 + r * 10) as u8,
                    ],
                };
                for y in y0..y0 + 25 {
                    for x in x0..x0 + 93 {
                        sign.put_pixel(x, y, Rgba([color[0], color[1], color[2], 255]));
                    }
                }
                sign_swatches.push(Swatch {
                    point: [x0 as i32 + 46, y0 as i32 + 12],
                    color,
                });
            }
        }
        for idx in [0usize, 3, 16, 18] {
            assert!(swatch(&sign, &sign_swatches, [0, 0], sign_swatches[idx]));
        }
        // Closed / blank editor must reject.
        let blank = RgbaImage::from_pixel(500, 500, Rgba([42, 41, 39, 255]));
        assert!(!swatch(&blank, &sign_swatches, [0, 0], sign_swatches[0]));
    }
}
