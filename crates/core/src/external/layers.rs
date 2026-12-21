//! Preserve each pigment's full physical footprint. Tile dense bands when
//! possible, then shorten irregular runs where adjacent ink already covers them.

mod bands;

use std::time::Instant;

use image::RgbaImage;

use super::Mapping;
use crate::plan::{MAX_STROKES, Plan, PlanError};

/// The narrowest scanline of a disk must span at least a grid step. Then a
/// continuous sweep is exactly the union of stamps on its lattice centers.
/// In doubled pixel coordinates the outer row is d-1 from the center.
fn covers_step(diameter: u32, pitch: u32) -> bool {
    let half_chord = (2 * u64::from(diameter) - 1).isqrt() as u32;
    let cap_width = half_chord + u32::from(half_chord % 2 != diameter % 2);
    pitch <= diameter / 2 && pitch <= cap_width
}

/// `grid` starts as the mask-clipped ink target. A removed center is immediately
/// invalidated so that subsequent cuts can never rely on a mutual dependency.
pub(super) fn reduce(
    plan: &mut Plan,
    mut grid: RgbaImage,
    mapping: Mapping,
    diameter: u32,
    limit: usize,
) -> Result<Option<RgbaImage>, PlanError> {
    let pitch = mapping.pitch();
    let [width, height] = mapping.size();
    if width < 3 || height < 3 || !covers_step(diameter, pitch) || plan.metrics.missed_pixels != 0 {
        return Ok(None);
    }
    let started = Instant::now();
    let mut remaining = limit.min(MAX_STROKES).saturating_sub(plan.strokes.len());
    // Splitting costs another press/release. Keep short interior bridges;
    // a cut at either end needs no extra stroke. The new caps cannot touch.
    let split_min = (2 * u64::from(diameter)).div_ceil(u64::from(pitch));
    // Keep both endpoints of any shortened final interval. A shorter step
    // cannot be relied on for the full extension of a rounded cap.
    let regular = [0, 1].map(|i| mapping.size()[i] - u32::from(mapping.last_step_trim[i] > 0));
    let mut pieces = Vec::new();
    let mut unchanged = 0;
    for (n, &stroke) in plan.strokes.iter().enumerate() {
        if n < unchanged {
            continue;
        }
        if matches!(diameter, 4 | 5) && pitch == 2 {
            let rows = bands::pack(
                &plan.strokes[n..],
                regular,
                diameter,
                &mut grid,
                &plan.strokes[unchanged..n],
                &mut pieces,
                &mut remaining,
            );
            if rows > 0 {
                unchanged = n + rows;
                continue;
            }
        }
        let axis = usize::from(stroke.start[1] != stroke.end[1]);
        let cross = stroke.start[1 - axis];
        if cross == 0 || cross + 1 >= regular[1 - axis] {
            continue;
        }
        let pixels = grid.as_mut().as_chunks_mut::<4>().0;
        let (along, across) = if axis == 0 {
            (1, width as usize)
        } else {
            (width as usize, 1)
        };
        let start = stroke.start[axis];
        let end = stroke.end[axis];
        let len = start.abs_diff(end) + 1;
        let pos = |i| if start <= end { start + i } else { start - i };
        let index = |i| pos(i) as usize * along + cross as usize * across;
        let segment = |begin, end| {
            let mut s = stroke;
            s.start[axis] = pos(begin);
            s.end[axis] = pos(end - 1);
            s
        };

        // Walk in dispatch order, including reversed runs. The sentinel at
        // `len` closes a covered suffix. Copy untouched runs only after a cut.
        let mut begin = 0;
        let mut gap = 0;
        for i in 0..=len {
            if i < len && pos(i) != 0 && pos(i) + 1 < regular[axis] {
                let k = index(i);
                // Both flanks reach the center (pitch <= radius). One extra
                // stamp at each end of each flank covers the rounded edges.
                if [k - across, k + across].into_iter().all(|j| {
                    pixels[j] == stroke.color
                        && pixels[j - along] == stroke.color
                        && pixels[j + along] == stroke.color
                }) {
                    continue;
                }
            }
            let split = gap > begin && i < len;
            if i > gap && (!split || (u64::from(i - gap) >= split_min && remaining > 0)) {
                if begin == 0 {
                    if pieces.is_empty() {
                        pieces.reserve(plan.strokes.len());
                    }
                    pieces.extend_from_slice(&plan.strokes[unchanged..n]);
                    unchanged = n + 1;
                }
                if gap > begin {
                    pieces.push(segment(begin, gap));
                }
                remaining -= usize::from(split);
                for v in gap..i {
                    pixels[index(v)] = [0; 4];
                }
                begin = i;
            }
            gap = i + 1;
        }
        if begin > 0 && begin < len {
            pieces.push(segment(begin, len));
        }
    }
    if unchanged == 0 {
        plan.metrics.planning_time += started.elapsed();
        return Ok(None);
    }
    pieces.extend_from_slice(&plan.strokes[unchanged..]);
    plan.replace_detail_runs(pieces, grid, started).map(Some)
}

#[cfg(test)]
mod tests;
