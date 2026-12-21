//! Deterministic stroke planning and an independent canvas simulator.
//!
//! Coordinates and brush radii are local canvas pixels, not Rust editor measurements.
//! A stroke sweeps a discrete disk along a horizontal or vertical line without
//! blending. Planning preserves transparent masks and never paints a wrong color.

use std::sync::Arc;
use std::time::{Duration, Instant};

use image::RgbaImage;
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const MAX_BRUSH_RADIUS: u8 = 32;
pub const MAX_PLAN_PIXELS: u64 = 4_194_304;
pub const MAX_STROKES: usize = 262_144;
const MAX_STROKE_LENGTH: usize = 2048;
const MAX_BATCH: usize = 16;
const MAX_FRAME_STROKES: usize = 4_096;
type Color = [u8; 4];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Quality {
    Turbo,
    Fast,
    #[default]
    Balanced,
    HighQuality,
    UltraDetail,
    Custom,
}

impl Quality {
    pub const ALL: [Self; 6] = [
        Self::Turbo,
        Self::Fast,
        Self::Balanced,
        Self::HighQuality,
        Self::UltraDetail,
        Self::Custom,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Turbo => "Turbo",
            Self::Fast => "Fast",
            Self::Balanced => "Balanced",
            Self::HighQuality => "High Quality",
            Self::UltraDetail => "Ultra Detail",
            Self::Custom => "Custom",
        }
    }

    /// Retain the preset's broad strokes, but require every detail cell.
    pub fn lossless_radius(self, custom_radius: u8) -> Result<u8, PlanError> {
        self.profile(custom_radius).map(|p| p.radius)
    }

    fn profile(self, custom_radius: u8) -> Result<Profile, PlanError> {
        // Loss caps are percentages of nontransparent pixels, not of canvas area.
        let (radius, min_detail_run, loss_percent) = match self {
            Self::Turbo => (16, 5, 8),
            Self::Fast => (12, 4, 4),
            Self::Balanced => (8, 2, 1),
            Self::HighQuality => (5, 1, 0),
            Self::UltraDetail => (2, 1, 0),
            Self::Custom if custom_radius <= MAX_BRUSH_RADIUS => (custom_radius, 1, 0),
            Self::Custom => return Err(PlanError::BrushRadius(custom_radius)),
        };
        Ok(Profile {
            radius,
            min_detail_run,
            loss_percent,
        })
    }
}

struct Profile {
    radius: u8,
    min_detail_run: usize,
    loss_percent: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BrushShape {
    #[default]
    Disk,
    Square,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stroke {
    pub start: [u32; 2],
    pub end: [u32; 2],
    /// Physical translation of both endpoints within their grid cells. Only
    /// used by measured fixed nibs; logical replay still records the cells.
    #[serde(default, skip_serializing_if = "no_offset")]
    pub offset_px: [u8; 2],
    pub radius: u8,
    pub color: Color,
}

fn no_offset(offset: &[u8; 2]) -> bool {
    *offset == [0; 2]
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CanvasComparison {
    pub reference_pixels: usize,
    pub painted_pixels: usize,
    pub matched_pixels: usize,
    pub missed_pixels: usize,
    pub mismatched_pixels: usize,
    pub spill_pixels: usize,
    /// Fraction of visible reference pixels touched by paint.
    pub coverage: f32,
    /// Fraction of pixels in either visible image that differ.
    pub error: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct PlanMetrics {
    pub reference_pixels: usize,
    pub painted_pixels: usize,
    pub matched_pixels: usize,
    pub missed_pixels: usize,
    pub mismatched_pixels: usize,
    pub spill_pixels: usize,
    pub coverage: f32,
    pub error: f32,
    /// Transitions between colors, excluding the initial color selection.
    pub color_changes: usize,
    /// Distance between consecutive strokes, excluding painting movement.
    pub travel_pixels: f64,
    pub planning_time: Duration,
    /// Measured local raster cost, excluding UI cadence or configured latency.
    pub estimated_time: Duration,
}

#[derive(Debug)]
pub struct Plan {
    /// The ordered simulation recording; replay in this order to match the preview.
    pub strokes: Vec<Stroke>,
    pub metrics: PlanMetrics,
    pub brush_shape: BrushShape,
    preview: RgbaImage,
}

impl Plan {
    pub fn preview(&self) -> &RgbaImage {
        &self.preview
    }

    /// Restore the exact recorded order, including reversed runs and same-color
    /// overlaps. The planner omits some reference pixels but never paints a
    /// different color or spills, so only the original visible count is needed.
    pub fn replay(
        [width, height]: [u32; 2],
        strokes: Vec<Stroke>,
        reference_pixels: usize,
    ) -> Result<Self, PlanError> {
        Self::replay_with_shape([width, height], strokes, reference_pixels, BrushShape::Disk)
    }

    /// Restore a recorded stroke sequence using the specified [`BrushShape`].
    pub fn replay_with_shape(
        [width, height]: [u32; 2],
        strokes: Vec<Stroke>,
        reference_pixels: usize,
        brush_shape: BrushShape,
    ) -> Result<Self, PlanError> {
        let started = Instant::now();
        let area = canvas_area(width, height)?;
        if strokes.len() > MAX_STROKES {
            return Err(PlanError::StrokeLimit);
        }
        if reference_pixels > area || strokes.is_empty() != (reference_pixels == 0) {
            return Err(PlanError::InvalidReference);
        }

        // Bound repeated overdraw as well as file size. The planner has at most
        // six coarse radii (spaced rows) and two axes of final detail.
        let mut budget = area * 32;
        for (index, stroke) in strokes.iter().enumerate() {
            if stroke.radius > MAX_BRUSH_RADIUS {
                return Err(PlanError::BrushRadius(stroke.radius));
            }
            let r = u32::from(stroke.radius);
            let inside = |[x, y]: [u32; 2]| {
                x >= r && x < width.saturating_sub(r) && y >= r && y < height.saturating_sub(r)
            };
            let dx = stroke.start[0].abs_diff(stroke.end[0]);
            let dy = stroke.start[1].abs_diff(stroke.end[1]);
            if !inside(stroke.start)
                || !inside(stroke.end)
                || (dx != 0 && dy != 0)
                || dx.max(dy) >= MAX_STROKE_LENGTH as u32
                || (stroke.offset_px != [0; 2]
                    && (stroke.radius != 0
                        || brush_shape != BrushShape::Disk
                        || stroke.offset_px.iter().any(|&v| v > 1)))
                || stroke.color[3] == 0
            {
                return Err(PlanError::InvalidStroke(index));
            }
            let diameter = 2 * r + 1;
            let footprint = ((dx + diameter) * (dy + diameter)) as usize;
            budget = budget
                .checked_sub(footprint)
                .ok_or(PlanError::InvalidStroke(index))?;
        }

        let mut preview = RgbaImage::new(width, height);
        let matched_pixels = raster_recording(&mut preview, &strokes, brush_shape)?;
        let comparison = CanvasComparison {
            matched_pixels,
            missed_pixels: reference_pixels
                .checked_sub(matched_pixels)
                .ok_or(PlanError::InvalidReference)?,
            ..CanvasComparison::default()
        };
        let route = route_metrics(&strokes);
        Ok(finish_plan(
            strokes,
            preview,
            comparison.with_totals(),
            route,
            brush_shape,
            started,
        ))
    }

    /// Polish the final dispatch list only. Packing depends on the order in
    /// which neighboring runs are consumed; a checkpoint must never be rerouted.
    pub(crate) fn shorten_travel(&mut self) {
        let started = Instant::now();
        let mut changed = false;
        for batch in self.strokes.chunk_by_mut(|a, b| {
            a.color == b.color && a.radius == b.radius && a.offset_px == b.offset_px
        }) {
            changed |= shorten_detours(batch);
        }
        if changed {
            self.metrics.travel_pixels = route_metrics(&self.strokes).1;
        }
        self.metrics.planning_time += started.elapsed();
    }

    /// Rebuild the centerline recording after splitting fixed-nib drags. A
    /// checkpoint replays this exact grid. The original, denser ink target is
    /// still needed to verify the surface between the remaining centers.
    pub(crate) fn replace_detail_runs(
        &mut self,
        strokes: Vec<Stroke>,
        mut centers: RgbaImage,
        started: Instant,
    ) -> Result<RgbaImage, PlanError> {
        let route = route_metrics(&strokes);
        centers.as_mut().fill(0);
        let matched_pixels = raster_recording(&mut centers, &strokes, self.brush_shape)?;
        let comparison = CanvasComparison {
            matched_pixels,
            ..CanvasComparison::default()
        };
        let mut next = finish_plan(
            strokes,
            centers,
            comparison.with_totals(),
            route,
            self.brush_shape,
            started,
        );
        next.metrics.planning_time += self.metrics.planning_time;
        Ok(std::mem::replace(self, next).preview)
    }
}

fn raster_recording(
    preview: &mut RgbaImage,
    strokes: &[Stroke],
    brush_shape: BrushShape,
) -> Result<usize, PlanError> {
    let (width, height) = preview.dimensions();
    let rgba: &mut [u8] = preview.as_mut();
    let mut matched_pixels = 0;
    for (index, &stroke) in strokes.iter().enumerate() {
        let mut conflict = false;
        visit_spans_with_shape(
            stroke,
            brush_shape,
            width as usize,
            height as usize,
            |start, end| {
                for pixel in rgba[start * 4..end * 4].as_chunks_mut::<4>().0 {
                    if pixel[3] == 0 {
                        *pixel = stroke.color;
                        matched_pixels += 1;
                    } else if *pixel != stroke.color {
                        conflict = true;
                    }
                }
            },
        );
        if conflict {
            return Err(PlanError::InvalidStroke(index));
        }
    }
    Ok(matched_pixels)
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum PlanError {
    #[error("Canvas dimensions must both be nonzero.")]
    EmptyCanvas,
    #[error("Canvas contains {0} pixels; the planning limit is {limit}.", limit = MAX_PLAN_PIXELS)]
    CanvasTooLarge(u64),
    #[error("Custom brush radius {0} is outside 0–{limit}.", limit = MAX_BRUSH_RADIUS)]
    BrushRadius(u8),
    #[error(
        "Design needs more than {limit} strokes. Reduce resolution or simplify the design.",
        limit = MAX_STROKES
    )]
    StrokeLimit,
    #[error("Invalid recorded stroke at index {0}.")]
    InvalidStroke(usize),
    #[error("The recorded reference pixel count is inconsistent with the canvas.")]
    InvalidReference,
}

fn canvas_area(width: u32, height: u32) -> Result<usize, PlanError> {
    let area = u64::from(width) * u64::from(height);
    match area {
        0 => Err(PlanError::EmptyCanvas),
        1..=MAX_PLAN_PIXELS => Ok(area as usize),
        _ => Err(PlanError::CanvasTooLarge(area)),
    }
}

pub fn plan(target: &RgbaImage, quality: Quality, custom_radius: u8) -> Result<Plan, PlanError> {
    let mut result =
        plan_with_options(target, quality, custom_radius, None, BrushShape::Disk, true)?;
    result.shorten_travel();
    Ok(result)
}

#[allow(dead_code)]
pub(crate) fn plan_with_radius_limit(
    target: &RgbaImage,
    quality: Quality,
    custom_radius: u8,
    max_radius: Option<u8>,
) -> Result<Plan, PlanError> {
    plan_with_options(
        target,
        quality,
        custom_radius,
        max_radius,
        BrushShape::Disk,
        true,
    )
}

pub(crate) fn plan_with_options(
    target: &RgbaImage,
    quality: Quality,
    custom_radius: u8,
    max_radius: Option<u8>,
    brush_shape: BrushShape,
    allow_bridges: bool,
) -> Result<Plan, PlanError> {
    let started = Instant::now();
    let (width, height) = target.dimensions();
    canvas_area(width, height)?;
    let profile = quality.profile(custom_radius)?;
    let radius = profile.radius.min(max_radius.unwrap_or(profile.radius));
    let reference_pixels = target.pixels().filter(|pixel| pixel[3] != 0).count();
    let mut preview = RgbaImage::new(width, height);
    let mut strokes = Vec::new();
    if reference_pixels != 0 {
        let mut planner = Planner {
            target: target.as_raw(),
            painted: preview.as_mut(),
            width: width as usize,
            height: height as usize,
            brush_shape,
            strokes: &mut strokes,
        };
        if radius != 0 && width.min(height) >= 3 {
            planner.coarse(radius)?;
        }
        planner.refine(
            profile.min_detail_run,
            reference_pixels * profile.loss_percent / 100,
            allow_bridges,
        )?;
    }
    let route = batch_strokes(
        &mut strokes,
        (brush_shape == BrushShape::Square).then_some(target),
    );
    let comparison = compare_same_size(target, &preview);
    Ok(finish_plan(
        strokes,
        preview,
        comparison,
        route,
        brush_shape,
        started,
    ))
}

fn finish_plan(
    strokes: Vec<Stroke>,
    preview: RgbaImage,
    comparison: CanvasComparison,
    (color_changes, travel_pixels): (usize, f64),
    brush_shape: BrushShape,
    started: Instant,
) -> Plan {
    let estimated_time = measure_raster(&strokes, brush_shape);
    let metrics = PlanMetrics {
        reference_pixels: comparison.reference_pixels,
        painted_pixels: comparison.painted_pixels,
        matched_pixels: comparison.matched_pixels,
        missed_pixels: comparison.missed_pixels,
        mismatched_pixels: comparison.mismatched_pixels,
        spill_pixels: comparison.spill_pixels,
        coverage: comparison.coverage,
        error: comparison.error,
        color_changes,
        travel_pixels,
        planning_time: started.elapsed(),
        estimated_time,
    };
    Plan {
        strokes,
        metrics,
        brush_shape,
        preview,
    }
}

/// Compares straight RGBA pixels; transparent RGB payloads are ignored.
/// Canvases with different dimensions are not comparable.
pub fn compare_canvases(expected: &RgbaImage, actual: &RgbaImage) -> Option<CanvasComparison> {
    (expected.dimensions() == actual.dimensions()).then(|| compare_same_size(expected, actual))
}

fn compare_same_size(expected: &RgbaImage, actual: &RgbaImage) -> CanvasComparison {
    let mut comparison = CanvasComparison::default();
    for (want, got) in expected.pixels().zip(actual.pixels()) {
        match (want[3] != 0, got[3] != 0) {
            (true, true) if want == got => comparison.matched_pixels += 1,
            (true, true) => comparison.mismatched_pixels += 1,
            (true, false) => comparison.missed_pixels += 1,
            (false, true) => comparison.spill_pixels += 1,
            (false, false) => (),
        }
    }
    comparison.with_totals()
}

impl CanvasComparison {
    fn with_totals(mut self) -> Self {
        let touched = self.matched_pixels + self.mismatched_pixels;
        self.reference_pixels = touched + self.missed_pixels;
        self.painted_pixels = touched + self.spill_pixels;
        let compared = self.reference_pixels + self.spill_pixels;
        self.coverage = if self.reference_pixels == 0 {
            1.0
        } else {
            touched as f32 / self.reference_pixels as f32
        };
        self.error = if compared == 0 {
            0.0
        } else {
            (compared - self.matched_pixels) as f32 / compared as f32
        };
        self
    }
}

struct Planner<'a> {
    target: &'a [u8],
    painted: &'a mut [u8],
    width: usize,
    height: usize,
    brush_shape: BrushShape,
    strokes: &'a mut Vec<Stroke>,
}

impl Planner<'_> {
    fn coarse(&mut self, max_radius: u8) -> Result<(), PlanError> {
        let mut radius = usize::from(max_radius).min((self.width.min(self.height) - 1) / 2);
        let clearance = clearance(self.target, self.width, self.height, radius as u8);
        while radius != 0 {
            let row_step = match self.brush_shape {
                BrushShape::Disk => radius + 1,
                BrushShape::Square => 2 * radius + 1,
            };
            // Every candidate center contains a uniform square of this radius,
            // so sweeps through adjacent candidates cannot spill into a mask.
            for y in (radius..self.height - radius).step_by(row_step) {
                let row = y * self.width;
                let mut x = radius;
                while x < self.width - radius {
                    let i = row + x;
                    if usize::from(clearance[i]) < radius || self.painted[4 * i + 3] != 0 {
                        x += 1;
                        continue;
                    }
                    let start = x;
                    let color = color_at(self.target, i);
                    let limit = (x + MAX_STROKE_LENGTH).min(self.width - radius);
                    x += 1;
                    while x < limit
                        && usize::from(clearance[row + x]) >= radius
                        && color_at(self.target, row + x) == color
                    {
                        x += 1;
                    }
                    self.push([start, y], [x - 1, y], radius as u8, color)?;
                }
            }
            radius /= 2;
        }
        Ok(())
    }

    fn refine(
        &mut self,
        min_run: usize,
        mut loss_budget: usize,
        allow_bridges: bool,
    ) -> Result<(), PlanError> {
        // Bridging same-color notches saves strokes on opaque fills but deposits
        // a second coat across an entire band on a translucent surface.
        for y in 0..self.height {
            for x in 0..self.width {
                let i = y * self.width + x;
                if self.target[4 * i + 3] == 0 || self.painted[4 * i + 3] != 0 {
                    continue;
                }
                let color = color_at(self.target, i);
                let h_limit = MAX_STROKE_LENGTH.min(self.width - x);
                let mut h_end = 0;
                let mut h_unpainted = 1;
                for step in 1..h_limit {
                    let j = i + step;
                    if color_at(self.target, j) != color {
                        break;
                    }
                    if self.painted[4 * j + 3] == 0 {
                        h_end = step;
                        h_unpainted += 1;
                    } else if !allow_bridges {
                        break;
                    }
                }
                let v_limit = MAX_STROKE_LENGTH.min(self.height - y);
                let mut v_end = 0;
                let mut v_unpainted = 1;
                for step in 1..v_limit {
                    let j = i + step * self.width;
                    if color_at(self.target, j) != color {
                        break;
                    }
                    if self.painted[4 * j + 3] == 0 {
                        v_end = step;
                        v_unpainted += 1;
                    } else if !allow_bridges {
                        break;
                    }
                }
                if h_unpainted.max(v_unpainted) < min_run && loss_budget != 0 {
                    loss_budget -= 1;
                    continue;
                }
                let end = if h_unpainted >= v_unpainted {
                    [x + h_end, y]
                } else {
                    [x, y + v_end]
                };
                self.push([x, y], end, 0, color)?;
            }
        }
        Ok(())
    }

    fn push(
        &mut self,
        start: [usize; 2],
        end: [usize; 2],
        radius: u8,
        color: Color,
    ) -> Result<(), PlanError> {
        if self.strokes.len() == MAX_STROKES {
            return Err(PlanError::StrokeLimit);
        }
        let stroke = Stroke {
            start: start.map(|v| v as u32),
            end: end.map(|v| v as u32),
            offset_px: [0; 2],
            radius,
            color,
        };
        visit_spans_with_shape(
            stroke,
            self.brush_shape,
            self.width,
            self.height,
            |start, end| {
                for pixel in self.painted[start * 4..end * 4].as_chunks_mut::<4>().0 {
                    pixel.copy_from_slice(&color);
                }
            },
        );
        self.strokes.push(stroke);
        Ok(())
    }
}

fn color_at(pixels: &[u8], index: usize) -> Color {
    pixels[index * 4..index * 4 + 4].try_into().unwrap()
}

/// Two-pass, color-constrained chessboard distance to a visible color boundary.
/// A conservative clearance is sufficient: the later run pass recovers detail.
fn clearance(target: &[u8], width: usize, height: usize, cap: u8) -> Vec<u8> {
    let mut distances = vec![0; width * height];
    for y in 1..height - 1 {
        for x in 1..width - 1 {
            let i = y * width + x;
            let color = color_at(target, i);
            if color[3] != 0 {
                distances[i] = [i - 1, i - width - 1, i - width, i - width + 1]
                    .into_iter()
                    .fold(cap, |distance, j| {
                        distance.min(if color_at(target, j) == color {
                            distances[j] + 1
                        } else {
                            0
                        })
                    });
            }
        }
    }
    for y in (1..height - 1).rev() {
        for x in (1..width - 1).rev() {
            let i = y * width + x;
            if distances[i] != 0 {
                let color = color_at(target, i);
                distances[i] = [i + 1, i + width - 1, i + width, i + width + 1]
                    .into_iter()
                    .fold(distances[i], |distance, j| {
                        distance.min(if color_at(target, j) == color {
                            distances[j] + 1
                        } else {
                            0
                        })
                    });
            }
        }
    }
    distances
}

// A square stamp can hit the same surface texel as its neighbour even at
// minimum size. Preserve narrow ridges of either polarity, not just dark ink.
fn thin_accent(stroke: Stroke, target: &RgbaImage) -> bool {
    if stroke.radius != 0 {
        return false;
    }
    let luminance =
        |[r, g, b, _]: Color| (54 * i32::from(r) + 183 * i32::from(g) + 19 * i32::from(b)) / 256;
    let center = luminance(stroke.color);
    let [x, y] = stroke.start;
    let [end_x, end_y] = stroke.end;
    let x = x.midpoint(end_x);
    let y = y.midpoint(end_y);
    // Inspect across a run, not along it. A single dot has no preferred axis.
    let ridge = |dx, dy| {
        let Some(a) = target.get_pixel_checked(x.wrapping_sub(dx), y.wrapping_sub(dy)) else {
            return false;
        };
        let Some(b) = target.get_pixel_checked(x + dx, y + dy) else {
            return false;
        };
        if a[3] == 0 || b[3] == 0 {
            return false;
        }
        let (u, v) = (luminance(a.0) - center, luminance(b.0) - center);
        // A colored hairline can have the same luminance as the flat ink
        // on both sides. Draw it last when the two share a texture texel.
        u.min(v) >= 16
            || u.max(v) <= -16
            || (a == b && (0..3).any(|c| a[c].abs_diff(stroke.color[c]) >= 32))
    };
    (1..=2).any(|r| {
        (stroke.start[0] == end_x && ridge(r, 0)) || (stroke.start[1] == end_y && ridge(0, r))
    })
}

fn batch_strokes(strokes: &mut [Stroke], square_target: Option<&RgbaImage>) -> (usize, f64) {
    if strokes.is_empty() {
        return (0, 0.0);
    }
    // Partition once, before sorting. The finishing pass uses existing strokes
    // and never revisits an extra pixel or paints into a transparent mask.
    let mut split = strokes.len();
    if let Some(target) = square_target {
        for i in (0..strokes.len()).rev() {
            if thin_accent(strokes[i], target) {
                split -= 1;
                strokes.swap(i, split);
            }
        }
    }
    let (base, accents) = strokes.split_at_mut(split);
    for pass in [base, accents] {
        pass.sort_unstable_by_key(|stroke| {
            (
                std::cmp::Reverse(stroke.radius),
                stroke.color,
                stroke.start[1],
                stroke.start[0],
                stroke.end[1],
                stroke.end[0],
            )
        });
    }

    let mut anchor: Option<[u32; 2]> = None;
    let mut batch_start = 0;
    while batch_start < strokes.len() {
        let key = (strokes[batch_start].radius, strokes[batch_start].color);
        let mut batch_end = batch_start + 1;
        while batch_end < strokes.len()
            && (strokes[batch_end].radius, strokes[batch_end].color) == key
        {
            batch_end += 1;
        }
        anchor = Some(route_batch(&mut strokes[batch_start..batch_end], anchor));
        batch_start = batch_end;
    }

    route_metrics(strokes)
}

/// Repair short detours left by greedy routing within one ink and radius.
/// Reversing a chain and its strokes changes only the two outside jumps.
/// Keep both batch endpoints and the short hops between adjacent lanes.
fn shorten_detours(batch: &mut [Stroke]) -> bool {
    const WINDOW: usize = 12;
    let mut changed = false;
    for i in 1..batch.len().saturating_sub(1) {
        let from = batch[i - 1].end;
        let entry = distance_squared(from, batch[i].start);
        if entry <= 1.0 {
            continue;
        }
        let entry = entry.sqrt();
        let mut best = 0.0;
        let mut end = i;
        for j in i..(i + WINDOW).min(batch.len() - 1) {
            let to = batch[j + 1].start;
            let exit = distance_squared(batch[j].end, to);
            if exit <= 1.0 {
                continue;
            }
            let old = entry + exit.sqrt();
            let new = distance_squared(from, batch[j].end).sqrt()
                + distance_squared(batch[i].start, to).sqrt();
            if old - new > best {
                best = old - new;
                end = j + 1;
            }
        }
        if end > i {
            changed = true;
            let chain = &mut batch[i..end];
            chain.reverse();
            for stroke in chain {
                std::mem::swap(&mut stroke.start, &mut stroke.end);
            }
        }
    }
    changed
}

fn route_metrics(strokes: &[Stroke]) -> (usize, f64) {
    let mut color_changes = 0;
    let mut travel = 0.0;
    for [last, stroke] in strokes.array_windows() {
        color_changes += usize::from(last.color != stroke.color);
        travel += distance_squared(last.end, stroke.start).sqrt();
    }
    (color_changes, travel)
}

fn route_batch(batch: &mut [Stroke], anchor: Option<[u32; 2]>) -> [u32; 2] {
    if batch.len() <= 2048 {
        route_batch_scan(batch, anchor)
    } else {
        route_batch_spatial(batch, anchor)
    }
}

fn route_batch_scan(batch: &mut [Stroke], anchor: Option<[u32; 2]>) -> [u32; 2] {
    let mut pos = match anchor {
        Some(pos) => pos,
        None => {
            let mut pos = batch[0].end;
            if batch.len() > 1 {
                for i in 1..batch.len() {
                    let best = find_nearest_scan(&batch[i..], pos);
                    batch.swap(i, i + best.index);
                    if best.flip {
                        std::mem::swap(&mut batch[i].start, &mut batch[i].end);
                    }
                    pos = batch[i].end;
                }
            }
            return pos;
        }
    };
    for i in 0..batch.len() {
        let best = find_nearest_scan(&batch[i..], pos);
        batch.swap(i, i + best.index);
        if best.flip {
            std::mem::swap(&mut batch[i].start, &mut batch[i].end);
        }
        pos = batch[i].end;
    }
    pos
}

struct NearestStroke {
    dist_sq: f64,
    index: usize,
    flip: bool,
    tie: ([u32; 2], [u32; 2]),
}

fn stroke_tie_key(stroke: Stroke) -> ([u32; 2], [u32; 2]) {
    if stroke.start <= stroke.end {
        (stroke.start, stroke.end)
    } else {
        (stroke.end, stroke.start)
    }
}

fn find_nearest_scan(candidates: &[Stroke], pos: [u32; 2]) -> NearestStroke {
    let mut best = NearestStroke {
        dist_sq: f64::INFINITY,
        index: 0,
        flip: false,
        tie: ([u32::MAX; 2], [u32::MAX; 2]),
    };
    for (idx, &stroke) in candidates.iter().enumerate() {
        let start_d2 = distance_squared(pos, stroke.start);
        let end_d2 = distance_squared(pos, stroke.end);
        let (d2, flip) = if end_d2 < start_d2 {
            (end_d2, true)
        } else {
            (start_d2, false)
        };
        let tie = stroke_tie_key(stroke);
        if d2 < best.dist_sq || (d2 == best.dist_sq && tie < best.tie) {
            best = NearestStroke {
                dist_sq: d2,
                index: idx,
                flip,
                tie,
            };
        }
    }
    best
}

fn route_batch_spatial(batch: &mut [Stroke], anchor: Option<[u32; 2]>) -> [u32; 2] {
    const GRID: usize = 64;
    let mut min_x = u32::MAX;
    let mut min_y = u32::MAX;
    let mut max_x = 0;
    let mut max_y = 0;
    for stroke in batch.iter() {
        for p in [stroke.start, stroke.end] {
            min_x = min_x.min(p[0]);
            min_y = min_y.min(p[1]);
            max_x = max_x.max(p[0]);
            max_y = max_y.max(p[1]);
        }
    }
    let cell_w = ((u64::from(max_x - min_x) + 1).div_ceil(GRID as u64)).max(1) as u32;
    let cell_h = ((u64::from(max_y - min_y) + 1).div_ceil(GRID as u64)).max(1) as u32;
    let bucket_of = |p: [u32; 2]| -> (usize, usize) {
        // The previous color's endpoint can lie outside this batch. Clamp only the
        // search origin, not the position used for distance comparisons.
        let bx = (p[0].saturating_sub(min_x) / cell_w) as usize;
        let by = (p[1].saturating_sub(min_y) / cell_h) as usize;
        (bx.min(GRID - 1), by.min(GRID - 1))
    };

    let mut buckets: Vec<Vec<usize>> = vec![Vec::new(); GRID * GRID];
    for (idx, stroke) in batch.iter().enumerate() {
        let (sx, sy) = bucket_of(stroke.start);
        buckets[sy * GRID + sx].push(idx);
        let (ex, ey) = bucket_of(stroke.end);
        if (ex, ey) != (sx, sy) {
            buckets[ey * GRID + ex].push(idx);
        }
    }

    let mut visited = vec![false; batch.len()];
    let mut ordered = Vec::with_capacity(batch.len());
    let mut pos = if let Some(pos) = anchor {
        pos
    } else {
        visited[0] = true;
        ordered.push(batch[0]);
        batch[0].end
    };

    let min_cell = cell_w.min(cell_h) as f64;
    while ordered.len() < batch.len() {
        let (cx, cy) = bucket_of(pos);
        let mut best: Option<NearestStroke> = None;
        for ring in 0..GRID {
            if let Some(ref found) = best {
                let min_ring_dist = ring.saturating_sub(1) as f64 * min_cell;
                if min_ring_dist * min_ring_dist > found.dist_sq {
                    break;
                }
            }
            let x0 = cx.saturating_sub(ring);
            let x1 = (cx + ring).min(GRID - 1);
            let y0 = cy.saturating_sub(ring);
            let y1 = (cy + ring).min(GRID - 1);
            for by in y0..=y1 {
                for bx in x0..=x1 {
                    if ring > 0 && bx != x0 && bx != x1 && by != y0 && by != y1 {
                        continue;
                    }
                    let bucket = &mut buckets[by * GRID + bx];
                    if bucket.is_empty() {
                        continue;
                    }
                    bucket.retain(|&idx| !visited[idx]);
                    for &idx in bucket.iter() {
                        let stroke = batch[idx];
                        let start_d2 = distance_squared(pos, stroke.start);
                        let end_d2 = distance_squared(pos, stroke.end);
                        let (d2, flip) = if end_d2 < start_d2 {
                            (end_d2, true)
                        } else {
                            (start_d2, false)
                        };
                        let tie = stroke_tie_key(stroke);
                        let better = best.as_ref().is_none_or(|old| {
                            d2 < old.dist_sq || (d2 == old.dist_sq && tie < old.tie)
                        });
                        if better {
                            best = Some(NearestStroke {
                                dist_sq: d2,
                                index: idx,
                                flip,
                                tie,
                            });
                        }
                    }
                }
            }
        }
        let chosen = best.expect("unvisited stroke remains in batch");
        visited[chosen.index] = true;
        let mut stroke = batch[chosen.index];
        if chosen.flip {
            std::mem::swap(&mut stroke.start, &mut stroke.end);
        }
        pos = stroke.end;
        ordered.push(stroke);
    }

    batch.copy_from_slice(&ordered);
    pos
}

fn distance_squared(a: [u32; 2], b: [u32; 2]) -> f64 {
    let dx = f64::from(a[0]) - f64::from(b[0]);
    let dy = f64::from(a[1]) - f64::from(b[1]);
    dx * dx + dy * dy
}

const DISK_SPANS: [[usize; MAX_BRUSH_RADIUS as usize + 1]; MAX_BRUSH_RADIUS as usize + 1] = {
    let mut spans = [[0; MAX_BRUSH_RADIUS as usize + 1]; MAX_BRUSH_RADIUS as usize + 1];
    let mut radius = 1;
    while radius <= MAX_BRUSH_RADIUS as usize {
        let mut y = 0;
        let mut x = radius;
        while y <= radius {
            while x * x + y * y > radius * radius {
                x -= 1;
            }
            spans[radius][y] = x;
            y += 1;
        }
        radius += 1;
    }
    spans
};

#[cfg(test)]
fn visit_spans(stroke: Stroke, width: usize, height: usize, visit: impl FnMut(usize, usize)) {
    visit_spans_with_shape(stroke, BrushShape::Disk, width, height, visit);
}

/// Visits row slices `[start..end)` (as flat pixel indices) covered by `stroke` under `brush_shape`.
pub fn visit_spans_with_shape(
    stroke: Stroke,
    brush_shape: BrushShape,
    width: usize,
    height: usize,
    mut visit: impl FnMut(usize, usize),
) {
    let [x0, y0] = stroke.start.map(|v| v as usize);
    let [x1, y1] = stroke.end.map(|v| v as usize);
    let (left, right) = (x0.min(x1), x0.max(x1));
    let (top, bottom) = (y0.min(y1), y0.max(y1));
    let radius = usize::from(stroke.radius);
    for y in top.saturating_sub(radius)..(bottom + radius + 1).min(height) {
        let span = match brush_shape {
            BrushShape::Disk => {
                let dy = top.saturating_sub(y).max(y.saturating_sub(bottom));
                DISK_SPANS[radius][dy]
            }
            BrushShape::Square => radius,
        };
        let row = y * width;
        let start = left.saturating_sub(span).min(width);
        let end = (right + span + 1).min(width);
        visit(row + start, row + end);
    }
}

fn apply_stroke(
    canvas: &mut RgbaImage,
    owners: &mut [u32],
    stroke: Stroke,
    brush_shape: BrushShape,
    ordinal: u32,
) {
    let (width, height) = canvas.dimensions();
    let rgba: &mut [u8] = canvas.as_mut();
    // Same-color overlaps do not change output. Recording the first stamp per
    // pixel lets undo recover the previous canvas without storing full snapshots.
    visit_spans_with_shape(
        stroke,
        brush_shape,
        width as usize,
        height as usize,
        |start, end| {
            for (owner, pixel) in owners[start..end]
                .iter_mut()
                .zip(rgba[start * 4..end * 4].as_chunks_mut::<4>().0)
            {
                if *owner == 0 {
                    *owner = ordinal;
                    pixel.copy_from_slice(&stroke.color);
                }
            }
        },
    );
}

fn erase_stroke(
    canvas: &mut RgbaImage,
    owners: &mut [u32],
    stroke: Stroke,
    brush_shape: BrushShape,
    ordinal: u32,
) {
    let (width, height) = canvas.dimensions();
    let rgba: &mut [u8] = canvas.as_mut();
    visit_spans_with_shape(
        stroke,
        brush_shape,
        width as usize,
        height as usize,
        |start, end| {
            for (owner, pixel) in owners[start..end]
                .iter_mut()
                .zip(rgba[start * 4..end * 4].as_chunks_mut::<4>().0)
            {
                if *owner == ordinal {
                    *owner = 0;
                    pixel.fill(0);
                }
            }
        },
    );
}

fn measure_raster(strokes: &[Stroke], brush_shape: BrushShape) -> Duration {
    if strokes.is_empty() {
        return Duration::ZERO;
    }
    let samples = strokes.len().min(64);
    let sample = |i| strokes[i * strokes.len() / samples];
    let mut width = 0;
    let mut height = 0;
    for i in 0..samples {
        let stroke: Stroke = sample(i);
        let diameter = 2 * u32::from(stroke.radius) + 1;
        width = width.max(stroke.start[0].abs_diff(stroke.end[0]) + diameter);
        height = height.max(stroke.start[1].abs_diff(stroke.end[1]) + diameter);
    }
    let mut scratch = RgbaImage::new(width, height);
    let mut owners = vec![0; (width * height) as usize];
    let mut observed = Duration::ZERO;
    for i in 0..samples {
        let mut stroke = sample(i);
        let padding = u32::from(stroke.radius);
        stroke.end = [
            stroke.start[0].abs_diff(stroke.end[0]) + padding,
            stroke.start[1].abs_diff(stroke.end[1]) + padding,
        ];
        stroke.start = [padding; 2];
        let started = Instant::now();
        apply_stroke(&mut scratch, &mut owners, stroke, brush_shape, 1);
        observed += started.elapsed();
        erase_stroke(&mut scratch, &mut owners, stroke, brush_shape, 1);
    }
    observed.mul_f64(strokes.len() as f64 / samples as f64)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SimulatorState {
    Ready,
    Running,
    Paused,
    Cancelled,
    Completed,
}

impl SimulatorState {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Ready => "Ready",
            Self::Running => "Running",
            Self::Paused => "Paused",
            Self::Cancelled => "Cancelled",
            Self::Completed => "Completed",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SimulatorStatus {
    pub state: SimulatorState,
    pub completed_strokes: usize,
    pub total_strokes: usize,
    pub progress: f32,
    pub active_color: Option<Color>,
    pub elapsed: Duration,
    pub estimated_remaining: Duration,
}

pub struct Simulator {
    plan: Arc<Plan>,
    canvas: RgbaImage,
    owners: Vec<u32>,
    cursor: usize,
    state: SimulatorState,
    elapsed: Duration,
    active_since: Option<Instant>,
    seconds_per_stroke: f64,
    stroke_latency: Duration,
    next_due: Duration,
}

impl Simulator {
    pub fn new(plan: Arc<Plan>) -> Self {
        let (width, height) = plan.preview.dimensions();
        let seconds_per_stroke =
            plan.metrics.estimated_time.as_secs_f64() / plan.strokes.len().max(1) as f64;
        Self {
            plan,
            canvas: RgbaImage::new(width, height),
            owners: Vec::new(),
            cursor: 0,
            state: SimulatorState::Ready,
            elapsed: Duration::ZERO,
            active_since: None,
            seconds_per_stroke,
            stroke_latency: Duration::ZERO,
            next_due: Duration::ZERO,
        }
    }

    pub fn canvas(&self) -> &RgbaImage {
        &self.canvas
    }

    pub fn state(&self) -> SimulatorState {
        self.state
    }

    pub fn progress(&self) -> f32 {
        if self.plan.strokes.is_empty() {
            if self.state == SimulatorState::Completed {
                1.0
            } else {
                0.0
            }
        } else {
            self.cursor as f32 / self.plan.strokes.len() as f32
        }
    }

    pub fn status(&self) -> SimulatorStatus {
        let remaining = self.plan.strokes.len() - self.cursor;
        let elapsed = self
            .active_since
            .map_or(self.elapsed, |start| self.elapsed + start.elapsed());
        let remaining_raster = Duration::from_secs_f64(self.seconds_per_stroke * remaining as f64);
        SimulatorStatus {
            state: self.state,
            completed_strokes: self.cursor,
            total_strokes: self.plan.strokes.len(),
            progress: self.progress(),
            active_color: self
                .plan
                .strokes
                .get(self.cursor)
                .map(|stroke| stroke.color),
            elapsed,
            estimated_remaining: remaining_raster.max(self.simulated_remaining(remaining)),
        }
    }

    fn simulated_remaining(&self, remaining: usize) -> Duration {
        if self.stroke_latency.is_zero() || remaining == 0 {
            return Duration::ZERO;
        }
        let intervals = self.stroke_latency.saturating_mul(remaining as u32 - 1);
        self.active_since.map_or(intervals, |start| {
            self.next_due
                .saturating_add(intervals)
                .saturating_sub(start.elapsed())
        })
    }

    /// Compares the actual canvas to the planned preview instead of trusting the
    /// execution cursor. Intended for explicit validation, not every UI frame.
    pub fn comparison(&self) -> CanvasComparison {
        compare_same_size(self.plan.preview(), &self.canvas)
    }

    /// The prefix currently applied to this canvas, including redo operations.
    pub fn recorded_strokes(&self) -> &[Stroke] {
        &self.plan.strokes[..self.cursor]
    }

    /// Simulates a per-stroke interval without blocking. Slower frames may
    /// process several strokes that are already due, subject to the frame budget.
    pub fn set_stroke_latency(&mut self, latency: Duration) {
        self.stroke_latency = latency;
        self.next_due = if latency.is_zero() {
            Duration::ZERO
        } else {
            self.active_since
                .map_or(Duration::ZERO, |start| start.elapsed())
        };
    }

    pub fn start(&mut self) -> bool {
        if self.state != SimulatorState::Ready {
            return false;
        }
        self.begin();
        true
    }

    pub fn pause(&mut self) -> bool {
        if self.state != SimulatorState::Running {
            return false;
        }
        self.stop(SimulatorState::Paused);
        true
    }

    /// Restarts from the preserved recording prefix after pause or cancellation.
    pub fn resume(&mut self) -> bool {
        if !matches!(
            self.state,
            SimulatorState::Paused | SimulatorState::Cancelled
        ) {
            return false;
        }
        self.begin();
        true
    }

    pub fn cancel(&mut self) -> bool {
        if !matches!(self.state, SimulatorState::Running | SimulatorState::Paused) {
            return false;
        }
        self.stop(SimulatorState::Cancelled);
        true
    }

    pub fn undo(&mut self) -> bool {
        if self.state == SimulatorState::Running || self.cursor == 0 {
            return false;
        }
        let ordinal = self.cursor as u32;
        self.cursor -= 1;
        erase_stroke(
            &mut self.canvas,
            &mut self.owners,
            self.plan.strokes[self.cursor],
            self.plan.brush_shape,
            ordinal,
        );
        if self.state == SimulatorState::Completed {
            self.state = SimulatorState::Paused;
        }
        true
    }

    pub fn redo(&mut self) -> bool {
        if self.state == SimulatorState::Running
            || self.state == SimulatorState::Ready
            || self.cursor == self.plan.strokes.len()
        {
            return false;
        }
        self.apply_next();
        if self.cursor == self.plan.strokes.len() {
            self.state = SimulatorState::Completed;
        }
        true
    }

    /// Work in bounded batches sized from observed raster cost. The frame budget
    /// is soft: an in-flight batch completes before returning control to the caller.
    pub fn advance(&mut self, frame_budget: Duration) -> usize {
        self.advance_at(frame_budget, Instant::now())
    }

    fn advance_at(&mut self, frame_budget: Duration, tick: Instant) -> usize {
        let Some(active_since) = self.active_since else {
            return 0;
        };
        if frame_budget.is_zero() {
            return 0;
        }
        let frame_start = Instant::now();
        let active_time = tick.saturating_duration_since(active_since);
        let mut count = 0;
        while self.cursor < self.plan.strokes.len() && count < MAX_FRAME_STROKES {
            let elapsed = frame_start.elapsed();
            if elapsed >= frame_budget || self.next_due > active_time.saturating_add(elapsed) {
                break;
            }
            let available = (frame_budget - elapsed).as_secs_f64();
            let batch = ((available / self.seconds_per_stroke.max(1e-9)) as usize)
                .clamp(1, MAX_BATCH)
                .min(self.plan.strokes.len() - self.cursor)
                .min(MAX_FRAME_STROKES - count);
            let batch_start = Instant::now();
            let mut applied = 0;
            for _ in 0..batch {
                if !self.stroke_latency.is_zero() {
                    if self.next_due > active_time.saturating_add(frame_start.elapsed()) {
                        break;
                    }
                    self.next_due = self.next_due.saturating_add(self.stroke_latency);
                }
                self.apply_next();
                applied += 1;
            }
            if applied == 0 {
                break;
            }
            count += applied;
            let observed = batch_start.elapsed().as_secs_f64() / applied as f64;
            self.seconds_per_stroke = 0.75 * self.seconds_per_stroke + 0.25 * observed;
        }
        if self.cursor == self.plan.strokes.len() {
            self.stop(SimulatorState::Completed);
        }
        count
    }

    fn begin(&mut self) {
        if self.cursor == self.plan.strokes.len() {
            self.state = SimulatorState::Completed;
        } else {
            if self.owners.is_empty() {
                self.owners.resize(self.canvas.as_raw().len() / 4, 0);
            }
            self.state = SimulatorState::Running;
            self.active_since = Some(Instant::now());
            self.next_due = Duration::ZERO;
        }
    }

    fn stop(&mut self, state: SimulatorState) {
        if let Some(start) = self.active_since.take() {
            self.elapsed += start.elapsed();
        }
        self.state = state;
    }

    fn apply_next(&mut self) {
        let stroke = self.plan.strokes[self.cursor];
        self.cursor += 1;
        apply_stroke(
            &mut self.canvas,
            &mut self.owners,
            stroke,
            self.plan.brush_shape,
            self.cursor as u32,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    const CLEAR: Rgba<u8> = Rgba([137, 255, 0, 0]);
    const BLACK: Rgba<u8> = Rgba([18, 19, 20, 255]);
    const RED: Rgba<u8> = Rgba([182, 38, 48, 200]);

    fn finish(simulator: &mut Simulator) {
        while simulator.state() == SimulatorState::Running {
            simulator.advance(Duration::from_millis(50));
        }
    }

    #[test]
    fn odd_sizes_preserve_hole_mask_and_exact_rgba() {
        let target = RgbaImage::from_fn(41, 27, |x, y| {
            if x == 0 || x == 40 || y == 0 || y == 26 || (15..=22).contains(&x) && y < 19 {
                CLEAR
            } else if x < 28 {
                BLACK
            } else {
                RED
            }
        });
        let plan = Arc::new(plan(&target, Quality::HighQuality, 0).unwrap());
        assert_eq!(plan.metrics.error, 0.0);
        assert_eq!(
            plan.metrics.matched_pixels,
            target.pixels().filter(|p| p[3] != 0).count()
        );
        assert!(plan.strokes.iter().any(|stroke| stroke.radius > 0));
        assert!(plan.strokes.len() < plan.metrics.reference_pixels / 5);
        let mut simulator = Simulator::new(Arc::clone(&plan));
        assert!(simulator.start());
        finish(&mut simulator);
        assert_eq!(simulator.canvas(), plan.preview());
        assert_eq!(simulator.comparison().error, 0.0);
    }

    fn separated_color_regions() -> RgbaImage {
        RgbaImage::from_fn(76, 40, |x, y| match (x, y) {
            (4..=32, 3..=30) | (6..=12, 35) | (25, 37) => BLACK,
            (43..=71, 3..=30) | (62..=68, 35) | (54, 37) => RED,
            _ => CLEAR,
        })
    }

    #[test]
    fn replay_preserves_order_preview_and_loss_metrics() {
        let target = separated_color_regions();
        let original = plan(&target, Quality::Fast, 0).unwrap();
        let restored = Plan::replay(
            [target.width(), target.height()],
            original.strokes.clone(),
            original.metrics.reference_pixels,
        )
        .unwrap();
        assert_eq!(restored.strokes, original.strokes);
        assert_eq!(restored.preview(), original.preview());
        let expected = compare_same_size(&target, original.preview());
        assert!(expected.missed_pixels > 0);
        assert_eq!(restored.metrics.painted_pixels, expected.painted_pixels);
        assert_eq!(restored.metrics.missed_pixels, expected.missed_pixels);
        assert_eq!(restored.metrics.coverage, expected.coverage);
        assert_eq!(restored.metrics.error, expected.error);
        assert_eq!(
            restored.metrics.color_changes,
            original.metrics.color_changes
        );
        assert_eq!(
            restored.metrics.travel_pixels,
            original.metrics.travel_pixels
        );
    }

    #[test]
    fn replay_rejects_unsafe_dimensions_strokes_and_overdraw() {
        let dot = Stroke {
            start: [2, 2],
            end: [2, 2],
            offset_px: [0; 2],
            radius: 1,
            color: BLACK.0,
        };
        assert_eq!(
            Plan::replay([0, 3], vec![dot], 5).unwrap_err(),
            PlanError::EmptyCanvas
        );
        assert!(matches!(
            Plan::replay([u32::MAX; 2], vec![dot], 5),
            Err(PlanError::CanvasTooLarge(_))
        ));
        for invalid in [
            Stroke { end: [3, 3], ..dot },
            Stroke { end: [9, 2], ..dot },
            Stroke {
                end: [u32::MAX, 2],
                ..dot
            },
            Stroke {
                radius: u8::MAX,
                ..dot
            },
            Stroke {
                color: CLEAR.0,
                ..dot
            },
            Stroke {
                color: RED.0,
                ..dot
            },
        ] {
            assert!(Plan::replay([10, 10], vec![dot, invalid], 10).is_err());
        }
        assert!(Plan::replay([5, 5], vec![dot; 100], 5).is_err());
        assert_eq!(
            Plan::replay([5, 5], vec![dot], 4).unwrap_err(),
            PlanError::InvalidReference
        );
    }

    #[test]
    fn finishes_all_coarse_color_batches_before_detail() {
        let target = separated_color_regions();
        let plan = Arc::new(plan(&target, Quality::HighQuality, 0).unwrap());
        for color in [BLACK.0, RED.0] {
            assert!(
                plan.strokes
                    .iter()
                    .any(|stroke| stroke.color == color && stroke.radius > 0)
            );
        }
        assert!(plan.strokes.windows(2).all(|pair| {
            pair[0].radius > pair[1].radius
                || (pair[0].radius == pair[1].radius && pair[0].color <= pair[1].color)
        }));
        assert_eq!(plan.strokes.last().unwrap().radius, 0);

        let (width, height) = target.dimensions();
        let (pixels, _) = target.as_raw().as_chunks::<4>();
        for &stroke in &plan.strokes {
            visit_spans(stroke, width as usize, height as usize, |start, end| {
                assert!(
                    pixels[start..end]
                        .iter()
                        .all(|&pixel| pixel == stroke.color)
                );
            });
        }
        let mut simulator = Simulator::new(plan);
        assert!(simulator.start());
        finish(&mut simulator);
        assert_eq!(compare_same_size(&target, simulator.canvas()).error, 0.0);
    }

    #[test]
    fn radius_limits_apply_to_every_quality_without_changing_detail_loss() {
        let target = separated_color_regions();
        for quality in Quality::ALL {
            for limit in [0, 1] {
                let plan = plan_with_radius_limit(&target, quality, 8, Some(limit)).unwrap();
                assert_eq!(
                    plan.strokes.iter().map(|stroke| stroke.radius).max(),
                    Some(limit),
                    "{quality:?}"
                );
                assert_eq!(plan.metrics.spill_pixels, 0);
                assert_eq!(plan.metrics.mismatched_pixels, 0);
                if limit == 0 {
                    let allows_loss =
                        matches!(quality, Quality::Turbo | Quality::Fast | Quality::Balanced);
                    assert_eq!(plan.preview().get_pixel(25, 37)[3] == 0, allows_loss);
                    assert_eq!(plan.preview().get_pixel(54, 37)[3] == 0, allows_loss);
                }
            }
        }
    }

    #[test]
    fn bounded_loss_never_leaks_and_plans_are_deterministic() {
        let target = RgbaImage::from_fn(57, 55, |x, y| match (x + y) % 4 {
            0 => BLACK,
            2 => RED,
            _ => CLEAR,
        });
        let exact = plan(&target, Quality::UltraDetail, 0).unwrap();
        let turbo = plan(&target, Quality::Turbo, 0).unwrap();
        let repeat = plan(&target, Quality::Turbo, 0).unwrap();
        assert!(turbo.strokes.len() < exact.strokes.len());
        assert!(turbo.metrics.missed_pixels > 0);
        assert!(turbo.metrics.missed_pixels * 100 <= turbo.metrics.reference_pixels * 8);
        assert_eq!(turbo.metrics.spill_pixels, 0);
        assert_eq!(turbo.metrics.mismatched_pixels, 0);
        assert_eq!(turbo.strokes, repeat.strokes);
        assert_eq!(turbo.preview(), repeat.preview());
    }

    #[test]
    fn narrow_runs_use_vertical_strokes_and_preserve_endpoints() {
        let target = RgbaImage::from_pixel(1, MAX_STROKE_LENGTH as u32 + 31, RED);
        let plan = plan(&target, Quality::UltraDetail, 0).unwrap();
        assert_eq!(plan.strokes.len(), 2);
        assert_eq!(plan.preview(), &target);
    }

    #[test]
    fn discrete_radius_two_disk_has_measured_footprint() {
        let stroke = Stroke {
            start: [2, 2],
            end: [2, 2],
            offset_px: [0; 2],
            radius: 2,
            color: RED.0,
        };
        let mut canvas = RgbaImage::new(5, 5);
        apply_stroke(&mut canvas, &mut [0; 25], stroke, BrushShape::Disk, 1);
        let rows: Vec<usize> = (0..5)
            .map(|y| (0..5).filter(|&x| canvas.get_pixel(x, y)[3] != 0).count())
            .collect();
        assert_eq!(rows, [1, 3, 5, 3, 1]);
        assert_eq!(*canvas.get_pixel(2, 2), RED);
    }

    #[test]
    fn explicit_start_latency_pause_cancellation_and_recovery() {
        let target = RgbaImage::from_fn(19, 11, |x, y| if (x + y) % 2 == 0 { RED } else { BLACK });
        let plan = Arc::new(plan(&target, Quality::UltraDetail, 0).unwrap());
        let mut simulator = Simulator::new(Arc::clone(&plan));
        let frame = Duration::from_millis(50);
        let latency = Duration::from_secs(60);
        assert_eq!(simulator.advance(frame), 0);
        assert_eq!(simulator.state(), SimulatorState::Ready);
        assert!(!simulator.resume());
        simulator.set_stroke_latency(latency);
        assert!(simulator.start());
        let tick = simulator.active_since.unwrap();
        assert_eq!(simulator.advance_at(Duration::ZERO, tick), 0);
        assert_eq!(simulator.advance_at(frame, tick), 1);
        let first = simulator.canvas().clone();
        assert_eq!(simulator.advance_at(frame, tick), 0);
        assert!(simulator.pause());
        assert_eq!(simulator.advance_at(frame, tick + latency), 0);
        assert!(simulator.cancel());
        assert_eq!(simulator.advance_at(frame, tick + latency), 0);
        assert_eq!(simulator.canvas(), &first);
        assert_eq!(simulator.recorded_strokes(), &plan.strokes[..1]);
        assert!(simulator.undo());
        assert_eq!(simulator.comparison().painted_pixels, 0);
        assert!(simulator.redo());
        assert_eq!(simulator.canvas(), &first);
        assert!(simulator.resume());
        let tick = simulator.active_since.unwrap();
        assert_eq!(simulator.advance_at(frame, tick + latency * 2), 3);
        simulator.set_stroke_latency(Duration::ZERO);
        finish(&mut simulator);
        assert_eq!(simulator.canvas(), plan.preview());
        assert_eq!(simulator.status().estimated_remaining, Duration::ZERO);
        assert_eq!(simulator.progress(), 1.0);
    }

    #[test]
    fn undo_redo_restores_overlapping_strokes_without_erasing_earlier_paint() {
        let target = RgbaImage::from_pixel(25, 16, BLACK);
        let plan = Arc::new(plan(&target, Quality::Custom, 3).unwrap());
        let mut simulator = Simulator::new(Arc::clone(&plan));
        assert!(simulator.start());
        finish(&mut simulator);
        assert!(
            plan.strokes
                .iter()
                .filter(|stroke| stroke.radius == 3)
                .count()
                >= 2
        );
        let mut expected = RgbaImage::new(target.width(), target.height());
        let mut owners = vec![0; target.as_raw().len() / 4];
        while simulator.undo() {
            expected.as_mut().fill(0);
            owners.fill(0);
            for (i, &stroke) in simulator.recorded_strokes().iter().enumerate() {
                apply_stroke(
                    &mut expected,
                    &mut owners,
                    stroke,
                    plan.brush_shape,
                    i as u32 + 1,
                );
            }
            assert_eq!(simulator.canvas(), &expected);
        }
        assert_eq!(simulator.comparison().painted_pixels, 0);
        while simulator.redo() {}
        assert_eq!(simulator.canvas(), &target);
        assert_eq!(simulator.state(), SimulatorState::Completed);
    }

    #[test]
    fn applies_measured_batches_but_caps_work_under_low_frame_rates() {
        let target = RgbaImage::from_fn(95, 95, |x, y| if (x + y) % 2 == 0 { RED } else { BLACK });
        let plan = Arc::new(plan(&target, Quality::UltraDetail, 0).unwrap());
        let mut simulator = Simulator::new(Arc::clone(&plan));
        assert_eq!(
            simulator.status().estimated_remaining,
            plan.metrics.estimated_time
        );
        assert!(simulator.start());
        let applied = simulator.advance(Duration::from_secs(1));
        assert!(applied > 0 && applied <= MAX_FRAME_STROKES);
        assert!(simulator.status().elapsed > Duration::ZERO);
        assert!(simulator.status().progress < 1.0);
        finish(&mut simulator);
        assert_eq!(simulator.status().estimated_remaining, Duration::ZERO);
        assert_eq!(simulator.canvas(), &target);
    }

    #[test]
    fn empty_and_oversized_canvases_and_operation_limits_are_explicit() {
        assert_eq!(
            plan(&RgbaImage::new(0, 2), Quality::Turbo, 0).unwrap_err(),
            PlanError::EmptyCanvas
        );
        let target = RgbaImage::new(1, MAX_PLAN_PIXELS as u32 + 1);
        assert_eq!(
            plan(&target, Quality::Turbo, 0).unwrap_err(),
            PlanError::CanvasTooLarge(MAX_PLAN_PIXELS + 1)
        );
        let mut simulator = Simulator::new(Arc::new(
            plan(&RgbaImage::new(5, 5), Quality::Turbo, 0).unwrap(),
        ));
        assert_eq!(simulator.state(), SimulatorState::Ready);
        assert!(simulator.start());
        assert_eq!(simulator.state(), SimulatorState::Completed);
        let target =
            RgbaImage::from_fn(513, 512, |x, y| if (x + y) % 2 == 0 { RED } else { BLACK });
        assert_eq!(
            plan(&target, Quality::UltraDetail, 0).unwrap_err(),
            PlanError::StrokeLimit
        );
        assert_eq!(
            plan(&target, Quality::Custom, MAX_BRUSH_RADIUS + 1).unwrap_err(),
            PlanError::BrushRadius(MAX_BRUSH_RADIUS + 1)
        );
    }

    #[test]
    fn nearest_neighbor_routing_flips_endpoints_and_reduces_travel_across_stripes() {
        let mut strokes = vec![
            Stroke {
                start: [10, 0],
                end: [50, 0],
                offset_px: [0; 2],
                radius: 0,
                color: BLACK.0,
            },
            Stroke {
                start: [0, 9],
                end: [48, 9],
                offset_px: [0; 2],
                radius: 0,
                color: BLACK.0,
            },
            Stroke {
                start: [10, 1],
                end: [49, 1],
                offset_px: [0; 2],
                radius: 0,
                color: BLACK.0,
            },
        ];
        let (color_changes, travel) = batch_strokes(&mut strokes, None);
        assert_eq!(color_changes, 0);
        // Starts at [10,0]->[50,0], flips [10,1]->[49,1] to [49,1]->[10,1], then [0,9]->[48,9].
        assert_eq!(strokes[0].start, [10, 0]);
        assert_eq!(strokes[1].start, [49, 1]);
        assert_eq!(strokes[1].end, [10, 1]);
        assert_eq!(strokes[2].start, [0, 9]);
        assert!(travel < 20.0, "expected minimal travel, got {travel}");
    }

    #[test]
    fn shortens_greedy_backtracking_between_isolated_details_without_bridging() {
        let mut target = RgbaImage::new(5, 11);
        for (x, y) in [(0, 0), (0, 4), (4, 0), (0, 10)] {
            target.put_pixel(x, y, BLACK);
        }
        let result = plan(&target, Quality::Custom, 0).unwrap();
        // Taking the nearest vertical dot first would require a final jump
        // from (4, 0) to (0, 10), for more than 20 pixels in total.
        assert!(result.metrics.travel_pixels < 16.0);
        let replay = Plan::replay([5, 11], result.strokes, 4).unwrap();
        assert_eq!(replay.preview(), &target);
    }

    #[test]
    fn square_brush_finishes_dark_lines_and_bright_highlights_after_their_surrounds() {
        let base = [172, 142, 110, 255];
        let shadow = [52, 33, 23, 255];
        let specular = [252, 251, 242, 255];
        let equal_luma = [20, 185, 124, 255];
        let target = RgbaImage::from_fn(13, 11, |x, y| {
            image::Rgba(match (x, y) {
                (4..=8, 3) => shadow,
                (6, 7) => specular,
                (2, 6..=8) => equal_luma,
                (0, 0) => [0; 4],
                _ => base,
            })
        });
        let plan =
            plan_with_options(&target, Quality::Custom, 0, None, BrushShape::Square, true).unwrap();
        let last_fill = plan.strokes.iter().rposition(|s| s.color == base).unwrap();
        for accent in [shadow, specular, equal_luma] {
            assert!(plan.strokes.iter().position(|s| s.color == accent).unwrap() > last_fill);
        }
        let replay = Plan::replay_with_shape(
            [target.width(), target.height()],
            plan.strokes,
            plan.metrics.reference_pixels,
            BrushShape::Square,
        )
        .unwrap();
        assert_eq!(replay.preview(), &target);
    }

    #[test]
    fn spatial_route_uses_the_previous_colors_endpoint_outside_the_batch() {
        let strokes = [[10, 52], [30, 30], [50, 10]].map(|point| Stroke {
            start: point,
            end: point,
            offset_px: [0; 2],
            radius: 0,
            color: BLACK.0,
        });
        for anchor in [[0, 0], [0, 30], [30, 0], [100, 100]] {
            let mut expected = strokes;
            let mut actual = strokes;
            route_batch_scan(&mut expected, Some(anchor));
            route_batch_spatial(&mut actual, Some(anchor));
            assert_eq!(actual, expected, "anchor: {anchor:?}");
        }
    }

    #[test]
    fn spatial_batch_router_matches_scan_on_large_batches_without_dropping_strokes() {
        let make_strokes = || {
            (0..2200_u32)
                .map(|i| {
                    let x = (i * 37) % 500;
                    let y = (i * 19) % 400;
                    Stroke {
                        start: [x, y],
                        end: [x + 5, y],
                        offset_px: [0; 2],
                        radius: 0,
                        color: BLACK.0,
                    }
                })
                .collect::<Vec<_>>()
        };
        let mut a = make_strokes();
        let mut b = make_strokes();
        b.sort_unstable_by_key(|stroke| {
            (
                stroke.start[1],
                stroke.start[0],
                stroke.end[1],
                stroke.end[0],
            )
        });
        let (_, travel_spatial) = batch_strokes(&mut a, None);
        let travel_scan_pos = route_batch_scan(&mut b, None);
        assert_eq!(a.len(), 2200);
        assert_eq!(a.last().unwrap().end, travel_scan_pos);
        assert_eq!(a, b);
        assert!(travel_spatial < 15_000.0);
    }

    #[test]
    fn square_brush_reduces_coarse_strokes_with_full_coverage_and_replay_round_trip() {
        let target = RgbaImage::from_pixel(80, 60, BLACK);
        let disk =
            plan_with_options(&target, Quality::Balanced, 0, None, BrushShape::Disk, true).unwrap();
        let square = plan_with_options(
            &target,
            Quality::Balanced,
            0,
            None,
            BrushShape::Square,
            true,
        )
        .unwrap();
        assert_eq!(square.brush_shape, BrushShape::Square);
        let disk_coarse = disk.strokes.iter().filter(|s| s.radius > 0).count();
        let square_coarse = square.strokes.iter().filter(|s| s.radius > 0).count();
        assert!(
            square_coarse < disk_coarse,
            "expected fewer coarse square strokes ({square_coarse}) than disk ({disk_coarse})"
        );
        assert!(
            square.strokes.len() < disk.strokes.len(),
            "expected fewer total square strokes ({}) than disk ({})",
            square.strokes.len(),
            disk.strokes.len()
        );
        assert_eq!(square.metrics.coverage, 1.0);
        assert_eq!(square.metrics.spill_pixels, 0);
        assert_eq!(square.metrics.mismatched_pixels, 0);
        assert_eq!(square.metrics.error, 0.0);
        assert_eq!(square.preview(), &target);

        let restored = Plan::replay_with_shape(
            [target.width(), target.height()],
            square.strokes.clone(),
            square.metrics.reference_pixels,
            BrushShape::Square,
        )
        .unwrap();
        assert_eq!(restored.brush_shape, BrushShape::Square);
        assert_eq!(restored.preview(), square.preview());
        assert_eq!(
            restored.metrics.matched_pixels,
            square.metrics.matched_pixels
        );
    }
}
