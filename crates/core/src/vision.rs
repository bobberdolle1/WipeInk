//! Deterministic analysis of offline, user-selected screenshots. The detector proposes
//! regularly spaced, nearly flat rectangular swatches. Scores are heuristic, not
//! probabilities: another repeated UI element may look like a palette. Tiny, touching,
//! textured, perspective-warped, or incomplete grids may require manual sampling.
//! No application-specific semantics, live capture, or image registration are assumed.

pub mod marks;
mod picker;

pub use picker::{SignPicker, detect_sign_picker, detect_sign_picker_controls};

use std::collections::VecDeque;
use std::path::Path;

use image::{Rgba, RgbaImage};
use serde::{Deserialize, Serialize};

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

/// Integer pixel coordinate in screenshot space.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PixelPoint {
    pub x: u32,
    pub y: u32,
}

impl PixelPoint {
    pub const fn new(x: u32, y: u32) -> Self {
        Self { x, y }
    }

    pub const fn as_f32(self) -> [f32; 2] {
        [self.x as f32, self.y as f32]
    }

    pub const fn as_i32(self) -> [i32; 2] {
        [self.x as i32, self.y as i32]
    }

    pub const fn to_point(self) -> Point {
        Point::new(self.x as f32, self.y as f32)
    }
}

/// Detected Rust in-game paint editor mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum EditorKind {
    #[default]
    TattooChair,
    SignEditor,
}

impl EditorKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::TattooChair => "Tattoo Chair",
            Self::SignEditor => "Sign / Art / Neon",
        }
    }
}

/// Top-left viewport camera controls detected in the Tattoo Chair editor (`↺ ✛ ↻`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewportControls {
    pub reset: PixelPoint,
    pub left: PixelPoint,
    pub right: PixelPoint,
}

/// Combined auto-detection result for either Rust's Tattoo Chair or Sign/Art/Neon editor.
#[derive(Clone, Debug)]
pub struct EditorLayoutDetection {
    pub editor_kind: EditorKind,
    pub palette: RustPaletteDetection,
    pub slider: Option<BrushSliderDetection>,
    pub sign_canvas: Option<PixelRect>,
    pub bucket_tool: Option<PixelPoint>,
    pub hard_brush_tool: Option<PixelPoint>,
    /// Measured center-to-center spacing of the same seven brush presets, in pixels.
    pub brush_pitch: Option<f32>,
    pub rotate_controls: Option<ViewportControls>,
    /// Top-bar Undo (`↩`) button center, when present.
    pub undo_tool: Option<PixelPoint>,
    /// Top-bar CyclePose button center (`TattooChair` index 7), when present.
    pub pose_tool: Option<PixelPoint>,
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

    /// Iterates over swatches that produced a sampled color (skipping empty partial-row slots).
    pub fn valid_swatches(&self) -> impl Iterator<Item = &Swatch> {
        self.swatches.iter().filter(|swatch| swatch.color.is_some())
    }

    /// Collects all sampled colors in row-major order, skipping empty partial-row slots.
    pub fn available_colors(&self) -> Vec<[u8; 3]> {
        self.valid_swatches()
            .filter_map(|swatch| swatch.color)
            .collect()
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

/// Proposes the best regular row, column, or rectangular/partial-last-row lattice
/// found in a bounded analysis raster. Supports both rectangular and circular swatches.
pub fn detect_grid(image: &RgbaImage) -> Option<Detection> {
    detect_grid_with_options(image, 12, 0.62, false)
}

/// Detects a swatch grid restricted to an optional sub-region of `image`, returning
/// coordinates in the full `image` frame.
pub fn detect_swatch_grid(image: &RgbaImage, region: Option<PixelRect>) -> Option<Detection> {
    let Some(region) = region else {
        return detect_grid(image);
    };
    let full = PixelRect::new(0, 0, image.width(), image.height());
    let rect = region.intersection(full);
    if rect.width() < 4 || rect.height() < 4 {
        return None;
    }
    let cropped =
        image::imageops::crop_imm(image, rect.left, rect.top, rect.width(), rect.height())
            .to_image();
    let mut detection = detect_grid_with_options(&cropped, 12, 0.62, false)?;
    offset_detection(&mut detection, rect.left as f32, rect.top as f32);
    Some(detection)
}

#[derive(Clone, Debug)]
pub struct RustSwatch {
    pub row: u16,
    pub column: u16,
    pub center: Point,
    pub bounds: PixelRect,
    pub color: [u8; 3],
    pub confidence: f32,
}

#[derive(Clone, Debug)]
pub struct RustPaletteDetection {
    pub detection: Detection,
    pub swatches: Vec<RustSwatch>,
}

impl RustPaletteDetection {
    /// Converts detected swatches into `external::Swatch` entries in physical screen
    /// coordinates by adding `client_origin` (`[left, top]` of the captured region).
    pub fn to_external_swatches(&self, client_origin: [i32; 2]) -> Vec<crate::external::Swatch> {
        self.swatches
            .iter()
            .map(|swatch| crate::external::Swatch {
                point: [
                    client_origin[0] + swatch.center.x.round() as i32,
                    client_origin[1] + swatch.center.y.round() as i32,
                ],
                color: swatch.color,
            })
            .collect()
    }
}

/// Detects the 4-column palette grid (`ЦВЕТ`) in either Rust's Tattoo Chair (`4x8 = 32`
/// swatches with gaps) or Rust's Sign/Painting/Neon Editor (`4x16 = 64` tightly packed
/// edge-to-edge swatches), falling back to the full screenshot if needed.
pub fn detect_rust_palette(image: &RgbaImage) -> Option<RustPaletteDetection> {
    detect_palette_with_kind(image).map(|(_, palette)| palette)
}

/// Detects the tightly packed `4x16 = 64` swatch palette in Rust's Sign / Painting /
/// Neon Editor right sidebar (falling back to full image if narrow).
pub fn detect_sign_palette(image: &RgbaImage) -> Option<RustPaletteDetection> {
    if image.width() < 24 || image.height() < 64 {
        return None;
    }
    tight_sign_palette(image).or_else(|| {
        let grid = detect_sidebar_grid(image, 8, 0.62, true)?;
        if grid.grid.calibration.rows == 16 {
            return rust_palette_from_detection(grid);
        }
        project_sign_palette(image, &grid)
    })
}

fn tight_sign_palette(image: &RgbaImage) -> Option<RustPaletteDetection> {
    let (w, h) = image.dimensions();
    if w >= 600 && h >= 400 {
        // Rust's Sign Editor right sidebar holds `ЦВЕТ` strictly below the sliders
        // (`y >= 32%`) and above `Save/Cancel` (`y <= 92%`) inside the right 25% panel,
        // separating it cleanly from the `★` quick-favorites strip at ~73% and `РАЗМЕР`.
        let roi = PixelRect::new(w * 74 / 100, h * 32 / 100, w, h * 93 / 100);
        if roi.width() >= 48 && roi.height() >= 96 {
            let cropped =
                image::imageops::crop_imm(image, roi.left, roi.top, roi.width(), roi.height())
                    .to_image();
            if let Some(mut pal) = detect_regular_palette_grid(&cropped, 16, 4) {
                offset_detection(&mut pal.detection, roi.left as f32, roi.top as f32);
                for sw in &mut pal.swatches {
                    sw.center.x += roi.left as f32;
                    sw.center.y += roi.top as f32;
                    sw.bounds.left += roi.left;
                    sw.bounds.right += roi.left;
                    sw.bounds.top += roi.top;
                    sw.bounds.bottom += roi.top;
                }
                return Some(pal);
            }
        }
    }
    detect_regular_palette_grid(image, 16, 4)
}

fn project_sign_palette(image: &RgbaImage, blob_det: &Detection) -> Option<RustPaletteDetection> {
    // Dark upper rows (rows 0..6) of the Sign 4x16 palette often fall below
    // background-delta blob thresholds, leaving only a clean bottom 4xK subgrid.
    // Project that aligned 4-column block upward to recover the full 4x16 grid.
    let k_rows = blob_det.grid.calibration.rows;
    if blob_det.grid.calibration.columns == 4 && (3..16).contains(&k_rows) {
        let b = blob_det.bounds;
        let row_h = b.height() as f32 / f32::from(k_rows);
        let full_h = (row_h * 16.0).round() as u32;
        let top_16 = b.bottom.saturating_sub(full_h);
        let mut best: Option<(f32, RustPaletteDetection)> = None;
        for dtop in [-3_i32, 0, 3, -6, 6] {
            let t = (top_16 as i32 + dtop).max(0) as u32;
            let cand = PixelRect::new(b.left, t, b.right, b.bottom);
            if let Some((score, pal)) = evaluate_regular_grid(image, cand, 16, 4)
                && best.as_ref().is_none_or(|(s, _)| score > *s)
            {
                best = Some((score, pal));
            }
        }
        return best.map(|(_, pal)| pal);
    }
    None
}

/// Auto-detects the active Rust editor kind (`TattooChair` vs `SignEditor`) along with
/// palette, brush size slider, sign canvas bounds, bucket tool slot, and viewport rotate controls.
pub fn detect_editor_layout(image: &RgbaImage) -> Option<EditorLayoutDetection> {
    let (editor_kind, palette) = detect_palette_with_kind(image)?;
    let (w, _) = image.dimensions();
    let slider = detect_brush_slider_above(image, Some(palette.detection.bounds.top));
    let slider_top = slider.map(|s| s.bounds.top);
    let min_ui_left = slider.map_or(palette.detection.bounds.left, |s| {
        s.bounds.left.min(palette.detection.bounds.left)
    });
    let sidebar_x = min_ui_left.saturating_sub(24).max(w * 55 / 100);
    let tool_search_x = min_ui_left.saturating_sub(140).max(w * 55 / 100);
    let sign_canvas = if editor_kind == EditorKind::SignEditor {
        detect_sign_canvas(image, sidebar_x)
    } else {
        None
    };
    let bucket_tool = if editor_kind == EditorKind::TattooChair {
        detect_bucket_tool(image, tool_search_x, slider_top)
    } else {
        None
    };
    let brushes = detect_brush_row(image, tool_search_x, slider_top);
    let rotate_controls = detect_rotate_controls(image, sidebar_x);
    let (undo_tool, pose_tool) = detect_top_bar_tools(image, sidebar_x, editor_kind);
    Some(EditorLayoutDetection {
        editor_kind,
        palette,
        slider,
        sign_canvas,
        bucket_tool,
        hard_brush_tool: brushes.map(|(center, _)| center),
        brush_pitch: brushes.map(|(_, pitch)| pitch),
        rotate_controls,
        undo_tool,
        pose_tool,
    })
}

fn detect_palette_with_kind(image: &RgbaImage) -> Option<(EditorKind, RustPaletteDetection)> {
    let (w, h) = image.dimensions();
    if w < 16 || h < 16 {
        return None;
    }
    // A chair normally fails the tight sign search. Reuse its sidebar scan
    // for both the projected sign hypothesis and the 4x8 grid.
    let sidebar = detect_sidebar_grid(image, 8, 0.62, true);
    let sign_pal = if w >= 24 && h >= 64 {
        tight_sign_palette(image).or_else(|| project_sign_palette(image, sidebar.as_ref()?))
    } else {
        None
    };
    if let Some(sign) = sign_pal {
        let best = sidebar
            .filter(|d| d.grid.calibration.rows == 16 && d.confidence > sign.detection.confidence)
            .and_then(rust_palette_from_detection)
            .unwrap_or(sign);
        return Some((EditorKind::SignEditor, best));
    }
    // At small UI scales the darkest swatch can merge into the sidebar
    // through an antialiased edge. Re-segment that near-complete lattice;
    // never synthesize the missing row or relax the full-grid requirement.
    let near_chair = sidebar.as_ref().is_some_and(|d| {
        d.grid.calibration.columns == 4 && matches!(d.grid.calibration.rows, 7 | 8)
    });
    let palette = sidebar
        .and_then(rust_palette_from_detection)
        .or_else(|| {
            if !near_chair {
                return None;
            }
            rust_palette_from_detection(detect_sidebar_grid(image, 5, 0.62, true)?)
        })
        .or_else(|| detect_regular_palette_grid(image, 8, 4))?;
    let kind = if palette.detection.grid.calibration.rows == 16 {
        EditorKind::SignEditor
    } else {
        EditorKind::TattooChair
    };
    Some((kind, palette))
}

fn detect_sidebar_grid(
    image: &RgbaImage,
    delta_limit: u8,
    min_fill: f32,
    prefer_rust_layout: bool,
) -> Option<Detection> {
    let (w, h) = image.dimensions();
    if w >= 600 {
        let sidebar = PixelRect::new(w * 55 / 100, 0, w, h);
        let cropped = image::imageops::crop_imm(
            image,
            sidebar.left,
            sidebar.top,
            sidebar.width(),
            sidebar.height(),
        )
        .to_image();
        detect_grid_with_options(&cropped, delta_limit, min_fill, prefer_rust_layout)
            .map(|mut d| {
                offset_detection(&mut d, sidebar.left as f32, sidebar.top as f32);
                d
            })
            .or_else(|| detect_grid_with_options(image, delta_limit, min_fill, prefer_rust_layout))
    } else {
        detect_grid_with_options(image, delta_limit, min_fill, prefer_rust_layout)
    }
}

fn rust_palette_from_detection(detection: Detection) -> Option<RustPaletteDetection> {
    // The generic detector also accepts partial rows and the in-game status bars.
    // Neither identifies an editor. Every Rust slot must have a sampled color.
    let cal = &detection.grid.calibration;
    if cal.columns != 4 || !matches!(cal.rows, 8 | 16) {
        return None;
    }
    let mut swatches = Vec::with_capacity(detection.grid.swatches.len());
    for (idx, swatch) in detection.grid.swatches.iter().enumerate() {
        swatches.push(RustSwatch {
            row: idx as u16 / cal.columns,
            column: idx as u16 % cal.columns,
            center: swatch.center,
            bounds: swatch.bounds,
            color: swatch.color?,
            confidence: swatch.confidence,
        });
    }
    Some(RustPaletteDetection {
        detection,
        swatches,
    })
}

fn rgb_chroma(c: [u8; 3]) -> u8 {
    c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])
}

fn estimate_region_bg(image: &RgbaImage, region: PixelRect) -> [u8; 3] {
    let mut bins = [(0_u32, [0_u8; 3]); 4096];
    let step_x = (region.width() / 96).max(1);
    let step_y = (region.height() / 96).max(1);
    let mut y = region.top;
    while y < region.bottom {
        let mut x = region.left;
        while x < region.right {
            let p = image.get_pixel(x, y).0;
            if p[3] >= MIN_ALPHA {
                let key = (usize::from(p[0] >> 4) << 8)
                    | (usize::from(p[1] >> 4) << 4)
                    | usize::from(p[2] >> 4);
                bins[key].0 += 1;
                bins[key].1 = [p[0], p[1], p[2]];
            }
            x += step_x;
        }
        y += step_y;
    }
    bins.into_iter()
        .max_by_key(|b| b.0)
        .map_or([42, 41, 39], |b| b.1)
}

fn collect_true_spans(flags: &[bool], max_gap: usize, min_len: usize) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut i = 0;
    while i < flags.len() {
        if !flags[i] {
            i += 1;
            continue;
        }
        let start = i;
        let mut end = i + 1;
        let mut gap = 0;
        i += 1;
        while i < flags.len() {
            if flags[i] {
                end = i + 1;
                gap = 0;
            } else {
                gap += 1;
                if gap > max_gap {
                    break;
                }
            }
            i += 1;
        }
        if end - start >= min_len {
            spans.push((start, end));
        }
    }
    spans
}

fn detect_regular_palette_grid(
    image: &RgbaImage,
    rows: u16,
    columns: u16,
) -> Option<RustPaletteDetection> {
    let (w, h) = image.dimensions();
    let search = if w >= 600 {
        PixelRect::new(w * 55 / 100, 0, w, h)
    } else {
        PixelRect::new(0, 0, w, h)
    };
    if search.width() < u32::from(columns) * 5 || search.height() < u32::from(rows) * 4 {
        return None;
    }

    let bg = estimate_region_bg(image, search);
    let is_active = |px: [u8; 4]| {
        px[3] >= MIN_ALPHA && (rgb_delta(rgb(px), bg) > 12 || rgb_chroma(rgb(px)) >= 20)
    };

    let sx = if search.width() > 900 { 2 } else { 1 };
    let sample_cols = search.width().div_ceil(sx);
    let min_row_active = (sample_cols / 8).max(4);
    let luma = |px: [u8; 4]| -> u16 {
        (u16::from(px[0]) * 30 + u16::from(px[1]) * 59 + u16::from(px[2]) * 11) / 100
    };
    let mut row_dense = vec![false; search.height() as usize];
    for ry in 0..search.height() {
        let y = search.top + ry;
        let mut count = 0_u32;
        let mut min_l = 255_u16;
        let mut max_l = 0_u16;
        let mut x = search.left;
        while x < search.right {
            let p = image.get_pixel(x, y).0;
            if p[3] >= MIN_ALPHA {
                let lv = luma(p);
                min_l = min_l.min(lv);
                max_l = max_l.max(lv);
                if is_active(p) {
                    count += 1;
                }
            }
            x += sx;
        }
        // Dark brown/olive/green top rows (0..6) of Rust's 4x16 palette span dark col0 -> white/pastel col3.
        let high_span = rows == 16 && max_l.saturating_sub(min_l) >= 75;
        row_dense[ry as usize] = count >= min_row_active || high_span;
    }

    let v_gap = (h as usize / 220).clamp(2, 6);
    let h_gap = (w as usize / 360).clamp(2, 5);
    let v_bands = collect_true_spans(&row_dense, v_gap, usize::from(rows) * 4);

    let mut best: Option<(f32, RustPaletteDetection)> = None;
    for (by0, by1) in v_bands {
        let y0 = search.top + by0 as u32;
        let y1 = search.top + by1 as u32;
        let band_h = y1 - y0;
        let row_step = (band_h / 128).max(1);
        let sampled_rows = band_h.div_ceil(row_step);
        let mut col_dense = vec![false; search.width() as usize];
        for cx in 0..search.width() {
            let x = search.left + cx;
            let mut active = 0_u32;
            let mut min_l = 255_u16;
            let mut max_l = 0_u16;
            let mut min_ch = [255_u8; 3];
            let mut max_ch = [0_u8; 3];
            let mut y = y0;
            while y < y1 {
                let p = image.get_pixel(x, y).0;
                if p[3] >= MIN_ALPHA {
                    let lv = luma(p);
                    min_l = min_l.min(lv);
                    max_l = max_l.max(lv);
                    for c in 0..3 {
                        min_ch[c] = min_ch[c].min(p[c]);
                        max_ch[c] = max_ch[c].max(p[c]);
                    }
                    if is_active(p) {
                        active += 1;
                    }
                }
                y += row_step;
            }
            let ch_span = (0..3)
                .map(|c| max_ch[c].saturating_sub(min_ch[c]))
                .max()
                .unwrap_or(0);
            let vertical_variety =
                rows == 16 && (max_l.saturating_sub(min_l) >= 35 || ch_span >= 28);
            col_dense[cx as usize] = active * 100 >= sampled_rows * 45 || vertical_variety;
        }

        let h_spans = collect_true_spans(&col_dense, h_gap, usize::from(columns) * 5);
        for (hx0, hx1) in h_spans {
            let px0 = search.left + hx0 as u32;
            let px1 = search.left + hx1 as u32;
            let span_w = px1 - px0;
            let col_step = (span_w / 96).max(1);
            let sampled_cols = span_w.div_ceil(col_step);
            let mut sub_dense = vec![false; band_h as usize];
            for ry in 0..band_h {
                let y = y0 + ry;
                let mut active = 0_u32;
                let mut min_l = 255_u16;
                let mut max_l = 0_u16;
                let mut x = px0;
                while x < px1 {
                    let p = image.get_pixel(x, y).0;
                    if p[3] >= MIN_ALPHA {
                        let lv = luma(p);
                        min_l = min_l.min(lv);
                        max_l = max_l.max(lv);
                        if is_active(p) {
                            active += 1;
                        }
                    }
                    x += col_step;
                }
                let span_active = rows == 16 && max_l.saturating_sub(min_l) >= 75;
                sub_dense[ry as usize] = active * 100
                    >= sampled_cols * (if rows == 16 { 38 } else { 55 })
                    || span_active;
            }
            let sub_bands = collect_true_spans(&sub_dense, v_gap, usize::from(rows) * 4);
            for (sy0, sy1) in sub_bands {
                let cand = PixelRect::new(px0, y0 + sy0 as u32, px1, y0 + sy1 as u32);
                let trimmed = trim_uniform_outer_border(image, cand);
                for rect in [cand, trimmed] {
                    if let Some((score, pal)) = evaluate_regular_grid(image, rect, rows, columns)
                        && best.as_ref().is_none_or(|(b, _)| score > *b)
                    {
                        best = Some((score, pal));
                    }
                }
            }
        }
    }
    best.map(|(_, pal)| pal)
}

fn trim_uniform_outer_border(image: &RgbaImage, mut rect: PixelRect) -> PixelRect {
    for _ in 0..3 {
        if rect.width() < 32 || rect.height() < 64 {
            break;
        }
        let edge_uniform = |is_horizontal: bool, fixed: u32, start: u32, end: u32| -> bool {
            let len = end - start;
            let step = (len / 48).max(1);
            let first = if is_horizontal {
                rgb(image.get_pixel(start, fixed).0)
            } else {
                rgb(image.get_pixel(fixed, start).0)
            };
            let mut same = 0_u32;
            let mut total = 0_u32;
            let mut pos = start;
            while pos < end {
                let px = if is_horizontal {
                    rgb(image.get_pixel(pos, fixed).0)
                } else {
                    rgb(image.get_pixel(fixed, pos).0)
                };
                total += 1;
                if rgb_delta(px, first) <= 8 {
                    same += 1;
                }
                pos += step;
            }
            // A real swatch row/column has 4 distinct swatch colors, so a single uniform edge is a frame border.
            total > 0 && same * 100 >= total * 88
        };
        let mut changed = false;
        if edge_uniform(true, rect.top, rect.left, rect.right) {
            rect.top += 1;
            changed = true;
        }
        if edge_uniform(true, rect.bottom - 1, rect.left, rect.right) {
            rect.bottom -= 1;
            changed = true;
        }
        if edge_uniform(false, rect.left, rect.top, rect.bottom) {
            rect.left += 1;
            changed = true;
        }
        if edge_uniform(false, rect.right - 1, rect.top, rect.bottom) {
            rect.right -= 1;
            changed = true;
        }
        if !changed {
            break;
        }
    }
    rect
}

fn evaluate_regular_grid(
    image: &RgbaImage,
    rect: PixelRect,
    rows: u16,
    columns: u16,
) -> Option<(f32, RustPaletteDetection)> {
    let gw = rect.width();
    let gh = rect.height();
    if gw < u32::from(columns) * 5 || gh < u32::from(rows) * 4 {
        return None;
    }
    let cell_w = gw as f32 / f32::from(columns);
    let cell_h = gh as f32 / f32::from(rows);
    if cell_w < 6.0 || cell_h < 5.0 {
        return None;
    }
    let aspect = cell_w / cell_h;
    if !(0.50..=4.5).contains(&aspect) {
        return None;
    }

    let total_cells = usize::from(rows) * usize::from(columns);
    let mut swatches = Vec::with_capacity(total_cells);
    let mut rust_swatches = Vec::with_capacity(total_cells);
    let mut colors = Vec::with_capacity(total_cells);
    let mut corners = [Point::default(); 4];
    let mut flatness_sum = 0.0_f32;
    let mut flat_cells = 0_usize;
    let mut chromatic = 0_usize;
    let mut unique: Vec<[u8; 3]> = Vec::new();

    for r in 0..rows {
        for c in 0..columns {
            let x0 = rect.left + u32::from(c) * gw / u32::from(columns);
            let x1 = rect.left + u32::from(c + 1) * gw / u32::from(columns);
            let y0 = rect.top + u32::from(r) * gh / u32::from(rows);
            let y1 = rect.top + u32::from(r + 1) * gh / u32::from(rows);
            let cw = x1.saturating_sub(x0);
            let ch = y1.saturating_sub(y0);
            if cw < 3 || ch < 3 {
                return None;
            }
            let center = Point::new((x0 + x1) as f32 * 0.5, (y0 + y1) as f32 * 0.5);
            if r == 0 && c == 0 {
                corners[0] = center;
            }
            if r == 0 && c == columns - 1 {
                corners[1] = center;
            }
            if r == rows - 1 && c == columns - 1 {
                corners[2] = center;
            }
            if r == rows - 1 && c == 0 {
                corners[3] = center;
            }

            let ix = (cw / 5).max(if cw >= 5 { 1 } else { 0 });
            let iy = (ch / 5).max(if ch >= 5 { 1 } else { 0 });
            let sx0 = x0 + ix;
            let sx1 = (x1 - ix).max(sx0 + 1);
            let sy0 = y0 + iy;
            let sy1 = (y1 - iy).max(sy0 + 1);
            let (color, conf) = sample_rect_median(image, PixelRect::new(sx0, sy0, sx1, sy1));
            let color = color?;

            flatness_sum += conf;
            if conf >= 0.65 {
                flat_cells += 1;
            }
            if rgb_chroma(color) >= 20 {
                chromatic += 1;
            }
            if unique.iter().all(|&u| rgb_delta(u, color) >= 12) {
                unique.push(color);
            }

            let cell_bounds = PixelRect::new(x0, y0, x1, y1);
            colors.push(color);
            swatches.push(Swatch {
                center,
                bounds: cell_bounds,
                color: Some(color),
                confidence: conf,
            });
            rust_swatches.push(RustSwatch {
                row: r,
                column: c,
                center,
                bounds: cell_bounds,
                color,
                confidence: conf,
            });
        }
    }

    let avg_flatness = flatness_sum / total_cells as f32;
    if avg_flatness < 0.78 || flat_cells * 10 < total_cells * 9 {
        return None;
    }
    if unique.len() * 8 < total_cells * 3 || chromatic * 4 < total_cells {
        return None;
    }

    let cols_u = usize::from(columns);
    let rows_u = usize::from(rows);
    let mut vert_transitions = 0_usize;
    let mut even_odd_transitions = 0_usize;
    for r in 0..rows_u - 1 {
        for c in 0..cols_u {
            let a = colors[r * cols_u + c];
            let b = colors[(r + 1) * cols_u + c];
            if rgb_delta(a, b) >= 6 {
                vert_transitions += 1;
                if r % 2 == 0 {
                    even_odd_transitions += 1;
                }
            }
        }
    }
    let total_vert_pairs = (rows_u - 1) * cols_u;
    if vert_transitions * 100 < total_vert_pairs * (if rows == 16 { 40 } else { 50 }) {
        return None;
    }
    if rows == 16 && even_odd_transitions * 100 < (rows_u / 2 * cols_u) * 35 {
        return None;
    }

    let mut horiz_transitions = 0_usize;
    let mut rows_with_horiz_variety = 0_usize;
    for r in 0..rows_u {
        let mut row_diffs = 0_usize;
        for c in 0..cols_u - 1 {
            if rgb_delta(colors[r * cols_u + c], colors[r * cols_u + c + 1]) >= 6 {
                horiz_transitions += 1;
                row_diffs += 1;
            }
        }
        if row_diffs >= (cols_u / 2).max(1) {
            rows_with_horiz_variety += 1;
        }
    }
    let total_horiz_pairs = rows_u * (cols_u - 1);
    if total_horiz_pairs > 0 && horiz_transitions * 100 < total_horiz_pairs * 45 {
        return None;
    }
    // Reject spaced 4x8 grids sliced into 16 rows where gap rows are uniform background.
    if rows == 16 && rows_with_horiz_variety + 2 < rows_u {
        return None;
    }

    let vert_ratio = vert_transitions as f32 / total_vert_pairs.max(1) as f32;
    let diversity_ratio = (unique.len() as f32 / (total_cells as f32 * 0.75)).min(1.0);
    let aspect_fit = 1.0 - ((aspect - 1.5).abs() / 3.5).min(1.0);
    let confidence =
        (0.50 * avg_flatness + 0.25 * vert_ratio + 0.15 * diversity_ratio + 0.10 * aspect_fit)
            .clamp(0.0, 1.0);

    let detection = Detection {
        grid: GridSample {
            calibration: GridCalibration {
                corners,
                rows,
                columns,
            },
            swatches,
        },
        bounds: rect,
        confidence,
        ambiguous: false,
    };
    Some((
        confidence,
        RustPaletteDetection {
            detection,
            swatches: rust_swatches,
        },
    ))
}

fn sample_rect_median(image: &RgbaImage, bounds: PixelRect) -> (Option<[u8; 3]>, f32) {
    const CAP: usize = 81;
    let mut pixels = [[0_u8; 3]; CAP];
    let mut n = 0_usize;
    let mut total_sampled = 0_usize;
    let bw = bounds.width();
    let bh = bounds.height();
    if bw == 0 || bh == 0 {
        return (None, 0.0);
    }
    let nx = bw.min(9);
    let ny = bh.min(9);
    for iy in 0..ny {
        let y = bounds.top + ((2 * iy + 1) * bh / (2 * ny)).min(bh - 1);
        for ix in 0..nx {
            let x = bounds.left + ((2 * ix + 1) * bw / (2 * nx)).min(bw - 1);
            total_sampled += 1;
            let p = image.get_pixel(x, y).0;
            if p[3] >= MIN_ALPHA && n < CAP {
                pixels[n] = rgb(p);
                n += 1;
            }
        }
    }
    if n == 0 || total_sampled == 0 {
        return (None, 0.0);
    }
    let mut channel = [0_u8; CAP];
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
    (Some(color), supported as f32 / total_sampled as f32)
}

fn offset_detection(detection: &mut Detection, dx: f32, dy: f32) {
    let ix = dx as u32;
    let iy = dy as u32;
    let shift_rect = |r: &mut PixelRect| {
        r.left += ix;
        r.right += ix;
        r.top += iy;
        r.bottom += iy;
    };
    shift_rect(&mut detection.bounds);
    for corner in &mut detection.grid.calibration.corners {
        corner.x += dx;
        corner.y += dy;
    }
    for swatch in &mut detection.grid.swatches {
        swatch.center.x += dx;
        swatch.center.y += dy;
        shift_rect(&mut swatch.bounds);
    }
}

fn detect_grid_with_options(
    image: &RgbaImage,
    delta_limit: u8,
    min_fill: f32,
    prefer_rust_layout: bool,
) -> Option<Detection> {
    let (w, h) = image.dimensions();
    if w < 4 || h < 4 {
        return None;
    }
    let step = w.max(h).div_ceil(2048);
    let width = w.div_ceil(step) as usize;
    let height = h.div_ceil(step) as usize;
    let blobs = find_blobs_with_options(image, width, height, step, delta_limit, min_fill);
    let bins = SpatialBins::new(&blobs, [w, h], step);
    let mut proposals: Vec<_> = (0..blobs.len())
        .filter_map(|seed| bins.propose(seed, prefer_rust_layout))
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
    let seed_blob = blobs[lattice.seed];
    for row in 0..best.rows {
        for column in 0..best.columns {
            let maybe_index = best.grid[usize::from(row)][usize::from(column)];
            let (center, swatch) = if let Some(index) = maybe_index {
                let blob = blobs[index];
                let bounds = patch_bounds(
                    blob.center,
                    (blob.width * 0.22) as i32,
                    (blob.height * 0.22) as i32,
                    size,
                );
                let mut sample = sample_patch(image, blob.center, bounds);
                sample.bounds = blob.bounds;
                (blob.center, sample)
            } else {
                let center = Point::new(
                    (seed_blob.center.x + f32::from(column) * lattice.dx)
                        .clamp(0.0, (w - 1) as f32),
                    (seed_blob.center.y + f32::from(row) * lattice.dy).clamp(0.0, (h - 1) as f32),
                );
                let bounds = patch_bounds(center, 0, 0, size);
                (
                    center,
                    Swatch {
                        center,
                        bounds,
                        color: None,
                        confidence: 0.0,
                    },
                )
            };
            if row == 0 && column == 0 {
                corners[0] = center;
            }
            if row == 0 && column == best.columns - 1 {
                corners[1] = center;
            }
            if row == best.rows - 1 && column == best.columns - 1 {
                corners[2] = center;
            }
            if row == best.rows - 1 && column == 0 {
                corners[3] = center;
            }
            swatches.push(swatch);
        }
    }
    let valid_count = swatches.iter().filter(|c| c.color.is_some()).count().max(1);
    let consistency = swatches
        .iter()
        .filter(|c| c.color.is_some())
        .map(|cell| cell.confidence)
        .sum::<f32>()
        / valid_count as f32;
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
        confidence: (best.score * (0.7 + 0.3 * consistency) * if ambiguous { 0.76 } else { 1.0 })
            .min(1.0),
        ambiguous,
    })
}

fn find_blobs_with_options(
    image: &RgbaImage,
    width: usize,
    height: usize,
    step: u32,
    delta_limit: u8,
    min_fill: f32,
) -> Vec<Blob> {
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
    let min_cells = if step > 1 { 3 } else { 4 };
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
                    if pixel[3] >= MIN_ALPHA && rgb_delta(rgb(seed), rgb(pixel)) <= delta_limit {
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
        if cw < min_cells || ch < min_cells || cw * 2 > width || ch * 2 > height || fill < min_fill
        {
            continue;
        }
        let bounds = PixelRect::new(
            x0 as u32 * step,
            y0 as u32 * step,
            ((x1 + 1) as u32 * step).min(w),
            ((y1 + 1) as u32 * step).min(h),
        );
        if bounds.width() < 4 || bounds.height() < 4 {
            continue;
        }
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
    grid: [[Option<usize>; MAX_GRID_SIDE as usize]; MAX_GRID_SIDE as usize],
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

    fn propose(&self, seed: usize, prefer_rust_layout: bool) -> Option<Proposal> {
        let lattice = Lattice {
            seed,
            dx: self.pitch(seed, true),
            dy: self.pitch(seed, false),
        };
        let max_columns = if lattice.dx == 0.0 { 1 } else { MAX_GRID_SIDE };
        let max_rows = if lattice.dy == 0.0 { 1 } else { MAX_GRID_SIDE };
        let mut grid = [[None; MAX_GRID_SIDE as usize]; MAX_GRID_SIDE as usize];
        let mut best = None;
        let mut columns = max_columns;
        for row in 0..max_rows {
            let prefix = (0..columns)
                .take_while(|&column| {
                    if let Some(id) = self.cell(lattice, row, column) {
                        grid[usize::from(row)][usize::from(column)] = Some(id);
                        true
                    } else {
                        false
                    }
                })
                .count() as u16;
            if prefix == 0 {
                break;
            }
            let rows = row + 1;
            if row > 0 && prefix < columns {
                // Score a partial bottom row under the established column count, then also
                // shrink to the contiguous prefix so a single stray neighbor on row 0 cannot
                // break a complete narrower grid below it.
                let capped = (MAX_GRID_CELLS / usize::from(rows)) as u16;
                let partial_cols = columns.min(capped);
                for col in prefix..partial_cols {
                    grid[usize::from(row)][usize::from(col)] = self.cell(lattice, row, col);
                }
                self.score(
                    lattice,
                    &grid,
                    rows,
                    partial_cols,
                    prefer_rust_layout,
                    &mut best,
                );
                for col in prefix..partial_cols {
                    grid[usize::from(row)][usize::from(col)] = None;
                }
            }
            columns = prefix;
            let capped = (MAX_GRID_CELLS / usize::from(rows)) as u16;
            let scored_cols = columns.min(capped);
            self.score(
                lattice,
                &grid,
                rows,
                scored_cols,
                prefer_rust_layout,
                &mut best,
            );
            if rows >= 3 && scored_cols > 1 {
                self.score(lattice, &grid, rows, 1, prefer_rust_layout, &mut best);
            }
        }
        best
    }

    fn score(
        &self,
        lattice: Lattice,
        grid: &[[Option<usize>; MAX_GRID_SIDE as usize]; MAX_GRID_SIDE as usize],
        rows: u16,
        columns: u16,
        prefer_rust_layout: bool,
        best: &mut Option<Proposal>,
    ) {
        let mut present = 0_usize;
        let seed = self.blobs[lattice.seed];
        let mut bounds = seed.bounds;
        let mut alignment = 0.0;
        let mut fullness = 0.0;
        let mut chromatic = 0;
        let mut colors = [[0; 3]; 8];
        let mut unique = 0;
        let error = |delta: f32| (delta.abs() - (self.sample_step - 1.0)).max(0.0);
        for (r, row) in grid[..usize::from(rows)].iter().enumerate() {
            for (c, cell) in row[..usize::from(columns)].iter().enumerate() {
                let Some(id) = *cell else {
                    continue;
                };
                present += 1;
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
        if present < 3 || unique < 2 {
            return;
        }
        let n = present as f32;
        let capacity = (usize::from(rows) * usize::from(columns)) as f32;
        let coverage_ratio = n / capacity;
        let diversity = 0.65 * ((unique - 1) as f32 / 5.0).min(1.0)
            + 0.35 * (2.0 * chromatic as f32 / n).min(1.0);
        let dimension = if rows > 1 && columns > 1 { 1.0 } else { 0.5 };
        let count_support = 0.12 * (n / 10.0).min(1.0) + 0.08 * (n / 32.0).min(1.0);
        let rust_bonus = if prefer_rust_layout && columns == 4 && rows >= 2 {
            0.05
        } else {
            0.0
        };
        let score = (0.32 * alignment / n
            + 0.14 * fullness / n
            + count_support
            + 0.24 * diversity
            + 0.10 * dimension)
            * (0.96 + 0.04 * coverage_ratio)
            + rust_bonus;
        if best.as_ref().is_none_or(|old| {
            score > old.score
                || (score == old.score
                    && present as u32 > u32::from(old.rows) * u32::from(old.columns))
        }) {
            *best = Some(Proposal {
                seed: lattice.seed,
                lattice,
                rows,
                columns,
                grid: *grid,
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

impl Mask {
    /// Samples the mask at normalized `[0.0, 1.0]` coordinates across `self.bounds`.
    pub fn at_normalized(&self, u: f32, v: f32) -> bool {
        let [w, h] = self.size;
        if w == 0 || h == 0 || !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
            return false;
        }
        let x = ((u * w as f32).floor() as u32).min(w - 1);
        let y = ((v * h as f32).floor() as u32).min(h - 1);
        self.marked
            .get((y * w + x) as usize)
            .copied()
            .unwrap_or(false)
    }

    /// Samples the mask at an integer screenshot pixel coordinate inside `self.bounds`.
    pub fn at_screen(&self, point: [i32; 2]) -> bool {
        if point[0] < 0 || point[1] < 0 {
            return false;
        }
        let (px, py) = (point[0] as u32, point[1] as u32);
        if px < self.bounds.left
            || px >= self.bounds.right
            || py < self.bounds.top
            || py >= self.bounds.bottom
        {
            return false;
        }
        // Map half-open pixel bounds exactly. A normalized f32 round-trip
        // can shift a narrow silhouette edge one cell to the left or up.
        let [mw, mh] = self.size.map(u64::from);
        let x = u64::from(px - self.bounds.left) * mw / u64::from(self.bounds.width());
        let y = u64::from(py - self.bounds.top) * mh / u64::from(self.bounds.height());
        self.marked
            .get((y * mw + x) as usize)
            .copied()
            .unwrap_or(false)
    }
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

/// Detected horizontal brush-size slider (`РАЗМЕР`) in Rust's tattoo editor sidebar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BrushSliderDetection {
    pub bounds: PixelRect,
    pub track_start: Point,
    pub track_end: Point,
    pub fill_bounds: PixelRect,
    pub current_ratio: f32,
    pub confidence: f32,
}

impl BrushSliderDetection {
    /// Returns the clickable/draggable track center for `ratio` clamped to `[0.0, 1.0]`.
    pub fn point_for_ratio(&self, ratio: f32) -> Point {
        self.track_start.lerp(self.track_end, ratio.clamp(0.0, 1.0))
    }
}

/// Distinguishes the filled portion of a Rust slider from its muted olive track.
pub fn is_slider_fill_color([r, g, b, a]: [u8; 4]) -> bool {
    // Increasing capture brightness can give the empty olive track a large
    // absolute green surplus. Only the fill has such a low blue/green ratio.
    a >= MIN_ALPHA && g >= 65 && g.saturating_sub(r) >= 16 && u16::from(b) * 5 < u16::from(g) * 3
}

fn is_slider_olive([r, g, b, a]: [u8; 4]) -> bool {
    // The empty track and attached value field share a hue, not a brightness.
    let [r, g, b] = [r, g, b].map(u16::from);
    a >= MIN_ALPHA
        && g >= 60
        && (8 * g..=9 * g).contains(&(10 * r))
        && (12 * g..=15 * g).contains(&(20 * b))
}

fn is_slider_track_surface(pixel: [u8; 4]) -> bool {
    is_slider_fill_color(pixel) || is_slider_olive(pixel)
}

/// Locates the topmost horizontal slider track (`РАЗМЕР`, brush size) in the
/// right sidebar (or full image if narrow), preferring stacked sibling sliders
/// (`РАЗМЕР` / `ИНТЕРВАЛ` / `ПРОЗРАЧНОСТЬ`).
pub fn detect_brush_slider(image: &RgbaImage) -> Option<BrushSliderDetection> {
    detect_brush_slider_above(image, None)
}

fn detect_brush_slider_above(
    image: &RgbaImage,
    palette_top: Option<u32>,
) -> Option<BrushSliderDetection> {
    let (w, h) = image.dimensions();
    // Wider aspect ratios add viewport space, not width to the controls.
    let min_track_w = (w.min(h * 16 / 9) / 14).max(75);
    if w < min_track_w || h < 16 {
        return None;
    }
    let search_left = if w >= 600 { w * 55 / 100 } else { 0 };
    let search_bottom = palette_top
        .or_else(|| detect_rust_palette(image).map(|p| p.detection.bounds.top))
        .map(|top| top.min(h))
        .unwrap_or_else(|| if h < 300 { h } else { h * 45 / 100 });
    if search_bottom < 8 {
        return None;
    }

    let region = PixelRect::new(search_left, 0, w, search_bottom);
    let mut candidates = slider_candidates(image, region, min_track_w, 44.max(h / 30));
    if candidates.is_empty() {
        return None;
    }

    let n = candidates.len();
    let mut chain_below = vec![0_usize; n];
    for i in (0..n).rev() {
        let mut best_next = 0;
        for j in (i + 1)..n {
            if is_stacked_slider_pair(&candidates[i], &candidates[j], h) {
                best_next = best_next.max(1 + chain_below[j]);
            }
        }
        chain_below[i] = best_next;
    }

    let mut best_idx = 0;
    let mut best_score = f32::NEG_INFINITY;
    for (i, cand) in candidates.iter().enumerate() {
        let track_w = cand.bounds.width() as f32;
        let bar_h = cand.bounds.height() as f32;
        let aspect = (track_w / bar_h).min(20.0) / 20.0;
        let width_score = (track_w / (w as f32 * 0.14).max(150.0)).min(1.0);
        let stack_bonus = (chain_below[i].min(3) as f32) * 0.50;
        let score = stack_bonus + 0.45 * cand.confidence + 0.35 * aspect + 0.20 * width_score;
        if score > best_score {
            best_score = score;
            best_idx = i;
        }
    }

    let mut winner = candidates.swap_remove(best_idx);
    winner.confidence = (winner.confidence + 0.10 * chain_below[best_idx].min(2) as f32).min(1.0);
    Some(winner)
}

fn slider_candidates(
    image: &RgbaImage,
    region: PixelRect,
    min_track_w: u32,
    max_track_h: u32,
) -> Vec<BrushSliderDetection> {
    let w = image.width();
    let search_right = region.right;
    #[derive(Clone, Copy)]
    struct TrackRun {
        y: u32,
        left: u32,
        right: u32,
    }
    let mut row_runs: Vec<TrackRun> = Vec::new();
    for y in region.top..region.bottom {
        let mut x = region.left;
        while x < search_right {
            if !is_slider_track_surface(image.get_pixel(x, y).0) {
                x += 1;
                continue;
            }
            let left = x;
            let mut right = x + 1;
            let mut gap = 0;
            x += 1;
            while x < search_right {
                let pixel = image.get_pixel(x, y).0;
                if is_slider_track_surface(pixel) {
                    right = x + 1;
                    gap = 0;
                } else {
                    gap += 1;
                    if gap > 1 {
                        break;
                    }
                }
                x += 1;
            }
            if right - left >= 2 {
                row_runs.push(TrackRun { y, left, right });
            }
        }
    }

    // Group vertically contiguous runs into track candidates.
    let mut used = vec![false; row_runs.len()];
    struct SliderBand {
        bounds: PixelRect,
        fill_right: u32,
        readout: Option<u32>,
        coverage: f32,
    }
    let mut bands = Vec::new();
    for i in 0..row_runs.len() {
        if used[i] {
            continue;
        }
        used[i] = true;
        let first = row_runs[i];
        let mut left = first.left;
        let mut right = first.right;
        let mut top = first.y;
        let mut bottom = first.y + 1;
        let mut track_pixels = first.right - first.left;
        for (j, run) in row_runs.iter().enumerate().skip(i + 1) {
            if used[j] {
                continue;
            }
            if run.y > bottom {
                break;
            }
            if run.y < top + 1 {
                continue;
            }
            let overlap = run.right.min(right) > run.left.max(left);
            if overlap {
                used[j] = true;
                left = left.min(run.left);
                right = right.max(run.right);
                top = top.min(run.y);
                bottom = bottom.max(run.y + 1);
                track_pixels += run.right - run.left;
            }
        }
        let bar_h = bottom - top;
        let bar_w = right - left;
        let coverage = track_pixels as f32 / (bar_h * bar_w) as f32;
        if !(6..=max_track_h).contains(&bar_h) || bar_w < 2 || coverage < 0.55 {
            continue;
        }

        // The dark, neutral track style only seeds the filled part. Trace the
        // rest against the local background. Olive bands already span both
        // the empty track and any attached value field.
        let column = |x| slider_column(image, x, top, bottom);
        let olive_end = is_slider_olive(column(right - 1));
        let bg_color = if olive_end {
            None
        } else {
            sample_vertical_surround(image, left, search_right, top, bottom)
        };
        let mut track_right = right;
        let mut track_ref: Option<[u8; 3]> = None;
        let mut knob_skip = 0_u32;
        let max_text_gap = (w / 48).clamp(16, 48);
        let mut tx = right;
        while !olive_end && tx < search_right {
            let col = rgb(column(tx));
            if bg_color.is_some_and(|bg| rgb_delta(col, bg) <= 8) {
                break;
            }
            if let Some(ref_rgb) = track_ref {
                if rgb_delta(col, ref_rgb) <= 18 {
                    track_right = tx + 1;
                    tx += 1;
                } else {
                    // Skip narrow overlaid text or decorations only when the same
                    // track surface resumes before the numeric field or sidebar.
                    let mut resumed_at = None;
                    let look_limit = (tx + max_text_gap).min(search_right);
                    for lx in (tx + 1)..look_limit {
                        let lcol = rgb(column(lx));
                        if bg_color.is_some_and(|bg| rgb_delta(lcol, bg) <= 8) {
                            break;
                        }
                        if rgb_delta(lcol, ref_rgb) <= 18 {
                            resumed_at = Some(lx);
                            break;
                        }
                    }
                    if let Some(next_tx) = resumed_at {
                        track_right = next_tx + 1;
                        tx = next_tx + 1;
                    } else {
                        break;
                    }
                }
            } else {
                // Allow a short thumb/knob (<= 14 px) immediately after the green fill.
                let is_bright_knob = knob_skip < 14
                    && (col[0] > 110 && col[1] > 110 && col[2] > 110)
                    && tx - right < 14;
                if is_bright_knob {
                    knob_skip += 1;
                    track_right = tx + 1;
                } else {
                    track_ref = Some(col);
                    track_right = tx + 1;
                }
                tx += 1;
            }
        }
        if track_right - left < min_track_w.max(4 * bar_h) {
            continue;
        }
        let bounds = PixelRect::new(left, top, track_right, bottom);
        // At fractional scale the first column can be a mixture of the
        // background and fill. Only bridge it if the fill continues inside.
        let fill_start = if is_slider_fill_color(column(left + 1)) {
            left + 1
        } else {
            left
        };
        let fill_right = (fill_start..track_right)
            .find(|&x| !is_slider_fill_color(column(x)))
            .unwrap_or(track_right);
        let readout = slider_readout_start(image, bounds, fill_right);
        bands.push(SliderBand {
            bounds,
            fill_right,
            readout,
            coverage,
        });
    }

    let mut candidates = Vec::with_capacity(bands.len());
    for &SliderBand {
        mut bounds,
        fill_right,
        readout,
        coverage,
    } in &bands
    {
        // At maximum there is no empty track to compare with the readout.
        // A sibling's measured seam resolves even a blank/obscured readout,
        // but only if it coincides with this slider's own fill transition.
        if let Some(edge) = readout {
            bounds.right = edge;
        } else if fill_right < bounds.right
            && bands.iter().any(|other| {
                other.readout == Some(fill_right)
                    && other.bounds.left == bounds.left
                    && other.bounds.right == bounds.right
            })
        {
            bounds.right = fill_right;
        }
        let PixelRect {
            left,
            top,
            right: track_right,
            bottom,
        } = bounds;
        let bar_h = bounds.height();
        let track_w = bounds.width();
        if track_w < min_track_w.max(4 * bar_h) {
            continue;
        }
        let fill_bounds = PixelRect::new(left, top, fill_right, bottom);
        let y_mid = top as f32 + bar_h as f32 * 0.5;
        let track_start = Point::new(left as f32 + 1.0, y_mid);
        let track_end = Point::new((track_right - 1) as f32, y_mid);
        let current_ratio = (fill_right - left) as f32 / track_w as f32;
        let aspect = (track_w as f32 / bar_h as f32).min(20.0) / 20.0;
        let confidence = (0.65 * coverage.min(1.0) + 0.35 * aspect).clamp(0.0, 1.0);
        candidates.push(BrushSliderDetection {
            bounds,
            track_start,
            track_end,
            fill_bounds,
            current_ratio,
            confidence,
        });
    }

    candidates.sort_by_key(|c| (c.bounds.top, c.bounds.left));
    candidates
}

fn slider_readout_start(image: &RgbaImage, band: PixelRect, fill_right: u32) -> Option<u32> {
    if band.right - fill_right < 3 {
        return None;
    }
    let column = |x| slider_column(image, x, band.top, band.bottom);
    // Fractional scaling blends the boundary column with the background
    // or the green fill. Compare interiors, then locate the actual seam.
    let first = column(fill_right + 1);
    let last = column(band.right - 2);
    if !is_slider_olive(first) || !is_slider_olive(last) {
        return None;
    }

    // The empty track is flat. The value input is a slightly darker shade
    // of the same olive, even when both were amplified by HDR capture.
    let threshold = first[1] - first[1] / 16;
    if last[1] < threshold {
        return (fill_right + 1..band.right).find(|&x| column(x)[1] < threshold);
    }

    // A fully filled track abuts the field directly. Require a separate
    // short, labelled field rather than cutting off any plain olive tail.
    let tail = band.right - fill_right;
    let h = band.height();
    if !(h..=3 * h).contains(&tail) || tail * 3 > band.width() {
        return None;
    }
    let mid = band.top + h / 2;
    let mut label = (fill_right..band.right)
        .filter(|&x| image.get_pixel(x, mid)[1].saturating_sub(first[1]) >= 32);
    let start = label.next()?;
    (label.next_back()? - start >= tail / 4).then_some(fill_right)
}

fn is_stacked_slider_pair(
    upper: &BrushSliderDetection,
    lower: &BrushSliderDetection,
    image_height: u32,
) -> bool {
    if lower.bounds.top <= upper.bounds.bottom {
        return false;
    }
    let dy = lower.bounds.top - upper.bounds.bottom;
    let max_dy = (upper.bounds.height() * 10).max(image_height / 8).max(40);
    if dy < 4 || dy > max_dy {
        return false;
    }
    let max_dx = (upper.bounds.width() / 5).max(24);
    if upper.bounds.left.abs_diff(lower.bounds.left) > max_dx {
        return false;
    }
    let w_min = upper.bounds.width().min(lower.bounds.width()) as f32;
    let w_max = upper.bounds.width().max(lower.bounds.width()) as f32;
    if w_min / w_max < 0.60 {
        return false;
    }
    let h_min = upper.bounds.height().min(lower.bounds.height()) as f32;
    let h_max = upper.bounds.height().max(lower.bounds.height()) as f32;
    h_min / h_max >= 0.55
}

fn sample_vertical_surround(
    image: &RgbaImage,
    left: u32,
    right: u32,
    top: u32,
    bottom: u32,
) -> Option<[u8; 3]> {
    let mut rs = Vec::new();
    let mut gs = Vec::new();
    let mut bs = Vec::new();
    let x1 = right.min(left + 32);
    for dy in 3..=6 {
        if let Some(y) = top.checked_sub(dy) {
            for x in left..x1 {
                let p = image.get_pixel(x, y).0;
                if p[3] >= MIN_ALPHA {
                    rs.push(p[0]);
                    gs.push(p[1]);
                    bs.push(p[2]);
                }
            }
        }
        let y_below = bottom + dy - 1;
        if y_below < image.height() {
            for x in left..x1 {
                let p = image.get_pixel(x, y_below).0;
                if p[3] >= MIN_ALPHA {
                    rs.push(p[0]);
                    gs.push(p[1]);
                    bs.push(p[2]);
                }
            }
        }
    }
    if rs.is_empty() {
        return None;
    }
    let mid = rs.len() / 2;
    Some([
        *rs.select_nth_unstable(mid).1,
        *gs.select_nth_unstable(mid).1,
        *bs.select_nth_unstable(mid).1,
    ])
}

// Average the two rims, not the middle: a label can cover most of a
// column without changing either the fill edge or the readout boundary.
fn slider_column(image: &RgbaImage, x: u32, top: u32, bottom: u32) -> [u8; 4] {
    let rim = (bottom - top) / 6;
    let mut sum = [0_u32; 4];
    for y in (top..top + rim).chain(bottom - rim..bottom) {
        let pixel = image.get_pixel(x, y);
        for (total, channel) in sum.iter_mut().zip(pixel.0) {
            *total += u32::from(channel);
        }
    }
    sum.map(|v| (v / (2 * rim)) as u8)
}

/// Segments the foreground character body from the dark studio backdrop inside `rect`
/// using perimeter background color estimation and flood-fill subtraction.
pub fn extract_body_mask(image: &RgbaImage, rect: PixelRect) -> Mask {
    extract_body_band(image, rect, 0)
}

/// Inspect extra rows above and below an interior camera cut. A dark patch
/// enclosed by skin must not become backdrop just because the cut bisects it.
/// Context never changes the paintable bounds or the sampling grid inside.
pub fn extract_body_band(image: &RgbaImage, rect: PixelRect, context: u32) -> Mask {
    let full = PixelRect::new(0, 0, image.width(), image.height());
    let bounds = rect.intersection(full);
    let size = reduced_size(bounds, 1024);
    let [w, h] = size;
    if w == 0 || h == 0 {
        return Mask {
            bounds,
            size: [0, 0],
            marked: Vec::new(),
        };
    }
    let pad = context
        .min(bounds.top)
        .min(image.height() - bounds.bottom)
        .min(bounds.height());
    let extra = (u64::from(pad) * u64::from(h) / u64::from(bounds.height())) as u32;
    let (wu, hu) = (w as usize, (h + 2 * extra) as usize);
    let mut pixels = Vec::with_capacity(wu * hu);
    for (top, bottom, rows) in [
        (bounds.top - pad, bounds.top, extra),
        (bounds.top, bounds.bottom, h),
        (bounds.bottom, bounds.bottom + pad, extra),
    ] {
        let region = PixelRect::new(bounds.left, top, bounds.right, bottom);
        for y in 0..rows {
            for x in 0..w {
                pixels.push(at_fraction(image, region, [x, y], [w, rows]));
            }
        }
    }
    let start = extra as usize * wu;
    let band = start..start + h as usize * wu;

    // Estimate studio backdrop color from the outer perimeter.
    let perimeter = (0..wu)
        .chain((0..hu).map(|y| y * wu + wu - 1))
        .chain((0..wu).map(|x| (hu - 1) * wu + x))
        .chain((0..hu).map(|y| y * wu));
    let mut bins = [(0_u32, [0_u8; 3]); 4096];
    let mut opaque = 0_u32;
    for idx in perimeter.clone() {
        let p = pixels[idx];
        if p[3] >= 128 {
            let key = (usize::from(p[0] >> 4) << 8)
                | (usize::from(p[1] >> 4) << 4)
                | usize::from(p[2] >> 4);
            bins[key].0 += 1;
            bins[key].1 = [p[0], p[1], p[2]];
            opaque += 1;
        }
    }
    let (bin_count, coarse_bg) = bins.into_iter().max_by_key(|b| b.0).unwrap_or((0, [0; 3]));
    if bin_count == 0 || opaque == 0 {
        return Mask {
            bounds,
            size,
            marked: pixels[band].iter().map(|p| p[3] >= 128).collect(),
        };
    }

    // Refine backdrop color with median of perimeter pixels close to the mode, and
    // measure backdrop variation across the studio border.
    let mut near_r = Vec::new();
    let mut near_g = Vec::new();
    let mut near_b = Vec::new();
    for idx in perimeter.clone() {
        let p = pixels[idx];
        if p[3] >= 128 && rgb_delta([p[0], p[1], p[2]], coarse_bg) <= 28 {
            near_r.push(p[0]);
            near_g.push(p[1]);
            near_b.push(p[2]);
        }
    }
    let bg = if near_r.is_empty() {
        coarse_bg
    } else {
        let mid = near_r.len() / 2;
        [
            *near_r.select_nth_unstable(mid).1,
            *near_g.select_nth_unstable(mid).1,
            *near_b.select_nth_unstable(mid).1,
        ]
    };

    let mut deltas: Vec<f32> = near_r
        .iter()
        .zip(&near_g)
        .zip(&near_b)
        .map(|((&r, &g), &b)| euclid_rgb([r, g, b], bg))
        .collect();
    let spread = if deltas.is_empty() {
        8.0
    } else {
        let idx = (deltas.len() * 9 / 10).min(deltas.len() - 1);
        *deltas.select_nth_unstable_by(idx, f32::total_cmp).1
    };
    let threshold = (spread * 2.5).clamp(24.0, 46.0);

    let mut is_bg = vec![false; wu * hu];
    let mut queue = VecDeque::new();
    let mut visit = |idx: usize, queue: &mut VecDeque<usize>| {
        if is_bg[idx] {
            return;
        }
        let p = pixels[idx];
        if p[3] < 128 || euclid_rgb([p[0], p[1], p[2]], bg) <= threshold {
            is_bg[idx] = true;
            queue.push_back(idx);
        }
    };
    for idx in perimeter {
        visit(idx, &mut queue);
    }
    while let Some(idx) = queue.pop_front() {
        let x = idx % wu;
        let y = idx / wu;
        if x > 0 {
            visit(idx - 1, &mut queue);
        }
        if x + 1 < wu {
            visit(idx + 1, &mut queue);
        }
        if y > 0 {
            visit(idx - wu, &mut queue);
        }
        if y + 1 < hu {
            visit(idx + wu, &mut queue);
        }
    }

    let mut marked = is_bg;
    if start != 0 {
        marked.copy_within(band, 0);
        marked.truncate(wu * h as usize);
    }
    for pixel in &mut marked {
        *pixel = !*pixel;
    }
    remove_tiny_foreground_specks(&mut marked, wu, h as usize, 16);
    Mask {
        bounds,
        size,
        marked,
    }
}

fn euclid_rgb(a: [u8; 3], b: [u8; 3]) -> f32 {
    let dr = f32::from(a[0]) - f32::from(b[0]);
    let dg = f32::from(a[1]) - f32::from(b[1]);
    let db = f32::from(a[2]) - f32::from(b[2]);
    (dr * dr + dg * dg + db * db).sqrt()
}

fn remove_tiny_foreground_specks(
    marked: &mut [bool],
    width: usize,
    height: usize,
    min_area: usize,
) {
    let mut seen = vec![false; marked.len()];
    let mut stack = Vec::new();
    let mut component = Vec::new();
    let mut has_large = false;
    let mut tiny_components: Vec<Vec<usize>> = Vec::new();
    for root in 0..marked.len() {
        if !marked[root] || seen[root] {
            continue;
        }
        seen[root] = true;
        stack.push(root);
        component.clear();
        while let Some(idx) = stack.pop() {
            component.push(idx);
            let x = idx % width;
            let y = idx / width;
            for next in [
                x.checked_sub(1).map(|nx| y * width + nx),
                (x + 1 < width).then_some(y * width + x + 1),
                y.checked_sub(1).map(|ny| ny * width + x),
                (y + 1 < height).then_some((y + 1) * width + x),
            ]
            .into_iter()
            .flatten()
            {
                if marked[next] && !seen[next] {
                    seen[next] = true;
                    stack.push(next);
                }
            }
        }
        if component.len() >= min_area {
            has_large = true;
        } else {
            tiny_components.push(component.clone());
        }
    }
    if has_large {
        for comp in tiny_components {
            for idx in comp {
                marked[idx] = false;
            }
        }
    }
}

/// Target region on a detected character silhouette for automatic placement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BodyZone {
    Torso,
    FullBody,
    Head,
    Shoulder,
}

struct MaskComponent {
    cells: Vec<usize>,
    x_min: usize,
    y_min: usize,
    x_max: usize,
    y_max: usize,
}

fn collect_mask_components(mask: &Mask) -> Vec<MaskComponent> {
    let [mw, mh] = mask.size;
    let (mwu, mhu) = (mw as usize, mh as usize);
    let mut seen = vec![false; mask.marked.len()];
    let mut stack = Vec::new();
    let mut components = Vec::new();
    for root in 0..mask.marked.len() {
        if !mask.marked[root] || seen[root] {
            continue;
        }
        seen[root] = true;
        stack.push(root);
        let mut cells = Vec::new();
        let mut x_min = root % mwu;
        let mut y_min = root / mwu;
        let mut x_max = x_min;
        let mut y_max = y_min;
        while let Some(idx) = stack.pop() {
            cells.push(idx);
            let x = idx % mwu;
            let y = idx / mwu;
            x_min = x_min.min(x);
            y_min = y_min.min(y);
            x_max = x_max.max(x);
            y_max = y_max.max(y);
            for next in [
                x.checked_sub(1).map(|nx| y * mwu + nx),
                (x + 1 < mwu).then_some(y * mwu + x + 1),
                y.checked_sub(1).map(|ny| ny * mwu + x),
                (y + 1 < mhu).then_some((y + 1) * mwu + x),
            ]
            .into_iter()
            .flatten()
            {
                if mask.marked[next] && !seen[next] {
                    seen[next] = true;
                    stack.push(next);
                }
            }
        }
        components.push(MaskComponent {
            cells,
            x_min,
            y_min,
            x_max,
            y_max,
        });
    }
    components
}

fn mask_cells_to_screen_rect(
    viewport: PixelRect,
    [mw, mh]: [u32; 2],
    [mx0, my0, mx1, my1]: [usize; 4],
) -> PixelRect {
    let left = viewport.left + (mx0 as u64 * u64::from(viewport.width()) / u64::from(mw)) as u32;
    let top = viewport.top + (my0 as u64 * u64::from(viewport.height()) / u64::from(mh)) as u32;
    let right = viewport.left
        + ((mx1 + 1) as u64 * u64::from(viewport.width())).div_ceil(u64::from(mw)) as u32;
    let bottom = viewport.top
        + ((my1 + 1) as u64 * u64::from(viewport.height())).div_ceil(u64::from(mh)) as u32;
    PixelRect::new(
        left.clamp(viewport.left, viewport.right.saturating_sub(1)),
        top.clamp(viewport.top, viewport.bottom.saturating_sub(1)),
        right.clamp(left + 1, viewport.right),
        bottom.clamp(top + 1, viewport.bottom),
    )
}

/// Detects the primary central sign / painting / neon canvas rectangle in the left/center
/// viewport (`x < sidebar_x.saturating_sub(80)` and `y > height * 14 / 100`), ignoring
/// small UI icons, top toolbar elements, and bottom-right overlays.
pub fn detect_sign_canvas(image: &RgbaImage, sidebar_x: u32) -> Option<PixelRect> {
    let (w, h) = image.dimensions();
    let vp_right = sidebar_x.saturating_sub(80).min(w);
    let vp_top = h * 14 / 100;
    if vp_right < 120 || h.saturating_sub(vp_top) < 80 {
        return None;
    }
    let viewport = PixelRect::new(0, vp_top, vp_right, h);
    let mask = extract_body_mask(image, viewport);
    let [mw, mh] = mask.size;
    if mw == 0 || mh == 0 {
        return None;
    }
    let components = collect_mask_components(&mask);
    let vp_area = u64::from(vp_right) * u64::from(h.saturating_sub(vp_top));
    let mut best: Option<(u64, PixelRect)> = None;
    for comp in components {
        if comp.cells.len() < 16 {
            continue;
        }
        let rect = mask_cells_to_screen_rect(
            viewport,
            [mw, mh],
            [comp.x_min, comp.y_min, comp.x_max, comp.y_max],
        );
        if rect.width() < 120 || rect.height() < 80 {
            continue;
        }
        let bbox_cells = (comp.x_max - comp.x_min + 1) * (comp.y_max - comp.y_min + 1);
        let fill = comp.cells.len() as f32 / bbox_cells.max(1) as f32;
        if fill < 0.45 {
            continue;
        }
        let area = rect.area();
        // Skip small bottom-right mini-pad / favorite overlays and bottom taskbar strips.
        let in_bottom_right =
            rect.left > vp_right * 70 / 100 && rect.top > h * 75 / 100 && area * 12 < vp_area;
        let is_bottom_taskbar = rect.top > h * 90 / 100 && rect.height() < h / 10;
        if in_bottom_right || is_bottom_taskbar {
            continue;
        }
        if best.as_ref().is_none_or(|(best_area, _)| area > *best_area) {
            best = Some((area, rect));
        }
    }
    let (_, mut rect) = best?;
    if rect.width() >= 132 && rect.height() >= 92 {
        let inset = (rect.width().min(rect.height()) / 60).clamp(2, 5);
        rect = PixelRect::new(
            rect.left + inset,
            rect.top + inset,
            rect.right - inset,
            rect.bottom - inset,
        );
    }
    Some(rect)
}

/// Detects the Paint Bucket tool icon (tool #5 of 5 under `TOOLS`) in the upper-right
/// Tattoo Chair sidebar. Returns `None` in Sign Editor (which has only 3 tool icons).
pub fn detect_bucket_tool(
    image: &RgbaImage,
    sidebar_x: u32,
    slider_top: Option<u32>,
) -> Option<PixelPoint> {
    let (w, h) = image.dimensions();
    let region_left = sidebar_x.min(w);
    let region_bottom = slider_top.unwrap_or(h * 35 / 100).min(h);
    if w.saturating_sub(region_left) < 40 || region_bottom < 16 {
        return None;
    }
    let region = PixelRect::new(region_left, 0, w, region_bottom);
    let bg = estimate_region_bg(image, region);
    let mut mask = Mask {
        bounds: region,
        size: [region.width(), region.height()],
        marked: vec![false; (region.width() * region.height()) as usize],
    };
    for y in 0..region.height() {
        for x in 0..region.width() {
            let p = image.get_pixel(region.left + x, region.top + y).0;
            if p[3] >= MIN_ALPHA && rgb_delta(rgb(p), bg) > 18 {
                mask.marked[(y * region.width() + x) as usize] = true;
            }
        }
    }
    let min_side = (h / 90).max(8);
    let max_side = (h / 7).max(96);
    let mut icons: Vec<PixelRect> = collect_mask_components(&mask)
        .into_iter()
        .filter_map(|comp| {
            let rect = mask_cells_to_screen_rect(
                region,
                mask.size,
                [comp.x_min, comp.y_min, comp.x_max, comp.y_max],
            );
            let rw = rect.width();
            let rh = rect.height();
            if !(min_side..=max_side).contains(&rw) || !(min_side..=max_side).contains(&rh) {
                return None;
            }
            let aspect = rw as f32 / rh as f32;
            let bbox_cells = (comp.x_max - comp.x_min + 1) * (comp.y_max - comp.y_min + 1);
            let fill = comp.cells.len() as f32 / bbox_cells.max(1) as f32;
            ((0.55..=1.8).contains(&aspect) && fill >= 0.45).then_some(rect)
        })
        .collect();
    icons.sort_by_key(|r| (r.top, r.left));

    for (i, anchor) in icons.iter().enumerate() {
        let ay = anchor.center().y;
        let aw = anchor.width() as f32;
        let ah = anchor.height() as f32;
        let mut row: Vec<PixelRect> = icons
            .iter()
            .copied()
            .filter(|cand| {
                let cy = cand.center().y;
                (cy - ay).abs() <= ah * 0.45
                    && (cand.width() as f32 - aw).abs() <= (aw * 0.35).max(3.0)
                    && (cand.height() as f32 - ah).abs() <= (ah * 0.35).max(3.0)
            })
            .collect();
        row.sort_by_key(|r| r.left);
        row.dedup_by(|a, b| (a.center().x - b.center().x).abs() < aw * 0.5);
        if row.len() == 5 {
            let spacings: Vec<f32> = row
                .windows(2)
                .map(|pair| pair[1].center().x - pair[0].center().x)
                .collect();
            let mut sorted = spacings.clone();
            sorted.sort_by(f32::total_cmp);
            let med = sorted[sorted.len() / 2];
            if med >= aw * 0.8
                && spacings
                    .iter()
                    .all(|&dx| (dx - med).abs() <= (med * 0.30).max(4.0))
            {
                let bucket = row[4].center();
                return Some(PixelPoint::new(
                    bucket.x.round() as u32,
                    bucket.y.round() as u32,
                ));
            }
        }
        if i > 12 {
            break;
        }
    }
    None
}

/// Detects the Solid Hard Round Brush preset (`⚪`, slot #3 of 7 under `КИСТЬ`) immediately
/// above the `РАЗМЕР` slider. Prevents Rust's default Soft Airbrush (#2) from blurring fine art.
pub fn detect_hard_brush_tool(
    image: &RgbaImage,
    sidebar_x: u32,
    slider_top: Option<u32>,
) -> Option<PixelPoint> {
    detect_brush_row(image, sidebar_x, slider_top).map(|(center, _)| center)
}

fn detect_brush_row(
    image: &RgbaImage,
    sidebar_x: u32,
    slider_top: Option<u32>,
) -> Option<(PixelPoint, f32)> {
    let (w, h) = image.dimensions();
    let region_left = sidebar_x.min(w);
    let slider_top = slider_top?;
    if slider_top >= h {
        return None;
    }
    let band_bottom = slider_top.saturating_sub(4);
    let band_top = band_bottom.saturating_sub((h / 10).max(28));
    if w.saturating_sub(region_left) < 40 || band_bottom.saturating_sub(band_top) < 12 {
        return None;
    }
    let region = PixelRect::new(region_left, band_top, w, band_bottom);
    let bg = estimate_region_bg(image, region);
    let mut mask = Mask {
        bounds: region,
        size: [region.width(), region.height()],
        marked: vec![false; (region.width() * region.height()) as usize],
    };
    for y in 0..region.height() {
        for x in 0..region.width() {
            let p = image.get_pixel(region.left + x, region.top + y).0;
            // Slot #1 (soft airbrush) is dimmer (~96) than slots #2..#7, so check contrast against sidebar bg.
            if p[3] >= MIN_ALPHA && p[0].max(p[1]).max(p[2]) >= 75 && rgb_delta(rgb(p), bg) >= 35 {
                mask.marked[(y * region.width() + x) as usize] = true;
            }
        }
    }
    let min_side = (h / 110).max(6);
    let max_side = (h / 12).max(64);
    let mut icons: Vec<PixelRect> = collect_mask_components(&mask)
        .into_iter()
        .filter_map(|comp| {
            let rect = mask_cells_to_screen_rect(
                region,
                mask.size,
                [comp.x_min, comp.y_min, comp.x_max, comp.y_max],
            );
            let rw = rect.width();
            let rh = rect.height();
            if !(min_side..=max_side).contains(&rw) || !(min_side..=max_side).contains(&rh) {
                return None;
            }
            let aspect = rw as f32 / rh as f32;
            let bbox_cells = (comp.x_max - comp.x_min + 1) * (comp.y_max - comp.y_min + 1);
            let fill = comp.cells.len() as f32 / bbox_cells.max(1) as f32;
            ((0.50..=2.0).contains(&aspect) && fill >= 0.30).then_some(rect)
        })
        .collect();

    // A thick selection outline and its enclosed glyph are two components
    // but just one preset. Keep the glyph, whose center doesn't move on selection.
    icons.sort_unstable_by_key(|r| (r.left, r.top));
    let mut found = None;
    'rows: for anchor in &icons {
        let ay = anchor.center().y;
        let y_tolerance = (anchor.height() as f32 * 0.45).max(5.0);
        let mut slots = [PixelRect::default(); 7];
        let mut count = 0;
        for &icon in &icons {
            if (icon.center().y - ay).abs() > y_tolerance {
                continue;
            }
            if count > 0 && icon.intersection(slots[count - 1]) == icon {
                slots[count - 1] = icon;
                continue;
            }
            if count == slots.len() {
                continue 'rows;
            }
            slots[count] = icon;
            count += 1;
        }
        if count != slots.len() {
            continue;
        }
        let row = slots.map(PixelRect::center);
        let pitch = (row[6].x - row[0].x) / 6.0;
        let min_pitch = (w / 100).max(min_side) as f32;
        if pitch < min_pitch
            || row
                .windows(2)
                .any(|pair| ((pair[1].x - pair[0].x) - pitch).abs() > pitch * 0.20)
        {
            continue;
        }
        // PixelRect centers are measured from pixel edges, not pixel indices.
        let center = PixelPoint::new(row[2].x as u32, row[2].y as u32);
        if !mask.at_screen(center.as_i32()) {
            continue; // An empty selection outline isn't the solid brush.
        }
        if found.is_some_and(|previous| previous != (center, pitch)) {
            return None; // Competing complete rows: no unambiguous tool.
        }
        found = Some((center, pitch));
    }
    found
}

/// Detects the top-bar Undo (`↩`) square button in either Rust editor.
/// Sign Editor begins the 8-button toolbar with a red Trash button (Undo is index 3);
/// Tattoo Chair omits Trash (Undo is index 2).
pub fn detect_undo_tool(
    image: &RgbaImage,
    sidebar_x: u32,
    editor_kind: EditorKind,
) -> Option<PixelPoint> {
    detect_top_bar_tools(image, sidebar_x, editor_kind).0
}

fn detect_top_bar_tools(
    image: &RgbaImage,
    sidebar_x: u32,
    editor_kind: EditorKind,
) -> (Option<PixelPoint>, Option<PixelPoint>) {
    let (w, h) = image.dimensions();
    let max_x = sidebar_x.min(w * 65 / 100);
    let max_y = (h * 15 / 100).max(48).min(h);
    if max_x < 120 || max_y < 16 {
        return (None, None);
    }
    let region = PixelRect::new(0, 0, max_x, max_y);
    // A close-up puts the model behind the toolbar. Background subtraction
    // then joins Undo to the shoulder. The chair's eight buttons all have a
    // green backing (including disabled Undo/Redo); signs also have red Trash.
    let bg = (editor_kind == EditorKind::SignEditor).then(|| estimate_region_bg(image, region));
    let mut mask = Mask {
        bounds: region,
        size: [region.width(), region.height()],
        marked: vec![false; (region.width() * region.height()) as usize],
    };
    for y in 0..region.height() {
        for x in 0..region.width() {
            let p = image.get_pixel(x, y).0;
            let button = match bg {
                Some(bg) => rgb_delta(rgb(p), bg) >= 20,
                None => {
                    p[1] >= 70 && p[1].saturating_sub(p[0]) >= 5 && p[1].saturating_sub(p[2]) >= 16
                }
            };
            if p[3] >= MIN_ALPHA && button {
                mask.marked[(y * region.width() + x) as usize] = true;
            }
        }
    }
    let min_side = (h / 32).max(12);
    let max_side = (h / 6).max(64);
    let mut buttons: Vec<PixelRect> = collect_mask_components(&mask)
        .into_iter()
        .filter_map(|comp| {
            let rect = mask_cells_to_screen_rect(
                region,
                mask.size,
                [comp.x_min, comp.y_min, comp.x_max, comp.y_max],
            );
            let rw = rect.width();
            let rh = rect.height();
            if !(min_side..=max_side).contains(&rw) || !(min_side..=max_side).contains(&rh) {
                return None;
            }
            let aspect = rw as f32 / rh as f32;
            let bbox_cells = (comp.x_max - comp.x_min + 1) * (comp.y_max - comp.y_min + 1);
            let fill = comp.cells.len() as f32 / bbox_cells.max(1) as f32;
            ((0.75..=1.35).contains(&aspect) && fill >= 0.70).then_some(rect)
        })
        .collect();
    buttons.sort_by_key(|r| (r.top, r.left));

    let undo_idx = match editor_kind {
        EditorKind::SignEditor => 3,
        EditorKind::TattooChair => 2,
    };
    let mut best: Option<(u32, usize, PixelPoint, Option<PixelPoint>)> = None;
    for anchor in &buttons {
        let ay = anchor.center().y;
        let aw = anchor.width() as f32;
        let ah = anchor.height() as f32;
        let mut row: Vec<PixelRect> = buttons
            .iter()
            .copied()
            .filter(|c| {
                (c.center().y - ay).abs() <= ah * 0.30
                    && (c.width() as f32 - aw).abs() <= aw * 0.25
                    && (c.height() as f32 - ah).abs() <= ah * 0.25
            })
            .collect();
        row.sort_by_key(|r| r.left);
        row.dedup_by(|a, b| (a.center().x - b.center().x).abs() < aw * 0.5);
        if row.len() < 6 || (editor_kind == EditorKind::TattooChair && row.len() != 8) {
            continue;
        }
        let pitch = match row.last() {
            Some(last) => (last.center().x - row[0].center().x) / (row.len() - 1) as f32,
            None => continue,
        };
        if pitch < aw * 1.05
            || pitch > aw * 2.5
            || row.windows(2).any(|pair| {
                ((pair[1].center().x - pair[0].center().x) - pitch).abs() > (pitch * 0.20).max(4.0)
            })
        {
            continue;
        }
        let Some(&target) = row.get(undo_idx) else {
            continue;
        };
        let to_pt = |rect: PixelRect| {
            let center = rect.center();
            PixelPoint::new(center.x.round() as u32, center.y.round() as u32)
        };
        let undo_pt = to_pt(target);
        let pose_pt = (editor_kind == EditorKind::TattooChair)
            .then(|| row.get(7).copied().map(to_pt))
            .flatten();
        let key = (target.height(), row.len(), undo_pt, pose_pt);
        if best.is_none_or(|b| (key.0, key.1) > (b.0, b.1)) {
            best = Some(key);
        }
    }
    best.map_or((None, None), |(_, _, undo, pose)| (Some(undo), pose))
}

/// Detects the 3 top-left blue viewport rotation/reset controls (`↺ ✛ ↻`) when present.
pub fn detect_rotate_controls(image: &RgbaImage, sidebar_x: u32) -> Option<ViewportControls> {
    let (w, h) = image.dimensions();
    let max_x = sidebar_x.min(w * 65 / 100);
    let max_y = (h * 18 / 100).max(48).min(h);
    if max_x < 40 || max_y < 16 {
        return None;
    }
    let region = PixelRect::new(0, 0, max_x, max_y);
    let mut mask = Mask {
        bounds: region,
        size: [region.width(), region.height()],
        marked: vec![false; (region.width() * region.height()) as usize],
    };
    for y in 0..region.height() {
        for x in 0..region.width() {
            let p = image.get_pixel(x, y).0;
            if p[3] >= MIN_ALPHA
                && p[2] >= 130
                && p[2] > p[0].saturating_add(30)
                && p[1] >= 75
                && p[1] > p[0].saturating_add(12)
            {
                mask.marked[(y * region.width() + x) as usize] = true;
            }
        }
    }
    let mut icons: Vec<PixelRect> = collect_mask_components(&mask)
        .into_iter()
        .filter_map(|comp| {
            let rect = mask_cells_to_screen_rect(
                region,
                mask.size,
                [comp.x_min, comp.y_min, comp.x_max, comp.y_max],
            );
            (rect.width() >= 8 && rect.height() >= 8 && rect.width() <= 160 && rect.height() <= 160)
                .then_some(rect)
        })
        .collect();
    icons.sort_by_key(|r| (r.top, r.left));
    for anchor in &icons {
        let ay = anchor.center().y;
        let ah = anchor.height() as f32;
        let mut row: Vec<PixelRect> = icons
            .iter()
            .copied()
            .filter(|c| (c.center().y - ay).abs() <= ah.max(12.0) * 0.6)
            .collect();
        row.sort_by_key(|r| r.left);
        if row.len() == 3 {
            let pt = |r: PixelRect| {
                let c = r.center();
                PixelPoint::new(c.x.round() as u32, c.y.round() as u32)
            };
            return Some(ViewportControls {
                left: pt(row[0]),
                reset: pt(row[1]),
                right: pt(row[2]),
            });
        }
    }
    None
}

// A thin recording outline can connect a cropped torso to every side of
// the frame. Only trim a distinct, uniform ring around the entire client.
fn capture_inset(image: &RgbaImage) -> u32 {
    let (w, h) = image.dimensions();
    let limit = (w.min(h) / 40).min(8);
    let color = rgb(image.get_pixel(w / 2, 0).0);
    for i in 0..=limit {
        let right = w - i - 1;
        let bottom = h - i - 1;
        let matches = |x, y| rgb_delta(rgb(image.get_pixel(x, y).0), color) <= 3;
        let ring = (1..=7).all(|n| {
            let x = w / 8 * n;
            let y = h / 8 * n;
            matches(x, i) && matches(x, bottom) && matches(i, y) && matches(right, y)
        });
        if !ring {
            return i;
        }
    }
    0
}

/// Detects the character in the viewport left of the editor sidebar. Returns no mask
/// when the backdrop and UI do not contain a plausible foreground silhouette.
///
/// The returned mask is in screenshot coordinates and can be used both to clip
/// paint and to suggest a placement with [`suggest_mask_zone_placement`].
pub fn detect_body_silhouette(image: &RgbaImage, sidebar_x: Option<u32>) -> Option<Mask> {
    let (w, h) = image.dimensions();
    let vp_right = sidebar_x.unwrap_or(w.saturating_mul(72) / 100).min(w);
    if vp_right < 16 || h < 16 {
        return None;
    }
    let inset = capture_inset(image);
    let bounds = PixelRect::new(inset, inset, vp_right.min(w - inset), h - inset);
    let backdrop = estimate_region_bg(image, bounds);
    let viewport_flat = flat_body_backdrop(image, bounds, backdrop);

    // At a close zoom the model can occupy both backdrop probes for every row
    // below the shoulders. Learn the flat backdrop from the exposed upper corners.
    let upper = PixelRect::new(0, h / 8, vp_right, h / 3);
    let left = PixelRect::new(vp_right / 16, upper.top, vp_right / 5, upper.bottom);
    let right = PixelRect::new(
        vp_right - left.right,
        upper.top,
        vp_right - left.left,
        upper.bottom,
    );
    if !viewport_flat || !flat_body_backdrop(image, left, backdrop) {
        let corner = estimate_region_bg(image, left);
        if flat_body_backdrop(image, left, corner)
            && flat_body_backdrop(image, right, corner)
            && let Some(body) =
                retain_body_component(image, segment_flat_body(image, bounds, corner, upper), true)
        {
            return Some(body);
        }
    }

    let mask = if viewport_flat {
        segment_flat_body(image, bounds, backdrop, bounds)
    } else {
        segment_body_foreground(image, bounds, backdrop)
    };
    retain_body_component(image, mask, false)
}

fn retain_body_component(image: &RgbaImage, mut mask: Mask, cropped_only: bool) -> Option<Mask> {
    let mut components = collect_mask_components(&mask);
    let (body, _) = components
        .iter()
        .enumerate()
        .filter(|(_, comp)| looks_like_body(image, &mask, comp, cropped_only))
        .max_by_key(|(_, comp)| comp.cells.len())?;
    let body = components.swap_remove(body);
    // In a waist close-up the toolbar touches the upper edge of the shirt.
    // It can belong to the same component, unlike the free-standing icons.
    if cropped_only && body.y_min == 0 && body.y_max + 1 == mask.size[1] as usize {
        let w = mask.size[0] as usize;
        let row = mask.size[1] as usize / 2;
        let middle = BodySpan::from_row(&mask.marked[row * w..(row + 1) * w]);
        if middle.width() * 3 < w * 2 {
            mask.marked[..w * (row / 5)].fill(false);
        }
    }
    for comp in &components {
        for &idx in &comp.cells {
            mask.marked[idx] = false;
        }
    }
    if !components.is_empty() && !cropped_only {
        retain_arm_fragments(image, &mut mask, &body, &components);
    }
    Some(mask)
}

fn retain_arm_fragments(
    image: &RgbaImage,
    mask: &mut Mask,
    body: &MaskComponent,
    fragments: &[MaskComponent],
) {
    let [mw, mh] = mask.size.map(|n| n as usize);
    let height = body.y_max - body.y_min + 1;
    if height < mh / 3 {
        return; // A small exposed patch doesn't establish body proportions.
    }
    let axis = body.cells.iter().map(|idx| idx % mw).sum::<usize>() / body.cells.len();
    let gap = (height / 24).max(3) + 1;
    let min_side = (height / 80).max(3);
    let sample = |idx: usize| {
        let at = [(idx % mw) as u32, (idx / mw) as u32];
        rgb(at_fraction(image, mask.bounds, at, mask.size))
    };

    // A dark seam can split an arm at the shoulder and again at the wrist.
    // Admit at most one arm, then one hand per side. Never paint the seam.
    for hand in [false, true] {
        let mut best: [Option<&MaskComponent>; 2] = [None; 2];
        for part in fragments {
            let w = part.x_max - part.x_min + 1;
            let h = part.y_max - part.y_min + 1;
            let right = part.x_min > axis;
            let side = usize::from(right);
            if (w.max(h) <= height / 7) != hand
                || w.min(h) < min_side
                || w.max(h) > height / 2
                || part.cells.len() < min_side * min_side
                || part.cells.len() > w.max(h) * height / 7
                || part.y_min < (body.y_min + height / 10).max(mh / 10)
                || part.y_max > body.y_min + height * 3 / 4
                || (part.x_min..=part.x_max).contains(&axis)
                || axis.abs_diff(part.x_min).max(axis.abs_diff(part.x_max)) > height * 2 / 3
                || best[side].is_some_and(|prev| prev.cells.len() >= part.cells.len())
            {
                continue;
            }

            // Require actual nearby foreground across a narrow lateral or
            // vertical gap, not just overlapping bounding boxes. Compare the
            // facing colors so nearby HUD glyphs don't extend the outline.
            let mut support = 0;
            for &idx in &part.cells {
                let (x, y) = (idx % mw, idx / mw);
                let inward = (1..=gap.min(axis.abs_diff(x)))
                    .map(|d| if right { idx - d } else { idx + d })
                    .find(|&at| mask.marked[at]);
                let above = (1..=gap.min(y))
                    .map(|d| idx - d * mw)
                    .find(|&at| mask.marked[at]);
                let matches = |neighbor: usize| {
                    if rgb_delta(sample(idx), sample(neighbor)) > 32 {
                        return false;
                    }
                    // A hand must extend a narrow wrist, not a broad torso
                    // edge alongside which a compact widget might sit.
                    if !hand {
                        return true;
                    }
                    let (step, pos, len) = if neighbor / mw == y {
                        (mw, y, mh)
                    } else {
                        (1, x, mw)
                    };
                    let limit = height / 6;
                    let before = (1..=pos.min(limit))
                        .take_while(|d| mask.marked[neighbor - d * step])
                        .count();
                    let after = (1..=(len - 1 - pos).min(limit))
                        .take_while(|d| mask.marked[neighbor + d * step])
                        .count();
                    before + after < limit
                };
                if inward.is_some_and(matches) || above.is_some_and(matches) {
                    support += 1;
                    if support >= min_side {
                        best[side] = Some(part);
                        break;
                    }
                }
            }
        }
        for part in best.into_iter().flatten() {
            for &idx in &part.cells {
                mask.marked[idx] = true;
            }
        }
    }
}

fn flat_body_backdrop(image: &RgbaImage, bounds: PixelRect, reference: [u8; 3]) -> bool {
    let mut matching = 0;
    let mut total = 0;
    for y in (bounds.top..bounds.bottom).step_by((bounds.height() / 96).max(1) as usize) {
        for x in (bounds.left..bounds.right).step_by((bounds.width() / 96).max(1) as usize) {
            let p = image.get_pixel(x, y).0;
            matching += (p[3] >= 128 && rgb_delta(rgb(p), reference) <= 2) as usize;
            total += 1;
        }
    }
    matching * 3 >= total * 2
}

fn segment_flat_body(
    image: &RgbaImage,
    mut bounds: PixelRect,
    backdrop: [u8; 3],
    exposed: PixelRect,
) -> Mask {
    // The palette/slider can give a point inside the sidebar, not its left edge.
    // Recover the last backdrop column before that panel joins a clipped arm.
    let rows = (exposed.top..exposed.bottom).step_by((exposed.height() / 96).max(1) as usize);
    let count = rows.len();
    let matching = |x| {
        rows.clone()
            .filter(|&y| rgb_delta(rgb(image.get_pixel(x, y).0), backdrop) <= 3)
            .count()
    };
    if matching(bounds.right - 1) * 4 <= count {
        let search_left = bounds.right - bounds.width() / 12;
        if let Some(x) = (search_left..bounds.right - 1)
            .rev()
            .find(|&x| matching(x) * 3 >= count * 2)
        {
            bounds.right = x + 1;
        }
    }
    let size = reduced_size(bounds, 1024);
    let marked = (0..size[1])
        .flat_map(|y| (0..size[0]).map(move |x| at_fraction(image, bounds, [x, y], size)))
        .map(|p| p[3] >= 128 && rgb_delta(rgb(p), backdrop) > 3)
        .collect();
    Mask {
        bounds,
        size,
        marked,
    }
}

fn segment_body_foreground(image: &RgbaImage, bounds: PixelRect, reference: [u8; 3]) -> Mask {
    // Unlike perimeter flood-fill, compare even enclosed pixels against the backdrop:
    // a hole between a bent arm and the torso must not become paintable.
    let size = reduced_size(bounds, 1024);
    let [w, h] = size;
    let mut marked = Vec::with_capacity(w as usize * h as usize);
    let left_band: [u32; 9] = std::array::from_fn(|i| (w - 1) * (4 + 2 * i as u32) / 100);
    let right_band = left_band.map(|x| w - 1 - x);
    let margin: [u32; 9] = std::array::from_fn(|i| (w - 1) * (i as u32 + 1) / 250);
    let opposite = margin.map(|x| w - 1 - x);
    for y in 0..h {
        let sample = |x| at_fraction(image, bounds, [x, y], size);
        let probe = |xs: [u32; 9]| {
            let samples = xs.map(sample);
            let median: [u8; 4] = std::array::from_fn(|channel| {
                let mut values = samples.map(|p| p[channel]);
                *values.select_nth_unstable(4).1
            });
            (xs, samples, median)
        };
        let (mut left_xs, mut left_samples, mut left) = probe(left_band);
        let (mut right_xs, mut right_samples, mut right) = probe(right_band);
        // Outstretched arms may occupy *both* probe bands. On a shaded
        // backdrop, prefer the exposed margins if they agree with the studio.
        let off_backdrop = |p| rgb_delta(rgb(p), reference) > 24;
        if off_backdrop(left) && off_backdrop(right) {
            let (xs, a, l) = probe(margin);
            let (ys, b, r) = probe(opposite);
            if !off_backdrop(l) && !off_backdrop(r) && l[3] >= 128 && r[3] >= 128 {
                (left_xs, left_samples, left) = (xs, a, l);
                (right_xs, right_samples, right) = (ys, b, r);
            }
        }
        let anchor = left_xs[4] as f32;
        let inv_span = 1.0 / (right_xs[4] - left_xs[4]) as f32;
        let (use_left, use_right) = match (left[3] >= 128, right[3] >= 128) {
            (true, true) if rgb_delta(rgb(left), rgb(right)) > 24 => {
                // A panel or clothing can cover one probe band. Trust the side
                // closer to the viewport's usual backdrop instead of blending it in.
                let use_left = rgb_delta(rgb(left), reference) <= rgb_delta(rgb(right), reference);
                (use_left, !use_left)
            }
            sides => sides,
        };
        if !use_left && !use_right {
            marked.extend((0..w).map(|x| sample(x)[3] >= 128));
            continue;
        }
        let left_color = rgb(if use_left { left } else { right });
        let right_color = rgb(if use_right { right } else { left });
        let backdrop = |x| {
            let t = (x as f32 - anchor) * inv_span;
            std::array::from_fn(|c| {
                let a = f32::from(left_color[c]);
                (a + (f32::from(right_color[c]) - a) * t).round() as u8
            })
        };
        let noise = |xs: [u32; 9], samples: [[u8; 4]; 9]| {
            let mut deltas =
                std::array::from_fn::<_, 9, _>(|i| rgb_delta(rgb(samples[i]), backdrop(xs[i])));
            *deltas.select_nth_unstable(4).1
        };
        let left_noise = use_left.then(|| noise(left_xs, left_samples));
        let right_noise = use_right.then(|| noise(right_xs, right_samples));
        let spread = left_noise.into_iter().chain(right_noise).min().unwrap_or(0);
        let tolerance = 3 + spread.min(5) * 2;
        marked.extend((0..w).map(|x| {
            let p = sample(x);
            p[3] >= 128 && rgb_delta(rgb(p), backdrop(x)) > tolerance
        }));
    }
    Mask {
        bounds,
        size,
        marked,
    }
}

#[derive(Clone, Copy, Default)]
struct BodySpan {
    left: usize,
    right: usize,
}

impl BodySpan {
    fn from_row(row: &[bool]) -> Self {
        row.iter()
            .position(|&b| b)
            .map_or(Self::default(), |left| Self {
                left,
                right: row.iter().rposition(|&b| b).unwrap() + 1,
            })
    }

    fn width(self) -> usize {
        self.right - self.left
    }

    fn center(self) -> usize {
        self.left + self.width() / 2
    }

    fn union(self, other: Self) -> Self {
        if self.width() == 0 {
            other
        } else if other.width() == 0 {
            self
        } else {
            Self {
                left: self.left.min(other.left),
                right: self.right.max(other.right),
            }
        }
    }
}

fn fills_cropped_view(rows: &[BodySpan], viewport_width: usize) -> bool {
    let n = rows.len();
    let centered =
        |row: &BodySpan| row.left <= viewport_width / 2 && row.right > viewport_width / 2;
    let narrow_top = rows[n / 8..n / 3]
        .iter()
        .filter(|row| centered(row) && row.width() * 2 <= viewport_width)
        .count();
    let flaring = rows[n / 4..n * 3 / 4]
        .iter()
        .filter(|row| row.width() * 2 > viewport_width && row.width() * 4 < viewport_width * 3)
        .count();
    let broad_bottom = rows[n / 2..]
        .iter()
        .filter(|row| row.width() * 4 >= viewport_width * 3)
        .count();
    // A clipped neck opens into a broad back, not an abrupt rectangular panel.
    narrow_top >= (n / 10).max(2) && flaring >= (n / 16).max(2) && broad_bottom >= (n / 4).max(2)
}

// Shift + right drag can frame just the abdomen. Require both sides to
// taper progressively into the waist and flare again toward the hips.
// A rectangular panel, even with a narrower centre section, must fail.
fn cropped_waist(rows: &[BodySpan], width: usize) -> bool {
    let at = |percent: usize| rows[(rows.len() - 1) * percent / 100];
    let waist = at(55);
    if waist.center().abs_diff(width / 2) > width / 16
        || !(width / 3..width * 2 / 3).contains(&waist.width())
    {
        return false;
    }
    let wider =
        |a: BodySpan, b: BodySpan| a.left + width / 60 < b.left && a.right > b.right + width / 60;
    wider(at(16), at(31)) && wider(at(31), waist) && wider(at(80), waist) && wider(at(94), at(80))
}

fn looks_like_body(
    image: &RgbaImage,
    mask: &Mask,
    comp: &MaskComponent,
    cropped_only: bool,
) -> bool {
    let [mw, mh] = mask.size;
    let (mw, mh) = (mw as usize, mh as usize);
    let width = comp.x_max - comp.x_min + 1;
    let height = comp.y_max - comp.y_min + 1;
    let cx = comp.x_min + width / 2;
    let cy = comp.y_min + height / 2;
    if width < (mw / 25).max(5)
        || height < (mh / 12).max(5)
        || !(mw / 5..=mw * 4 / 5).contains(&cx)
        || !(mh / 5..=mh * 4 / 5).contains(&cy)
    {
        return false;
    }
    let tall = height * 5 >= mh;
    let wide = width * 5 >= mw * 4;
    let reaches_top_and_bottom = comp.y_min <= mh / 20 && comp.y_max + 1 >= mh - mh / 20;
    if cropped_only && !reaches_top_and_bottom {
        return false;
    }
    let mut spans = Vec::new();
    if tall {
        spans.resize(height, BodySpan::default());
        for &idx in &comp.cells {
            let x = idx % mw;
            let span = &mut spans[idx / mw - comp.y_min];
            *span = span.union(BodySpan {
                left: x,
                right: x + 1,
            });
        }
        if reaches_top_and_bottom
            && (fills_cropped_view(&spans, mw) || (cropped_only && cropped_waist(&spans, mw)))
        {
            return true;
        }
    }
    if cropped_only {
        return false;
    }
    if wide || (tall && width >= height * 3 / 4 && comp.cells.len() * 4 < width * height) {
        if !tall {
            return false;
        }
        // A T-pose may also have a sparse bounding box in a wide viewport.
        let broad = |row: &BodySpan| row.width() * 4 >= (if wide { mw } else { width }) * 3;
        // A wide, horizontal arm band needs narrower rows above and below it.
        // If no row is this wide, the component may still be a diagonal pose.
        if let Some(first) = spans.iter().position(broad) {
            let last = spans.iter().rposition(broad).unwrap();
            let slim_centered = |row: &&BodySpan| {
                row.left <= mw / 2 && row.right > mw / 2 && row.width() * 2 <= width
            };
            let min_slim_rows = (height / 12).max(2);
            return spans[..first].iter().filter(slim_centered).count() >= min_slim_rows
                && spans[last + 1..].iter().filter(slim_centered).count() >= min_slim_rows
                && spans[first..=last].iter().filter(|row| broad(row)).count()
                    >= (height / 25).max(2);
        }
    }
    if comp.cells.len() * 4 < width * height {
        return false;
    }

    // UI panels maintain their outside width through the middle rows. A real
    // silhouette tapers and has visible edges, unlike a smooth backdrop gradient.
    if tall {
        let mut min_span = width;
        let mut max_span = 0;
        let mut visible_edges = 0;
        for percent in [15, 30, 50, 70, 85] {
            let offset = (height - 1) * percent / 100;
            let y = comp.y_min + offset;
            let span = spans[offset];
            let left = span.left;
            let right = span.right - 1;
            min_span = min_span.min(span.width());
            max_span = max_span.max(span.width());

            let edge_visible = |inside, outside| {
                let sample = |x| at_fraction(image, mask.bounds, [x, y as u32], mask.size);
                let a = sample(inside as u32);
                let b = sample(outside as u32);
                rgb_delta(rgb(a), rgb(b)) >= 4 || a[3].abs_diff(b[3]) >= 128
            };
            visible_edges += (left >= 2 && edge_visible(left, left - 2)) as usize;
            visible_edges += (right + 2 < mw && edge_visible(right, right + 2)) as usize;
        }
        if min_span * 5 <= max_span * 4 && visible_edges >= 3 {
            return true;
        }
    }

    // A small exposed skin region may not have enough outline for body proportions.
    // Require skin-like color evidence as well, rather than picking a compact UI icon.
    if width * 5 >= mw || height * 5 >= mh || width > height * 2 || height > width * 2 {
        return false;
    }
    let mut warm = 0;
    let mut total = 0;
    for &idx in comp.cells.iter().step_by((comp.cells.len() / 16).max(1)) {
        let at = [(idx % mw) as u32, (idx / mw) as u32];
        let [r, g, b, _] = at_fraction(image, mask.bounds, at, mask.size);
        warm += is_skin_sample([r, g, b]) as usize;
        total += 1;
    }
    warm * 4 >= total * 3
}

/// Warm, exposed surface sample for the chair's illumination estimate, not a silhouette test.
pub fn is_skin_sample(rgb: [u8; 3]) -> bool {
    is_skin_sample_at(rgb, 96)
}

pub(crate) fn is_skin_sample_at([r, g, b]: [u8; 3], min_red: u8) -> bool {
    r >= min_red && r.saturating_sub(g) >= 12 && g.saturating_sub(b) >= 8
}

/// Suggests a tight chest / upper-torso placement in the left character viewport.
pub fn suggest_body_placement(image: &RgbaImage, sidebar_x: Option<u32>) -> Option<PixelRect> {
    suggest_zone_placement(image, sidebar_x, BodyZone::Torso)
}

/// Detects a character silhouette and suggests placement for the requested [`BodyZone`].
pub fn suggest_zone_placement(
    image: &RgbaImage,
    sidebar_x: Option<u32>,
    zone: BodyZone,
) -> Option<PixelRect> {
    let mask = detect_body_silhouette(image, sidebar_x)?;
    suggest_mask_zone_placement(&mask, zone)
}

/// Suggests placement for the requested [`BodyZone`] using an existing silhouette mask.
/// A cropped view may not show the requested zone. This does not re-segment the screenshot.
pub fn suggest_mask_zone_placement(mask: &Mask, zone: BodyZone) -> Option<PixelRect> {
    let viewport = mask.bounds;
    let [mw, mh] = mask.size;
    if mw == 0 || mh == 0 || viewport.area() == 0 {
        return None;
    }
    let (mw, mh) = (mw as usize, mh as usize);
    let mut rows = Vec::with_capacity(if zone == BodyZone::FullBody { 0 } else { mh });
    let mut outline = BodySpan::default();
    let (mut top, mut bottom) = (mh, 0);
    for (y, row) in mask.marked.chunks_exact(mw).take(mh).enumerate() {
        let span = BodySpan::from_row(row);
        if zone != BodyZone::FullBody {
            rows.push(span);
        }
        if span.width() != 0 {
            outline = outline.union(span);
            top = top.min(y);
            bottom = y + 1;
        }
    }
    if top == mh {
        return None;
    }

    let to_screen = |span: BodySpan, y0, y1: usize| {
        mask_cells_to_screen_rect(
            viewport,
            mask.size,
            [span.left, top + y0, span.right - 1, top + y1 - 1],
        )
    };
    let height = bottom - top;
    let full = to_screen(outline, 0, height);
    if zone == BodyZone::FullBody
        || full.height() < (viewport.height() / 5).max(48)
        || full.width() < 24
        || height < 20
    {
        return Some(full);
    }

    let rows = &rows[top..bottom];
    let bottom_cropped = bottom >= mh - (mh / 50).max(1);
    let close_up = top <= mh / 20 && bottom >= mh - mh / 20 && fills_cropped_view(rows, mw);
    let steady = (height / 100).max(3);
    let widths: Vec<usize> = (0..height)
        .map(|y| {
            // A three-row median ignores a single protruding or missing edge sample.
            let mut widths = [
                rows[y.saturating_sub(1)].width(),
                rows[y].width(),
                rows[(y + 1).min(height - 1)].width(),
            ];
            widths.sort_unstable();
            widths[1]
        })
        .collect();
    let stable_at = |y, min| widths[y..y + steady].iter().all(|&width| width >= min);
    let (head_end, shoulder_start) = if close_up {
        let shoulder = (height / 4..height * 3 / 4)
            .find(|&y| stable_at(y, mw / 2))
            .unwrap_or(height / 2);
        (None, shoulder)
    } else if let Some((head, shoulder)) = head_neck_landmarks(&widths, steady) {
        (Some(head), shoulder)
    } else {
        // A side profile or a head with an indistinct neck can still have a
        // visible expansion where the upper body begins.
        let upper = height / 5;
        let head_width = *widths[..upper].iter().max().unwrap();
        let shoulder = (upper..height / 2)
            .find(|&y| stable_at(y, head_width * 4 / 3))
            .unwrap_or(height * 3 / 10);
        ((top != 0).then_some(upper.min(shoulder)), shoulder)
    };
    let fit = |span: BodySpan, y0, y1| {
        if span.width() == 0 || y0 >= y1 {
            return None;
        }
        let rect = to_screen(span, y0, y1);
        (rect.width() >= 8 && rect.height() >= 8).then_some(rect)
    };
    if zone == BodyZone::Head {
        let end = head_end?;
        let head = rows[..end]
            .iter()
            .copied()
            .fold(BodySpan::default(), BodySpan::union);
        return fit(head, 0, end);
    }

    // Learn the core width below outstretched arms, rather than fitting to a
    // band that can run to both viewport edges. Do not confuse legs with arms:
    // the expansion and contraction must both happen in the upper body.
    let below_shoulder = height - shoulder_start;
    let upper_body_end = shoulder_start + below_shoulder / 2;
    let upper_body = &widths[shoulder_start..upper_body_end];
    let arm_end = if !close_up {
        let peak = *upper_body.iter().max()?;
        let head_width = *widths[..head_end.unwrap_or(shoulder_start)].iter().max()?;
        if peak * 5 >= head_width * 11 {
            let peak_y = shoulder_start + upper_body.iter().position(|&width| width == peak)?;
            (peak_y + 1..(upper_body_end + steady).min(height - steady)).find(|&y| {
                widths[y..y + steady]
                    .iter()
                    .all(|&width| width * 8 < peak * 5)
            })
        } else {
            None
        }
    } else {
        None
    };
    let core_start = arm_end.unwrap_or(shoulder_start + below_shoulder / 10);
    let torso_limit = shoulder_start
        + if bottom_cropped {
            below_shoulder * 9 / 10
        } else {
            below_shoulder * 2 / 3
        };
    if core_start >= torso_limit {
        return None;
    }
    let axis_sample = (torso_limit - core_start) / 3;
    let mut centers = [
        rows[core_start].center(),
        rows[core_start + axis_sample / 2].center(),
        rows[core_start + axis_sample].center(),
    ];
    centers.sort_unstable();
    let axis = centers[1];
    let mut core_rows = Vec::new();
    let mut core_bottom = core_start;
    for y in core_start..torso_limit {
        let offset = (top + y) * mw;
        if let Some(segment) = central_foreground_segment(&mask.marked[offset..offset + mw], axis) {
            core_rows.push(segment);
            core_bottom = y + 1;
        } else if !core_rows.is_empty() && y - core_bottom + 1 >= steady {
            break; // The central gap between the legs is not part of the torso.
        }
    }
    if core_rows.len() < steady {
        return None;
    }
    let mid = core_rows.len() / 2;
    let core = BodySpan {
        left: core_rows
            .select_nth_unstable_by_key(mid, |row| row.left)
            .1
            .left,
        right: core_rows
            .select_nth_unstable_by_key(mid, |row| row.right)
            .1
            .right,
    };

    if zone == BodyZone::Shoulder {
        // Use the visible right deltoid: start outside the center chest and
        // cap the outer edge close to the torso, even if a wrist is visible.
        let left = core.center() + core.width() / 6;
        let shoulder_end =
            (shoulder_start + (core.width() * 3 / 5).max(height / 12)).min(core_bottom);
        let upper = &rows[shoulder_start..shoulder_end];
        let first = upper
            .iter()
            .position(|row| row.right >= left + (core.width() / 6).max(3))?;
        let right =
            (core.right + core.width() / 5).min(upper[first..].iter().map(|row| row.right).max()?);
        return fit(
            BodySpan { left, right },
            shoulder_start + first,
            shoulder_end,
        );
    }

    let torso_start = arm_end.map_or(shoulder_start, |end| {
        shoulder_start + (end - shoulder_start) / 2
    });
    let inset = core.width() / if close_up { 5 } else { 10 };
    fit(
        BodySpan {
            left: core.left + inset,
            right: core.right - inset,
        },
        torso_start,
        core_bottom,
    )
}

fn head_neck_landmarks(widths: &[usize], steady: usize) -> Option<(usize, usize)> {
    let mut head_width = 0;
    for start in steady * 2..widths.len() * 2 / 3 {
        head_width = head_width.max(widths[start - steady]);
        if head_width < 8
            || widths[start..start + steady]
                .iter()
                .any(|&w| w * 5 > head_width * 4)
        {
            continue;
        }
        let mut neck_width = widths[start];
        let shoulder = (start + 1..=widths.len() - steady).find(|&y| {
            neck_width = neck_width.min(widths[y]);
            widths[y..y + steady]
                .iter()
                .all(|&w| w * 4 >= neck_width * 5)
        })?;
        // A step from jaw to neck gives a distinct chin row. For a gradual
        // contour, keep the full jaw through the trough of the neck.
        let step = widths[start - 1].saturating_sub(widths[start]);
        let head_end = if step * 2 >= head_width - neck_width {
            start
        } else {
            shoulder
        };
        return Some((head_end, shoulder));
    }
    None
}

fn central_foreground_segment(row: &[bool], axis: usize) -> Option<BodySpan> {
    let seed = if row[axis] {
        axis
    } else if axis > 0 && row[axis - 1] {
        axis - 1
    } else if axis + 1 < row.len() && row[axis + 1] {
        axis + 1
    } else {
        return None;
    };
    let left = row[..seed].iter().rposition(|&b| !b).map_or(0, |x| x + 1);
    let right = row[seed + 1..]
        .iter()
        .position(|&b| !b)
        .map_or(row.len(), |x| seed + 1 + x);
    Some(BodySpan { left, right })
}

/// Post-paint CV verification report comparing expected target artwork against a live
/// capture, yielding a binary missed-pixel mask and an `RgbaImage` ready for touch-up planning.
#[derive(Clone, Debug)]
pub struct MissedPixels {
    pub missed_mask: Mask,
    pub touchup_target: RgbaImage,
    pub target_pixels: usize,
    pub matched_pixels: usize,
    pub missed_pixels: usize,
    pub coverage: f32,
}

/// Compares `target` against `after_capture` (optionally clipped to `mask`) using
/// default channel tolerance (`CHANGE_THRESHOLD`), returning missed pixels for touch-up.
pub fn find_missed_pixels(
    target: &RgbaImage,
    after_capture: &RgbaImage,
    mask: Option<&Mask>,
) -> MissedPixels {
    find_missed_pixels_with_tolerance(target, after_capture, mask, CHANGE_THRESHOLD)
}

/// Same as `find_missed_pixels`, with an explicit per-channel RGB tolerance.
pub fn find_missed_pixels_with_tolerance(
    target: &RgbaImage,
    after_capture: &RgbaImage,
    mask: Option<&Mask>,
    tolerance: u8,
) -> MissedPixels {
    let (tw, th) = target.dimensions();
    let (aw, ah) = after_capture.dimensions();
    let bounds = PixelRect::new(0, 0, tw, th);
    let mut touchup_target = RgbaImage::new(tw, th);
    if tw == 0 || th == 0 || aw == 0 || ah == 0 {
        return MissedPixels {
            missed_mask: Mask {
                bounds,
                size: [tw, th],
                marked: vec![false; (tw as usize) * (th as usize)],
            },
            touchup_target,
            target_pixels: 0,
            matched_pixels: 0,
            missed_pixels: 0,
            coverage: 0.0,
        };
    }

    let after_bounds = PixelRect::new(0, 0, aw, ah);
    let same_size = (tw, th) == (aw, ah);
    let mut marked = vec![false; (tw as usize) * (th as usize)];
    let mut target_pixels = 0_usize;
    let mut matched_pixels = 0_usize;
    let mut missed_pixels = 0_usize;

    for y in 0..th {
        let v = (y as f32 + 0.5) / th as f32;
        for x in 0..tw {
            let want = target.get_pixel(x, y).0;
            if want[3] < 128 {
                continue;
            }
            if let Some(m) = mask {
                let u = (x as f32 + 0.5) / tw as f32;
                if !m.at_normalized(u, v) {
                    continue;
                }
            }
            target_pixels += 1;
            let got = if same_size {
                after_capture.get_pixel(x, y).0
            } else {
                at_fraction(after_capture, after_bounds, [x, y], [tw, th])
            };
            if got[3] < 128 || rgb_delta(rgb(want), rgb(got)) > tolerance {
                missed_pixels += 1;
                marked[(y * tw + x) as usize] = true;
                touchup_target.put_pixel(x, y, Rgba(want));
            } else {
                matched_pixels += 1;
            }
        }
    }

    let coverage = if target_pixels == 0 {
        0.0
    } else {
        matched_pixels as f32 / target_pixels as f32
    };
    MissedPixels {
        missed_mask: Mask {
            bounds,
            size: [tw, th],
            marked,
        },
        touchup_target,
        target_pixels,
        matched_pixels,
        missed_pixels,
        coverage,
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

    fn fill_circle(image: &mut RgbaImage, cx: i32, cy: i32, r: i32, color: [u8; 4]) {
        for y in (cy - r).max(0)..=(cy + r).min(image.height() as i32 - 1) {
            for x in (cx - r).max(0)..=(cx + r).min(image.width() as i32 - 1) {
                let dx = x - cx;
                let dy = y - cy;
                if dx * dx + dy * dy <= r * r {
                    image.put_pixel(x as u32, y as u32, Rgba(color));
                }
            }
        }
    }

    #[test]
    fn detect_grid_handles_circular_swatches_and_partial_rows() {
        let mut image = RgbaImage::from_pixel(240, 180, Rgba([32, 32, 36, 255]));
        // 3 rows x 4 cols with only 2 swatches in the bottom row (10 circular swatches total).
        for (i, &[r, g, b]) in COLORS.iter().cycle().take(10).enumerate() {
            let cx = 40 + (i % 4) as i32 * 36;
            let cy = 40 + (i / 4) as i32 * 36;
            fill_circle(&mut image, cx, cy, 11, [r, g, b, 255]);
        }
        let detection = detect_grid(&image).expect("circular partial grid should be detected");
        assert_eq!(detection.grid.calibration.rows, 3);
        assert_eq!(detection.grid.calibration.columns, 4);
        assert_eq!(detection.grid.available_colors().len(), 10);
        assert!(detection.grid.swatches[10].color.is_none());
        assert!(detection.grid.swatches[11].color.is_none());
    }

    #[test]
    fn status_bars_are_not_a_tattoo_chair() {
        let mut frame = RgbaImage::from_pixel(800, 450, Rgba([42, 42, 42, 255]));
        let bars = [
            [144, 180, 62, 255],
            [65, 155, 194, 255],
            [214, 125, 45, 255],
        ];
        for (i, color) in bars.into_iter().enumerate() {
            let top = 353 + i as u32 * 24;
            fill(&mut frame, PixelRect::new(666, top, 764, top + 16), color);
        }
        assert!(detect_grid(&frame).is_some());
        assert!(detect_editor_layout(&frame).is_none());
    }

    #[test]
    fn detect_rust_palette_and_brush_slider_on_4k_sidebar_layout() {
        let (w, h) = (3840, 2160);
        let mut image = RgbaImage::from_pixel(w, h, Rgba([59, 56, 49, 255]));
        // Right sidebar panel background.
        fill(&mut image, PixelRect::new(2900, 0, w, h), [42, 41, 39, 255]);
        // 5 circular tool icons near top of sidebar.
        for i in 0..5 {
            fill_circle(&mut image, 3000 + i * 160, 160, 42, [190, 190, 185, 255]);
        }
        // РАЗМЕР (Brush size) green slider track at y=340..360, x=2980..3740 (fill 40% to 3284).
        fill(
            &mut image,
            PixelRect::new(2980, 340, 3740, 360),
            [28, 28, 26, 255],
        );
        fill(
            &mut image,
            PixelRect::new(2980, 340, 3284, 360),
            [115, 148, 56, 255],
        );
        // ИНТЕРВАЛ slider below at y=440..460.
        fill(
            &mut image,
            PixelRect::new(2980, 440, 3740, 460),
            [28, 28, 26, 255],
        );
        fill(
            &mut image,
            PixelRect::new(2980, 440, 3500, 460),
            [115, 148, 56, 255],
        );
        // 4x8 = 32 tight small swatches (14x14 px each — previously dropped at 4K!).
        let mut expected_colors = Vec::new();
        for r in 0..8_u32 {
            for c in 0..4_u32 {
                let idx = (r * 4 + c) as usize;
                let base = COLORS[idx % COLORS.len()];
                let color = [
                    base[0].saturating_sub((r as u8) * 6),
                    base[1].saturating_add((c as u8) * 5),
                    base[2],
                ];
                expected_colors.push(color);
                let x = 3100 + c * 22;
                let y = 700 + r * 22;
                fill(
                    &mut image,
                    PixelRect::new(x, y, x + 14, y + 14),
                    [color[0], color[1], color[2], 255],
                );
            }
        }

        let slider = detect_brush_slider(&image).expect("should detect top RAZMER slider");
        assert!(slider.bounds.top >= 338 && slider.bounds.bottom <= 362);
        assert!(slider.bounds.left >= 2978 && slider.bounds.right >= 3735);
        assert!((slider.current_ratio - 0.4).abs() < 0.05);
        let mid_pt = slider.point_for_ratio(0.5);
        assert!((mid_pt.y - 350.0).abs() < 2.0);
        assert!((mid_pt.x - 3360.0).abs() < 12.0);

        let palette = detect_rust_palette(&image).expect("should detect 4x8 Rust palette at 4K");
        assert_eq!(palette.detection.grid.calibration.rows, 8);
        assert_eq!(palette.detection.grid.calibration.columns, 4);
        assert_eq!(palette.swatches.len(), 32);
        let ext = palette.to_external_swatches([100, 50]);
        assert_eq!(ext.len(), 32);
        assert_eq!(ext[0].color, expected_colors[0]);
        assert!(ext[0].point[0] > 3190 && ext[0].point[1] > 745);
    }

    #[test]
    fn extract_body_mask_separates_character_and_preserves_dark_interior_ink() {
        let mut image = RgbaImage::from_fn(120, 120, |_, y| {
            // Subtle vertical gradient around #3B3831 studio backdrop.
            let delta = (y as i16 / 15) as u8;
            Rgba([55 + delta, 52 + delta, 46 + delta, 255])
        });
        // Character silhouette centered at (60, 60) with skin tone and an enclosed dark tattoo
        // matching the studio backdrop color.
        fill(
            &mut image,
            PixelRect::new(40, 20, 80, 100),
            [205, 165, 138, 255],
        );
        fill(
            &mut image,
            PixelRect::new(52, 45, 68, 70),
            [59, 56, 49, 255],
        );
        // Tiny 2x2 noise speck in the backdrop.
        fill(
            &mut image,
            PixelRect::new(10, 10, 12, 12),
            [200, 200, 200, 255],
        );

        let mask = extract_body_mask(&image, PixelRect::new(0, 0, 120, 120));
        assert!(!mask.at_screen([5, 5]));
        assert!(!mask.at_screen([11, 11]));
        assert!(mask.at_screen([45, 30]));
        // Enclosed dark interior tattoo must stay paintable.
        assert!(mask.at_screen([60, 55]));
    }

    #[test]
    fn interior_camera_cut_preserves_enclosed_ink_but_not_open_background() {
        let dark = [42, 42, 42, 255];
        let mut frame = RgbaImage::from_pixel(120, 120, Rgba(dark));
        fill(
            &mut frame,
            PixelRect::new(30, 12, 90, 110),
            [150, 100, 84, 255],
        );
        fill(&mut frame, PixelRect::new(50, 37, 70, 52), dark);
        fill(&mut frame, PixelRect::new(74, 12, 80, 52), dark);
        let bounds = PixelRect::new(0, 40, 120, 90);
        let mask = extract_body_band(&frame, bounds, 10);
        assert!(mask.at_screen([55, 40]));
        assert!(!mask.at_screen([76, 40]));
        assert!(!mask.at_screen([45, 39]));
        assert!(!mask.at_screen([45, 90]));
        assert_eq!(mask.marked.len(), 120 * 50);
    }

    #[test]
    fn empty_reference_or_capture_never_reports_success() {
        let blank = RgbaImage::new(4, 4);
        let ink = RgbaImage::from_pixel(4, 4, Rgba([1, 2, 3, 255]));
        assert_eq!(find_missed_pixels(&blank, &ink, None).coverage, 0.0);
        assert_eq!(
            find_missed_pixels(&ink, &RgbaImage::default(), None).coverage,
            0.0
        );
    }

    #[test]
    fn find_missed_pixels_detects_gaps_respects_mask_and_builds_touchup_target() {
        let mut target = RgbaImage::new(4, 4);
        for y in 0..4 {
            for x in 0..4 {
                target.put_pixel(x, y, Rgba([200, 40, 40, 255]));
            }
        }
        // Only paint rows 0..2 in `after`, leaving rows 2..4 unpainted (#3B3831).
        let mut after = RgbaImage::from_pixel(8, 8, Rgba([59, 56, 49, 255]));
        fill(&mut after, PixelRect::new(0, 0, 8, 4), [202, 41, 39, 255]);

        // Mask excludes column 3.
        let mut marked = vec![true; 16];
        for y in 0..4 {
            marked[y * 4 + 3] = false;
        }
        let mask = Mask {
            bounds: PixelRect::new(0, 0, 4, 4),
            size: [4, 4],
            marked,
        };

        let report = find_missed_pixels(&target, &after, Some(&mask));
        assert_eq!(report.target_pixels, 12);
        assert_eq!(report.matched_pixels, 6);
        assert_eq!(report.missed_pixels, 6);
        assert!((report.coverage - 0.5).abs() < 1e-5);
        assert_eq!(report.touchup_target.get_pixel(0, 0)[3], 0);
        assert_eq!(
            *report.touchup_target.get_pixel(0, 2),
            Rgba([200, 40, 40, 255])
        );
        assert_eq!(report.touchup_target.get_pixel(3, 2)[3], 0);
    }

    #[test]
    fn detect_brush_slider_ignores_header_icon_and_picks_razmer_stack() {
        let (w, h) = (1920, 1080);
        let mut image = RgbaImage::from_pixel(w, h, Rgba([59, 56, 49, 255]));
        // Right sidebar panel background.
        fill(&mut image, PixelRect::new(1380, 0, w, h), [42, 41, 39, 255]);
        // Small 37x24 green header icon in the КИСТЬ section at (1870, 161) — must be ignored.
        fill(
            &mut image,
            PixelRect::new(1870, 161, 1907, 185),
            [115, 148, 56, 255],
        );
        // Isolated wide green header highlight above the slider stack — must lose to the 3-slider stack.
        fill(
            &mut image,
            PixelRect::new(1500, 110, 1660, 126),
            [115, 148, 56, 255],
        );
        // 3 stacked horizontal sliders: РАЗМЕР (y=255..271), ИНТЕРВАЛ (y=310..326), ПРОЗРАЧНОСТЬ (y=365..381).
        for (y, fill_w) in [(255_u32, 90_u32), (310, 50), (365, 210)] {
            fill(
                &mut image,
                PixelRect::new(1640, y, 1850, y + 16),
                [71, 83, 53, 255],
            );
            fill(
                &mut image,
                PixelRect::new(1640, y, 1640 + fill_w, y + 16),
                [132, 164, 75, 255],
            );
        }
        // 4x8 palette grid below the sliders.
        for r in 0..8_u32 {
            for c in 0..4_u32 {
                let idx = (r * 4 + c) as usize;
                let color = COLORS[idx % COLORS.len()];
                let x = 1650 + c * 42;
                let y = 450 + r * 42;
                fill(
                    &mut image,
                    PixelRect::new(x, y, x + 28, y + 28),
                    [color[0], color[1], color[2], 255],
                );
            }
        }

        let slider = detect_brush_slider(&image).expect("should detect top RAZMER slider");
        assert!(
            slider.bounds.top >= 254 && slider.bounds.bottom <= 272,
            "expected RAZMER slider around y=255..271, got {:?}",
            slider.bounds
        );
        assert!(slider.bounds.left >= 1638 && slider.bounds.right >= 1848);
        assert!(slider.bounds.width() >= 200);
        assert!((slider.current_ratio - (90.0 / 210.0)).abs() < 0.05);
    }

    #[test]
    fn slider_separates_similarly_tinted_fields_across_brightness_and_scale() {
        for (width, height, field, brightness) in [(132, 20, 42, 1), (228, 36, 68, 2)] {
            let tint = |r: u8, g: u8, b: u8| [r * brightness, g * brightness, b * brightness, 255];
            let track = tint(69, 80, 52);
            let ink = tint(96, 120, 60);
            let input = tint(61, 71, 46);
            let left = 18;
            let right = left + width;
            for size in [0, 1, width * 95 / 100, width] {
                let mut image = RgbaImage::from_pixel(360, 180, Rgba([30, 30, 24, 255]));
                for (y, filled) in [(10, size), (64, 0), (118, width)] {
                    fill(
                        &mut image,
                        PixelRect::new(left, y, right, y + height),
                        track,
                    );
                    fill(
                        &mut image,
                        PixelRect::new(left, y, left + filled, y + height),
                        ink,
                    );
                    fill(
                        &mut image,
                        PixelRect::new(right, y, right + field, y + height),
                        input,
                    );
                    // Labels cross the fill and empty surfaces. Leave the maximum
                    // field blank so its digits cannot be used to find the seam.
                    let line =
                        |x| PixelRect::new(x, y + height / 5, x + 5, y + height - height / 5);
                    fill(&mut image, line(left + width / 2), [240; 4]);
                    if filled != width {
                        fill(&mut image, line(right + field / 3), ink);
                    }
                }
                let slider = detect_brush_slider_above(&image, Some(180)).unwrap();
                assert_eq!(slider.bounds, PixelRect::new(left, 10, right, 10 + height));
                assert_eq!(slider.fill_bounds.right, left + size);
                assert_eq!(slider.track_end.x, (right - 1) as f32);
                assert_eq!(slider.current_ratio, size as f32 / width as f32);
            }
        }
    }

    #[test]
    fn scaled_size_track_stops_before_the_field_even_with_a_dark_first_column() {
        for (w, h, width, height) in [(1366, 768, 134, 22), (3840, 2160, 376, 60)] {
            let mut image = RgbaImage::from_pixel(w, h, Rgba([23, 23, 16, 255]));
            let right = w - width / 2;
            let left = right - width;
            for (i, ratio) in [1, 95, 100].into_iter().enumerate() {
                let top = h / 4 + i as u32 * (height + 14);
                let band = |x, end| PixelRect::new(x, top, end, top + height);
                fill(&mut image, band(left, right), [75, 89, 58, 255]);
                fill(
                    &mut image,
                    band(left, left + width * ratio / 100),
                    [120, 151, 68, 255],
                );
                fill(
                    &mut image,
                    band(right, right + width / 3),
                    [69, 79, 51, 255],
                );
                fill(&mut image, band(left, left + 1), [63, 76, 49, 255]);
            }
            let slider = detect_brush_slider_above(&image, Some(h / 2)).unwrap();
            assert_eq!(slider.bounds.top, h / 4);
            assert_eq!(slider.track_end.x, (right - 1) as f32);
        }
    }

    #[test]
    fn narrow_plain_track_keeps_an_olive_tail_as_wide_as_a_value_field() {
        let mut image = RgbaImage::from_pixel(124, 48, Rgba([20, 20, 20, 255]));
        let track = PixelRect::new(9, 14, 109, 26);
        fill(&mut image, track, [120, 140, 91, 255]);
        fill(
            &mut image,
            PixelRect::new(9, 14, 85, 26),
            [180, 220, 110, 255],
        );
        fill(
            &mut image,
            PixelRect::new(99, 17, 103, 23),
            [180, 220, 110, 255],
        );
        let slider = detect_brush_slider_above(&image, Some(48)).unwrap();
        assert_eq!(slider.bounds, track);
        assert_eq!(slider.current_ratio, 0.76);
    }

    #[test]
    fn detect_brush_slider_measures_only_the_track_at_minimum_and_maximum() {
        let left = 208;
        let right = left + 188;
        for size_fill in [0, 152, right - left] {
            let mut image = RgbaImage::from_pixel(480, 240, Rgba([21, 21, 12, 255]));
            for (top, fill_width) in [(51, size_fill), (93, 0), (135, right - left)] {
                fill(
                    &mut image,
                    PixelRect::new(left, top, right, top + 30),
                    [71, 83, 53, 255],
                );
                fill(
                    &mut image,
                    PixelRect::new(left, top, left + fill_width, top + 30),
                    [132, 164, 75, 255],
                );
                fill(
                    &mut image,
                    PixelRect::new(right, top, right + 60, top + 30),
                    [62, 74, 48, 255],
                );
                fill(
                    &mut image,
                    PixelRect::new(right + 1, top + 5, right + 6, top + 25),
                    [188, 224, 126, 255],
                );
            }

            let slider =
                detect_brush_slider_above(&image, Some(185)).expect("Size track even with no fill");
            assert_eq!(slider.bounds, PixelRect::new(left, 51, right, 81));
            assert_eq!(slider.fill_bounds.right, left + size_fill);
            assert_eq!(slider.point_for_ratio(0.0), Point::new(209.0, 66.0));
            assert_eq!(slider.point_for_ratio(1.0), Point::new(395.0, 66.0));
            assert!((slider.current_ratio - size_fill as f32 / 188.0).abs() < 0.01);
        }
    }

    #[test]
    fn suggest_body_placement_targets_torso_and_falls_back_when_small() {
        // Synthetic 800x600 studio shot on #3B3831 backdrop with right sidebar starting at x=580.
        let mut image = RgbaImage::from_pixel(800, 600, Rgba([59, 56, 49, 255]));
        fill(
            &mut image,
            PixelRect::new(580, 0, 800, 600),
            [42, 41, 39, 255],
        );
        // Head (y=60..145), neck (y=145..170), torso/chest (y=170..390), legs (y=390..540).
        fill(
            &mut image,
            PixelRect::new(260, 60, 320, 145),
            [205, 165, 138, 255],
        );
        fill(
            &mut image,
            PixelRect::new(275, 145, 305, 170),
            [195, 155, 128, 255],
        );
        fill(
            &mut image,
            PixelRect::new(210, 170, 370, 390),
            [205, 165, 138, 255],
        );
        fill(
            &mut image,
            PixelRect::new(225, 390, 275, 540),
            [185, 145, 120, 255],
        );
        fill(
            &mut image,
            PixelRect::new(305, 390, 355, 540),
            [185, 145, 120, 255],
        );

        let placement =
            suggest_body_placement(&image, Some(580)).expect("should suggest torso placement");
        // Must skip the head/neck and stay above the legs, centered on the chest.
        assert!(
            placement.top >= 155,
            "placement top {} should skip head/face",
            placement.top
        );
        assert!(
            placement.bottom <= 395,
            "placement bottom {} should stay above legs",
            placement.bottom
        );
        assert!(
            placement.left >= 210 && placement.right <= 370,
            "placement x range {:?} should stay within torso",
            (placement.left, placement.right)
        );
        let center = placement.center();
        assert!((center.x - 290.0).abs() < 10.0);
        assert!(center.y >= 200.0 && center.y <= 340.0);

        // Small foreground region should fall back to its tight bounding box.
        let mut small = RgbaImage::from_pixel(400, 300, Rgba([59, 56, 49, 255]));
        fill(
            &mut small,
            PixelRect::new(100, 100, 136, 136),
            [205, 165, 138, 255],
        );
        let fallback = suggest_body_placement(&small, None).expect("small silhouette fallback");
        assert_eq!(fallback, PixelRect::new(100, 100, 136, 136));

        // Flat backdrop with no character returns None.
        let empty = RgbaImage::from_pixel(400, 300, Rgba([59, 56, 49, 255]));
        assert!(suggest_body_placement(&empty, None).is_none());

        // FullBody spans from head down through legs, Head stays at top, Shoulder stays right of center.
        let full = suggest_zone_placement(&image, Some(580), BodyZone::FullBody)
            .expect("should suggest full-body placement");
        assert!(full.top <= 75 && full.bottom >= 530);
        assert!(full.height() > placement.height());
        let head = suggest_zone_placement(&image, Some(580), BodyZone::Head)
            .expect("should suggest head placement");
        assert!(head.bottom <= 190);
        let shoulder = suggest_zone_placement(&image, Some(580), BodyZone::Shoulder)
            .expect("should suggest shoulder placement");
        assert!(shoulder.left >= 270);
    }

    #[test]
    fn body_silhouette_detects_dark_camo_without_filling_limb_gaps() {
        let backdrop = |x: u32, y: u32| {
            let d = (x / 70 + y / 12) as u8;
            Rgba([48 + d, 45 + d, 41 + d, 255])
        };
        let mut image = RgbaImage::from_fn(300, 240, |x, y| {
            let in_rect = |left: u32, top: u32, right, bottom| {
                (left..right).contains(&x) && (top..bottom).contains(&y)
            };
            let body = in_rect(92, 29, 122, 59)
                || in_rect(100, 59, 114, 68)
                || in_rect(83, 68, 131, 146)
                || in_rect(61, 76, 83, 130)
                || in_rect(89, 146, 104, 214)
                || in_rect(112, 146, 127, 214);
            let arm_gap = in_rect(73, 89, 83, 118);
            let [r, g, b, a] = backdrop(x, y).0;
            if body && !arm_gap {
                if (x / 7 + y / 13) % 2 == 0 {
                    Rgba([r + 9, g + 4, b + 5, a])
                } else {
                    Rgba([r - 5, g + 8, b - 6, a])
                }
            } else {
                Rgba([r, g, b, a])
            }
        });
        fill(
            &mut image,
            PixelRect::new(5, 24, 37, 159),
            [45, 114, 204, 255],
        );
        fill(
            &mut image,
            PixelRect::new(223, 8, 298, 225),
            [235, 190, 160, 255],
        );

        let mask = detect_body_silhouette(&image, Some(212)).expect("dark camo silhouette");
        assert!(mask.at_screen([100, 40]));
        assert!(mask.at_screen([104, 104]));
        assert!(mask.at_screen([64, 112]));
        assert!(mask.at_screen([120, 194]));
        assert!(!mask.at_screen([78, 105])); // enclosed arm gap
        assert!(!mask.at_screen([108, 194])); // open leg gap
        assert!(!mask.at_screen([20, 85]));
        assert!(!mask.at_screen([250, 85]));
        let full = suggest_mask_zone_placement(&mask, BodyZone::FullBody);
        assert_eq!(full, Some(PixelRect::new(61, 29, 131, 214)));
        assert_eq!(
            suggest_zone_placement(&image, Some(212), BodyZone::FullBody),
            full
        );
    }

    #[test]
    fn body_silhouette_keeps_clipped_t_pose_arms_and_excludes_sidebar() {
        let backdrop = Rgba([51, 47, 44, 255]);
        let mut image = RgbaImage::from_pixel(380, 240, backdrop);
        let panel = PixelRect::new(300, 0, 380, 240);
        fill(&mut image, panel, [26, 30, 25, 255]);
        fill(
            &mut image,
            PixelRect::new(17, 7, 37, 24),
            [111, 143, 59, 255],
        );
        assert!(detect_body_silhouette(&image, Some(312)).is_none());
        // A wide UI strip is not a silhouette on its own.
        fill(
            &mut image,
            PixelRect::new(0, 117, 300, 133),
            [95, 131, 57, 255],
        );
        assert!(detect_body_silhouette(&image, Some(312)).is_none());
        // Painted arms cover both of the usual backdrop probe bands.
        fill(
            &mut image,
            PixelRect::new(0, 117, 300, 133),
            [73, 90, 67, 255],
        );
        fill(
            &mut image,
            PixelRect::new(126, 44, 174, 87),
            [64, 69, 60, 255],
        );
        fill(
            &mut image,
            PixelRect::new(137, 87, 163, 106),
            [62, 70, 61, 255],
        );
        fill(
            &mut image,
            PixelRect::new(118, 106, 182, 240),
            [52, 48, 52, 255],
        );
        let mask = detect_body_silhouette(&image, Some(312)).expect("clipped T-pose");
        for pt in [[151, 60], [152, 165], [0, 126], [299, 126], [151, 239]] {
            assert!(mask.at_screen(pt), "body pixel {pt:?} was lost");
        }
        for pt in [[30, 15], [25, 144], [270, 105], [300, 126], [311, 180]] {
            assert!(
                !mask.at_screen(pt),
                "UI or backdrop pixel {pt:?} was included"
            );
        }
        assert_eq!(
            suggest_mask_zone_placement(&mask, BodyZone::FullBody),
            Some(PixelRect::new(0, 44, 300, 240))
        );
        let head = suggest_mask_zone_placement(&mask, BodyZone::Head).expect("visible head");
        assert!(
            head.top <= 49 && (87..=95).contains(&head.bottom),
            "{head:?}"
        );
        assert!(head.left >= 120 && head.right <= 180, "{head:?}");
        let torso = suggest_mask_zone_placement(&mask, BodyZone::Torso).expect("visible torso");
        assert!(
            (106..=143).contains(&torso.top) && torso.bottom >= 210,
            "{torso:?}"
        );
        assert!(torso.left >= 118 && torso.right <= 182, "{torso:?}");
        let shoulder = suggest_mask_zone_placement(&mask, BodyZone::Shoulder).expect("deltoid");
        assert!(
            shoulder.left > 150 && (182..=210).contains(&shoulder.right),
            "{shoulder:?}"
        );
        assert!(
            shoulder.top >= 106 && shoulder.bottom <= 165,
            "{shoulder:?}"
        );

        // The visible torso and arms touch the recorder's frame. It must not
        // join those parts into a full-window component, or become paintable.
        for (x, y, pixel) in image.enumerate_pixels_mut() {
            if !(3..377).contains(&x) || !(3..237).contains(&y) {
                *pixel = Rgba([252, 205, 24, 255]);
            }
        }
        let recorded = detect_body_silhouette(&image, Some(312)).expect("recorded T-pose");
        for point in [[151, 60], [3, 125], [299, 125], [150, 236]] {
            assert!(recorded.at_screen(point), "lost body at {point:?}");
        }
        for point in [[2, 125], [150, 237], [151, 1], [302, 126], [30, 45]] {
            assert!(!recorded.at_screen(point), "included frame at {point:?}");
        }
    }

    #[test]
    fn full_body_clips_to_exact_screen_cells_after_rescaling() {
        let mask = Mask {
            bounds: PixelRect::new(15, 20, 215, 120),
            size: [100, 50],
            marked: (0..5000).map(|i| i % 100 == 53 && i / 100 == 26).collect(),
        };
        assert_eq!(
            suggest_mask_zone_placement(&mask, BodyZone::FullBody),
            Some(PixelRect::new(121, 72, 123, 74))
        );
        assert!(mask.at_screen([121, 72]) && mask.at_screen([122, 73]));
        assert!(!mask.at_screen([120, 72]) && !mask.at_screen([123, 72]));
    }

    #[test]
    fn full_body_keeps_separate_arms_and_hands_but_not_gaps_or_nearby_ui() {
        let mut image = RgbaImage::from_pixel(360, 240, Rgba([54, 51, 47, 255]));
        let skin = [185, 140, 110, 255];
        fill(&mut image, PixelRect::new(137, 20, 163, 60), skin);
        fill(&mut image, PixelRect::new(122, 60, 178, 139), skin);
        fill(&mut image, PixelRect::new(128, 139, 145, 220), skin);
        fill(&mut image, PixelRect::new(155, 139, 172, 220), skin);
        // One outstretched arm, one hanging down, with separate hands.
        fill(&mut image, PixelRect::new(67, 65, 118, 79), skin);
        fill(&mut image, PixelRect::new(47, 66, 63, 81), skin);
        fill(&mut image, PixelRect::new(181, 65, 196, 128), skin);
        fill(&mut image, PixelRect::new(182, 133, 198, 152), skin);
        // A bright widget by the wrist, a distant skin-colored tile and HUD.
        fill(&mut image, PixelRect::new(94, 98, 119, 119), skin);
        fill(
            &mut image,
            PixelRect::new(199, 98, 220, 121),
            [55, 121, 201, 255],
        );
        fill(&mut image, PixelRect::new(232, 68, 254, 86), skin);
        fill(&mut image, PixelRect::new(110, 190, 125, 210), skin);
        fill(&mut image, PixelRect::new(300, 0, 360, 240), skin);

        let mask = detect_body_silhouette(&image, Some(300)).expect("visible subject");
        for point in [[47, 72], [70, 72], [190, 98], [197, 151]] {
            assert!(mask.at_screen(point), "missing limb at {point:?}");
        }
        for point in [
            [65, 70],
            [120, 70],
            [190, 130],
            [205, 105],
            [245, 70],
            [115, 200],
            [315, 80],
            [110, 108],
        ] {
            assert!(!mask.at_screen(point), "gap or widget at {point:?}");
        }
        assert_eq!(
            suggest_mask_zone_placement(&mask, BodyZone::FullBody),
            Some(PixelRect::new(47, 20, 198, 220))
        );
    }

    #[test]
    fn full_body_recovers_slim_arms_crossing_both_gradient_probes() {
        let mut image = RgbaImage::from_fn(320, 240, |x, y| {
            let shade = (x / 80 + y / 16) as u8;
            Rgba([45 + shade, 43 + shade, 40 + shade, 255])
        });
        let skin = [185, 140, 110, 255];
        fill(&mut image, PixelRect::new(146, 20, 174, 60), skin);
        fill(&mut image, PixelRect::new(136, 60, 184, 137), skin);
        fill(&mut image, PixelRect::new(35, 68, 285, 82), skin);
        fill(&mut image, PixelRect::new(140, 137, 154, 220), skin);
        fill(&mut image, PixelRect::new(166, 137, 180, 220), skin);

        let mask = detect_body_silhouette(&image, Some(320)).expect("slim T-pose");
        assert!(mask.at_screen([35, 74]) && mask.at_screen([284, 74]));
        assert!(!mask.at_screen([34, 74]) && !mask.at_screen([285, 74]));
        assert_eq!(
            suggest_mask_zone_placement(&mask, BodyZone::FullBody),
            Some(PixelRect::new(35, 20, 285, 220))
        );
    }

    #[test]
    fn body_zones_follow_a_side_profile_with_a_forward_jaw() {
        let mut image = RgbaImage::from_pixel(320, 220, Rgba([53, 47, 43, 255]));
        let skin = [196, 152, 122, 255];
        // The chin projects to the right of the core and remains visible until y=81.
        fill(&mut image, PixelRect::new(129, 25, 173, 68), skin);
        fill(&mut image, PixelRect::new(137, 68, 173, 81), skin);
        fill(&mut image, PixelRect::new(134, 81, 159, 97), skin);
        fill(&mut image, PixelRect::new(115, 97, 169, 220), skin);
        fill(&mut image, PixelRect::new(103, 113, 115, 157), skin);
        let mask = detect_body_silhouette(&image, Some(250)).expect("side profile");
        let head = suggest_mask_zone_placement(&mask, BodyZone::Head).expect("visible profile");
        assert!(
            head.right >= 173 && (81..=98).contains(&head.bottom),
            "{head:?}"
        );
        let torso = suggest_mask_zone_placement(&mask, BodyZone::Torso).expect("visible torso");
        assert!(torso.top >= 97 && torso.bottom >= 195, "{torso:?}");
        assert!(torso.left >= 115 && torso.right <= 169, "{torso:?}");
        let shoulder = suggest_mask_zone_placement(&mask, BodyZone::Shoulder).expect("deltoid");
        assert!(
            shoulder.top >= 97 && shoulder.left > 142 && shoulder.right <= 169,
            "{shoulder:?}"
        );
    }

    #[test]
    fn body_silhouette_keeps_a_zoomed_back_without_absorbing_rectangular_ui() {
        let mut image = RgbaImage::from_pixel(380, 240, Rgba([53, 47, 43, 255]));
        let panel = PixelRect::new(300, 0, 380, 240);
        fill(&mut image, panel, [26, 30, 25, 255]);
        let skin = [196, 152, 122, 255];
        fill(&mut image, PixelRect::new(0, 126, 300, 240), skin);
        // A stepped UI rectangle with a centered heading is not a cropped body.
        fill(&mut image, PixelRect::new(107, 0, 193, 126), skin);
        assert!(detect_body_silhouette(&image, Some(314)).is_none());
        for y in 38..126 {
            let flare = (y - 38) * 107 / (126 - 38);
            fill(
                &mut image,
                PixelRect::new(107 - flare, y, 193 + flare, y + 1),
                skin,
            );
        }
        // Hair against the top of the frame and an interior tank top use different colors.
        fill(
            &mut image,
            PixelRect::new(107, 0, 193, 18),
            [23, 21, 21, 255],
        );
        fill(
            &mut image,
            PixelRect::new(124, 180, 176, 240),
            [37, 34, 36, 255],
        );
        fill(
            &mut image,
            PixelRect::new(5, 6, 40, 23),
            [115, 145, 66, 255],
        );
        let mask = detect_body_silhouette(&image, Some(314)).expect("cropped neck and back");
        for point in [[150, 0], [120, 55], [0, 160], [299, 160], [150, 239]] {
            assert!(mask.at_screen(point), "missed back pixel {point:?}");
        }
        for point in [[25, 15], [20, 75], [281, 52], [300, 160], [313, 210]] {
            assert!(
                !mask.at_screen(point),
                "included backdrop or UI pixel {point:?}"
            );
        }
        assert_eq!(
            suggest_mask_zone_placement(&mask, BodyZone::FullBody),
            Some(PixelRect::new(0, 0, 300, 240))
        );
        assert!(suggest_mask_zone_placement(&mask, BodyZone::Head).is_none());
        let torso = suggest_mask_zone_placement(&mask, BodyZone::Torso).expect("visible back");
        assert!(torso.top > 55 && torso.bottom >= 200, "{torso:?}");
        assert!(
            torso.left > 0 && torso.right < 300 && torso.width() >= 100,
            "{torso:?}"
        );
    }

    #[test]
    fn panned_waist_requires_two_curved_edges_and_excludes_the_toolbar() {
        let bg = [57, 52, 50, 255];
        let skin = [199, 144, 116, 255];
        let mut frame = RgbaImage::from_pixel(380, 240, Rgba(bg));
        fill(
            &mut frame,
            PixelRect::new(300, 0, 380, 240),
            [23, 24, 21, 255],
        );
        fill(&mut frame, PixelRect::new(66, 0, 234, 240), skin);
        assert!(detect_body_silhouette(&frame, Some(310)).is_none());
        for y in 0u32..240 {
            let left = 75 - y.abs_diff(130).pow(2) / 380;
            let color = if y < 86 { [32, 31, 33, 255] } else { skin };
            fill(&mut frame, PixelRect::new(0, y, 300, y + 1), bg);
            fill(
                &mut frame,
                PixelRect::new(left, y, 300 - left, y + 1),
                color,
            );
        }
        fill(
            &mut frame,
            PixelRect::new(19, 5, 120, 21),
            [120, 148, 57, 255],
        );
        let mask = detect_body_silhouette(&frame, Some(310)).expect("waist close-up");
        for point in [[95, 98], [200, 136], [66, 227]] {
            assert!(mask.at_screen(point), "missed {point:?}");
        }
        for point in [[80, 14], [62, 130], [235, 130], [306, 97]] {
            assert!(!mask.at_screen(point), "included {point:?}");
        }
    }

    #[test]
    fn body_silhouette_rejects_empty_studio_and_ui_distractors() {
        let mut image = RgbaImage::from_fn(320, 240, |x, y| {
            let d = (x / 24 + y / 16 + (x + y) % 2) as u8;
            Rgba([45 + d, 42 + d, 39 + d, 255])
        });
        assert!(detect_body_silhouette(&image, Some(225)).is_none());
        let vignette = RgbaImage::from_fn(320, 240, |x, y| {
            let distance = 2 * x.abs_diff(110).pow(2) + y.abs_diff(120).pow(2);
            let glow = 18_u32.saturating_sub(distance / 370) as u8;
            Rgba([48 + glow, 45 + glow, 41 + glow, 255])
        });
        assert!(detect_body_silhouette(&vignette, Some(225)).is_none());

        for i in 0..3 {
            let left = 5 + i * 19;
            fill(
                &mut image,
                PixelRect::new(left, 6, left + 16, 22),
                [63, 117, 204, 255],
            );
        }
        fill(
            &mut image,
            PixelRect::new(74, 64, 151, 164),
            [174, 178, 184, 255],
        );
        fill(
            &mut image,
            PixelRect::new(173, 100, 193, 124),
            [93, 162, 85, 255],
        );
        fill(
            &mut image,
            PixelRect::new(232, 15, 311, 221),
            [211, 165, 133, 255],
        );
        assert!(detect_body_silhouette(&image, Some(225)).is_none());
    }

    #[test]
    fn detect_hard_brush_requires_complete_spaced_row_above_slider() {
        let mut image = RgbaImage::from_pixel(800, 600, Rgba([50, 50, 50, 255]));
        for i in 0..7 {
            let left = 588 + i * 25;
            fill(
                &mut image,
                PixelRect::new(left, 137, left + 11, 148),
                [200, 200, 200, 255],
            );
        }
        assert_eq!(
            detect_hard_brush_tool(&image, 575, Some(174)),
            Some(PixelPoint::new(643, 142))
        );
        assert_eq!(detect_hard_brush_tool(&image, 575, None), None);

        fill(
            &mut image,
            PixelRect::new(663, 137, 674, 148),
            [50, 50, 50, 255],
        );
        assert_eq!(detect_hard_brush_tool(&image, 575, Some(174)), None);
        fill(
            &mut image,
            PixelRect::new(672, 137, 683, 148),
            [200, 200, 200, 255],
        );
        assert_eq!(detect_hard_brush_tool(&image, 575, Some(174)), None);
    }

    #[test]
    fn brush_row_ignores_nested_selection_and_rejects_an_empty_third_slot() {
        let background = [50, 50, 50, 255];
        let bright = [201, 201, 201, 255];
        for selected in [1, 2] {
            let mut image = RgbaImage::from_pixel(800, 600, Rgba(background));
            let x = 593 + 25 * selected;
            fill(&mut image, PixelRect::new(x - 10, 132, x + 11, 153), bright);
            fill(
                &mut image,
                PixelRect::new(x - 7, 135, x + 8, 150),
                background,
            );
            // A lone circle closer to the slider cannot identify a brush.
            fill_circle(&mut image, 665, 163, 5, bright);
            for slot in 0..7 {
                fill_circle(&mut image, 593 + 25 * slot, 142, 5, bright);
            }
            assert_eq!(
                detect_brush_row(&image, 575, Some(174)),
                Some((PixelPoint::new(643, 142), 25.0))
            );
            fill_circle(&mut image, 643, 142, 5, background);
            assert_eq!(detect_hard_brush_tool(&image, 575, Some(174)), None);
        }
    }

    #[test]
    fn detect_editor_layout_distinguishes_sign_editor_and_tattoo_chair() {
        let (w, h) = (1920, 1080);
        // 1. Synthetic 1920x1080 Rust Sign Editor with tightly packed 4x16 palette (0px gaps).
        let mut sign_img = RgbaImage::from_pixel(w, h, Rgba([59, 56, 49, 255]));
        // Top toolbar strip inside y < 14% (~151px).
        fill(
            &mut sign_img,
            PixelRect::new(0, 0, 1480, 96),
            [38, 37, 35, 255],
        );
        // Small top-bar UI buttons (must be ignored by sign_canvas detector).
        fill(
            &mut sign_img,
            PixelRect::new(320, 24, 480, 72),
            [175, 175, 175, 255],
        );
        // Primary central wooden sign canvas at (260, 220)..(1220, 860).
        fill(
            &mut sign_img,
            PixelRect::new(260, 220, 1220, 860),
            [168, 134, 92, 255],
        );
        // Small bottom-right favorite / mini-pad overlay (must be ignored by sign_canvas detector).
        fill(
            &mut sign_img,
            PixelRect::new(1240, 910, 1380, 1030),
            [195, 195, 190, 255],
        );

        // Right sidebar at x=1480..1920.
        fill(
            &mut sign_img,
            PixelRect::new(1480, 0, w, h),
            [42, 41, 39, 255],
        );
        // Sign Editor has 3 circular tool icons (no Bucket).
        for i in 0..3 {
            fill_circle(&mut sign_img, 1570 + i * 110, 88, 28, [190, 190, 185, 255]);
        }
        for slot in 0..7 {
            fill_circle(
                &mut sign_img,
                1570 + slot * 44,
                155,
                12,
                [200, 200, 200, 255],
            );
        }
        // Stacked green sliders above the palette (RAZMER at y=220..236).
        for (y, fw) in [(220_u32, 120_u32), (275, 80), (330, 240)] {
            fill(
                &mut sign_img,
                PixelRect::new(1560, y, 1840, y + 16),
                [24, 24, 22, 255],
            );
            fill(
                &mut sign_img,
                PixelRect::new(1560, y, 1560 + fw, y + 16),
                [115, 148, 56, 255],
            );
        }
        // Tightly packed edge-to-edge 4x16 = 64 swatches at x=1540..1860, y=440..888 (80x28 each).
        let mut expected_sign = Vec::with_capacity(64);
        let row0 = [
            [15, 15, 15],
            [128, 128, 128],
            [220, 125, 32],
            [242, 242, 242],
        ];
        for r in 0..16_u32 {
            for c in 0..4_u32 {
                let color = if r == 0 {
                    row0[c as usize]
                } else {
                    let base = COLORS[((r * 4 + c) as usize) % COLORS.len()];
                    [
                        base[0]
                            .saturating_sub(((r as u8) * 11) % 90)
                            .saturating_add(c as u8 * 7),
                        base[1]
                            .saturating_sub(((r as u8) * 7) % 80)
                            .saturating_add(r as u8 * 3),
                        base[2]
                            .saturating_sub(((c as u8) * 13) % 70)
                            .saturating_add(r as u8 * 5),
                    ]
                };
                expected_sign.push(color);
                let sx = 1540 + c * 80;
                let sy = 440 + r * 28;
                fill(
                    &mut sign_img,
                    PixelRect::new(sx, sy, sx + 80, sy + 28),
                    [color[0], color[1], color[2], 255],
                );
            }
        }

        let layout = detect_editor_layout(&sign_img).expect("Sign Editor layout should detect");
        assert_eq!(layout.editor_kind, EditorKind::SignEditor);
        assert_eq!(layout.palette.detection.grid.calibration.rows, 16);
        assert_eq!(layout.palette.detection.grid.calibration.columns, 4);
        assert_eq!(layout.palette.swatches.len(), 64);
        for (idx, (got, &want)) in layout
            .palette
            .swatches
            .iter()
            .map(|s| s.color)
            .zip(&expected_sign)
            .enumerate()
        {
            assert_eq!(got, want, "swatch mismatch at index {idx}");
        }
        let slider = layout
            .slider
            .expect("RAZMER slider must detect in Sign Editor");
        assert!(slider.bounds.top >= 218 && slider.bounds.bottom <= 238);
        let sign_rect = layout.sign_canvas.expect("sign_canvas must detect");
        assert!(sign_rect.width() >= 120 && sign_rect.height() >= 80);
        assert!(sign_rect.left >= 258 && sign_rect.right <= 1222);
        assert!(sign_rect.top >= 218 && sign_rect.bottom <= 862);
        assert!(layout.bucket_tool.is_none());
        assert_eq!(layout.hard_brush_tool, Some(PixelPoint::new(1658, 155)));
        assert_eq!(layout.brush_pitch, Some(44.0));

        // 2. Tattoo Chair layout with 4x8 palette, 5 tool icons (bucket #5), and top-left blue rotate controls.
        let mut tattoo_img = RgbaImage::from_pixel(w, h, Rgba([59, 56, 49, 255]));
        fill(
            &mut tattoo_img,
            PixelRect::new(1440, 0, w, h),
            [42, 41, 39, 255],
        );
        // Top-left blue rotate/reset icons.
        for (i, cx) in [48_i32, 96, 144].into_iter().enumerate() {
            fill_circle(&mut tattoo_img, cx, 52, 16, [65, 165, 240 + i as u8, 255]);
        }
        // 5 tool icons under TOOLS.
        for i in 0..5 {
            fill_circle(&mut tattoo_img, 1510 + i * 80, 96, 24, [190, 190, 185, 255]);
        }
        // 3 green sliders.
        for (y, fw) in [(210_u32, 100_u32), (265, 60), (320, 200)] {
            fill(
                &mut tattoo_img,
                PixelRect::new(1560, y, 1840, y + 16),
                [24, 24, 22, 255],
            );
            fill(
                &mut tattoo_img,
                PixelRect::new(1560, y, 1560 + fw, y + 16),
                [115, 148, 56, 255],
            );
        }
        // 4x8 = 32 swatches with gaps.
        for r in 0..8_u32 {
            for c in 0..4_u32 {
                let color = COLORS[((r * 4 + c) as usize) % COLORS.len()];
                let sx = 1560 + c * 64;
                let sy = 450 + r * 52;
                fill(
                    &mut tattoo_img,
                    PixelRect::new(sx, sy, sx + 44, sy + 36),
                    [color[0], color[1], color[2], 255],
                );
            }
        }

        let t_layout =
            detect_editor_layout(&tattoo_img).expect("Tattoo Chair layout should detect");
        assert_eq!(t_layout.editor_kind, EditorKind::TattooChair);
        assert_eq!(t_layout.palette.detection.grid.calibration.rows, 8);
        assert_eq!(t_layout.palette.detection.grid.calibration.columns, 4);
        assert_eq!(t_layout.palette.swatches.len(), 32);
        assert!(t_layout.sign_canvas.is_none());
        let bucket = t_layout.bucket_tool.expect("Bucket tool #5 should detect");
        assert!((bucket.x as i32 - (1510 + 4 * 80)).abs() <= 4);
        assert!((bucket.y as i32 - 96).abs() <= 4);
        let rot = t_layout
            .rotate_controls
            .expect("Top-left blue rotate controls should detect");
        assert!((rot.left.x as i32 - 48).abs() <= 4);
        assert!((rot.reset.x as i32 - 96).abs() <= 4);
        assert!((rot.right.x as i32 - 144).abs() <= 4);

        // 3. Also verify 1-2px bordered 4x16 Sign Editor grid via detect_rust_palette.
        let mut bordered_sign = RgbaImage::from_pixel(w, h, Rgba([59, 56, 49, 255]));
        fill(
            &mut bordered_sign,
            PixelRect::new(1480, 0, w, h),
            [42, 41, 39, 255],
        );
        for r in 0..16_u32 {
            for c in 0..4_u32 {
                let color = expected_sign[(r * 4 + c) as usize];
                let sx = 1540 + c * 82;
                let sy = 440 + r * 30;
                fill(
                    &mut bordered_sign,
                    PixelRect::new(sx, sy, sx + 80, sy + 28),
                    [color[0], color[1], color[2], 255],
                );
            }
        }
        let bordered_pal = detect_rust_palette(&bordered_sign)
            .expect("2px-bordered 4x16 Sign palette should detect");
        assert_eq!(bordered_pal.swatches.len(), 64);
        assert_eq!(bordered_pal.detection.grid.calibration.rows, 16);
        assert_eq!(bordered_pal.detection.grid.calibration.columns, 4);
        for (idx, (got, want)) in bordered_pal
            .swatches
            .iter()
            .map(|s| s.color)
            .zip(expected_sign)
            .enumerate()
        {
            assert_eq!(got, want, "bordered swatch mismatch at index {idx}");
        }
    }

    #[test]
    fn detect_editor_layout_finds_real_rust_undo_and_faint_brush_row() {
        let (w, h) = (1920, 1080);

        // 1. Real 1920x1080 Sign Editor: 8 top-bar 72x72 buttons (Trash #0, Undo #3),
        // 4 48x48 viewport icons, faint brush #1 [96,96,95], green circular halo on #3,
        // slider [71,83,53] with readout [64,75,50], and 4x16 palette with 2px gaps.
        let mut sign = RgbaImage::from_pixel(w, h, Rgba([56, 49, 41, 255]));
        fill(&mut sign, PixelRect::new(1450, 0, w, h), [21, 21, 12, 255]);
        for i in 0..8_u32 {
            let x = 24 + i * 96;
            let bg = match i {
                0 => [175, 55, 38, 255],
                4 => [81, 90, 65, 255],
                _ => [113, 138, 67, 255],
            };
            fill(&mut sign, PixelRect::new(x, 24, x + 72, 96), bg);
        }
        fill(
            &mut sign,
            PixelRect::new(792, 24, 840, 72),
            [78, 76, 74, 255],
        );
        for i in 0..3_u32 {
            let x = 852 + i * 60;
            fill(
                &mut sign,
                PixelRect::new(x, 24, x + 48, 72),
                [38, 119, 178, 255],
            );
        }
        fill(
            &mut sign,
            PixelRect::new(422, 372, 1070, 704),
            [187, 156, 127, 255],
        );

        // 7 brush slots: slot #1 faint grey [96,96,95], slot #3 with 42x42 green halo [115,166,69].
        let brush_xs = [1560_i32, 1607, 1656, 1703, 1750, 1801, 1848];
        fill_circle(&mut sign, brush_xs[2], 232, 21, [115, 166, 69, 255]);
        for (idx, &cx) in brush_xs.iter().enumerate() {
            let color = if idx == 0 {
                [96, 96, 95, 255]
            } else {
                [255, 255, 255, 255]
            };
            fill_circle(&mut sign, cx, 232, if idx == 0 { 8 } else { 11 }, color);
        }

        // Stacked sliders: track x=1648..1836, readout x=1836..1895.
        for y in [270_u32, 306, 342] {
            fill(
                &mut sign,
                PixelRect::new(1648, y, 1836, y + 28),
                [71, 83, 53, 255],
            );
            fill(
                &mut sign,
                PixelRect::new(1836, y, 1895, y + 28),
                [64, 75, 50, 255],
            );
            fill(
                &mut sign,
                PixelRect::new(1648, y, 1667, y + 28),
                [114, 140, 68, 255],
            );
        }

        for r in 0..16_u32 {
            for c in 0..4_u32 {
                let color = if r == 0 {
                    [[0, 0, 0], [115, 115, 115], [191, 191, 191], [255, 255, 255]][c as usize]
                } else {
                    let base = COLORS[((r * 4 + c) as usize) % COLORS.len()];
                    [
                        base[0].saturating_sub((r as u8 * 7) % 60),
                        base[1].saturating_sub((c as u8 * 9) % 50),
                        base[2].saturating_add((r as u8 * 3) % 40),
                    ]
                };
                let sx = 1512 + c * 96;
                let sy = 470 + r * 27;
                fill(
                    &mut sign,
                    PixelRect::new(sx, sy, sx + 93, sy + 25),
                    [color[0], color[1], color[2], 255],
                );
            }
        }

        let sign_layout = detect_editor_layout(&sign).expect("real-signature Sign layout");
        assert_eq!(sign_layout.editor_kind, EditorKind::SignEditor);
        assert_eq!(sign_layout.undo_tool, Some(PixelPoint::new(348, 60)));
        assert_eq!(sign_layout.pose_tool, None);
        let hb = sign_layout
            .hard_brush_tool
            .expect("slot #3 must detect even with faint slot #1");
        assert!((hb.x as i32 - 1656).abs() <= 2);
        assert!((hb.y as i32 - 232).abs() <= 2);
        assert!((sign_layout.brush_pitch.unwrap() - 48.0).abs() <= 1.5);
        let sl = sign_layout.slider.expect("RAZMER slider must detect");
        assert!(sl.track_end.x <= 1836.0);

        // 2. Real 1920x1080 Tattoo Chair: no Trash button -> Undo is #2 (252, 60),
        // single brush icon with green halo, 4x8 palette with 3px white frame.
        let mut tattoo = RgbaImage::from_pixel(w, h, Rgba([56, 49, 41, 255]));
        fill(
            &mut tattoo,
            PixelRect::new(1450, 0, w, h),
            [21, 21, 12, 255],
        );
        for i in 0..8_u32 {
            let x = 24 + i * 96;
            let bg = if i == 2 || i == 3 {
                [81, 90, 65, 255]
            } else {
                [113, 138, 67, 255]
            };
            fill(&mut tattoo, PixelRect::new(x, 24, x + 72, 96), bg);
        }
        for i in 0..3_u32 {
            let x = 792 + i * 60;
            fill(
                &mut tattoo,
                PixelRect::new(x, 24, x + 48, 72),
                [38, 119, 178, 255],
            );
        }
        fill_circle(&mut tattoo, 1703, 232, 21, [115, 166, 69, 255]);
        fill_circle(&mut tattoo, 1703, 232, 11, [255, 255, 255, 255]);
        for y in [270_u32, 306, 342] {
            fill(
                &mut tattoo,
                PixelRect::new(1648, y, 1836, y + 28),
                [71, 83, 53, 255],
            );
            fill(
                &mut tattoo,
                PixelRect::new(1836, y, 1895, y + 28),
                [64, 75, 50, 255],
            );
            fill(
                &mut tattoo,
                PixelRect::new(1648, y, 1667, y + 28),
                [114, 140, 68, 255],
            );
        }
        for r in 0..8_u32 {
            for c in 0..4_u32 {
                let color = COLORS[((r * 4 + c) as usize) % COLORS.len()];
                let sx = 1514 + c * 96;
                let sy = 471 + r * 48;
                if r == 0 && c == 0 {
                    fill(
                        &mut tattoo,
                        PixelRect::new(sx - 3, sy - 3, sx + 96, sy + 48),
                        [255, 255, 255, 255],
                    );
                }
                fill(
                    &mut tattoo,
                    PixelRect::new(sx, sy, sx + 93, sy + 45),
                    [color[0], color[1], color[2], 255],
                );
            }
        }
        let tat_layout = detect_editor_layout(&tattoo).expect("real-signature Tattoo layout");
        assert_eq!(tat_layout.editor_kind, EditorKind::TattooChair);
        assert_eq!(tat_layout.undo_tool, Some(PixelPoint::new(252, 60)));
        assert_eq!(tat_layout.pose_tool, Some(PixelPoint::new(732, 60)));
        assert!(tat_layout.hard_brush_tool.is_none());

        // Two different surfaces behind the row, including Undo. Missing
        // the first button must not shift the target onto Redo.
        for x in 0..1200 {
            for y in 0..140 {
                if !(24..96).contains(&y) || x < 24 || (x - 24) % 96 >= 72 || x >= 792 {
                    let color = if x < 310 {
                        [151, 92, 63, 255]
                    } else {
                        [30, 30, 34, 255]
                    };
                    tattoo.put_pixel(x, y, Rgba(color));
                }
            }
        }
        assert_eq!(
            detect_top_bar_tools(&tattoo, 1450, EditorKind::TattooChair),
            (tat_layout.undo_tool, tat_layout.pose_tool)
        );
        fill(
            &mut tattoo,
            PixelRect::new(24, 24, 96, 96),
            [151, 92, 63, 255],
        );
        assert_eq!(
            detect_undo_tool(&tattoo, 1450, EditorKind::TattooChair),
            None
        );
    }
}
