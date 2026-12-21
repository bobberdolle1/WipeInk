mod calibration;
pub(super) mod feedback;
pub(super) mod preflight;
mod simulation;

use std::{
    collections::hash_map::DefaultHasher,
    fs::{self, File},
    hash::{Hash, Hasher},
    io::{Read, Write},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

use eframe::egui::{self, Color32, Pos2, Rect, RichText, Stroke, Ui, Vec2};
use feedback::error_text;
use image::{Rgba, RgbaImage, imageops::FilterType};
use serde::{Deserialize, Serialize};
use wipeink_core::{
    art::adaptive::MAX_INKS,
    creative,
    execution::{self, ExecutionState},
    external::{self, ArtworkFit, BrushRange, Canvas, Mapping, Mode, Swatch},
    plan::{BrushShape, Quality},
    vision::{self, BodyZone, EditorKind, Mask, PixelPoint, PixelRect},
};

use super::{
    EXAMPLES, Studio,
    external_job::{CheckpointResume, Command, Config, Job, Orbit, Progress, TimelapseExports},
    has_opaque_background,
    i18n::{Lang, tr},
    is_camo_name,
    session::{CheckpointTarget, OVERLAP, PaintCheckpoint, app_data_dir},
};
use crate::{
    external_hotkeys::{Hotkeys, Key},
    external_win::{
        self, DesktopTarget, Geometry, Point, SpeedPreset, TargetKind, TattooView, WindowCandidate,
    },
    monitor::{Action, RunState, Snapshot},
    state::Entry,
    widgets::{self, ACCENT, Icon, MUTED, SUCCESS},
};

const CALIBRATION_FILE: &str = "wipeink_external_calibration.json";
const MIN_VALID_SLIDER_WIDTH_PX: i32 = 75;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Capture {
    Target,
    First,
    Last,
    Swatch,
    SliderStart,
    SliderEnd,
    Fine,
    Coarse,
}

impl Capture {
    fn prompt(self, lang: Lang) -> &'static str {
        match (self, lang) {
            (Self::Target, Lang::Ru) => "Переключитесь на Rust или другое целевое окно",
            (Self::Target, Lang::En) => "Focus Rust or your target window",
            (Self::First, Lang::Ru) => "Наведите курсор на левый верхний угол холста",
            (Self::First, Lang::En) => "Point at the upper-left canvas corner",
            (Self::Last, Lang::Ru) => "Наведите курсор на правый нижний угол холста",
            (Self::Last, Lang::En) => "Point at the lower-right canvas corner",
            (Self::Swatch, Lang::Ru) => "Наведите курсор на центр нужного цвета в палитре",
            (Self::Swatch, Lang::En) => "Point at the center of a palette swatch",
            (Self::SliderStart, Lang::Ru) => "Наведите на левый край ползунка РАЗМЕР",
            (Self::SliderStart, Lang::En) => "Point at the left end of the Size slider",
            (Self::SliderEnd, Lang::Ru) => "Наведите на правый край ползунка РАЗМЕР",
            (Self::SliderEnd, Lang::En) => "Point at the right end of the Size slider",
            (Self::Fine, Lang::Ru) => "Наведите на кнопку тонкой кисти",
            (Self::Fine, Lang::En) => "Point at the small brush button",
            (Self::Coarse, Lang::Ru) => "Наведите на кнопку толстой кисти",
            (Self::Coarse, Lang::En) => "Point at the large brush button",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum SavedSpeed {
    Turbo,
    #[default]
    Fast,
    Balanced,
    Safe,
}

impl SavedSpeed {
    pub(super) const ALL: [Self; 4] = [Self::Turbo, Self::Fast, Self::Balanced, Self::Safe];

    pub(super) const fn label(self, lang: Lang) -> &'static str {
        match (self, lang) {
            (Self::Turbo, Lang::Ru) => "Турбо",
            (Self::Fast, Lang::Ru) => "Быстро",
            (Self::Balanced, Lang::Ru) => "Баланс",
            (Self::Safe, Lang::Ru) => "Аккуратно",
            (Self::Turbo, Lang::En) => "Turbo",
            (Self::Fast, Lang::En) => "Fast",
            (Self::Balanced, Lang::En) => "Balanced",
            (Self::Safe, Lang::En) => "Safe",
        }
    }

    const fn to_preset(self) -> SpeedPreset {
        match self {
            Self::Turbo => SpeedPreset::Turbo,
            Self::Fast => SpeedPreset::Fast,
            Self::Balanced => SpeedPreset::Balanced,
            Self::Safe => SpeedPreset::Safe,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub(super) enum NativeCanvasPreset {
    #[default]
    Auto,
    SignSmall256x128,
    SignMedLarge512x256,
    SignHuge1024x256,
    Neon128,
    Neon256,
    PictureFrame512x256,
}

impl NativeCanvasPreset {
    pub(super) const ALL: [Self; 7] = [
        Self::Auto,
        Self::SignSmall256x128,
        Self::SignMedLarge512x256,
        Self::SignHuge1024x256,
        Self::Neon128,
        Self::Neon256,
        Self::PictureFrame512x256,
    ];

    pub(super) const fn label(self, lang: Lang) -> &'static str {
        match (self, lang) {
            (Self::Auto, Lang::Ru) => "Авто",
            (Self::SignSmall256x128, Lang::Ru) => "Табличка S (256×128)",
            (Self::SignMedLarge512x256, Lang::Ru) => "Табличка M/L (512×256)",
            (Self::SignHuge1024x256, Lang::Ru) => "Огромная табличка (1024×256)",
            (Self::Neon128, Lang::Ru) => "Неон (128×128)",
            (Self::Neon256, Lang::Ru) => "Большой неон (256×256)",
            (Self::PictureFrame512x256, Lang::Ru) => "Рамка картины (512×256)",
            (Self::Auto, Lang::En) => "Auto",
            (Self::SignSmall256x128, Lang::En) => "Small Sign (256×128)",
            (Self::SignMedLarge512x256, Lang::En) => "Med/Large Sign (512×256)",
            (Self::SignHuge1024x256, Lang::En) => "Huge Sign (1024×256)",
            (Self::Neon128, Lang::En) => "Neon (128×128)",
            (Self::Neon256, Lang::En) => "Large Neon (256×256)",
            (Self::PictureFrame512x256, Lang::En) => "Picture Frame (512×256)",
        }
    }

    pub(super) const fn tex_size(self) -> Option<(u32, u32)> {
        match self {
            Self::Auto => None,
            Self::SignSmall256x128 => Some((256, 128)),
            Self::SignMedLarge512x256 | Self::PictureFrame512x256 => Some((512, 256)),
            Self::SignHuge1024x256 => Some((1024, 256)),
            Self::Neon128 => Some((128, 128)),
            Self::Neon256 => Some((256, 256)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct SavedSwatch {
    pub(super) point: [i32; 2],
    pub(super) color: [u8; 3],
}

impl From<Swatch> for SavedSwatch {
    fn from(s: Swatch) -> Self {
        Self {
            point: s.point,
            color: s.color,
        }
    }
}

impl From<SavedSwatch> for Swatch {
    fn from(s: SavedSwatch) -> Self {
        Self {
            point: s.point,
            color: s.color,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
struct DisplaySettings {
    display_output: Option<[u32; 3]>,
    sdr_white_level: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct EditorBrushCal {
    pub(super) editor: EditorKind,
    pub(super) window_size: [u32; 2],
    pub(super) dpi: u32,
    #[serde(flatten)]
    display: DisplaySettings,
    pub(super) slider_min_px: f32,
    pub(super) brush_min_px: u32,
    pub(super) brush_max_px: u32,
    pub(super) opacity: u8,
    pub(super) probed: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct CalibrationProfile {
    pub(super) origin: Option<[i32; 2]>,
    pub(super) size: Option<[u32; 2]>,
    dpi: Option<u32>,
    #[serde(flatten)]
    display: DisplaySettings,
    editor_kind: Option<EditorKind>,
    pub(super) corners: [Option<Point>; 2],
    pub(super) swatches: Vec<SavedSwatch>,
    pub(super) slider_track: Option<[Point; 2]>,
    pub(super) brush_points: [Option<Point>; 2],
    #[serde(default = "default_slider_min_px")]
    pub(super) slider_min_px: f32,
    pub(super) brush_min_px: u32,
    pub(super) brush_max_px: u32,
    #[serde(default)]
    pub(super) editor_calibrations: Vec<EditorBrushCal>,
    #[serde(default = "default_true")]
    pub(super) auto_probe_on_start: bool,
    opacity: u8,
    pub(super) use_multi_brush: bool,
    pub(super) coarse_radius: u8,
    pub(super) speed: SavedSpeed,
    pub(super) body_mask: bool,
    pub(super) alpha_threshold: u8,
    pub(super) dither: bool,
    skin_highlights: bool,
    black_grey: bool,
    pub(super) verify_swatches: bool,
    pub(super) tile_repeat: u8,
    pub(super) bucket_prefill: bool,
    pub(super) mural_cols: u8,
    pub(super) mural_rows: u8,
    pub(super) mural_tile: usize,
    pub(super) record_timelapse: bool,
    pub(super) stretch_fill: bool,
    pub(super) artwork_fit: ArtworkFit,
    #[serde(default = "default_true")]
    pub(super) solid_hard_brush: bool,
    #[serde(default = "default_true")]
    pub(super) use_line_tool: bool,
    #[serde(default = "default_true")]
    pub(super) prefer_square_brush: bool,
    #[serde(default)]
    pub(super) ordered_dither: bool,
    pub(super) hex_colors: u16,
    #[serde(default)]
    pub(super) native_canvas_preset: NativeCanvasPreset,
    #[serde(default)]
    pub(super) brush_deadzone_ratio: f32,
    #[serde(default = "default_true")]
    pub(super) auto_t_pose: bool,
}

const fn default_true() -> bool {
    true
}

const fn default_slider_min_px() -> f32 {
    1.0
}

impl Default for CalibrationProfile {
    fn default() -> Self {
        Self {
            origin: None,
            size: None,
            dpi: None,
            display: DisplaySettings::default(),
            editor_kind: None,
            corners: [None; 2],
            swatches: Vec::new(),
            slider_track: None,
            brush_points: [None; 2],
            slider_min_px: 1.0,
            brush_min_px: 3,
            brush_max_px: 100,
            editor_calibrations: Vec::new(),
            auto_probe_on_start: true,
            opacity: calibration::SIGN_OPACITY_DEFAULT,
            use_multi_brush: true,
            coarse_radius: 4,
            speed: SavedSpeed::Fast,
            body_mask: true,
            alpha_threshold: 128,
            dither: false,
            skin_highlights: false,
            black_grey: false,
            verify_swatches: false,
            tile_repeat: 1,
            bucket_prefill: false,
            mural_cols: 1,
            mural_rows: 1,
            mural_tile: 0,
            record_timelapse: false,
            stretch_fill: false,
            artwork_fit: ArtworkFit::Contain,
            solid_hard_brush: true,
            use_line_tool: true,
            prefer_square_brush: true,
            ordered_dither: false,
            hex_colors: 128,
            native_canvas_preset: NativeCanvasPreset::Auto,
            brush_deadzone_ratio: 0.0,
            auto_t_pose: true,
        }
    }
}

impl CalibrationProfile {
    fn artwork_fit(&self) -> ArtworkFit {
        // Migrate the old stretch toggle without changing existing calibration files.
        if self.stretch_fill {
            ArtworkFit::Stretch
        } else {
            self.artwork_fit
        }
    }

    fn set_artwork_fit(&mut self, fit: ArtworkFit) {
        self.stretch_fill = false;
        self.artwork_fit = fit;
    }

    pub(super) fn sanitize(&mut self) {
        self.brush_min_px = self.brush_min_px.clamp(1, 64);
        self.brush_max_px = self.brush_max_px.clamp(self.brush_min_px, 512);
        self.slider_min_px = if self.slider_min_px.is_finite() {
            self.slider_min_px.clamp(1.0, self.brush_min_px as f32)
        } else {
            1.0
        };
        self.brush_deadzone_ratio = if self.brush_deadzone_ratio.is_finite() {
            self.brush_deadzone_ratio.clamp(0.0, 0.95)
        } else {
            0.0
        };
        self.editor_calibrations.truncate(8);
        self.opacity = self.opacity.max(1);
        self.alpha_threshold = self.alpha_threshold.max(1);
        self.hex_colors = self.hex_colors.clamp(2, MAX_INKS as u16);
        self.tile_repeat = self.tile_repeat.clamp(1, 3);
        self.mural_cols = self.mural_cols.clamp(1, 3);
        self.mural_rows = self.mural_rows.clamp(1, 3);
        let mural_total = usize::from(self.mural_cols) * usize::from(self.mural_rows);
        self.mural_tile = self.mural_tile.min(mural_total.saturating_sub(1));
        self.swatches.truncate(256);
        if let Some([a, b]) = self.slider_track {
            let width = (b[0] - a[0]).abs();
            let height_delta = (b[1] - a[1]).abs();
            if width < MIN_VALID_SLIDER_WIDTH_PX || height_delta > 30 {
                self.slider_track = None;
            }
        }
    }

    fn load() -> Self {
        let Some(path) = calibration_path() else {
            return Self::default();
        };
        let mut bytes = Vec::new();
        let Ok(file) = File::open(path) else {
            return Self::default();
        };
        if file.take(524_289).read_to_end(&mut bytes).is_err() || bytes.len() > 524_288 {
            return Self::default();
        }
        let mut profile: Self = serde_json::from_slice(&bytes).unwrap_or_default();
        profile.sanitize();
        profile
    }

    pub(super) fn save(&self) {
        let _ = self.try_save();
    }

    fn try_save(&self) -> std::io::Result<()> {
        let path = calibration_path().ok_or_else(|| std::io::Error::other("No data directory"))?;
        let dir = path
            .parent()
            .expect("calibration_path includes the file name");
        fs::create_dir_all(dir)?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        let bytes = serde_json::to_vec_pretty(self)?;
        tmp.write_all(&bytes)?;
        tmp.as_file().sync_all()?;
        tmp.persist(path)?;
        Ok(())
    }

    fn bind_geometry(
        &mut self,
        geometry: Geometry,
        different_target: bool,
        display: DisplaySettings,
    ) -> bool {
        let reset = different_target
            || self.size != Some(geometry.size)
            || self.dpi != Some(geometry.dpi)
            || self.display != display;
        self.display = display;
        if reset {
            self.slider_track = None;
            self.brush_points = [None; 2];
            self.swatches.clear();
            self.corners = [None; 2];
        } else if let Some(old) = self.origin {
            self.shift_by(
                geometry.origin[0].saturating_sub(old[0]),
                geometry.origin[1].saturating_sub(old[1]),
            );
        }
        self.origin = Some(geometry.origin);
        self.size = Some(geometry.size);
        self.dpi = Some(geometry.dpi);
        self.sanitize();
        reset
    }

    fn shift_by(&mut self, dx: i32, dy: i32) {
        if dx == 0 && dy == 0 {
            return;
        }
        let shift = |pt: &mut [i32; 2]| {
            pt[0] = pt[0].saturating_add(dx);
            pt[1] = pt[1].saturating_add(dy);
        };
        for corner in self.corners.iter_mut().flatten() {
            shift(corner);
        }
        for swatch in &mut self.swatches {
            shift(&mut swatch.point);
        }
        if let Some([a, b]) = &mut self.slider_track {
            shift(a);
            shift(b);
        }
        for pt in self.brush_points.iter_mut().flatten() {
            shift(pt);
        }
    }

    fn external_swatches(&self) -> Vec<Swatch> {
        self.swatches.iter().copied().map(Swatch::from).collect()
    }
}

pub(super) struct AttachedTarget {
    pub(super) target: DesktopTarget,
    pub(super) geometry: Geometry,
    pub(super) capture: Arc<RgbaImage>,
    capture_tex: egui::TextureHandle,
}

#[derive(Clone, Copy)]
enum ResizeHandle {
    TopLeft,
    Top,
    TopRight,
    Right,
    BottomRight,
    Bottom,
    BottomLeft,
    Left,
}

#[derive(Clone, Copy)]
enum RectDrag {
    Move {
        anchor: Pos2,
        orig_first: Point,
        orig_last: Point,
    },
    Handle {
        handle: ResizeHandle,
        anchor: Pos2,
        orig_first: Point,
        orig_last: Point,
    },
    New {
        anchor: Pos2,
    },
}

pub(super) struct Verification {
    pub(super) coverage: f32,
    pub(super) target_pixels: usize,
    pub(super) matched_pixels: usize,
    pub(super) gaps: usize,
    pub(super) overlay_tex: egui::TextureHandle,
}

struct RotateOutcome {
    target: DesktopTarget,
    geometry: Geometry,
    capture: RgbaImage,
    message: String,
}

pub(super) struct ExternalPaint {
    keys: Option<Hotkeys>,
    stop: Arc<AtomicBool>,
    armed: Option<Capture>,
    pub(super) windows: Vec<WindowCandidate>,
    pub(super) selected_hwnd: Option<isize>,
    pub(super) has_auto_scanned: bool,
    pub(super) profile: CalibrationProfile,
    pub(super) attached: Option<AttachedTarget>,
    pub(super) detected_editor: Option<EditorKind>,
    pub(super) detected_sign_canvas: Option<PixelRect>,
    picker: Option<vision::SignPicker>,
    pub(super) bucket_tool: Option<PixelPoint>,
    pub(super) hard_brush_tool: Option<PixelPoint>,
    pub(super) brush_pitch: Option<f32>,
    pub(super) brush_slot1: Option<PixelPoint>,
    pub(super) undo_tool: Option<PixelPoint>,
    pub(super) pose_tool: Option<PixelPoint>,
    verify_brush_slider: bool,
    body_mask: Option<Arc<Mask>>,
    body_mask_tex: Option<egui::TextureHandle>,
    body_mask_locked: bool,
    zone_placement: Option<BodyZone>,
    placed_artwork_cache: Option<(u64, Arc<RgbaImage>)>,
    tattoo_overlay_cache: Option<(u64, egui::TextureHandle)>,
    preflight: preflight::Preflight,
    pub(super) aspect_lock: bool,
    simulate_surface: bool,
    pub(super) overlay_opacity: f32,
    pub(super) preview_zoom: f32,
    rect_drag: Option<RectDrag>,
    pub(super) job: Option<Job>,
    job_is_touchup: bool,
    job_target_label: String,
    job_logged: bool,
    pub(super) last_expected_target: Option<Arc<RgbaImage>>,
    last_placement: Option<simulation::Placement>,
    pub(super) verification: Option<Verification>,
    pub(super) verify_tolerance: u8,
    pub(super) message: String,
    pub(super) error: bool,
    pub(super) solid: bool,
    pub(super) color: usize,
    pub(super) delay: u64,
    pub(super) hotkey_start_requested: bool,
    pub(super) swatches_dirty_for_palette: bool,
    saved_checkpoint: Option<Arc<PaintCheckpoint>>,
    checkpoint_error: Option<String>,
    exports: TimelapseExports,
    pub(super) last_timelapse_path: Option<PathBuf>,
    rotate_rx: Option<mpsc::Receiver<Result<RotateOutcome, String>>>,
    probe_rx: Option<mpsc::Receiver<Result<calibration::ProbeOutcome, String>>>,
    probe_attempted: Option<(EditorKind, [u32; 2], u32)>,
    pending_start_after_probe: bool,
    pending_start_confirmed: bool,
    generation: u64,
}

impl Default for ExternalPaint {
    fn default() -> Self {
        Self::load()
    }
}

impl ExternalPaint {
    pub(super) fn load() -> Self {
        Self::new(
            CalibrationProfile::load(),
            Arc::new(AtomicBool::new(false)),
            TimelapseExports::default(),
        )
    }

    fn new(profile: CalibrationProfile, stop: Arc<AtomicBool>, exports: TimelapseExports) -> Self {
        let checkpoint = PaintCheckpoint::load();
        Self {
            keys: None,
            stop,
            armed: None,
            windows: Vec::new(),
            selected_hwnd: None,
            has_auto_scanned: false,
            profile,
            attached: None,
            detected_editor: None,
            detected_sign_canvas: None,
            picker: None,
            bucket_tool: None,
            hard_brush_tool: None,
            brush_pitch: None,
            brush_slot1: None,
            undo_tool: None,
            pose_tool: None,
            verify_brush_slider: false,
            body_mask: None,
            body_mask_tex: None,
            body_mask_locked: false,
            zone_placement: None,
            placed_artwork_cache: None,
            tattoo_overlay_cache: None,
            preflight: preflight::Preflight::default(),
            aspect_lock: true,
            simulate_surface: true,
            overlay_opacity: 1.0,
            preview_zoom: 1.0,
            rect_drag: None,
            job: None,
            job_is_touchup: false,
            job_target_label: String::new(),
            job_logged: false,
            last_expected_target: None,
            last_placement: None,
            verification: None,
            verify_tolerance: 28,
            message: String::new(),
            error: false,
            solid: false,
            color: 0,
            delay: 0,
            hotkey_start_requested: false,
            swatches_dirty_for_palette: false,
            checkpoint_error: checkpoint.as_ref().err().cloned(),
            saved_checkpoint: checkpoint.ok().flatten().map(Arc::new),
            exports,
            last_timelapse_path: None,
            rotate_rx: None,
            probe_rx: None,
            probe_attempted: None,
            pending_start_after_probe: false,
            pending_start_confirmed: false,
            generation: 0,
        }
    }

    pub(super) fn reset_preferences(&mut self) -> bool {
        if self.busy() || self.rotate_rx.is_some() || self.probe_rx.is_some() {
            return false;
        }
        let profile = CalibrationProfile::default();
        if profile.try_save().is_err() {
            return false;
        }
        // Keep the registered stop shortcut and any outstanding GIF exports alive.
        let mut fresh = Self::new(profile, Arc::clone(&self.stop), self.exports.clone());
        fresh.keys = self.keys.take();
        fresh.last_timelapse_path = self.last_timelapse_path.take();
        *self = fresh;
        true
    }

    pub(super) fn topbar_status(&self, lang: Lang) -> (String, bool) {
        if let Some(progress) = self.progress()
            && !matches!(
                progress.state,
                ExecutionState::Completed | ExecutionState::Stopped
            )
        {
            return (progress_label(&progress, lang), true);
        }
        if let Some(attached) = &self.attached {
            return (
                format!(
                    "{} ({}×{})",
                    target_name(attached.target.label(), lang),
                    attached.geometry.size[0],
                    attached.geometry.size[1]
                ),
                true,
            );
        }
        if let Some(hwnd) = self.selected_hwnd
            && let Some(cand) = self.windows.iter().find(|w| w.hwnd == hwnd)
        {
            return (
                if lang.is_ru() {
                    format!("Выбрано: {}", cand.process_name)
                } else {
                    format!("Selected: {}", cand.process_name)
                },
                true,
            );
        }
        (
            tr(lang, "Окно не выбрано", "No target window").into(),
            false,
        )
    }

    pub(super) fn progress(&self) -> Option<Progress> {
        self.job.as_ref().map(Job::status)
    }

    pub(super) fn busy(&self) -> bool {
        self.progress().is_some_and(|p| {
            !matches!(p.state, ExecutionState::Completed | ExecutionState::Stopped)
        })
    }

    pub(super) fn stop(&self) {
        if let Some(job) = &self.job {
            job.stop();
        }
        self.stop.store(true, Ordering::Release);
    }

    pub(super) fn reset(&mut self) {
        self.stop();
        self.job = None;
        self.armed = None;
        self.pending_start_after_probe = false;
        self.pending_start_confirmed = false;
        self.preflight = preflight::Preflight::default();
        self.hotkey_start_requested = false;
    }

    fn failed_probe(&mut self, reason: &str, lang: Lang) {
        self.probe_rx = None;
        self.pending_start_after_probe = false;
        self.pending_start_confirmed = false;
        self.hotkey_start_requested = false;
        self.probe_attempted = None;
        self.preflight = preflight::Preflight::default();
        self.attached = None;
        self.body_mask_locked = false;
        self.last_placement = None;
        self.last_expected_target = None;
        self.verification = None;
        self.report(
            format!(
                "{} {}",
                error_text(lang, reason),
                tr(
                    lang,
                    "Запуск отменён. Проверьте пробные точки и обновите захват.",
                    "Start cancelled. Check test marks and recapture."
                )
            ),
            true,
        );
    }

    pub(super) fn tick(
        &mut self,
        ctx: &egui::Context,
        generation: u64,
        lang: Lang,
    ) -> Option<Entry> {
        if self.busy() && self.generation != generation {
            self.stop();
        }

        let stopped = self.stop.load(Ordering::Acquire);
        if self.rotate_rx.is_none() && self.probe_rx.is_none() && !self.busy() && stopped {
            self.armed = None;
            self.pending_start_after_probe = false;
            self.pending_start_confirmed = false;
            if let Some(Ok(preview)) = &mut self.preflight.result {
                preview.confirmed = false;
            }
            self.stop.store(false, Ordering::Release);
        }

        if let Some(rx) = &self.probe_rx {
            match rx.try_recv() {
                Ok(Ok(outcome)) => {
                    self.probe_rx = None;
                    self.apply_probe_outcome(ctx, outcome, lang);
                }
                Ok(Err(err)) => {
                    self.failed_probe(&err, lang);
                    return None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.failed_probe(
                        tr(lang, "Авто-замер прерван.", "Auto-probe interrupted."),
                        lang,
                    );
                    return None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }

        if self.pending_start_after_probe && self.probe_rx.is_none() {
            if self.stop.load(Ordering::Acquire) {
                self.pending_start_after_probe = false;
                self.pending_start_confirmed = false;
                self.report(tr(lang, "Запуск отменён.", "Start cancelled."), false);
                return None;
            }
            if let Some(result) = &mut self.preflight.result {
                if self.pending_start_confirmed
                    && let Ok(preview) = result
                {
                    preview.confirmed = true;
                }
                self.pending_start_after_probe = false;
                self.pending_start_confirmed = false;
                self.hotkey_start_requested = true;
            } else {
                ctx.request_repaint();
            }
        }

        if let Some(rx) = &self.rotate_rx {
            match rx.try_recv() {
                Ok(Ok(outcome)) => {
                    self.rotate_rx = None;
                    let capture_tex =
                        widgets::upload(ctx, "external-target-capture", &outcome.capture);
                    self.attached = Some(AttachedTarget {
                        target: outcome.target,
                        geometry: outcome.geometry,
                        capture: Arc::new(outcome.capture),
                        capture_tex,
                    });
                    self.body_mask_locked = false;
                    self.last_placement = None;
                    self.last_expected_target = None;
                    self.verification = None;
                    self.update_body_silhouette(ctx);
                    if let Some(zone) = self.zone_placement {
                        self.place_canvas_on_zone(zone);
                    }
                    self.report(outcome.message, false);
                }
                Ok(Err(err)) => {
                    self.rotate_rx = None;
                    self.report(err, true);
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.rotate_rx = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }

        if let Some(progress) = self.progress()
            && !self.job_is_touchup
            && let Some(target_img) = progress.expected_target
        {
            self.last_expected_target = Some(target_img);
        }

        while let Some(result) = self.exports.poll() {
            match result {
                Ok(path) => self.last_timelapse_path = Some(path),
                Err(error) => {
                    crate::state::log_error("gif");
                    self.report(
                        format!(
                            "{}: {}",
                            tr(lang, "Ошибка сохранения GIF", "GIF export failed"),
                            error_text(lang, &error)
                        ),
                        true,
                    );
                }
            }
        }

        let mut finished_entry = None;
        if let Some(progress) = self.progress()
            && matches!(
                progress.state,
                ExecutionState::Completed | ExecutionState::Stopped
            )
            && !self.job_logged
        {
            self.job_logged = true;
            if progress.state == ExecutionState::Stopped {
                crate::state::log_error("interrupted");
            }
            self.preflight = preflight::Preflight::default();
            let checkpoint = PaintCheckpoint::load();
            self.checkpoint_error = progress
                .checkpoint_error
                .or_else(|| checkpoint.as_ref().err().cloned());
            self.saved_checkpoint = if self.checkpoint_error.is_none() {
                checkpoint.ok().flatten().map(Arc::new)
            } else {
                None
            };
            let suffix = if self.job_is_touchup {
                tr(lang, " (Докрас)", " (Touch-up)")
            } else {
                ""
            };
            let target_name = target_name(&self.job_target_label, lang);
            finished_entry = Some(Entry {
                plan: format!("{target_name}{suffix}"),
                strokes: progress.sent,
                elapsed_ms: progress.elapsed.as_millis() as u64,
                finished: progress.state == ExecutionState::Completed,
            });
        }

        let mut events = [None; 8];
        if let Some(keys) = &self.keys {
            for (dest, key) in events.iter_mut().zip(keys.events()) {
                *dest = Some(key);
            }
        }
        for key in events.into_iter().flatten() {
            match key {
                Key::Capture if !self.busy() => {
                    let capture = self.armed.unwrap_or(Capture::Target);
                    match self.capture_hotkey(ctx, capture, lang) {
                        Ok(message) => {
                            self.report(message, false);
                            self.armed = None;
                        }
                        Err(error) => self.report(error, true),
                    }
                }
                Key::StartResume if stopped => {}
                Key::StartResume if self.busy() => self.command(Command::StartResume),
                Key::StartResume if self.job.is_none() && self.is_prepared() => {
                    self.hotkey_start_requested = true;
                }
                _ => {}
            }
        }

        finished_entry
    }

    pub(super) fn scan_windows(&mut self, ctx: &egui::Context, auto_capture: Option<Lang>) {
        self.has_auto_scanned = true;
        self.ensure_hotkeys(ctx);
        let windows = external_win::list_windows();
        let previous = self
            .selected_hwnd
            .and_then(|hwnd| self.windows.iter().find(|w| w.hwnd == hwnd));
        self.selected_hwnd = preferred_window(&windows, previous);
        self.windows = windows;

        if let Some(lang) = auto_capture
            && self.attached.is_none()
            && let Some(hwnd) = self.selected_hwnd
            && let Ok(target) = DesktopTarget::from_hwnd(hwnd)
            && target.kind() == TargetKind::Rust
            && let Ok((geom, capture)) = target.capture_client_with_geometry()
        {
            let msg = self.apply_capture(ctx, target, geom, capture, true, lang);
            self.report(msg, false);
        }
    }

    pub(super) fn capture_selected_with_vision(
        &mut self,
        ctx: &egui::Context,
        lang: Lang,
    ) -> Result<String, String> {
        self.ensure_hotkeys(ctx);
        if self.windows.is_empty() {
            self.windows = external_win::list_windows();
        }
        let hwnd = self
            .selected_hwnd
            .or_else(|| preferred_window(&self.windows, None))
            .ok_or_else(|| {
                tr(
                    lang,
                    "Откройте Rust и обновите список или выберите другое окно вручную.",
                    "Open Rust and refresh the list, or select another window manually.",
                )
                .to_owned()
            })?;
        self.selected_hwnd = Some(hwnd);
        let target = DesktopTarget::from_hwnd(hwnd)?;
        let (geometry, capture) = target.focus_and_capture(external_win::current_app_hwnd())?;
        let msg = self.apply_capture(ctx, target, geometry, capture, true, lang);
        Ok(msg)
    }

    fn apply_capture(
        &mut self,
        ctx: &egui::Context,
        target: DesktopTarget,
        geometry: Geometry,
        capture: RgbaImage,
        run_cv: bool,
        lang: Lang,
    ) -> String {
        let label = target_name(target.label(), lang).to_owned();
        self.selected_hwnd = Some(target.hwnd());
        self.preflight = preflight::Preflight::default();
        let different_target = self.attached.as_ref().is_some_and(|old| {
            old.target.hwnd() != target.hwnd() || old.target.geometry().is_err()
        });
        let moved = self.profile.origin != Some(geometry.origin);
        let reset = self.profile.bind_geometry(
            geometry,
            different_target,
            DisplaySettings {
                display_output: target.display_output(),
                sdr_white_level: target.sdr_white_level(),
            },
        );
        if reset {
            self.body_mask_locked = false;
            self.verify_brush_slider = false;
            self.picker = None;
            self.probe_attempted = None;
        }
        if reset || moved {
            self.last_placement = None;
            self.last_expected_target = None;
            self.verification = None;
        }
        let previous_editor = self.profile.editor_kind;
        self.tattoo_overlay_cache = None;

        let capture_tex = widgets::upload(ctx, "external-target-capture", &capture);
        self.attached = Some(AttachedTarget {
            target,
            geometry,
            capture: Arc::new(capture),
            capture_tex,
        });

        let summary = if run_cv {
            let s = self.run_cv_detection(lang);
            self.swatches_dirty_for_palette = !self.profile.swatches.is_empty();
            s
        } else {
            tr(lang, "Скриншот обновлён", "Screenshot updated").into()
        };
        if run_cv && self.detected_editor != previous_editor {
            self.profile.corners = [None; 2];
            self.profile.brush_points = [None; 2];
            self.body_mask_locked = false;
            self.last_placement = None;
            self.last_expected_target = None;
            self.verification = None;
            self.probe_attempted = None;
        }
        if run_cv && let Some(editor) = self.detected_editor {
            if editor == EditorKind::TattooChair {
                self.probe_attempted = None;
            }
            self.profile
                .apply_editor_calibration(editor, geometry.size, geometry.dpi);
        }
        if run_cv {
            self.profile.editor_kind = self.detected_editor;
        }
        self.update_body_silhouette(ctx);
        let summary = if self.detected_editor == Some(EditorKind::SignEditor) {
            self.zone_placement = None;
            if run_cv {
                self.ensure_sensible_canvas();
            }
            summary
        } else if let Some(zone) = self.zone_placement {
            if self.place_canvas_on_zone(zone) {
                summary
            } else {
                format!("{summary} · {}", no_body_message(lang))
            }
        } else {
            if run_cv {
                self.ensure_sensible_canvas();
            }
            summary
        };
        self.profile.save();
        format!(
            "{label} ({}×{}): {summary}",
            geometry.size[0], geometry.size[1]
        )
    }

    fn ensure_hotkeys(&mut self, ctx: &egui::Context) {
        if self.keys.is_none() {
            match Hotkeys::register(ctx, Arc::clone(&self.stop)) {
                Ok(keys) => self.keys = Some(keys),
                Err(error) => self.report(error, true),
            }
        }
    }

    pub(super) fn report(&mut self, text: impl Into<String>, error: bool) {
        if error {
            crate::state::log_error("paint");
        }
        self.message = text.into();
        self.error = error;
    }

    fn arm(&mut self, ctx: &egui::Context, capture: Capture, lang: Lang) {
        self.ensure_hotkeys(ctx);
        self.armed = Some(capture);
        self.report(format!("{}: Ctrl+Shift+F8.", capture.prompt(lang)), false);
    }

    fn run_cv_detection(&mut self, lang: Lang) -> String {
        let Some(attached) = &self.attached else {
            return tr(lang, "Нет скриншота", "No screenshot").into();
        };
        let origin = attached.geometry.origin;
        let mut parts = Vec::new();
        let prev_editor = self.detected_editor;

        self.picker = (attached.target.kind() == TargetKind::Rust)
            .then(|| vision::detect_sign_picker(&attached.capture))
            .flatten();
        let detected_slider = if let Some(picker) = self.picker {
            self.detected_editor = Some(EditorKind::SignEditor);
            self.detected_sign_canvas = picker.sign_canvas;
            self.bucket_tool = None;
            self.hard_brush_tool = Some(picker.hard_brush_tool);
            self.brush_pitch = Some(picker.brush_pitch);
            self.undo_tool = picker.undo_tool;
            self.brush_slot1 = None;
            self.pose_tool = None;
            self.profile.swatches.clear();
            self.color = 0;
            if prev_editor != self.detected_editor {
                self.aspect_lock = false;
            }
            parts.push(
                tr(
                    lang,
                    "Картина · цвета эскиза (HEX)",
                    "Sign · artwork colors (HEX)",
                )
                .into(),
            );
            Some(picker.slider)
        } else if let Some(layout) = vision::detect_editor_layout(&attached.capture) {
            self.detected_editor = Some(layout.editor_kind);
            self.detected_sign_canvas = layout.sign_canvas;
            self.bucket_tool = layout.bucket_tool;
            self.hard_brush_tool = layout.hard_brush_tool;
            self.brush_pitch = layout.brush_pitch;
            self.undo_tool = layout.undo_tool;
            self.pose_tool = layout.pose_tool;
            let swatches = layout.palette.to_external_swatches(origin);
            self.profile.swatches = swatches.into_iter().map(SavedSwatch::from).collect();
            self.color = self
                .color
                .min(self.profile.swatches.len().saturating_sub(1));

            let sidebar_x = self
                .detect_sidebar_x()
                .unwrap_or(attached.capture.width() * 55 / 100);
            self.brush_slot1 = layout.bucket_tool.and_then(|bucket| {
                detect_brush_slot1(
                    &attached.capture,
                    bucket,
                    sidebar_x,
                    layout.slider.map(|s| s.bounds.top),
                )
            });

            if prev_editor != self.detected_editor {
                self.aspect_lock = layout.editor_kind != EditorKind::SignEditor;
            }

            let expected = match layout.editor_kind {
                EditorKind::SignEditor => 64,
                EditorKind::TattooChair => 32,
            };
            parts.push(match layout.editor_kind {
                EditorKind::SignEditor => tr(lang, "Табличка/Картина", "Sign Editor").into(),
                EditorKind::TattooChair => tr(lang, "Тату-кресло", "Tattoo Chair").into(),
            });
            parts.push(format!(
                "{} {}/{}",
                tr(lang, "Палитра", "Palette"),
                self.profile.swatches.len(),
                expected
            ));

            layout
                .slider
                .or_else(|| vision::detect_brush_slider(&attached.capture))
        } else {
            self.detected_editor = None;
            self.detected_sign_canvas = None;
            self.bucket_tool = None;
            self.hard_brush_tool = None;
            self.brush_pitch = None;
            self.brush_slot1 = None;
            self.undo_tool = None;
            self.pose_tool = None;
            if let Err(message) = validate_editor(attached.target.kind(), None, lang) {
                self.profile.swatches.clear();
                self.profile.slider_track = None;
                self.verify_brush_slider = false;
                return message;
            }
            if self.profile.editor_kind.is_some() {
                self.profile.swatches.clear();
            }
            if let Some(grid_det) = vision::detect_swatch_grid(&attached.capture, None) {
                let swatches: Vec<SavedSwatch> = grid_det
                    .grid
                    .valid_swatches()
                    .filter_map(|swatch| {
                        swatch.color.map(|color| SavedSwatch {
                            point: [
                                origin[0] + swatch.center.x.round() as i32,
                                origin[1] + swatch.center.y.round() as i32,
                            ],
                            color,
                        })
                    })
                    .collect();
                if !swatches.is_empty() {
                    self.profile.swatches = swatches;
                    self.color = self
                        .color
                        .min(self.profile.swatches.len().saturating_sub(1));
                    parts.push(format!(
                        "{} {}",
                        tr(lang, "Палитра", "Palette"),
                        self.profile.swatches.len()
                    ));
                } else {
                    parts.push(tr(lang, "Палитра не найдена", "Palette not found").into());
                }
            } else {
                parts.push(tr(lang, "Палитра не найдена", "Palette not found").into());
            }
            vision::detect_brush_slider(&attached.capture)
        };

        if let Some(slider) = detected_slider {
            self.verify_brush_slider = false;
            let start = [
                origin[0] + slider.track_start.x.round() as i32,
                origin[1] + slider.track_start.y.round() as i32,
            ];
            let end = [
                origin[0] + slider.track_end.x.round() as i32,
                origin[1] + slider.track_end.y.round() as i32,
            ];
            let width = (end[0] - start[0]).abs();
            if width >= MIN_VALID_SLIDER_WIDTH_PX {
                self.profile.slider_track = Some([start, end]);
                self.verify_brush_slider = self.detected_editor.is_some();
                parts.push(tr(lang, "Ползунок размера найден", "Size slider detected").into());
            } else {
                self.profile.slider_track = None;
                parts.push(tr(lang, "Слайдер не найден", "Slider not found").into());
            }
        } else {
            if self.verify_brush_slider
                && self.detected_editor.is_some()
                && self.detected_editor == prev_editor
            {
                parts.push(
                    tr(
                        lang,
                        "Использую прежний слайдер РАЗМЕР",
                        "Keeping the previously detected Size slider",
                    )
                    .into(),
                );
                return parts.join(" · ");
            }
            self.verify_brush_slider = false;
            self.profile.slider_track = None;
            parts.push(tr(lang, "Слайдер не найден", "Slider not found").into());
        }

        parts.join(" · ")
    }

    fn detect_sidebar_x(&self) -> Option<u32> {
        let attached = self.attached.as_ref()?;
        let geom = attached.geometry;
        let w = geom.size[0] as i32;
        let mut min_x = self.picker.map(|p| p.bounds.left as i32);
        for s in &self.profile.swatches {
            let lx = s.point[0] - geom.origin[0];
            if lx > w / 3 {
                min_x = Some(min_x.map_or(lx, |m| m.min(lx)));
            }
        }
        if let Some([s, _]) = self.profile.slider_track {
            let lx = s[0] - geom.origin[0];
            if lx > w / 3 {
                min_x = Some(min_x.map_or(lx, |m| m.min(lx)));
            }
        }
        min_x
            .map(|x| (x - 20).max(w / 4) as u32)
            .or_else(|| Some((attached.capture.width() * 72 / 100).max(64)))
    }

    fn canvas_overlaps_sidebar(&self) -> bool {
        let [Some(first), Some(last)] = self.profile.corners else {
            return false;
        };
        let in_canvas =
            |point: Point| (0..2).all(|axis| (first[axis]..=last[axis]).contains(&point[axis]));
        self.overlaps_picker(last)
            || self.profile.swatches.iter().any(|s| in_canvas(s.point))
            || self
                .profile
                .slider_track
                .is_some_and(|[a, b]| in_canvas(a) || in_canvas(b))
    }

    fn overlaps_picker(&self, last: Point) -> bool {
        self.picker
            .zip(self.attached.as_ref())
            .is_some_and(|(picker, target)| {
                last[0] >= target.geometry.origin[0] + picker.bounds.left as i32
            })
    }

    fn ensure_sensible_canvas(&mut self) {
        let Some(attached) = &self.attached else {
            return;
        };
        let geom = attached.geometry;
        let valid = matches!(
            self.profile.corners,
            [Some(a), Some(b)]
                if geom.contains(a) && geom.contains(b) && b[0] > a[0] + 15 && b[1] > a[1] + 15
        );
        if self.detected_editor == Some(EditorKind::SignEditor) {
            let sign_corners = self
                .detected_sign_canvas
                .map_or([None; 2], |rect| rect_corners(rect, geom.origin));
            let outside_sign = sign_box_needs_snap(self.profile.corners, sign_corners);
            if !valid || self.canvas_overlaps_sidebar() || outside_sign {
                self.profile.corners = sign_corners;
            }
            return;
        }
        if !valid || self.canvas_overlaps_sidebar() {
            self.place_canvas_on_zone(BodyZone::Torso);
        }
    }

    pub(super) fn place_canvas_on_zone(&mut self, zone: BodyZone) -> bool {
        self.zone_placement = Some(zone);
        self.profile.corners = self
            .attached
            .as_ref()
            .zip(self.body_mask.as_ref())
            .and_then(|(attached, mask)| {
                vision::suggest_mask_zone_placement(mask, zone)
                    .map(|rect| rect_corners(rect, attached.geometry.origin))
            })
            .unwrap_or([None; 2]);
        self.profile.corners[0].is_some()
    }

    fn full_body(&mut self, fit: ArtworkFit) {
        self.clear_repeats();
        self.body_mask_locked = false;
        self.place_canvas_on_zone(BodyZone::FullBody);
        self.profile.set_artwork_fit(fit);
        self.profile.body_mask = true;
        self.aspect_lock = false;
    }

    fn clear_repeats(&mut self) {
        self.profile.tile_repeat = 1;
        self.profile.mural_cols = 1;
        self.profile.mural_rows = 1;
        self.profile.mural_tile = 0;
    }

    pub(super) fn configure_camo(&mut self, lang: Lang) {
        if self.detected_editor == Some(EditorKind::SignEditor) {
            self.clear_repeats();
            self.zone_placement = None;
            self.profile.set_artwork_fit(ArtworkFit::Stretch);
        } else {
            self.full_body(ArtworkFit::Stretch);
            if self.attached.is_some() && self.body_mask.is_none() {
                self.report(no_body_message(lang), true);
            }
        }
        self.profile.save();
    }

    fn orbits_body(&self) -> bool {
        self.detected_editor == Some(EditorKind::TattooChair)
            && self.zone_placement == Some(BodyZone::FullBody)
    }

    fn uses_body_mask(&self) -> bool {
        (self.profile.body_mask || self.orbits_body())
            && self.detected_editor != Some(EditorKind::SignEditor)
            && (self.detected_editor == Some(EditorKind::TattooChair)
                || self.zone_placement.is_some()
                || self.body_mask.is_some())
    }

    pub(super) fn canvas_pixel_rect(&self) -> Option<PixelRect> {
        let attached = self.attached.as_ref()?;
        let [Some(first), Some(last)] = self.profile.corners else {
            return None;
        };
        let geom = attached.geometry;
        let w = geom.size[0] as i32;
        let h = geom.size[1] as i32;
        if w < 2 || h < 2 {
            return None;
        }
        let left = (first[0] - geom.origin[0]).clamp(0, w - 2) as u32;
        let top = (first[1] - geom.origin[1]).clamp(0, h - 2) as u32;
        let right = (last[0] - geom.origin[0] + 1).clamp(left as i32 + 1, w) as u32;
        let bottom = (last[1] - geom.origin[1] + 1).clamp(top as i32 + 1, h) as u32;
        Some(PixelRect::new(left, top, right, bottom))
    }

    fn update_body_silhouette(&mut self, ctx: &egui::Context) {
        if self.body_mask_locked {
            return;
        }
        self.tattoo_overlay_cache = None;
        self.body_mask = self
            .attached
            .as_ref()
            .filter(|_| self.detected_editor != Some(EditorKind::SignEditor))
            .and_then(|attached| {
                vision::detect_body_silhouette(&attached.capture, self.detect_sidebar_x())
            })
            .map(Arc::new);
        let Some(mask) = &self.body_mask else {
            self.body_mask_tex = None;
            return;
        };
        let pixels: Vec<Color32> = mask
            .marked
            .iter()
            .map(|&inside| {
                if inside {
                    Color32::from_rgba_unmultiplied(99, 215, 213, 45)
                } else {
                    Color32::from_rgba_unmultiplied(10, 10, 14, 120)
                }
            })
            .collect();
        let color_img =
            egui::ColorImage::new([mask.size[0] as usize, mask.size[1] as usize], pixels);
        if let Some(tex) = &mut self.body_mask_tex {
            tex.set(color_img, egui::TextureOptions::NEAREST);
        } else {
            self.body_mask_tex = Some(ctx.load_texture(
                "external-body-mask",
                color_img,
                egui::TextureOptions::NEAREST,
            ));
        }
    }

    fn placed_artwork(&mut self, source: &RgbaImage, generation: u64) -> Arc<RgbaImage> {
        let mut hasher = DefaultHasher::new();
        generation.hash(&mut hasher);
        self.profile.tile_repeat.hash(&mut hasher);
        self.profile.mural_cols.hash(&mut hasher);
        self.profile.mural_rows.hash(&mut hasher);
        self.profile.mural_tile.hash(&mut hasher);
        let key = hasher.finish();
        if let Some((cached_key, image)) = &self.placed_artwork_cache
            && *cached_key == key
        {
            return Arc::clone(image);
        }
        let image = Arc::new(apply_mural_and_tile(
            source,
            self.profile.tile_repeat,
            self.profile.mural_cols,
            self.profile.mural_rows,
            self.profile.mural_tile,
        ));
        self.placed_artwork_cache = Some((key, Arc::clone(&image)));
        image
    }

    fn fill_color(&self) -> Option<[u8; 3]> {
        if let Some(picker) = self.picker {
            return Some(picker.color);
        }
        self.profile
            .swatches
            .get(self.color)
            .map(|swatch| swatch.color)
    }

    fn tattoo_overlay_texture(
        &mut self,
        ctx: &egui::Context,
        artwork: Option<&RgbaImage>,
        generation: u64,
    ) -> Option<egui::TextureHandle> {
        let solid = if self.solid {
            Some(self.fill_color()?)
        } else {
            None
        };
        let artwork = artwork.filter(|image| image.width() != 0 && image.height() != 0);
        if solid.is_none() && artwork.is_none() {
            return None;
        }
        let canvas = self.canvas_pixel_rect()?;
        let mask = if self.uses_body_mask() {
            Some(self.body_mask.as_deref()?)
        } else {
            None
        };
        let fit = self.profile.artwork_fit();
        let dragging = self.rect_drag.is_some();
        let mut hasher = DefaultHasher::new();
        generation.hash(&mut hasher);
        solid.hash(&mut hasher);
        self.uses_body_mask().hash(&mut hasher);
        self.profile.corners.hash(&mut hasher);
        self.profile.alpha_threshold.hash(&mut hasher);
        self.profile.tile_repeat.hash(&mut hasher);
        self.profile.mural_cols.hash(&mut hasher);
        self.profile.mural_rows.hash(&mut hasher);
        self.profile.mural_tile.hash(&mut hasher);
        fit.hash(&mut hasher);
        dragging.hash(&mut hasher);
        let key = hasher.finish();

        if let Some((cached_key, tex)) = &self.tattoo_overlay_cache
            && *cached_key == key
        {
            return Some(tex.clone());
        }

        let max_side = if dragging { 180.0 } else { 512.0 };
        let scale = (max_side / canvas.width().max(canvas.height()) as f32).min(1.0);
        let size =
            [canvas.width(), canvas.height()].map(|d| ((d as f32 * scale).round() as u32).max(1));
        let image = if let Some([r, g, b]) = solid {
            RgbaImage::from_pixel(size[0], size[1], Rgba([r, g, b, 255]))
        } else {
            external::place_artwork(artwork?, size, fit)
        };
        let preview = if solid.is_some() && mask.is_none() {
            image
        } else {
            clip_overlay(image, canvas, mask, self.profile.alpha_threshold)
        };

        let tex = widgets::upload(ctx, "live-tattoo-overlay", &preview);
        self.tattoo_overlay_cache = Some((key, tex.clone()));
        Some(tex)
    }

    fn capture_hotkey(
        &mut self,
        ctx: &egui::Context,
        capture: Capture,
        lang: Lang,
    ) -> Result<String, String> {
        if matches!(capture, Capture::Target) {
            let target = DesktopTarget::from_foreground()?;
            let (geom, img) = target.capture_client_with_geometry()?;
            return Ok(self.apply_capture(ctx, target, geom, img, true, lang));
        }
        let attached = self.attached.as_ref().ok_or_else(|| {
            tr(
                lang,
                "Сначала захватите окно Rust.",
                "Capture the Rust window first.",
            )
        })?;
        let point = attached.target.cursor(attached.geometry)?;
        let result = match capture {
            Capture::Target => unreachable!(),
            Capture::First => {
                self.profile.corners[0] = Some(point);
                self.zone_placement = None;
                Ok(format!(
                    "{}: {}, {}",
                    tr(lang, "Левый верхний угол", "Top-left"),
                    point[0],
                    point[1]
                ))
            }
            Capture::Last => {
                self.profile.corners[1] = Some(point);
                self.zone_placement = None;
                Ok(format!(
                    "{}: {}, {}",
                    tr(lang, "Правый нижний угол", "Bottom-right"),
                    point[0],
                    point[1]
                ))
            }
            Capture::SliderStart => {
                let end = self.profile.slider_track.map_or(point, |[_, e]| e);
                self.profile.slider_track = Some([point, end]);
                self.verify_brush_slider = false;
                Ok(format!(
                    "{}: {}, {}",
                    tr(lang, "Начало слайдера", "Slider start"),
                    point[0],
                    point[1]
                ))
            }
            Capture::SliderEnd => {
                let start = self.profile.slider_track.map_or(point, |[s, _]| s);
                self.profile.slider_track = Some([start, point]);
                self.verify_brush_slider = false;
                Ok(format!(
                    "{}: {}, {}",
                    tr(lang, "Конец слайдера", "Slider end"),
                    point[0],
                    point[1]
                ))
            }
            Capture::Fine => {
                self.profile.brush_points[0] = Some(point);
                Ok(format!(
                    "{}: {}, {}",
                    tr(lang, "Тонкая кисть", "Fine brush"),
                    point[0],
                    point[1]
                ))
            }
            Capture::Coarse => {
                self.profile.brush_points[1] = Some(point);
                Ok(format!(
                    "{}: {}, {}",
                    tr(lang, "Толстая кисть", "Coarse brush"),
                    point[0],
                    point[1]
                ))
            }
            Capture::Swatch => {
                if self.profile.swatches.len() >= 256 {
                    return Err(tr(lang, "Максимум 256 цветов.", "Maximum 256 swatches.").into());
                }
                let color = attached.target.sample(attached.geometry, point)?;
                if let Some(index) = self
                    .profile
                    .swatches
                    .iter()
                    .position(|swatch| swatch.point == point)
                {
                    self.profile.swatches[index].color = color;
                    self.color = index;
                } else {
                    self.profile.swatches.push(SavedSwatch { point, color });
                    self.color = self.profile.swatches.len() - 1;
                }
                Ok(format!(
                    "{} #{:02X}{:02X}{:02X}",
                    tr(lang, "Цвет добавлен:", "Added swatch"),
                    color[0],
                    color[1],
                    color[2]
                ))
            }
        };
        if result.is_ok() {
            self.profile.save();
        }
        result
    }

    pub(super) fn is_prepared(&self) -> bool {
        self.attached.is_some()
            && matches!(
                self.profile.corners,
                [Some(first), Some(last)] if last[0] >= first[0] && last[1] >= first[1]
            )
            && (self.picker.is_some() || !self.profile.swatches.is_empty())
    }

    fn make_config(
        &self,
        artwork: Option<Arc<RgbaImage>>,
        quality: Quality,
        custom_radius: u8,
        is_touchup: bool,
        lang: Lang,
    ) -> Result<Config, String> {
        if !is_touchup && self.uses_body_mask() && self.body_mask.is_none() {
            return Err(no_body_message(lang).into());
        }
        if !self.is_prepared() {
            return Err(tr(
                lang,
                "Захватите окно Rust, проверьте палитру и разместите рамку нанесения.",
                "Capture the Rust window, check the palette and place the painting box.",
            )
            .into());
        }
        let (target, geometry) = {
            let attached = self.attached.as_ref().unwrap();
            (attached.target.clone(), attached.geometry)
        };
        validate_editor(target.kind(), self.detected_editor, lang)?;
        let orbit = (!is_touchup && self.orbits_body()).then(|| Orbit {
            band: super::external_job::Band::Upper,
            sidebar_x: self
                .detect_sidebar_x()
                .unwrap_or(geometry.size[0] * 72 / 100),
        });
        let sign = self.detected_editor == Some(EditorKind::SignEditor);
        let use_square_brush =
            sign && self.profile.prefer_square_brush && self.brush_pitch.is_some();
        let shape = if use_square_brush {
            BrushShape::Square
        } else {
            BrushShape::Disk
        };
        let (canvas, mapping, overlap) = if is_touchup {
            self.last_placement
                .as_ref()
                .map(|p| (p.canvas, p.mapping, p.overlap))
                .ok_or_else(|| {
                    tr(
                        lang,
                        "Для докраски нужна исходная рамка нанесения.",
                        "Touch-up needs the original painting box.",
                    )
                })?
        } else {
            let [Some(first), Some(last)] = self.profile.corners else {
                unreachable!()
            };
            let canvas = Canvas { first, last };
            let (pitch, overlap) =
                self.profile
                    .canvas_grid(geometry.size[1], orbit.is_some(), Some(canvas), quality);
            (
                canvas,
                Mapping::with_brush(canvas, pitch, overlap, self.profile.fixed_nib(), shape)
                    .map_err(|error| error.to_string())?,
                overlap,
            )
        };
        let Canvas { first, last } = canvas;
        if !geometry.contains(first)
            || !geometry.contains(last)
            || self.rotate_rx.is_some()
            || self.probe_rx.is_some()
        {
            return Err(tr(
                lang,
                "Обновите кадр и проверьте рамку перед запуском.",
                "Capture the window and check the painting box before starting.",
            )
            .into());
        }
        let in_canvas =
            |point: Point| (0..2).all(|axis| (first[axis]..=last[axis]).contains(&point[axis]));
        if self.overlaps_picker(last) || self.profile.swatches.iter().any(|s| in_canvas(s.point)) {
            return Err(tr(
                lang,
                "Рамка перекрывает палитру справа. Сдвиньте рамку.",
                "The painting box overlaps the palette on the right. Move the box.",
            )
            .into());
        }
        if let Some([s, e]) = self.profile.slider_track
            && (in_canvas(s) || in_canvas(e))
        {
            return Err(tr(
                lang,
                "Рамка перекрывает ползунок размера. Сдвиньте её левее.",
                "The painting box overlaps the Size slider. Move it left.",
            )
            .into());
        }
        if self
            .profile
            .brush_points
            .into_iter()
            .flatten()
            .any(in_canvas)
        {
            return Err(tr(
                lang,
                "Кнопки кисти не должны попадать внутрь рамки.",
                "Brush buttons must stay outside the painting box.",
            )
            .into());
        }

        let mode = if is_touchup {
            Mode::TouchUp {
                opacity: self.profile.ink_opacity(),
            }
        } else if self.solid {
            let color = self.fill_color().ok_or_else(|| {
                tr(
                    lang,
                    "Выберите цвет из палитры.",
                    "Select a swatch color first.",
                )
            })?;
            Mode::Solid(color)
        } else if self.profile.black_grey
            && self.detected_editor == Some(EditorKind::TattooChair)
            && orbit.is_none()
        {
            Mode::BlackGrey
        } else if self.profile.skin_highlights
            && self.detected_editor == Some(EditorKind::TattooChair)
            && self.profile.skin_tint() != 0
            && orbit.is_none()
        {
            Mode::SkinHighlights
        } else {
            Mode::Artwork
        };

        let brush_range = self
            .profile
            .slider_track
            .filter(|_| !self.profile.is_fixed_brush())
            .map(|_| BrushRange {
                min_diameter_px: self.profile.effective_slider_min_px(),
                max_diameter_px: self.profile.brush_max_px as f32,
            });
        if orbit.is_some() && !self.verify_brush_slider {
            return Err(tr(
                lang,
                "Повторно захватите окно с тату-креслом. Для кругового нанесения нужна автоматическая проверка размера кисти.",
                "Capture the tattoo chair again. Orbit painting needs automatic brush size detection.",
            ).into());
        }
        if target.kind() == TargetKind::Rust && self.profile.slider_track.is_none() {
            return Err(tr(
                lang,
                "Не найден слайдер РАЗМЕР. Обновите захват или откалибруйте ползунок вручную.",
                "Size slider not found. Capture again or calibrate the slider manually.",
            )
            .into());
        }
        if is_touchup
            && self.last_placement.as_ref().is_some_and(|p| {
                p.brush != brush_range
                    || p.shape != shape
                    || p.mapping.fixed_diameter() != self.profile.fixed_nib()
                    || p.opacity != self.profile.ink_opacity()
                    || self.profile.corners != [Some(p.canvas.first), Some(p.canvas.last)]
            })
        {
            return Err(tr(
                lang,
                "Для докраски восстановите калибровку кисти исходного прохода.",
                "Restore the original brush calibration before touch-up.",
            )
            .into());
        }
        let (effective_quality, coarse_radius) = plan_detail(
            quality,
            custom_radius,
            sign,
            orbit.is_some(),
            !is_touchup && self.profile.use_multi_brush && brush_range.is_some(),
        )
        .map_err(|error| error.to_string())?;

        let body_mask = if self.uses_body_mask() {
            Some(Arc::clone(
                self.body_mask
                    .as_ref()
                    .ok_or_else(|| no_body_message(lang))?,
            ))
        } else {
            None
        };

        let artwork_fit = if is_touchup {
            ArtworkFit::Stretch
        } else {
            self.profile.artwork_fit()
        };
        let bucket_prefill = self.profile.bucket_prefill
            && mapping.fixed_diameter().is_none()
            && self.bucket_tool.is_some()
            && body_mask.is_none()
            && matches!(mode, Mode::Solid(_))
            && (self.brush_slot1.is_some()
                || self.profile.brush_points[0].is_some()
                || (self.profile.solid_hard_brush && self.hard_brush_tool.is_some()));
        let target_label = target.label().to_owned();
        let origin = geometry.origin;
        let bucket_tool = self
            .bucket_tool
            .map(|p| [origin[0] + p.x as i32, origin[1] + p.y as i32]);
        let hard_brush_tool = self
            .hard_brush_tool
            .map(|p| [origin[0] + p.x as i32, origin[1] + p.y as i32]);
        let brush_slot1 = self
            .brush_slot1
            .map(|p| [origin[0] + p.x as i32, origin[1] + p.y as i32]);
        let pose_tool = self
            .pose_tool
            .map(|p| [origin[0] + p.x as i32, origin[1] + p.y as i32]);
        let artwork_sig = artwork.as_deref().map_or(0, artwork_signature);
        let picker = self.picker.map(|p| super::external_job::PickerInput {
            inks: external::InkPicker {
                field: geometry.client_to_screen(p.field.as_f32()),
                limit: self.profile.hex_colors.into(),
            },
            sample: geometry.client_to_screen(p.sample.as_f32()),
        });
        let mut view = DefaultHasher::new();
        self.profile.brush_points.hash(&mut view);
        hard_brush_tool.hash(&mut view);
        let select_hard_brush =
            sign || (self.profile.solid_hard_brush && hard_brush_tool.is_some());
        select_hard_brush.hash(&mut view);
        use_square_brush.hash(&mut view);
        if use_square_brush {
            // Older runs can have the same cell count but a different physical stamp.
            "square-tiles-v2".hash(&mut view);
        }
        self.profile.use_line_tool.hash(&mut view);
        self.profile.ordered_dither.hash(&mut view);
        if mode == Mode::SkinHighlights {
            "skin-highlights-v2".hash(&mut view);
        } else if mode == Mode::BlackGrey {
            "black-grey".hash(&mut view);
        }
        if let Some(picker) = picker {
            picker.inks.limit.hash(&mut view);
        }
        self.profile.native_canvas_preset.hash(&mut view);
        self.profile.ink_opacity().hash(&mut view);
        self.profile.display.hash(&mut view);
        let measured_fixed = self.profile.measured_fixed(geometry);
        if mapping.fixed_diameter().is_some() {
            measured_fixed.hash(&mut view);
        }
        self.profile.mural_tile.hash(&mut view);
        self.profile.mural_cols.hash(&mut view);
        self.profile.mural_rows.hash(&mut view);
        self.profile.tile_repeat.hash(&mut view);
        if let Some(mask) = &body_mask {
            mask.bounds.left.hash(&mut view);
            mask.bounds.top.hash(&mut view);
            mask.bounds.right.hash(&mut view);
            mask.bounds.bottom.hash(&mut view);
            mask.size.hash(&mut view);
            mask.marked.hash(&mut view);
        }
        self.uses_body_mask().hash(&mut view);
        is_touchup.hash(&mut view);
        let checkpoint_target = CheckpointTarget {
            origin,
            size: geometry.size,
            dpi: geometry.dpi,
            hwnd: target.hwnd() as i64,
            target_label: target_label.clone(),
            editor_mode: self
                .detected_editor
                .map_or("manual", EditorKind::label)
                .into(),
            brush_slider: self.profile.slider_track,
            hex_field: picker.map(|p| p.inks.field),
            overlapping_disks: overlap > 1.0,
            fixed_diameter: mapping.fixed_diameter(),
            view_sig: Some(view.finish()),
        };
        let checkpoint_label = if is_touchup {
            format!("{target_label} ({})", tr(lang, "Докраска", "Touch-up"))
        } else if self.profile.mural_cols > 1 || self.profile.mural_rows > 1 {
            let total = usize::from(self.profile.mural_cols) * usize::from(self.profile.mural_rows);
            let idx = self.profile.mural_tile.min(total.saturating_sub(1)) + 1;
            format!(
                "{target_label} ({}x{} #{idx}/{total})",
                self.profile.mural_cols, self.profile.mural_rows
            )
        } else {
            target_label.clone()
        };

        Ok(Config {
            target,
            editor: self.detected_editor,
            geometry,
            canvas,
            brush: mapping.pitch(),
            fixed_diameter: mapping.fixed_diameter(),
            measured_fixed,
            brush_slider: self.profile.slider_track,
            verify_brush_slider: self.verify_brush_slider,
            brush_points: self.profile.brush_points,
            brush_range,
            coarse_radius,
            quality: effective_quality,
            dither: !is_touchup && orbit.is_none() && self.profile.dither,
            ordered_dither: self.profile.ordered_dither,
            use_line_tool: self.profile.use_line_tool,
            use_square_brush,
            substrate: if is_touchup {
                None
            } else {
                self.surface_color(canvas)
            },
            // Touch-up already contains raw inks: skip matching above, not skin simulation.
            skin_tint: self.profile.skin_tint(),
            overlap,
            alpha_threshold: if is_touchup {
                128
            } else {
                self.profile.alpha_threshold
            },
            body_mask,
            artwork_fit,
            swatches: self.profile.external_swatches(),
            picker,
            mode,
            artwork,
            delay: Duration::from_millis(self.delay),
            speed_preset: self.profile.speed.to_preset(),
            verify_swatches: self.profile.verify_swatches,
            bucket_prefill,
            bucket_tool,
            select_hard_brush,
            hard_brush_tool,
            brush_pitch: self.brush_pitch,
            brush_slot1,
            pose_tool,
            auto_t_pose: self.profile.auto_t_pose,
            record_timelapse: !is_touchup && self.profile.record_timelapse,
            artwork_sig,
            checkpoint_label,
            checkpoint_target: (!is_touchup && orbit.is_none()).then_some(checkpoint_target),
            checkpoint_resume: None,
            prepared: None,
            orbit,
        })
    }

    fn launch(
        &mut self,
        ctx: &egui::Context,
        preview: preflight::Preview,
        generation: u64,
        is_touchup: bool,
        lang: Lang,
    ) -> Result<(), String> {
        if self.job.is_some() || self.stop.load(Ordering::Acquire) {
            return Err(tr(lang, "Запуск отменён.", "Start cancelled.").into());
        }
        self.ensure_hotkeys(ctx);
        let config = preview.config;
        let placement = (config.orbit.is_none() && !is_touchup).then(|| {
            let prepared = config.prepared.as_ref().unwrap();
            let mut placement = simulation::Placement {
                canvas: config.canvas,
                mapping: prepared.mapping,
                shape: prepared.plan.brush_shape,
                surface: preview.simulation.map(|s| s.surface),
                brush: config.brush_range,
                overlap: config.overlap,
                opacity: self.profile.ink_opacity(),
            };
            if let Some(resume) = &config.checkpoint_resume {
                placement.resume_surface(prepared, resume.cursor, self.last_placement.as_ref());
            }
            placement
        });
        let target = config.target.clone();
        let recording = config.record_timelapse;
        let job = Job::spawn(ctx, config, Arc::clone(&self.stop), &self.exports)?;
        self.job_target_label = target.label().to_owned();
        self.job_is_touchup = is_touchup;
        self.job_logged = false;
        if !is_touchup {
            self.verification = None;
            self.last_placement = placement;
            self.last_expected_target = None;
        }
        if recording {
            self.last_timelapse_path = None;
        }
        self.job = Some(job);
        self.armed = None;
        self.generation = generation;
        self.preflight = preflight::Preflight::default();
        self.report("", false);
        if self.stop.load(Ordering::Acquire) {
            return Ok(());
        }
        // Let the user switch windows. The worker verifies focus, geometry
        // and the live editor before dispatch; launching must not steal focus.
        self.command(Command::ArmStartResume);
        Ok(())
    }

    fn resume_checkpoint(
        &mut self,
        ctx: &egui::Context,
        generation: u64,
        lang: Lang,
    ) -> Result<(), String> {
        let Some(cp) = self.saved_checkpoint.as_ref() else {
            return Err(tr(lang, "Нет чекпоинта.", "No checkpoint.").into());
        };
        if !matches!(&self.preflight.result, Some(Ok(preview)) if preview.compatible) {
            return Err(tr(
                lang,
                "Изменился эскиз или калибровка.",
                "Artwork or calibration changed.",
            )
            .into());
        }
        let mut preview = self.preflight.take_ready(false, lang)?;
        let config = &mut preview.config;
        // Never dispatch coordinates loaded from disk: only use the current,
        // independently reconstructed plan after exact equality was checked.
        config.checkpoint_resume = Some(CheckpointResume {
            writer: cp.writer.clone(),
            cursor: cp.cursor,
            elapsed_ms: cp.elapsed_ms,
        });
        config.verify_swatches = true;
        self.launch(ctx, preview, generation, false, lang)
    }

    fn discard_checkpoint(&mut self, lang: Lang) {
        if let Err(error) = PaintCheckpoint::clear() {
            self.checkpoint_error = Some(error);
            self.saved_checkpoint = None;
            self.preflight = preflight::Preflight::default();
            return;
        }
        self.saved_checkpoint = None;
        self.checkpoint_error = None;
        self.preflight = preflight::Preflight::default();
        self.report(tr(lang, "Чекпоинт удалён.", "Checkpoint discarded."), false);
    }

    fn start_rotation(&mut self, ctx: &egui::Context, action: TattooView, lang: Lang) {
        if self.rotate_rx.is_some() || self.busy() {
            return;
        }
        let hwnd = self
            .attached
            .as_ref()
            .map(|a| a.target.hwnd())
            .or(self.selected_hwnd)
            .unwrap_or(0);
        if hwnd == 0 {
            self.report(
                tr(
                    lang,
                    "Сначала выберите и захватите окно Rust.",
                    "Select and capture the Rust window first.",
                ),
                true,
            );
            return;
        }
        let stop = Arc::clone(&self.stop);
        if stop.load(Ordering::Acquire) {
            return;
        }
        let restore_hwnd = external_win::current_app_hwnd();
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::sync_channel(1);
        self.rotate_rx = Some(rx);

        thread::Builder::new()
            .name("viewport-rotate".into())
            .spawn(move || {
                let res = (|| -> Result<RotateOutcome, String> {
                    let target = DesktopTarget::from_hwnd(hwnd)?;
                    let (geom, before) = target.focus_and_capture(None)?;
                    let result = if vision::detect_editor_layout(&before)
                        .is_some_and(|layout| layout.editor_kind == EditorKind::TattooChair)
                    {
                        target.tattoo_view(geom, action, &stop)
                    } else {
                        Err(tr(
                            lang,
                            "Откройте тату-кресло Rust.",
                            "Open the Rust Tattoo Chair.",
                        )
                        .into())
                    };
                    result.map_err(|error| error_text(lang, &error).into_owned())?;
                    if stop.load(Ordering::Acquire) {
                        return Err(tr(lang, "Поворот отменён.", "Rotation cancelled.").into());
                    }
                    let (new_geom, new_capture) = target.focus_and_capture(restore_hwnd)?;
                    let msg = tr(lang, "Ракурс обновлён.", "Character view updated.").to_owned();
                    Ok(RotateOutcome {
                        target,
                        geometry: new_geom,
                        capture: new_capture,
                        message: msg,
                    })
                })();
                let _ = tx.send(res);
                ctx.request_repaint();
            })
            .ok();
    }

    pub(super) fn verify_coverage(
        &mut self,
        ctx: &egui::Context,
        lang: Lang,
    ) -> Result<(), String> {
        let attached = self.attached.as_ref().ok_or_else(|| {
            tr(
                lang,
                "Сначала захватите окно Rust.",
                "Capture the Rust window first.",
            )
        })?;
        let expected = self.last_expected_target.as_ref().ok_or_else(|| {
            tr(
                lang,
                "Сначала нанесите рисунок, чтобы было с чем сравнивать.",
                "Paint the artwork first before comparing colors.",
            )
        })?;
        let placement = self.last_placement.as_ref().ok_or_else(|| {
            tr(
                lang,
                "Не задана область нанесения.",
                "Painting box is not set.",
            )
        })?;
        let (geometry, frame) = attached
            .target
            .focus_and_capture(external_win::current_app_hwnd())?;
        if geometry != attached.geometry
            || !geometry.contains(placement.canvas.first)
            || !geometry.contains(placement.canvas.last)
            || self.detected_editor.is_some_and(|editor| {
                if let Some(picker) = self.picker {
                    vision::detect_sign_picker_controls(&frame)
                        .is_none_or(|live| live.field != picker.field)
                } else {
                    vision::detect_editor_layout(&frame)
                        .is_none_or(|layout| layout.editor_kind != editor)
                }
            })
        {
            return Err(tr(
                lang,
                "Окно изменилось. Обновите захват перед проверкой.",
                "The window changed. Capture again before verifying coverage.",
            )
            .into());
        }
        let missed = placement.compare(expected, &frame, geometry.origin, self.verify_tolerance);
        let attached = self.attached.as_mut().unwrap();
        attached.capture_tex = widgets::upload(ctx, "external-target-capture", &frame);
        attached.capture = Arc::new(frame);
        self.preflight = preflight::Preflight::default();

        if missed.target_pixels == 0 {
            self.verification = None;
            return Err(tr(
                lang,
                "Нет эталонных пикселей для проверки.",
                "No reference pixels to verify.",
            )
            .into());
        }

        let overlay_tex = widgets::upload(ctx, "post-paint-missed-preview", &missed.overlay);
        let coverage = missed.matched_pixels as f32 / missed.target_pixels as f32;
        self.verification = Some(Verification {
            coverage,
            target_pixels: missed.target_pixels,
            matched_pixels: missed.matched_pixels,
            gaps: missed.gaps,
            overlay_tex,
        });
        if let Some(image) = missed.touchup {
            self.preflight = preflight::Preflight::for_touchup(image);
        }
        self.report(
            format!(
                "{}: {:.1}% · {}: {} · {}: {}",
                tr(lang, "Совпадение", "Match"),
                coverage * 100.0,
                tr(lang, "К докраске", "Touch-up"),
                missed.gaps,
                tr(lang, "Проверить вручную", "Review"),
                missed.target_pixels - missed.matched_pixels - missed.gaps
            ),
            false,
        );
        Ok(())
    }

    fn command(&mut self, command: Command) {
        if let Some(job) = &self.job
            && let Err(error) = job.command(command)
        {
            self.report(error, true);
        }
    }
}

impl Studio {
    pub(super) fn paint_workspace(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let lang = self.prefs.lang;

        if !self.external_paint.has_auto_scanned {
            self.external_paint.scan_windows(&ctx, Some(lang));
        }

        ui.horizontal_wrapped(|ui| {
            let session = &mut self.external_paint;
            ui.selectable_value(&mut session.solid, false, tr(lang, "Эскиз", "Artwork"))
                .on_hover_text(tr(
                    lang,
                    "Нанести изображение из проекта.",
                    "Paint the project artwork.",
                ));
            ui.selectable_value(
                &mut session.solid,
                true,
                tr(lang, "Заливка цветом", "Solid color"),
            )
            .on_hover_text(tr(
                lang,
                "Заполнить область одним цветом из палитры окна.",
                "Fill the box with a single captured palette color.",
            ));
            if session.solid {
                if let Some([r, g, b]) = session.fill_color() {
                    let (chip, _) = ui.allocate_exact_size(Vec2::splat(14.0), egui::Sense::hover());
                    ui.painter()
                        .rect_filled(chip, 2.0, Color32::from_rgb(r, g, b));
                    ui.monospace(format!("#{r:02X}{g:02X}{b:02X}"));
                    ui.small(tr(
                        lang,
                        "Цвет меняется в палитре окна.",
                        "Choose another color in the captured palette.",
                    ));
                } else {
                    ui.small(tr(
                        lang,
                        "Захватите окно, затем выберите цвет в палитре.",
                        "Capture the window, then pick a palette color.",
                    ));
                }
            }
        });

        if self.project.layers.is_empty() && !self.external_paint.solid {
            widgets::card(ui, |ui| {
                ui.heading(tr(lang, "Выберите эскиз", "Choose artwork"));
                ui.label(tr(
                    lang,
                    "Перетащите картинку в окно или вставьте из буфера (Ctrl+V).",
                    "Drop an image anywhere or paste from the clipboard (Ctrl+V).",
                ));
                ui.horizontal_wrapped(|ui| {
                    if widgets::action(ui, tr(lang, "Открыть файл", "Open file"))
                        .on_hover_text(tr(
                            lang,
                            "Выбрать изображение на диске.",
                            "Choose an image from disk.",
                        ))
                        .clicked()
                    {
                        self.choose_art(&ctx);
                    }
                    if ui
                        .button(tr(lang, "Вставить", "Paste"))
                        .on_hover_text(tr(
                            lang,
                            "Вставить изображение из буфера (Ctrl+V).",
                            "Paste a clipboard image (Ctrl+V).",
                        ))
                        .clicked()
                    {
                        self.import_paste();
                    }
                    if ui
                        .button(tr(lang, "Редактор эскиза", "Sketch editor"))
                        .on_hover_text(tr(
                            lang,
                            "Создать эскиз в редакторе.",
                            "Create artwork in the editor.",
                        ))
                        .clicked()
                    {
                        self.page = super::Page::Designer;
                    }
                });
            });
            if show_body_controls(self.external_paint.detected_editor) {
                ui.add_space(8.0);
                widgets::eyebrow(
                    ui,
                    tr(lang, "ГОТОВЫЕ ТАТУ И КАМУФЛЯЖ", "READY TATTOOS & CAMO"),
                );
                self.preset_gallery(ui, true);
            }
            return;
        }

        if !self.external_paint.solid {
            ui.add_enabled_ui(!self.external_paint.busy(), |ui| self.source_selector(ui));
        }
        let total_w = ui.available_width();
        let gap = ui.spacing().item_spacing.x;
        let wide = total_w >= 880.0;

        let mut trigger_start: Option<bool> = None; // Some(is_touchup)
        let mut save_profile = false;

        let art_image = if self.external_paint.solid {
            None
        } else {
            self.live_artwork()
        };
        let art_aspect = art_image
            .as_ref()
            .filter(|i| i.height() > 0)
            .map(|i| i.width() as f32 / i.height() as f32);

        if wide {
            let right_w = (total_w * 0.37).clamp(350.0, 480.0);
            let left_w = total_w - right_w - gap;
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(left_w);
                    self.paint_preview_column(
                        ui,
                        &ctx,
                        art_image.as_deref(),
                        art_aspect,
                        &mut save_profile,
                    );
                });
                ui.vertical(|ui| {
                    ui.set_width(right_w);
                    self.paint_controls_column(ui, &ctx, &mut trigger_start, &mut save_profile);
                });
            });
        } else {
            self.paint_preview_column(
                ui,
                &ctx,
                art_image.as_deref(),
                art_aspect,
                &mut save_profile,
            );
            ui.add_space(8.0);
            self.paint_controls_column(ui, &ctx, &mut trigger_start, &mut save_profile);
        }

        if save_profile {
            self.external_paint.profile.save();
        }
        if let Some(is_touchup) = trigger_start {
            self.start_external_painting(&ctx, is_touchup);
        }
    }

    fn paint_preview_column(
        &mut self,
        ui: &mut Ui,
        ctx: &egui::Context,
        art_image: Option<&RgbaImage>,
        art_aspect: Option<f32>,
        save_profile: &mut bool,
    ) {
        let lang = self.prefs.lang;
        let generation = self.generation;
        widgets::card(ui, |ui| {
            let body_controls = show_body_controls(self.external_paint.detected_editor);
            if body_controls {
                let mut chosen_camo = None;
                ui.horizontal_wrapped(|ui| {
                    ui.small(
                        RichText::new(tr(lang, "Камуфляж на всё тело:", "Full-body camo:"))
                            .color(MUTED),
                    );
                    for preset in EXAMPLES {
                        if let Some((ru, en)) = preset.camo_button
                            && ui
                                .small_button(tr(lang, ru, en))
                                .on_hover_text(tr(lang, preset.description.0, preset.description.1))
                                .clicked()
                        {
                            chosen_camo = Some(preset);
                        }
                    }
                });
                if let Some(preset) = chosen_camo {
                    self.apply_preset(preset, true);
                    return;
                }
            }

            let session = &mut self.external_paint;
            // Top preview toolbar: zone presets + overlay controls
            ui.horizontal_wrapped(|ui| {
                let has_body_view = session.attached.is_some() && body_controls;
                if let (Some(rect), Some(attached)) =
                    (session.detected_sign_canvas, session.attached.as_ref())
                    && ui
                        .button(tr(lang, "По табличке", "Fit sign"))
                        .on_hover_text(tr(
                            lang,
                            "Подогнать рамку точно под найденную табличку / холст",
                            "Snap painting box to detected sign canvas",
                        ))
                        .clicked()
                {
                    session.profile.corners = rect_corners(rect, attached.geometry.origin);
                    session.zone_placement = None;
                    *save_profile = true;
                }
                for (zone, label_ru, label_en, tip_ru, tip_en) in [
                    (
                        BodyZone::Torso,
                        "Торс",
                        "Torso",
                        "Поставить рамку на грудь/торс персонажа",
                        "Fit tattoo rectangle onto character's torso",
                    ),
                    (
                        BodyZone::FullBody,
                        "Всё тело",
                        "Full body",
                        "Подогнать рамку и автоматически нанести рисунок с разных ракурсов",
                        "Fit the box and apply the artwork from multiple camera views",
                    ),
                    (
                        BodyZone::Head,
                        "Голова",
                        "Head",
                        "Поставить рамку на голову/лицо",
                        "Fit tattoo rectangle onto head/face",
                    ),
                    (
                        BodyZone::Shoulder,
                        "Плечо",
                        "Shoulder",
                        "Поставить рамку на плечо/руку",
                        "Fit tattoo rectangle onto shoulder/arm",
                    ),
                ]
                .into_iter()
                .filter(|_| body_controls)
                {
                    if ui
                        .add_enabled(
                            has_body_view && !session.busy(),
                            egui::Button::selectable(
                                session.zone_placement == Some(zone),
                                tr(lang, label_ru, label_en),
                            ),
                        )
                        .on_hover_text(tr(lang, tip_ru, tip_en))
                        .clicked()
                    {
                        if zone == BodyZone::FullBody {
                            session.full_body(ArtworkFit::Stretch);
                            *save_profile = true;
                        } else if session.place_canvas_on_zone(zone) {
                            session.profile.body_mask = true;
                            session.profile.set_artwork_fit(ArtworkFit::Contain);
                            *save_profile = true;
                        }
                        if session.body_mask.is_none() {
                            session.report(no_body_message(lang), true);
                        } else {
                            session.report("", false);
                        }
                    }
                }
                if has_body_view && session.body_mask.is_some()
                    && ui.checkbox(&mut session.body_mask_locked, tr(lang, "Фиксировать маску", "Lock silhouette"))
                        .on_hover_text(tr(lang,
                            "Сохранить текущий силуэт при повторном захвате. При повороте камеры сбрасывается.",
                            "Keep this silhouette when recapturing. Camera rotation clears the lock.")).changed()
                    && !session.body_mask_locked
                {
                    session.update_body_silhouette(ctx);
                }
                ui.checkbox(&mut session.aspect_lock, tr(lang, "Сохранять пропорции", "Lock box ratio"))
                    .on_hover_text(tr(lang, "Менять ширину и высоту рамки вместе.", "Resize the width and height together."));
            });
            ui.horizontal_wrapped(|ui| {
                let mut fit = session.profile.artwork_fit();
                for (value, ru, en, description_ru, description_en) in [
                    (
                        ArtworkFit::Contain,
                        "Вписать",
                        "Fit",
                        "Весь рисунок, возможны пустые поля",
                        "Show the entire image; may leave margins",
                    ),
                    (
                        ArtworkFit::Cover,
                        "Заполнить",
                        "Fill",
                        "Без полей, края рисунка могут обрезаться",
                        "No margins; crops the image as needed",
                    ),
                    (
                        ArtworkFit::Stretch,
                        "Растянуть",
                        "Stretch",
                        "Без полей, пропорции рисунка меняются",
                        "No margins; changes the image aspect ratio",
                    ),
                ] {
                    ui.selectable_value(&mut fit, value, tr(lang, ru, en))
                        .on_hover_text(tr(lang, description_ru, description_en));
                }
                if fit != session.profile.artwork_fit() {
                    session.profile.set_artwork_fit(fit);
                    *save_profile = true;
                }
                if session.detected_editor.is_some() {
                    ui.checkbox(
                        &mut session.simulate_surface,
                        tr(lang, "Отпечатки", "Simulate ink"),
                    )
                    .on_hover_text(tr(
                        lang,
                        "Показать штрихи плана с учётом диаметра кисти, укрывистости и захваченной основы.",
                        "Preview planned strokes using the brush diameter, opacity and captured background.",
                    ));
                }
                ui.add(
                    egui::Slider::new(&mut session.overlay_opacity, 0.2..=1.0)
                        .show_value(false)
                        .text(tr(lang, "Видимость эскиза", "Overlay opacity")),
                )
                .on_hover_text(tr(
                    lang,
                    "Непрозрачность эскиза только в предпросмотре.",
                    "Overlay opacity in the preview only.",
                ));
            });
            ui.horizontal_wrapped(|ui| {
                if ui
                    .small_button("−")
                    .on_hover_text(tr(lang, "Уменьшить", "Zoom out"))
                    .clicked()
                {
                    session.preview_zoom = (session.preview_zoom - 0.25).clamp(1.0, 4.0);
                }
                if ui
                    .small_button(format!("{:.0}%", session.preview_zoom * 100.0))
                    .on_hover_text(tr(
                        lang,
                        "Сбросить масштаб предпросмотра.",
                        "Reset preview zoom.",
                    ))
                    .clicked()
                {
                    session.preview_zoom = 1.0;
                }
                if ui
                    .small_button("+")
                    .on_hover_text(tr(lang, "Увеличить", "Zoom in"))
                    .clicked()
                {
                    session.preview_zoom = (session.preview_zoom + 0.25).clamp(1.0, 4.0);
                }
                if let (Some(attached), [Some(first), Some(last)]) =
                    (&session.attached, session.profile.corners)
                {
                    let geom = attached.geometry;
                    let orig = [last[0] - first[0] + 1, last[1] - first[1] + 1];
                    let mut size = orig;
                    ui.label(tr(lang, "Рамка:", "Box:"));
                    for axis in 0..2 {
                        if ui
                            .add(
                                egui::DragValue::new(&mut size[axis])
                                    .range(1..=geom.size[axis] as i32)
                                    .suffix(tr(lang, " пкс", " px"))
                                    .speed(1.0),
                            )
                            .on_hover_text(if axis == 0 {
                                tr(lang, "Ширина рамки", "Box width")
                            } else {
                                tr(lang, "Высота рамки", "Box height")
                            })
                            .changed()
                            && session.aspect_lock
                        {
                            size[1 - axis] = (size[axis] as f32 * orig[1 - axis] as f32
                                / orig[axis].max(1) as f32)
                                .round() as i32;
                        }
                    }
                    if size != orig {
                        let ratio = session
                            .aspect_lock
                            .then_some(orig[0] as f32 / orig[1].max(1) as f32);
                        session.profile.corners = centered_box(first, last, size, geom, ratio);
                        session.zone_placement = None;
                        *save_profile = true;
                    }
                }
            });
            if session.uses_body_mask() && session.attached.is_some() && session.body_mask.is_none()
            {
                ui.colored_label(widgets::WARN, no_body_message(lang));
            }
            let ink = if session.simulate_surface
                && session.rect_drag.is_none()
                && let Some(Ok(preview)) = &session.preflight.result
                && session.profile.corners
                    == [
                        Some(preview.config.canvas.first),
                        Some(preview.config.canvas.last),
                    ] {
                preview.simulation.as_ref().map(|s| s.texture.clone())
            } else {
                None
            };
            let simulated = ink.is_some();
            let overlay_tex =
                ink.or_else(|| session.tattoo_overlay_texture(ctx, art_image, generation));

            if let Some(attached) = &session.attached {
                if overlay_tex.is_some() {
                    ui.small(if simulated {
                        tr(lang, "Модель отпечатков на захваченном кадре. Цвет и покрытие приблизительные.",
                            "Estimated ink on this capture. Actual color and coverage may differ.")
                    } else {
                        tr(lang, "Размещение эскиза без моделирования кисти.", "Placement only. Brush effects are not shown.")
                    });
                }
                let geom = attached.geometry;
                let img_w = attached.capture.width().max(1) as f32;
                let img_h = attached.capture.height().max(1) as f32;
                let max_w = ui.available_width().max(1.0);
                let max_h =
                    (ui.clip_rect().bottom() - ui.cursor().top() - 70.0).clamp(320.0, 620.0);
                let base_scale = (max_w / img_w).min(max_h / img_h);
                let display_size = Vec2::new(
                    img_w * base_scale * session.preview_zoom,
                    img_h * base_scale * session.preview_zoom,
                );

                let capture_tex_id = attached.capture_tex.id();
                let mut scroll = egui::ScrollArea::both()
                    .id_salt("rust-live-preview-scroll")
                    .max_height(max_h + 12.0)
                    .scroll_source(
                        egui::scroll_area::ScrollSource::SCROLL_BAR
                            | egui::scroll_area::ScrollSource::MOUSE_WHEEL,
                    )
                    .auto_shrink([false, false]);
                if session.preview_zoom <= 1.01 {
                    scroll = scroll.scroll_bar_visibility(
                        egui::scroll_area::ScrollBarVisibility::AlwaysHidden,
                    );
                }
                scroll.show(ui, |ui| {
                    let (rect, response) =
                        ui.allocate_exact_size(display_size, egui::Sense::click_and_drag());
                    let painter = ui.painter_at(rect);
                    let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
                    painter.image(capture_tex_id, rect, uv, Color32::WHITE);

                    let sx = rect.width() / img_w;
                    let sy = rect.height() / img_h;
                    let to_ui = |pt: Point| -> Pos2 {
                        Pos2::new(
                            rect.min.x + (pt[0] - geom.origin[0]) as f32 * sx,
                            rect.min.y + (pt[1] - geom.origin[1]) as f32 * sy,
                        )
                    };
                    let to_screen = |pos: Pos2| -> Point {
                        let lx = ((pos.x - rect.min.x) / sx).round().clamp(0.0, img_w - 1.0) as i32;
                        let ly = ((pos.y - rect.min.y) / sy).round().clamp(0.0, img_h - 1.0) as i32;
                        [geom.origin[0] + lx, geom.origin[1] + ly]
                    };

                    // Swatches
                    for (i, swatch) in session.profile.swatches.iter().enumerate() {
                        let pos = to_ui(swatch.point);
                        let [r, g, b] = swatch.color;
                        painter.circle_filled(pos, 3.5, Color32::from_rgb(r, g, b));
                        let ring = if i == session.color {
                            Stroke::new(2.0, ACCENT)
                        } else {
                            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 160))
                        };
                        painter.circle_stroke(pos, 4.0, ring);
                    }

                    // Brush slider indicator
                    if let Some([s, e]) = session.profile.slider_track {
                        let ps = to_ui(s);
                        let pe = to_ui(e);
                        painter.line_segment(
                            [ps, pe],
                            Stroke::new(3.0, Color32::from_rgb(95, 225, 115)),
                        );
                        painter.circle_filled(ps, 3.5, Color32::WHITE);
                        painter.circle_filled(pe, 3.5, Color32::WHITE);
                    }

                    // Live tattoo overlay + mask + 8 handles
                    if let [Some(first), Some(last)] = session.profile.corners {
                        let p0 = to_ui(first);
                        let p1 = to_ui([last[0] + 1, last[1] + 1]);
                        let canvas_ui = Rect::from_two_pos(p0, p1);

                        if let (Some(mask_tex), Some(mask)) =
                            (&session.body_mask_tex, &session.body_mask)
                            && session.uses_body_mask()
                        {
                            let b = mask.bounds;
                            let to_ui_local = |x, y| {
                                to_ui([geom.origin[0] + x as i32, geom.origin[1] + y as i32])
                            };
                            let mask_ui = Rect::from_min_max(
                                to_ui_local(b.left, b.top),
                                to_ui_local(b.right, b.bottom),
                            );
                            painter
                                .with_clip_rect(painter.clip_rect().intersect(canvas_ui))
                                .image(mask_tex.id(), mask_ui, uv, Color32::WHITE);
                        }

                        if let Some(t_tex) = &overlay_tex {
                            let alpha = (session.overlay_opacity.clamp(0.1, 1.0) * 255.0) as u8;
                            painter.image(
                                t_tex.id(),
                                canvas_ui,
                                uv,
                                Color32::from_rgba_unmultiplied(255, 255, 255, alpha),
                            );
                        }

                        painter.rect_stroke(
                            canvas_ui,
                            0.0,
                            Stroke::new(2.0, ACCENT),
                            egui::StrokeKind::Outside,
                        );

                        if session.profile.mural_cols > 1 || session.profile.mural_rows > 1 {
                            let cols = session.profile.mural_cols.clamp(1, 3);
                            let rows = session.profile.mural_rows.clamp(1, 3);
                            let total = usize::from(cols) * usize::from(rows);
                            let tile_idx = session.profile.mural_tile.min(total - 1);
                            let col = (tile_idx % usize::from(cols)) + 1;
                            let row = (tile_idx / usize::from(cols)) + 1;
                            let tag = format!(
                                "{} {}x{} · #{}/{} ({col},{row})",
                                tr(lang, "Мурал", "Mural"),
                                cols,
                                rows,
                                tile_idx + 1,
                                total
                            );
                            painter.text(
                                canvas_ui.left_top() + Vec2::new(6.0, 6.0),
                                egui::Align2::LEFT_TOP,
                                tag,
                                egui::FontId::proportional(12.0),
                                ACCENT,
                            );
                        }

                        let handles = [
                            (ResizeHandle::TopLeft, canvas_ui.left_top(), 11.0),
                            (ResizeHandle::Top, canvas_ui.center_top(), 9.0),
                            (ResizeHandle::TopRight, canvas_ui.right_top(), 11.0),
                            (ResizeHandle::Right, canvas_ui.right_center(), 9.0),
                            (ResizeHandle::BottomRight, canvas_ui.right_bottom(), 11.0),
                            (ResizeHandle::Bottom, canvas_ui.center_bottom(), 9.0),
                            (ResizeHandle::BottomLeft, canvas_ui.left_bottom(), 11.0),
                            (ResizeHandle::Left, canvas_ui.left_center(), 9.0),
                        ];
                        for (_, h_pos, sz) in handles {
                            let h_rect = Rect::from_center_size(h_pos, Vec2::splat(sz));
                            painter.rect_filled(h_rect, 2.0, ACCENT);
                            painter.rect_stroke(
                                h_rect,
                                2.0,
                                Stroke::new(1.0, Color32::BLACK),
                                egui::StrokeKind::Outside,
                            );
                        }

                        if response.drag_started()
                            && let Some(pos) = ui.input(|input| input.pointer.press_origin())
                        {
                            if let Some((handle, _, _)) = handles
                                .iter()
                                .filter(|(_, h_pos, _)| h_pos.distance(pos) <= 12.0)
                                .min_by(|(_, a, _), (_, b, _)| {
                                    a.distance_sq(pos).total_cmp(&b.distance_sq(pos))
                                })
                            {
                                session.rect_drag = Some(RectDrag::Handle {
                                    handle: *handle,
                                    anchor: pos,
                                    orig_first: first,
                                    orig_last: last,
                                });
                            } else if canvas_ui.contains(pos) {
                                session.rect_drag = Some(RectDrag::Move {
                                    anchor: pos,
                                    orig_first: first,
                                    orig_last: last,
                                });
                            } else {
                                session.rect_drag = Some(RectDrag::New { anchor: pos });
                            }
                        }
                    } else if response.drag_started()
                        && let Some(pos) = ui.input(|input| input.pointer.press_origin())
                    {
                        session.rect_drag = Some(RectDrag::New { anchor: pos });
                    }

                    if response.dragged()
                        && let (Some(drag), Some(pos)) =
                            (session.rect_drag, response.interact_pointer_pos())
                    {
                        apply_rect_drag(
                            drag,
                            pos,
                            geom,
                            sx,
                            sy,
                            to_screen,
                            session.aspect_lock.then_some(art_aspect.unwrap_or(1.0)),
                            &mut session.profile.corners,
                        );
                    }

                    if response.drag_stopped() && session.rect_drag.is_some() {
                        session.rect_drag = None;
                        *save_profile = true;
                        session.zone_placement = None;
                        ctx.request_repaint();
                    }
                });

                ui.small(tr(
                    lang,
                    "Перетаскивайте эскиз внутри рамки, тяните углы или края для изменения размера.",
                    "Drag inside to move the artwork, drag corners or edges to resize.",
                ));
            } else {
                egui::Frame::new()
                    .fill(widgets::BASE)
                    .corner_radius(8)
                    .inner_margin(16)
                    .show(ui, |ui| {
                        ui.vertical_centered(|ui| {
                            let pad = (ui.available_width() * 0.12).clamp(8.0, 60.0);
                            ui.add_space(pad);
                            let (rect, _) = ui.allocate_exact_size(Vec2::splat(32.0), egui::Sense::hover());
                            widgets::draw_icon(ui.painter(), Icon::Camera, rect, ACCENT);
                            ui.strong(tr(lang, "Предпросмотр окна", "Window preview"));
                            ui.add(egui::Label::new(RichText::new(tr(
                                lang,
                                "Выберите окно и нажмите «Захватить окно» или переключитесь на него и нажмите Ctrl+Shift+F8.",
                                "Select a window and click Capture window, or focus it and press Ctrl+Shift+F8.",
                            )).color(MUTED)).wrap());
                            ui.add_space(pad);
                        });
                    });
            }

            // Verification overlay preview if available
            if let Some(ver) = &session.verification {
                ui.separator();
                ver.show(ui, lang);
            }
        });
    }

    fn paint_controls_column(
        &mut self,
        ui: &mut Ui,
        ctx: &egui::Context,
        trigger_start: &mut Option<bool>,
        save_profile: &mut bool,
    ) {
        let lang = self.prefs.lang;
        let selected_layer = self.project.layers.get(self.project.selected);
        let show_bg_fix = !self.external_paint.solid
            && selected_layer.is_some_and(|l| {
                let asset = &self.project.assets[l.asset];
                !l.locked
                    && !l.settings.remove_background
                    && !is_camo_name(&asset.name)
                    && has_opaque_background(&asset.image)
            });

        // BLOCK 1: Window & Vision
        widgets::card(ui, |ui| {
            widgets::eyebrow(ui, tr(lang, "1. ЗАХВАТ ОКНА", "1. WINDOW CAPTURE"));
            let session = &mut self.external_paint;
            ui.horizontal(|ui| {
                let selected_label = session
                    .selected_hwnd
                    .and_then(|hwnd| session.windows.iter().find(|w| w.hwnd == hwnd))
                    .map(|w| {
                        format!(
                            "{} ({}×{})",
                            if w.title.is_empty() {
                                &w.process_name
                            } else {
                                &w.title
                            },
                            w.size[0],
                            w.size[1]
                        )
                    })
                    .unwrap_or_else(|| tr(lang, "Выберите окно…", "Select window…").into());
                let width = (ui.available_width() - ui.spacing().item_spacing.x - 36.0).max(1.0);
                egui::ComboBox::from_id_salt("ext-window-selector")
                    .width(width)
                    .truncate()
                    .selected_text(selected_label)
                    .show_ui(ui, |ui| {
                        ui.set_max_width(width);
                        if session.windows.is_empty() {
                            ui.small(tr(lang, "Нет доступных окон.", "No windows available."));
                        }
                        for cand in &session.windows {
                            let tag = match cand.kind {
                                TargetKind::Rust => "Rust · ",
                                TargetKind::Paint => "Paint · ",
                                TargetKind::Custom => "",
                            };
                            let text = format!(
                                "{tag}{} ({}×{})",
                                if cand.title.is_empty() {
                                    &cand.process_name
                                } else {
                                    &cand.title
                                },
                                cand.size[0],
                                cand.size[1]
                            );
                            if ui
                                .add(
                                    egui::Button::selectable(
                                        session.selected_hwnd == Some(cand.hwnd),
                                        text,
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(&cand.process_name)
                                .clicked()
                            {
                                session.selected_hwnd = Some(cand.hwnd);
                            }
                        }
                    })
                    .response
                    .on_hover_text(tr(
                        lang,
                        "Автоматически выбирается только Rust. Другое окно можно выбрать вручную.",
                        "Only Rust is selected automatically. Choose other windows manually.",
                    ));
                if widgets::icon_button(
                    ui,
                    Icon::Refresh,
                    tr(lang, "Обновить список окон", "Refresh windows"),
                )
                .clicked()
                {
                    session.scan_windows(ctx, None);
                }
            });

            if widgets::action(ui, tr(lang, "Захватить окно", "Capture window"))
                .on_hover_text(tr(
                    lang,
                    "Снять кадр выбранного окна и найти палитру, кисти и область нанесения.",
                    "Capture the selected window and detect the palette, brushes and painting area.",
                ))
                .clicked()
            {
                match session.capture_selected_with_vision(ctx, lang) {
                    Ok(msg) => session.report(msg, false),
                    Err(err) => session.report(err, true),
                }
            }

            // Vision status badges
            ui.horizontal_wrapped(|ui| {
                if let Some(editor) = session.detected_editor {
                    let editor_label = match editor {
                        EditorKind::SignEditor => {
                            tr(lang, "Картина или табличка", "Sign / art editor")
                        }
                        EditorKind::TattooChair => tr(lang, "Тату-кресло", "Tattoo chair"),
                    };
                    widgets::badge(ui, editor_label, true);
                }
                let sw_count = session.profile.swatches.len();
                widgets::badge(
                    ui,
                    &if session.picker.is_some() {
                        tr(lang, "Цвета эскиза · HEX", "Artwork colors · HEX").into()
                    } else if sw_count > 0 {
                        format!("{}: {sw_count}", tr(lang, "Палитра", "Palette"))
                    } else {
                        tr(lang, "Нет палитры", "No palette").into()
                    },
                    session.picker.is_some() || sw_count > 0,
                );
                let has_slider = session.profile.slider_track.is_some();
                widgets::badge(
                    ui,
                    if has_slider {
                        tr(lang, "Ползунок задан", "Slider mapped")
                    } else {
                        tr(lang, "Нет ползунка", "No slider")
                    },
                    has_slider,
                );
                if let Some(attached) = &session.attached {
                    let orbit = session.orbits_body() && !session.preflight.is_touchup();
                    let pitch = if session.preflight.is_touchup() {
                        session.last_placement.as_ref().map(|p| p.mapping.pitch())
                    } else {
                        let canvas = match session.profile.corners {
                            [Some(first), Some(last)] => Some(Canvas { first, last }),
                            _ => None,
                        };
                        Some(
                            session
                                .profile
                                .canvas_grid(
                                    attached.geometry.size[1],
                                    orbit,
                                    canvas,
                                    self.project.quality,
                                )
                                .0,
                        )
                    };
                    if let Some(pitch) = pitch {
                        widgets::badge(
                            ui,
                            &format!(
                                "{}: {pitch} {}",
                                if orbit {
                                    tr(lang, "Базовый шаг сетки", "Base grid pitch")
                                } else {
                                    tr(lang, "Шаг сетки", "Grid pitch")
                                },
                                tr(lang, "пкс", "px")
                            ),
                            true,
                        );
                    }
                }
                if show_body_controls(session.detected_editor) {
                    let mask_ok = session.uses_body_mask() && session.body_mask.is_some();
                    widgets::badge(
                        ui,
                        if mask_ok {
                            tr(lang, "Маска готова", "Mask ready")
                        } else if session.uses_body_mask() {
                            tr(lang, "Маска не найдена", "No mask detected")
                        } else {
                            tr(lang, "Маска выключена", "Mask off")
                        },
                        mask_ok,
                    );
                }
            });

            if let Some(editor) = session.detected_editor
                && let Some(attached) = &session.attached
            {
                let opacity_pct = f32::from(session.profile.opacity) * 100.0 / 255.0;
                let probed = session.profile.is_probed_for(
                    editor,
                    attached.geometry.size,
                    attached.geometry.dpi,
                );
                let state_note = if probed && !session.should_auto_probe_on_start() {
                    tr(lang, " · откалибровано", " · calibrated")
                } else if session.profile.auto_probe_on_start && session.undo_tool.is_some() {
                    tr(
                        lang,
                        " · оценка до замера при старте",
                        " · estimate until auto-probe",
                    )
                } else {
                    tr(lang, " · без замера", " · not measured")
                };
                if session.profile.is_fixed_brush() {
                    ui.small(format!(
                        "{}: {} {} ({}) · {}: {:.0}%{state_note}",
                        tr(lang, "Кисть", "Brush"),
                        session.profile.brush_min_px,
                        tr(lang, "пкс", "px"),
                        tr(lang, "фикс.", "fixed"),
                        tr(lang, "Укрывистость", "Opacity"),
                        opacity_pct
                    ));
                } else {
                    let fine_px = session
                        .preflight
                        .result
                        .as_ref()
                        .and_then(|r| r.as_ref().ok())
                        .map_or(session.profile.brush_min_px as f32, |p| {
                            p.config.brush as f32 * p.config.overlap
                        });
                    ui.small(format!(
                        "{}: {:.0}..{} {} · {}: {:.0}%{state_note}",
                        tr(lang, "Кисть", "Brush"),
                        fine_px,
                        session.profile.brush_max_px,
                        tr(lang, "пкс", "px"),
                        tr(lang, "Укрывистость", "Opacity"),
                        opacity_pct
                    ));
                }
            }

            if let Some(picker) = session.picker {
                if session.solid {
                    let [r, g, b] = picker.color;
                    ui.label(format!(
                        "{}: #{r:02X}{g:02X}{b:02X}",
                        tr(lang, "Заливка", "Fill")
                    ));
                } else if ui
                    .add(
                        egui::Slider::new(&mut session.profile.hex_colors, 2..=MAX_INKS as u16)
                            .logarithmic(true)
                            .text(tr(lang, "Максимум цветов", "Color limit")),
                    )
                    .changed()
                {
                    *save_profile = true;
                }
                if !session.solid {
                    ui.small(tr(lang,
                        "Для портретов начните со 128 цветов. Чем больше оттенков, тем дольше нанесение.",
                        "Start with 128 colors for portraits. More shades take longer to paint."));
                }
                ui.small(tr(lang,
                    "Включите английскую раскладку в Rust. WipeInk введёт HEX каждого цвета и сверит образец.",
                    "Use the English keyboard in Rust. WipeInk enters each HEX value and checks its swatch."));
            } else if !session.profile.swatches.is_empty() {
                ui.add_space(4.0);
                if session.solid {
                    ui.small(tr(lang, "Выберите цвет заливки:", "Fill color:"));
                }
                let mut clicked_swatch = None;
                let tile_sz = if session.profile.swatches.len() > 32 {
                    Vec2::new(11.0, 10.0)
                } else {
                    Vec2::new(14.0, 12.0)
                };
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::splat(2.0);
                    for (idx, sw) in session.profile.swatches.iter().take(64).enumerate() {
                        let [r, g, b] = sw.color;
                        let (tile, resp) = ui.allocate_exact_size(tile_sz, egui::Sense::click());
                        ui.painter()
                            .rect_filled(tile, 2.0, Color32::from_rgb(r, g, b));
                        if idx == session.color {
                            ui.painter().rect_stroke(
                                tile,
                                2.0,
                                Stroke::new(1.5, Color32::WHITE),
                                egui::StrokeKind::Outside,
                            );
                        }
                        if resp
                            .on_hover_ui(|ui| {
                                ui.monospace(format!("#{} · #{r:02X}{g:02X}{b:02X}", idx + 1));
                                ui.label(if session.solid {
                                    tr(lang, "Выбрать цвет заливки.", "Select the fill color.")
                                } else {
                                    tr(
                                        lang,
                                        "Предпросмотр цвета палитры без изменения окна Rust.",
                                        "Preview palette color without changing the target window.",
                                    )
                                });
                            })
                            .clicked()
                        {
                            clicked_swatch = Some(idx);
                        }
                    }
                });
                if let Some(idx) = clicked_swatch {
                    session.color = idx;
                    ctx.request_repaint();
                }
            }

            if session.picker.is_none() && session.detected_editor == Some(EditorKind::SignEditor) {
                ui.small(tr(lang,
                    "Для точных оттенков включите в Rust свободный выбор цвета вместо сетки и обновите захват.",
                    "For custom shades, switch Rust from the color grid to the HEX picker and recapture."));
            }
            session.calibration_ui(ui, ctx, lang, save_profile);

            // Character rotation bar (Tattoo Chair)
            if session.detected_editor == Some(EditorKind::TattooChair) {
                ui.separator();
                let mut rotate_action = None;
                let can_rotate =
                    session.attached.is_some() && !session.busy() && session.rotate_rx.is_none();
                ui.horizontal_wrapped(|ui| {
                    ui.small(
                        RichText::new(tr(lang, "Поворот модели:", "Rotate character:")).strong(),
                    );
                    ui.add_enabled_ui(can_rotate, |ui| {
                        if ui.small_button(tr(lang, "Спереди", "Front")).clicked() {
                            rotate_action = Some(TattooView::Front);
                        }
                        if ui.small_button(tr(lang, "Влево", "Face left")).clicked() {
                            rotate_action = Some(TattooView::Left);
                        }
                        if ui.small_button(tr(lang, "Со спины", "Back")).clicked() {
                            rotate_action = Some(TattooView::Back);
                        }
                        if ui.small_button(tr(lang, "Вправо", "Face right")).clicked() {
                            rotate_action = Some(TattooView::Right);
                        }
                        if ui
                            .small_button(tr(lang, "Выровнять", "Reset view"))
                            .clicked()
                        {
                            rotate_action = Some(TattooView::Reset);
                        }
                    });
                    if session.rotate_rx.is_some() {
                        ui.spinner();
                    }
                });
                if let Some(action) = rotate_action {
                    session.start_rotation(ctx, action, lang);
                }
            }
        });

        if show_bg_fix {
            widgets::card(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "У выбранного слоя сплошной фон. Его можно убрать перед нанесением.",
                            "The selected layer has a solid background. You can remove it before painting.",
                        ))
                        .color(widgets::WARN)
                        .size(12.5),
                    );
                    if ui
                        .small_button(tr(lang, "Убрать фон", "Remove background"))
                        .on_hover_text(tr(lang, "Включить удаление фона на выбранном слое.", "Enable background removal on the selected layer."))
                        .clicked()
                    {
                        self.checkpoint();
                        self.project.layers[self.project.selected]
                            .settings
                            .remove_background = true;
                        self.changed();
                    }
                });
            });
        }

        // BLOCK 2: Painting Parameters (no duplicate toggles, no dev jargon)
        widgets::card(ui, |ui| {
            widgets::eyebrow(ui, tr(lang, "2. ПАРАМЕТРЫ", "2. SETTINGS"));
            let mut quality = self.project.quality;
            let mut dither = self.external_paint.profile.dither;
            let mut speed = self.external_paint.profile.speed;
            let mut body_mask = self.external_paint.profile.body_mask;
            let mut multi_brush = self.external_paint.profile.use_multi_brush;
            let mut tile_repeat = self.external_paint.profile.tile_repeat.clamp(1, 3);
            let mut mural_cols = self.external_paint.profile.mural_cols.clamp(1, 3);
            let mut mural_rows = self.external_paint.profile.mural_rows.clamp(1, 3);
            let mut mural_tile = self.external_paint.profile.mural_tile;
            let mut bucket_prefill = self.external_paint.profile.bucket_prefill;
            let mut solid_hard_brush = self.external_paint.profile.solid_hard_brush;
            let mut record_timelapse = self.external_paint.profile.record_timelapse;
            let has_bucket = self.external_paint.bucket_tool.is_some();
            let has_hard_brush = self.external_paint.hard_brush_tool.is_some();

            ui.horizontal_wrapped(|ui| {
                ui.label(tr(lang, "Скорость:", "Speed:"));
                egui::ComboBox::from_id_salt("paint-speed-clean")
                    .selected_text(speed.label(lang))
                    .show_ui(ui, |ui| {
                        for sp in SavedSpeed::ALL {
                            ui.selectable_value(&mut speed, sp, sp.label(lang));
                        }
                    })
                    .response
                    .on_hover_text(tr(
                        lang,
                        "Если окно пропускает штрихи, выберите более медленный режим.",
                        "Choose a slower preset if the window misses strokes.",
                    ));
            });

            ui.horizontal_wrapped(|ui| {
                ui.label(tr(lang, "Детализация:", "Detail:"));
                egui::ComboBox::from_id_salt("paint-detail-clean")
                    .selected_text(quality_label(quality, lang))
                    .show_ui(ui, |ui| {
                        for q in [
                            Quality::Fast,
                            Quality::Balanced,
                            Quality::HighQuality,
                            Quality::UltraDetail,
                        ] {
                            ui.selectable_value(&mut quality, q, quality_label(q, lang));
                        }
                    })
                    .response
                    .on_hover_text(tr(
                        lang,
                        "Высокая детализация сохраняет мелкие элементы, но может занять больше времени.",
                        "Higher detail preserves fine features but may take longer.",
                    ));
            });

            ui.horizontal_wrapped(|ui| {
                ui.label(tr(lang, "Повтор:", "Pattern repeat:"));
                for (n, lbl) in [(1u8, "1×1"), (2, "2×2"), (3, "3×3")] {
                    ui.selectable_value(&mut tile_repeat, n, lbl)
                        .on_hover_text(tr(
                            lang,
                            "Повторить эскиз внутри одной рамки.",
                            "Repeat the artwork within one box.",
                        ));
                }
            });

            // Mural Grid selector
            ui.horizontal_wrapped(|ui| {
                ui.label(tr(lang, "Мурал:", "Mural grid:"));
                for (c, r, lbl) in [
                    (1u8, 1u8, "1×1"),
                    (2, 1, "2×1"),
                    (2, 2, "2×2"),
                    (3, 2, "3×2"),
                    (3, 3, "3×3"),
                ] {
                    if ui
                        .selectable_label(mural_cols == c && mural_rows == r, lbl)
                        .on_hover_text(tr(
                            lang,
                            "Разбить рисунок на части для отдельных холстов.",
                            "Split the artwork across multiple canvases.",
                        ))
                        .clicked()
                    {
                        mural_cols = c;
                        mural_rows = r;
                        let total = usize::from(c) * usize::from(r);
                        mural_tile = mural_tile.min(total.saturating_sub(1));
                    }
                }
            });
            let mural_total = usize::from(mural_cols) * usize::from(mural_rows);
            if mural_total > 1 {
                mural_tile = mural_tile.min(mural_total - 1);
                ui.vertical(|ui| {
                    for row in 0..mural_rows {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::splat(3.0);
                            for col in 0..mural_cols {
                                let idx =
                                    usize::from(row) * usize::from(mural_cols) + usize::from(col);
                                let selected = idx == mural_tile;
                                let btn = egui::Button::new(
                                    RichText::new(format!("{}", idx + 1)).strong().color(
                                        if selected {
                                            widgets::BASE
                                        } else {
                                            widgets::INK
                                        },
                                    ),
                                )
                                .fill(if selected {
                                    ACCENT
                                } else {
                                    Color32::from_rgb(42, 42, 49)
                                })
                                .min_size(Vec2::new(26.0, 22.0));
                                if ui
                                    .add(btn)
                                    .on_hover_text(tr(
                                        lang,
                                        "Выбрать часть мурала.",
                                        "Select this mural tile.",
                                    ))
                                    .clicked()
                                {
                                    mural_tile = idx;
                                }
                            }
                        });
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    let col = (mural_tile % usize::from(mural_cols)) + 1;
                    let row = (mural_tile / usize::from(mural_cols)) + 1;
                    ui.small(
                        RichText::new(format!(
                            "{} {}/{} ({col},{row})",
                            tr(lang, "Часть", "Tile"),
                            mural_tile + 1,
                            mural_total
                        ))
                        .color(MUTED),
                    );
                    if ui
                        .small_button(tr(lang, "Следующая часть", "Next tile"))
                        .on_hover_text(tr(
                            lang,
                            "После последней части вернуться к первой.",
                            "Wrap to the first tile after the last one.",
                        ))
                        .clicked()
                    {
                        mural_tile = (mural_tile + 1) % mural_total;
                    }
                });
            }

            ui.horizontal_wrapped(|ui| {
                if self.external_paint.orbits_body() {
                    ui.small(tr(
                        lang,
                        "Обход: 4 ракурса на трёх уровнях. Переключите позу (CyclePose / T-поза), чтобы руки не закрывали рёбра.",
                        "Orbit: four angles at three heights. Switch to T-pose (CyclePose) to avoid arm-ribcage occlusion.",
                    ));
                } else {
                    ui.checkbox(&mut dither, tr(lang, "Дизеринг", "Dithering"))
                        .on_hover_text(tr(lang, "Чередовать близкие цвета для плавных переходов.", "Mix nearby palette colors to smooth gradients."));
                }
                if show_body_controls(self.external_paint.detected_editor) {
                    ui.checkbox(&mut body_mask, tr(lang, "Маска тела", "Body mask"))
                        .on_hover_text(tr(lang, "Ограничить нанесение силуэтом. Для кругового нанесения маска обязательна.", "Clip to the silhouette. Orbit painting always uses a mask."));
                }
                if !self.external_paint.profile.is_fixed_brush() {
                    ui.checkbox(
                        &mut multi_brush,
                        tr(lang, "Умная кисть", "Smart multi-brush"),
                    ).on_hover_text(tr(lang, "Использовать крупные кисти на однотонных участках.", "Use larger brushes on flat areas of color."));
                }
            });
            if show_body_controls(self.external_paint.detected_editor)
                && !self.external_paint.solid
                && !self.external_paint.orbits_body()
                && !self.external_paint.preflight.is_touchup()
            {
                let session = &mut self.external_paint;
                ui.horizontal_wrapped(|ui| {
                    let grey = ui.checkbox(&mut session.profile.black_grey, "Black & Grey")
                        .on_hover_text(tr(
                            lang,
                            "Подобрать контраст по эскизу. Используются только серые краски, в светах остаётся кожа. PNG не меняется.",
                            "Fit contrast to the artwork. Use only neutral inks and leave skin in the highlights. Does not change the PNG.",
                        ));
                    let highlights = ui.add_enabled(
                        !session.profile.black_grey,
                        egui::Checkbox::new(&mut session.profile.skin_highlights,
                            tr(lang, "Тату: блики без чернил", "Tattoo: Skin highlights")),
                    ).on_hover_text(tr(
                        lang,
                        "В тату-кресле оставлять светлые участки цветного эскиза без чернил. Белые части тоже могут исчезнуть. Проверьте «Отпечатки».",
                        "Leave pale highlights in color tattoos unpainted. White features can disappear too. Check Simulate ink.",
                    ));
                    if grey.changed() || highlights.changed() {
                        session.simulate_surface = true;
                        *save_profile = true;
                    }
                });
            }
            if self.external_paint.detected_editor == Some(EditorKind::TattooChair)
                && self.external_paint.orbits_body()
                && dither
                && !self.external_paint.profile.ordered_dither
            {
                ui.colored_label(
                    widgets::WARN,
                    tr(
                        lang,
                        "Тату-кресло + Обход + дизеринг Флойда-Стейнберга может превысить лимит размера PNG в Rust (CheckSize). Рекомендуется упорядоченный дизеринг 2x2 или отключение дизеринга.",
                        "Tattoo Chair + Orbit + Floyd-Steinberg dither may exceed Rust's PNG save size limit (CheckSize). Ordered 2x2 dither or disabling Dither is recommended.",
                    ),
                );
            }
            ui.horizontal_wrapped(|ui| {
                if self.external_paint.detected_editor == Some(EditorKind::SignEditor) {
                    if self.external_paint.profile.prefer_square_brush {
                        ui.small(tr(
                            lang,
                            "Квадратная кисть №4. Для тонких линий выберите детализацию «Высокая» или «Максимум».",
                            "Square brush #4. Use High Quality or Ultra Detail for fine lines.",
                        ));
                    } else {
                        ui.small(tr(
                            lang,
                            "Для картины обязательна твёрдая кисть №3.",
                            "Signs require hard brush #3.",
                        ));
                    }
                } else if has_hard_brush {
                    ui.checkbox(
                        &mut solid_hard_brush,
                        tr(lang, "Твёрдая кисть №3", "Hard brush #3"),
                    );
                }
                if has_bucket {
                    ui.checkbox(
                        &mut bucket_prefill,
                        tr(lang, "Заливка без маски", "Bucket for unmasked fill"),
                    )
                    .on_hover_text(tr(
                        lang,
                        "Использовать ведро только для сплошной заливки без маски.",
                        "Use the bucket only for a solid color without a mask.",
                    ));
                }
                ui.checkbox(
                    &mut record_timelapse,
                    tr(lang, "Таймлапс GIF", "Record timelapse GIF"),
                )
                .on_hover_text(tr(
                    lang,
                    "Сохранять кадры нанесения в GIF после завершения.",
                    "Save captured painting frames to a GIF when the session ends.",
                ));
            });

            if speed != self.external_paint.profile.speed {
                self.external_paint.profile.speed = speed;
                *save_profile = true;
            }
            if tile_repeat != self.external_paint.profile.tile_repeat {
                self.external_paint.profile.tile_repeat = tile_repeat;
                self.external_paint.tattoo_overlay_cache = None;
                *save_profile = true;
            }
            if mural_cols != self.external_paint.profile.mural_cols
                || mural_rows != self.external_paint.profile.mural_rows
                || mural_tile != self.external_paint.profile.mural_tile
            {
                self.external_paint.profile.mural_cols = mural_cols;
                self.external_paint.profile.mural_rows = mural_rows;
                self.external_paint.profile.mural_tile = mural_tile;
                self.external_paint.tattoo_overlay_cache = None;
                *save_profile = true;
            }
            if solid_hard_brush != self.external_paint.profile.solid_hard_brush {
                self.external_paint.profile.solid_hard_brush = solid_hard_brush;
                *save_profile = true;
            }
            if bucket_prefill != self.external_paint.profile.bucket_prefill {
                self.external_paint.profile.bucket_prefill = bucket_prefill;
                *save_profile = true;
            }
            if record_timelapse != self.external_paint.profile.record_timelapse {
                self.external_paint.profile.record_timelapse = record_timelapse;
                *save_profile = true;
            }
            if dither != self.external_paint.profile.dither {
                self.external_paint.profile.dither = dither;
                self.project.dither = dither;
                *save_profile = true;
                self.request_render();
            }
            if body_mask != self.external_paint.profile.body_mask {
                self.external_paint.profile.body_mask = body_mask;
                *save_profile = true;
            }
            if multi_brush != self.external_paint.profile.use_multi_brush {
                self.external_paint.profile.use_multi_brush = multi_brush;
                *save_profile = true;
            }
            if quality != self.project.quality {
                self.checkpoint();
                self.project.quality = quality;
                self.changed();
            }

            // Collapsed Manual Calibration drawer
            ui.collapsing(
                tr(
                    lang,
                    "Ручная калибровка",
                    "Manual calibration",
                ),
                |ui| {
                    let session = &mut self.external_paint;
                    ui.small(tr(
                        lang,
                        "Выберите точку, наведите на неё курсор в окне и нажмите Ctrl+Shift+F8.",
                        "Choose a point, hover over it in the target window and press Ctrl+Shift+F8.",
                    ));
                    ui.horizontal_wrapped(|ui| {
                        for (label, capture) in [
                            (tr(lang, "Угол ЛВ", "Top-left"), Capture::First),
                            (tr(lang, "Угол ПН", "Bottom-right"), Capture::Last),
                            (tr(lang, "+ Цвет", "+ Swatch"), Capture::Swatch),
                            (tr(lang, "Слайдер Л", "Slider L"), Capture::SliderStart),
                            (tr(lang, "Слайдер П", "Slider R"), Capture::SliderEnd),
                            (tr(lang, "Тонкая кн.", "Fine btn"), Capture::Fine),
                            (tr(lang, "Толстая кн.", "Coarse btn"), Capture::Coarse),
                        ] {
                            if capture == Capture::Swatch && session.picker.is_some() {
                                continue;
                            }
                            if ui.add(egui::Button::selectable(session.armed == Some(capture), label))
                                .on_hover_text(capture.prompt(lang))
                                .clicked()
                            {
                                session.arm(ctx, capture, lang);
                            }
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        if session.detected_editor.is_none() || session.profile.slider_track.is_none() {
                            if ui.add(egui::DragValue::new(&mut session.profile.brush_min_px)
                                .range(1..=64).suffix(tr(lang, " пкс мин.", " px min"))).changed()
                            {
                                session.profile.brush_max_px = session.profile.brush_max_px.max(session.profile.brush_min_px);
                                *save_profile = true;
                            }
                            if ui.add(egui::DragValue::new(&mut session.profile.brush_max_px)
                                .range(session.profile.brush_min_px..=512).suffix(tr(lang, " пкс макс.", " px max"))).changed()
                            {
                                *save_profile = true;
                            }
                        }
                        if ui
                            .add(
                                egui::Slider::new(&mut session.profile.alpha_threshold, 1..=255)
                                    .text(tr(lang, "Альфа", "Alpha")),
                            )
                            .on_hover_text(tr(lang, "Пропускать пиксели со значением альфа-канала ниже порога.", "Skip pixels whose alpha is below this threshold."))
                            .changed()
                        {
                            *save_profile = true;
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.add(
                            egui::DragValue::new(&mut session.delay)
                                .range(0..=250)
                                .suffix(tr(lang, " мс", " ms")),
                        ).on_hover_text(tr(lang, "Минимальная задержка между штрихами.", "Minimum delay between strokes."));
                        if session.picker.is_none() && ui
                            .checkbox(
                                &mut session.profile.verify_swatches,
                                tr(lang, "Проверять ячейки палитры", "Check swatch colors"),
                            )
                            .on_hover_text(tr(lang, "Сравнивать цвет ячейки перед нажатием, не проверяя результат выбора.", "Compare the swatch color before clicking. This does not verify the selection."))
                            .changed()
                        {
                            *save_profile = true;
                        }
                    });
                },
            );
        });

        // BLOCK 3: Start / Controls / Verify & Touch-up
        self.refresh_paint_preflight(ctx);
        widgets::card(ui, |ui| {
            widgets::eyebrow(ui, tr(lang, "3. ЗАПУСК", "3. PAINT"));
            let session = &mut self.external_paint;
            if let Some(progress) = session.progress() {
                let guidance =
                    progress.guidance(lang, target_name(&session.job_target_label, lang));
                if progress.preparing {
                    ui.horizontal_wrapped(|ui| {
                        ui.spinner();
                        ui.label(guidance.as_ref());
                    });
                } else {
                    ui.add(
                        egui::ProgressBar::new(fraction(&progress))
                            .fill(ACCENT)
                            .text(progress_label(&progress, lang)),
                    );
                    ui.small(guidance.as_ref());
                }
                if let Some(error) = &progress.checkpoint_error {
                    ui.colored_label(
                        ACCENT,
                        format!(
                            "{}: {}",
                            tr(lang, "Чекпоинт не сохранён", "Checkpoint not saved"),
                            error_text(lang, error)
                        ),
                    );
                }
                if progress.orbit_fraction.is_some()
                    && progress.state == ExecutionState::Running
                    && !progress.eta.is_zero()
                {
                    ui.small(format!(
                        "{}: {}",
                        tr(lang, "До конца ракурса", "Current view ETA"),
                        format_eta(progress.eta.as_secs_f64(), lang)
                    ));
                }

                ui.horizontal_wrapped(|ui| {
                    match progress.state {
                        ExecutionState::Ready | ExecutionState::Paused
                            if !progress.armed && !progress.preparing =>
                        {
                            if widgets::action(ui, tr(lang, "Продолжить", "Resume"))
                                .on_hover_text(tr(
                                    lang,
                                    "Переключитесь на окно нанесения в течение 10 секунд.",
                                    "Switch to the target window within 10 seconds.",
                                ))
                                .clicked()
                            {
                                session.command(Command::ArmStartResume);
                            }
                        }
                        ExecutionState::Running
                            if ui
                                .button(tr(lang, "Пауза", "Pause"))
                                .on_hover_text(tr(
                                    lang,
                                    "Приостановить нанесение, сохранив текущую позицию.",
                                    "Pause and keep your current position.",
                                ))
                                .clicked() =>
                        {
                            session.command(Command::Pause);
                        }
                        _ => {}
                    }
                    if matches!(
                        progress.state,
                        ExecutionState::Ready | ExecutionState::Running | ExecutionState::Paused
                    ) {
                        if ui
                            .button(tr(lang, "Стоп (Esc)", "Stop (Esc)"))
                            .on_hover_text(tr(
                                lang,
                                "Остановить нанесение (Ctrl+Shift+F10 или Esc).",
                                "Stop painting (Ctrl+Shift+F10 or Esc).",
                            ))
                            .clicked()
                        {
                            session.stop();
                        }
                    } else if widgets::action(ui, tr(lang, "Готово", "Done")).clicked() {
                        session.job = None;
                    }
                    if ui
                        .button(tr(lang, "Монитор", "Monitor"))
                        .on_hover_text(tr(
                            lang,
                            "Показать ход нанесения поверх других окон.",
                            "Show progress above other windows.",
                        ))
                        .clicked()
                    {
                        self.monitor.open = true;
                    }
                });
            } else {
                let touchup = session.preflight.is_touchup();
                let orbit = !touchup && session.orbits_body();
                if touchup {
                    ui.strong(tr(lang, "План докраски", "Touch-up plan"));
                    ui.small(tr(
                        lang,
                        "Отличие цвета не всегда означает пропуск. Проверьте отмеченные участки перед докраской.",
                        "A color mismatch is not always a gap. Review the marked areas before touching up.",
                    ));
                }
                let mut compatible = false;
                let ready = match &mut session.preflight.result {
                    Some(Ok(preview)) => {
                        compatible = preview.compatible;
                        ui.small(format!(
                            "{}: {} · {}: {} · {}",
                            if orbit {
                                tr(lang, "Штрихов на этом кадре", "Strokes for this capture")
                            } else {
                                tr(lang, "Штрихов по плану", "Planned strokes")
                            },
                            preview.strokes,
                            tr(lang, "Цветов", "Colors"),
                            preview.colors,
                            format_eta(preview.seconds, lang)
                        ));
                        if preview.config.mode == Mode::BlackGrey {
                            ui.small(tr(
                                lang,
                                "Black & Grey: светлые участки останутся цветом кожи.",
                                "Black & Grey: bare skin supplies the highlights.",
                            ));
                        } else if preview.config.mode == Mode::SkinHighlights {
                            ui.small(tr(
                                lang,
                                "Блики без чернил: проверьте белые детали в «Отпечатках».",
                                "Skin highlights: check white details in Simulate ink.",
                            ));
                        }
                        if let Some(reason) = preview.blocker {
                            ui.colored_label(widgets::WARN, reason);
                        } else if preview.needs_confirmation() {
                            ui.colored_label(
                                widgets::WARN,
                                if orbit {
                                    tr(
                                        lang,
                                        "План рассчитан только для текущего кадра. Для каждого ракурса он изменится. Общее время неизвестно и может быть значительно больше.",
                                        "This estimate covers the current capture only. Each view is replanned. Total time is unknown and may be much longer.",
                                    )
                                } else {
                                    tr(
                                        lang,
                                        "Длительное нанесение. Фактическое время может быть больше оценки. Не оставляйте процесс без присмотра.",
                                        "Long run. Actual time may exceed the estimate. Do not leave painting unattended.",
                                    )
                                },
                            );
                            ui.checkbox(
                                &mut preview.confirmed,
                                tr(
                                    lang,
                                    "Я проверил план и буду следить за нанесением",
                                    "I reviewed this plan and will monitor the run",
                                ),
                            );
                        }
                        preview.can_start()
                    }
                    Some(Err(error)) => {
                        ui.colored_label(ACCENT, error_text(lang, error).as_ref());
                        false
                    }
                    None => {
                        if session.preflight.pending() {
                            ui.small(tr(lang, "Расчёт плана…", "Planning…"));
                        }
                        false
                    }
                };
                if let Some(error) = &session.checkpoint_error {
                    ui.colored_label(
                        ACCENT,
                        format!(
                            "{}: {}",
                            tr(lang, "Чекпоинт", "Checkpoint"),
                            error_text(lang, error)
                        ),
                    );
                }
                if session.saved_checkpoint.is_some() || session.checkpoint_error.is_some() {
                    ui.horizontal_wrapped(|ui| {
                        if let Some(cp) = &session.saved_checkpoint {
                            let label = format!(
                                "{} ({}% · {}/{})",
                                tr(lang, "Продолжить", "Resume"),
                                cp.progress_percent(),
                                cp.cursor,
                                cp.total_strokes
                            );
                            if ui
                                .add_enabled(compatible && ready, egui::Button::new(label))
                                .on_hover_text(&cp.label)
                                .clicked()
                            {
                                match session.resume_checkpoint(ctx, self.generation, lang) {
                                    Ok(()) => {
                                        self.monitor.open =
                                            session.detected_editor != Some(EditorKind::TattooChair)
                                    }
                                    Err(error) => session.report(error, true),
                                }
                            }
                        }
                        if ui
                            .button(tr(lang, "Сбросить", "Discard"))
                            .on_hover_text(tr(
                                lang,
                                "Удалить сохранённый прогресс нанесения.",
                                "Delete saved painting progress.",
                            ))
                            .clicked()
                        {
                            session.discard_checkpoint(lang);
                        }
                    });
                    if session.saved_checkpoint.is_some() {
                        ui.small(if compatible {
                            tr(lang, "Перед продолжением убедитесь, что вид и холст не изменились.", "Before resuming, confirm the view and canvas are unchanged.")
                        } else {
                            tr(lang, "Для продолжения восстановите тот же эскиз, окно, рамку, палитру и кисть.", "Restore the same artwork, window, box, palette and brush to resume.")
                        });
                    }
                }
                if orbit {
                    ui.small(tr(
                        lang,
                        "Круговое нанесение меняет ракурс (включите T-позу / CyclePose, чтобы руки не закрывали рёбра). Полное покрытие не гарантировано. Сохранение - только вручную.",
                        "Orbit changes the camera view (use T-pose / CyclePose to avoid arm-ribcage occlusion). Full coverage is not guaranteed. Save manually.",
                    ));
                }
                if !touchup {
                    ui.small(tr(
                        lang,
                        "Ctrl+Shift+F9: старт · Esc: стоп",
                        "Ctrl+Shift+F9: start · Esc: stop",
                    ));
                }
                let probing = session.probe_rx.is_some() || session.pending_start_after_probe;
                ui.add_enabled_ui(ready && !probing, |ui| {
                    let btn = egui::Button::new(
                        RichText::new(if probing {
                            tr(lang, "Авто-замер кисти…", "Auto-probing brush…")
                        } else if touchup {
                            tr(lang, "Начать докраску", "Start touch-up")
                        } else if orbit {
                            tr(lang, "Круговое нанесение", "Orbit and paint")
                        } else {
                            tr(lang, "Старт", "Start")
                        })
                        .size(16.5)
                        .strong()
                        .color(widgets::BASE),
                    )
                    .fill(ACCENT)
                    .min_size(Vec2::new(ui.available_width(), 42.0));
                    if ui
                        .add(btn)
                        .on_hover_text(tr(
                            lang,
                            "После запуска переключитесь в окно нанесения за 10 секунд. Для остановки нажмите Esc.",
                            "Switch to the target window within 10 seconds of starting. Press Esc to stop.",
                        ))
                        .on_disabled_hover_text(tr(
                            lang,
                            "Проверьте захват и план. Длительное нанесение требует подтверждения.",
                            "Check the capture and plan. Long runs require confirmation.",
                        ))
                        .clicked()
                    {
                        *trigger_start = Some(touchup);
                    }
                });
                if touchup
                    && ui
                        .button(tr(lang, "Отменить докраску", "Cancel touch-up"))
                        .clicked()
                {
                    session.preflight = preflight::Preflight::default();
                }
            }

            let session = &mut self.external_paint;
            if session.exports.pending() {
                ui.small(tr(lang, "Сохраняем GIF…", "Saving GIF…"));
            }
            if let Some(gif_path) = session.last_timelapse_path.as_ref() {
                let file_name = gif_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("timelapse.gif");
                ui.horizontal_wrapped(|ui| {
                    ui.small(
                        RichText::new(format!(
                            "{}: {file_name}",
                            tr(lang, "Таймлапс сохранён", "Timelapse saved")
                        ))
                        .color(SUCCESS),
                    );
                    if ui
                        .small_button(tr(lang, "Открыть папку", "Open folder"))
                        .on_hover_ui(|ui| {
                            ui.label(gif_path.display().to_string());
                        })
                        .clicked()
                    {
                        open_in_explorer(gif_path);
                    }
                });
            }
            if session.job.is_none()
                && !session.preflight.is_touchup()
                && session.last_expected_target.is_some()
                && session.attached.is_some()
                && ui
                    .button(tr(
                        lang,
                        "Проверить перед докраской",
                        "Check before touch-up",
                    ))
                    .on_hover_text(tr(
                        lang,
                        "Сравнить площадь ячеек с прогнозом. Докраска запускается отдельно.",
                        "Check each cell against the predicted surface. Touch-up starts separately.",
                    ))
                    .clicked()
                && let Err(err) = session.verify_coverage(ctx, lang)
            {
                session.report(err, true);
            }

            if !session.message.is_empty() {
                let text = if session.error {
                    error_text(lang, &session.message)
                } else {
                    session.message.as_str().into()
                };
                ui.small(RichText::new(text.as_ref()).color(if session.error {
                    widgets::WARN
                } else {
                    MUTED
                }));
            }
        });
    }

    fn live_artwork(&mut self) -> Option<Arc<RgbaImage>> {
        if self.rendering {
            return None;
        }
        let source = self.rendered.as_ref()?.high_res.as_ref()?;
        if self.external_paint.profile.tile_repeat == 1
            && self.external_paint.profile.mural_cols == 1
            && self.external_paint.profile.mural_rows == 1
        {
            Some(Arc::clone(source))
        } else {
            Some(self.external_paint.placed_artwork(source, self.generation))
        }
    }

    fn refresh_paint_preflight(&mut self, ctx: &egui::Context) {
        let artwork = if self.external_paint.solid || self.external_paint.preflight.is_touchup() {
            None
        } else {
            self.live_artwork()
        };
        self.external_paint.update_preflight(
            ctx,
            artwork,
            self.project.quality,
            self.project.custom_radius,
            self.generation,
            self.prefs.lang,
        );
    }

    pub(super) fn start_external_painting(&mut self, ctx: &egui::Context, is_touchup: bool) {
        // Global shortcuts can arrive before the panel has seen a target or
        // project change. Revalidate the cache before consuming its approval.
        self.refresh_paint_preflight(ctx);
        let lang = self.prefs.lang;
        if !is_touchup
            && self.external_paint.should_auto_probe_on_start()
            && matches!(
                &self.external_paint.preflight.result,
                Some(Ok(preview)) if preview.can_start()
            )
        {
            let confirmed = matches!(
                &self.external_paint.preflight.result,
                Some(Ok(preview)) if preview.confirmed
            );
            self.external_paint.pending_start_confirmed = confirmed;
            self.external_paint.start_auto_probe(ctx, lang, true);
            return;
        }
        let session = &mut self.external_paint;
        let config = session.preflight.take_ready(is_touchup, lang);
        match config
            .and_then(|config| session.launch(ctx, config, self.generation, is_touchup, lang))
        {
            // A floating monitor can cover the silhouette and fail the camera
            // check before stroke one. Keep it opt-in for every chair capture.
            Ok(()) => self.monitor.open = session.detected_editor != Some(EditorKind::TattooChair),
            Err(error) => session.report(error, true),
        }
    }

    pub(super) fn external_monitor(&mut self, ctx: &egui::Context) -> bool {
        let Some(progress) = self.external_paint.progress() else {
            return false;
        };
        let lang = self.prefs.lang;
        let target = target_name(&self.external_paint.job_target_label, lang);
        let state = match progress.state {
            ExecutionState::Ready if progress.preparing => RunState::Preparing,
            ExecutionState::Ready => RunState::Idle,
            ExecutionState::Running => RunState::Running,
            ExecutionState::Paused => RunState::Paused,
            ExecutionState::Completed => RunState::Finished,
            ExecutionState::Stopped => RunState::Stopped,
        };
        let snapshot = Snapshot {
            guidance: progress.guidance(lang, target).into_owned(),
            progress: fraction(&progress),
            elapsed: progress.elapsed,
            eta: progress.orbit_fraction.is_none().then_some(progress.eta),
            color: progress
                .color
                .map(|[r, g, b, a]| Color32::from_rgba_unmultiplied(r, g, b, a)),
            region: Some(target.to_owned()),
            state,
        };
        if let Some(action) = self.monitor.show(ctx, &snapshot) {
            match action {
                Action::Pause => self.external_paint.command(Command::Pause),
                Action::Resume => self.external_paint.command(Command::ArmStartResume),
                Action::Cancel => self.external_paint.stop(),
            }
        }
        true
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_rect_drag(
    drag: RectDrag,
    pos: Pos2,
    geom: Geometry,
    sx: f32,
    sy: f32,
    to_screen: impl Fn(Pos2) -> Point,
    aspect_lock: Option<f32>,
    corners: &mut [Option<Point>; 2],
) {
    let low = geom.origin;
    let high = std::array::from_fn(|i| low[i] + geom.size[i] as i32 - 1);
    let delta = |anchor: Pos2| {
        [
            ((pos.x - anchor.x) / sx).round() as i32,
            ((pos.y - anchor.y) / sy).round() as i32,
        ]
    };
    *corners = match drag {
        RectDrag::Move {
            anchor,
            orig_first,
            orig_last,
        } => {
            let d = delta(anchor);
            let span = std::array::from_fn::<_, 2, _>(|i| {
                (orig_last[i] - orig_first[i]).clamp(0, high[i] - low[i])
            });
            let first =
                std::array::from_fn(|i| (orig_first[i] + d[i]).clamp(low[i], high[i] - span[i]));
            [
                Some(first),
                Some(std::array::from_fn(|i| first[i] + span[i])),
            ]
        }
        RectDrag::Handle {
            handle,
            anchor,
            orig_first,
            orig_last,
        } => {
            let side = match handle {
                ResizeHandle::TopLeft => [-1, -1],
                ResizeHandle::Top => [0, -1],
                ResizeHandle::TopRight => [1, -1],
                ResizeHandle::Right => [1, 0],
                ResizeHandle::BottomRight => [1, 1],
                ResizeHandle::Bottom => [0, 1],
                ResizeHandle::BottomLeft => [-1, 1],
                ResizeHandle::Left => [-1, 0],
            };
            let d = delta(anchor);
            let orig: [i32; 2] = std::array::from_fn(|i| (orig_last[i] - orig_first[i] + 1).max(1));
            let mut size: [i32; 2] = std::array::from_fn(|i| (orig[i] + side[i] * d[i]).max(1));
            let fixed = std::array::from_fn(|i| match side[i] {
                -1 => orig_last[i],
                1 => orig_first[i],
                _ => (orig_first[i] + orig_last[i]) / 2,
            });
            let ratio = aspect_lock.map(|_| orig[0] as f32 / orig[1] as f32);
            if let Some(r) = ratio {
                if side[0] == 0
                    || (side[1] != 0
                        && (size[1] - orig[1]).abs() as f32 * r > (size[0] - orig[0]).abs() as f32)
                {
                    size[0] = (size[1] as f32 * r).round() as i32;
                } else {
                    size[1] = (size[0] as f32 / r).round() as i32;
                }
            }
            anchored_box(fixed, side, size, low, high, ratio)
        }
        RectDrag::New { anchor } => {
            let a = to_screen(anchor);
            let b = to_screen(pos);
            let side = std::array::from_fn(|i| {
                if b[i] < a[i] || (a[i] == high[i] && b[i] == a[i]) {
                    -1
                } else {
                    1
                }
            });
            let mut size = std::array::from_fn(|i| (a[i] - b[i]).abs() + 1);
            if let Some(r) = aspect_lock {
                size[0] = size[0].max((size[1] as f32 * r).round() as i32);
                size[1] = (size[0] as f32 / r).round() as i32;
            }
            anchored_box(a, side, size, low, high, aspect_lock)
        }
    };
}

fn anchored_box(
    fixed: Point,
    side: Point,
    size: Point,
    low: Point,
    high: Point,
    ratio: Option<f32>,
) -> [Option<Point>; 2] {
    let available: Point = std::array::from_fn(|i| match side[i] {
        -1 => fixed[i] - low[i] + 1,
        1 => high[i] - fixed[i] + 1,
        _ => high[i] - low[i] + 1,
    });
    let size = bounded_size(size, available, ratio);
    let first = std::array::from_fn(|i| match side[i] {
        -1 => fixed[i] + 1 - size[i],
        1 => fixed[i],
        _ => (fixed[i] - (size[i] - 1) / 2).clamp(low[i], high[i] + 1 - size[i]),
    });
    [
        Some(first),
        Some(std::array::from_fn(|i| first[i] + size[i] - 1)),
    ]
}

fn bounded_size(desired: Point, available: Point, ratio: Option<f32>) -> Point {
    let min = available.map(|n| n.min(17));
    let size = if let Some(r) = ratio.filter(|r| r.is_finite() && *r > 0.0) {
        let max_w = (available[0] as f32).min(available[1] as f32 * r);
        let min_w = (min[0] as f32).max(min[1] as f32 * r).min(max_w);
        let width = (desired[0] as f32).clamp(min_w, max_w);
        [width.round() as i32, (width / r).round() as i32]
    } else {
        return std::array::from_fn(|i| desired[i].clamp(min[i], available[i]));
    };
    std::array::from_fn(|i| size[i].clamp(1, available[i]))
}

fn centered_box(
    first: Point,
    last: Point,
    size: Point,
    geom: Geometry,
    ratio: Option<f32>,
) -> [Option<Point>; 2] {
    let center = std::array::from_fn(|i| first[i] + (last[i] - first[i]) / 2);
    let high = std::array::from_fn(|i| geom.origin[i] + geom.size[i] as i32 - 1);
    anchored_box(center, [0; 2], size, geom.origin, high, ratio)
}

fn rect_corners(rect: PixelRect, origin: Point) -> [Option<Point>; 2] {
    [
        Some([origin[0] + rect.left as i32, origin[1] + rect.top as i32]),
        Some([
            origin[0] + rect.right as i32 - 1,
            origin[1] + rect.bottom as i32 - 1,
        ]),
    ]
}

fn sign_box_needs_snap(corners: [Option<Point>; 2], sign_corners: [Option<Point>; 2]) -> bool {
    match (corners, sign_corners) {
        ([Some(a), Some(b)], [Some(sa), Some(sb)]) => {
            a[0] + 8 < sa[0] || a[1] + 8 < sa[1] || b[0] > sb[0] + 8 || b[1] > sb[1] + 8
        }
        _ => false,
    }
}

fn target_name(label: &str, lang: Lang) -> &str {
    match label {
        "" | "External window" => tr(lang, "Внешнее окно", "External window"),
        _ => label,
    }
}

fn preferred_window(
    windows: &[WindowCandidate],
    previous: Option<&WindowCandidate>,
) -> Option<isize> {
    // An HWND can be reused after a window closes. Never silently switch to a
    // different process just because it inherited the selected window's handle.
    if let Some(old) = previous
        && windows
            .iter()
            .any(|w| w.hwnd == old.hwnd && w.kind == old.kind && w.process_name == old.process_name)
    {
        return Some(old.hwnd);
    }
    windows
        .iter()
        .find(|w| w.kind == TargetKind::Rust)
        .map(|w| w.hwnd)
}

fn no_body_message(lang: Lang) -> &'static str {
    tr(
        lang,
        "Силуэт не найден. Обновите кадр с контрастным ракурсом и зафиксируйте маску перед покраской.",
        "No silhouette detected. Capture a higher-contrast view and lock the silhouette before painting.",
    )
}

fn clip_overlay(
    mut image: RgbaImage,
    canvas: PixelRect,
    mask: Option<&Mask>,
    threshold: u8,
) -> RgbaImage {
    let (w, h) = image.dimensions();
    let sample = |i, span, n| ((2 * i + 1) * span / (2 * n)) as i32;
    for (x, y, p) in image.enumerate_pixels_mut() {
        if p[3] < threshold
            || mask.is_some_and(|mask| {
                !mask.at_screen([
                    canvas.left as i32 + sample(x, canvas.width(), w),
                    canvas.top as i32 + sample(y, canvas.height(), h),
                ])
            })
        {
            *p = Rgba([0; 4]);
        } else {
            p[3] = 255;
        }
    }
    image
}

pub(super) fn apply_mural_and_tile(
    image: &RgbaImage,
    tile_repeat: u8,
    mural_cols: u8,
    mural_rows: u8,
    mural_tile: usize,
) -> RgbaImage {
    let tiled = tile_artwork(image, tile_repeat);
    let cols = mural_cols.clamp(1, 3);
    let rows = mural_rows.clamp(1, 3);
    if cols <= 1 && rows <= 1 {
        return tiled;
    }
    let total = usize::from(cols) * usize::from(rows);
    let idx = mural_tile.min(total.saturating_sub(1));
    let tile_col = (idx % usize::from(cols)) as u8;
    let tile_row = (idx / usize::from(cols)) as u8;
    creative::split_mural_tile(&tiled, cols, rows, tile_col, tile_row)
}

pub(super) fn format_eta(seconds: f64, lang: Lang) -> String {
    let total_secs = if seconds.is_finite() && seconds > 0.0 {
        seconds.round() as u64
    } else {
        0
    };
    if total_secs < 60 {
        return format!("~{total_secs} {}", tr(lang, "с", "s"));
    }
    if total_secs < 3600 {
        let mins = total_secs / 60;
        let secs = total_secs % 60;
        if secs == 0 {
            return format!("~{mins} {}", tr(lang, "м", "m"));
        }
        return format!(
            "~{mins} {} {secs} {}",
            tr(lang, "м", "m"),
            tr(lang, "с", "s")
        );
    }
    let hours = total_secs / 3600;
    let mins = (total_secs % 3600) / 60;
    format!(
        "~{hours} {} {mins} {}",
        tr(lang, "ч", "h"),
        tr(lang, "м", "m")
    )
}

fn artwork_signature(image: &RgbaImage) -> u64 {
    let mut hasher = DefaultHasher::new();
    image.dimensions().hash(&mut hasher);
    image.as_raw().hash(&mut hasher);
    hasher.finish()
}

fn detect_brush_slot1(
    image: &RgbaImage,
    bucket: PixelPoint,
    sidebar_x: u32,
    slider_top: Option<u32>,
) -> Option<PixelPoint> {
    let (w, h) = image.dimensions();
    let region_left = sidebar_x.min(w);
    let region_bottom = slider_top.unwrap_or(h * 35 / 100).min(h);
    let y0 = bucket.y.saturating_sub(48);
    let y1 = (bucket.y + 48).min(region_bottom);
    if bucket.x <= region_left + 40 || y1 <= y0 + 8 {
        return None;
    }
    // Sample the same horizontal toolbar row for the leftmost tool icon before Bucket (#5).
    let mut bg_bins = [0_u32; 256];
    for y in (y0..y1).step_by(4) {
        for x in (region_left..bucket.x).step_by(8) {
            let p = image.get_pixel(x, y).0;
            if p[3] >= 224 {
                let luma = ((u16::from(p[0]) + u16::from(p[1]) + u16::from(p[2])) / 3) as usize;
                bg_bins[luma] += 1;
            }
        }
    }
    let bg_luma = bg_bins
        .iter()
        .enumerate()
        .max_by_key(|(_, c)| *c)
        .map_or(40_i32, |(idx, _)| idx as i32);

    let mut active_cols = vec![false; (bucket.x - region_left) as usize];
    for (idx, flag) in active_cols.iter_mut().enumerate() {
        let x = region_left + idx as u32;
        let mut hits = 0_u32;
        for y in bucket.y.saturating_sub(14)..=(bucket.y + 14).min(y1 - 1) {
            let p = image.get_pixel(x, y).0;
            if p[3] >= 224 {
                let luma = (i32::from(p[0]) + i32::from(p[1]) + i32::from(p[2])) / 3;
                if (luma - bg_luma).abs() > 18 {
                    hits += 1;
                }
            }
        }
        *flag = hits >= 6;
    }

    let mut spans = Vec::new();
    let mut i = 0;
    while i < active_cols.len() {
        if !active_cols[i] {
            i += 1;
            continue;
        }
        let start = i;
        while i < active_cols.len() && active_cols[i] {
            i += 1;
        }
        if i - start >= 8 {
            let cx = region_left + ((start + i) / 2) as u32;
            spans.push(cx);
        }
    }
    spans.first().map(|&cx| PixelPoint::new(cx, bucket.y))
}

fn open_in_explorer(path: &std::path::Path) {
    #[cfg(windows)]
    {
        if path.exists() {
            let _ = std::process::Command::new("explorer")
                .arg(format!("/select,{}", path.display()))
                .spawn();
        } else if let Some(parent) = path.parent() {
            let _ = std::process::Command::new("explorer").arg(parent).spawn();
        }
    }
    #[cfg(not(windows))]
    {
        let _ = path;
    }
}

fn tile_artwork(image: &RgbaImage, repeat: u8) -> RgbaImage {
    let n = repeat.clamp(1, 3);
    if n <= 1 || image.width() == 0 || image.height() == 0 {
        return image.clone();
    }
    let tile_side = (480 / u32::from(n)).max(64);
    let scale = (tile_side as f32 / image.width().max(image.height()) as f32).min(1.0);
    let tw = ((image.width() as f32 * scale).round() as u32).max(1);
    let th = ((image.height() as f32 * scale).round() as u32).max(1);
    let tile = if tw == image.width() && th == image.height() {
        image.clone()
    } else {
        image::imageops::resize(image, tw, th, FilterType::Triangle)
    };
    let mut out = RgbaImage::new(tw * u32::from(n), th * u32::from(n));
    for ry in 0..u32::from(n) {
        for rx in 0..u32::from(n) {
            image::imageops::overlay(&mut out, &tile, i64::from(rx * tw), i64::from(ry * th));
        }
    }
    out
}

fn validate_editor(kind: TargetKind, editor: Option<EditorKind>, lang: Lang) -> Result<(), String> {
    if kind == TargetKind::Rust && editor.is_none() {
        return Err(tr(
            lang,
            "Редактор Rust не распознан. Откройте редактор и повторите захват.",
            "Rust editor not detected. Open the editor and capture the window again.",
        )
        .into());
    }
    Ok(())
}

fn plan_detail(
    quality: Quality,
    custom: u8,
    sign: bool,
    orbit: bool,
    multi: bool,
) -> Result<(Quality, u8), wipeink_core::plan::PlanError> {
    Ok(if !multi {
        (Quality::Custom, 0)
    } else if orbit {
        (Quality::Custom, 4)
    } else if sign {
        // Fast normally discards short detail runs, leaving visible wood.
        (Quality::Custom, quality.lossless_radius(custom)?)
    } else {
        (quality, custom)
    })
}

fn show_body_controls(editor: Option<EditorKind>) -> bool {
    editor != Some(EditorKind::SignEditor)
}

fn quality_label(quality: Quality, lang: Lang) -> &'static str {
    match (quality, lang) {
        (Quality::Turbo, Lang::Ru) => "Турбо",
        (Quality::Fast, Lang::Ru) => "Быстрая",
        (Quality::Balanced, Lang::Ru) => "Сбалансированная",
        (Quality::HighQuality, Lang::Ru) => "Высокая",
        (Quality::UltraDetail, Lang::Ru) => "Максимум",
        (Quality::Custom, Lang::Ru) => "Своя",
        (_, Lang::En) => quality.label(),
    }
}

impl Verification {
    fn show(&self, ui: &mut Ui, lang: Lang) {
        ui.strong(format!(
            "{}: {:.1}% ({} / {})",
            tr(lang, "Совпадение по площади ячеек", "Cell area match"),
            self.coverage * 100.0,
            self.matched_pixels,
            self.target_pixels
        ));
        if self.gaps > 0 {
            ui.colored_label(
                Color32::from_rgb(255, 114, 173),
                format!(
                    "{}: {}",
                    tr(lang, "К докраске", "Touch-up candidates"),
                    self.gaps
                ),
            );
        }
        let review = self.target_pixels - self.matched_pixels - self.gaps;
        if review > 0 {
            ui.colored_label(
                widgets::WARN,
                format!(
                    "{}: {review}. {}",
                    tr(lang, "Проверить вручную", "Review"),
                    tr(
                        lang,
                        "Проверьте цвет, освещение и ракурс. Эти ячейки не будут докрашены.",
                        "Check color, lighting and camera. These cells are excluded from touch-up.",
                    )
                ),
            );
        }
        let w = ui.available_width().clamp(1.0, 320.0);
        let res = self.overlay_tex.resolution_vec2();
        let h = (w * res.y / res.x.max(1.0)).clamp(70.0, 180.0);
        widgets::preview(
            ui,
            Some(&self.overlay_tex),
            egui::vec2(w, h),
            "",
            egui::Sense::hover(),
        );
    }
}

fn progress_label(progress: &Progress, lang: Lang) -> String {
    let label = progress.label(lang);
    if progress.orbit_fraction.is_some() {
        format!(
            "{label} · {}: {}",
            tr(lang, "Штрихов", "Strokes"),
            progress.sent
        )
    } else {
        format!("{label}: {} / {}", progress.sent, progress.total)
    }
}

fn fraction(progress: &Progress) -> f32 {
    if let Some(fraction) = progress.orbit_fraction {
        fraction
    } else if progress.total == 0 {
        0.0
    } else {
        progress.sent as f32 / progress.total as f32
    }
}

fn calibration_path() -> Option<PathBuf> {
    app_data_dir().map(|dir| dir.join(CALIBRATION_FILE))
}

#[cfg(test)]
mod tests {
    use super::*;
    use wipeink_core::art;
    use wipeink_core::external::{self, BodyMask, MaskSpace, PrepareOptions};

    #[test]
    fn rust_requires_a_detected_editor_even_with_manual_calibration() {
        assert!(validate_editor(TargetKind::Rust, None, Lang::En).is_err());
        assert!(validate_editor(TargetKind::Rust, Some(EditorKind::SignEditor), Lang::En).is_ok());
        assert!(validate_editor(TargetKind::Rust, Some(EditorKind::TattooChair), Lang::Ru).is_ok());
        assert!(validate_editor(TargetKind::Paint, None, Lang::En).is_ok());
        assert!(validate_editor(TargetKind::Custom, None, Lang::Ru).is_ok());
    }

    #[test]
    fn fast_sign_keeps_sparse_detail_and_orbit_uses_a_nonzero_slider_position() {
        let swatches = [
            Swatch {
                point: [400, 8],
                color: [10, 130, 38],
            },
            Swatch {
                point: [400, 40],
                color: [50, 36, 25],
            },
        ];
        let canvas = Canvas {
            first: [0, 0],
            last: [320, 540],
        };
        let mut profile = CalibrationProfile {
            editor_kind: Some(EditorKind::SignEditor),
            slider_track: Some([[400, 170], [580, 170]]),
            ..Default::default()
        };
        let mut strokes = Vec::new();
        let image = RgbaImage::from_fn(160, 270, |x, y| {
            let [r, g, b] =
                swatches[usize::from((x / 9 + y / 11) % 2 == 1 || (x + 3 * y) % 53 == 0)].color;
            Rgba([r, g, b, 255])
        });
        for orbit in [false, true] {
            if orbit {
                profile.editor_kind = Some(EditorKind::TattooChair);
            }
            let pitch = profile.grid_pitch(1080, orbit);
            let (quality, radius) = plan_detail(
                if orbit {
                    Quality::UltraDetail
                } else {
                    Quality::Fast
                },
                0,
                !orbit,
                orbit,
                true,
            )
            .unwrap();
            let mut opts = PrepareOptions::new(canvas, pitch, &swatches, Mode::Artwork, radius);
            opts.artwork_fit = ArtworkFit::Stretch;
            opts.quality = quality;
            opts.overlap = OVERLAP;
            opts.brush_range = Some(BrushRange {
                min_diameter_px: 2.0,
                max_diameter_px: 32.0,
            });
            let output = external::prepare_with_options(Some(&image), &opts).unwrap();
            let ratio = output.slider_ratio_with_overlap(0, OVERLAP).unwrap();
            assert!(ratio > 0. && ratio < 1.);
            assert_eq!(
                output.plan.metrics.painted_pixels,
                output.plan.metrics.reference_pixels
            );
            strokes.push(output.plan.strokes.len());
        }
        assert!(strokes[1] < strokes[0]);
    }

    #[test]
    fn detailed_square_sign_keeps_minimum_size_and_respects_the_texture_limit() {
        let mut p = CalibrationProfile {
            editor_kind: Some(EditorKind::SignEditor),
            slider_track: Some([[120, 10], [306, 10]]),
            ..CalibrationProfile::default()
        };
        let canvas = Canvas {
            first: [10, 10],
            last: [294, 367],
        };
        let grid =
            |p: &CalibrationProfile, quality| p.canvas_grid(1080, false, Some(canvas), quality);
        assert_eq!(grid(&p, Quality::HighQuality), (1, 1.0));
        assert_eq!(grid(&p, Quality::UltraDetail), (1, 1.0));
        assert_eq!(grid(&p, Quality::Fast), (2, 1.0));
        p.prefer_square_brush = false;
        assert_eq!(grid(&p, Quality::HighQuality), (2, OVERLAP));
        p.prefer_square_brush = true;
        p.native_canvas_preset = NativeCanvasPreset::Neon128;
        assert_eq!(grid(&p, Quality::HighQuality), (3, 1.0));
        let one_spare = Canvas {
            first: [0, 0],
            last: [256, 256],
        };
        assert_eq!(
            p.canvas_grid(1080, false, Some(one_spare), Quality::HighQuality),
            (2, 1.0)
        );
        p.native_canvas_preset = NativeCanvasPreset::Auto;
        p.slider_min_px = 1.33;
        assert_eq!(grid(&p, Quality::HighQuality), (2, 1.0));
        assert!(!p.accepts_pitch(1, 1.0));
        assert!(p.accepts_pitch(p.brush_max_px, 1.0));
        assert!(!p.accepts_pitch(p.brush_max_px, OVERLAP));
    }

    #[test]
    fn sign_editor_excludes_body_controls_and_uses_the_single_view_grid() {
        assert!(!show_body_controls(Some(EditorKind::SignEditor)));
        assert!(show_body_controls(Some(EditorKind::TattooChair)));
        let profile = CalibrationProfile {
            editor_kind: Some(EditorKind::SignEditor),
            brush_min_px: 3,
            brush_max_px: 100,
            slider_track: Some([[120, 10], [306, 10]]),
            ..CalibrationProfile::default()
        };
        assert_eq!(profile.grid_pitch(1080, false), 2);
        let orbit_pitch = profile.grid_pitch(1080, true);
        assert!(orbit_pitch > profile.grid_pitch(1080, false));
        assert!(profile.accepts_pitch(orbit_pitch, OVERLAP));
    }

    #[test]
    fn window_refresh_never_defaults_to_an_overlay_or_reused_handle() {
        let window = |hwnd, kind, name: &str| WindowCandidate {
            hwnd,
            kind,
            title: name.into(),
            process_name: name.into(),
            size: [800, 600],
        };
        let paint = window(1, TargetKind::Paint, "Paint");
        let windows = [
            window(2, TargetKind::Custom, "Overlay"),
            window(1, TargetKind::Paint, "Paint"),
            window(3, TargetKind::Rust, "Rust"),
        ];
        assert_eq!(preferred_window(&windows[..2], None), None);
        assert_eq!(preferred_window(&windows, None), Some(3));
        assert_eq!(preferred_window(&windows, Some(&paint)), Some(1));
        let closed = window(2, TargetKind::Custom, "Notes");
        assert_eq!(preferred_window(&windows[..2], Some(&closed)), None);
        assert_eq!(preferred_window(&windows, Some(&closed)), Some(3));
    }

    fn synthetic_rust_skin_deep_frame() -> (RgbaImage, Vec<[u8; 3]>) {
        let mut img = RgbaImage::from_pixel(1920, 1080, Rgba([59, 56, 49, 255]));

        // Draw character silhouette on left viewport (0..1440):
        // Head: y 110..260, x 580..700 (w=120)
        // Neck: y 260..320, x 610..670 (w=60)
        // Torso/chest: y 320..680, x 480..800 (w=320)
        // Legs: y 680..980, two columns 500..600 and 680..780
        let skin = Rgba([196, 152, 122, 255]);
        let fill_rect = |im: &mut RgbaImage, x0: u32, y0: u32, x1: u32, y1: u32, c: Rgba<u8>| {
            for y in y0..y1 {
                for x in x0..x1 {
                    im.put_pixel(x, y, c);
                }
            }
        };
        fill_rect(&mut img, 580, 110, 700, 260, skin);
        fill_rect(&mut img, 610, 260, 670, 320, skin);
        fill_rect(&mut img, 480, 320, 800, 680, skin);
        fill_rect(&mut img, 500, 680, 600, 980, skin);
        fill_rect(&mut img, 680, 680, 780, 980, skin);

        // Right sidebar dark panel (x = 1440..1920)
        fill_rect(&mut img, 1440, 0, 1920, 1080, Rgba([38, 36, 32, 255]));

        // 37x24 green header icon at (1870, 161) - must be ignored by detect_brush_slider!
        fill_rect(&mut img, 1870, 161, 1907, 185, Rgba([82, 168, 56, 255]));

        // 3 stacked sliders (РАЗМЕР, ИНТЕРВАЛ, ПРОЗРАЧНОСТЬ) at x=1490..1870 (w=380), h=18
        let track_bg = Rgba([52, 50, 45, 255]);
        let green_fill = Rgba([96, 178, 56, 255]);
        for (sy, fill_w) in [(260u32, 120u32), (315, 200), (370, 320)] {
            fill_rect(&mut img, 1490, sy, 1870, sy + 18, track_bg);
            fill_rect(&mut img, 1490, sy, 1490 + fill_w, sy + 18, green_fill);
        }

        // 4x8 swatches grid below sliders: x=1490.., y=460..
        let mut colors = Vec::new();
        for r in 0..8u32 {
            for c in 0..4u32 {
                let idx = r * 4 + c;
                let rgb = [
                    ((idx * 37 + 20) % 230 + 20) as u8,
                    ((idx * 67 + 50) % 210 + 25) as u8,
                    ((idx * 97 + 80) % 220 + 15) as u8,
                ];
                colors.push(rgb);
                let sx = 1495 + c * 88;
                let sy = 460 + r * 62;
                fill_rect(
                    &mut img,
                    sx,
                    sy,
                    sx + 74,
                    sy + 48,
                    Rgba([rgb[0], rgb[1], rgb[2], 255]),
                );
            }
        }
        (img, colors)
    }

    #[test]
    fn resolution_scaled_defaults_work_out_of_the_box_without_manual_probe() {
        let mut profile = CalibrationProfile {
            slider_track: Some([[1648, 284], [1835, 284]]),
            ..Default::default()
        };

        // Sign Editor 1080p: 3..100 px range (1.0..100.0 slider intercept), pitch 2, opacity 255.
        profile.editor_kind = Some(EditorKind::SignEditor);
        profile.apply_editor_calibration(EditorKind::SignEditor, [1920, 1080], 96);
        assert!(!profile.is_fixed_brush());
        assert_eq!(profile.brush_min_px, 3);
        assert_eq!(profile.brush_max_px, 100);
        assert_eq!(profile.ink_opacity(), 255);
        assert_eq!(profile.skin_tint(), 0);
        assert_eq!(profile.grid_pitch(1080, false), 2);
        assert!(profile.accepts_pitch(2, 1.0));

        // 1440p scales proportionally (~1.333x).
        profile.apply_editor_calibration(EditorKind::SignEditor, [2560, 1440], 96);
        assert!(profile.brush_max_px >= 130);
        assert!(profile.brush_min_px >= 4);

        // Tattoo Chair 1080p: fixed 4x4 px brush, real skin opacity 153 + skin_tint 166.
        profile.editor_kind = Some(EditorKind::TattooChair);
        profile.apply_editor_calibration(EditorKind::TattooChair, [1920, 1080], 96);
        assert!(profile.is_fixed_brush());
        assert_eq!(profile.brush_min_px, 4);
        assert_eq!(profile.brush_max_px, 4);
        assert_eq!(profile.ink_opacity(), 153);
        assert_eq!(profile.skin_tint(), 166);
        assert_eq!(profile.grid_pitch(1080, false), 2);
        assert_eq!(
            profile.grid_pitch(1080, true),
            profile.grid_pitch(1080, false)
        );
        assert!(profile.accepts_pitch(2, 1.0));
        assert!(profile.accepts_pitch(3, 1.0));
    }

    #[test]
    fn failed_probe_revokes_pending_start_and_long_run_confirmation() {
        for disconnected in [true, false] {
            let mut paint = ExternalPaint::new(
                CalibrationProfile::default(),
                Arc::new(AtomicBool::new(false)),
                TimelapseExports::default(),
            );
            let (tx, rx) = mpsc::channel();
            paint.probe_rx = Some(rx);
            paint.pending_start_after_probe = true;
            paint.pending_start_confirmed = true;
            paint.hotkey_start_requested = true;
            if !disconnected {
                tx.send(Err("Unconfirmed Undo.".into())).unwrap();
            }
            drop(tx);
            paint.tick(&egui::Context::default(), 0, Lang::En);
            assert!(!paint.hotkey_start_requested && !paint.pending_start_after_probe);
            assert!(!paint.pending_start_confirmed && paint.error);
            assert!(paint.message.contains("recapture"));
        }
    }

    #[test]
    fn chair_geometry_keeps_physical_palette_centers_and_drops_stale_dpi_bindings() {
        let (original, palette) = synthetic_rust_skin_deep_frame();
        let mut p = CalibrationProfile {
            editor_kind: Some(EditorKind::TattooChair),
            ..Default::default()
        };
        let mut geometry = Geometry {
            origin: [0; 2],
            size: [1920, 1080],
            dpi: 96,
        };
        let display = DisplaySettings::default();
        p.bind_geometry(geometry, false, display);
        p.corners = [Some([400, 200]), Some([960, 820])];
        p.slider_track = Some([[1490, 260], [1869, 260]]);
        let frame = image::imageops::resize(&original, 2560, 1440, FilterType::Nearest);
        let detected = vision::detect_rust_palette(&frame).unwrap();
        let slider = vision::detect_brush_slider(&frame).unwrap();
        let scale = |px: i32| (px * 4 + 1) / 3;
        assert!(slider.track_start.y.round() as i32 >= scale(260));
        assert!(slider.track_start.y.round() as i32 <= scale(278));
        geometry.size = [2560, 1440];
        geometry.origin = [-2560, -96];
        for dpi in [96, 120, 144] {
            geometry.dpi = dpi;
            assert!(p.bind_geometry(geometry, false, display));
            assert_eq!(p.corners, [None; 2]);
            assert!(p.slider_track.is_none() && p.swatches.is_empty());
            p.apply_editor_calibration(EditorKind::TattooChair, geometry.size, dpi);
            assert!(!p.is_probed_for(EditorKind::TattooChair, geometry.size, dpi));
            let swatches = detected.to_external_swatches(geometry.origin);
            assert_eq!(swatches.len(), 32);
            for (i, s) in swatches.iter().enumerate() {
                let col = i as i32 % 4;
                let row = i as i32 / 4;
                let goal = [
                    geometry.origin[0] + scale(1495 + 88 * col + 37),
                    geometry.origin[1] + scale(460 + 62 * row + 24),
                ];
                assert!(
                    s.point[0].abs_diff(goal[0]) <= 1 && s.point[1].abs_diff(goal[1]) <= 1,
                    "swatch {i}: {:?}, expected {goal:?}",
                    s.point
                );
                assert_eq!(s.color, palette[i]);
            }
            p.swatches = swatches.into_iter().map(SavedSwatch::from).collect();
            p.corners = [Some([-1900, 122]), Some([-1200, 815])];
            p.slider_track = Some([[-570, 255], [-68, 255]]);
            assert_eq!(p.fixed_nib(), Some(5));
            assert!(!p.measured_fixed(geometry));
            assert_eq!(
                p.canvas_grid(1440, false, None, Quality::Balanced),
                (2, 1.0)
            );
            p.record_editor_calibration(EditorKind::TattooChair, geometry.size, dpi, true);
            p = serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
            assert!(p.is_probed_for(EditorKind::TattooChair, geometry.size, dpi));
            assert!(p.measured_fixed(geometry));
            assert!(!p.bind_geometry(geometry, false, display));
        }
        let first = p.swatches[0].point;
        geometry.origin[0] += 100;
        assert!(!p.bind_geometry(geometry, false, display));
        assert_eq!(p.swatches[0].point, [first[0] + 100, first[1]]);
        assert_eq!(p.corners[0], Some([-1800, 122]));
        assert!(p.bind_geometry(geometry, true, display));
        assert!(p.swatches.is_empty() && p.corners == [None; 2]);
    }

    #[test]
    fn changing_hdr_or_white_level_never_reuses_other_display_samples() {
        let mut profile = CalibrationProfile {
            editor_kind: Some(EditorKind::TattooChair),
            ..Default::default()
        };
        let g = Geometry {
            origin: [0; 2],
            size: [2560, 1440],
            dpi: 96,
        };
        let editor = EditorKind::TattooChair;
        let modes = [
            ([1, 0, 2], None, 4),
            ([1, 0, 2], Some(3000), 5),
            ([1, 0, 2], Some(1500), 6),
            ([1, 0, 3], Some(1500), 7),
            ([2, 0, 3], Some(1500), 8),
            ([2, 0, 3], None, 9),
        ];
        for (output, white, px) in modes {
            let display = DisplaySettings {
                display_output: Some(output),
                sdr_white_level: white,
            };
            assert!(profile.bind_geometry(g, false, display));
            assert!(profile.swatches.is_empty() && profile.slider_track.is_none());
            assert!(!profile.is_probed_for(editor, g.size, g.dpi));
            profile.brush_min_px = px;
            profile.brush_max_px = px;
            profile.record_editor_calibration(editor, g.size, g.dpi, true);
            profile.swatches.push(SavedSwatch {
                point: [100, 100],
                color: [72, 81, 93],
            });
            profile.slider_track = Some([[10, 10], [300, 10]]);
        }
        let mut restored: CalibrationProfile =
            serde_json::from_slice(&serde_json::to_vec(&profile).unwrap()).unwrap();
        for (output, white, px) in modes {
            let display = DisplaySettings {
                display_output: Some(output),
                sdr_white_level: white,
            };
            assert!(restored.bind_geometry(g, false, display));
            restored.apply_editor_calibration(editor, g.size, g.dpi);
            assert_eq!(restored.fixed_nib(), Some(px));
            assert!(restored.measured_fixed(g));
        }
    }

    #[test]
    fn verification_panel_keeps_review_warning_and_touchup_candidates_visible_at_high_dpi() {
        for lang in [Lang::Ru, Lang::En] {
            let ctx = egui::Context::default();
            widgets::theme(&ctx);
            let overlay = RgbaImage::from_pixel(32, 24, Rgba([255, 190, 62, 210]));
            let report = Verification {
                target_pixels: 100,
                matched_pixels: 67,
                gaps: 5,
                coverage: 0.67,
                overlay_tex: widgets::upload(&ctx, "comparison", &overlay),
            };
            let mut active = Progress::default();
            active.state = ExecutionState::Running;
            active.preparing = false;
            active.sent = 423;
            active.total = 424;
            active.orbit_fraction = Some(0.25);
            let label = progress_label(&active, lang);
            assert!(label.contains("423") && !label.contains("424"));
            for scale in [1.0, 1.25, 1.5] {
                let mut input = egui::RawInput::default();
                input
                    .viewports
                    .get_mut(&egui::ViewportId::ROOT)
                    .unwrap()
                    .native_pixels_per_point = Some(scale);
                input.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(340.0, 520.0)));
                let output = ctx.run_ui(input, |ui| {
                    ui.add(egui::ProgressBar::new(fraction(&active)).text(&label));
                    report.show(ui, lang);
                });
                let mut warning = false;
                let mut candidates = false;
                for item in &output.shapes {
                    if let egui::Shape::Text(text) = &item.shape {
                        let content = text.galley.text();
                        if content.contains("28") || content.contains(": 5") {
                            warning |= content.contains("28");
                            candidates |= content.contains(": 5");
                            let bounds = Rect::from_min_size(text.pos, text.galley.size());
                            println!("{lang:?} @ {scale}x {bounds:?} {content}");
                            assert!(
                                item.clip_rect.expand(1.0).contains_rect(bounds),
                                "{bounds:?}"
                            );
                        }
                    }
                }
                assert!(warning && candidates);
                assert_eq!(output.pixels_per_point, scale);
                output.drop_without_applying_deltas();
            }
        }
    }

    #[test]
    fn reopening_a_profile_preserves_saved_editor_calibration_across_restarts() {
        let mut profile = CalibrationProfile {
            editor_kind: Some(EditorKind::SignEditor),
            slider_track: Some([[1648, 284], [1835, 284]]),
            slider_min_px: 1.0,
            brush_min_px: 3,
            brush_max_px: 102,
            opacity: 215,
            ..Default::default()
        };
        profile.record_editor_calibration(EditorKind::SignEditor, [1920, 1080], 96, true);
        let reopened: CalibrationProfile =
            serde_json::from_slice(&serde_json::to_vec(&profile).unwrap()).unwrap();
        assert!(reopened.is_probed_for(EditorKind::SignEditor, [1920, 1080], 96));

        let mut restored = reopened;
        restored.apply_editor_calibration(EditorKind::SignEditor, [1920, 1080], 96);
        assert_eq!(restored.brush_min_px, 3);
        assert_eq!(restored.brush_max_px, 102);
        assert_eq!(restored.opacity, 215);
        assert!(restored.auto_probe_on_start);
    }

    #[test]
    fn sign_box_snaps_when_old_vertical_tattoo_box_extends_outside_sign_canvas() {
        let sign = rect_corners(PixelRect::new(422, 372, 1070, 704), [0, 0]);
        let old_vertical_tattoo = [Some([520, 210]), Some([845, 850])];
        assert!(sign_box_needs_snap(old_vertical_tattoo, sign));
        let sub_box_inside = [Some([480, 400]), Some([900, 660])];
        assert!(!sign_box_needs_snap(sub_box_inside, sign));
    }

    #[test]
    fn calibration_profile_roundtrip_and_migration_discards_narrow_slider() {
        let mut profile = CalibrationProfile {
            origin: Some([100, 50]),
            size: Some([1920, 1080]),
            corners: [Some([110, 60]), Some([1800, 1020])],
            swatches: vec![SavedSwatch {
                point: [1500, 400],
                color: [220, 80, 40],
            }],
            // The infamous 37px green header icon bug
            slider_track: Some([[1870, 173], [1907, 173]]),
            brush_points: [Some([1400, 220]), None],
            brush_min_px: 2,
            brush_max_px: 48,
            use_multi_brush: true,
            coarse_radius: 6,
            speed: SavedSpeed::Turbo,
            body_mask: true,
            alpha_threshold: 96,
            dither: true,
            verify_swatches: false,
            tile_repeat: 1,
            ..CalibrationProfile::default()
        };
        profile.sanitize();
        assert!(
            profile.slider_track.is_none(),
            "37px header icon slider must be discarded on migration"
        );

        // Valid wide slider is kept
        profile.slider_track = Some([[1490, 269], [1870, 269]]);
        profile.sanitize();
        assert!(profile.slider_track.is_some());

        let json = serde_json::to_vec(&profile).unwrap();
        let mut decoded: CalibrationProfile = serde_json::from_slice(&json).unwrap();
        decoded.sanitize();
        assert_eq!(decoded.slider_track, profile.slider_track);

        decoded.shift_by(10, -20);
        assert_eq!(decoded.corners, [Some([120, 40]), Some([1810, 1000])]);
        assert_eq!(decoded.swatches[0].point, [1510, 380]);
        assert_eq!(decoded.slider_track, Some([[1500, 249], [1880, 249]]));
    }

    #[test]
    fn end_to_end_rust_skin_deep_pipeline_detection_placement_and_multibrush_strokes() {
        let (frame, expected_colors) = synthetic_rust_skin_deep_frame();

        // 1. 32/32 palette detection
        let rust_pal = vision::detect_rust_palette(&frame).expect("Rust palette must be detected");
        assert_eq!(rust_pal.swatches.len(), 32);
        let ext_swatches = rust_pal.to_external_swatches([0, 0]);
        assert_eq!(ext_swatches.len(), 32);

        // 2. РАЗМЕР slider detection (width >= 150, ignoring 37px icon at 1870,161)
        let slider = vision::detect_brush_slider(&frame).expect("RAZMER slider must be detected");
        let slider_w = (slider.track_end.x - slider.track_start.x).abs();
        assert!(
            slider_w >= 150.0,
            "detected slider width {slider_w} should be >= 150 and ignore 37px icon"
        );
        assert!(
            slider.track_start.y < 290.0,
            "topmost RAZMER slider should win, got y={}",
            slider.track_start.y
        );

        // 3. suggest_body_placement lands on torso (not head/lips and not full screen)
        let sidebar_x = rust_pal.detection.bounds.left;
        let torso = vision::suggest_body_placement(&frame, Some(sidebar_x))
            .expect("suggest_body_placement must find torso");
        assert!(
            torso.top >= 260,
            "torso placement top {} should skip head",
            torso.top
        );
        assert!(
            torso.right <= sidebar_x,
            "torso placement right {} must stay left of sidebar {}",
            torso.right,
            sidebar_x
        );
        assert!(
            (torso.width() as f32) < 0.65 * 1920.0 && (torso.height() as f32) < 0.75 * 1080.0,
            "torso placement must not cover full screen"
        );

        // 4. Body mask + prepare_with_options full-res multi-brush strokes inside torso
        let mask = vision::detect_body_silhouette(&frame, Some(sidebar_x)).unwrap();
        let mut artwork = RgbaImage::new(200, 200);
        let c0 = expected_colors[0];
        let c1 = expected_colors[5];
        for y in 15..185 {
            for x in 15..185 {
                let col = if x < 100 { c0 } else { c1 };
                artwork.put_pixel(x, y, Rgba([col[0], col[1], col[2], 255]));
            }
        }

        let canvas = Canvas {
            first: [torso.left as i32, torso.top as i32],
            last: [torso.right as i32 - 1, torso.bottom as i32 - 1],
        };
        let mut opts = PrepareOptions::new(canvas, 2, &ext_swatches, Mode::Artwork, 4);
        opts.quality = Quality::Balanced;
        opts.brush_range = Some(BrushRange {
            min_diameter_px: 2.0,
            max_diameter_px: 32.0,
        });
        opts.body_mask = Some(BodyMask {
            mask: &mask,
            space: MaskSpace::Capture { origin: [0; 2] },
        });

        let prepared = external::prepare_with_options(Some(&artwork), &opts)
            .expect("prepare_with_options must succeed");
        assert!(!prepared.plan.strokes.is_empty());
        assert!(
            prepared.brush_radii().len() >= 2,
            "multi-brush should plan at least 2 brush sizes, got {:?}",
            prepared.brush_radii()
        );
        for stroke in &prepared.plan.strokes {
            let [p_start, p_end] = prepared.mapping.screen_stroke(stroke).unwrap();
            assert!(
                p_start[0] >= canvas.first[0]
                    && p_start[0] <= canvas.last[0]
                    && p_start[1] >= canvas.first[1]
                    && p_start[1] <= canvas.last[1],
                "stroke start {p_start:?} outside torso canvas {canvas:?}"
            );
            assert!(
                p_end[0] >= canvas.first[0]
                    && p_end[0] <= canvas.last[0]
                    && p_end[1] >= canvas.first[1]
                    && p_end[1] <= canvas.last[1],
                "stroke end {p_end:?} outside torso canvas {canvas:?}"
            );
        }

        // Full-body zone spans full character silhouette (head to legs)
        let full_body = vision::suggest_mask_zone_placement(&mask, BodyZone::FullBody)
            .expect("silhouette should have visible head and legs");
        assert!(full_body.top <= 120 && full_body.bottom >= 960);
        assert!(full_body.height() > torso.height() * 2);
    }

    #[test]
    fn full_body_camo_matches_the_overlay_and_does_not_repeat_or_fill_the_leg_gap() {
        let mut frame = RgbaImage::from_pixel(100, 120, Rgba([55, 51, 49, 255]));
        for (x, y, pixel) in frame.enumerate_pixels_mut() {
            if ((34..52).contains(&x) && (15..35).contains(&y))
                || ((28..58).contains(&x) && (35..65).contains(&y))
                || (((28..40).contains(&x) || (46..58).contains(&x)) && (65..108).contains(&y))
            {
                *pixel = Rgba([89, 84, 79, 255]);
            }
        }
        let silhouette = vision::detect_body_silhouette(&frame, Some(88)).unwrap();
        let rect = vision::suggest_mask_zone_placement(&silhouette, BodyZone::FullBody).unwrap();
        let red = [125, 15, 15];
        let blue = [15, 35, 155];
        let art = RgbaImage::from_fn(8, 8, |_, y| {
            if y < 4 {
                Rgba([125, 15, 15, 255])
            } else {
                Rgba([15, 35, 155, 255])
            }
        });
        let shifted = [-800, 40];
        let [Some(first), Some(last)] = rect_corners(rect, shifted) else {
            unreachable!()
        };
        let canvas = Canvas { first, last };
        let swatches = [
            Swatch {
                color: red,
                point: [99, 2],
            },
            Swatch {
                color: blue,
                point: [99, 3],
            },
        ];
        let mut options = PrepareOptions::new(canvas, 1, &swatches, Mode::Artwork, 3);
        options.artwork_fit = ArtworkFit::Stretch;
        options.body_mask = Some(BodyMask {
            mask: &silhouette,
            space: MaskSpace::Capture { origin: shifted },
        });
        let prepared = external::prepare_with_options(Some(&art), &options).unwrap();
        let [w, h] = prepared.mapping.size();
        let offset = prepared.mapping.screen([0, 0]).unwrap();
        let local = [
            (offset[0] - shifted[0]) as u32,
            (offset[1] - shifted[1]) as u32,
        ];
        let grid = PixelRect::new(local[0], local[1], local[0] + w, local[1] + h);
        let overlay = clip_overlay(
            external::place_artwork(&art, [w, h], options.artwork_fit),
            grid,
            Some(&silhouette),
            128,
        );
        let palette = art::Palette {
            name: "Fixture colors".into(),
            colors: vec![red, blue],
        };
        let overlay = art::quantize(&overlay, &palette, false);
        assert_eq!(overlay, *prepared.plan.preview());
        for (x, y, expected) in [
            (36, 23, [125, 15, 15, 255]),
            (31, 100, [15, 35, 155, 255]),
            (43, 100, [0; 4]),
        ] {
            assert_eq!(overlay.get_pixel(x - grid.left, y - grid.top).0, expected);
        }
    }

    #[test]
    fn preview_box_resizes_from_an_offset_handle_and_stays_inside_small_windows() {
        let geom = Geometry {
            origin: [-320, -80],
            size: [320, 180],
            dpi: 144,
        };
        let mut corners = [Some([-280, -60]), Some([-181, -11])];
        let drag = RectDrag::Handle {
            handle: ResizeHandle::BottomRight,
            anchor: Pos2::new(47.0, 30.0),
            orig_first: corners[0].unwrap(),
            orig_last: corners[1].unwrap(),
        };
        apply_rect_drag(
            drag,
            Pos2::new(72.0, 30.0),
            geom,
            0.5,
            0.5,
            |_| unreachable!(),
            Some(2.0),
            &mut corners,
        );
        assert_eq!(corners, [Some([-280, -60]), Some([-131, 14])]);
        let anchored = centered_box([-280, -60], [-181, -11], [900, 450], geom, Some(2.0));
        assert_eq!(anchored, [Some([-320, -80]), Some([-1, 79])]);
        let tiny = Geometry {
            size: [12, 9],
            ..geom
        };
        assert_eq!(
            centered_box(tiny.origin, tiny.origin, [50, 20], tiny, None),
            [Some([-320, -80]), Some([-309, -72])]
        );
    }

    #[test]
    fn built_in_tattoo_presets_and_opaque_bg_check_work() {
        for preset in EXAMPLES {
            let name_ru = preset.title.0;
            let decoded = art::decode(preset.bytes)
                .unwrap_or_else(|e| panic!("preset {name_ru} failed to decode: {e}"));
            assert!(
                decoded.width() >= 64 && decoded.height() >= 64,
                "preset {name_ru} too small"
            );
            if preset.camo_button.is_some() {
                assert!(
                    decoded.pixels().all(|p| p[3] == 255),
                    "camo {name_ru} leaves gaps"
                );
                let left = decoded.get_pixel(0, 0).0;
                assert!(
                    decoded.pixels().any(|p| p.0 != left),
                    "camo {name_ru} has no pattern"
                );
            }
        }

        let mut solid_bg = RgbaImage::from_pixel(32, 32, Rgba([255, 255, 255, 255]));
        for y in 10..22 {
            for x in 10..22 {
                solid_bg.put_pixel(x, y, Rgba([20, 20, 20, 255]));
            }
        }
        assert!(has_opaque_background(&solid_bg));

        let mut transparent_bg = RgbaImage::from_pixel(32, 32, Rgba([0, 0, 0, 0]));
        for y in 8..24 {
            for x in 8..24 {
                transparent_bg.put_pixel(x, y, Rgba([200, 40, 40, 255]));
            }
        }
        assert!(!has_opaque_background(&transparent_bg));

        let tiled = tile_artwork(&transparent_bg, 2);
        assert_eq!(tiled.dimensions(), (64, 64));
    }

    #[test]
    fn solid_fill_uses_the_selected_swatch_without_artwork_and_preserves_cutouts() {
        let canvas = Canvas {
            first: [4, 8],
            last: [24, 28],
        };
        let color = [98, 137, 54];
        let swatches = [
            Swatch {
                point: [50, 20],
                color: [15; 3],
            },
            Swatch {
                point: [50, 24],
                color,
            },
        ];
        let mask = Mask {
            bounds: PixelRect::new(0, 0, 30, 30),
            size: [30; 2],
            marked: (0..900)
                .map(|i| (8..24).contains(&(i / 30)) && !(12..17).contains(&(i % 30)))
                .collect(),
        };
        let mut options = PrepareOptions::new(canvas, 1, &swatches, Mode::Solid(color), 3);
        options.body_mask = Some(BodyMask {
            mask: &mask,
            space: MaskSpace::Screen,
        });
        let prepared = external::prepare_with_options(None, &options).unwrap();
        let [w, h] = prepared.mapping.size();
        let [r, g, b] = color;
        let preview = clip_overlay(
            RgbaImage::from_pixel(w, h, Rgba([r, g, b, 255])),
            PixelRect::new(5, 9, 5 + w, 9 + h),
            Some(&mask),
            128,
        );
        assert_eq!(&preview, prepared.plan.preview());
        assert_eq!(preview.get_pixel(0, 0).0, [r, g, b, 255]);
        assert_eq!(preview.get_pixel(8, 0).0, [0; 4]);
    }

    #[test]
    fn mural_slicing_integration_produces_exact_edge_to_edge_tiles() {
        let img = RgbaImage::from_fn(100, 80, |x, y| {
            Rgba([
                ((x * 5 + y) % 255) as u8,
                ((x + y * 7) % 255) as u8,
                ((x * 3 + y * 3) % 255) as u8,
                255,
            ])
        });
        let rects = creative::mural_tile_preview_rects(100, 80, 2, 2);
        assert_eq!(rects.len(), 4);

        let mut stitched = RgbaImage::new(100, 80);
        for (idx, &rect) in rects.iter().enumerate() {
            let tile = apply_mural_and_tile(&img, 1, 2, 2, idx);
            assert_eq!(tile.dimensions(), (rect.width(), rect.height()));
            image::imageops::replace(
                &mut stitched,
                &tile,
                i64::from(rect.left),
                i64::from(rect.top),
            );
        }
        assert_eq!(stitched, img);
    }

    #[test]
    fn eta_calculation_and_formatting_match_speed_presets() {
        let mut target = RgbaImage::new(24, 24);
        for y in 0..24 {
            for x in 0..24 {
                target.put_pixel(x, y, Rgba([200, 50, 40, 255]));
            }
        }
        let p = wipeink_core::plan::plan(&target, Quality::Balanced, 0).unwrap();
        let eta = |speed, bucket| {
            execution::estimate_paint_seconds(&p, preflight::paint_timing(speed, 2, bucket))
        };
        let turbo_secs = eta(SpeedPreset::Turbo, false);
        let safe_secs = eta(SpeedPreset::Safe, false);
        let with_bucket = eta(SpeedPreset::Fast, true);
        let without_bucket = eta(SpeedPreset::Fast, false);

        assert!(turbo_secs > 0.0);
        assert!(safe_secs > turbo_secs);
        assert!(with_bucket > without_bucket);
        assert_eq!(format_eta(18.2, Lang::Ru), "~18 с");
        assert_eq!(format_eta(18.2, Lang::En), "~18 s");
        assert_eq!(format_eta(130.0, Lang::Ru), "~2 м 10 с");
        assert_eq!(format_eta(130.0, Lang::En), "~2 m 10 s");
    }

    #[test]
    fn native_canvas_preset_enforces_texel_pitch_floor_and_profile_serde_defaults() {
        let mut profile = CalibrationProfile {
            editor_kind: Some(EditorKind::SignEditor),
            slider_track: Some([[1648, 284], [1835, 284]]),
            native_canvas_preset: NativeCanvasPreset::SignSmall256x128,
            ..Default::default()
        };
        profile.apply_editor_calibration(EditorKind::SignEditor, [1920, 1080], 96);
        let canvas = Canvas {
            first: [100, 100],
            last: [100 + 1024 - 1, 100 + 512 - 1],
        };
        let pitch = |p: &CalibrationProfile| {
            p.canvas_grid(1080, false, Some(canvas), Quality::Balanced)
                .0
        };
        assert_eq!(pitch(&profile), 4);
        profile.native_canvas_preset = NativeCanvasPreset::Auto;
        assert_eq!(pitch(&profile), 2);

        let legacy: CalibrationProfile = serde_json::from_str("{}").unwrap();
        assert!(legacy.use_line_tool);
        assert!(legacy.prefer_square_brush);
        assert!(!legacy.ordered_dither);
        assert_eq!(legacy.native_canvas_preset, NativeCanvasPreset::Auto);
        assert_eq!(legacy.brush_deadzone_ratio, 0.0);
        assert_eq!(legacy.opacity, 255);
    }
}
