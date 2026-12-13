//! Calibrates a physical brush and plans its strokes in a logical grid.

pub mod surface;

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
    #[error(transparent)]
    Plan(#[from] plan::PlanError),
}

/// An evenly spaced lattice of brush centers, all inside the calibrated canvas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mapping {
    origin: [i32; 2],
    size: [u32; 2],
    pitch: u32,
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
        if pitch == 0 {
            return Err(ExternalError::ZeroDiameter);
        }
        // Widen before subtracting because corners can span the signed screen range.
        let spans: [i64; 2] = std::array::from_fn(|axis| {
            i64::from(canvas.last[axis]) - i64::from(canvas.first[axis])
        });
        if spans.iter().any(|&span| span < 0) {
            return Err(ExternalError::InvertedCanvas);
        }
        // Reserve a full rounded-up radius on both sides, even for an even diameter.
        let margin = (brush_diameter(pitch, 0, overlap) / 2.0).ceil() as i64;
        let available = spans.map(|span| span - 2 * margin);
        if available.iter().any(|&span| span < 0) {
            return Err(ExternalError::BrushDoesNotFit);
        }
        let size = available.map(|span| (span / i64::from(pitch) + 1) as u32);
        if u64::from(size[0]) * u64::from(size[1]) > MAX_GRID_CELLS {
            return Err(ExternalError::GridTooLarge);
        }
        let origin = std::array::from_fn(|axis| {
            let slack = available[axis] % i64::from(pitch);
            (i64::from(canvas.first[axis]) + margin + slack / 2) as i32
        });
        Ok(Self {
            origin,
            size,
            pitch,
        })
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
        let pitch = i64::from(self.pitch);
        // Valid lattice indices cannot extend beyond the calibrated i32 corners.
        Some([
            (i64::from(self.origin[0]) + i64::from(x) * pitch) as i32,
            (i64::from(self.origin[1]) + i64::from(y) * pitch) as i32,
        ])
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
    /// Base brush diameter divided by spacing (1.0 to 1.5).
    pub overlap: f32,
    /// Mean background RGB and effective ink opacity for artwork color matching.
    pub substrate: Option<([u8; 3], u8)>,
    /// Multiplicative skin modulation (`0` = pure alpha blend, `166` = Rust Tattoo Chair skin).
    pub skin_tint: u8,
    pub swatches: &'a [Swatch],
    pub mode: Mode,
    pub quality: plan::Quality,
    pub coarse_radius: u8,
    pub dither: bool,
    pub ordered_dither: bool,
    pub alpha_threshold: u8,
    pub artwork_fit: ArtworkFit,
    pub body_mask: Option<BodyMask<'a>>,
    pub brush_range: Option<BrushRange>,
    pub brush_shape: plan::BrushShape,
}

impl<'a> PrepareOptions<'a> {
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
            substrate: None,
            skin_tint: 0,
            swatches,
            mode,
            quality: plan::Quality::Custom,
            coarse_radius,
            dither: false,
            ordered_dither: false,
            alpha_threshold: 128,
            artwork_fit: ArtworkFit::Contain,
            body_mask: None,
            brush_range: None,
            brush_shape: plan::BrushShape::Disk,
        }
    }
}

#[derive(Debug)]
pub struct Prepared {
    pub mapping: Mapping,
    pub plan: Arc<plan::Plan>,
    pub swatches: Vec<Swatch>,
    pub brush_range: Option<BrushRange>,
    pub skin_tint: u8,
}

impl Prepared {
    pub fn physical_diameter(&self, radius: u8) -> u32 {
        (2 * u32::from(radius) + 1).saturating_mul(self.mapping.pitch)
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
    let mapping = Mapping::with_overlap(options.canvas, options.diameter, options.overlap)?;
    let swatches = unique_swatches(options.swatches)?;
    let [width, height] = mapping.size();
    let mut target = match options.mode {
        Mode::Artwork => {
            let image = image.ok_or(ExternalError::MissingArtwork)?;
            if image.width() == 0 || image.height() == 0 {
                return Err(ExternalError::EmptyArtwork);
            }
            fit_artwork(image, mapping.size(), &swatches, options)
        }
        Mode::Solid([r, g, b]) => {
            let sample = RgbaImage::from_pixel(1, 1, Rgba([r, g, b, 255]));
            let matched =
                surface::quantize_with_mode(&sample, &swatches, None, 0, art::DitherMode::None);
            RgbaImage::from_pixel(width, height, *matched.get_pixel(0, 0))
        }
    };
    if let Some(body) = options.body_mask {
        apply_body_mask(&mut target, &mapping, body);
    }
    let max_radius = options
        .brush_range
        .map(|range| range.max_coarse_radius_with_overlap(options.diameter, options.overlap));
    let plan = Arc::new(plan::plan_with_options(
        &target,
        options.quality,
        options.coarse_radius,
        max_radius,
        options.brush_shape,
    )?);
    Ok(Prepared {
        mapping,
        plan,
        swatches,
        brush_range: options.brush_range,
        skin_tint: options.skin_tint,
    })
}

fn apply_body_mask(target: &mut RgbaImage, mapping: &Mapping, body: BodyMask<'_>) {
    let [width, height] = mapping.size();
    for y in 0..height {
        let v = (y as f32 + 0.5) / height as f32;
        for x in 0..width {
            let inside = match body.space {
                MaskSpace::Screen => mapping
                    .screen([x, y])
                    .is_some_and(|pt| body.mask.at_screen(pt)),
                MaskSpace::Capture { origin } => {
                    let [sx, sy] = mapping.screen([x, y]).expect("in-grid center");
                    body.mask.at_screen([sx - origin[0], sy - origin[1]])
                }
                MaskSpace::Canvas => {
                    let u = (x as f32 + 0.5) / width as f32;
                    body.mask.at_normalized(u, v)
                }
            };
            if !inside {
                target.put_pixel(x, y, Rgba([0; 4]));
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

fn fit_artwork(
    image: &RgbaImage,
    size: [u32; 2],
    swatches: &[Swatch],
    options: &PrepareOptions<'_>,
) -> RgbaImage {
    let mut fitted = place_artwork(image, size, options.artwork_fit);
    let threshold = options.alpha_threshold.max(1);
    for pixel in fitted.pixels_mut() {
        if pixel[3] >= threshold {
            pixel[3] = 255;
        } else {
            *pixel = Rgba([0; 4]);
        }
    }
    let dither_mode = if !options.dither {
        art::DitherMode::None
    } else if options.ordered_dither {
        art::DitherMode::OrderedBayer
    } else {
        art::DitherMode::FloydSteinberg
    };
    surface::quantize_with_mode(
        &fitted,
        swatches,
        options.substrate,
        options.skin_tint,
        dither_mode,
    )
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
