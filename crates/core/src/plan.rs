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
const MAX_STROKE_LENGTH: usize = 192;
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stroke {
    pub start: [u32; 2],
    pub end: [u32; 2],
    pub radius: u8,
    pub color: Color,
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
    preview: RgbaImage,
}

impl Plan {
    pub fn preview(&self) -> &RgbaImage {
        &self.preview
    }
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
}

pub fn plan(target: &RgbaImage, quality: Quality, custom_radius: u8) -> Result<Plan, PlanError> {
    let started = Instant::now();
    let (width, height) = target.dimensions();
    let area = u64::from(width) * u64::from(height);
    if area == 0 {
        return Err(PlanError::EmptyCanvas);
    }
    if area > MAX_PLAN_PIXELS {
        return Err(PlanError::CanvasTooLarge(area));
    }
    let profile = quality.profile(custom_radius)?;
    let reference_pixels = target.pixels().filter(|pixel| pixel[3] != 0).count();
    let mut preview = RgbaImage::new(width, height);
    let mut strokes = Vec::new();
    if reference_pixels != 0 {
        let mut planner = Planner {
            target: target.as_raw(),
            painted: preview.as_mut(),
            width: width as usize,
            height: height as usize,
            strokes: &mut strokes,
        };
        if profile.radius != 0 && width.min(height) >= 3 {
            planner.coarse(profile.radius)?;
        }
        planner.refine(
            profile.min_detail_run,
            reference_pixels * profile.loss_percent / 100,
        )?;
    }
    let (color_changes, travel_pixels) = batch_strokes(&mut strokes);
    let comparison = compare_same_size(target, &preview);
    let estimated_time = measure_raster(&strokes);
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
    Ok(Plan {
        strokes,
        metrics,
        preview,
    })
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
    let touched = comparison.matched_pixels + comparison.mismatched_pixels;
    comparison.reference_pixels = touched + comparison.missed_pixels;
    comparison.painted_pixels = touched + comparison.spill_pixels;
    let compared = comparison.reference_pixels + comparison.spill_pixels;
    comparison.coverage = if comparison.reference_pixels == 0 {
        1.0
    } else {
        touched as f32 / comparison.reference_pixels as f32
    };
    comparison.error = if compared == 0 {
        0.0
    } else {
        (compared - comparison.matched_pixels) as f32 / compared as f32
    };
    comparison
}

struct Planner<'a> {
    target: &'a [u8],
    painted: &'a mut [u8],
    width: usize,
    height: usize,
    strokes: &'a mut Vec<Stroke>,
}

impl Planner<'_> {
    fn coarse(&mut self, max_radius: u8) -> Result<(), PlanError> {
        let mut radius = usize::from(max_radius).min((self.width.min(self.height) - 1) / 2);
        let clearance = clearance(self.target, self.width, self.height, radius as u8);
        while radius != 0 {
            // Every candidate center contains a uniform square of this radius,
            // so disk sweeps through adjacent candidates cannot spill into a mask.
            for y in (radius..self.height - radius).step_by(radius + 1) {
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

    fn refine(&mut self, min_run: usize, mut loss_budget: usize) -> Result<(), PlanError> {
        // Finish in the longer available axis. Both rays stop at color boundaries
        // and existing paint, so their scan work is bounded by the chosen stroke.
        for y in 0..self.height {
            for x in 0..self.width {
                let i = y * self.width + x;
                if self.target[4 * i + 3] == 0 || self.painted[4 * i + 3] != 0 {
                    continue;
                }
                let color = color_at(self.target, i);
                let mut horizontal = 1;
                while horizontal < MAX_STROKE_LENGTH.min(self.width - x)
                    && self.needs_color(i + horizontal, color)
                {
                    horizontal += 1;
                }
                let mut vertical = 1;
                while vertical < MAX_STROKE_LENGTH.min(self.height - y)
                    && self.needs_color(i + vertical * self.width, color)
                {
                    vertical += 1;
                }
                if horizontal.max(vertical) < min_run && loss_budget != 0 {
                    loss_budget -= 1;
                    continue;
                }
                let end = if horizontal >= vertical {
                    [x + horizontal - 1, y]
                } else {
                    [x, y + vertical - 1]
                };
                self.push([x, y], end, 0, color)?;
            }
        }
        Ok(())
    }

    fn needs_color(&self, i: usize, color: Color) -> bool {
        self.painted[4 * i + 3] == 0 && color_at(self.target, i) == color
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
            radius,
            color,
        };
        visit_spans(stroke, self.width, self.height, |start, end| {
            for pixel in self.painted[start * 4..end * 4].as_chunks_mut::<4>().0 {
                pixel.copy_from_slice(&color);
            }
        });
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

fn batch_strokes(strokes: &mut [Stroke]) -> (usize, f64) {
    strokes.sort_unstable_by_key(|stroke| {
        let [x, y] = stroke.start;
        let stripe = y / 8;
        let x_key = if stripe % 2 == 0 { x } else { u32::MAX - x };
        (stroke.color, stripe, x_key, y, stroke.end, stroke.radius)
    });
    let mut color_changes = 0;
    let mut travel = 0.0;
    let mut previous: Option<Stroke> = None;
    for stroke in strokes {
        if let Some(last) = previous {
            color_changes += usize::from(last.color != stroke.color);
            let start = distance_squared(last.end, stroke.start);
            let end = distance_squared(last.end, stroke.end);
            if end < start {
                std::mem::swap(&mut stroke.start, &mut stroke.end);
            }
            travel += start.min(end).sqrt();
        }
        previous = Some(*stroke);
    }
    (color_changes, travel)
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

fn visit_spans(stroke: Stroke, width: usize, height: usize, mut visit: impl FnMut(usize, usize)) {
    let [x0, y0] = stroke.start.map(|v| v as usize);
    let [x1, y1] = stroke.end.map(|v| v as usize);
    let (left, right) = (x0.min(x1), x0.max(x1));
    let (top, bottom) = (y0.min(y1), y0.max(y1));
    let radius = usize::from(stroke.radius);
    for y in top.saturating_sub(radius)..(bottom + radius + 1).min(height) {
        let dy = top.saturating_sub(y).max(y.saturating_sub(bottom));
        let span = DISK_SPANS[radius][dy];
        let row = y * width;
        let start = left.saturating_sub(span).min(width);
        let end = (right + span + 1).min(width);
        visit(row + start, row + end);
    }
}

fn apply_stroke(canvas: &mut RgbaImage, owners: &mut [u32], stroke: Stroke, ordinal: u32) {
    let (width, height) = canvas.dimensions();
    let rgba: &mut [u8] = canvas.as_mut();
    // Same-color overlaps do not change output. Recording the first stamp per
    // pixel lets undo recover the previous canvas without storing full snapshots.
    visit_spans(stroke, width as usize, height as usize, |start, end| {
        for (owner, pixel) in owners[start..end]
            .iter_mut()
            .zip(rgba[start * 4..end * 4].as_chunks_mut::<4>().0)
        {
            if *owner == 0 {
                *owner = ordinal;
                pixel.copy_from_slice(&stroke.color);
            }
        }
    });
}

fn erase_stroke(canvas: &mut RgbaImage, owners: &mut [u32], stroke: Stroke, ordinal: u32) {
    let (width, height) = canvas.dimensions();
    let rgba: &mut [u8] = canvas.as_mut();
    visit_spans(stroke, width as usize, height as usize, |start, end| {
        for (owner, pixel) in owners[start..end]
            .iter_mut()
            .zip(rgba[start * 4..end * 4].as_chunks_mut::<4>().0)
        {
            if *owner == ordinal {
                *owner = 0;
                pixel.fill(0);
            }
        }
    });
}

fn measure_raster(strokes: &[Stroke]) -> Duration {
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
        apply_stroke(&mut scratch, &mut owners, stroke, 1);
        observed += started.elapsed();
        erase_stroke(&mut scratch, &mut owners, stroke, 1);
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
        assert_eq!(plan.metrics.color_changes, 1);
        assert!(plan.strokes.len() < plan.metrics.reference_pixels / 5);
        let mut simulator = Simulator::new(Arc::clone(&plan));
        assert!(simulator.start());
        finish(&mut simulator);
        assert_eq!(simulator.canvas(), plan.preview());
        assert_eq!(simulator.comparison().error, 0.0);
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
        let target = RgbaImage::from_pixel(1, 223, RED);
        let plan = plan(&target, Quality::UltraDetail, 0).unwrap();
        assert_eq!(plan.strokes.len(), 2);
        assert_eq!(plan.preview(), &target);
    }

    #[test]
    fn discrete_radius_two_disk_has_measured_footprint() {
        let stroke = Stroke {
            start: [2, 2],
            end: [2, 2],
            radius: 2,
            color: RED.0,
        };
        let mut canvas = RgbaImage::new(5, 5);
        apply_stroke(&mut canvas, &mut [0; 25], stroke, 1);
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
                apply_stroke(&mut expected, &mut owners, stroke, i as u32 + 1);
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
}
