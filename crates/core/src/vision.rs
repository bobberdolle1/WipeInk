//! Deterministic analysis of offline, user-selected screenshots. The detector proposes
//! regularly spaced, nearly flat rectangular swatches. Scores are heuristic, not
//! probabilities: another repeated UI element may look like a palette. Tiny, touching,
//! textured, perspective-warped, or incomplete grids may require manual sampling.
//! No application-specific semantics, live capture, or image registration are assumed.

use std::path::Path;

use image::RgbaImage;

use crate::art::{self, ArtError, Palette};

pub const MAX_GRID_SIDE: u16 = 32;
pub const MIN_SAMPLE_CONFIDENCE: f32 = 0.65;
pub const MAX_GRID_CELLS: usize = 256;
const MIN_ALPHA: u8 = 224;
const PATCH_LIMIT: i32 = 8;
const CHANGE_THRESHOLD: u8 = 24;

/// Loads through the same file, decoder, and allocation limits as artwork import.
pub fn load(path: &Path) -> Result<RgbaImage, ArtError> {
    art::load(path)
}

/// Continuous screenshot coordinates, measured from the top left pixel edge.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    fn lerp(self, other: Self, t: f32) -> Self {
        Self::new(
            self.x + (other.x - self.x) * t,
            self.y + (other.y - self.y) * t,
        )
    }

    fn distance(self, other: Self) -> f32 {
        (other.x - self.x).hypot(other.y - self.y)
    }

    fn inside(self, size: [u32; 2]) -> bool {
        self.x >= 0.0 && self.y >= 0.0 && self.x < size[0] as f32 && self.y < size[1] as f32
    }
}

/// Half-open screenshot rectangle, in pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PixelRect {
    pub left: u32,
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
}

impl PixelRect {
    pub const fn new(left: u32, top: u32, right: u32, bottom: u32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    pub fn from_points(a: Point, b: Point) -> Self {
        Self::new(
            a.x.min(b.x).floor() as u32,
            a.y.min(b.y).floor() as u32,
            (a.x.max(b.x).floor() as u32).saturating_add(1),
            (a.y.max(b.y).floor() as u32).saturating_add(1),
        )
    }

    pub const fn width(self) -> u32 {
        self.right.saturating_sub(self.left)
    }

    pub const fn height(self) -> u32 {
        self.bottom.saturating_sub(self.top)
    }

    fn center(self) -> Point {
        Point::new(
            self.left as f32 + self.width() as f32 * 0.5,
            self.top as f32 + self.height() as f32 * 0.5,
        )
    }

    fn area(self) -> u64 {
        u64::from(self.width()) * u64::from(self.height())
    }

    fn intersection(self, other: Self) -> Self {
        Self::new(
            self.left.max(other.left),
            self.top.max(other.top),
            self.right.min(other.right),
            self.bottom.min(other.bottom),
        )
    }

    fn union(self, other: Self) -> Self {
        Self::new(
            self.left.min(other.left),
            self.top.min(other.top),
            self.right.max(other.right),
            self.bottom.max(other.bottom),
        )
    }
}

/// Center of the top-left, top-right, bottom-right, and bottom-left swatches.
/// For one row use the first two points; for one column use the first and fourth.
/// Internal centers are bilinearly interpolated, not registered to a second image.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridCalibration {
    pub corners: [Point; 4],
    pub rows: u16,
    pub columns: u16,
}

impl GridCalibration {
    pub fn corner_indices(self) -> &'static [usize] {
        match (self.rows, self.columns) {
            (1, 1) => &[0],
            (1, _) => &[0, 1],
            (_, 1) => &[0, 3],
            _ => &[0, 1, 2, 3],
        }
    }

    fn center(self, u: f32, v: f32) -> Point {
        let [tl, tr, br, bl] = self.corners;
        match (self.rows, self.columns) {
            (1, 1) => tl,
            (1, _) => tl.lerp(tr, u),
            (_, 1) => tl.lerp(bl, v),
            _ => tl.lerp(tr, u).lerp(bl.lerp(br, u), v),
        }
    }

    fn validate(self, size: [u32; 2]) -> Result<(), CalibrationError> {
        if !(1..=MAX_GRID_SIDE).contains(&self.rows)
            || !(1..=MAX_GRID_SIDE).contains(&self.columns)
            || usize::from(self.rows) * usize::from(self.columns) > MAX_GRID_CELLS
        {
            return Err(CalibrationError::CellCount);
        }
        if !self
            .corner_indices()
            .iter()
            .all(|&i| self.corners[i].inside(size))
        {
            return Err(CalibrationError::OutsideImage);
        }
        let [tl, tr, br, bl] = self.corners;
        if self.rows > 1 && self.columns > 1 {
            for i in 0..4 {
                let a = self.corners[i];
                let b = self.corners[(i + 1) % 4];
                let c = self.corners[(i + 2) % 4];
                if (b.x - a.x) * (c.y - b.y) - (b.y - a.y) * (c.x - b.x) <= 0.0 {
                    return Err(CalibrationError::CornerOrder);
                }
            }
        }
        if self.columns > 1
            && (tl.distance(tr) < f32::from(self.columns - 1)
                || (self.rows > 1 && bl.distance(br) < f32::from(self.columns - 1)))
            || self.rows > 1
                && (tl.distance(bl) < f32::from(self.rows - 1)
                    || (self.columns > 1 && tr.distance(br) < f32::from(self.rows - 1)))
        {
            return Err(CalibrationError::CoincidentCells);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CalibrationError {
    #[error("Use 1–32 rows and columns, with at most 256 cells total.")]
    CellCount,
    #[error("All selected swatch centers must be inside the screenshot.")]
    OutsideImage,
    #[error("Pick four convex corners in order: top left, top right, bottom right, bottom left.")]
    CornerOrder,
    #[error("The selected corners are too close for this many rows or columns.")]
    CoincidentCells,
}

#[derive(Clone, Copy, Debug)]
pub struct Swatch {
    pub center: Point,
    pub bounds: PixelRect,
    /// Median RGB of the local opaque patch, or unavailable without opaque samples.
    pub color: Option<[u8; 3]>,
    /// Fraction of patch pixels that are opaque and close to its median color.
    pub confidence: f32,
}

#[derive(Clone, Debug)]
pub struct GridSample {
    pub calibration: GridCalibration,
    /// Samples in row-major order, including uncertain or unavailable cells.
    pub swatches: Vec<Swatch>,
}

impl GridSample {
    /// No missing cells are silently discarded or replaced; duplicates retain their positions.
    pub fn palette(&self, name: String) -> Option<Palette> {
        let colors = self
            .swatches
            .iter()
            .map(|swatch| swatch.color)
            .collect::<Option<Vec<_>>>()?;
        Some(Palette { name, colors })
    }
}

pub fn sample_grid(
    image: &RgbaImage,
    calibration: GridCalibration,
) -> Result<GridSample, CalibrationError> {
    let size = [image.width(), image.height()];
    calibration.validate(size)?;
    let rows = calibration.rows;
    let columns = calibration.columns;
    let fraction =
        |index: u16, count: u16| f32::from(index) / f32::from(count.saturating_sub(1).max(1));
    let mut swatches = Vec::with_capacity(usize::from(rows) * usize::from(columns));
    for row in 0..rows {
        for column in 0..columns {
            let (u, v) = (fraction(column, columns), fraction(row, rows));
            let center = calibration.center(u, v);
            let mut pitch = f32::INFINITY;
            if columns > 1 {
                let neighbor = if column == 0 { 1 } else { column - 1 };
                pitch =
                    pitch.min(center.distance(calibration.center(fraction(neighbor, columns), v)));
            }
            if rows > 1 {
                let neighbor = if row == 0 { 1 } else { row - 1 };
                pitch = pitch.min(center.distance(calibration.center(u, fraction(neighbor, rows))));
            }
            let radius = if pitch.is_finite() {
                (pitch * 0.15).floor() as i32
            } else {
                2
            };
            let bounds = patch_bounds(center, radius, radius, size);
            swatches.push(sample_patch(image, center, bounds));
        }
    }
    Ok(GridSample {
        calibration,
        swatches,
    })
}

fn patch_bounds(center: Point, rx: i32, ry: i32, size: [u32; 2]) -> PixelRect {
    let (x, y) = (center.x.floor() as u32, center.y.floor() as u32);
    let (rx, ry) = (
        rx.clamp(0, PATCH_LIMIT) as u32,
        ry.clamp(0, PATCH_LIMIT) as u32,
    );
    PixelRect::new(
        x.saturating_sub(rx),
        y.saturating_sub(ry),
        (x + rx + 1).min(size[0]),
        (y + ry + 1).min(size[1]),
    )
}

fn rgb_delta(a: [u8; 3], b: [u8; 3]) -> u8 {
    a[0].abs_diff(b[0])
        .max(a[1].abs_diff(b[1]))
        .max(a[2].abs_diff(b[2]))
}

fn rgb(pixel: [u8; 4]) -> [u8; 3] {
    [pixel[0], pixel[1], pixel[2]]
}

fn sample_patch(image: &RgbaImage, center: Point, bounds: PixelRect) -> Swatch {
    const CAP: usize = ((2 * PATCH_LIMIT + 1) * (2 * PATCH_LIMIT + 1)) as usize;
    let mut pixels = [[0; 3]; CAP];
    let mut n = 0;
    for y in bounds.top..bounds.bottom {
        for x in bounds.left..bounds.right {
            let pixel = image.get_pixel(x, y).0;
            if pixel[3] >= MIN_ALPHA {
                pixels[n] = rgb(pixel);
                n += 1;
            }
        }
    }
    if n == 0 {
        return Swatch {
            center,
            bounds,
            color: None,
            confidence: 0.0,
        };
    }
    let mut channel = [0; CAP];
    let color = std::array::from_fn(|c| {
        for (slot, px) in channel.iter_mut().zip(&pixels[..n]) {
            *slot = px[c];
        }
        *channel[..n].select_nth_unstable(n / 2).1
    });
    let supported = pixels[..n]
        .iter()
        .filter(|&&px| rgb_delta(color, px) <= 16)
        .count();
    Swatch {
        center,
        bounds,
        color: Some(color),
        confidence: supported as f32 / bounds.area() as f32,
    }
}

#[derive(Clone, Debug)]
pub struct Detection {
    pub grid: GridSample,
    pub bounds: PixelRect,
    /// Heuristic support from regularity, sample count, diversity and alternatives.
    pub confidence: f32,
    /// Another spatially distinct hypothesis had comparable support.
    pub ambiguous: bool,
}

#[derive(Clone, Copy)]
struct Blob {
    bounds: PixelRect,
    center: Point,
    width: f32,
    height: f32,
    fill: f32,
    color: [u8; 3],
}

impl Blob {
    fn similar_size(self, other: Self) -> bool {
        (other.width - self.width).abs() <= (0.25 * self.width).max(2.0)
            && (other.height - self.height).abs() <= (0.25 * self.height).max(2.0)
    }
}

/// Proposes the best regular row, column, or complete rectangular lattice found in
/// a bounded analysis raster. Prefers optically flat regions and diverse colors.
pub fn detect_grid(image: &RgbaImage) -> Option<Detection> {
    let (w, h) = image.dimensions();
    if w < 4 || h < 4 {
        return None;
    }
    let step = w.max(h).div_ceil(1024);
    let width = w.div_ceil(step) as usize;
    let height = h.div_ceil(step) as usize;
    let blobs = find_blobs(image, width, height, step);
    let bins = SpatialBins::new(&blobs, [w, h], step);
    let mut proposals: Vec<_> = (0..blobs.len())
        .filter_map(|seed| bins.propose(seed))
        .collect();
    proposals.sort_unstable_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| a.seed.cmp(&b.seed))
    });
    let best = proposals.first()?;
    let ambiguous = proposals
        .iter()
        .skip(1)
        .take_while(|p| best.score - p.score < 0.09)
        .any(|p| {
            let smaller = p.bounds.area().min(best.bounds.area());
            p.bounds.intersection(best.bounds).area() * 2 < smaller
        });
    let mut swatches = Vec::with_capacity(usize::from(best.rows) * usize::from(best.columns));
    let mut corners = [Point::default(); 4];
    let size = [w, h];
    let lattice = best.lattice;
    for row in 0..best.rows {
        for column in 0..best.columns {
            let index = bins.cell(lattice, row, column)?;
            let blob = blobs[index];
            if row == 0 && column == 0 {
                corners[0] = blob.center;
            }
            if row == 0 && column == best.columns - 1 {
                corners[1] = blob.center;
            }
            if row == best.rows - 1 && column == best.columns - 1 {
                corners[2] = blob.center;
            }
            if row == best.rows - 1 && column == 0 {
                corners[3] = blob.center;
            }
            let bounds = patch_bounds(
                blob.center,
                (blob.width * 0.22) as i32,
                (blob.height * 0.22) as i32,
                size,
            );
            let mut sample = sample_patch(image, blob.center, bounds);
            sample.bounds = blob.bounds;
            swatches.push(sample);
        }
    }
    let consistency =
        swatches.iter().map(|cell| cell.confidence).sum::<f32>() / swatches.len() as f32;
    Some(Detection {
        grid: GridSample {
            calibration: GridCalibration {
                corners,
                rows: best.rows,
                columns: best.columns,
            },
            swatches,
        },
        bounds: best.bounds,
        confidence: best.score * (0.7 + 0.3 * consistency) * if ambiguous { 0.76 } else { 1.0 },
        ambiguous,
    })
}

fn find_blobs(image: &RgbaImage, width: usize, height: usize, step: u32) -> Vec<Blob> {
    let (w, h) = image.dimensions();
    let sample = |index: usize| {
        let x = (index % width) as u32 * step;
        let y = (index / width) as u32 * step;
        image
            .get_pixel((x + step / 2).min(w - 1), (y + step / 2).min(h - 1))
            .0
    };
    let mut seen = vec![false; width * height];
    let mut stack = Vec::new();
    let mut blobs = Vec::new();
    for root in 0..seen.len() {
        if seen[root] {
            continue;
        }
        seen[root] = true;
        let seed = sample(root);
        if seed[3] < MIN_ALPHA {
            continue;
        }
        let (mut x0, mut y0) = (root % width, root / width);
        let (mut x1, mut y1, mut n) = (x0, y0, 0);
        stack.push(root);
        while let Some(index) = stack.pop() {
            let (x, y) = (index % width, index / width);
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
            n += 1;
            let mut enqueue = |next: usize| {
                if !seen[next] {
                    let pixel = sample(next);
                    if pixel[3] >= MIN_ALPHA && rgb_delta(rgb(seed), rgb(pixel)) <= 12 {
                        seen[next] = true;
                        stack.push(next);
                    }
                }
            };
            if x > 0 {
                enqueue(index - 1);
            }
            if x + 1 < width {
                enqueue(index + 1);
            }
            if y > 0 {
                enqueue(index - width);
            }
            if y + 1 < height {
                enqueue(index + width);
            }
        }
        let (cw, ch) = (x1 - x0 + 1, y1 - y0 + 1);
        let fill = n as f32 / (cw * ch) as f32;
        if cw < 4 || ch < 4 || cw * 2 > width || ch * 2 > height || fill < 0.83 {
            continue;
        }
        let bounds = PixelRect::new(
            x0 as u32 * step,
            y0 as u32 * step,
            ((x1 + 1) as u32 * step).min(w),
            ((y1 + 1) as u32 * step).min(h),
        );
        let center = bounds.center();
        blobs.push(Blob {
            bounds,
            center,
            width: bounds.width() as f32,
            height: bounds.height() as f32,
            fill,
            color: rgb(image.get_pixel(center.x as u32, center.y as u32).0),
        });
    }
    // Bound the hypothesis search on screens with thousands of tiny tiled elements.
    if blobs.len() > 2048 {
        blobs.select_nth_unstable_by_key(2048, |b| {
            (
                std::cmp::Reverse(b.bounds.area()),
                b.bounds.top,
                b.bounds.left,
            )
        });
        blobs.truncate(2048);
        blobs.sort_unstable_by_key(|b| (b.bounds.top, b.bounds.left));
    }
    blobs
}

const BINS: usize = 32;

struct SpatialBins<'a> {
    blobs: &'a [Blob],
    width: f32,
    height: f32,
    sample_step: f32,
    bins: Vec<Vec<usize>>,
}

#[derive(Clone, Copy)]
struct Lattice {
    seed: usize,
    dx: f32,
    dy: f32,
}

struct Proposal {
    seed: usize,
    lattice: Lattice,
    rows: u16,
    columns: u16,
    bounds: PixelRect,
    score: f32,
}

impl<'a> SpatialBins<'a> {
    fn new(blobs: &'a [Blob], size: [u32; 2], sample_step: u32) -> Self {
        let mut result = Self {
            blobs,
            width: size[0] as f32,
            height: size[1] as f32,
            sample_step: sample_step as f32,
            bins: vec![Vec::new(); BINS * BINS],
        };
        for (id, blob) in blobs.iter().enumerate() {
            let (x, y) = result.bin(blob.center);
            result.bins[y * BINS + x].push(id);
        }
        result
    }

    fn bin(&self, point: Point) -> (usize, usize) {
        (
            (point.x / self.width * BINS as f32) as usize,
            (point.y / self.height * BINS as f32) as usize,
        )
    }

    fn search(&self, min: Point, max: Point) -> impl Iterator<Item = usize> + '_ {
        let (x0, y0) = self.bin(min);
        let (x1, y1) = self.bin(max);
        (y0.min(BINS)..=y1.min(BINS - 1))
            .flat_map(move |y| {
                (x0.min(BINS)..=x1.min(BINS - 1))
                    .flat_map(move |x| self.bins[y * BINS + x].iter().copied())
            })
            .filter(move |&i| {
                let c = self.blobs[i].center;
                c.x >= min.x && c.y >= min.y && c.x <= max.x && c.y <= max.y
            })
    }

    fn pitch(&self, seed_id: usize, horizontal: bool) -> f32 {
        let seed = self.blobs[seed_id];
        let (x, y) = (seed.center.x, seed.center.y);
        let tx = (seed.width * 0.2).max(self.sample_step).max(2.0);
        let ty = (seed.height * 0.2).max(self.sample_step).max(2.0);
        let (min, max) = if horizontal {
            (
                Point::new(x + (seed.width * 0.8).max(4.0), y - ty),
                Point::new(x + seed.width * 3.0, y + ty),
            )
        } else {
            (
                Point::new(x - tx, y + (seed.height * 0.8).max(4.0)),
                Point::new(x + tx, y + seed.height * 3.0),
            )
        };
        let distance = |other: Blob| {
            if horizontal {
                other.center.x - x
            } else {
                other.center.y - y
            }
        };
        let Some(mut pitch) = self
            .search(min, max)
            .map(|i| self.blobs[i])
            .filter(|&other| seed.similar_size(other))
            .map(distance)
            .min_by(f32::total_cmp)
        else {
            return 0.0;
        };
        // Fit a single pitch to multiple centers so subsampling error in the first
        // gap does not accumulate into a large error along the row or column.
        let (mut measured, mut weights) = (pitch, 1.0);
        for offset in 2..MAX_GRID_SIDE {
            let (row, column, dx, dy) = if horizontal {
                (0, offset, pitch, 0.0)
            } else {
                (offset, 0, 0.0, pitch)
            };
            let Some(id) = self.cell(
                Lattice {
                    seed: seed_id,
                    dx,
                    dy,
                },
                row,
                column,
            ) else {
                break;
            };
            let offset = f32::from(offset);
            measured += offset * distance(self.blobs[id]);
            weights += offset * offset;
            pitch = measured / weights;
        }
        pitch
    }

    fn cell(&self, lattice: Lattice, row: u16, column: u16) -> Option<usize> {
        if row == 0 && column == 0 {
            return Some(lattice.seed);
        }
        let seed = self.blobs[lattice.seed];
        let x = seed.center.x + f32::from(column) * lattice.dx;
        let y = seed.center.y + f32::from(row) * lattice.dy;
        let tolerance = |size: f32, pitch: f32| {
            let tolerance = (size * 0.24).max(self.sample_step * 1.4).max(2.0);
            if pitch == 0.0 {
                tolerance
            } else {
                tolerance.min((pitch * 0.44).max(2.0))
            }
        };
        let tx = tolerance(seed.width, lattice.dx);
        let ty = tolerance(seed.height, lattice.dy);
        self.search(Point::new(x - tx, y - ty), Point::new(x + tx, y + ty))
            .filter(|&other| seed.similar_size(self.blobs[other]))
            .min_by(|&a, &b| {
                let error = |i: usize| {
                    let center = self.blobs[i].center;
                    ((center.x - x) / tx).powi(2) + ((center.y - y) / ty).powi(2)
                };
                error(a).total_cmp(&error(b)).then_with(|| a.cmp(&b))
            })
    }

    fn propose(&self, seed: usize) -> Option<Proposal> {
        let lattice = Lattice {
            seed,
            dx: self.pitch(seed, true),
            dy: self.pitch(seed, false),
        };
        let max_columns = if lattice.dx == 0.0 { 1 } else { MAX_GRID_SIDE };
        let max_rows = if lattice.dy == 0.0 { 1 } else { MAX_GRID_SIDE };
        let mut grid = [[0; MAX_GRID_SIDE as usize]; MAX_GRID_SIDE as usize];
        let mut best = None;
        let mut columns = max_columns;
        for row in 0..max_rows {
            columns = (0..columns)
                .take_while(|&column| {
                    if let Some(id) = self.cell(lattice, row, column) {
                        grid[usize::from(row)][usize::from(column)] = id;
                        true
                    } else {
                        false
                    }
                })
                .count() as u16;
            if columns == 0 {
                break;
            }
            let rows = row + 1;
            let capped = (MAX_GRID_CELLS / usize::from(rows)) as u16;
            let columns = columns.min(capped);
            self.score(lattice, &grid, rows, columns, &mut best);
            if rows >= 3 && columns > 1 {
                self.score(lattice, &grid, rows, 1, &mut best);
            }
        }
        best
    }

    fn score(
        &self,
        lattice: Lattice,
        grid: &[[usize; MAX_GRID_SIDE as usize]; MAX_GRID_SIDE as usize],
        rows: u16,
        columns: u16,
        best: &mut Option<Proposal>,
    ) {
        let n = usize::from(rows) * usize::from(columns);
        if n < 3 {
            return;
        }
        let seed = self.blobs[lattice.seed];
        let mut bounds = seed.bounds;
        let mut alignment = 0.0;
        let mut fullness = 0.0;
        let mut chromatic = 0;
        let mut colors = [[0; 3]; 8];
        let mut unique = 0;
        let error = |delta: f32| (delta.abs() - (self.sample_step - 1.0)).max(0.0);
        for (r, row) in grid[..usize::from(rows)].iter().enumerate() {
            for (c, &id) in row[..usize::from(columns)].iter().enumerate() {
                let b = self.blobs[id];
                let x_error =
                    error(b.center.x - seed.center.x - c as f32 * lattice.dx) / seed.width;
                let y_error =
                    error(b.center.y - seed.center.y - r as f32 * lattice.dy) / seed.height;
                let size_error = error(b.width - seed.width) / seed.width
                    + error(b.height - seed.height) / seed.height;
                alignment += (1.0 - x_error - y_error - size_error * 0.5).clamp(0.0, 1.0);
                fullness += b.fill;
                bounds = bounds.union(b.bounds);
                let [r, g, b] = b.color;
                if r.max(g).max(b) - r.min(g).min(b) >= 26 {
                    chromatic += 1;
                }
                if unique < colors.len()
                    && colors[..unique]
                        .iter()
                        .all(|&color| rgb_delta(color, [r, g, b]) >= 20)
                {
                    colors[unique] = [r, g, b];
                    unique += 1;
                }
            }
        }
        if unique < 2 {
            return;
        }
        let n = n as f32;
        let diversity = 0.65 * ((unique - 1) as f32 / 5.0).min(1.0)
            + 0.35 * (2.0 * chromatic as f32 / n).min(1.0);
        let dimension = if rows > 1 && columns > 1 { 1.0 } else { 0.5 };
        let count_support = 0.12 * (n / 10.0).min(1.0) + 0.08 * (n / 32.0).min(1.0);
        let score = 0.32 * alignment / n
            + 0.14 * fullness / n
            + count_support
            + 0.24 * diversity
            + 0.10 * dimension;
        if best.as_ref().is_none_or(|old| {
            score > old.score
                || (score == old.score && n as u32 > u32::from(old.rows) * u32::from(old.columns))
        }) {
            *best = Some(Proposal {
                seed: lattice.seed,
                lattice,
                rows,
                columns,
                bounds,
                score,
            });
        }
    }
}

/// User annotations in screenshot pixels. An unset viewport means the whole image.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FrameGeometry {
    pub viewport: Option<PixelRect>,
    pub guides: Vec<[Point; 2]>,
    pub landmarks: Vec<Point>,
}

pub struct Frame<'a> {
    pub image: &'a RgbaImage,
    pub geometry: &'a FrameGeometry,
    pub grid: Option<&'a GridSample>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct GeometryDifference {
    pub resolution: bool,
    pub viewport: bool,
    pub guides: bool,
    pub landmarks: bool,
    pub grid: bool,
}

impl GeometryDifference {
    pub const fn any(self) -> bool {
        self.resolution || self.viewport || self.guides || self.landmarks || self.grid
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwatchChange {
    Same,
    Changed,
    Uncertain,
}

/// Compact binary overlay in screenshot coordinates, stored in row-major order.
#[derive(Clone, Debug)]
pub struct Mask {
    pub bounds: PixelRect,
    pub size: [u32; 2],
    pub marked: Vec<bool>,
}

#[derive(Clone, Debug)]
pub struct FrameDifference {
    pub geometry: GeometryDifference,
    pub pixels: Mask,
    pub changed_fraction: f32,
    /// Only position-wise differences for matching row/column counts; no cell matching.
    pub swatches: Option<Vec<SwatchChange>>,
}

fn viewport(frame: &Frame<'_>) -> PixelRect {
    let full = PixelRect::new(0, 0, frame.image.width(), frame.image.height());
    frame
        .geometry
        .viewport
        .map(|r| r.intersection(full))
        .filter(|r| r.area() > 0)
        .unwrap_or(full)
}

fn reduced_size(bounds: PixelRect, cap: u32) -> [u32; 2] {
    let (w, h) = (bounds.width(), bounds.height());
    let longest = w.max(h);
    if w == 0 || h == 0 {
        return [0, 0];
    }
    if longest <= cap {
        return [w, h];
    }
    [
        (u64::from(w) * u64::from(cap) / u64::from(longest)).max(1) as u32,
        (u64::from(h) * u64::from(cap) / u64::from(longest)).max(1) as u32,
    ]
}

fn at_fraction(image: &RgbaImage, bounds: PixelRect, at: [u32; 2], size: [u32; 2]) -> [u8; 4] {
    let axis = |index: u32, count: u32, extent: u32| {
        ((2 * u64::from(index) + 1) * u64::from(extent) / (2 * u64::from(count))) as u32
    };
    image
        .get_pixel(
            bounds.left + axis(at[0], size[0], bounds.width()),
            bounds.top + axis(at[1], size[1], bounds.height()),
        )
        .0
}

/// Compares bounded samples at corresponding relative positions in the two viewports.
/// A geometry change is reported separately; resizing, motion, and occlusion are not
/// identified or compensated. Small or narrow edits can fall between sample points.
pub fn compare_frames(before: Frame<'_>, after: Frame<'_>) -> FrameDifference {
    let [old, new] = [viewport(&before), viewport(&after)];
    let geometry = GeometryDifference {
        resolution: before.image.dimensions() != after.image.dimensions(),
        viewport: old != new,
        guides: before.geometry.guides != after.geometry.guides,
        landmarks: before.geometry.landmarks != after.geometry.landmarks,
        grid: !same_grid_geometry(before.grid, after.grid),
    };
    let size = if old.area() == 0 {
        [0, 0]
    } else {
        reduced_size(new, 384)
    };
    let [width, height] = size;
    let mut marked = Vec::with_capacity((width * height) as usize);
    let mut changes = 0;
    let premultiply =
        |p: [u8; 4]| std::array::from_fn(|i| (u16::from(p[i]) * u16::from(p[3]) / 255) as u8);
    for y in 0..height {
        for x in 0..width {
            let a = at_fraction(before.image, old, [x, y], size);
            let b = at_fraction(after.image, new, [x, y], size);
            let changed = a[3].abs_diff(b[3]) > CHANGE_THRESHOLD
                || rgb_delta(premultiply(a), premultiply(b)) > CHANGE_THRESHOLD;
            changes += usize::from(changed);
            marked.push(changed);
        }
    }
    let swatches = before.grid.zip(after.grid).and_then(|(a, b)| {
        (a.calibration.rows == b.calibration.rows
            && a.calibration.columns == b.calibration.columns
            && a.swatches.len() == b.swatches.len())
        .then(|| {
            a.swatches
                .iter()
                .zip(&b.swatches)
                .map(|(a, b)| match (a.color, b.color) {
                    (Some(ac), Some(bc))
                        if a.confidence >= MIN_SAMPLE_CONFIDENCE
                            && b.confidence >= MIN_SAMPLE_CONFIDENCE =>
                    {
                        if rgb_delta(ac, bc) > CHANGE_THRESHOLD {
                            SwatchChange::Changed
                        } else {
                            SwatchChange::Same
                        }
                    }
                    _ => SwatchChange::Uncertain,
                })
                .collect()
        })
    });
    FrameDifference {
        geometry,
        changed_fraction: changes as f32 / marked.len().max(1) as f32,
        pixels: Mask {
            bounds: new,
            size,
            marked,
        },
        swatches,
    }
}

fn same_grid_geometry(a: Option<&GridSample>, b: Option<&GridSample>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => {
            let x = a.calibration;
            let y = b.calibration;
            x.rows == y.rows
                && x.columns == y.columns
                && x.corner_indices()
                    .iter()
                    .all(|&i| x.corners[i].distance(y.corners[i]) <= 1.0)
                && a.swatches.len() == b.swatches.len()
                && a.swatches
                    .iter()
                    .zip(&b.swatches)
                    .all(|(a, b)| a.center.distance(b.center) <= 1.0)
        }
        _ => false,
    }
}

/// Marks opaque pixels whose RGB channels are within `tolerance` of a selected
/// swatch. This is a color proximity visualization, not semantic segmentation.
pub fn highlight_color(image: &RgbaImage, color: [u8; 3], tolerance: u8) -> Mask {
    let bounds = PixelRect::new(0, 0, image.width(), image.height());
    let size = reduced_size(bounds, 640);
    let [width, height] = size;
    let mut marked = Vec::with_capacity((width * height) as usize);
    for y in 0..height {
        for x in 0..width {
            let pixel = at_fraction(image, bounds, [x, y], size);
            marked.push(pixel[3] >= MIN_ALPHA && rgb_delta(rgb(pixel), color) <= tolerance);
        }
    }
    Mask {
        bounds,
        size,
        marked,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn fill(image: &mut RgbaImage, bounds: PixelRect, color: [u8; 4]) {
        for y in bounds.top..bounds.bottom {
            for x in bounds.left..bounds.right {
                image.put_pixel(x, y, Rgba(color));
            }
        }
    }

    const COLORS: [[u8; 3]; 8] = [
        [227, 70, 38],
        [60, 200, 187],
        [241, 130, 58],
        [201, 88, 192],
        [105, 161, 52],
        [170, 124, 92],
        [57, 118, 222],
        [245, 213, 53],
    ];

    fn grid_at(image: &mut RgbaImage, x: u32, y: u32) {
        for (i, [r, g, b]) in COLORS.into_iter().enumerate() {
            let x = x + (i % 4) as u32 * 19;
            let y = y + (i / 4) as u32 * 17;
            fill(image, PixelRect::new(x, y, x + 14, y + 12), [r, g, b, 255]);
        }
    }

    #[test]
    fn grid_beats_decoys_and_preserves_row_major_order() {
        let mut image = RgbaImage::from_pixel(220, 134, Rgba([23, 24, 28, 255]));
        fill(&mut image, PixelRect::new(6, 8, 118, 76), [44, 49, 50, 255]);
        for i in 0..6 {
            let x = 10 + i * 15;
            fill(
                &mut image,
                PixelRect::new(x, 15, x + 10, 25),
                [110, 110, 110, 255],
            );
            fill(
                &mut image,
                PixelRect::new(15 + i * 12, 40 + i % 2 * 4, 23 + i * 12, 48 + i % 2 * 4),
                [170, 175, 177, 255],
            );
        }
        grid_at(&mut image, 128, 88);
        let detection = detect_grid(&image).unwrap();
        assert_eq!(detection.bounds, PixelRect::new(128, 88, 199, 117));
        assert_eq!(
            (
                detection.grid.calibration.rows,
                detection.grid.calibration.columns
            ),
            (2, 4)
        );
        assert_eq!(
            detection.grid.palette("Fixture".into()).unwrap().colors,
            COLORS
        );
        assert!(detection.confidence > 0.85 && !detection.ambiguous);
    }

    #[test]
    fn recovers_row_with_pitch_between_analysis_pixels() {
        let mut image = RgbaImage::from_pixel(2200, 100, Rgba([23, 24, 28, 255]));
        let colors = COLORS.repeat(2);
        for (i, &[r, g, b]) in colors.iter().enumerate() {
            let x = 25 + i as u32 * 29;
            fill(
                &mut image,
                PixelRect::new(x, 32, x + 24, 53),
                [r, g, b, 255],
            );
        }
        let detection = detect_grid(&image).unwrap();
        assert_eq!(
            (
                detection.grid.calibration.rows,
                detection.grid.calibration.columns
            ),
            (1, 16)
        );
        assert_eq!(
            detection
                .grid
                .palette("Wide fixture".into())
                .unwrap()
                .colors,
            colors
        );
    }

    #[test]
    fn competing_grids_reduce_confidence_and_flat_background_is_not_a_palette() {
        let mut image = RgbaImage::from_pixel(220, 134, Rgba([20, 25, 30, 255]));
        assert!(detect_grid(&image).is_none());
        grid_at(&mut image, 12, 14);
        let certain = detect_grid(&image).unwrap();
        grid_at(&mut image, 130, 92);
        let contested = detect_grid(&image).unwrap();
        assert!(contested.ambiguous && contested.confidence < certain.confidence - 0.15);
    }

    #[test]
    fn calibrates_slanted_centers_and_preserves_missing_samples() {
        let mut image = RgbaImage::new(80, 68);
        let calibration = GridCalibration {
            corners: [
                Point::new(12.5, 15.5),
                Point::new(60.5, 20.5),
                Point::new(65.5, 54.5),
                Point::new(17.5, 43.5),
            ],
            rows: 2,
            columns: 3,
        };
        for (x, y, color) in [
            (12, 15, COLORS[0]),
            (36, 18, COLORS[1]),
            (60, 20, COLORS[2]),
            (17, 43, COLORS[3]),
            (65, 54, COLORS[5]),
        ] {
            fill(
                &mut image,
                PixelRect::new(x - 4, y - 4, x + 5, y + 5),
                [color[0], color[1], color[2], 255],
            );
        }
        image.put_pixel(12, 15, Rgba([0, 0, 0, 255]));
        let sampled = sample_grid(&image, calibration).unwrap();
        assert_eq!(
            sampled.swatches.iter().map(|s| s.color).collect::<Vec<_>>(),
            vec![
                Some(COLORS[0]),
                Some(COLORS[1]),
                Some(COLORS[2]),
                Some(COLORS[3]),
                None,
                Some(COLORS[5])
            ]
        );
        assert!(sampled.swatches[0].confidence > 0.9);
        assert!(sampled.palette("Incomplete".into()).is_none());
        let mut crossed = calibration;
        crossed.corners.swap(1, 2);
        assert_eq!(
            sample_grid(&image, crossed).unwrap_err(),
            CalibrationError::CornerOrder
        );
    }

    #[test]
    fn compares_viewports_and_resolves_grid_color_changes() {
        let mut first = RgbaImage::from_pixel(120, 80, Rgba([20, 25, 30, 255]));
        let mut second = RgbaImage::from_pixel(140, 80, Rgba([20, 25, 30, 255]));
        grid_at(&mut first, 10, 10);
        grid_at(&mut second, 20, 10);
        fill(
            &mut second,
            PixelRect::new(20, 10, 34, 22),
            [29, 68, 153, 255],
        );
        fill(
            &mut second,
            PixelRect::new(120, 64, 140, 80),
            [190, 130, 135, 255],
        );
        let old_grid = detect_grid(&first).unwrap().grid;
        let new_grid = detect_grid(&second).unwrap().grid;
        let a = FrameGeometry {
            viewport: Some(PixelRect::new(0, 0, 100, 60)),
            ..Default::default()
        };
        let b = FrameGeometry {
            viewport: Some(PixelRect::new(10, 0, 110, 60)),
            landmarks: vec![Point::new(11.0, 15.0)],
            ..Default::default()
        };
        let compare = |image, geometry, grid| Frame {
            image,
            geometry,
            grid: Some(grid),
        };
        let none = compare_frames(
            compare(&first, &a, &old_grid),
            compare(&first, &a, &old_grid),
        );
        assert!(!none.geometry.any() && none.changed_fraction == 0.0);
        let diff = compare_frames(
            compare(&first, &a, &old_grid),
            compare(&second, &b, &new_grid),
        );
        assert!(
            diff.geometry.resolution
                && diff.geometry.viewport
                && diff.geometry.grid
                && diff.geometry.landmarks
        );
        assert!(!diff.geometry.guides);
        assert_eq!(diff.pixels.bounds, b.viewport.unwrap());
        assert!((diff.changed_fraction - 168.0 / 6000.0).abs() < 0.00001);
        let changes = diff.swatches.unwrap();
        assert_eq!(changes[0], SwatchChange::Changed);
        assert!(
            changes[1..]
                .iter()
                .all(|&change| change == SwatchChange::Same)
        );
    }

    #[test]
    fn highlight_excludes_transparent_pixels_and_unrelated_colors() {
        let image =
            RgbaImage::from_raw(3, 1, vec![80, 30, 25, 255, 80, 30, 25, 0, 81, 41, 25, 255])
                .unwrap();
        assert_eq!(
            highlight_color(&image, [80, 30, 25], 10).marked,
            vec![true, false, false]
        );
    }
}
