//! Compare two user-made, isolated hard-brush marks against a clean capture.
use image::RgbaImage;

use super::PixelRect;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Measurement {
    pub small: u32,
    pub large: u32,
    pub opacity: u8,
}

/// The two marks must be left-to-right, at opposite slider endpoints, using
/// the same contrasting swatch. Reject a moved frame or an ambiguous sample.
pub fn measure_pair(
    before: &RgbaImage,
    after: &RgbaImage,
    rect: PixelRect,
    ink: [u8; 3],
) -> Option<Measurement> {
    if before.dimensions() != after.dimensions()
        || rect.right > before.width()
        || rect.bottom > before.height()
        || rect.left >= rect.right
        || rect.top >= rect.bottom
    {
        return None;
    }
    let changed = |x, y| {
        let a = before.get_pixel(x, y);
        let b = after.get_pixel(x, y);
        (0..3).any(|i| a[i].abs_diff(b[i]) >= 18)
    };
    let mut runs = Vec::with_capacity(2);
    let mut column = rect.left;
    while column < rect.right {
        let mut top = rect.bottom;
        let mut bottom = rect.top;
        let left = column;
        while column < rect.right {
            let mut found = false;
            for y in rect.top..rect.bottom {
                if changed(column, y) {
                    top = top.min(y);
                    bottom = bottom.max(y + 1);
                    found = true;
                }
            }
            if !found {
                break;
            }
            column += 1;
        }
        if column != left {
            if runs.len() == 2
                || left == rect.left
                || column == rect.right
                || top == rect.top
                || bottom == rect.bottom
            {
                return None;
            }
            runs.push(PixelRect::new(left, top, column, bottom));
        }
        column += 1;
    }
    let [small, large] = runs.as_slice() else {
        return None;
    };
    if small.width() > 64
        || large.width() > 512
        || small.width() >= large.width()
        || large.width() < 4
    {
        return None;
    }
    let analyze = |spot: &PixelRect| {
        let d = spot.width();
        if d.abs_diff(spot.height()) > (d / 10).max(1) {
            return None;
        }
        let mut signal = 0_i64;
        let mut power = 0_i64;
        let mut energy = 0_i64;
        let mut area = 0;
        for y in spot.top..spot.bottom {
            for x in spot.left..spot.right {
                if !changed(x, y) {
                    continue;
                }
                area += 1;
                // Ignore anti-aliased edges when estimating effective opacity.
                let dx = (2 * x + 1).abs_diff(spot.left + spot.right);
                let dy = (2 * y + 1).abs_diff(spot.top + spot.bottom);
                if d > 3 && 4 * (dx * dx + dy * dy) > d * d {
                    continue;
                }
                let a = before.get_pixel(x, y);
                let b = after.get_pixel(x, y);
                for i in 0..3 {
                    let channel = i64::from(ink[i]) - i64::from(a[i]);
                    let delta = i64::from(b[i]) - i64::from(a[i]);
                    signal += channel * delta;
                    power += channel * channel;
                    energy += delta * delta;
                }
            }
        }
        let fill = area as f64 / f64::from(d * spot.height());
        if (d >= 6 && !(0.60..=0.93).contains(&fill)) || power == 0 || signal <= 0 {
            return None;
        }
        // Fit after − before = alpha * (ink − before) over all interior RGBs.
        let alpha = signal as f64 / power as f64;
        if !(0.08..=1.1).contains(&alpha) || alpha * (signal as f64) < 0.94 * energy as f64 {
            return None;
        }
        Some((alpha * 255.).round() as u8)
    };
    let fine = analyze(small)?;
    let opacity = analyze(large)?;
    if small.width() >= 4 && fine.abs_diff(opacity) > 40 {
        return None;
    }
    Some(Measurement {
        small: small.width(),
        large: large.width(),
        opacity,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn two_manual_disks_measure_coverage_but_reject_occlusion_and_wrong_color() {
        let before = RgbaImage::from_pixel(120, 80, Rgba([180, 90, 60, 255]));
        let mut after = before.clone();
        let ink = [20, 190, 100];
        let box_ = PixelRect::new(0, 0, 120, 80);
        for (x, y, p) in after.enumerate_pixels_mut() {
            if (x.abs_diff(20).pow(2) + y.abs_diff(39).pow(2) <= 4)
                || (x.abs_diff(78).pow(2) + y.abs_diff(44).pow(2) <= 100)
            {
                *p = Rgba([100, 140, 80, 255]);
            }
        }
        assert_eq!(
            measure_pair(&before, &after, box_, ink),
            Some(Measurement {
                small: 5,
                large: 21,
                opacity: 128
            })
        );
        assert_eq!(measure_pair(&before, &after, box_, [230, 15, 8]), None);
        assert_eq!(
            measure_pair(&before, &after, PixelRect::new(0, 0, 85, 78), ink),
            None
        );
        after.put_pixel(52, 54, Rgba([255; 4]));
        assert_eq!(measure_pair(&before, &after, box_, ink), None);
    }
}
