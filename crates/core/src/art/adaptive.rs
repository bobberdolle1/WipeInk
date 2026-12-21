//! Image-derived colors for the custom ink picker.

use std::collections::HashMap;

use image::RgbaImage;

use super::{Lab, PaletteSearch, oklab, rgb};

/// HEX ink is entered by value, not stored in a project palette or an 8-bit index.
pub const MAX_INKS: usize = 1024;

const MAX_BINS: usize = 16_384;

/// Select up to `limit` distinct ink colors. Like the brush planner, count each pixel at
/// or above the alpha threshold once, and never paint fully transparent pixels.
pub fn palette(image: &RgbaImage, alpha_threshold: u8, limit: usize) -> Vec<[u8; 3]> {
    let limit = limit.min(MAX_INKS);
    if limit == 0 {
        return Vec::new();
    }

    let bins = histogram(image, alpha_threshold.max(1));
    if bins.len() <= limit {
        // No reduction was needed, including for colors a single byte apart.
        let mut colors: Vec<_> = bins.into_keys().collect();
        colors.sort_unstable();
        return colors;
    }

    let mut samples: Vec<_> = bins
        .into_values()
        .map(|bin| {
            let color = bin.sum.map(|sum| ((sum + bin.count / 2) / bin.count) as u8);
            Sample {
                color,
                lab: ink_space(color),
                weight: bin.count as f32,
                cluster: 0,
            }
        })
        .collect();
    // Fix both tie breaking and the order of floating-point sums regardless of hash seed.
    samples.sort_unstable_by_key(|sample| sample.color);
    let mut centers = seed(&samples, limit);
    refine(&mut samples, &mut centers);
    centers.into_iter().map(|i| samples[i].color).collect()
}

#[derive(Default)]
struct Bin {
    count: u64,
    sum: [u64; 3],
}

impl Bin {
    fn add(&mut self, other: Self) {
        self.count += other.count;
        for (sum, value) in self.sum.iter_mut().zip(other.sum) {
            *sum += value;
        }
    }
}

// Keep full precision until the histogram fills, then merge adjacent RGB cells. Each
// merge combines at most eight bins, so even the last merge leaves ample palette choices.
fn histogram(image: &RgbaImage, threshold: u8) -> HashMap<[u8; 3], Bin> {
    let mut bins = HashMap::<_, Bin>::new();
    let mut mask = u8::MAX;
    for pixel in image.pixels().filter(|p| p[3] >= threshold) {
        let color = rgb(pixel);
        bins.entry(color.map(|c| c & mask)).or_default().add(Bin {
            count: 1,
            sum: color.map(u64::from),
        });
        while bins.len() > MAX_BINS {
            mask <<= 1;
            let mut merged = HashMap::<_, Bin>::with_capacity(bins.len());
            for (key, bin) in bins {
                merged.entry(key.map(|c| c & mask)).or_default().add(bin);
            }
            bins = merged;
        }
    }
    bins
}

struct Sample {
    color: [u8; 3],
    lab: Lab,
    weight: f32,
    cluster: usize,
}

// In saturated highlights OKLab alone can collapse many distinct values of
// the weakest channel. Mix in one part screen-space opponent color to four
// parts OKLab. All three axes remain on the same scale as the diffusion error.
pub(super) fn ink_space(color: [u8; 3]) -> Lab {
    let lab = oklab(color);
    let [r, g, b] = color.map(|v| f32::from(v) / 255.0);
    let screen = [
        (r + 2.0 * g + b) * 0.25,
        (r - g) * 0.5,
        (r + g - 2.0 * b) * 0.25,
    ];
    std::array::from_fn(|i| lab[i] + 0.2 * (screen[i] - lab[i]))
}

// The chroma boost for Rust's fixed swatches spends too many custom inks on
// similar dark hues. Use the same perceptual distance for seeding, fitting and painting.
pub(super) fn distance_sq(a: Lab, b: Lab) -> f32 {
    let dl = a[0] - b[0];
    let da = a[1] - b[1];
    let db = a[2] - b[2];
    dl * dl + da * da + db * db
}

// On small, undithered paintings a single cell often costs a whole brush stroke.
// Only trade a near tie for an adjacent ink when the closest ink has no run of
// its own. The four axial neighbors are the only ones a straight stroke can join.
pub(super) fn join_dots(image: &mut RgbaImage, colors: &[[u8; 3]], search: &PaletteSearch) {
    const CLEAR: u16 = u16::MAX;
    const MAX_ERROR: f32 = 0.03;
    let mut cache = [([0; 4], [CLEAR; 2]); 4096];
    let mut choices = |pixel: [u8; 4]| {
        if pixel[3] == 0 {
            return [CLEAR; 2];
        }
        let slot = (u32::from_le_bytes(pixel).wrapping_mul(0x9E37_79B9) >> 20) as usize;
        let (key, pair) = &mut cache[slot];
        if *key != pixel {
            let target = ink_space([pixel[0], pixel[1], pixel[2]]);
            let (a, b) = search.closest_inks::<true>(target);
            // Cap both absolute error and the increase over the best match.
            // In particular, an exact source ink can never be replaced.
            let limit = (1.5 * distance_sq(target, a.lab)).min(MAX_ERROR * MAX_ERROR);
            let alternate = if distance_sq(target, b.lab) < limit {
                b.index
            } else {
                a.index
            };
            *key = pixel;
            *pair = [a.index as u16, alternate as u16];
        }
        *pair
    };

    // Look ahead one row. Above and left are already committed; below and
    // right still have their nearest inks. This prevents two dots swapping.
    let width = image.width() as usize;
    let pixels = image.as_mut().as_chunks_mut::<4>().0;
    let mut rows = pixels.chunks_exact_mut(width).peekable();
    #[derive(Clone, Copy)]
    struct Column {
        above: u16,
        pair: [u16; 2],
    }
    let empty = Column {
        above: CLEAR,
        pair: [CLEAR; 2],
    };
    let mut columns = vec![empty; width + 2];
    for (column, &pixel) in columns[1..].iter_mut().zip(rows.peek().unwrap().iter()) {
        column.pair = choices(pixel);
    }
    while let Some(row) = rows.next() {
        let next = rows.peek();
        for (x, pixel) in row.iter_mut().enumerate() {
            let i = x + 1;
            let below = next.map_or([CLEAR; 2], |r| choices(r[x]));
            let [first, alternate] = columns[i].pair;
            let mut ink = first;
            if first != alternate {
                let neighbors = [
                    columns[i - 1].above,
                    columns[i].above,
                    columns[i + 1].pair[0],
                    below[0],
                ];
                if !neighbors.contains(&first) && neighbors.contains(&alternate) {
                    ink = alternate;
                }
            }
            columns[i] = Column {
                above: ink,
                pair: below,
            };
            if ink != CLEAR {
                pixel[..3].copy_from_slice(&colors[ink as usize]);
            }
        }
    }
}

// Start at the most frequent color. Favor well-populated regions, but temper frequency
// with a square root so a small, high-contrast accent can win over another midtone.
fn seed(samples: &[Sample], limit: usize) -> Vec<usize> {
    let mut centers = Vec::with_capacity(limit);
    let mut errors = vec![f32::INFINITY; samples.len()];
    let mut next = (0..samples.len())
        .max_by(|&a, &b| samples[a].weight.total_cmp(&samples[b].weight))
        .unwrap();
    loop {
        centers.push(next);
        if centers.len() == limit {
            return centers;
        }
        let center = samples[next].lab;
        let mut best = 0.0;
        for (i, (sample, error)) in samples.iter().zip(&mut errors).enumerate() {
            *error = error.min(distance_sq(sample.lab, center));
            // Compare squared scores instead of taking square roots.
            let score = *error * *error * sample.weight;
            if score > best {
                best = score;
                next = i;
            }
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Cluster {
    mean: Lab,
    weight: f32,
    error: f32,
    index: usize,
}

// Lloyd refinement using the actual ink matcher.
// Snap each mean to its closest member: colors stay in gamut and distinct, and every
// center necessarily owns at least its own sample on the next pass.
fn refine(samples: &mut [Sample], centers: &mut [usize]) {
    let mut search = PaletteSearch::default();
    let mut clusters = vec![Cluster::default(); centers.len()];
    for _ in 0..8 {
        search.build(centers.iter().map(|&i| samples[i].lab), true);
        clusters.fill(Cluster::default());
        for sample in samples.iter_mut() {
            sample.cluster = search.closest_inks::<false>(sample.lab).0.index;
            let cluster = &mut clusters[sample.cluster];
            cluster.weight += sample.weight;
            for (sum, value) in cluster.mean.iter_mut().zip(sample.lab) {
                *sum += value * sample.weight;
            }
        }
        for cluster in &mut clusters {
            cluster.mean = cluster.mean.map(|sum| sum / cluster.weight);
            cluster.error = f32::INFINITY;
        }
        for (i, sample) in samples.iter().enumerate() {
            let cluster = &mut clusters[sample.cluster];
            let error = distance_sq(sample.lab, cluster.mean);
            if error < cluster.error {
                cluster.error = error;
                cluster.index = i;
            }
        }
        let mut changed = false;
        for (center, cluster) in centers.iter_mut().zip(&clusters) {
            changed |= *center != cluster.index;
            *center = cluster.index;
        }
        if !changed {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use image::Rgba;

    use super::*;

    #[test]
    fn threshold_is_inclusive_but_zero_alpha_never_counts() {
        let image = RgbaImage::from_fn(4, 1, |x, _| {
            let alpha = [0, 127, 128, 255][x as usize];
            Rgba([x as u8, 0, 0, alpha])
        });
        assert_eq!(palette(&image, 128, 2), [[2, 0, 0], [3, 0, 0]]);
        assert_eq!(palette(&image, 0, 3), [[1, 0, 0], [2, 0, 0], [3, 0, 0]]);
        assert!(palette(&image, 0, 0).is_empty());
        assert!(palette(&RgbaImage::new(8, 8), 0, 4).is_empty());
    }

    #[test]
    fn flat_art_keeps_exact_rgb_without_duplicate_inks() {
        let image = RgbaImage::from_fn(256, 1, |x, _| Rgba([15, 30, 45, x as u8]));
        assert_eq!(palette(&image, 1, usize::MAX), [[15, 30, 45]]);
    }

    #[test]
    fn near_ties_join_strokes_without_eating_thin_lines_or_crossing_gaps() {
        let mut image = RgbaImage::from_fn(7, 3, |x, y| {
            let v = match (x, y) {
                (1 | 3 | 4, 1) => 105,
                (6, 1) => 100,
                _ => 111,
            };
            Rgba([v, v, v, 255])
        });
        let mut gap = RgbaImage::from_fn(3, 1, |x, _| match x {
            0 => Rgba([111, 111, 111, 255]),
            1 => Rgba([111, 111, 111, 0]),
            _ => Rgba([105, 105, 105, 87]),
        });
        for img in [&mut image, &mut gap] {
            crate::art::quantize_inks(
                img,
                &[[100; 3], [111; 3]],
                crate::art::DitherMode::None,
                true,
            );
        }
        assert_eq!(image.get_pixel(1, 1)[0], 111);
        for x in [3, 4, 6] {
            assert_eq!(image.get_pixel(x, 1)[0], 100);
        }
        assert_eq!(gap.get_pixel(1, 0).0, [111, 111, 111, 0]);
        assert_eq!(gap.get_pixel(2, 0).0, [100, 100, 100, 87]);
    }

    #[test]
    fn grayscale_ramp_uses_the_budget_across_the_full_gradient() {
        let image = RgbaImage::from_fn(256, 1, |x, _| Rgba([x as u8, x as u8, x as u8, 255]));
        let mut colors = palette(&image, 1, 64);
        colors.sort_unstable();
        colors.dedup();
        assert_eq!(colors.len(), 64);
        for gray in 0..=255_u8 {
            assert!(colors.iter().any(|rgb| rgb[0].abs_diff(gray) <= 5));
        }
    }

    #[test]
    fn dense_shadows_keep_a_small_bright_accent_after_histogram_merges() {
        let mut image = RgbaImage::from_fn(160, 128, |x, y| Rgba([x as u8, y as u8, 16, 255]));
        image.put_pixel(0, 0, Rgba([240, 252, 255, 255]));
        let colors = palette(&image, 128, 49);
        assert!(colors.contains(&[240, 252, 255]));
        assert_eq!(colors, palette(&image, 128, 49));
    }

    #[test]
    fn large_gradients_keep_their_full_ink_budget_and_lightness_range() {
        let image = RgbaImage::from_fn(256, 8, |x, y| Rgba([x as u8, y as u8 * 32, 0, 255]));
        let mut colors = palette(&image, 255, usize::MAX);
        colors.sort_unstable();
        colors.dedup();
        assert_eq!(colors.len(), MAX_INKS);
        for y in 0..8 {
            for x in 0..=255_u8 {
                assert!(
                    colors
                        .iter()
                        .any(|c| c[0].abs_diff(x) < 6 && c[1] == y * 32)
                );
            }
        }
    }

    #[test]
    fn clustered_shadows_do_not_flatten_a_warm_light_ramp() {
        let image = RgbaImage::from_fn(96, 72, |x, y| {
            if y < 48 {
                Rgba([20 + (x % 6) as u8 * 2, 20 + (y % 6) as u8 * 2, 25, 255])
            } else {
                let v = (x / 8) as u8 * 8;
                Rgba([155 + v, 120 + v, 60 + v, 255])
            }
        });
        let colors = palette(&image, 1, 16);
        let light = colors.iter().filter(|c| c[0] >= 155).count();
        assert!(light >= 8, "only {light} of 12 light bands survived");
    }
}
