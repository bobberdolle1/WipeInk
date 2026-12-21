//! On a 2 px grid, adjacent equal-length runs of 4 or 5 px disks fill a
//! rectangle except for its four corner pixels. Keep that exact outline.

use image::RgbaImage;

use crate::plan::Stroke;

// Runs in dispatch order may alternate direction. Require consecutive lanes
// of one pigment; neither a hole nor a bend can be swallowed by a rectangle.
fn follows(a: &Stroke, b: &Stroke, axis: usize) -> bool {
    let cross = 1 - axis;
    a.color == b.color
        && b.start[cross] == b.end[cross]
        && a.start[cross].abs_diff(b.start[cross]) == 1
        && (a.start[axis] == b.start[axis] && a.end[axis] == b.end[axis]
            || a.start[axis] == b.end[axis] && a.end[axis] == b.start[axis])
}

/// Span between the first and last *centers*, in physical pixels. Emit in
/// perimeter order, then serpentine across the remaining interior.
fn fill_four(w: u32, h: u32, mut line: impl FnMut(u32, u32, u32, u32)) {
    // Widths 2, 4, 4, 2: the outermost column of a cap only reaches
    // the two rows straddling its center. Rails inset by one grid step
    // continue those columns exactly, with no off-grid translations.
    let bottom = h - h % 4;
    line(0, 0, w, 0);
    line(w, 2, w, bottom - 2);
    line(w, bottom, 0, bottom);
    line(0, bottom - 2, 0, 2);

    // Disjoint four-pixel strips meet both rails. Only pixels that already
    // had two coats can lie in both a strip and a rail.
    let mut x = 2;
    for y in (4..bottom).step_by(4) {
        line(x, y, w - x, y);
        x = w - x;
    }
    // A final half-strip needs its original caps. Keep it outside the frame.
    if bottom != h {
        if x == 2 {
            line(0, h, w, h);
        } else {
            line(w, h, 0, h);
        }
    }
}

fn fill_five(w: u32, h: u32, mut line: impl FnMut(u32, u32, u32, u32)) {
    // The first and last scanline of a horizontal drag fall one pixel short
    // at both ends. Side rails start three pixels in, closing just those gaps.
    line(0, 0, w, 0);
    line(w, 3, w, h - 3);
    line(w, h, 0, h);
    line(0, h - 3, 0, 3);

    // Inside the frame, each line covers a five-pixel strip and overlaps
    // the frame by three pixels at either cap. When the strip count doesn't
    // divide evenly, compare a parallel fill with turning the end band 90°.
    // Repeated concentric frames would put dark joints on both diagonals.
    let rows = h.div_ceil(5) - 1;
    let cols = w.div_ceil(5) - 1;
    let extra_y = h.next_multiple_of(5) - h;
    let extra_x = w.next_multiple_of(5) - w;
    // Keep an even number of full rows so both ends of a turned stroke
    // have the same sub-cell offset. Its remaining span must be nonnegative.
    let body = if extra_x == 0 { 0 } else { (h - 8) / 10 * 10 };
    let normal_hits = 6 * rows + extra_y * (w - 5);
    let turned_hits = 6 * (body / 5 + cols) + extra_x * (h - 5 - body);
    let turn = w >= 16
        && extra_y != 0
        && (body > 0 || extra_x == 0)
        && body / 5 + cols <= h / 2
        && turned_hits < normal_hits;
    let start = if turn { 5 } else { 5 - extra_y / 2 };
    for i in 0..if turn { body / 5 } else { rows } {
        let y = start + i * 5;
        if i % 2 == 0 {
            line(4, y, w - 4, y);
        } else {
            line(w - 4, y, 4, y);
        }
    }
    if turn {
        // At least three columns: distribute up to four excess pixels over
        // two gaps, keeping neighboring three-pixel caps disjoint.
        for i in 0..cols {
            let x = 5 + i * 5 - (2 * i).min(extra_x);
            if i % 2 == 0 {
                line(x, body + 4, x, h - 4);
            } else {
                line(x, h - 4, x, body + 4);
            }
        }
    }
}

/// Return the number of input runs replaced. Geometry is local to the block,
/// so both directions and either axis use exactly the same packing rules.
pub(super) fn pack(
    strokes: &[Stroke],
    regular: [u32; 2],
    diameter: u32,
    grid: &mut RgbaImage,
    prefix: &[Stroke],
    output: &mut Vec<Stroke>,
    remaining: &mut usize,
) -> usize {
    let first = strokes[0];
    let axis = usize::from(first.start[1] != first.end[1]);
    let cross = 1 - axis;
    let span = first.start[axis].abs_diff(first.end[axis]);
    if span < 4 || first.start[axis].max(first.end[axis]) >= regular[axis] {
        return 0;
    }
    // Never make a rail longer than the original legal drag.
    let rows = 1 + strokes
        .windows(2)
        .take(span as usize)
        .take_while(|ab| follows(&ab[0], &ab[1], axis))
        .count();
    if rows < 5 {
        return 0;
    }
    let last = strokes[rows - 1];
    let depth = rows as u32 - 1;
    let top = first.start[cross].min(last.start[cross]);
    if first.start[cross].abs_diff(last.start[cross]) != depth || top + depth >= regular[cross] {
        return 0;
    }
    let width = grid.width() as usize;
    let grid = grid.as_mut().as_chunks_mut::<4>().0;
    let left = first.start[axis].min(first.end[axis]);
    let oriented = |x, y| if axis == 0 { [x, y] } else { [y, x] };
    let index = |x, y| {
        let [u, v] = oriented(left + x, top + y);
        v as usize * width + u as usize
    };
    output.extend_from_slice(prefix);
    let base = output.len();
    let mut begin = 0;
    // At crossings, a preceding block has already covered the full width of
    // this one. Omit those columns only when the two remaining caps cannot
    // touch. Short fragments and half-covered columns stay in their block.
    let mut gap = 0;
    for i in 0..=span + 1 {
        if i <= span && (0..=depth).all(|y| grid[index(i, y)][3] == 0) {
            continue;
        }
        let end = if i > span {
            i
        } else if i - gap >= 2 && gap >= begin + 5 && span + 1 - i >= 5 {
            gap
        } else {
            gap = i + 1;
            continue;
        };
        let w = 2 * (end - begin - 1);
        let h = 2 * depth;
        let point = |x, y| {
            let x = if first.start[axis] > first.end[axis] {
                w - x
            } else {
                x
            };
            let y = if first.start[cross] > last.start[cross] {
                h - y
            } else {
                y
            };
            oriented(2 * (left + begin) + x, 2 * top + y)
        };
        let line = |x, y, u, v| {
            let a = point(x, y);
            let b = point(u, v);
            // Opposite edges are symmetric about an integer center: both
            // endpoints need the same 0/1 px translation, preserving length.
            debug_assert_eq!(a.map(|n| n % 2), b.map(|n| n % 2));
            output.push(Stroke {
                start: a.map(|n| n / 2),
                end: b.map(|n| n / 2),
                offset_px: a.map(|n| (n % 2) as u8),
                ..first
            });
        };
        match diameter {
            4 => fill_four(w, h, line),
            5 => fill_five(w, h, line),
            _ => unreachable!(),
        }
        if output.len() - base > rows + *remaining {
            output.truncate(base - prefix.len());
            return 0;
        }
        begin = i;
        gap = i + 1;
    }
    *remaining -= (output.len() - base).saturating_sub(rows);
    for y in 0..=depth {
        for x in 0..=span {
            grid[index(x, y)] = [0; 4];
        }
    }
    rows
}
