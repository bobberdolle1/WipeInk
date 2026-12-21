use super::{
    BrushSliderDetection, EditorKind, MIN_ALPHA, PixelPoint, PixelRect, RgbaImage, at_fraction,
    detect_brush_row, detect_sign_canvas, detect_undo_tool, rgb, rgb_chroma, rgb_delta,
    slider_candidates,
};

/// Rust Sign Editor's custom color controls. All coordinates are screenshot-local.
#[derive(Clone, Copy, Debug)]
pub struct SignPicker {
    pub field: PixelPoint,
    /// Selection tint spans the input, not a cursor or a few individual glyphs.
    pub text_selected: bool,
    pub sample: PixelPoint,
    /// Committed HEX value on tone-mapped displays, preview RGB otherwise.
    /// A selected field is never a committed color.
    pub color: [u8; 3],
    pub tone_mapped: bool,
    pub slider: BrushSliderDetection,
    pub hard_brush_tool: PixelPoint,
    pub brush_pitch: f32,
    pub sign_canvas: Option<PixelRect>,
    pub undo_tool: Option<PixelPoint>,
    /// Saturation/value square, hue strip, color preview and HEX input only.
    pub bounds: PixelRect,
}

/// Detects the custom color mode independently of the fixed swatch grid.
pub fn detect_sign_picker(image: &RgbaImage) -> Option<SignPicker> {
    let mut picker = detect_sign_picker_controls(image)?;
    let sidebar = picker.bounds.left - scaled(picker.bounds.height(), 37);
    picker.sign_canvas = detect_sign_canvas(image, sidebar);
    picker.undo_tool = detect_undo_tool(image, sidebar, EditorKind::SignEditor);
    Some(picker)
}

/// Validates the live picker and brush controls without segmenting the canvas or
/// toolbar. `sign_canvas` and `undo_tool` are always `None` on this fast path.
pub fn detect_sign_picker_controls(image: &RgbaImage) -> Option<SignPicker> {
    let (hue, tone_mapped) = hue_strip(image)?;
    // Layout units relative to the measured 234-unit hue strip, not screen resolution.
    let s = |n| scaled(hue.height(), n);
    let left = hue.left.checked_sub(hue.height() + s(3))?;
    let right = hue.right + s(71);
    let sidebar = left.checked_sub(s(37))?;
    if right + s(10) >= image.width() || image.width() - right > hue.height() / 2 {
        return None;
    }
    let bounds = PixelRect::new(left, hue.top, right, hue.bottom);
    let preview = PixelRect::new(hue.right + s(3), hue.top, right, hue.top + s(178));
    let input = PixelRect::new(preview.left, hue.top + s(181), right, hue.bottom);
    let sample = center(preview);
    let observed = rgb(image.get_pixel(sample.x, sample.y).0);
    if !uniform_preview(image, preview, observed) || !sign_tools(image, bounds) {
        return None;
    }
    let text_selected = hex_input(image, input)?;
    // The preview clips several pale inks to identical white on an HDR desktop.
    // Require an independent reading of all six digits, not a wider RGB match.
    let color = if tone_mapped && !text_selected {
        let code = read_hex(image, input)?;
        for (byte, seen) in code.into_iter().zip(observed) {
            let projected = (u16::from(byte) * 111 / 100).min(255) as u8;
            if seen.abs_diff(projected) > 40 {
                return None;
            }
        }
        code
    } else {
        observed
    };
    let square = PixelRect::new(left, hue.top, left + hue.height(), hue.bottom);
    if !saturation_value_square(image, square, color, tone_mapped, text_selected) {
        return None;
    }

    // Only the complete Size / Spacing / Opacity stack qualifies. Never promote
    // another slider to Size when the top track is obscured or absent.
    let region = PixelRect::new(left, hue.top - s(220), right, hue.top - s(76));
    let tracks = slider_candidates(image, region, s(165), s(38));
    let [size, spacing, opacity] = tracks.as_slice() else {
        return None;
    };
    for (track, offset) in [(size, 204), (spacing, 162), (opacity, 120)] {
        let b = track.bounds;
        if b.left.abs_diff(left + s(111)) > s(8)
            || b.width().abs_diff(s(188)) > s(9)
            || b.top.abs_diff(hue.top - s(offset)) > s(8)
            || b.height().abs_diff(s(30)) > s(6)
        {
            return None;
        }
    }
    let (hard_brush_tool, brush_pitch) = detect_brush_row(image, sidebar, Some(size.bounds.top))?;
    if hard_brush_tool.x.abs_diff(left + s(119)) > s(9)
        || hard_brush_tool.y.abs_diff(hue.top - s(240)) > s(9)
        || (brush_pitch - s(48) as f32).abs() > s(5) as f32
    {
        return None;
    }
    Some(SignPicker {
        field: center(input),
        text_selected,
        sample,
        color,
        tone_mapped,
        slider: *size,
        hard_brush_tool,
        brush_pitch,
        sign_canvas: None,
        undo_tool: None,
        bounds,
    })
}

fn scaled(height: u32, units: u32) -> u32 {
    ((u64::from(height) * u64::from(units) + 117) / 234) as u32
}

fn center(rect: PixelRect) -> PixelPoint {
    PixelPoint::new(rect.left + rect.width() / 2, rect.top + rect.height() / 2)
}

fn hue_strip(image: &RgbaImage) -> Option<(PixelRect, bool)> {
    let (w, h) = image.dimensions();
    let mut found = None;
    let min_height = 90.max(h / 9);
    let end = h - h / 10;
    // The white hue arrows overlap the edges but leave the middle third clear.
    for x in (w.saturating_sub(h / 4)..w).step_by((h / 200).max(1) as usize) {
        let saturated = |y| {
            let p = image.get_pixel(x, y).0;
            p[3] >= MIN_ALPHA && rgb_chroma(rgb(p)) >= 225
        };
        let mut start = h / 4;
        while end - start > min_height {
            // Every possible run starting in this block must cross its last
            // pixel. Skip empty blocks, but verify every pixel of a candidate.
            let probe = start + min_height - 1;
            if !saturated(probe) {
                start = probe + 1;
                continue;
            }
            let mut top = probe;
            while top > start && saturated(top - 1) {
                top -= 1;
            }
            let mut bottom = probe + 1;
            while bottom < end && saturated(bottom) {
                bottom += 1;
            }
            if bottom == end {
                break;
            }
            if (min_height..=h / 3).contains(&(bottom - top))
                && let Some(strip) = rainbow(image, x, top, bottom)
            {
                if found.is_some_and(|other| other != strip) {
                    return None;
                }
                found = Some(strip);
            }
            start = bottom + 1;
        }
    }
    found
}

fn rainbow(image: &RgbaImage, x: u32, top: u32, bottom: u32) -> Option<(PixelRect, bool)> {
    const CYCLE: [[u8; 3]; 13] = [
        [255, 0, 0],
        [255, 0, 128],
        [255, 0, 255],
        [128, 0, 255],
        [0, 0, 255],
        [0, 128, 255],
        [0, 255, 255],
        [0, 255, 128],
        [0, 255, 0],
        [128, 255, 0],
        [255, 255, 0],
        [255, 128, 0],
        [255, 0, 0],
    ];
    let height = bottom - top;
    // Gamut expansion clips the yellow-green midpoint to pure green. Check the
    // whole transformed cycle, including the late transition back to yellow.
    let at = |i: u32| rgb(image.get_pixel(x, top + (height - 1) * i / 24).0);
    let tone_mapped = rgb_delta(at(18), [0, 255, 0]) <= 20;
    if tone_mapped && rgb_delta(at(19), [193, 255, 0]) > 35 {
        return None;
    }
    for (i, standard) in CYCLE.into_iter().enumerate() {
        let expected = match (tone_mapped, i) {
            (true, 3) => [158, 0, 255],
            (true, 9) => [0, 255, 0],
            _ => standard,
        };
        if rgb_delta(at(2 * i as u32), expected) > 26 {
            return None;
        }
    }
    // A selector can interrupt one of the three horizontal spans.
    let mut spans = [1, 2, 3].map(|i| {
        let y = top + height * i / 4;
        let color = rgb(image.get_pixel(x, y).0);
        let matches = |xx| {
            let p = image.get_pixel(xx, y).0;
            p[3] >= MIN_ALPHA && rgb_delta(rgb(p), color) <= 5
        };
        let mut left = x;
        let mut right = x + 1;
        while left > 0 && matches(left - 1) {
            left -= 1;
        }
        while right < image.width() && matches(right) {
            right += 1;
        }
        (left, right)
    });
    spans.sort_unstable();
    let (left, right) = spans[1];
    let width = right - left;
    if (spans[0] != spans[1] && spans[1] != spans[2])
        || width.abs_diff(scaled(height, 37)) > scaled(height, 5)
        || x.abs_diff(left + width / 2) > width / 6
    {
        return None;
    }
    Some((PixelRect::new(left, top, right, bottom), tone_mapped))
}

fn uniform_preview(image: &RgbaImage, rect: PixelRect, color: [u8; 3]) -> bool {
    // An absent preview can be just as flat as a very dark selection.
    let mut distinct = false;
    for y in 0..15 {
        let row = rect.top + rect.height() * (2 * y + 1) / 30;
        let outside = image.get_pixel(rect.right + rect.width() / 8, row).0;
        distinct |= outside[3] >= MIN_ALPHA && rgb(outside) != color;
        for x in 0..7 {
            let p = at_fraction(image, rect, [x, y], [7, 15]);
            if p[3] < MIN_ALPHA || rgb(p) != color {
                return false;
            }
        }
    }
    distinct
}

fn saturation_value_square(
    image: &RgbaImage,
    square: PixelRect,
    color: [u8; 3],
    tone_mapped: bool,
    text_selected: bool,
) -> bool {
    // In HSV, max(RGB) = V and min(RGB) = V * (1 - S), independently
    // of the current hue. Allow one probe under the movable crosshair.
    let mut misses = 0;
    let chroma = rgb_chroma(color);
    let low = color[0].min(color[1]).min(color[2]);
    for y in 0..5 {
        let value = (9 - 2 * y) * 255 / 10;
        // Only the two brightest rows clip. The other fifteen samples retain
        // their ordinary value, saturation and hue constraints.
        let clipped = tone_mapped && y < 2;
        let peak = if clipped { value * 111 / 100 } else { value };
        for x in 0..5 {
            let floor = value * (9 - 2 * x) / 10;
            let p = at_fraction(image, square, [x, y], [5, 5]);
            let [r, g, b] = rgb(p);
            if p[3] < MIN_ALPHA
                || r.max(g).max(b).abs_diff(peak as u8) > 18
                || r.min(g).min(b).abs_diff(floor as u8) > if clipped { 75 } else { 18 }
                || (chroma >= 40
                    && !clipped
                    && !(tone_mapped && text_selected)
                    && (0..3).any(|i| {
                        let hue = u32::from(color[i] - low);
                        let expected = floor + (value - floor) * hue / u32::from(chroma);
                        p[i].abs_diff(expected as u8) > 24
                    }))
            {
                misses += 1;
                if misses > 1 {
                    return false;
                }
            }
        }
    }
    true
}

fn hex_input(image: &RgbaImage, rect: PixelRect) -> Option<bool> {
    // Dark padding and a centered row of light glyphs. Do not depend on the
    // background between glyphs, which changes when text is selected.
    for y in [1, 6] {
        for x in 0..6 {
            let [r, g, b, a] = at_fraction(image, rect, [x, y], [6, 8]);
            if a < MIN_ALPHA || !(24..=90).contains(&r) || rgb_chroma([r, g, b]) > 8 {
                return None;
            }
        }
    }
    let mut ink = [0; 3];
    let mut tint = [0; 3];
    for y in rect.top + rect.height() / 3..rect.bottom - rect.height() / 3 {
        for x in rect.left..rect.right {
            let [r, g, b, a] = image.get_pixel(x, y).0;
            let third = ((x - rect.left) * 3 / rect.width()) as usize;
            if a >= MIN_ALPHA
                && b >= 195
                && b.saturating_sub(g) >= 22
                && g.saturating_sub(r) >= 18
                && r >= 110
            {
                tint[third] += 1_u64;
            } else if a >= MIN_ALPHA && r.min(g).min(b) >= 135 && rgb_chroma([r, g, b]) < 65 {
                ink[third] += 1_u64;
            }
        }
    }
    ink.iter()
        .all(|&n| n * 180 >= rect.area() && n * 12 < rect.area())
        .then(|| tint.iter().all(|&n| n * 32 >= rect.area()))
}

/// Segment the single centered `#RRGGBB` line. Ignore the very top and
/// bottom when splitting columns: neighboring A's can touch at the baseline.
fn read_hex(image: &RgbaImage, input: PixelRect) -> Option<[u8; 3]> {
    // Thresholding can join adjacent stems. Never resolve competing
    // readings by choosing the desired ink.
    let mut result = None;
    let mut previous_boxes: Option<[PixelRect; 7]> = None;
    for threshold in [120, 110, 130, 140, 150] {
        // Only revisit soft side columns on a short line that already split
        // into seven glyphs. A dim fragment must not supply a missing digit.
        if threshold == 110 && previous_boxes.as_ref().is_none_or(|b| b[0].height() >= 12) {
            continue;
        }
        let Some(boxes) = glyph_boxes(image, input, threshold) else {
            continue;
        };
        if previous_boxes == Some(boxes) {
            continue;
        }
        previous_boxes = Some(boxes);
        let Some(code) = decode_hex_line(image, boxes) else {
            continue;
        };
        if result.is_some_and(|previous| previous != code) {
            return None;
        }
        result = Some(code);
    }
    result
}

fn decode_hex_line(image: &RgbaImage, boxes: [PixelRect; 7]) -> Option<[u8; 3]> {
    let [prefix, digits @ ..] = &boxes;
    if hex_glyph(image, *prefix)? != 16 {
        return None;
    }
    let mut result = [0; 3];
    for (byte, &[high, low]) in result.iter_mut().zip(digits.as_chunks::<2>().0) {
        let high = hex_glyph(image, high)?;
        let low = hex_glyph(image, low)?;
        if high >= 16 || low >= 16 {
            return None;
        }
        *byte = high << 4 | low;
    }
    Some(result)
}

fn glyph_boxes(image: &RgbaImage, input: PixelRect, threshold: u8) -> Option<[PixelRect; 7]> {
    let bright = |x, y, level| {
        let [r, g, b, a] = image.get_pixel(x, y).0;
        a >= MIN_ALPHA && r.min(g).min(b) >= level
    };
    // Softer edges can widen the glyph but cannot establish its height.
    let row_level = threshold.max(120);
    let mut rows = (input.top..input.bottom)
        .filter(|&y| (input.left..input.right).any(|x| bright(x, y, row_level)));
    let top = rows.next()?;
    let bottom = rows.next_back()? + 1;
    let height = bottom - top;
    if height < 10 || !(input.height() / 6..=input.height() / 3).contains(&height) {
        return None;
    }
    // Leave the horizontal bars of C and 0 connected at 10-12 px.
    let inset = (height / 8).max(1);
    let occupied = |x| (top + inset..bottom - inset).any(|y| bright(x, y, threshold));
    let mut x = input.left;
    let mut boxes = [PixelRect::default(); 7];
    for rect in &mut boxes {
        while x < input.right && !occupied(x) {
            x += 1;
        }
        let start = x;
        while x < input.right && occupied(x) {
            x += 1;
        }
        if !(height / 4..=height).contains(&(x - start)) {
            return None;
        }
        *rect = PixelRect::new(start, top, x, bottom);
    }
    (!(x..input.right).any(occupied)).then_some(boxes)
}

/// Two-bit coverage per cell, 6x8 in reading order starting at the low bits.
/// Reference shapes for 0-9, A-F, #. Compare the soft edges too: the holes
/// alone cannot distinguish 0 from D or 8 from B.
fn hex_glyph(image: &RgbaImage, rect: PixelRect) -> Option<u8> {
    const SHAPES: [u128; 17] = [
        0x2f8badf5ef5ef5ef5ebae2f8,
        0xa80fc0fc0fc0fc0fd5ffea50,
        0xaaaabe0b82e0780b4abae2f8,
        0x2f8baef45b906e4b45bae2f9,
        0x6807d5fff7de7e87f47e06c0,
        0x2f8baeb45b447fe06d56dbfd,
        0x2a4badf1ef5f7fe16e17d2e4,
        0x0280780f41e02d0780b95bfe,
        0x2f8baeb5f7ae6fdb5ebae2f8,
        0x0682e4794bfdb5eb5f7ae2f8,
        0x90af5ebfe7ad3a82f81f40a0,
        0x2aabaff5fbaf7efb5fbaf2be,
        0x2a4baea0e00f00fa0fbae2f8,
        0x1aa7efb4bf4bf4bb4b7ef1bf,
        0xaaaaaf01f56f6bf01f6afbfe,
        0x01e01f01f6bf6af01f6afbfe,
        0x0990a96ee6e96a9bfe274664,
    ];
    let mut cells = [0.0; 48];
    for y in 0..32 {
        for x in 0..24 {
            let [r, g, b, alpha] = at_fraction(image, rect, [x, y], [24, 32]);
            if alpha < MIN_ALPHA {
                return None;
            }
            cells[(y / 4 * 6 + x / 4) as usize] += f32::from(r.min(g).min(b));
        }
    }
    for cell in &mut cells {
        *cell = ((*cell / 16.0 - 38.0) / 205.0).clamp(0.0, 1.0) * 3.0;
    }
    // A one-pixel shift can move the holes without changing the straight
    // left stem (B, D) or the middle bar (8, B). Rule out contradictory
    // shapes only; ambiguous coverage still needs a clear score margin.
    let stem = (cells[0] + cells[42]) / 2.0;
    // A softened corner can look like a vertical stem. Compare both lobes
    // with the corners and the waist: 0 rounds off, 8 also narrows halfway.
    let side = (cells[12] + cells[30]) / 2.0;
    let waist = (cells[18] + cells[24]) / 2.0;
    let curvature = side - stem + (side - waist).max(0.0);
    let bar = (cells[20] + cells[21] + cells[26] + cells[27]) / 4.0;
    // A 9 is open at lower left, a 6 at upper right. Their loops can
    // otherwise resemble a zero when the glyph is only eight pixels wide.
    let lower_left = cells[30].max(cells[31]);
    let upper_right = cells[16].max(cells[17]);
    let mut best = f32::INFINITY;
    let mut next = f32::INFINITY;
    let mut rejected = f32::INFINITY;
    let mut digit = 0;
    for (i, mut shape) in SHAPES.into_iter().enumerate() {
        let conflict = (matches!(i, 0 | 8) && (stem > 1.5 || curvature < 0.8))
            || (matches!(i, 0xb | 0xd) && (stem < 1.2 || curvature > 1.15))
            || (matches!(i, 0 | 0xd) && bar > 1.75)
            || (matches!(i, 8 | 0xb) && bar < 1.25)
            || (matches!(i, 0 | 8 | 0xb | 0xd) && lower_left.min(upper_right) < 1.5)
            || (i == 9 && lower_left > 2.0)
            || (i == 6 && upper_right > 2.0);
        if conflict && rect.width() != 5 {
            continue;
        }
        let mut error = 0.0;
        for &cell in &cells {
            error += (cell - (shape & 3) as f32).powi(2);
            shape >>= 2;
        }
        if conflict {
            rejected = rejected.min(error);
        } else if error < best {
            next = best;
            best = error;
            digit = i as u8;
        } else {
            next = next.min(error);
        }
    }
    // At five columns even the discarded shapes must lose by a wide margin.
    // Never infer a rounded corner vs a straight stem from a repeated column.
    if rect.width() == 5 && digit != 1 {
        return (!matches!(digit, 0 | 8 | 0xb | 0xd)
            && best < 0.5 * 48.0
            && next.min(rejected) - best > 0.2 * 48.0)
            .then_some(digit);
    }
    let min_width = if digit == 1 { 4 } else { 6 };
    if rect.width() < min_width || best >= 0.62 * 48.0 || next - best <= 0.08 * 48.0 {
        return None;
    }
    // With fewer than two source rows per cell, a soft corner can disappear
    // into the top or bottom row. Veto a doubtful winner; never promote the
    // runner-up. A single loop also needs a clear center and two closed sides.
    if rect.height() < 16 && matches!(digit, 0 | 8 | 0xb | 0xd) {
        if matches!(digit, 0 | 0xd) && (bar > 1.0 || lower_left.min(upper_right) < 2.0) {
            return None;
        }
        let edge = |x| {
            let (mut low, mut high) = (255, 0);
            for y in rect.top + 1..rect.bottom - 1 {
                let [r, g, b, a] = image.get_pixel(x, y).0;
                if a < MIN_ALPHA {
                    return None;
                }
                let ink = r.min(g).min(b);
                low = low.min(ink);
                high = high.max(ink);
            }
            Some((low, high))
        };
        let (low, high) = edge(rect.left)?;
        if matches!(digit, 0 | 8) {
            if high - low < 32 {
                return None;
            }
        } else {
            // B/D need a straight stem, including its antialiased fringe.
            // A full-contrast step can hide a clipped bowl of 0 or 8.
            let (outside, fringe) = edge(rect.left.checked_sub(1)?)?;
            if high - low > 12 || fringe - outside > 40 || high.saturating_sub(outside) >= 205 {
                return None;
            }
        }
    }
    Some(digit)
}

fn sign_tools(image: &RgbaImage, bounds: PixelRect) -> bool {
    let s = |n| scaled(bounds.height(), n);
    if bounds.top < s(390) {
        return false;
    }
    // Sign has a red Trash button followed by green Load, and three tools
    // centered over the seven brushes. Tattoo has no Trash and five tools.
    for y in [s(40), s(80)] {
        let [r, g, b, a] = image.get_pixel(s(40), y).0;
        if a < MIN_ALPHA || r < 140 || r.saturating_sub(g.max(b)) < 65 {
            return false;
        }
        let [r, g, b, a] = image.get_pixel(s(136), y).0;
        if a < MIN_ALPHA || g < 100 || g <= r || g.saturating_sub(b) < 35 {
            return false;
        }
    }
    let y = bounds.top - s(375);
    let radius = s(12);
    for slot in 0..5 {
        let x = bounds.left + s(71 + slot * 48);
        let mut ink = 0;
        for yy in y - radius..y + radius {
            for xx in x - radius..x + radius {
                let [r, g, b, a] = image.get_pixel(xx, yy).0;
                if a >= MIN_ALPHA && r.min(g).min(b) >= 165 {
                    ink += 1;
                }
            }
        }
        if (1..=3).contains(&slot) {
            if ink < radius * radius / 3 {
                return false;
            }
        } else if ink > 0 {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, imageops};

    const BG: [u8; 3] = [21, 21, 12];
    const INK: [u8; 3] = [235, 230, 220];
    const TRACK: [u8; 3] = [71, 83, 53];

    fn fill(image: &mut RgbaImage, x: u32, y: u32, w: u32, h: u32, [r, g, b]: [u8; 3]) {
        for yy in y..y + h {
            for xx in x..x + w {
                image.put_pixel(xx, yy, Rgba([r, g, b, 255]));
            }
        }
    }

    fn strip(image: &mut RgbaImage, top: u32) {
        for y in 0..117 {
            let phase = y * 6;
            let t = (phase % 116 * 255 / 116) as u8;
            let color = match phase / 116 {
                0 => [255, 0, t],
                1 => [255 - t, 0, 255],
                2 => [0, t, 255],
                3 => [0, 255, 255 - t],
                4 => [t, 255, 0],
                _ => [255, if y == 116 { 0 } else { 255 - t }, 0],
            };
            fill(image, 887, top + y, 19, 1, color);
        }
    }

    fn fixture() -> RgbaImage {
        let mut frame = RgbaImage::from_pixel(960, 540, Rgba([21, 21, 12, 255]));
        fill(&mut frame, 200, 170, 225, 205, [160, 155, 140]);
        fill(&mut frame, 12, 12, 36, 36, [175, 55, 37]);
        for i in 1..8 {
            fill(&mut frame, 12 + i * 48, 12, 36, 36, [115, 140, 70]);
        }
        for i in 0..3 {
            fill(&mut frame, 823 + i * 24, 93, 10, 10, INK);
            fill(&mut frame, 824, 184 + i * 21, 94, 15, TRACK);
        }
        for i in 0..7 {
            fill(&mut frame, 775 + i * 24, 161, 10, 10, INK);
        }
        for y in 0..117 {
            let v = (116 - y) * 255 / 116;
            for x in 0..117 {
                let t = (v * (116 - x) / 116) as u8;
                frame.put_pixel(768 + x, 286 + y, Rgba([v as u8, t, t, 255]));
            }
        }
        strip(&mut frame, 286);
        fill(&mut frame, 908, 286, 34, 89, [255, 64, 64]);
        fill(&mut frame, 908, 377, 34, 26, [34; 3]);
        for i in 0..7 {
            fill(&mut frame, 912 + i * 4, 387, 2, 6, INK);
        }
        frame
    }

    #[test]
    fn locates_controls_without_promoting_spacing_to_size() {
        let mut frame = fixture();
        let picker = detect_sign_picker(&frame).unwrap();
        assert_eq!(picker.color, [255, 64, 64]);
        assert!(!picker.text_selected);
        assert_eq!(picker.sample, PixelPoint::new(925, 330));
        assert_eq!(picker.field, PixelPoint::new(925, 390));
        assert_eq!(picker.bounds, PixelRect::new(768, 286, 942, 403));
        assert_eq!(picker.slider.bounds, PixelRect::new(824, 184, 918, 199));
        assert_eq!(picker.hard_brush_tool, PixelPoint::new(828, 166));
        assert_eq!(picker.brush_pitch, 24.0);
        assert_eq!(picker.undo_tool, Some(PixelPoint::new(174, 30)));
        let canvas = picker.sign_canvas.unwrap();
        assert!(canvas.left < 210 && canvas.right > 415);
        fill(&mut frame, 824, 184, 94, 15, BG);
        assert!(detect_sign_picker_controls(&frame).is_none());
    }

    #[test]
    fn supports_dark_preview_selector_arrows_and_selected_text_at_double_scale() {
        let mut frame = fixture();
        fill(&mut frame, 908, 286, 34, 89, [22, 16, 18]);
        fill(&mut frame, 887, 341, 5, 6, INK);
        fill(&mut frame, 901, 341, 5, 6, INK);
        fill(&mut frame, 910, 386, 30, 8, [149, 183, 226]);
        for i in 0..7 {
            fill(&mut frame, 912 + i * 4, 387, 2, 6, INK);
        }
        let large = imageops::resize(&frame, 1920, 1080, imageops::FilterType::Nearest);
        let picker = detect_sign_picker_controls(&large).unwrap();
        assert_eq!(picker.color, [22, 16, 18]);
        assert!(picker.text_selected);
        assert!(picker.field.x.abs_diff(1850) <= 1 && picker.field.y.abs_diff(780) <= 1);
        assert_eq!(picker.hard_brush_tool, PixelPoint::new(1656, 332));
    }

    #[test]
    fn sdr_picker_stays_right_anchored_when_the_viewport_widens() {
        // Render the preview at whole 1080p units before resizing. Doubling
        // 540p's rounded gutter adds two pixels to the expected position at 4K.
        let mut source = imageops::resize(&fixture(), 1920, 1080, imageops::FilterType::Nearest);
        fill(&mut source, 1815, 572, 68, 178, [255, 246, 246]);
        fill(&mut source, 1815, 753, 68, 53, [34; 3]);
        for i in 0..7 {
            fill(&mut source, 1823 + i * 8, 774, 4, 12, INK);
        }
        for (w, h) in [
            (1280, 720),
            (1920, 1080),
            (2560, 1440),
            (3440, 1440),
            (3840, 2160),
        ] {
            let scaled_w = h * 16 / 9;
            let mut frame = imageops::resize(&source, scaled_w, h, imageops::FilterType::Nearest);
            if w > scaled_w {
                let mut wide = RgbaImage::from_pixel(w, h, Rgba([21, 21, 12, 255]));
                for x in [0, scaled_w / 2] {
                    let half = imageops::crop_imm(&frame, x, 0, scaled_w / 2, h);
                    let offset = if x == 0 { 0 } else { w - scaled_w / 2 };
                    imageops::replace(&mut wide, &*half, i64::from(offset), 0);
                }
                frame = wide;
            }
            let picker = detect_sign_picker_controls(&frame)
                .unwrap_or_else(|| panic!("missing SDR controls at {w}x{h}"));
            assert_eq!(picker.color, [255, 246, 246]);
            assert!(!picker.text_selected && !picker.tone_mapped);
            for (p, x, y) in [
                (picker.field, 1849, 779),
                (picker.sample, 1849, 661),
                (picker.hard_brush_tool, 1656, 332),
            ] {
                let goal = [w - ((1920 - x) * h + 540) / 1080, (y * h + 540) / 1080];
                assert!(
                    p.x.abs_diff(goal[0]) <= 1 && p.y.abs_diff(goal[1]) <= 1,
                    "{w}x{h}: {p:?} vs {goal:?}"
                );
            }
        }
    }

    #[test]
    fn full_hd_sdr_keeps_neighboring_whites_and_rejects_a_broken_strip() {
        let mut frame = imageops::resize(&fixture(), 1920, 1080, imageops::FilterType::Nearest);
        for color in [[255; 3], [255, 255, 254], [254; 3], [255, 0, 0], [0; 3]] {
            fill(&mut frame, 1816, 572, 68, 178, color);
            let picker = detect_sign_picker_controls(&frame).unwrap();
            assert!(!picker.tone_mapped && !picker.text_selected);
            assert_eq!(picker.color, color);
        }
        // Neither the sparse search probes nor the rainbow checkpoints land
        // on this row. It still breaks the required continuous color strip.
        fill(&mut frame, 1774, 690, 38, 1, BG);
        assert!(detect_sign_picker_controls(&frame).is_none());
    }

    #[test]
    fn rejects_missing_or_obscured_controls_and_tattoo_layout() {
        for (x, y, w, h, color) in [
            (887, 286, 19, 117, [255, 0, 0]), // flat swatch, no hue cycle
            (768, 286, 117, 117, BG),         // rainbow without SV
            (908, 286, 34, 89, BG),           // absent preview
            (908, 290, 34, 15, INK),          // partial overlay
            (908, 377, 34, 26, [34; 3]),      // no text
            (823, 161, 10, 10, BG),           // missing hard brush
            (12, 12, 36, 36, [115, 140, 70]), // no Trash
            (799, 93, 10, 10, INK),           // extra tool
        ] {
            let mut frame = fixture();
            fill(&mut frame, x, y, w, h, color);
            assert!(detect_sign_picker_controls(&frame).is_none(), "{x}, {y}");
        }
    }

    #[test]
    fn single_stem_one_remains_legible_in_a_proportional_font() {
        let rows = [
            "  .++", "+####", "++###", "  +##", "  +##", "  +##", "  +##", "  +##", "  +##",
            "  +##", "  +##", "  .++",
        ];
        let frame = RgbaImage::from_fn(5, 12, |x, y| {
            let v = match rows[y as usize].as_bytes()[x as usize] {
                b'#' => 243,
                b'+' => 175,
                b'.' => 106,
                _ => 38,
            };
            Rgba([v, v, v, 255])
        });
        assert_eq!(hex_glyph(&frame, PixelRect::new(0, 0, 5, 12)), Some(1));
    }

    #[test]
    fn narrow_unambiguous_f_keeps_its_open_bottom() {
        let mut glyph = RgbaImage::from_pixel(5, 10, Rgba([38, 38, 38, 255]));
        fill(&mut glyph, 0, 0, 2, 10, [243; 3]);
        fill(&mut glyph, 0, 0, 5, 1, [243; 3]);
        fill(&mut glyph, 0, 1, 5, 1, [106; 3]);
        fill(&mut glyph, 0, 4, 4, 2, [243; 3]);
        assert_eq!(hex_glyph(&glyph, PixelRect::new(0, 0, 5, 10)), Some(0xf));
    }

    #[test]
    fn short_hex_requires_a_resolved_stem_or_two_soft_lobes() {
        let mut frame = RgbaImage::from_pixel(56, 44, Rgba([38, 38, 38, 255]));
        let input = PixelRect::new(0, 0, 56, 44);
        let prefix = [
            " .+ + ", " .+ + ", " .+ + ", "++++++", ".++++.", ".++++.", "++++++", " + +  ",
            " + +  ", " + +  ",
        ];
        let digit = [
            "+.##+ ", "++###+", "+#+.##", "+#+.##", "++###+", "++###+", "+#+.##", "+#+.##",
            "++###+", "+.##+ ",
        ];
        for i in 0..7 {
            let rows = if i == 0 { &prefix } else { &digit };
            for (y, row) in rows.iter().enumerate() {
                for (x, byte) in row.bytes().enumerate() {
                    let v = match byte {
                        b'#' => 243,
                        b'+' => 175,
                        b'.' => 110,
                        _ => 38,
                    };
                    frame.put_pixel(4 + 7 * i + x as u32, 17 + y as u32, Rgba([v, v, v, 255]));
                }
            }
        }
        assert_eq!(read_hex(&frame, input), Some([0xbb; 3]));
        // A notch, a clipped edge and a missing column are not evidence of 8.
        fill(&mut frame, 11, 21, 1, 2, [110; 3]);
        assert_eq!(read_hex(&frame, input), None);
        for level in [243, 38] {
            fill(&mut frame, 11, 17, 1, 10, [level; 3]);
            assert_eq!(read_hex(&frame, input), None);
        }
        fill(&mut frame, 11, 17, 1, 10, [76; 3]);
        for y in [19, 23] {
            fill(&mut frame, 11, y, 1, 2, [110; 3]);
        }
        assert_eq!(read_hex(&frame, input), Some([0x8b, 0xbb, 0xbb]));
    }

    #[test]
    fn soft_corners_and_middle_bars_distinguish_similar_hex_digits() {
        for (digit, rows) in [
            (
                0xd,
                [
                    "+##+. ", "+#++#+", "+#..##", "+#. +#", "+#. +#", "+#..##", "+#++#+", "+##+. ",
                ],
            ),
            (
                0,
                [
                    " +##+ ", "+#++#+", "+#..##", "+#..##", "+#..##", "+#..##", "+#++#+", " +##+ ",
                ],
            ),
            // Asymmetric antialiasing fills in the left corners of a zero.
            (
                0,
                [
                    ".###+ ", "##++#+", "## .##", "## .##", "## .##", "## .##", "##++#+", "+###+ ",
                ],
            ),
            (
                0xb,
                [
                    "+###+ ", "##++##", "## .##", "####+ ", "##++##", "##  ##", "##++##", "+###+ ",
                ],
            ),
            (
                8,
                [
                    " +##+ ", "+#++#+", "##..##", " +##+ ", "++##++", "##..##", "+#++#+", " +##+ ",
                ],
            ),
        ] {
            let frame = RgbaImage::from_fn(12, 16, |x, y| {
                let v = match rows[y as usize / 2].as_bytes()[x as usize / 2] {
                    b'#' => 243,
                    b'+' => 175,
                    b'.' => 106,
                    _ => 38,
                };
                Rgba([v, v, v, 255])
            });
            assert_eq!(hex_glyph(&frame, PixelRect::new(0, 0, 12, 16)), Some(digit));
            let narrow = imageops::resize(&frame, 5, 10, imageops::FilterType::Triangle);
            assert_eq!(hex_glyph(&narrow, PixelRect::new(0, 0, 5, 10)), None);
        }
    }

    #[test]
    fn tone_mapped_white_needs_legible_digits_and_a_complete_hue_cycle() {
        let mut frame = imageops::resize(&fixture(), 2880, 1620, imageops::FilterType::Nearest);
        for y in 858..998 {
            let value = ((1208 - y) * 283 / 350).min(255) as u8;
            for x in 2304..2655 {
                let floor = (u32::from(value) * (2655 - x) / 351) as u8;
                frame.put_pixel(x, y, Rgba([value, floor, floor, 255]));
            }
        }
        // Same white preview for both pale inks. The blue channel must come
        // from the last two glyphs, not the clipped preview.
        fill(&mut frame, 2724, 858, 102, 267, [255; 3]);
        fill(&mut frame, 2724, 1131, 102, 78, [38; 3]);
        let draw = |frame: &mut RgbaImage, index: u32, rows: [&str; 8]| {
            for (y, row) in rows.iter().enumerate() {
                for (x, byte) in row.bytes().enumerate() {
                    let level = match byte {
                        b'#' => 243,
                        b'+' => 195,
                        b'.' => 106,
                        _ => 38,
                    };
                    let left = 2726 + index * 14 + 2 * x as u32;
                    fill(frame, left, 1162 + 2 * y as u32, 2, 2, [level; 3]);
                }
            }
        };
        draw(
            &mut frame,
            0,
            [
                " .+ + ", " .+ + ", "++++++", ".++++.", ".++++.", "++++++", " + +  ", " + +  ",
            ],
        );
        for i in 1..7 {
            draw(
                &mut frame,
                i,
                [
                    "######", "##....", "##    ", "##+++ ", "##+++ ", "##    ", "##    ", "##    ",
                ],
            );
        }
        fill(&mut frame, 2661, 858 + 350 * 6 / 24, 57, 1, [158, 0, 255]);
        fill(&mut frame, 2661, 858 + 350 * 18 / 24, 57, 1, [0, 255, 0]);
        fill(&mut frame, 2661, 858 + 350 * 19 / 24, 57, 1, [0, 255, 0]);
        assert!(detect_sign_picker_controls(&frame).is_none());
        fill(&mut frame, 2661, 858 + 350 * 19 / 24, 57, 1, [193, 255, 0]);
        let white = detect_sign_picker_controls(&frame).unwrap();
        assert!(white.tone_mapped);
        assert_eq!(white.color, [255; 3]);
        draw(
            &mut frame,
            6,
            [
                "######", "##....", "##    ", "##+++ ", "##... ", "##    ", "##++++", "######",
            ],
        );
        assert_eq!(
            detect_sign_picker_controls(&frame).unwrap().color,
            [255, 255, 254]
        );
        fill(&mut frame, 2810, 1162, 12, 16, [38; 3]);
        assert!(detect_sign_picker_controls(&frame).is_none());
    }

    #[test]
    fn refuses_ambiguous_hue_strips() {
        let mut frame = fixture();
        strip(&mut frame, 145);
        assert!(hue_strip(&frame).is_none());
    }
}
