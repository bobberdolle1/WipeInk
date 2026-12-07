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
use image::{Rgba, RgbaImage, imageops::FilterType};
use serde::{Deserialize, Serialize};
use wipeink_core::{
    art, creative,
    execution::{self, ExecutionState},
    external::{BrushRange, Canvas, Mapping, Mode, Swatch},
    plan::{self, Plan, Quality},
    vision::{self, BodyZone, EditorKind, Mask, PixelPoint, PixelRect, ViewportControls},
};

use super::{
    EXAMPLES, Studio,
    external_job::{CheckpointResume, Command, Config, Job, Progress},
    has_opaque_background,
    i18n::{Lang, tr},
    is_camo_name,
    session::{PaintCheckpoint, app_data_dir},
};
use crate::{
    external_hotkeys::{Hotkeys, Key},
    external_win::{
        self, DesktopTarget, Geometry, Point, SpeedPreset, SpeedProfile, TargetKind,
        WindowCandidate,
    },
    monitor::{Action, RunState, Snapshot},
    state::Entry,
    widgets::{self, ACCENT, MUTED, SUCCESS},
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
    BrushLeft,
    BrushRight,
}

impl Capture {
    fn prompt(self, lang: Lang) -> &'static str {
        match (self, lang) {
            (Self::Target, Lang::Ru) => "Переключитесь на окно Rust",
            (Self::Target, Lang::En) => "Focus Rust or your target window",
            (Self::First, Lang::Ru) => "Наведите курсор на левый верхний угол области тату",
            (Self::First, Lang::En) => "Point at the upper-left tattoo canvas corner",
            (Self::Last, Lang::Ru) => "Наведите курсор на правый нижний угол области тату",
            (Self::Last, Lang::En) => "Point at the lower-right tattoo canvas corner",
            (Self::Swatch, Lang::Ru) => "Наведите курсор на центр нужного цвета в палитре",
            (Self::Swatch, Lang::En) => "Point at the center of a palette swatch",
            (Self::SliderStart, Lang::Ru) => "Наведите на левый край ползунка РАЗМЕР",
            (Self::SliderStart, Lang::En) => "Point at the left end of the РАЗМЕР slider",
            (Self::SliderEnd, Lang::Ru) => "Наведите на правый край ползунка РАЗМЕР",
            (Self::SliderEnd, Lang::En) => "Point at the right end of the РАЗМЕР slider",
            (Self::Fine, Lang::Ru) => "Наведите на кнопку тонкой кисти",
            (Self::Fine, Lang::En) => "Point at the small brush button",
            (Self::Coarse, Lang::Ru) => "Наведите на кнопку толстой кисти",
            (Self::Coarse, Lang::En) => "Point at the large brush button",
            (Self::BrushLeft, Lang::Ru) => "Наведите на левый край тестовой точки",
            (Self::BrushLeft, Lang::En) => "Point at the left edge of an opaque test mark",
            (Self::BrushRight, Lang::Ru) => "Наведите на правый край тестовой точки",
            (Self::BrushRight, Lang::En) => "Point at the right edge of the test mark",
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

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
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

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct CalibrationProfile {
    pub(super) origin: Option<[i32; 2]>,
    pub(super) size: Option<[u32; 2]>,
    pub(super) corners: [Option<Point>; 2],
    pub(super) swatches: Vec<SavedSwatch>,
    pub(super) slider_track: Option<[Point; 2]>,
    pub(super) brush_points: [Option<Point>; 2],
    pub(super) brush_min_px: u32,
    pub(super) brush_max_px: u32,
    pub(super) use_multi_brush: bool,
    pub(super) coarse_radius: u8,
    pub(super) speed: SavedSpeed,
    pub(super) body_mask: bool,
    pub(super) alpha_threshold: u8,
    pub(super) dither: bool,
    pub(super) verify_swatches: bool,
    pub(super) tile_repeat: u8,
    pub(super) bucket_prefill: bool,
    pub(super) mural_cols: u8,
    pub(super) mural_rows: u8,
    pub(super) mural_tile: usize,
    pub(super) rotate_step_px: f32,
    pub(super) rotate_right_button: bool,
    pub(super) record_timelapse: bool,
    pub(super) stretch_fill: bool,
    #[serde(default = "default_true")]
    pub(super) solid_hard_brush: bool,
}

const fn default_true() -> bool {
    true
}

impl Default for CalibrationProfile {
    fn default() -> Self {
        Self {
            origin: None,
            size: None,
            corners: [None; 2],
            swatches: Vec::new(),
            slider_track: None,
            brush_points: [None; 2],
            brush_min_px: 2,
            brush_max_px: 32,
            use_multi_brush: true,
            coarse_radius: 4,
            speed: SavedSpeed::Fast,
            body_mask: true,
            alpha_threshold: 128,
            dither: false,
            verify_swatches: false,
            tile_repeat: 1,
            bucket_prefill: false,
            mural_cols: 1,
            mural_rows: 1,
            mural_tile: 0,
            rotate_step_px: 220.0,
            rotate_right_button: true,
            record_timelapse: false,
            stretch_fill: false,
            solid_hard_brush: true,
        }
    }
}

impl CalibrationProfile {
    pub(super) fn sanitize(&mut self) {
        self.brush_min_px = self.brush_min_px.clamp(1, 64);
        self.brush_max_px = self.brush_max_px.clamp(self.brush_min_px, 128);
        self.alpha_threshold = self.alpha_threshold.max(1);
        self.tile_repeat = self.tile_repeat.clamp(1, 3);
        self.mural_cols = self.mural_cols.clamp(1, 3);
        self.mural_rows = self.mural_rows.clamp(1, 3);
        let mural_total = usize::from(self.mural_cols) * usize::from(self.mural_rows);
        self.mural_tile = self.mural_tile.min(mural_total.saturating_sub(1));
        self.rotate_step_px = if self.rotate_step_px.is_finite() {
            self.rotate_step_px.clamp(80.0, 500.0)
        } else {
            220.0
        };
        self.swatches.truncate(256);
        if let Some([a, b]) = self.slider_track {
            let width = (b[0] - a[0]).abs();
            let height_delta = (b[1] - a[1]).abs();
            if width < MIN_VALID_SLIDER_WIDTH_PX || height_delta > 30 {
                self.slider_track = None;
            }
        }
    }

    pub(super) fn slider_width_px(&self) -> Option<i32> {
        self.slider_track.map(|[a, b]| (b[0] - a[0]).abs())
    }

    pub(super) fn is_canvas_oversized(&self, geom: Geometry) -> bool {
        let [Some(first), Some(last)] = self.corners else {
            return false;
        };
        if geom.size[0] == 0 || geom.size[1] == 0 {
            return false;
        }
        let cw = (last[0] - first[0] + 1).max(0) as f32;
        let ch = (last[1] - first[1] + 1).max(0) as f32;
        cw > 0.65 * geom.size[0] as f32 && ch > 0.75 * geom.size[1] as f32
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
        let Some(path) = calibration_path() else {
            return;
        };
        let Some(dir) = path.parent() else {
            return;
        };
        if fs::create_dir_all(dir).is_err() {
            return;
        }
        let Ok(bytes) = serde_json::to_vec_pretty(self) else {
            return;
        };
        if let Ok(mut tmp) = tempfile::NamedTempFile::new_in(dir)
            && tmp.write_all(&bytes).is_ok()
            && tmp.as_file().sync_all().is_ok()
        {
            let _ = tmp.persist(path);
        }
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
    pub(super) capture: RgbaImage,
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
    pub(super) missed_pixels: usize,
    pub(super) touchup_target: RgbaImage,
    pub(super) overlay_tex: Option<egui::TextureHandle>,
}

#[derive(Clone, Copy)]
enum RotateAction {
    Left90,
    Flip180,
    Right90,
    Reset,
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
    pub(super) bucket_tool: Option<PixelPoint>,
    pub(super) hard_brush_tool: Option<PixelPoint>,
    pub(super) brush_slot1: Option<PixelPoint>,
    pub(super) rotate_controls: Option<ViewportControls>,
    pub(super) body_mask: Option<Mask>,
    body_mask_tex: Option<egui::TextureHandle>,
    tattoo_overlay_cache: Option<(u64, egui::TextureHandle)>,
    mural_plan_cache: Option<(u64, Arc<Plan>)>,
    pub(super) aspect_lock: bool,
    pub(super) preview_rust_palette: bool,
    pub(super) overlay_opacity: f32,
    pub(super) preview_zoom: f32,
    rect_drag: Option<RectDrag>,
    brush_first: Option<Point>,
    pub(super) job: Option<Job>,
    job_is_touchup: bool,
    job_target_label: String,
    job_logged: bool,
    pub(super) last_expected_target: Option<Arc<RgbaImage>>,
    last_canvas: Option<Canvas>,
    pub(super) verification: Option<Verification>,
    pub(super) verify_tolerance: u8,
    pub(super) message: String,
    pub(super) error: bool,
    pub(super) solid: bool,
    pub(super) color: usize,
    pub(super) delay: u64,
    pub(super) hotkey_start_requested: bool,
    pub(super) swatches_dirty_for_palette: bool,
    pub(super) saved_checkpoint: Option<PaintCheckpoint>,
    pub(super) last_timelapse_path: Option<PathBuf>,
    rotate_rx: Option<mpsc::Receiver<Result<RotateOutcome, String>>>,
    generation: u64,
}

impl Default for ExternalPaint {
    fn default() -> Self {
        Self::load()
    }
}

impl ExternalPaint {
    pub(super) fn load() -> Self {
        Self {
            keys: None,
            stop: Arc::new(AtomicBool::new(false)),
            armed: None,
            windows: Vec::new(),
            selected_hwnd: None,
            has_auto_scanned: false,
            profile: CalibrationProfile::load(),
            attached: None,
            detected_editor: None,
            detected_sign_canvas: None,
            bucket_tool: None,
            hard_brush_tool: None,
            brush_slot1: None,
            rotate_controls: None,
            body_mask: None,
            body_mask_tex: None,
            tattoo_overlay_cache: None,
            mural_plan_cache: None,
            aspect_lock: true,
            preview_rust_palette: false,
            overlay_opacity: 0.78,
            preview_zoom: 1.0,
            rect_drag: None,
            brush_first: None,
            job: None,
            job_is_touchup: false,
            job_target_label: String::new(),
            job_logged: false,
            last_expected_target: None,
            last_canvas: None,
            verification: None,
            verify_tolerance: 28,
            message: String::new(),
            error: false,
            solid: false,
            color: 0,
            delay: 0,
            hotkey_start_requested: false,
            swatches_dirty_for_palette: false,
            saved_checkpoint: PaintCheckpoint::load(),
            last_timelapse_path: None,
            rotate_rx: None,
            generation: 0,
        }
    }

    pub(super) fn topbar_status(&self, lang: Lang) -> (String, bool) {
        if let Some(progress) = self.progress()
            && !matches!(
                progress.state,
                ExecutionState::Completed | ExecutionState::Stopped
            )
        {
            return (
                format!(
                    "{}: {} / {}",
                    progress.state.label(),
                    progress.sent,
                    progress.total
                ),
                true,
            );
        }
        if let Some(attached) = &self.attached {
            return (
                format!(
                    "{} ({}×{})",
                    attached.target.label(),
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

        if !self.busy() && self.stop.load(Ordering::Acquire) {
            self.armed = None;
            self.stop.store(false, Ordering::Release);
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
                        capture: outcome.capture,
                        capture_tex,
                    });
                    if self.profile.body_mask {
                        self.refresh_body_mask(ctx);
                    }
                    self.tattoo_overlay_cache = None;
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

        let mut finished_entry = None;
        if let Some(progress) = self.progress()
            && matches!(
                progress.state,
                ExecutionState::Completed | ExecutionState::Stopped
            )
            && !self.job_logged
        {
            self.job_logged = true;
            if progress.state == ExecutionState::Completed {
                self.saved_checkpoint = None;
            } else {
                self.saved_checkpoint = PaintCheckpoint::load();
            }
            if let Some(tl) = progress.timelapse_path.clone() {
                self.last_timelapse_path = Some(tl);
            }
            let suffix = if self.job_is_touchup {
                tr(lang, " (Докрас)", " (Touch-up)")
            } else {
                ""
            };
            let target_name = if self.job_target_label.is_empty() {
                tr(lang, "Внешнее окно", "External window")
            } else {
                self.job_target_label.as_str()
            };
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
                Key::StartResume if self.busy() => self.command(Command::StartResume),
                Key::StartResume if !self.busy() && self.is_prepared() => {
                    self.hotkey_start_requested = true;
                }
                _ => {}
            }
        }

        finished_entry
    }

    pub(super) fn scan_windows(&mut self, ctx: &egui::Context, silent_capture: bool) {
        self.has_auto_scanned = true;
        self.ensure_hotkeys(ctx);
        self.windows = external_win::list_windows();
        let still_present = self
            .selected_hwnd
            .is_some_and(|hwnd| self.windows.iter().any(|w| w.hwnd == hwnd));
        if !still_present {
            self.selected_hwnd = self
                .windows
                .iter()
                .find(|w| w.kind == TargetKind::Rust)
                .map(|w| w.hwnd)
                .or_else(|| self.windows.first().map(|w| w.hwnd));
        }

        if silent_capture
            && self.attached.is_none()
            && let Some(rust_cand) = self.windows.iter().find(|w| w.kind == TargetKind::Rust)
        {
            let hwnd = rust_cand.hwnd;
            self.selected_hwnd = Some(hwnd);
            if let Ok(target) = DesktopTarget::from_hwnd(hwnd)
                && let Ok((geom, capture)) = target.capture_client_with_geometry()
            {
                let msg = self.apply_capture(ctx, target, geom, capture, true, Lang::default());
                self.report(msg, false);
            }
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
            .or_else(|| self.attached.as_ref().map(|a| a.target.hwnd()))
            .or_else(|| self.windows.first().map(|w| w.hwnd))
            .ok_or_else(|| {
                tr(
                    lang,
                    "Не найдено ни одного подходящего окна. Откройте Rust и нажмите 🔄.",
                    "No target window found. Open Rust and click Refresh.",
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
        let label = target.label().to_owned();
        if let (Some(old_origin), Some(old_size)) = (self.profile.origin, self.profile.size)
            && old_size == geometry.size
        {
            self.profile.shift_by(
                geometry.origin[0] - old_origin[0],
                geometry.origin[1] - old_origin[1],
            );
        }
        self.profile.origin = Some(geometry.origin);
        self.profile.size = Some(geometry.size);
        self.profile.sanitize();

        let capture_tex = widgets::upload(ctx, "external-target-capture", &capture);
        self.attached = Some(AttachedTarget {
            target,
            geometry,
            capture,
            capture_tex,
        });

        let summary = if run_cv {
            let s = self.run_cv_detection(lang);
            self.ensure_sensible_canvas();
            self.swatches_dirty_for_palette = !self.profile.swatches.is_empty();
            s
        } else {
            tr(lang, "Скриншот обновлён", "Screenshot updated").into()
        };
        if self.profile.body_mask {
            self.refresh_body_mask(ctx);
        }
        self.tattoo_overlay_cache = None;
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

        let detected_slider = if let Some(layout) = vision::detect_editor_layout(&attached.capture)
        {
            self.detected_editor = Some(layout.editor_kind);
            self.detected_sign_canvas = layout.sign_canvas;
            self.bucket_tool = layout.bucket_tool;
            self.hard_brush_tool = layout.hard_brush_tool;
            self.rotate_controls = layout.rotate_controls;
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

            if layout.editor_kind == EditorKind::SignEditor {
                if let Some(rect) = layout.sign_canvas {
                    self.profile.corners = [
                        Some([origin[0] + rect.left as i32, origin[1] + rect.top as i32]),
                        Some([
                            origin[0] + (rect.right as i32 - 1).max(rect.left as i32 + 16),
                            origin[1] + (rect.bottom as i32 - 1).max(rect.top as i32 + 16),
                        ]),
                    ];
                }
                if prev_editor != Some(EditorKind::SignEditor) {
                    self.profile.body_mask = false;
                    self.aspect_lock = false;
                    self.body_mask = None;
                    self.body_mask_tex = None;
                }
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
            self.brush_slot1 = None;
            self.rotate_controls = None;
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
                parts.push(format!(
                    "{} {width}px",
                    tr(lang, "Слайдер РАЗМЕР", "Size slider")
                ));
            } else {
                self.profile.slider_track = None;
                parts.push(tr(lang, "Слайдер не найден", "Slider not found").into());
            }
        } else {
            self.profile.slider_track = None;
            parts.push(tr(lang, "Слайдер не найден", "Slider not found").into());
        }

        parts.join(" · ")
    }

    fn detect_sidebar_x(&self) -> Option<u32> {
        let attached = self.attached.as_ref()?;
        let geom = attached.geometry;
        let w = geom.size[0] as i32;
        let mut min_x: Option<i32> = None;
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
        self.profile.swatches.iter().any(|s| in_canvas(s.point))
            || self
                .profile
                .slider_track
                .is_some_and(|[a, b]| in_canvas(a) || in_canvas(b))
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
            if !valid || self.canvas_overlaps_sidebar() {
                let sidebar_x = self
                    .detect_sidebar_x()
                    .unwrap_or(attached.capture.width() * 72 / 100);
                if let Some(rect) = vision::detect_sign_canvas(&attached.capture, sidebar_x) {
                    self.profile.corners = [
                        Some([
                            geom.origin[0] + rect.left as i32,
                            geom.origin[1] + rect.top as i32,
                        ]),
                        Some([
                            geom.origin[0] + (rect.right as i32 - 1).max(rect.left as i32 + 16),
                            geom.origin[1] + (rect.bottom as i32 - 1).max(rect.top as i32 + 16),
                        ]),
                    ];
                } else {
                    let w = geom.size[0] as i32;
                    let h = geom.size[1] as i32;
                    let right_limit = (sidebar_x as i32 - 20).max(80).min(w - 1);
                    self.profile.corners = [
                        Some([geom.origin[0] + w * 14 / 100, geom.origin[1] + h * 18 / 100]),
                        Some([
                            geom.origin[0] + right_limit,
                            geom.origin[1] + (h * 84 / 100).min(h - 1),
                        ]),
                    ];
                }
            }
            return;
        }
        let needs_reposition =
            !valid || self.profile.is_canvas_oversized(geom) || self.canvas_overlaps_sidebar();
        if needs_reposition {
            self.place_canvas_on_torso();
        }
    }

    pub(super) fn place_canvas_on_torso(&mut self) -> bool {
        self.place_canvas_on_zone(BodyZone::Torso)
    }

    pub(super) fn place_canvas_on_zone(&mut self, zone: BodyZone) -> bool {
        let Some(attached) = &self.attached else {
            return false;
        };
        let geom = attached.geometry;
        let sidebar_x = self.detect_sidebar_x();
        if let Some(rect) = vision::suggest_zone_placement(&attached.capture, sidebar_x, zone) {
            self.profile.corners = [
                Some([
                    geom.origin[0] + rect.left as i32,
                    geom.origin[1] + rect.top as i32,
                ]),
                Some([
                    geom.origin[0] + (rect.right as i32 - 1).max(rect.left as i32 + 16),
                    geom.origin[1] + (rect.bottom as i32 - 1).max(rect.top as i32 + 16),
                ]),
            ];
            return true;
        }
        let w = geom.size[0] as i32;
        let h = geom.size[1] as i32;
        let right_limit = sidebar_x.map(|x| x as i32).unwrap_or((w * 58) / 100);
        let (left, top, right, bottom) = match zone {
            BodyZone::FullBody => (
                (w * 10 / 100).max(0),
                (h * 8 / 100).max(0),
                (w * 54 / 100).min(right_limit).max(80).min(w - 1),
                (h * 94 / 100).min(h - 1),
            ),
            BodyZone::Head => (
                (w * 24 / 100).max(0),
                (h * 10 / 100).max(0),
                (w * 42 / 100).min(right_limit).max(60).min(w - 1),
                (h * 32 / 100).min(h - 1),
            ),
            BodyZone::Shoulder => (
                (w * 32 / 100).max(0),
                (h * 28 / 100).max(0),
                (w * 50 / 100).min(right_limit).max(60).min(w - 1),
                (h * 66 / 100).min(h - 1),
            ),
            BodyZone::Torso => (
                (w * 20 / 100).min(right_limit.saturating_sub(60)).max(0),
                (h * 28 / 100).max(0),
                (w * 46 / 100).min(right_limit).max(60).min(w - 1),
                (h * 72 / 100).min(h - 1),
            ),
        };
        self.profile.corners = [
            Some([geom.origin[0] + left, geom.origin[1] + top]),
            Some([geom.origin[0] + right, geom.origin[1] + bottom]),
        ];
        false
    }

    pub(super) fn fit_canvas_to_aspect(&mut self, art_aspect: f32) {
        let (Some(attached), [Some(first), Some(last)]) = (&self.attached, self.profile.corners)
        else {
            return;
        };
        if art_aspect <= 0.05 || !art_aspect.is_finite() {
            return;
        }
        let geom = attached.geometry;
        let cx = (first[0] + last[0]) as f32 * 0.5;
        let cy = (first[1] + last[1]) as f32 * 0.5;
        let bw = (last[0] - first[0] + 1).max(16) as f32;
        let bh = (last[1] - first[1] + 1).max(16) as f32;
        let (nw, nh) = if bw / bh > art_aspect {
            (bh * art_aspect, bh)
        } else {
            (bw, bw / art_aspect)
        };
        let min_x = geom.origin[0];
        let min_y = geom.origin[1];
        let max_x = geom.origin[0] + geom.size[0] as i32 - 1;
        let max_y = geom.origin[1] + geom.size[1] as i32 - 1;
        let f0 = (cx - nw * 0.5)
            .round()
            .clamp(min_x as f32, (max_x - 16) as f32) as i32;
        let f1 = (cy - nh * 0.5)
            .round()
            .clamp(min_y as f32, (max_y - 16) as f32) as i32;
        let l0 = (f0 as f32 + nw - 1.0)
            .round()
            .clamp((f0 + 16) as f32, max_x as f32) as i32;
        let l1 = (f1 as f32 + nh - 1.0)
            .round()
            .clamp((f1 + 16) as f32, max_y as f32) as i32;
        self.profile.corners = [Some([f0, f1]), Some([l0, l1])];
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

    pub(super) fn refresh_body_mask(&mut self, ctx: &egui::Context) {
        if !self.profile.body_mask {
            self.body_mask = None;
            self.body_mask_tex = None;
            self.tattoo_overlay_cache = None;
            return;
        }
        let (Some(attached), Some(rect)) = (&self.attached, self.canvas_pixel_rect()) else {
            self.body_mask = None;
            self.body_mask_tex = None;
            self.tattoo_overlay_cache = None;
            return;
        };
        let sidebar_x = self
            .detect_sidebar_x()
            .unwrap_or(attached.capture.width() * 72 / 100);
        let mask = extract_canvas_body_mask(&attached.capture, sidebar_x, rect);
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
        self.body_mask = Some(mask);
        self.tattoo_overlay_cache = None;
    }

    fn tattoo_overlay_texture(
        &mut self,
        ctx: &egui::Context,
        artwork: Option<&RgbaImage>,
        generation: u64,
    ) -> Option<egui::TextureHandle> {
        let art = artwork?;
        if art.width() == 0 || art.height() == 0 {
            return None;
        }
        let mut hasher = DefaultHasher::new();
        generation.hash(&mut hasher);
        self.profile.body_mask.hash(&mut hasher);
        self.profile.corners.hash(&mut hasher);
        self.preview_rust_palette.hash(&mut hasher);
        self.profile.dither.hash(&mut hasher);
        self.profile.tile_repeat.hash(&mut hasher);
        self.profile.mural_cols.hash(&mut hasher);
        self.profile.mural_rows.hash(&mut hasher);
        self.profile.mural_tile.hash(&mut hasher);
        self.profile.swatches.len().hash(&mut hasher);
        let mask_len = self.body_mask.as_ref().map_or(0, |m| m.marked.len());
        mask_len.hash(&mut hasher);
        let key = hasher.finish();

        if let Some((cached_key, tex)) = &self.tattoo_overlay_cache
            && *cached_key == key
        {
            return Some(tex.clone());
        }

        let tiled = apply_mural_and_tile(
            art,
            self.profile.tile_repeat,
            self.profile.mural_cols,
            self.profile.mural_rows,
            self.profile.mural_tile,
        );
        let max_side = 420u32;
        let scale = (max_side as f32 / tiled.width().max(tiled.height()) as f32).min(1.0);
        let pw = ((tiled.width() as f32 * scale).round() as u32).max(1);
        let ph = ((tiled.height() as f32 * scale).round() as u32).max(1);
        let mut preview = if pw == tiled.width() && ph == tiled.height() {
            tiled
        } else {
            image::imageops::resize(&tiled, pw, ph, FilterType::Triangle)
        };

        if self.preview_rust_palette && !self.profile.swatches.is_empty() {
            let mut unique_colors = Vec::with_capacity(self.profile.swatches.len());
            for sw in &self.profile.swatches {
                if !unique_colors.contains(&sw.color) {
                    unique_colors.push(sw.color);
                }
            }
            if !unique_colors.is_empty() {
                let pal = art::Palette {
                    name: String::new(),
                    colors: unique_colors,
                };
                preview = art::quantize(&preview, &pal, self.profile.dither);
            }
        }

        if self.profile.body_mask
            && let Some(mask) = &self.body_mask
            && self.rect_drag.is_none()
        {
            for y in 0..ph {
                let v = (y as f32 + 0.5) / ph as f32;
                for x in 0..pw {
                    let u = (x as f32 + 0.5) / pw as f32;
                    if !mask.at_normalized(u, v) {
                        preview.put_pixel(x, y, Rgba([0, 0, 0, 0]));
                    }
                }
            }
        }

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
                if self.profile.body_mask {
                    self.refresh_body_mask(ctx);
                }
                Ok(format!(
                    "{}: {}, {}",
                    tr(lang, "Левый верхний угол", "Top-left"),
                    point[0],
                    point[1]
                ))
            }
            Capture::Last => {
                self.profile.corners[1] = Some(point);
                if self.profile.body_mask {
                    self.refresh_body_mask(ctx);
                }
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
            Capture::BrushLeft => {
                self.brush_first = Some(point);
                Ok(format!(
                    "{}: {}, {}",
                    tr(lang, "Левый край точки", "Mark left"),
                    point[0],
                    point[1]
                ))
            }
            Capture::BrushRight => {
                let first = self.brush_first.ok_or_else(|| {
                    tr(
                        lang,
                        "Сначала отметьте левый край точки.",
                        "Capture the left mark edge first.",
                    )
                })?;
                if first[1].abs_diff(point[1]) > 1
                    || point[0] < first[0]
                    || point[0].abs_diff(first[0]) >= 64
                {
                    return Err(tr(
                        lang,
                        "Измеряйте слева направо по одной строке (< 64 px).",
                        "Measure left-to-right on the same row (< 64 px).",
                    )
                    .into());
                }
                self.profile.brush_min_px = point[0].abs_diff(first[0]) + 1;
                self.profile.brush_max_px =
                    self.profile.brush_max_px.max(self.profile.brush_min_px);
                Ok(format!(
                    "{}: {} px",
                    tr(lang, "Тонкая кисть", "Fine brush"),
                    self.profile.brush_min_px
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
            && !self.profile.swatches.is_empty()
    }

    #[allow(clippy::too_many_arguments)]
    fn prepare(
        &mut self,
        ctx: &egui::Context,
        artwork: Option<RgbaImage>,
        quality: Quality,
        custom_radius: u8,
        generation: u64,
        is_touchup: bool,
        lang: Lang,
    ) -> Result<(), String> {
        self.ensure_hotkeys(ctx);
        if !self.is_prepared() {
            return Err(tr(
                lang,
                "Сначала захватите окно Rust (Vision найдёт палитру) и выберите область тату.",
                "Capture the Rust window first (so Vision detects the palette) and place the tattoo box.",
            )
            .into());
        }
        let (target, geometry) = {
            let attached = self.attached.as_ref().unwrap();
            (attached.target.clone(), attached.geometry)
        };
        let [Some(first), Some(last)] = self.profile.corners else {
            unreachable!()
        };
        let in_canvas =
            |point: Point| (0..2).all(|axis| (first[axis]..=last[axis]).contains(&point[axis]));
        if self.profile.swatches.iter().any(|s| in_canvas(s.point)) {
            return Err(tr(
                lang,
                "Область тату залезает на палитру справа: сдвиньте прямоугольник на тело.",
                "Tattoo box overlaps the right palette: move the rectangle onto the character.",
            )
            .into());
        }
        if let Some([s, e]) = self.profile.slider_track
            && (in_canvas(s) || in_canvas(e))
        {
            return Err(tr(
                lang,
                "Область тату перекрывает слайдер РАЗМЕР: сдвиньте её левее.",
                "Tattoo box overlaps the Size slider: move it left.",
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
                "Кнопки кисти не должны попадать внутрь области тату.",
                "Brush buttons must stay outside the tattoo box.",
            )
            .into());
        }

        let mode = if self.solid && !is_touchup {
            let color = self
                .profile
                .swatches
                .get(self.color)
                .ok_or_else(|| {
                    tr(
                        lang,
                        "Выберите цвет из палитры.",
                        "Select a swatch color first.",
                    )
                })?
                .color;
            Mode::Solid(color)
        } else {
            Mode::Artwork
        };

        let brush_range = if self.profile.slider_track.is_some() {
            let min_d = self.profile.brush_min_px as f32;
            let max_d = if self.profile.use_multi_brush && !is_touchup {
                self.profile.brush_max_px.max(self.profile.brush_min_px) as f32
            } else {
                min_d
            };
            Some(BrushRange {
                min_diameter_px: min_d,
                max_diameter_px: max_d,
            })
        } else {
            None
        };

        let (effective_quality, coarse_radius) = if is_touchup {
            (Quality::UltraDetail, 0)
        } else if !self.profile.use_multi_brush {
            (Quality::Custom, 0)
        } else if quality == Quality::Custom {
            let max_c = brush_range.map_or(custom_radius, |r| {
                r.max_coarse_radius(self.profile.brush_min_px)
            });
            (Quality::Custom, custom_radius.min(max_c))
        } else {
            (quality, self.profile.coarse_radius)
        };

        let body_mask = if !is_touchup && self.profile.body_mask {
            if self.body_mask.is_none() {
                self.refresh_body_mask(ctx);
            }
            self.body_mask.clone()
        } else {
            None
        };

        let artwork = if !is_touchup && self.profile.stretch_fill {
            artwork.map(|img| {
                let cw = (last[0] - first[0] + 1).max(1) as u32;
                let ch = (last[1] - first[1] + 1).max(1) as u32;
                let max_side = wipeink_core::art::MAX_PROCESS_SIDE.max(1);
                let scale = (max_side as f32 / cw.max(ch) as f32).min(1.0);
                let tw = ((cw as f32 * scale).round() as u32).max(1);
                let th = ((ch as f32 * scale).round() as u32).max(1);
                if (tw, th) == img.dimensions() {
                    img
                } else {
                    image::imageops::resize(&img, tw, th, FilterType::Triangle)
                }
            })
        } else {
            artwork
        };
        let canvas = Canvas { first, last };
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
        let artwork_sig = artwork.as_ref().map_or(0, artwork_signature);
        let checkpoint_label = if is_touchup {
            format!("{target_label} (Touch-up)")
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

        let config = Config {
            target,
            geometry,
            canvas,
            brush: self.profile.brush_min_px,
            brush_slider: self.profile.slider_track,
            brush_points: self.profile.brush_points,
            brush_range,
            coarse_radius,
            quality: effective_quality,
            dither: if is_touchup {
                false
            } else {
                self.profile.dither
            },
            alpha_threshold: if is_touchup {
                128
            } else {
                self.profile.alpha_threshold
            },
            body_mask,
            swatches: self.profile.external_swatches(),
            mode,
            artwork,
            delay: Duration::from_millis(self.delay),
            speed_preset: self.profile.speed.to_preset(),
            verify_swatches: self.profile.verify_swatches,
            bucket_prefill: !is_touchup && self.profile.bucket_prefill && bucket_tool.is_some(),
            bucket_tool,
            select_hard_brush: self.profile.solid_hard_brush && hard_brush_tool.is_some(),
            hard_brush_tool,
            brush_slot1,
            record_timelapse: !is_touchup && self.profile.record_timelapse,
            artwork_sig,
            checkpoint_label,
            checkpoint_resume: None,
        };

        self.job_target_label = target_label;
        self.job_is_touchup = is_touchup;
        self.job_logged = false;
        if !is_touchup {
            self.verification = None;
            self.last_canvas = Some(canvas);
        }
        self.job = Some(Job::spawn(ctx, config, Arc::clone(&self.stop))?);
        self.armed = None;
        self.generation = generation;
        self.report("", false);
        Ok(())
    }

    fn start_resume_checkpoint(
        &mut self,
        ctx: &egui::Context,
        cp: &PaintCheckpoint,
        generation: u64,
        lang: Lang,
    ) -> Result<bool, String> {
        self.ensure_hotkeys(ctx);
        let attached = self.attached.as_ref().ok_or_else(|| {
            tr(
                lang,
                "Сначала захватите окно Rust.",
                "Capture the Rust window first.",
            )
        })?;
        let target = attached.target.clone();
        let geometry = attached.geometry;
        let canvas = Canvas {
            first: cp.canvas_first,
            last: cp.canvas_last,
        };
        let mapping = Mapping::new(canvas, cp.brush_diameter).map_err(|e| e.to_string())?;
        let swatches: Vec<Swatch> = cp
            .swatches
            .iter()
            .map(|s| Swatch {
                point: s.point,
                color: s.color,
            })
            .collect();
        let brush_range = cp.brush_range.map(|[min_d, max_d]| BrushRange {
            min_diameter_px: min_d,
            max_diameter_px: max_d,
        });
        let plan = cp.to_plan()?;
        let target_label = target.label().to_owned();
        let config = Config {
            target: target.clone(),
            geometry,
            canvas,
            brush: cp.brush_diameter,
            brush_slider: self.profile.slider_track,
            brush_points: self.profile.brush_points,
            brush_range,
            coarse_radius: self.profile.coarse_radius,
            quality: Quality::Balanced,
            dither: self.profile.dither,
            alpha_threshold: self.profile.alpha_threshold,
            body_mask: None,
            swatches: swatches.clone(),
            mode: Mode::Artwork,
            artwork: None,
            delay: Duration::from_millis(self.delay),
            speed_preset: self.profile.speed.to_preset(),
            verify_swatches: self.profile.verify_swatches,
            bucket_prefill: false,
            bucket_tool: None,
            select_hard_brush: self.profile.solid_hard_brush && self.hard_brush_tool.is_some(),
            hard_brush_tool: self.hard_brush_tool.map(|p| {
                [
                    geometry.origin[0] + p.x as i32,
                    geometry.origin[1] + p.y as i32,
                ]
            }),
            brush_slot1: None,
            record_timelapse: self.profile.record_timelapse,
            artwork_sig: cp.artwork_sig,
            checkpoint_label: cp.label.clone(),
            checkpoint_resume: Some(CheckpointResume {
                plan,
                mapping,
                swatches,
                brush_range,
                cursor: cp.cursor,
                elapsed_ms: cp.elapsed_ms,
            }),
        };

        self.job_target_label = target_label;
        self.job_is_touchup = false;
        self.job_logged = false;
        self.last_canvas = Some(canvas);
        self.job = Some(Job::spawn(ctx, config, Arc::clone(&self.stop))?);
        self.armed = None;
        self.generation = generation;
        self.report("", false);

        let focused = target.focus_and_capture(None).is_ok();
        if focused {
            self.command(Command::StartResume);
        } else {
            self.command(Command::ArmStartResume);
        }
        Ok(true)
    }

    fn discard_checkpoint(&mut self, lang: Lang) {
        PaintCheckpoint::clear();
        self.saved_checkpoint = None;
        self.report(tr(lang, "Чекпоинт удалён.", "Checkpoint discarded."), false);
    }

    fn start_rotation(&mut self, ctx: &egui::Context, action: RotateAction, lang: Lang) {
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
        if matches!(action, RotateAction::Reset) && self.rotate_controls.is_none() {
            self.report(
                tr(
                    lang,
                    "Кнопка сброса вида (⌖) не найдена: перезахватите окно.",
                    "Reset viewport button not detected: re-capture window.",
                ),
                true,
            );
            return;
        }
        let step_px = self.profile.rotate_step_px.clamp(80.0, 500.0);
        let right_button = self.profile.rotate_right_button;
        let speed = SpeedProfile::preset(self.profile.speed.to_preset());
        let reset_pt = self.rotate_controls.map(|c| c.reset);
        let sidebar_x = self.detect_sidebar_x();
        let stop = Arc::clone(&self.stop);
        let restore_hwnd = external_win::current_app_hwnd();
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::sync_channel(1);
        self.rotate_rx = Some(rx);

        thread::Builder::new()
            .name("viewport-rotate".into())
            .spawn(move || {
                let res = (|| -> Result<RotateOutcome, String> {
                    let target = DesktopTarget::from_hwnd(hwnd)?;
                    let _ = target.focus_and_capture(None)?;
                    let geom = target.geometry()?;
                    let vp_w = sidebar_x
                        .map(|s| (s as f32).clamp(120.0, geom.size[0] as f32))
                        .unwrap_or(geom.size[0] as f32 * 0.65);
                    let cy = geom.size[1] as f32 * 0.52;

                    let msg = match action {
                        RotateAction::Reset => {
                            let pt = reset_pt.ok_or_else(|| {
                                tr(
                                    lang,
                                    "Кнопка сброса вида не найдена.",
                                    "Reset viewport button not found.",
                                )
                                .to_owned()
                            })?;
                            target.reset_viewport_or_click(
                                geom,
                                [pt.x as f32, pt.y as f32],
                                &stop,
                            )?;
                            tr(lang, "Ракурс персонажа сброшен.", "Character view reset.")
                                .to_owned()
                        }
                        RotateAction::Left90 => {
                            let start_x = (vp_w * 0.72).max(step_px + 20.0).min(vp_w - 20.0);
                            target.rotate_viewport(
                                geom,
                                [start_x, cy],
                                -step_px,
                                right_button,
                                speed,
                                &stop,
                            )?;
                            tr(lang, "Поворот -90° выполнен.", "Rotated -90°.").to_owned()
                        }
                        RotateAction::Right90 => {
                            let start_x = (vp_w * 0.28).min((vp_w - step_px - 20.0).max(20.0));
                            target.rotate_viewport(
                                geom,
                                [start_x, cy],
                                step_px,
                                right_button,
                                speed,
                                &stop,
                            )?;
                            tr(lang, "Поворот +90° выполнен.", "Rotated +90°.").to_owned()
                        }
                        RotateAction::Flip180 => {
                            let double = step_px * 2.0;
                            if double <= vp_w * 0.72 {
                                let start_x = (vp_w * 0.16).min((vp_w - double - 20.0).max(20.0));
                                target.rotate_viewport(
                                    geom,
                                    [start_x, cy],
                                    double,
                                    right_button,
                                    speed,
                                    &stop,
                                )?;
                            } else {
                                let start_x = (vp_w * 0.28).min((vp_w - step_px - 20.0).max(20.0));
                                target.rotate_viewport(
                                    geom,
                                    [start_x, cy],
                                    step_px,
                                    right_button,
                                    speed,
                                    &stop,
                                )?;
                                target.rotate_viewport(
                                    geom,
                                    [start_x, cy],
                                    step_px,
                                    right_button,
                                    speed,
                                    &stop,
                                )?;
                            }
                            tr(lang, "Разворот 180° выполнен.", "Rotated 180°.").to_owned()
                        }
                    };
                    let (new_geom, new_capture) = target.focus_and_capture(restore_hwnd)?;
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

    fn cached_mural_plan(
        &mut self,
        preview_art: Option<&RgbaImage>,
        palette: &art::Palette,
        quality: Quality,
        custom_radius: u8,
        generation: u64,
    ) -> Option<Arc<Plan>> {
        let art = preview_art?;
        let mut hasher = DefaultHasher::new();
        generation.hash(&mut hasher);
        self.profile.tile_repeat.hash(&mut hasher);
        self.profile.mural_cols.hash(&mut hasher);
        self.profile.mural_rows.hash(&mut hasher);
        self.profile.mural_tile.hash(&mut hasher);
        self.profile.dither.hash(&mut hasher);
        quality.label().hash(&mut hasher);
        custom_radius.hash(&mut hasher);
        palette.colors.len().hash(&mut hasher);
        let key = hasher.finish();

        if let Some((cached_key, plan)) = &self.mural_plan_cache
            && *cached_key == key
        {
            return Some(Arc::clone(plan));
        }

        let sliced = apply_mural_and_tile(
            art,
            self.profile.tile_repeat,
            self.profile.mural_cols,
            self.profile.mural_rows,
            self.profile.mural_tile,
        );
        let quantized = art::quantize(&sliced, palette, self.profile.dither);
        let plan = plan::plan(&quantized, quality, custom_radius)
            .ok()
            .map(Arc::new)?;
        self.mural_plan_cache = Some((key, Arc::clone(&plan)));
        Some(plan)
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
                "Сначала нанесите татуировку, чтобы было с чем сравнивать.",
                "Paint a tattoo first before verifying coverage.",
            )
        })?;
        let canvas = self
            .last_canvas
            .or(match self.profile.corners {
                [Some(first), Some(last)] => Some(Canvas { first, last }),
                _ => None,
            })
            .ok_or_else(|| tr(lang, "Не задана область тату.", "Tattoo box is not set."))?;

        let width = u32::try_from(i64::from(canvas.last[0]) - i64::from(canvas.first[0]) + 1)
            .map_err(|_| tr(lang, "Некорректная ширина области.", "Invalid box width."))?;
        let height = u32::try_from(i64::from(canvas.last[1]) - i64::from(canvas.first[1]) + 1)
            .map_err(|_| tr(lang, "Некорректная высота области.", "Invalid box height."))?;

        // Focus target briefly so BitBlt sees fresh rendered skin, then restore WipeInk
        let _ = attached
            .target
            .focus_and_capture(external_win::current_app_hwnd());
        let after_canvas = attached
            .target
            .capture_region(canvas.first, [width, height])?;

        let missed = vision::find_missed_pixels_with_tolerance(
            expected,
            &after_canvas,
            None,
            self.verify_tolerance,
        );

        let (mw, mh) = (missed.missed_mask.size[0], missed.missed_mask.size[1]);
        let mut preview = RgbaImage::new(mw, mh);
        for y in 0..mh {
            for x in 0..mw {
                let idx = (y * mw + x) as usize;
                let want = expected.get_pixel(x, y).0;
                if missed.missed_mask.marked.get(idx).copied().unwrap_or(false) {
                    preview.put_pixel(x, y, Rgba([255, 72, 148, 235]));
                } else if want[3] >= 128 {
                    preview.put_pixel(x, y, Rgba([95, 210, 145, 160]));
                }
            }
        }
        let overlay_tex =
            (mw > 0 && mh > 0).then(|| widgets::upload(ctx, "post-paint-missed-preview", &preview));

        let coverage_pct = missed.coverage * 100.0;
        let msg = format!(
            "{}: {:.1}% ({} / {} px, {} {})",
            tr(lang, "Покрытие", "Coverage"),
            coverage_pct,
            missed.matched_pixels,
            missed.target_pixels,
            tr(lang, "пропущено", "missed"),
            missed.missed_pixels
        );
        self.verification = Some(Verification {
            coverage: missed.coverage,
            target_pixels: missed.target_pixels,
            matched_pixels: missed.matched_pixels,
            missed_pixels: missed.missed_pixels,
            touchup_target: missed.touchup_target,
            overlay_tex,
        });
        self.report(msg, false);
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
            self.external_paint.scan_windows(&ctx, true);
        }

        if self.project.layers.is_empty() && !self.external_paint.solid {
            widgets::card(ui, |ui| {
                ui.heading(tr(lang, "Выберите эскиз", "Choose a tattoo sketch"));
                ui.label(tr(
                    lang,
                    "Перетащите картинку в окно, вставьте из буфера (Ctrl+V) или выберите готовый шаблон ниже:",
                    "Drop an image anywhere, paste from clipboard (Ctrl+V), or pick a built-in preset below:",
                ));
                ui.horizontal(|ui| {
                    if widgets::action(ui, tr(lang, "📂 Загрузить файл", "📂 Open file")).clicked()
                    {
                        self.choose_art(&ctx);
                    }
                    if ui
                        .button(tr(lang, "📋 Вставить из буфера", "📋 Paste"))
                        .clicked()
                    {
                        self.import_paste();
                    }
                    if ui
                        .button(tr(lang, "🎨 Редактор эскиза", "🎨 Sketch Editor"))
                        .clicked()
                    {
                        self.page = super::Page::Designer;
                    }
                });
            });
            ui.add_space(8.0);
            widgets::eyebrow(
                ui,
                tr(lang, "ГОТОВЫЕ ТАТУ И КАМУФЛЯЖ", "READY TATTOOS & CAMO"),
            );
            self.preset_gallery(ui, true);
            return;
        }

        let total_w = ui.available_width();
        let wide = total_w >= 880.0;
        let left_w = if wide {
            (total_w * 0.63).clamp(440.0, total_w - 310.0)
        } else {
            total_w
        };
        let right_w = if wide {
            (total_w - left_w - 14.0).max(290.0)
        } else {
            total_w
        };

        let mut trigger_start: Option<bool> = None; // Some(is_touchup)
        let mut save_profile = false;
        let mut refresh_mask = false;

        let art_image = self
            .rendered
            .as_ref()
            .and_then(|r| r.high_res.as_ref().or(r.selected.as_ref().map(|s| &s.2)))
            .cloned();
        let art_aspect = art_image
            .as_ref()
            .filter(|i| i.height() > 0)
            .map(|i| i.width() as f32 / i.height() as f32);

        if wide {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(left_w);
                    self.paint_preview_column(
                        ui,
                        &ctx,
                        art_image.as_ref(),
                        art_aspect,
                        &mut save_profile,
                        &mut refresh_mask,
                    );
                });
                ui.add_space(4.0);
                ui.vertical(|ui| {
                    ui.set_width(right_w);
                    self.paint_controls_column(
                        ui,
                        &ctx,
                        &mut trigger_start,
                        &mut save_profile,
                        &mut refresh_mask,
                    );
                });
            });
        } else {
            self.paint_preview_column(
                ui,
                &ctx,
                art_image.as_ref(),
                art_aspect,
                &mut save_profile,
                &mut refresh_mask,
            );
            ui.add_space(8.0);
            self.paint_controls_column(
                ui,
                &ctx,
                &mut trigger_start,
                &mut save_profile,
                &mut refresh_mask,
            );
        }

        if refresh_mask {
            self.external_paint.refresh_body_mask(&ctx);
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
        refresh_mask: &mut bool,
    ) {
        let lang = self.prefs.lang;
        let generation = self.generation;
        let overlay_tex = self
            .external_paint
            .tattoo_overlay_texture(ctx, art_image, generation);
        widgets::card(ui, |ui| {
            // Quick 1-click Full-Body Camo bar right above preview
            let mut chosen_camo: Option<(&str, &[u8])> = None;
            ui.horizontal_wrapped(|ui| {
                ui.small(
                    RichText::new(tr(lang, "🎭 Камуфляж (фулл-бади):", "🎭 Full-body camo:"))
                        .color(MUTED),
                );
                for (idx, icon_ru, icon_en) in [
                    (4usize, "🌲 Лес", "🌲 Forest"),
                    (5, "❄ Зима", "❄ Winter"),
                    (6, "🏜 Пустыня", "🏜 Desert"),
                    (7, "🌑 Ночь", "🌑 Urban"),
                ] {
                    if let Some((name_ru, name_en, _, bytes)) = EXAMPLES.get(idx)
                        && ui
                            .small_button(tr(lang, icon_ru, icon_en))
                            .on_hover_text(tr(
                                lang,
                                "Натянуть бесшовный камуфляж на всё тело (2×2 + маска тела)",
                                "Apply seamless camo across full body (2×2 + body mask)",
                            ))
                            .clicked()
                    {
                        chosen_camo = Some((tr(lang, name_ru, name_en), *bytes));
                    }
                }
            });
            if let Some((camo_name, camo_bytes)) = chosen_camo {
                self.apply_preset_by_bytes(ctx, camo_name, camo_bytes, false);
                *save_profile = true;
                *refresh_mask = true;
                return;
            }

            let session = &mut self.external_paint;
            // Top preview toolbar: zone presets + overlay controls
            ui.horizontal_wrapped(|ui| {
                let has_attach = session.attached.is_some();
                if let (Some(rect), Some(attached)) =
                    (session.detected_sign_canvas, session.attached.as_ref())
                    && ui
                        .button(tr(lang, "🖼 По табличке", "🖼 Fit Sign"))
                        .on_hover_text(tr(
                            lang,
                            "Подогнать рамку точно под найденную табличку / холст",
                            "Snap painting box to detected sign canvas",
                        ))
                        .clicked()
                {
                    let origin = attached.geometry.origin;
                    session.profile.corners = [
                        Some([origin[0] + rect.left as i32, origin[1] + rect.top as i32]),
                        Some([
                            origin[0] + (rect.right as i32 - 1).max(rect.left as i32 + 16),
                            origin[1] + (rect.bottom as i32 - 1).max(rect.top as i32 + 16),
                        ]),
                    ];
                    if session.aspect_lock
                        && let Some(aspect) = art_aspect
                    {
                        session.fit_canvas_to_aspect(aspect);
                    }
                    *save_profile = true;
                    *refresh_mask = true;
                }
                for (zone, label_ru, label_en, tip_ru, tip_en) in [
                    (
                        BodyZone::Torso,
                        "🎯 Торс",
                        "🎯 Torso",
                        "Поставить рамку на грудь/торс персонажа",
                        "Fit tattoo rectangle onto character's torso",
                    ),
                    (
                        BodyZone::FullBody,
                        "🧍 Фулл-бади",
                        "🧍 Full Body",
                        "Растянуть на весь силуэт тела с автоматической маской кожи",
                        "Cover full character silhouette with body mask enabled",
                    ),
                    (
                        BodyZone::Head,
                        "👤 Лицо",
                        "👤 Head",
                        "Поставить рамку на голову/лицо",
                        "Fit tattoo rectangle onto head/face",
                    ),
                    (
                        BodyZone::Shoulder,
                        "💪 Плечо",
                        "💪 Shoulder",
                        "Поставить рамку на плечо/руку",
                        "Fit tattoo rectangle onto shoulder/arm",
                    ),
                ] {
                    if ui
                        .add_enabled(has_attach, egui::Button::new(tr(lang, label_ru, label_en)))
                        .on_hover_text(tr(lang, tip_ru, tip_en))
                        .clicked()
                    {
                        session.place_canvas_on_zone(zone);
                        if zone == BodyZone::FullBody {
                            session.profile.body_mask = true;
                        } else if session.aspect_lock
                            && let Some(aspect) = art_aspect
                        {
                            session.fit_canvas_to_aspect(aspect);
                        }
                        *save_profile = true;
                        *refresh_mask = true;
                    }
                }
                if ui
                    .checkbox(
                        &mut session.aspect_lock,
                        tr(lang, "🔒 Пропорции", "🔒 Aspect"),
                    )
                    .changed()
                {
                    if session.aspect_lock {
                        session.profile.stretch_fill = false;
                        if let Some(aspect) = art_aspect {
                            session.fit_canvas_to_aspect(aspect);
                        }
                    }
                    *save_profile = true;
                    *refresh_mask = true;
                }
                if ui
                    .checkbox(
                        &mut session.profile.stretch_fill,
                        tr(lang, "↔ Растянуть", "↔ Stretch"),
                    )
                    .on_hover_text(tr(
                        lang,
                        "Растянуть рисунок на всю ширину/высоту рамки (без пустых полей по бокам)",
                        "Stretch artwork to fill the entire box width and height",
                    ))
                    .changed()
                {
                    if session.profile.stretch_fill {
                        session.aspect_lock = false;
                    }
                    *save_profile = true;
                }
                ui.checkbox(
                    &mut session.preview_rust_palette,
                    tr(lang, "👁 Цвета Rust", "👁 Rust colors"),
                )
                .on_hover_text(tr(
                    lang,
                    "Показать наложение уже в реальных 32 цветах Rust с учётом дизеринга",
                    "Preview overlay quantized to the detected Rust palette",
                ));
                ui.add(
                    egui::Slider::new(&mut session.overlay_opacity, 0.2..=1.0)
                        .show_value(false)
                        .text(tr(lang, "Прозр.", "Opacity")),
                );
                if ui.small_button("−").clicked() {
                    session.preview_zoom = (session.preview_zoom - 0.25).clamp(1.0, 4.0);
                }
                if ui
                    .small_button(format!("{:.0}%", session.preview_zoom * 100.0))
                    .clicked()
                {
                    session.preview_zoom = 1.0;
                }
                if ui.small_button("+").clicked() {
                    session.preview_zoom = (session.preview_zoom + 0.25).clamp(1.0, 4.0);
                }
                if let [Some(first), Some(last)] = session.profile.corners {
                    let cw = (last[0] - first[0] + 1).max(0);
                    let ch = (last[1] - first[1] + 1).max(0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.monospace(format!("{cw}×{ch} px"));
                    });
                }
            });

            if let Some(attached) = &session.attached {
                let geom = attached.geometry;
                let img_w = attached.capture.width().max(1) as f32;
                let img_h = attached.capture.height().max(1) as f32;
                let max_w = ui.available_width().max(260.0);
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
                        let p1 = to_ui(last);
                        let canvas_ui = Rect::from_two_pos(p0, p1);

                        if let Some(mask_tex) = &session.body_mask_tex
                            && session.profile.body_mask
                        {
                            painter.image(mask_tex.id(), canvas_ui, uv, Color32::WHITE);
                        }

                        if let Some(t_tex) = &overlay_tex {
                            let draw_ui = if session.profile.stretch_fill {
                                canvas_ui
                            } else {
                                let [tw, th] = t_tex.resolution();
                                if tw > 0
                                    && th > 0
                                    && canvas_ui.width() > 1.0
                                    && canvas_ui.height() > 1.0
                                {
                                    let img_aspect = tw as f32 / th as f32;
                                    let box_aspect = canvas_ui.width() / canvas_ui.height();
                                    let size = if box_aspect > img_aspect {
                                        Vec2::new(
                                            canvas_ui.height() * img_aspect,
                                            canvas_ui.height(),
                                        )
                                    } else {
                                        Vec2::new(canvas_ui.width(), canvas_ui.width() / img_aspect)
                                    };
                                    Rect::from_center_size(canvas_ui.center(), size)
                                } else {
                                    canvas_ui
                                }
                            };
                            let alpha = (session.overlay_opacity.clamp(0.1, 1.0) * 255.0) as u8;
                            painter.image(
                                t_tex.id(),
                                draw_ui,
                                uv,
                                Color32::from_rgba_unmultiplied(255, 255, 255, alpha),
                            );
                            if (draw_ui.width() - canvas_ui.width()).abs() > 3.0
                                || (draw_ui.height() - canvas_ui.height()).abs() > 3.0
                            {
                                painter.rect_stroke(
                                    draw_ui,
                                    0.0,
                                    Stroke::new(
                                        1.0,
                                        Color32::from_rgba_unmultiplied(255, 255, 255, 130),
                                    ),
                                    egui::StrokeKind::Inside,
                                );
                            }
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
                            && let Some(pos) = response.interact_pointer_pos()
                        {
                            if let Some((handle, _, _)) = handles
                                .iter()
                                .find(|(_, h_pos, _)| h_pos.distance(pos) <= 15.0)
                            {
                                session.rect_drag = Some(RectDrag::Handle {
                                    handle: *handle,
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
                        && let Some(pos) = response.interact_pointer_pos()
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
                            session.aspect_lock.then_some(art_aspect).flatten(),
                            &mut session.profile.corners,
                        );
                    }

                    if response.drag_stopped() && session.rect_drag.is_some() {
                        session.rect_drag = None;
                        *save_profile = true;
                        *refresh_mask = true;
                    }
                });

                ui.small(tr(
                    lang,
                    "Перетаскивайте татуировку мышью внутри рамки, тяните углы/края для размера.",
                    "Drag inside to move the tattoo, drag corners/edges to resize.",
                ));
            } else {
                let (frame, _) = ui.allocate_exact_size(
                    Vec2::new(ui.available_width(), 360.0),
                    egui::Sense::hover(),
                );
                let p = ui.painter_at(frame);
                p.rect_filled(frame, 8, widgets::BASE);
                p.text(
                    frame.center(),
                    egui::Align2::CENTER_CENTER,
                    tr(
                        lang,
                        "Выберите окно Rust справа и нажмите «📸 Захватить окно и Vision»",
                        "Select Rust on the right and click '📸 Capture Window & Vision'",
                    ),
                    egui::FontId::proportional(15.0),
                    MUTED,
                );
            }

            // Verification overlay preview if available
            if let Some(ver) = &session.verification
                && let Some(tex) = &ver.overlay_tex
            {
                ui.separator();
                let color = if ver.coverage >= 0.96 {
                    SUCCESS
                } else {
                    ACCENT
                };
                ui.label(
                    RichText::new(format!(
                        "{}: {:.1}% ({} / {}, {}: {})",
                        tr(lang, "Проверка покрытия", "Coverage"),
                        ver.coverage * 100.0,
                        ver.matched_pixels,
                        ver.target_pixels,
                        tr(lang, "пропущено", "missed"),
                        ver.missed_pixels
                    ))
                    .strong()
                    .color(color),
                );
                let w = ui.available_width().clamp(140.0, 320.0);
                let res = tex.resolution_vec2();
                let h = (w * res.y / res.x.max(1.0)).clamp(70.0, 180.0);
                widgets::preview(ui, Some(tex), egui::vec2(w, h), "", egui::Sense::hover());
            }
        });
    }

    fn paint_controls_column(
        &mut self,
        ui: &mut Ui,
        ctx: &egui::Context,
        trigger_start: &mut Option<bool>,
        save_profile: &mut bool,
        refresh_mask: &mut bool,
    ) {
        let lang = self.prefs.lang;
        let image_ready = !self.rendering
            && self
                .rendered
                .as_ref()
                .and_then(|r| r.high_res.as_ref())
                .is_some();
        let selected_layer = self.project.layers.get(self.selected);
        let show_bg_fix = selected_layer.is_some_and(|l| {
            let asset = &self.project.assets[l.asset];
            !l.settings.remove_background
                && !is_camo_name(&asset.name)
                && has_opaque_background(&asset.image)
        });
        let active_plan = if self.external_paint.profile.mural_cols > 1
            || self.external_paint.profile.mural_rows > 1
            || self.external_paint.profile.tile_repeat > 1
        {
            let preview_art = self
                .rendered
                .as_ref()
                .and_then(|r| r.selected.as_ref().map(|s| &s.2));
            self.external_paint.cached_mural_plan(
                preview_art,
                &self.project.palette,
                self.project.quality,
                self.project.custom_radius,
                self.generation,
            )
        } else {
            self.rendered
                .as_ref()
                .and_then(|r| r.plan.as_ref().ok())
                .cloned()
        };
        let bucket_active =
            self.external_paint.profile.bucket_prefill && self.external_paint.bucket_tool.is_some();
        let speed_preset = self.external_paint.profile.speed.to_preset();
        let stroke_hint = active_plan.as_ref().map(|p| {
            let mut cols: Vec<[u8; 3]> = Vec::new();
            for s in &p.strokes {
                let rgb = [s.color[0], s.color[1], s.color[2]];
                if !cols.contains(&rgb) {
                    cols.push(rgb);
                }
            }
            let eta_secs = estimate_eta_seconds(p, speed_preset, bucket_active);
            (p.strokes.len(), cols.len(), eta_secs)
        });
        let art_sig = self
            .rendered
            .as_ref()
            .and_then(|r| r.high_res.as_ref())
            .map_or(0, artwork_signature);

        // BLOCK 1: Window & Vision
        widgets::card(ui, |ui| {
            widgets::eyebrow(ui, tr(lang, "1. ОКНО И VISION", "1. WINDOW & VISION"));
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
                egui::ComboBox::from_id_salt("ext-window-selector")
                    .width((ui.available_width() - 42.0).max(160.0))
                    .selected_text(selected_label)
                    .show_ui(ui, |ui| {
                        for cand in &session.windows {
                            let tag = match cand.kind {
                                TargetKind::Rust => "🦀 ",
                                TargetKind::Paint => "🎨 ",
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
                            ui.selectable_value(&mut session.selected_hwnd, Some(cand.hwnd), text);
                        }
                    });
                if ui
                    .button("🔄")
                    .on_hover_text(tr(lang, "Обновить список окон", "Refresh windows"))
                    .clicked()
                {
                    session.scan_windows(ctx, false);
                }
            });

            if widgets::action(
                ui,
                tr(
                    lang,
                    "📸 Захватить окно и Vision",
                    "📸 Capture Window & Vision",
                ),
            )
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
                        EditorKind::SignEditor => tr(
                            lang,
                            "🎨 Редактор картин / табличек (64 цв.)",
                            "🎨 Sign / Art Editor (64 colors)",
                        ),
                        EditorKind::TattooChair => tr(
                            lang,
                            "🪑 Тату-кресло (32 цв.)",
                            "🪑 Tattoo Chair (32 colors)",
                        ),
                    };
                    widgets::badge(ui, editor_label, true);
                }
                let sw_count = session.profile.swatches.len();
                widgets::badge(
                    ui,
                    &if sw_count > 0 {
                        format!("🎨 {}: {sw_count}", tr(lang, "Палитра", "Palette"))
                    } else {
                        tr(lang, "⚠ Палитра", "⚠ No palette").into()
                    },
                    sw_count > 0,
                );
                let sl_w = session.profile.slider_width_px();
                widgets::badge(
                    ui,
                    &match sl_w {
                        Some(w) => format!("📏 РАЗМЕР: {w}px"),
                        None => tr(lang, "⚠ Слайдер", "⚠ No slider").into(),
                    },
                    sl_w.is_some(),
                );
                let mask_ok = session.profile.body_mask && session.body_mask.is_some();
                widgets::badge(
                    ui,
                    tr(
                        lang,
                        if mask_ok {
                            "🧍 Маска: OK"
                        } else if session.profile.body_mask {
                            "🧍 Маска: ждёт кадр"
                        } else {
                            "🧍 Маска: выкл"
                        },
                        if mask_ok {
                            "🧍 Mask: OK"
                        } else {
                            "🧍 Mask: off"
                        },
                    ),
                    mask_ok,
                );
            });

            if !session.profile.swatches.is_empty() {
                ui.add_space(4.0);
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
                            .on_hover_text(format!(
                                "#{} ({r}, {g}, {b}): {}",
                                idx + 1,
                                tr(lang, "клик для теста", "click to test")
                            ))
                            .clicked()
                        {
                            clicked_swatch = Some((idx, sw.point, sw.color));
                        }
                    }
                });
                if let Some((idx, pt, [r, g, b])) = clicked_swatch {
                    session.color = idx;
                    if let Some(attached) = &session.attached {
                        let stop = Arc::new(AtomicBool::new(false));
                        match attached.target.click_ui(attached.geometry, pt, &stop) {
                            Ok(()) => session.report(
                                format!("Тест клика по цвету #{} ({r},{g},{b}) выполнен.", idx + 1),
                                false,
                            ),
                            Err(err) => session.report(err, true),
                        }
                    }
                }
            }

            // Character rotation bar (Tattoo Chair)
            if session.detected_editor != Some(EditorKind::SignEditor) {
                ui.separator();
                let mut rotate_action = None;
                let can_rotate =
                    session.attached.is_some() && !session.busy() && session.rotate_rx.is_none();
                ui.horizontal_wrapped(|ui| {
                    ui.small(
                        RichText::new(tr(lang, "🔄 Поворот перса:", "🔄 Rotate char:")).strong(),
                    );
                    ui.add_enabled_ui(can_rotate, |ui| {
                        if ui.small_button("⟲ -90°").clicked() {
                            rotate_action = Some(RotateAction::Left90);
                        }
                        if ui.small_button("🔄 180°").clicked() {
                            rotate_action = Some(RotateAction::Flip180);
                        }
                        if ui.small_button("⟳ +90°").clicked() {
                            rotate_action = Some(RotateAction::Right90);
                        }
                        if ui
                            .small_button(tr(lang, "⌖ Сброс", "⌖ Reset"))
                            .on_hover_text(tr(
                                lang,
                                "Сбросить ракурс кнопкой камеры",
                                "Reset camera via top-left reset button",
                            ))
                            .clicked()
                        {
                            rotate_action = Some(RotateAction::Reset);
                        }
                    });
                    if session.rotate_rx.is_some() {
                        ui.spinner();
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.small(tr(lang, "Шаг 90°:", "90° step:"));
                    if ui
                        .add(
                            egui::DragValue::new(&mut session.profile.rotate_step_px)
                                .range(80.0..=500.0)
                                .speed(2.0)
                                .suffix(" px"),
                        )
                        .changed()
                    {
                        *save_profile = true;
                    }
                    if ui
                        .selectable_label(
                            session.profile.rotate_right_button,
                            tr(lang, "ПКМ", "RMB"),
                        )
                        .clicked()
                        && !session.profile.rotate_right_button
                    {
                        session.profile.rotate_right_button = true;
                        *save_profile = true;
                    }
                    if ui
                        .selectable_label(
                            !session.profile.rotate_right_button,
                            tr(lang, "ЛКМ", "LMB"),
                        )
                        .clicked()
                        && session.profile.rotate_right_button
                    {
                        session.profile.rotate_right_button = false;
                        *save_profile = true;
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
                            "⚠ У эскиза есть сплошной фон: лучше убрать перед набивкой.",
                            "⚠ Artwork has a solid background: remove it before painting.",
                        ))
                        .color(widgets::WARN)
                        .size(12.5),
                    );
                    if ui
                        .small_button(tr(lang, "✂ Убрать фон", "✂ Remove background"))
                        .clicked()
                    {
                        self.checkpoint();
                        self.project.layers[self.selected]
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

            ui.horizontal(|ui| {
                ui.label(tr(lang, "Скорость:", "Speed:"));
                egui::ComboBox::from_id_salt("paint-speed-clean")
                    .selected_text(speed.label(lang))
                    .show_ui(ui, |ui| {
                        for sp in SavedSpeed::ALL {
                            ui.selectable_value(&mut speed, sp, sp.label(lang));
                        }
                    });
            });

            ui.horizontal(|ui| {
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
                    });
            });

            ui.horizontal(|ui| {
                ui.label(tr(lang, "Повтор (паттерн):", "Pattern repeat:"));
                for (n, lbl) in [(1u8, "1×"), (2, "2×2"), (3, "3×3")] {
                    ui.selectable_value(&mut tile_repeat, n, lbl);
                }
            });

            // Mural Grid selector
            ui.horizontal_wrapped(|ui| {
                ui.label(tr(lang, "🖼 Мурал:", "🖼 Mural Grid:"));
                for (c, r, lbl) in [
                    (1u8, 1u8, "1×1"),
                    (2, 1, "2×1"),
                    (2, 2, "2×2"),
                    (3, 2, "3×2"),
                    (3, 3, "3×3"),
                ] {
                    if ui
                        .selectable_label(mural_cols == c && mural_rows == r, lbl)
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
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        for row in 0..mural_rows {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::splat(3.0);
                                for col in 0..mural_cols {
                                    let idx = usize::from(row) * usize::from(mural_cols)
                                        + usize::from(col);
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
                                    if ui.add(btn).clicked() {
                                        mural_tile = idx;
                                    }
                                }
                            });
                        }
                    });
                    ui.vertical(|ui| {
                        let col = (mural_tile % usize::from(mural_cols)) + 1;
                        let row = (mural_tile / usize::from(mural_cols)) + 1;
                        ui.small(
                            RichText::new(format!(
                                "{} {}/{} ({col},{row})",
                                tr(lang, "Тайл", "Tile"),
                                mural_tile + 1,
                                mural_total
                            ))
                            .color(MUTED),
                        );
                        if ui
                            .small_button(tr(lang, "➡ Следующий тайл", "➡ Next tile"))
                            .clicked()
                        {
                            mural_tile = (mural_tile + 1) % mural_total;
                        }
                    });
                });
            }

            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut dither, tr(lang, "Дизеринг", "Dithering"));
                ui.checkbox(&mut body_mask, tr(lang, "Маска тела", "Body mask"));
                ui.checkbox(
                    &mut multi_brush,
                    tr(lang, "Умная кисть", "Smart multi-brush"),
                );
            });
            ui.horizontal_wrapped(|ui| {
                if has_hard_brush {
                    ui.checkbox(
                        &mut solid_hard_brush,
                        tr(lang, "⚪ Твёрдая кисть (#3)", "⚪ Solid hard brush (#3)"),
                    )
                    .on_hover_text(tr(
                        lang,
                        "Автоматически выбирает плотную круглую кисть вместо размытого аэрографа по умолчанию",
                        "Auto-selects Rust's crisp solid round brush (#3) instead of the default soft airbrush",
                    ));
                }
                if has_bucket {
                    ui.checkbox(
                        &mut bucket_prefill,
                        tr(
                            lang,
                            "🪣 Заливка фона (Bucket)",
                            "🪣 Bucket pre-fill background",
                        ),
                    );
                }
                ui.checkbox(
                    &mut record_timelapse,
                    tr(lang, "🎬 Таймлапс GIF", "🎬 Record Timelapse GIF"),
                );
            });

            if speed != self.external_paint.profile.speed {
                self.external_paint.profile.speed = speed;
                *save_profile = true;
            }
            if tile_repeat != self.external_paint.profile.tile_repeat {
                self.external_paint.profile.tile_repeat = tile_repeat;
                self.external_paint.tattoo_overlay_cache = None;
                self.external_paint.mural_plan_cache = None;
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
                self.external_paint.mural_plan_cache = None;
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
                *refresh_mask = true;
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
                    "🛠 Ручная калибровка (Ctrl+Shift+F8)",
                    "🛠 Manual calibration (Ctrl+Shift+F8)",
                ),
                |ui| {
                    let session = &mut self.external_paint;
                    ui.horizontal_wrapped(|ui| {
                        for (label, capture) in [
                            (tr(lang, "Угол ЛВ", "Top-left"), Capture::First),
                            (tr(lang, "Угол ПН", "Bottom-right"), Capture::Last),
                            (tr(lang, "+ Цвет", "+ Swatch"), Capture::Swatch),
                            (tr(lang, "Слайдер Л", "Slider L"), Capture::SliderStart),
                            (tr(lang, "Слайдер П", "Slider R"), Capture::SliderEnd),
                            (tr(lang, "Тонкая кн.", "Fine btn"), Capture::Fine),
                            (tr(lang, "Толстая кн.", "Coarse btn"), Capture::Coarse),
                            (tr(lang, "Замер Л", "Mark L"), Capture::BrushLeft),
                            (tr(lang, "Замер П", "Mark R"), Capture::BrushRight),
                        ] {
                            if ui.small_button(label).clicked() {
                                session.arm(ctx, capture, lang);
                            }
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add(
                                egui::DragValue::new(&mut session.profile.brush_min_px)
                                    .range(1..=64)
                                    .suffix(" px мин"),
                            )
                            .changed()
                        {
                            session.profile.brush_max_px = session
                                .profile
                                .brush_max_px
                                .max(session.profile.brush_min_px);
                            *save_profile = true;
                        }
                        if ui
                            .add(
                                egui::DragValue::new(&mut session.profile.brush_max_px)
                                    .range(session.profile.brush_min_px..=128)
                                    .suffix(" px макс"),
                            )
                            .changed()
                        {
                            *save_profile = true;
                        }
                        if ui
                            .add(
                                egui::Slider::new(&mut session.profile.alpha_threshold, 1..=255)
                                    .text(tr(lang, "Порог альфы", "Alpha")),
                            )
                            .changed()
                        {
                            *save_profile = true;
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.add(
                            egui::DragValue::new(&mut session.delay)
                                .range(0..=250)
                                .suffix(" ms"),
                        );
                        if ui
                            .checkbox(
                                &mut session.profile.verify_swatches,
                                tr(lang, "Строгая проверка цвета", "Strict swatch check"),
                            )
                            .changed()
                        {
                            *save_profile = true;
                        }
                        ui.checkbox(
                            &mut session.solid,
                            tr(lang, "Заливка одним цветом", "Solid fill"),
                        );
                    });
                },
            );
        });

        // BLOCK 3: Start / Controls / Verify & Touch-up
        widgets::card(ui, |ui| {
            widgets::eyebrow(ui, tr(lang, "3. ЗАПУСК", "3. PAINT"));
            let session = &mut self.external_paint;
            if let Some(progress) = session.progress() {
                if progress.preparing {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(tr(
                            lang,
                            "Строим оптимальный маршрут кисти…",
                            "Planning brush strokes…",
                        ));
                    });
                }
                let frac = fraction(&progress);
                ui.add(egui::ProgressBar::new(frac).text(format!(
                    "{} · {} / {}",
                    progress.state.label(),
                    progress.sent,
                    progress.total
                )));
                ui.small(&progress.detail);

                ui.horizontal_wrapped(|ui| {
                    match progress.state {
                        ExecutionState::Ready | ExecutionState::Paused
                            if !progress.armed && !progress.preparing =>
                        {
                            if widgets::action(ui, tr(lang, "▶ Продолжить", "▶ Resume")).clicked()
                            {
                                session.command(Command::ArmStartResume);
                            }
                        }
                        ExecutionState::Running
                            if ui.button(tr(lang, "⏸ Пауза", "⏸ Pause")).clicked() =>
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
                            .button(tr(lang, "⏹ Стоп (Esc)", "⏹ Stop (Esc)"))
                            .clicked()
                        {
                            session.stop();
                        }
                    } else if widgets::action(ui, tr(lang, "Готово", "Done")).clicked() {
                        session.job = None;
                    }
                    if ui.button(tr(lang, "Монитор", "Monitor")).clicked() {
                        self.monitor.open = true;
                    }
                });
            } else {
                if let Some((strokes, colors, eta_secs)) = stroke_hint {
                    let eta_text = format_eta(eta_secs, lang);
                    ui.small(
                        RichText::new(format!(
                            "📊 {}: ~{strokes} · {}: {colors} · ⏱ {eta_text}",
                            tr(lang, "Штрихов", "Strokes"),
                            tr(lang, "Цветов", "Colors"),
                        ))
                        .color(MUTED),
                    );
                }
                if let Some(cp) = session.saved_checkpoint.clone() {
                    let pct = cp.progress_percent();
                    let matches_art = art_sig != 0 && cp.artwork_sig == art_sig;
                    let mut do_resume = false;
                    let mut do_discard = false;
                    ui.horizontal_wrapped(|ui| {
                        let resume_lbl = format!(
                            "▶ {} ({pct}% · {}/{})",
                            tr(lang, "Продолжить", "Resume"),
                            cp.cursor,
                            cp.total_strokes
                        );
                        let tip = if matches_art {
                            format!(
                                "{}: {}",
                                tr(lang, "Чекпоинт текущего эскиза", "Matches current sketch"),
                                cp.label
                            )
                        } else {
                            format!(
                                "{}: {}",
                                tr(lang, "Сохранённый план", "Saved plan"),
                                cp.label
                            )
                        };
                        if ui
                            .add_enabled(
                                session.attached.is_some(),
                                egui::Button::new(RichText::new(resume_lbl).strong()),
                            )
                            .on_hover_text(tip)
                            .clicked()
                        {
                            do_resume = true;
                        }
                        if ui.button(tr(lang, "✖ Сбросить", "✖ Discard")).clicked() {
                            do_discard = true;
                        }
                    });
                    if do_resume {
                        match session.start_resume_checkpoint(ctx, &cp, self.generation, lang) {
                            Ok(true) => {
                                self.monitor.open = true;
                            }
                            Ok(false) => {}
                            Err(err) => session.report(err, true),
                        }
                    } else if do_discard {
                        session.discard_checkpoint(lang);
                    }
                }
                let ready = (session.solid || image_ready) && session.is_prepared();
                ui.add_enabled_ui(ready, |ui| {
                    let btn = egui::Button::new(
                        RichText::new(tr(
                            lang,
                            "▶ СТАРТ (Ctrl+Shift+F9)",
                            "▶ START (Ctrl+Shift+F9)",
                        ))
                        .size(16.5)
                        .strong()
                        .color(widgets::BASE),
                    )
                    .fill(ACCENT)
                    .min_size(Vec2::new(ui.available_width(), 42.0));
                    if ui.add(btn).clicked() {
                        *trigger_start = Some(false);
                    }
                });
            }

            let session = &mut self.external_paint;
            if let Some(gif_path) = session.last_timelapse_path.clone() {
                let file_name = gif_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("timelapse.gif");
                ui.horizontal_wrapped(|ui| {
                    ui.small(
                        RichText::new(format!(
                            "🎬 {}: {file_name}",
                            tr(lang, "Таймлапс сохранён", "Timelapse saved")
                        ))
                        .color(SUCCESS),
                    );
                    if ui
                        .small_button(tr(lang, "📂 Открыть папку", "📂 Open folder"))
                        .clicked()
                    {
                        open_in_explorer(&gif_path);
                    }
                });
            }
            if session.last_expected_target.is_some() && session.attached.is_some() {
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .button(tr(lang, "🔍 Проверить и докрасить", "🔍 Verify & Touch-up"))
                        .clicked()
                    {
                        match session.verify_coverage(ctx, lang) {
                            Ok(()) => {
                                if session
                                    .verification
                                    .as_ref()
                                    .is_some_and(|v| v.missed_pixels > 0)
                                {
                                    *trigger_start = Some(true);
                                }
                            }
                            Err(err) => session.report(err, true),
                        }
                    }
                });
            }

            if !self.external_paint.message.is_empty() {
                ui.small(RichText::new(&self.external_paint.message).color(
                    if self.external_paint.error {
                        ACCENT
                    } else {
                        MUTED
                    },
                ));
            }
        });
    }

    pub(super) fn start_external_painting(&mut self, ctx: &egui::Context, is_touchup: bool) {
        let artwork = if is_touchup {
            self.external_paint
                .verification
                .as_ref()
                .map(|v| v.touchup_target.clone())
        } else if self.external_paint.solid {
            None
        } else {
            let repeat = self.external_paint.profile.tile_repeat;
            let mural_cols = self.external_paint.profile.mural_cols;
            let mural_rows = self.external_paint.profile.mural_rows;
            let mural_tile = self.external_paint.profile.mural_tile;
            self.rendered
                .as_ref()
                .and_then(|render| render.high_res.as_ref())
                .map(|img| apply_mural_and_tile(img, repeat, mural_cols, mural_rows, mural_tile))
        };
        let result = self.external_paint.prepare(
            ctx,
            artwork,
            self.project.quality,
            self.project.custom_radius,
            self.generation,
            is_touchup,
            self.prefs.lang,
        );
        match result {
            Ok(()) => {
                // Zero-friction start: bring Rust to foreground & start immediately;
                // fallback to ArmStartResume if focusing fails.
                let focused = self
                    .external_paint
                    .attached
                    .as_ref()
                    .is_some_and(|a| a.target.focus_and_capture(None).is_ok());
                if focused {
                    self.external_paint.command(Command::StartResume);
                } else {
                    self.external_paint.command(Command::ArmStartResume);
                }
                self.monitor.open = true;
            }
            Err(error) => self.external_paint.report(error, true),
        }
    }

    pub(super) fn external_monitor(&mut self, ctx: &egui::Context) -> bool {
        let Some(progress) = self.external_paint.progress() else {
            return false;
        };
        let state = match progress.state {
            ExecutionState::Ready => RunState::Idle,
            ExecutionState::Running => RunState::Running,
            ExecutionState::Paused => RunState::Paused,
            ExecutionState::Completed | ExecutionState::Stopped => RunState::Finished,
        };
        let snapshot = Snapshot {
            guidance: progress.detail.clone(),
            progress: fraction(&progress),
            elapsed: progress.elapsed,
            eta: Some(progress.eta),
            color: progress
                .color
                .map(|[r, g, b, a]| Color32::from_rgba_unmultiplied(r, g, b, a)),
            region: self
                .external_paint
                .attached
                .as_ref()
                .map(|target| target.target.label().to_owned()),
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
    let w = geom.size[0] as i32;
    let h = geom.size[1] as i32;
    let min_x = geom.origin[0];
    let min_y = geom.origin[1];
    let max_x = geom.origin[0] + w - 1;
    let max_y = geom.origin[1] + h - 1;

    match drag {
        RectDrag::Move {
            anchor,
            orig_first,
            orig_last,
        } => {
            let dx = ((pos.x - anchor.x) / sx).round() as i32;
            let dy = ((pos.y - anchor.y) / sy).round() as i32;
            let rw = orig_last[0] - orig_first[0];
            let rh = orig_last[1] - orig_first[1];
            let nx = (orig_first[0] - min_x + dx).clamp(0, (w - 1 - rw).max(0));
            let ny = (orig_first[1] - min_y + dy).clamp(0, (h - 1 - rh).max(0));
            *corners = [
                Some([min_x + nx, min_y + ny]),
                Some([min_x + nx + rw, min_y + ny + rh]),
            ];
        }
        RectDrag::Handle {
            handle,
            orig_first,
            orig_last,
        } => {
            let pt = to_screen(pos);
            let mut f = orig_first;
            let mut l = orig_last;
            let orig_w = (orig_last[0] - orig_first[0]).max(16) as f32;
            let orig_h = (orig_last[1] - orig_first[1]).max(16) as f32;

            let fit_corner = |anchor: Point, target: Point, aspect: f32| -> (Point, Point) {
                let right = target[0] >= anchor[0];
                let down = target[1] >= anchor[1];
                let avail_w = if right {
                    max_x - anchor[0]
                } else {
                    anchor[0] - min_x
                }
                .max(16);
                let avail_h = if down {
                    max_y - anchor[1]
                } else {
                    anchor[1] - min_y
                }
                .max(16);
                let dw = (target[0] - anchor[0]).abs().max(16) as f32;
                let dh = (target[1] - anchor[1]).abs().max(16) as f32;
                let rel_w = (dw / orig_w - 1.0).abs();
                let rel_h = (dh / orig_h - 1.0).abs();
                let desired_w = if rel_w >= rel_h { dw } else { dh * aspect };
                let max_w = (avail_w as f32).min(avail_h as f32 * aspect).max(16.0);
                let rw = desired_w.clamp(16.0, max_w);
                let rh = (rw / aspect).clamp(16.0, avail_h as f32);
                let rw_i = rw.round() as i32;
                let rh_i = rh.round() as i32;
                let fx = if right { anchor[0] } else { anchor[0] - rw_i };
                let fy = if down { anchor[1] } else { anchor[1] - rh_i };
                let lx = if right { anchor[0] + rw_i } else { anchor[0] };
                let ly = if down { anchor[1] + rh_i } else { anchor[1] };
                ([fx, fy], [lx, ly])
            };

            match handle {
                ResizeHandle::TopLeft => {
                    if let Some(aspect) = aspect_lock {
                        let clamped = [pt[0].min(orig_last[0] - 16), pt[1].min(orig_last[1] - 16)];
                        (f, l) = fit_corner(orig_last, clamped, aspect);
                    } else {
                        f[0] = pt[0].min(l[0] - 16);
                        f[1] = pt[1].min(l[1] - 16);
                    }
                }
                ResizeHandle::TopRight => {
                    if let Some(aspect) = aspect_lock {
                        let anchor = [orig_first[0], orig_last[1]];
                        let clamped = [pt[0].max(anchor[0] + 16), pt[1].min(anchor[1] - 16)];
                        (f, l) = fit_corner(anchor, clamped, aspect);
                    } else {
                        l[0] = pt[0].max(f[0] + 16);
                        f[1] = pt[1].min(l[1] - 16);
                    }
                }
                ResizeHandle::BottomRight => {
                    if let Some(aspect) = aspect_lock {
                        let clamped =
                            [pt[0].max(orig_first[0] + 16), pt[1].max(orig_first[1] + 16)];
                        (f, l) = fit_corner(orig_first, clamped, aspect);
                    } else {
                        l[0] = pt[0].max(f[0] + 16);
                        l[1] = pt[1].max(f[1] + 16);
                    }
                }
                ResizeHandle::BottomLeft => {
                    if let Some(aspect) = aspect_lock {
                        let anchor = [orig_last[0], orig_first[1]];
                        let clamped = [pt[0].min(anchor[0] - 16), pt[1].max(anchor[1] + 16)];
                        (f, l) = fit_corner(anchor, clamped, aspect);
                    } else {
                        f[0] = pt[0].min(l[0] - 16);
                        l[1] = pt[1].max(f[1] + 16);
                    }
                }
                ResizeHandle::Top => {
                    f[1] = pt[1].min(l[1] - 16);
                    if let Some(aspect) = aspect_lock {
                        let cx = (f[0] + l[0]) as f32 * 0.5;
                        let max_span_w = (max_x - min_x).max(16) as f32;
                        let avail_h = (l[1] - min_y).max(16) as f32;
                        let nh =
                            ((l[1] - f[1]) as f32).clamp(16.0, avail_h.min(max_span_w / aspect));
                        let nw = (nh * aspect).clamp(16.0, max_span_w);
                        f[1] = l[1] - nh.round() as i32;
                        f[0] = (cx - nw * 0.5)
                            .round()
                            .clamp(min_x as f32, (max_x as f32 - nw).max(min_x as f32))
                            as i32;
                        l[0] = (f[0] + nw.round() as i32).clamp(f[0] + 16, max_x);
                    }
                }
                ResizeHandle::Bottom => {
                    l[1] = pt[1].max(f[1] + 16);
                    if let Some(aspect) = aspect_lock {
                        let cx = (f[0] + l[0]) as f32 * 0.5;
                        let max_span_w = (max_x - min_x).max(16) as f32;
                        let avail_h = (max_y - f[1]).max(16) as f32;
                        let nh =
                            ((l[1] - f[1]) as f32).clamp(16.0, avail_h.min(max_span_w / aspect));
                        let nw = (nh * aspect).clamp(16.0, max_span_w);
                        l[1] = f[1] + nh.round() as i32;
                        f[0] = (cx - nw * 0.5)
                            .round()
                            .clamp(min_x as f32, (max_x as f32 - nw).max(min_x as f32))
                            as i32;
                        l[0] = (f[0] + nw.round() as i32).clamp(f[0] + 16, max_x);
                    }
                }
                ResizeHandle::Left => {
                    f[0] = pt[0].min(l[0] - 16);
                    if let Some(aspect) = aspect_lock {
                        let cy = (f[1] + l[1]) as f32 * 0.5;
                        let max_span_h = (max_y - min_y).max(16) as f32;
                        let avail_w = (l[0] - min_x).max(16) as f32;
                        let nw =
                            ((l[0] - f[0]) as f32).clamp(16.0, avail_w.min(max_span_h * aspect));
                        let nh = (nw / aspect).clamp(16.0, max_span_h);
                        f[0] = l[0] - nw.round() as i32;
                        f[1] = (cy - nh * 0.5)
                            .round()
                            .clamp(min_y as f32, (max_y as f32 - nh).max(min_y as f32))
                            as i32;
                        l[1] = (f[1] + nh.round() as i32).clamp(f[1] + 16, max_y);
                    }
                }
                ResizeHandle::Right => {
                    l[0] = pt[0].max(f[0] + 16);
                    if let Some(aspect) = aspect_lock {
                        let cy = (f[1] + l[1]) as f32 * 0.5;
                        let max_span_h = (max_y - min_y).max(16) as f32;
                        let avail_w = (max_x - f[0]).max(16) as f32;
                        let nw =
                            ((l[0] - f[0]) as f32).clamp(16.0, avail_w.min(max_span_h * aspect));
                        let nh = (nw / aspect).clamp(16.0, max_span_h);
                        l[0] = f[0] + nw.round() as i32;
                        f[1] = (cy - nh * 0.5)
                            .round()
                            .clamp(min_y as f32, (max_y as f32 - nh).max(min_y as f32))
                            as i32;
                        l[1] = (f[1] + nh.round() as i32).clamp(f[1] + 16, max_y);
                    }
                }
            }
            *corners = [Some(f), Some(l)];
        }
        RectDrag::New { anchor } => {
            let a = to_screen(anchor);
            let b = to_screen(pos);
            let f = [a[0].min(b[0]), a[1].min(b[1])];
            let mut l = [a[0].max(b[0]).max(f[0] + 16), a[1].max(b[1]).max(f[1] + 16)];
            if let Some(aspect) = aspect_lock {
                let avail_w = (max_x - f[0]).max(16) as f32;
                let avail_h = (max_y - f[1]).max(16) as f32;
                let nw = ((l[0] - f[0]) as f32).clamp(16.0, avail_w.min(avail_h * aspect));
                let nh = (nw / aspect).clamp(16.0, avail_h);
                l[0] = f[0] + nw.round() as i32;
                l[1] = f[1] + nh.round() as i32;
            }
            *corners = [Some(f), Some(l)];
        }
    }
}

/// Extracts the body silhouette mask from the full left character viewport (`0..sidebar_x`)
/// where the studio backdrop perimeter is visible, then crops/samples it to `canvas_rect`.
/// Calling `extract_body_mask` directly on a tight torso `canvas_rect` would mistake skin along
/// the rect perimeter for background!
pub(super) fn extract_canvas_body_mask(
    capture: &RgbaImage,
    sidebar_x: u32,
    canvas_rect: PixelRect,
) -> Mask {
    let (img_w, img_h) = capture.dimensions();
    let vp_right = sidebar_x.clamp(16, img_w);
    let vp = PixelRect::new(0, 0, vp_right, img_h);
    let vp_mask = vision::extract_body_mask(capture, vp);

    let cw = canvas_rect.width().clamp(1, 512);
    let ch = canvas_rect.height().clamp(1, 512);
    let mut marked = Vec::with_capacity((cw * ch) as usize);
    for y in 0..ch {
        let img_y =
            canvas_rect.top as f32 + (y as f32 + 0.5) * canvas_rect.height() as f32 / ch as f32;
        let v = (img_y / img_h.max(1) as f32).clamp(0.0, 0.9999);
        for x in 0..cw {
            let img_x =
                canvas_rect.left as f32 + (x as f32 + 0.5) * canvas_rect.width() as f32 / cw as f32;
            let u = (img_x / vp_right.max(1) as f32).clamp(0.0, 0.9999);
            marked.push(vp_mask.at_normalized(u, v));
        }
    }
    Mask {
        bounds: canvas_rect,
        size: [cw, ch],
        marked,
    }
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

pub(super) fn estimate_eta_seconds(plan: &Plan, preset: SpeedPreset, bucket_enabled: bool) -> f64 {
    let timing = preset.timing_ms();
    let bucket_ms = if bucket_enabled {
        timing.ui_click_ms * 4.0
    } else {
        0.0
    };
    execution::estimate_paint_seconds(
        plan,
        timing.stroke_step_ms,
        timing.stroke_overhead_ms,
        timing.ui_click_ms,
        timing.slider_set_ms,
        bucket_ms,
    )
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
    let raw = image.as_raw();
    let step = (raw.len() / 2048).max(1);
    for b in raw.iter().step_by(step) {
        b.hash(&mut hasher);
    }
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

fn fraction(progress: &Progress) -> f32 {
    if progress.total == 0 {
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
    use wipeink_core::external::{self, BodyMask, MaskSpace, PrepareOptions};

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

        // 37x24 green header icon at (1870, 161) — must be ignored by detect_brush_slider!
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
        let geom = Geometry {
            origin: [100, 50],
            size: [1920, 1080],
            dpi: 96,
        };
        assert!(profile.is_canvas_oversized(geom));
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
        let mask = extract_canvas_body_mask(&frame, sidebar_x, torso);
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
            space: MaskSpace::Canvas,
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
            let p_start = prepared.mapping.screen(stroke.start).unwrap();
            let p_end = prepared.mapping.screen(stroke.end).unwrap();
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
        let full_body = vision::suggest_zone_placement(&frame, Some(sidebar_x), BodyZone::FullBody)
            .expect("suggest_zone_placement(FullBody) must succeed");
        assert!(full_body.top <= 120 && full_body.bottom >= 960);
        assert!(full_body.height() > torso.height() * 2);
    }

    #[test]
    fn built_in_tattoo_presets_and_opaque_bg_check_work() {
        for &(name_ru, _, _, bytes) in super::super::EXAMPLES.iter() {
            let decoded = art::decode(bytes)
                .unwrap_or_else(|e| panic!("preset {name_ru} failed to decode: {e}"));
            assert!(
                decoded.width() >= 64 && decoded.height() >= 64,
                "preset {name_ru} too small"
            );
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
        let p = plan::plan(&target, Quality::Balanced, 0).unwrap();
        let turbo_secs = estimate_eta_seconds(&p, SpeedPreset::Turbo, false);
        let safe_secs = estimate_eta_seconds(&p, SpeedPreset::Safe, false);
        let with_bucket = estimate_eta_seconds(&p, SpeedPreset::Fast, true);
        let without_bucket = estimate_eta_seconds(&p, SpeedPreset::Fast, false);

        assert!(turbo_secs > 0.0);
        assert!(safe_secs > turbo_secs);
        assert!(with_bucket > without_bucket);
        assert_eq!(format_eta(18.2, Lang::Ru), "~18 с");
        assert_eq!(format_eta(18.2, Lang::En), "~18 s");
        assert_eq!(format_eta(130.0, Lang::Ru), "~2 м 10 с");
        assert_eq!(format_eta(130.0, Lang::En), "~2 m 10 s");
    }
}
