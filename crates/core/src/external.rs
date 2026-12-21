//! Calibrates a physical brush and plans its strokes in a logical grid.

mod layers;
pub mod surface;
mod tattoo;

use std::collections::HashSet;
use std::sync::Arc;

use image::{Rgba, RgbaImage, imageops};
use thiserror::Error;

use crate::{art, plan, vision};

const MAX_GRID_CELLS: u64 = plan::MAX_PLAN_PIXELS;

/// Inclusive top-left and bottom-right corners in physical screen pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Canvas {
    pub first: [i32; 2],
    pub last: [i32; 2],
}

/// A selectable palette color and its calibrated physical screen location.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Swatch {
    pub point: [i32; 2],
    pub color: [u8; 3],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Artwork,
    /// Use the unpainted surface for pale highlights in a tattoo.
    SkinHighlights,
    /// Stretch the artwork's tone range over neutral pigments and bare skin.
    BlackGrey,
    /// The image already contains pigments. Keep the physical probe for stroke planning.
    TouchUp {
        opacity: u8,
    },
    Solid([u8; 3]),
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ExternalError {
    #[error("Calibrate the canvas from its top-left to its bottom-right corner.")]
    InvertedCanvas,
    #[error("Brush diameter must be at least one physical pixel.")]
    ZeroDiameter,
    #[error("The brush does not fit inside the calibrated canvas margins.")]
    BrushDoesNotFit,
    #[error(
        "The calibrated grid exceeds {limit} cells. Use a larger brush or a smaller canvas.",
        limit = MAX_GRID_CELLS
    )]
    GridTooLarge,
    #[error("Record at least one palette swatch.")]
    MissingSwatches,
    #[error("Two colors are recorded for the same palette point.")]
    ConflictingSwatch,
    #[error("Record no more than {limit} distinct palette colors.", limit = art::MAX_PALETTE_COLORS)]
    TooManyColors,
    #[error("Load artwork before planning an artwork run.")]
    MissingArtwork,
    #[error("Artwork dimensions must both be nonzero.")]
    EmptyArtwork,
    #[error(
        "The artwork has no paintable pixels in the box. Check fit, transparency and the silhouette."
    )]
    NoPaintablePixels,
    #[error("Only highlights remain. Turn off Skin highlights to paint the light areas.")]
    OnlySkinHighlights,
    #[error(
        "Black & Grey needs a brush measurement and at least two neutral inks in the Tattoo Chair."
    )]
    MissingGreyRange,
    #[error(transparent)]
    Plan(#[from] plan::PlanError),
}

/// A lattice of brush centers inside the calibrated canvas. In stacked views
/// the last step on each axis may be shorter to land on the safe edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mapping {
    origin: [i32; 2],
    size: [u32; 2],
    pitch: u32,
    fixed_diameter: Option<u32>,
    last_step_trim: [u32; 2],
}

fn brush_diameter(pitch: u32, radius: u8, overlap: f32) -> f64 {
    let overlap = if overlap.is_finite() {
        overlap.clamp(1.0, 1.5)
    } else {
        1.0
    };
    (f64::from(overlap) + 2.0 * f64::from(radius)) * f64::from(pitch)
}

impl Mapping {
    /// `diameter` is the actual brush diameter measured in physical screen pixels.
    pub fn new(canvas: Canvas, diameter: u32) -> Result<Self, ExternalError> {
        Self::with_overlap(canvas, diameter, 1.0)
    }

    /// Keep the grid pitch but reserve margins for the full base brush footprint.
    pub fn with_overlap(canvas: Canvas, pitch: u32, overlap: f32) -> Result<Self, ExternalError> {
        Self::with_brush(canvas, pitch, overlap, None, plan::BrushShape::Disk)
    }

    /// A fixed nib has a measured width independent of both pitch and slider overlap.
    pub fn with_brush(
        canvas: Canvas,
        pitch: u32,
        overlap: f32,
        fixed_diameter: Option<u32>,
        shape: plan::BrushShape,
    ) -> Result<Self, ExternalError> {
        Self::build(canvas, pitch, overlap, fixed_diameter, shape, false)
    }

    fn build(
        canvas: Canvas,
        pitch: u32,
        overlap: f32,
        fixed_diameter: Option<u32>,
        shape: plan::BrushShape,
        stacked: bool,
    ) -> Result<Self, ExternalError> {
        if pitch == 0 || fixed_diameter == Some(0) {
            return Err(ExternalError::ZeroDiameter);
        }
        // Widen before subtracting because corners can span the signed screen range.
        let spans: [i64; 2] = std::array::from_fn(|axis| {
            i64::from(canvas.last[axis]) - i64::from(canvas.first[axis])
        });
        if spans.iter().any(|&span| span < 0) {
            return Err(ExternalError::InvertedCanvas);
        }
        let step = i64::from(pitch);
        let mut origin = canvas.first;
        let mut size = [0; 2];
        let mut last_step_trim = [0; 2];
        for axis in 0..2 {
            let (offset, intervals, trim) = if stacked && let Some(d) = fixed_diameter {
                // Side edges are already inset by the silhouette mask. At the
                // cuts between stacked views reserve one physical row, as for
                // the one-pixel reference. An even stamp extends one pixel
                // farther toward the start than toward the end of each axis.
                let guard = i64::from(axis == 1);
                let free = spans[axis] + 1 - i64::from(d) - 2 * guard;
                if free < 0 {
                    return Err(ExternalError::BrushDoesNotFit);
                }
                let count = (free + step - 1) / step;
                (i64::from(d / 2) + guard, count, count * step - free)
            } else if shape == plan::BrushShape::Square
                && fixed_diameter.is_none()
                && overlap == 1.0
            {
                // Inclusive bounds: a square at x covers [x - step/2, x - step/2 + step).
                // Reserve whole cells, not two rounded radii around each end.
                let extent = spans[axis] + 1;
                if extent < step {
                    return Err(ExternalError::BrushDoesNotFit);
                }
                (step / 2 + extent % step / 2, extent / step - 1, 0)
            } else {
                // Ordinary views center an evenly spaced grid with a full
                // rounded-up radius on both sides.
                let diameter =
                    fixed_diameter.map_or_else(|| brush_diameter(pitch, 0, overlap), f64::from);
                let margin = (diameter / 2.0).ceil() as i64;
                let free = spans[axis] - 2 * margin;
                if free < 0 {
                    return Err(ExternalError::BrushDoesNotFit);
                }
                (margin + free % step / 2, free / step, 0)
            };
            origin[axis] = (i64::from(origin[axis]) + offset) as i32;
            size[axis] = u32::try_from(intervals + 1).map_err(|_| ExternalError::GridTooLarge)?;
            last_step_trim[axis] = trim as u32;
        }
        if u64::from(size[0]) * u64::from(size[1]) > MAX_GRID_CELLS {
            return Err(ExternalError::GridTooLarge);
        }
        Ok(Self {
            origin,
            size,
            pitch,
            fixed_diameter,
            last_step_trim,
        })
    }

    pub fn fixed_diameter(&self) -> Option<u32> {
        self.fixed_diameter
    }

    pub fn size(&self) -> [u32; 2] {
        self.size
    }

    pub fn pitch(&self) -> u32 {
        self.pitch
    }

    pub fn screen(&self, [x, y]: [u32; 2]) -> Option<[i32; 2]> {
        if x >= self.size[0] || y >= self.size[1] {
            return None;
        }
        Some([self.coordinate(0, x), self.coordinate(1, y)])
    }

    /// Resolve a recorded drag on the lattice, before live Orbit seam adjustments.
    /// A translated center must stay strictly before the next lattice point.
    pub fn screen_stroke(&self, stroke: &plan::Stroke) -> Option<[[i32; 2]; 2]> {
        let mut points = [self.screen(stroke.start)?, self.screen(stroke.end)?];
        if stroke.offset_px == [0; 2] {
            return Some(points);
        }
        if self.fixed_diameter != Some(5) || self.pitch != 2 || stroke.radius != 0 {
            return None;
        }
        for (axis, &shift) in stroke.offset_px.iter().enumerate() {
            if shift == 0 {
                continue;
            }
            let last = stroke.start[axis].max(stroke.end[axis]);
            if shift != 1
                || last + 1 >= self.size[axis]
                || self
                    .coordinate(axis, last)
                    .abs_diff(self.coordinate(axis, last + 1))
                    <= 1
            {
                return None;
            }
            for point in &mut points {
                point[axis] += 1;
            }
        }
        Some(points)
    }

    fn coordinate(&self, axis: usize, i: u32) -> i32 {
        let trim = if i + 1 == self.size[axis] {
            self.last_step_trim[axis]
        } else {
            0
        };
        // Valid lattice indices cannot extend beyond the calibrated i32 corners.
        (i64::from(self.origin[axis]) + i64::from(i) * i64::from(self.pitch) - i64::from(trim))
            as i32
    }
}

/// Continuous physical diameter range controlled by an external editor's brush-size slider.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BrushRange {
    pub min_diameter_px: f32,
    pub max_diameter_px: f32,
}

impl BrushRange {
    /// Physical brush diameter (in screen pixels) represented by a planned `Stroke.radius`.
    pub fn physical_diameter(self, grid_pitch: u32, radius: u8) -> u32 {
        (2 * u32::from(radius) + 1).saturating_mul(grid_pitch.max(1))
    }

    /// Maps a planned `Stroke.radius` to a normalized `[0.0, 1.0]` slider ratio.
    pub fn slider_ratio(self, grid_pitch: u32, radius: u8) -> f32 {
        self.ratio_for_diameter(self.physical_diameter(grid_pitch, radius) as f32)
    }

    fn ratio_for_diameter(self, target: f32) -> f32 {
        self.ratio_for_diameter_gamma(target, 1.0)
    }

    /// Maps a target physical diameter to `[0.0, 1.0]` using power-law `gamma` (`1.0` = linear).
    pub fn ratio_for_diameter_gamma(self, target: f32, gamma: f32) -> f32 {
        let span = self.max_diameter_px - self.min_diameter_px;
        if !span.is_finite() || span <= f32::EPSILON {
            return 0.0;
        }
        let linear = ((target - self.min_diameter_px) / span).clamp(0.0, 1.0);
        if gamma.is_finite() && gamma > 0.0 && (gamma - 1.0).abs() > 1e-4 {
            linear.powf(1.0 / gamma).clamp(0.0, 1.0)
        } else {
            linear
        }
    }

    /// Maps a target physical diameter to `[0.0, 1.0]` with a lower slider deadzone and gamma curve.
    pub fn ratio_for_diameter_deadzone(self, target: f32, deadzone_ratio: f32, gamma: f32) -> f32 {
        let span = self.max_diameter_px - self.min_diameter_px;
        if !span.is_finite() || span <= f32::EPSILON {
            return 0.0;
        }
        let linear = ((target - self.min_diameter_px) / span).clamp(0.0, 1.0);
        if linear <= 0.0 {
            return 0.0;
        }
        let shaped = if gamma.is_finite() && gamma > 0.0 && (gamma - 1.0).abs() > 1e-4 {
            linear.powf(1.0 / gamma).clamp(0.0, 1.0)
        } else {
            linear
        };
        let dz = if deadzone_ratio.is_finite() {
            deadzone_ratio.clamp(0.0, 0.95)
        } else {
            0.0
        };
        (dz + shaped * (1.0 - dz)).clamp(0.0, 1.0)
    }

    /// True when the brush size does not vary across the slider range.
    pub fn is_fixed(self) -> bool {
        let span = self.max_diameter_px - self.min_diameter_px;
        !span.is_finite() || span <= f32::EPSILON
    }

    /// Largest `coarse_radius` whose physical diameter fits within `max_diameter_px`.
    pub fn max_coarse_radius(self, grid_pitch: u32) -> u8 {
        self.max_coarse_radius_with_overlap(grid_pitch, 1.0)
    }

    pub fn max_coarse_radius_with_overlap(self, grid_pitch: u32, overlap: f32) -> u8 {
        if !self.max_diameter_px.is_finite() {
            return 0;
        }
        let pitch = grid_pitch.max(1);
        let spare = f64::from(self.max_diameter_px) - brush_diameter(pitch, 0, overlap);
        let radius = (spare / (2.0 * f64::from(pitch))).floor();
        radius.clamp(0.0, f64::from(plan::MAX_BRUSH_RADIUS)) as u8
    }
}

/// Coordinate frame of a `vision::Mask` passed to `prepare_with_options`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaskSpace {
    /// Sample via `mapping.screen([x, y])` against `mask.bounds`.
    Screen,
    /// A client-capture mask sampled at physical centers relative to the window origin.
    Capture { origin: [i32; 2] },
    /// Sample normalized `(x + 0.5) / width` across `mask.bounds`.
    Canvas,
}

/// How source artwork occupies the calibrated painting box.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum ArtworkFit {
    #[default]
    Contain,
    Cover,
    Stretch,
}

#[derive(Clone, Copy, Debug)]
pub struct BodyMask<'a> {
    pub mask: &'a vision::Mask,
    pub space: MaskSpace,
}

#[derive(Clone, Debug)]
pub struct PrepareOptions<'a> {
    pub canvas: Canvas,
    /// Spacing of adjacent brush centers in physical pixels.
    pub diameter: u32,
    /// Adjustable brush diameter divided by spacing (1.0 to 1.5).
    pub overlap: f32,
    /// Physical diameter of a non-adjustable nib. Never inferred from spacing.
    pub fixed_diameter: Option<u32>,
    /// Allow removal of redundant layers with a measured fixed nib. Splitting
    /// a drag may not exceed this many dispatched strokes. None keeps all runs.
    pub layer_stroke_limit: Option<usize>,
    /// Align fixed-nib footprints with the vertical cuts between stacked views.
    pub stacked_band: bool,
    /// Mean background RGB and effective ink opacity for artwork color matching.
    pub substrate: Option<([u8; 3], u8)>,
    /// Current client capture and its physical desktop origin, never a previous view.
    pub skin_capture: Option<(&'a RgbaImage, [i32; 2])>,
    /// Multiplicative skin modulation (`0` = pure alpha blend, `166` = Rust Tattoo Chair skin).
    pub skin_tint: u8,
    pub swatches: &'a [Swatch],
    /// For a free-color sign picker each ink is entered at the same HEX field.
    pub picker: Option<InkPicker>,
    pub mode: Mode,
    pub quality: plan::Quality,
    pub coarse_radius: u8,
    pub dither: bool,
    pub ordered_dither: bool,
    pub alpha_threshold: u8,
    pub artwork_fit: ArtworkFit,
    pub body_mask: Option<BodyMask<'a>>,
    /// Areas not yet painted from another angle, separate from the hard silhouette.
    pub unpainted: Option<BodyMask<'a>>,
    pub brush_range: Option<BrushRange>,
    pub brush_shape: plan::BrushShape,
    /// Optional dispatch costs for choosing between lossless, opaque square passes.
    pub square_timing: Option<crate::execution::PaintTiming>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InkPicker {
    pub field: [i32; 2],
    pub limit: usize,
}

impl<'a> PrepareOptions<'a> {
    pub fn mapping(&self) -> Result<Mapping, ExternalError> {
        Mapping::build(
            self.canvas,
            self.diameter,
            self.overlap,
            self.fixed_diameter,
            self.brush_shape,
            self.stacked_band,
        )
    }

    pub fn new(
        canvas: Canvas,
        diameter: u32,
        swatches: &'a [Swatch],
        mode: Mode,
        coarse_radius: u8,
    ) -> Self {
        Self {
            canvas,
            diameter,
            overlap: 1.0,
            fixed_diameter: None,
            layer_stroke_limit: None,
            stacked_band: false,
            substrate: None,
            skin_capture: None,
            skin_tint: 0,
            swatches,
            picker: None,
            mode,
            quality: plan::Quality::Custom,
            coarse_radius,
            dither: false,
            ordered_dither: false,
            alpha_threshold: 128,
            artwork_fit: ArtworkFit::Contain,
            body_mask: None,
            unpainted: None,
            brush_range: None,
            brush_shape: plan::BrushShape::Disk,
            square_timing: None,
        }
    }
}

type CapJoins = HashSet<([u32; 2], [u32; 2])>;

#[derive(Debug)]
pub struct Prepared {
    pub mapping: Mapping,
    pub plan: Arc<plan::Plan>,
    /// Full target if the physical nib covers cells between dispatched runs.
    /// Otherwise the recording's logical preview already is the target.
    verification_ink: Option<RgbaImage>,
    /// Directed edges from a valid center toward an otherwise clipped stamp.
    joins: CapJoins,
    pub swatches: Vec<Swatch>,
    pub brush_range: Option<BrushRange>,
    pub skin_tint: u8,
}

impl Prepared {
    /// Resolve the same physical caps for dispatch and simulation, even when
    /// the route optimizer reversed a run. Orbit joins never add another coat.
    pub fn screen_stroke(&self, stroke: &plan::Stroke) -> Option<[[i32; 2]; 2]> {
        let mut points = self.mapping.screen_stroke(stroke)?;
        if self.joins.is_empty() || stroke.start == stroke.end || stroke.offset_px != [0; 2] {
            return Some(points);
        }
        let axis = usize::from(stroke.start[1] != stroke.end[1]);
        let forward = if stroke.start[axis] < stroke.end[axis] {
            1
        } else {
            -1
        };
        for (point, (end, sign)) in points
            .iter_mut()
            .zip([(stroke.start, -forward), (stroke.end, forward)])
        {
            let mut next = end;
            next[axis] = end[axis].wrapping_add_signed(sign);
            if self.joins.contains(&(end, next)) {
                point[axis] += sign;
            }
        }
        Some(points)
    }

    /// Take the original pigment grid once, before starting this view. The
    /// execution recording alone cannot reconstruct cells covered from nearby.
    pub fn take_verification_ink(&mut self) -> RgbaImage {
        self.verification_ink
            .take()
            .unwrap_or_else(|| self.plan.preview().clone())
    }
    pub fn physical_diameter(&self, radius: u8) -> u32 {
        self.mapping
            .fixed_diameter
            .unwrap_or_else(|| (2 * u32::from(radius) + 1).saturating_mul(self.mapping.pitch))
    }

    pub fn slider_ratio(&self, radius: u8) -> Option<f32> {
        self.slider_ratio_with_overlap(radius, 1.0)
    }

    pub fn slider_ratio_with_overlap(&self, radius: u8, overlap: f32) -> Option<f32> {
        self.brush_range.map(|range| {
            range.ratio_for_diameter(brush_diameter(self.mapping.pitch, radius, overlap) as f32)
        })
    }

    pub fn brush_radii(&self) -> Vec<u8> {
        let mut radii: Vec<u8> = self.plan.strokes.iter().map(|s| s.radius).collect();
        radii.sort_unstable();
        radii.dedup();
        radii
    }
}

pub fn prepare(
    image: Option<&RgbaImage>,
    canvas: Canvas,
    diameter: u32,
    swatches: &[Swatch],
    mode: Mode,
    coarse_radius: u8,
) -> Result<Prepared, ExternalError> {
    let options = PrepareOptions::new(canvas, diameter, swatches, mode, coarse_radius);
    prepare_with_options(image, &options)
}

pub fn prepare_with_options(
    image: Option<&RgbaImage>,
    options: &PrepareOptions<'_>,
) -> Result<Prepared, ExternalError> {
    let mapping = options.mapping()?;
    let [width, height] = mapping.size();
    let (mut target, swatches) = match options.mode {
        Mode::Artwork | Mode::SkinHighlights | Mode::BlackGrey | Mode::TouchUp { .. } => {
            let image = image.ok_or(ExternalError::MissingArtwork)?;
            if image.width() == 0 || image.height() == 0 {
                return Err(ExternalError::EmptyArtwork);
            }
            fit_artwork(image, mapping.size(), options)?
        }
        Mode::Solid([r, g, b]) => {
            let mut sample = RgbaImage::from_pixel(1, 1, Rgba([r, g, b, 255]));
            let swatches = artwork_swatches(&sample, options)?;
            surface::quantize_with_mode(&mut sample, &swatches, options)?;
            (
                RgbaImage::from_pixel(width, height, *sample.get_pixel(0, 0)),
                swatches,
            )
        }
    };
    let max_radius = if options.fixed_diameter.is_some() {
        Some(0)
    } else {
        options
            .brush_range
            .map(|range| range.max_coarse_radius_with_overlap(options.diameter, options.overlap))
    };
    // A soft nib needs the adjacent centerlines but not repeated centers.
    // Touch-up skips color matching, not the physical brush calibration.
    let opacity = match options.mode {
        Mode::TouchUp { opacity } => Some(opacity),
        _ => options.substrate.map(|(_, opacity)| opacity),
    };
    let soft_fill = options.skin_tint != 0
        && options.fixed_diameter.is_some()
        && options.brush_shape == plan::BrushShape::Disk
        && opacity.is_some_and(surface::faint_probe);
    let diameter = mapping.fixed_diameter.unwrap_or(1);
    let mut joins = HashSet::new();
    if let Some(body) = options.body_mask {
        apply_body_mask(&mut target, &mapping, body, diameter, None);
    }
    if let Some(unpainted) = options.unpainted {
        // Adjacent soft sweeps normally share a rim. Keeping the whole nib
        // away from the previous sweep leaves a pale seam at every crossing.
        let guard = if soft_fill && diameter > mapping.pitch {
            1
        } else {
            diameter
        };
        let align_caps = options.stacked_band
            && !soft_fill
            && mapping.pitch == 2
            && diameter >= 2
            && options.brush_shape == plan::BrushShape::Disk
            && !matches!(unpainted.space, MaskSpace::Canvas);
        apply_body_mask(
            &mut target,
            &mapping,
            unpainted,
            guard,
            align_caps.then_some(&mut joins),
        );
    }
    let mut plan = plan::plan_with_options(
        &target,
        options.quality,
        options.coarse_radius,
        max_radius,
        options.brush_shape,
        !soft_fill,
    )?;
    // Large brushes can fragment thin lettering and require many extra
    // slider changes. Only opaque, perfectly tiling squares are interchangeable.
    if let Some(timing) = options.square_timing
        && options.brush_shape == plan::BrushShape::Square
        && options.overlap == 1.0
        && options.skin_tint == 0
        && options.substrate.is_none_or(|(_, opacity)| opacity == 255)
        && plan.metrics.missed_pixels == 0
        && plan.strokes.iter().any(|s| s.radius != 0)
    {
        let start = std::time::Instant::now();
        let initial_time = plan.metrics.planning_time;
        let alternative = plan::plan_with_options(
            &target,
            plan::Quality::Custom,
            0,
            None,
            options.brush_shape,
            true,
        );
        match alternative {
            Ok(fine) => {
                if crate::execution::estimate_paint_seconds(&fine, timing)
                    < crate::execution::estimate_paint_seconds(&plan, timing)
                {
                    plan = fine;
                }
            }
            Err(plan::PlanError::StrokeLimit) => {} // Coarse plan still fits the limit.
            Err(error) => return Err(error.into()),
        }
        plan.metrics.planning_time = initial_time + start.elapsed();
    }
    let verification_ink = if let Some(diameter) = options.fixed_diameter
        && let Some(limit) = options.layer_stroke_limit
        && options.skin_tint != 0
        && options.brush_shape == plan::BrushShape::Disk
        && !soft_fill
    {
        layers::reduce(&mut plan, target, mapping, diameter, limit)?
    } else {
        None
    };
    // On a uniform grid, shorter hops in cells are shorter on screen too.
    // Keep soft sweeps in deposit order and never reorder a trimmed end step.
    if !soft_fill && mapping.last_step_trim == [0, 0] {
        plan.shorten_travel();
    }
    Ok(Prepared {
        mapping,
        plan: Arc::new(plan),
        verification_ink,
        joins,
        swatches,
        brush_range: options.brush_range,
        skin_tint: options.skin_tint,
    })
}

fn apply_body_mask(
    target: &mut RgbaImage,
    mapping: &Mapping,
    body: BodyMask<'_>,
    diameter: u32,
    mut joins: Option<&mut CapJoins>,
) {
    let [width, height] = mapping.size();
    // Require the enclosing box, not just the center. This also protects the
    // strip between adjacent fixed-nib centers merged into a continuous drag.
    let half = (diameter / 2) as i32;
    let last = ((diameter - 1) / 2) as i32;
    for y in 0..height {
        for x in 0..width {
            let ink = *target.get_pixel(x, y);
            if ink[3] == 0 {
                continue;
            }
            let at = [x, y];
            let [cx, cy] = mapping.screen(at).expect("in-grid center");
            let inside = |dx: i32, dy: i32| match body.space {
                MaskSpace::Screen => body.mask.at_screen([cx + dx, cy + dy]),
                MaskSpace::Capture { origin } => body.mask.at_screen([
                    (cx + dx).saturating_sub(origin[0]),
                    (cy + dy).saturating_sub(origin[1]),
                ]),
                MaskSpace::Canvas => {
                    let u = (x as f32 + 0.5 + dx as f32 / mapping.pitch as f32) / width as f32;
                    let v = (y as f32 + 0.5 + dy as f32 / mapping.pitch as f32) / height as f32;
                    body.mask.at_normalized(u, v)
                }
            };
            let fits =
                |u, v| (-half..=last).all(|dy| (-half..=last).all(|dx| inside(dx + u, dy + v)));
            if fits(0, 0) {
                continue;
            }
            target.put_pixel(x, y, Rgba([0; 4]));
            // A cut on an odd physical pixel can leave a one-pixel strip
            // between a hard cap and earlier ink. Both cells already passed
            // the silhouette check. Only approach a same-ink cell when the
            // entire intermediate footprint still clears the earlier view.
            if let Some(edges) = joins.as_deref_mut()
                && inside(0, 0)
            {
                for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                    let nx = x.wrapping_add_signed(dx);
                    let ny = y.wrapping_add_signed(dy);
                    if target.get_pixel_checked(nx, ny) == Some(&ink)
                        && mapping
                            .screen([nx, ny])
                            .is_some_and(|[u, v]| u.abs_diff(cx) + v.abs_diff(cy) == 2)
                        && fits(dx, dy)
                    {
                        edges.insert(([nx, ny], at));
                    }
                }
            }
        }
    }
}

fn unique_swatches(swatches: &[Swatch]) -> Result<Vec<Swatch>, ExternalError> {
    if swatches.is_empty() {
        return Err(ExternalError::MissingSwatches);
    }
    for (i, &swatch) in swatches.iter().enumerate() {
        if swatches[i + 1..]
            .iter()
            .any(|other| other.point == swatch.point && other.color != swatch.color)
        {
            return Err(ExternalError::ConflictingSwatch);
        }
    }
    let mut selected: Vec<Swatch> = Vec::new();
    for &swatch in swatches {
        if selected.iter().any(|other| other.color == swatch.color) {
            continue;
        }
        if selected.len() == art::MAX_PALETTE_COLORS {
            return Err(ExternalError::TooManyColors);
        }
        selected.push(swatch);
    }
    Ok(selected)
}

/// Rasterizes one placement, including the transparent margins in Contain mode.
pub fn place_artwork(image: &RgbaImage, [width, height]: [u32; 2], fit: ArtworkFit) -> RgbaImage {
    let (source_width, source_height) = image.dimensions();
    if width == 0 || height == 0 || source_width == 0 || source_height == 0 {
        return RgbaImage::new(width, height);
    }
    let [w, h, sw, sh] = [width, height, source_width, source_height].map(u64::from);
    let round_div = |numerator: u64, denominator: u64| {
        ((numerator + denominator / 2) / denominator).max(1) as u32
    };
    let mut crop = [0, 0, source_width, source_height];
    let size = match fit {
        ArtworkFit::Contain if w * sh <= h * sw => [width, round_div(w * sh, sw)],
        ArtworkFit::Contain => [round_div(h * sw, sh), height],
        ArtworkFit::Cover => {
            if w * sh <= h * sw {
                crop[2] = round_div(w * sh, h);
                crop[0] = (source_width - crop[2]) / 2;
            } else {
                crop[3] = round_div(h * sw, w);
                crop[1] = (source_height - crop[3]) / 2;
            }
            [width, height]
        }
        ArtworkFit::Stretch => [width, height],
    };
    let fitted =
        if crop == [0, 0, source_width, source_height] && size == [source_width, source_height] {
            image.clone()
        } else {
            art::area_resize(image, crop, size)
        };
    if size == [width, height] {
        return fitted;
    }
    let mut target = RgbaImage::new(width, height);
    imageops::replace(
        &mut target,
        &fitted,
        i64::from((width - size[0]) / 2),
        i64::from((height - size[1]) / 2),
    );
    target
}

fn artwork_swatches(
    fitted: &RgbaImage,
    options: &PrepareOptions<'_>,
) -> Result<Vec<Swatch>, ExternalError> {
    let Some(picker) = options.picker else {
        return unique_swatches(options.swatches);
    };
    let colors = art::adaptive::palette(fitted, options.alpha_threshold, picker.limit);
    if colors.is_empty() {
        return Err(ExternalError::NoPaintablePixels);
    }
    Ok(colors
        .into_iter()
        .map(|color| Swatch {
            point: picker.field,
            color,
        })
        .collect())
}

// A narrow stripe can straddle two cells in a foreshortened view. Neither
// half survives a 50% cutoff, even though together they warrant one cell.
// Only recover isolated ridges in binary artwork, never extend a silhouette.
fn preserve_split_lines(fitted: &mut RgbaImage, axis: usize, cutouts: bool) {
    let size = [fitted.width(), fitted.height()];
    for lane in 0..size[1 - axis] {
        let point = |i| if axis == 0 { (i, lane) } else { (lane, i) };
        for i in 1..size[axis].saturating_sub(2) {
            let alpha = |i| {
                let (x, y) = point(i);
                fitted.get_pixel(x, y)[3]
            };
            let a = alpha(i);
            if a == 0 || a == 255 {
                continue;
            }
            let b = alpha(i + 1);
            let sum = u16::from(a) + u16::from(b);
            let (outside, mark) = if a.max(b) < 128 && sum >= 128 {
                (0, 255)
            } else if cutouts && a.min(b) >= 128 && 2 * 255 - sum >= 128 {
                (255, 0)
            } else {
                continue;
            };
            if alpha(i - 1) == outside && alpha(i + 2) == outside {
                let (x, y) = point(i + u32::from(a.abs_diff(mark) > b.abs_diff(mark)));
                fitted.get_pixel_mut(x, y)[3] = mark;
            }
        }
    }
}

fn fit_artwork(
    image: &RgbaImage,
    size: [u32; 2],
    options: &PrepareOptions<'_>,
) -> Result<(RgbaImage, Vec<Swatch>), ExternalError> {
    let mut fitted = place_artwork(image, size, options.artwork_fit);
    let threshold = options.alpha_threshold.max(1);
    let square = options.brush_shape == plan::BrushShape::Square && options.overlap == 1.0;
    if threshold == 128
        && (options.stacked_band || square)
        && (image.width() > size[0] || image.height() > size[1])
        && fitted.pixels().any(|p| !matches!(p[3], 0 | 255))
        && image.pixels().all(|p| matches!(p[3], 0 | 255))
    {
        for axis in 0..2 {
            preserve_split_lines(&mut fitted, axis, square);
        }
    }
    for pixel in fitted.pixels_mut() {
        if pixel[3] >= threshold {
            pixel[3] = 255;
        } else {
            *pixel = Rgba([0; 4]);
        }
    }
    // Derive the inks from the actual crop and grid, not the unused source margins.
    let swatches = artwork_swatches(&fitted, options)?;
    surface::quantize_with_mode(&mut fitted, &swatches, options)?;
    Ok((fitted, swatches))
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHITE: Swatch = Swatch {
        point: [-20, -35],
        color: [255; 3],
    };
    const BLACK: Swatch = Swatch {
        point: [-25, -35],
        color: [0; 3],
    };
    const CANVAS: Canvas = Canvas {
        first: [-14, -11],
        last: [0, 0],
    };

    #[test]
    fn physical_brush_pitch_and_margins_include_negative_coordinates() {
        let fine = Mapping::new(CANVAS, 2).unwrap();
        assert_eq!(fine.size(), [7, 5]);
        assert_eq!(fine.screen([0, 0]), Some([-13, -10]));
        assert_eq!(fine.screen([6, 4]), Some([-1, -2]));
        assert_eq!(fine.screen([7, 4]), None);
        assert_eq!(fine.screen([6, u32::MAX]), None);

        let coarse = Mapping::new(CANVAS, 5).unwrap();
        assert_eq!(coarse.size(), [2, 2]);
        assert_eq!(coarse.screen([0, 0]), Some([-10, -8]));
        assert_eq!(coarse.screen([1, 1]), Some([-5, -3]));
    }

    #[test]
    fn overlap_reserves_margins_and_limits_coarse_strokes_to_the_slider_range() {
        let canvas = Canvas {
            first: [-100; 2],
            last: [0; 2],
        };
        let mut options = PrepareOptions::new(canvas, 4, &[BLACK], Mode::Solid([0; 3]), 4);
        options.overlap = 1.5;
        options.brush_range = Some(BrushRange {
            min_diameter_px: 2.0,
            max_diameter_px: 20.0,
        });
        let prepared = prepare_with_options(None, &options).unwrap();
        assert_eq!(prepared.mapping.size(), [24; 2]);
        assert_eq!(prepared.mapping.screen([0; 2]), Some([-96; 2]));
        assert_eq!(prepared.mapping.screen([23; 2]), Some([-4; 2]));
        // Radius 2 needs 22 px, not the 20 px that would fit without overlap.
        assert_eq!(prepared.brush_radii(), [0, 1]);
        assert_eq!(prepared.slider_ratio_with_overlap(0, 1.5), Some(4.0 / 18.0));
        assert_eq!(
            prepared.slider_ratio_with_overlap(1, 1.5),
            Some(12.0 / 18.0)
        );
    }

    #[test]
    fn artwork_matches_surface_green_but_dispatches_the_original_swatch() {
        let raw = Swatch {
            point: [1, 0],
            color: [80, 152, 32],
        };
        let saturated = Swatch {
            point: [2, 0],
            color: [0, 224, 16],
        };
        let swatches = [raw, saturated];
        let image = RgbaImage::from_pixel(7, 5, Rgba([80, 152, 32, 255]));
        let mut options = PrepareOptions::new(CANVAS, 2, &swatches, Mode::Artwork, 0);
        let direct = prepare_with_options(Some(&image), &options).unwrap();
        assert_eq!(direct.plan.preview(), &image);

        options.substrate = Some(([160, 80, 48], 128));
        options.dither = true;
        let calibrated = prepare_with_options(Some(&image), &options).unwrap();
        assert!(
            calibrated
                .plan
                .strokes
                .iter()
                .all(|s| s.color[..3] == saturated.color)
        );
        let background = RgbaImage::from_pixel(15, 12, Rgba([160, 80, 48, 255]));
        let preview = surface::simulate(&calibrated, &background, CANVAS.first, 128, 1.0);
        assert_eq!(preview.get_pixel(1, 1), image.get_pixel(0, 0));

        options.mode = Mode::Solid(raw.color);
        let solid = prepare_with_options(None, &options).unwrap();
        assert_eq!(solid.plan.preview(), &image);
    }

    #[test]
    fn extreme_corners_do_not_wrap_or_bypass_the_grid_limit() {
        let canvas = Canvas {
            first: [i32::MIN; 2],
            last: [i32::MAX; 2],
        };
        assert_eq!(Mapping::new(canvas, 1), Err(ExternalError::GridTooLarge));
        assert_eq!(
            Mapping::new(canvas, u32::MAX),
            Err(ExternalError::BrushDoesNotFit)
        );
        let mapping = Mapping::new(canvas, u32::MAX - 1).unwrap();
        assert_eq!(mapping.size(), [1, 1]);
        assert_eq!(mapping.screen([0, 0]), Some([-1; 2]));

        let mapping = Mapping::new(canvas, 1 << 30).unwrap();
        assert_eq!(mapping.size(), [3, 3]);
        assert_eq!(mapping.screen([2, 2]), Some([1_073_741_823; 2]));
    }

    #[test]
    fn inverted_and_undersized_calibrations_are_rejected() {
        assert_eq!(Mapping::new(CANVAS, 0), Err(ExternalError::ZeroDiameter));
        assert_eq!(
            Mapping::new(
                Canvas {
                    first: [-14, 1],
                    last: [0, 0],
                },
                2,
            ),
            Err(ExternalError::InvertedCanvas)
        );
        assert_eq!(
            Mapping::new(CANVAS, 11),
            Err(ExternalError::BrushDoesNotFit)
        );
    }

    #[test]
    fn solid_uses_the_first_swatch_for_the_perceptually_closest_color() {
        let duplicate = Swatch {
            point: [-30, -35],
            ..WHITE
        };
        let prepared = prepare(
            None,
            CANVAS,
            2,
            &[BLACK, WHITE, duplicate, WHITE],
            Mode::Solid([112; 3]),
            0,
        )
        .unwrap();
        assert_eq!(prepared.swatches, [BLACK, WHITE]);
        // RGB distance would choose black for this input; OKLab chooses white.
        let expected = RgbaImage::from_pixel(7, 5, Rgba([255; 4]));
        assert_eq!(prepared.plan.preview(), &expected);
        assert_eq!(prepared.plan.strokes.len(), 5);
        assert!(
            prepared
                .plan
                .strokes
                .iter()
                .all(|stroke| stroke.radius == 0)
        );
    }

    #[test]
    fn calibrated_coarse_brush_reduces_runs_without_leaving_grid_ink_uncovered() {
        let canvas = Canvas {
            first: [8, 8],
            last: [100, 100],
        };
        let fine = prepare(None, canvas, 1, &[BLACK], Mode::Solid([0; 3]), 0).unwrap();
        let coarse = prepare(None, canvas, 1, &[BLACK], Mode::Solid([0; 3]), 1).unwrap();
        assert_eq!(fine.plan.preview(), coarse.plan.preview());
        assert!(coarse.plan.strokes.iter().any(|stroke| stroke.radius == 1));
        assert!(coarse.plan.strokes.len() < fine.plan.strokes.len());
    }

    #[test]
    fn missing_or_conflicting_calibration_is_reported() {
        assert_eq!(
            prepare(None, CANVAS, 2, &[], Mode::Solid([0; 3]), 0).unwrap_err(),
            ExternalError::MissingSwatches
        );
        assert_eq!(
            prepare(None, CANVAS, 2, &[BLACK], Mode::Artwork, 0).unwrap_err(),
            ExternalError::MissingArtwork
        );
        assert_eq!(
            prepare(
                None,
                CANVAS,
                2,
                &[
                    WHITE,
                    Swatch {
                        point: BLACK.point,
                        ..WHITE
                    },
                    BLACK,
                ],
                Mode::Solid([0; 3]),
                0,
            )
            .unwrap_err(),
            ExternalError::ConflictingSwatch
        );
    }

    #[test]
    fn portrait_fit_replays_with_clear_margins_and_binary_alpha() {
        let source = RgbaImage::from_fn(1, 3, |_, y| match y {
            0 => Rgba([0, 0, 0, 127]),
            1 => Rgba([0, 0, 0, 128]),
            _ => Rgba([255; 4]),
        });
        let prepared =
            prepare(Some(&source), CANVAS, 2, &[BLACK, WHITE], Mode::Artwork, 0).unwrap();
        let expected = RgbaImage::from_fn(7, 5, |x, y| match (x, y) {
            (2..=3, 2) => Rgba([0, 0, 0, 255]),
            (2..=3, 3..=4) => Rgba([255; 4]),
            _ => Rgba([0; 4]),
        });
        assert_eq!(prepared.plan.preview(), &expected);
        let stroke_count = prepared.plan.strokes.len();
        let mut replay = plan::Simulator::new(prepared.plan);
        assert!(replay.start());
        assert!(replay.pause());
        for _ in 0..stroke_count {
            assert!(replay.redo());
        }
        assert_eq!(replay.canvas(), &expected);
    }

    #[test]
    fn cover_and_stretch_fill_a_tall_box_but_only_cover_crops() {
        let image = RgbaImage::from_fn(8, 4, |x, _| {
            if (3..5).contains(&x) {
                Rgba([255; 4])
            } else {
                Rgba([0, 0, 0, 255])
            }
        });
        let cover = place_artwork(&image, [4, 8], ArtworkFit::Cover);
        assert!(cover.pixels().all(|p| p.0 == [255; 4]));
        let stretch = place_artwork(&image, [4, 8], ArtworkFit::Stretch);
        assert_eq!(stretch.get_pixel(0, 7).0, [0, 0, 0, 255]);
        assert_eq!(stretch.get_pixel(1, 7).0, [128, 128, 128, 255]);
        assert_eq!(
            place_artwork(&image, [4, 8], ArtworkFit::Contain)
                .get_pixel(0, 7)
                .0,
            [0; 4]
        );
    }

    #[test]
    fn every_quality_respects_the_physical_limit_even_on_a_large_canvas() {
        let canvas = Canvas {
            first: [-620, -280],
            last: [620, 280],
        };
        assert_eq!(Mapping::new(canvas, 1).unwrap().size(), [1239, 559]);
        let mut options = PrepareOptions::new(
            Canvas {
                first: [0; 2],
                last: [64; 2],
            },
            2,
            &[BLACK],
            Mode::Solid([0; 3]),
            8,
        );
        options.brush_range = Some(BrushRange {
            min_diameter_px: 2.0,
            max_diameter_px: 5.9,
        });
        for quality in plan::Quality::ALL {
            options.quality = quality;
            let prepared = prepare_with_options(None, &options).unwrap();
            assert_eq!(prepared.brush_radii(), [0], "{quality:?}");
            assert_eq!(prepared.plan.metrics.coverage, 1.0);
        }
    }

    #[test]
    fn multi_radius_coarse_fill_and_brush_range_mapping_work_above_radius_one() {
        let canvas = Canvas {
            first: [0, 0],
            last: [120, 120],
        };
        let range = BrushRange {
            min_diameter_px: 2.0,
            max_diameter_px: 26.0,
        };
        // Max physical diameter 26 px with pitch 2 px -> max cell diameter 13 -> radius 6.
        assert_eq!(range.max_coarse_radius(2), 6);
        let mut opts = PrepareOptions::new(canvas, 2, &[BLACK], Mode::Solid([0; 3]), 8);
        opts.brush_range = Some(range);
        let prepared = prepare_with_options(None, &opts).unwrap();
        let radii = prepared.brush_radii();
        assert!(
            radii.iter().any(|&r| r > 1),
            "expected radius > 1, got {radii:?}"
        );
        assert!(radii.iter().all(|&r| r <= 6));
        assert_eq!(prepared.physical_diameter(0), 2);
        assert_eq!(prepared.physical_diameter(6), 26);
        assert!((prepared.slider_ratio(0).unwrap() - 0.0).abs() < 1e-5);
        assert!((prepared.slider_ratio(6).unwrap() - 1.0).abs() < 1e-5);
    }

    #[test]
    fn conflicting_swatch_is_caught_even_when_color_duplicates_earlier_swatch() {
        let result = prepare(
            None,
            CANVAS,
            2,
            &[
                WHITE,
                Swatch {
                    point: [-40, -40],
                    ..BLACK
                },
                Swatch {
                    point: BLACK.point,
                    ..WHITE
                },
                BLACK,
            ],
            Mode::Solid([0; 3]),
            0,
        );
        assert_eq!(result.unwrap_err(), ExternalError::ConflictingSwatch);
    }

    #[test]
    fn picker_retains_exact_inks_from_the_visible_crop_without_weakening_grid_checks() {
        let canvas = Canvas {
            first: [0, 0],
            last: [9, 9],
        };
        let field = [52, 33];
        let image = RgbaImage::from_fn(16, 8, |x, _| match x {
            4..=7 => Rgba([54, 31, 14, 255]),
            8..=11 => Rgba([194, 123, 80, 255]),
            _ => Rgba([240, 0, 0, 255]),
        });
        let mut opts = PrepareOptions::new(canvas, 1, &[], Mode::Artwork, 0);
        opts.artwork_fit = ArtworkFit::Cover;
        opts.picker = Some(InkPicker { field, limit: 2 });
        let prepared = prepare_with_options(Some(&image), &opts).unwrap();
        assert_eq!(
            prepared.plan.preview(),
            &imageops::crop_imm(&image, 4, 0, 8, 8).to_image()
        );
        assert_eq!(prepared.swatches.len(), 2);
        assert!(prepared.swatches.iter().all(|swatch| swatch.point == field));
        let grid = PrepareOptions::new(canvas, 1, &prepared.swatches, Mode::Artwork, 0);
        assert_eq!(
            prepare_with_options(Some(&image), &grid).unwrap_err(),
            ExternalError::ConflictingSwatch
        );
    }

    #[test]
    fn hex_picker_replays_dense_gradients_without_wrapping_ink_indices_or_dithering_exact_inks() {
        let canvas = Canvas {
            first: [0, 0],
            last: [127, 31],
        };
        // Repeated colors at identical Bayer phases force hits in both color caches.
        let image = RgbaImage::from_fn(128, 32, |x, y| {
            let k = x / 4 + 32 * y;
            Rgba([(k >> 8) as u8 * 64, k as u8, 127, 255])
        });
        let mut opts = PrepareOptions::new(canvas, 1, &[], Mode::Artwork, 0);
        opts.picker = Some(InkPicker {
            field: [150, 42],
            limit: 1024,
        });
        opts.brush_shape = plan::BrushShape::Square;
        for (dither, ordered) in [(false, false), (true, false), (true, true)] {
            opts.dither = dither;
            opts.ordered_dither = ordered;
            let prepared = prepare_with_options(Some(&image), &opts).unwrap();
            assert_eq!(prepared.plan.preview(), &image);
        }
    }

    #[test]
    fn square_sign_miniature_keeps_single_cell_hex_inks_at_both_footprint_limits() {
        // One flat ink and 127 isolated accents, including three corners.
        let mut miniature = RgbaImage::from_pixel(48, 60, Rgba([24, 31, 56, 255]));
        for i in 0..127 {
            let ink = Rgba([i as u8, 231, 173, 255]);
            miniature.put_pixel(i % 16 * 47 / 15, i / 16 * 59 / 7, ink);
        }
        let radius = plan::Quality::Fast.lossless_radius(0).unwrap();
        // These are synthetic inclusive screen boxes, not texture dimensions.
        // Exact tiles reach the last pixel; overlapping stamps keep their guard.
        for (overlap, width, height, margin) in [(1.0, 96, 120, 1), (1.5, 99, 123, 2)] {
            let canvas = Canvas {
                first: [-221, 37],
                last: [-221 + width as i32 - 1, 37 + height as i32 - 1],
            };
            let mut opts = PrepareOptions::new(canvas, 2, &[], Mode::Artwork, radius);
            opts.brush_shape = plan::BrushShape::Square;
            opts.overlap = overlap;
            opts.picker = Some(InkPicker {
                field: [73, 24],
                limit: 128,
            });
            let made = prepare_with_options(Some(&miniature), &opts).unwrap();
            assert_eq!(made.mapping.size(), [48, 60]);
            assert_eq!(made.plan.preview(), &miniature);
            let bare = Rgba([96, 82, 71, 255]);
            let frame = surface::simulate(
                &made,
                &RgbaImage::from_pixel(width, height, bare),
                canvas.first,
                255,
                overlap,
            );
            // With overlap the shared rim depends on draw order, but the
            // center of even a single-cell accent must retain its own ink.
            for (x, y, ink) in miniature.enumerate_pixels() {
                let actual = frame.get_pixel(margin + x * 2, margin + y * 2);
                assert_eq!(actual, ink, "overlap {overlap}, cell {x},{y}");
            }
            for (x, y, pixel) in frame.enumerate_pixels() {
                let painted =
                    overlap == 1.0 || ((1..width - 1).contains(&x) && (1..height - 1).contains(&y));
                assert_eq!(*pixel != bare, painted, "overlap {overlap}, pixel {x},{y}");
            }

            // Removing one physical pixel on each axis crosses a grid step.
            opts.canvas.last = canvas.last.map(|v| v - 1);
            assert_eq!(opts.mapping().unwrap().size(), [47, 59]);
        }
    }

    #[test]
    fn native_sign_and_neon_square_sweeps_tile_to_the_corners_without_filling_cutouts() {
        let cyan = Swatch {
            point: [3, 5],
            color: [0, 245, 220],
        };
        let swatches = [cyan, WHITE];
        // Logical sign size, pitch, inclusive canvas extent, first painted pixel.
        for ([w, h], pitch, [width, height], inset) in [
            ([256, 128], 2, [512, 256], 0),
            ([256, 128], 2, [513, 257], 0),
            ([128, 128], 3, [384, 384], 0),
            ([128, 128], 3, [386, 386], 1),
            ([256, 256], 1, [256, 256], 0),
        ] {
            let image = RgbaImage::from_fn(w, h, |x, y| {
                let dx = x.abs_diff(w / 2);
                let dy = y.abs_diff(h / 2);
                if dx == 0 || dx.max(dy) < 10 {
                    Rgba([0; 4])
                } else if x == 0 || y == 0 || x == w - 1 || y == h - 1 {
                    Rgba([255; 4])
                } else {
                    Rgba([0, 245, 220, 255])
                }
            });
            let canvas = Canvas {
                first: [-530, -73],
                last: [-530 + width as i32 - 1, -73 + height as i32 - 1],
            };
            let mut opts = PrepareOptions::new(canvas, pitch, &swatches, Mode::Artwork, 5);
            opts.brush_shape = plan::BrushShape::Square;
            let made = prepare_with_options(Some(&image), &opts).unwrap();
            assert_eq!(made.mapping.size(), [w, h]);

            // Replay the dispatched squares without the preview's alpha mask:
            // a stamp crossing into the one-cell slit must be visible here.
            let mut frame = RgbaImage::new(width, height);
            for stroke in &made.plan.strokes {
                let [[x, y], [u, v]] = made.mapping.screen_stroke(stroke).unwrap();
                let side = made.physical_diameter(stroke.radius) as i32;
                let left = x.min(u) - canvas.first[0] - side / 2;
                let top = y.min(v) - canvas.first[1] - side / 2;
                for row in top..top + side + (v - y).abs() {
                    for col in left..left + side + (u - x).abs() {
                        frame.put_pixel(col as u32, row as u32, Rgba(stroke.color));
                    }
                }
            }
            for (x, y, pixel) in frame.enumerate_pixels() {
                let expected = x
                    .checked_sub(inset)
                    .zip(y.checked_sub(inset))
                    .and_then(|(u, v)| image.get_pixel_checked(u / pitch, v / pitch));
                assert_eq!(
                    pixel,
                    expected.unwrap_or(&Rgba([0; 4])),
                    "{w}x{h} at {x},{y}"
                );
            }
        }
    }

    #[test]
    fn shrinking_binary_marks_preserves_split_stripes_and_negative_space() {
        let canvas = Canvas {
            first: [0; 2],
            last: [7; 2],
        };
        let mut opts = PrepareOptions::new(canvas, 1, &[BLACK], Mode::Artwork, 0);
        opts.brush_shape = plan::BrushShape::Square;
        opts.artwork_fit = ArtworkFit::Stretch;
        for axis in 0..2 {
            for cutout in [false, true] {
                // Both halves of this feature cover only 1/4 of a cell.
                let source = RgbaImage::from_fn(32, 32, |x, y| {
                    let feature = (15..=16).contains(&[x, y][axis]);
                    Rgba([0, 0, 0, if feature != cutout { 255 } else { 0 }])
                });
                let pass = prepare_with_options(Some(&source), &opts).unwrap();
                for lane in 0..8 {
                    let marked = (0..8).filter(|&i| {
                        let (x, y) = if axis == 0 { (i, lane) } else { (lane, i) };
                        pass.plan.preview().get_pixel(x, y)[3] != 0
                    });
                    assert_eq!(marked.count(), if cutout { 7 } else { 1 });
                }
            }
        }
        let faint = RgbaImage::from_fn(32, 32, |x, _| {
            Rgba([0, 0, 0, if (12..20).contains(&x) { 96 } else { 0 }])
        });
        let pass = prepare_with_options(Some(&faint), &opts).unwrap();
        assert_eq!(pass.plan.metrics.painted_pixels, 0);
    }

    #[test]
    fn hard_orbit_caps_meet_odd_cuts_without_overpainting_or_extending_past_artwork() {
        let origin = [-620, 17];
        let canvas = Canvas {
            first: origin,
            last: [origin[0] + 39, origin[1] + 39],
        };
        let paper = Rgba([210, 146, 115, 255]);
        for d in [4, 5] {
            for axis in [0, 1] {
                let mut opts = PrepareOptions::new(canvas, 2, &[BLACK], Mode::Artwork, 0);
                opts.stacked_band = true;
                opts.fixed_diameter = Some(d);
                opts.artwork_fit = ArtworkFit::Stretch;
                let mapping = opts.mapping().unwrap();
                let [w, h] = mapping.size();
                let center = mapping.screen([8, 8]).unwrap();
                let cross = (center[1 - axis] - origin[1 - axis]) as u32;
                // Stacked passes reserve one row at each vertical cut.
                let clear = 7 + axis as u32..25 + d + axis as u32;
                let mask = vision::Mask {
                    bounds: vision::PixelRect::new(0, 0, 40, 40),
                    size: [40, 40],
                    marked: (0..1600)
                        .map(|i| clear.contains(&[i % 40, i / 40][axis]))
                        .collect(),
                };
                opts.unpainted = Some(BodyMask {
                    mask: &mask,
                    space: MaskSpace::Capture { origin },
                });
                let old = RgbaImage::from_fn(40, 40, |x, y| {
                    if clear.contains(&[x, y][axis]) {
                        paper
                    } else {
                        Rgba([71, 51, 40, 255])
                    }
                });
                for hole in [false, true] {
                    let stripe = RgbaImage::from_fn(w, h, |x, y| {
                        let xy = [x, y];
                        let paint = xy[1 - axis] == 8 && !(hole && xy[axis] == 3);
                        Rgba([0, 0, 0, if paint { 255 } else { 0 }])
                    });
                    let pass = prepare_with_options(Some(&stripe), &opts).unwrap();
                    let painted = surface::simulate(&pass, &old, origin, 171, 1.0);
                    for (x, y, p) in painted.enumerate_pixels() {
                        let xy = [x, y];
                        if !clear.contains(&xy[axis]) {
                            assert_eq!(p, old.get_pixel(x, y), "recoat {x},{y}");
                        } else if xy[1 - axis] == cross {
                            assert_eq!(
                                *p == paper,
                                hole && xy[axis] == clear.start,
                                "nib {d}, {x},{y}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn exact_palette_preserves_letter_holes_and_does_not_speckle_flat_ink() {
        let canvas = Canvas {
            first: [20, 32],
            last: [83, 95],
        };
        let stamp = RgbaImage::from_fn(64, 64, |x, y| {
            let ring = (6..38).contains(&x)
                && (9..55).contains(&y)
                && !((13..31).contains(&x) && (16..48).contains(&y));
            if ring {
                Rgba([0, 0, 0, 255])
            } else if (43..54).contains(&x) && (9..55).contains(&y) {
                Rgba([255; 4])
            } else {
                Rgba([0; 4])
            }
        });
        let mut opts = PrepareOptions::new(canvas, 1, &[BLACK, WHITE], Mode::Artwork, 3);
        opts.brush_shape = plan::BrushShape::Square;
        for (dither, ordered) in [(false, false), (true, false), (true, true)] {
            opts.dither = dither;
            opts.ordered_dither = ordered;
            let made = prepare_with_options(Some(&stamp), &opts).unwrap();
            assert_eq!(made.plan.preview(), &stamp);
            let bare = Rgba([180, 145, 129, 255]);
            let frame = surface::simulate(
                &made,
                &RgbaImage::from_pixel(64, 64, bare),
                canvas.first,
                255,
                1.0,
            );
            for (x, y, pixel) in stamp.enumerate_pixels() {
                let expected = if pixel[3] == 0 { &bare } else { pixel };
                assert_eq!(frame.get_pixel(x, y), expected, "letter at {x},{y}");
            }
        }
    }

    #[test]
    fn opaque_square_prefers_cheaper_dispatch_without_changing_letter_or_emblem_pixels() {
        let canvas = Canvas {
            first: [0; 2],
            last: [63; 2],
        };
        let mut opts = PrepareOptions::new(canvas, 1, &[BLACK, WHITE], Mode::Artwork, 2);
        opts.brush_shape = plan::BrushShape::Square;
        let timing = crate::execution::PaintTiming {
            pitch_px: 1,
            step_px: 32,
            step_ms: 2.,
            drag_ms: 9.,
            dot_ms: 9.,
            swatch_ms: 100.,
            brush_ms: 100.,
            brush_on_color_change: false,
            initial_ms: 0.,
            delay_ms: 0.,
        };
        let image = RgbaImage::from_fn(64, 64, |x, y| {
            let d = x.abs_diff(31) + y.abs_diff(31);
            if (21..30).contains(&d) {
                Rgba([0, 0, 0, 255])
            } else if d < 15 {
                Rgba([255; 4])
            } else {
                Rgba([0; 4])
            }
        });
        let coarse = prepare_with_options(Some(&image), &opts).unwrap();
        opts.square_timing = Some(timing);
        let chosen = prepare_with_options(Some(&image), &opts).unwrap();
        let cost = |p: &Prepared| crate::execution::estimate_paint_seconds(&p.plan, timing);
        assert!(cost(&chosen) < cost(&coarse));
        let bg = RgbaImage::from_pixel(64, 64, Rgba([120, 85, 90, 255]));
        let draw = |p| surface::simulate(p, &bg, canvas.first, 255, 1.0);
        assert_eq!(draw(&coarse), draw(&chosen));
        assert_eq!(chosen.plan.preview(), &image);
        let solid =
            prepare_with_options(Some(&RgbaImage::from_pixel(64, 64, Rgba([255; 4]))), &opts)
                .unwrap();
        assert!(solid.plan.strokes.iter().any(|s| s.radius > 0));
        opts.substrate = Some(([120, 85, 90], 153));
        let semi = prepare_with_options(Some(&image), &opts).unwrap();
        opts.square_timing = None;
        let manual = prepare_with_options(Some(&image), &opts).unwrap();
        assert_eq!(semi.plan.strokes, manual.plan.strokes);
    }

    #[test]
    fn sign_gradient_has_no_blank_stripes_and_improves_with_a_larger_palette() {
        let canvas = Canvas {
            first: [0; 2],
            last: [127, 31],
        };
        let gradient = RgbaImage::from_fn(128, 32, |x, _| {
            let v = (2 * x) as u8;
            Rgba([v, v, v, 255])
        });
        let mut opts = PrepareOptions::new(canvas, 1, &[], Mode::Artwork, 0);
        opts.brush_shape = plan::BrushShape::Square;
        let mut previous = u64::MAX;
        for limit in [32, 64, 128] {
            opts.picker = Some(InkPicker {
                field: [150, 6],
                limit,
            });
            let made = prepare_with_options(Some(&gradient), &opts).unwrap();
            let frame = surface::simulate(
                &made,
                &RgbaImage::from_pixel(128, 32, Rgba([255, 0, 0, 255])),
                canvas.first,
                255,
                1.0,
            );
            let mut error = 0u64;
            for (x, y, p) in gradient.enumerate_pixels() {
                let actual = frame.get_pixel(x, y);
                assert_eq!(actual[0], actual[1], "unpainted at {x},{y}");
                error += u64::from(p[0].abs_diff(actual[0]));
            }
            assert!(error < previous);
            previous = error;
        }
    }

    #[test]
    fn options_support_dithering_area_resize_and_body_mask_clipping() {
        let canvas = Canvas {
            first: [0, 0],
            last: [39, 39],
        };
        // Smooth mid-gray gradient image that benefits from dithering.
        let gray = RgbaImage::from_pixel(40, 40, Rgba([112, 112, 112, 255]));
        // Body mask covering only the inner 10..30 box in screen coordinates.
        let mut marked = vec![false; 40 * 40];
        for y in 10..30 {
            for x in 10..30 {
                marked[y * 40 + x] = true;
            }
        }
        let mask = vision::Mask {
            bounds: vision::PixelRect::new(0, 0, 40, 40),
            size: [40, 40],
            marked,
        };
        let mut opts = PrepareOptions::new(canvas, 1, &[BLACK, WHITE], Mode::Artwork, 0);
        opts.dither = true;
        opts.body_mask = Some(BodyMask {
            mask: &mask,
            space: MaskSpace::Screen,
        });
        let prepared = prepare_with_options(Some(&gray), &opts).unwrap();
        let preview = prepared.plan.preview();
        // Inside mask has both black and white dithered pixels; outside mask is cleared.
        let mut has_black = false;
        let mut has_white = false;
        for y in 0..preview.height() {
            for x in 0..preview.width() {
                let pt = prepared.mapping.screen([x, y]).unwrap();
                let inside = (10..30).contains(&pt[0]) && (10..30).contains(&pt[1]);
                let p = preview.get_pixel(x, y).0;
                if inside {
                    assert_eq!(p[3], 255);
                    has_black |= p[..3] == [0; 3];
                    has_white |= p[..3] == [255; 3];
                } else {
                    assert_eq!(p[3], 0);
                }
            }
        }
        assert!(has_black && has_white);
    }

    #[test]
    fn brush_range_handles_fixed_size_and_gamma_curves() {
        let fixed = BrushRange {
            min_diameter_px: 4.0,
            max_diameter_px: 4.0,
        };
        assert!(fixed.is_fixed());
        assert_eq!(fixed.ratio_for_diameter_gamma(4.0, 1.0), 0.0);

        let linear = BrushRange {
            min_diameter_px: 1.0,
            max_diameter_px: 100.0,
        };
        assert!(!linear.is_fixed());
        assert!((linear.ratio_for_diameter_gamma(50.5, 1.0) - 0.5).abs() < 1e-5);
        assert!((linear.ratio_for_diameter_gamma(25.75, 2.0) - 0.5).abs() < 1e-5);
    }

    #[test]
    fn deadzone_ratio_keeps_zero_at_min_and_rescales_above_min() {
        let range = BrushRange {
            min_diameter_px: 10.0,
            max_diameter_px: 110.0,
        };
        assert_eq!(range.ratio_for_diameter_deadzone(10.0, 0.2, 1.0), 0.0);
        assert_eq!(range.ratio_for_diameter_deadzone(5.0, 0.2, 1.0), 0.0);
        assert!((range.ratio_for_diameter_deadzone(60.0, 0.2, 1.0) - 0.6).abs() < 1e-5);
        assert!((range.ratio_for_diameter_deadzone(110.0, 0.2, 1.0) - 1.0).abs() < 1e-5);
    }

    #[test]
    fn prepare_options_wires_square_brush_and_ordered_dither() {
        let canvas = Canvas {
            first: [0, 0],
            last: [49, 49],
        };
        let gray = RgbaImage::from_pixel(40, 40, Rgba([108, 108, 108, 255]));
        let mut opts = PrepareOptions::new(canvas, 1, &[BLACK, WHITE], Mode::Artwork, 4);
        opts.dither = true;
        opts.ordered_dither = true;
        opts.brush_shape = plan::BrushShape::Square;
        let prepared = prepare_with_options(Some(&gray), &opts).unwrap();
        assert_eq!(prepared.plan.brush_shape, plan::BrushShape::Square);
        let preview = prepared.plan.preview();
        assert!(preview.pixels().any(|p| p.0 == [0, 0, 0, 255]));
        assert!(preview.pixels().any(|p| p.0 == [255, 255, 255, 255]));
    }
}
