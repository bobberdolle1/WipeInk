use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use eframe::egui;
use image::RgbaImage;
use wipeink_core::{
    execution::{Execution, ExecutionState},
    external::{
        self, ArtworkFit, BodyMask, BrushRange, Canvas, MaskSpace, Mode, PrepareOptions, Prepared,
        Swatch,
    },
    plan::Quality,
    vision::{self, BodyZone, Mask, PixelRect},
};

use super::session::{CheckpointTarget, CheckpointWriter, PaintCheckpoint};
use super::session::{
    TIMELAPSE_MAX_FRAMES, TimelapseFrames, encode_timelapse_gif, timelapse_output_path,
};
use crate::external_win::{DesktopTarget, Geometry, Point, SpeedPreset, SpeedProfile};

#[derive(Clone, Copy)]
pub(super) enum Command {
    StartResume,
    ArmStartResume,
    Pause,
}

pub(super) struct CheckpointResume {
    pub writer: CheckpointWriter,
    pub cursor: usize,
    pub elapsed_ms: u64,
}

#[derive(Clone, Copy)]
pub(super) struct Orbit {
    pub sidebar_x: u32,
    pub step: i32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OrbitView {
    Level,
    Downward,
    Upward,
}

impl OrbitView {
    const SIDES: usize = 4;
    const PRIMARY_PER_SIDE: usize = 3;
    const PRIMARY: usize = Self::SIDES * Self::PRIMARY_PER_SIDE;
    const COUNT: usize = Self::PRIMARY + Self::SIDES * 2;

    fn at(index: usize) -> Self {
        if index < Self::PRIMARY {
            [Self::Level, Self::Downward, Self::Upward][index % Self::PRIMARY_PER_SIDE]
        } else {
            [Self::Downward, Self::Upward][(index - Self::PRIMARY) % 2]
        }
    }

    fn yaw_before(index: usize, step: i32) -> i32 {
        if index == Self::PRIMARY {
            step / 2
        } else if (index != 0 && index < Self::PRIMARY && Self::at(index) == Self::Level)
            || (index > Self::PRIMARY && Self::at(index) == Self::Downward)
        {
            step
        } else {
            0
        }
    }

    fn tilt(self, index: usize, step: i32) -> i32 {
        match (self, index < Self::PRIMARY) {
            (Self::Level, _) => 0,
            (Self::Downward, true) => step * 2 / 3,
            (Self::Upward, true) => -step * 2 / 3,
            (Self::Downward, false) => step / 2,
            (Self::Upward, false) => -step,
        }
    }

    fn grid_pitch(self, base: u32) -> u32 {
        if self == Self::Level {
            base
        } else {
            base.div_ceil(2)
        }
    }
}

#[derive(Default)]
struct OrbitCamera {
    tilt: i32,
    framed_details: usize,
}

pub(super) struct Config {
    pub target: DesktopTarget,
    pub geometry: Geometry,
    pub canvas: Canvas,
    pub brush: u32,
    pub brush_slider: Option<[Point; 2]>,
    pub verify_brush_slider: bool,
    pub brush_points: [Option<Point>; 2],
    pub brush_range: Option<BrushRange>,
    pub coarse_radius: u8,
    pub quality: Quality,
    pub dither: bool,
    pub alpha_threshold: u8,
    pub body_mask: Option<Arc<Mask>>,
    pub artwork_fit: ArtworkFit,
    pub swatches: Vec<Swatch>,
    pub mode: Mode,
    pub artwork: Option<Arc<RgbaImage>>,
    pub delay: Duration,
    pub speed_preset: SpeedPreset,
    pub verify_swatches: bool,
    pub bucket_prefill: bool,
    pub bucket_tool: Option<Point>,
    pub select_hard_brush: bool,
    pub hard_brush_tool: Option<Point>,
    pub brush_slot1: Option<Point>,
    pub record_timelapse: bool,
    pub artwork_sig: u64,
    pub checkpoint_label: String,
    pub checkpoint_target: Option<CheckpointTarget>,
    pub prepared: Option<Prepared>,
    pub checkpoint_resume: Option<CheckpointResume>,
    pub orbit: Option<Orbit>,
}

#[derive(Clone)]
pub(super) struct Progress {
    pub state: ExecutionState,
    pub sent: usize,
    pub total: usize,
    pub elapsed: Duration,
    pub eta: Duration,
    pub color: Option<[u8; 4]>,
    pub detail: String,
    pub preparing: bool,
    pub armed: bool,
    pub orbit_fraction: Option<f32>,
    pub expected_target: Option<Arc<RgbaImage>>,
    pub checkpoint_error: Option<String>,
}

impl Default for Progress {
    fn default() -> Self {
        Self {
            state: ExecutionState::Ready,
            sent: 0,
            total: 0,
            elapsed: Duration::ZERO,
            eta: Duration::ZERO,
            color: None,
            detail: String::new(),
            preparing: true,
            armed: false,
            orbit_fraction: None,
            expected_target: None,
            checkpoint_error: None,
        }
    }
}

// Exports outlive the paint job, including when its controls are dismissed or a new job starts.
#[derive(Clone, Default)]
pub(super) struct TimelapseExports(Arc<Mutex<ExportQueue>>);

#[derive(Default)]
struct ExportQueue {
    jobs: VecDeque<Export>,
}

enum Export {
    Error(String),
    Saving(egui::Context, JoinHandle<Result<PathBuf, String>>),
}

impl Drop for ExportQueue {
    fn drop(&mut self) {
        for export in self.jobs.drain(..) {
            if let Export::Saving(_, thread) = export {
                let _ = thread.join();
            }
        }
    }
}

impl TimelapseExports {
    fn submit(
        &self,
        ctx: &egui::Context,
        recording: Timelapse,
        output_path: impl FnOnce() -> Result<PathBuf, String> + Send + 'static,
    ) {
        let frames = recording.frames;
        let worker = (!frames.is_empty()).then(|| {
            thread::Builder::new()
                .name("timelapse-gif".into())
                .spawn(move || {
                    let path = output_path()?;
                    encode_timelapse_gif(frames, 120, &path)?;
                    Ok(path)
                })
        });
        let mut queue = self.0.lock().unwrap();
        if let Some(error) = recording.error {
            queue.jobs.push_back(Export::Error(error));
        }
        if let Some(worker) = worker {
            queue.jobs.push_back(match worker {
                Ok(thread) => Export::Saving(ctx.clone(), thread),
                Err(error) => Export::Error(format!("Cannot start GIF encoder: {error}")),
            });
        }
        drop(queue);
        ctx.request_repaint();
    }

    pub(super) fn pending(&self) -> bool {
        !self.0.lock().unwrap().jobs.is_empty()
    }

    pub(super) fn poll(&self) -> Option<Result<PathBuf, String>> {
        let mut queue = self.0.lock().unwrap();
        if let Export::Saving(ctx, thread) = queue.jobs.front()?
            && !thread.is_finished()
        {
            ctx.request_repaint_after(Duration::from_millis(100));
            return None;
        }
        let export = queue.jobs.pop_front()?;
        drop(queue);
        Some(match export {
            Export::Error(error) => Err(error),
            Export::Saving(_, thread) => thread
                .join()
                .unwrap_or_else(|_| Err("GIF encoder stopped unexpectedly.".into())),
        })
    }
}

pub(super) struct Job {
    status: Arc<Mutex<Progress>>,
    command: mpsc::SyncSender<Command>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Job {
    pub(super) fn spawn(
        ctx: &egui::Context,
        config: Config,
        stop: Arc<AtomicBool>,
        exports: &TimelapseExports,
    ) -> Result<Self, String> {
        let exports = exports.clone();
        stop.store(false, Ordering::Release);
        let ctx = ctx.clone();
        let status = Arc::new(Mutex::new(Progress::default()));
        let handle = Arc::clone(&status);
        let interrupt = Arc::clone(&stop);
        let (command, rx) = mpsc::sync_channel(4);
        let thread = thread::Builder::new()
            .name("external-paint-execution".into())
            .spawn(move || {
                let mut recording = Timelapse::default();
                let result = run(&ctx, config, &interrupt, &rx, &handle, &mut recording);
                if recording.error.is_some() || !recording.frames.is_empty() {
                    exports.submit(&ctx, recording, timelapse_output_path);
                }
                if let Err(detail) = result {
                    let mut progress = handle.lock().unwrap();
                    *progress = Progress {
                        state: ExecutionState::Stopped,
                        preparing: false,
                        detail,
                        ..Progress::default()
                    };
                    drop(progress);
                    ctx.request_repaint();
                }
                interrupt.store(false, Ordering::Release);
            })
            .map_err(|error| format!("Cannot start external painting worker: {error}"))?;
        Ok(Self {
            status,
            command,
            stop,
            thread: Some(thread),
        })
    }

    pub(super) fn status(&self) -> Progress {
        self.status.lock().unwrap().clone()
    }

    pub(super) fn command(&self, command: Command) -> Result<(), String> {
        self.command
            .try_send(command)
            .map_err(|error| format!("External painting command was not delivered: {error}"))
    }

    pub(super) fn stop(&self) {
        self.stop.store(true, Ordering::Release);
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.stop();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run(
    ctx: &egui::Context,
    mut config: Config,
    stop: &AtomicBool,
    commands: &mpsc::Receiver<Command>,
    output: &Mutex<Progress>,
    recording: &mut Timelapse,
) -> Result<(), String> {
    let mut prepared = match config.prepared.take() {
        Some(view) => view,
        None => prepare_view(&config)?,
    };
    if config.orbit.is_none() {
        config.artwork = None;
        config.body_mask = None;
    }
    let mut bucket_done = !config.bucket_prefill || config.bucket_tool.is_none();
    let mut hard_brush_done = !config.select_hard_brush || config.hard_brush_tool.is_none();
    let mut checkpoint = CheckpointState::default();
    let mut execution = if let Some(resume) = config.checkpoint_resume.take() {
        bucket_done = true;
        checkpoint.writer = Some(resume.writer);
        Execution::from_checkpoint(Arc::clone(&prepared.plan), resume.cursor, resume.elapsed_ms)
    } else {
        Execution::new(Arc::clone(&prepared.plan))
    };
    execution.set_min_delay(config.delay);

    let expected_target = config
        .orbit
        .is_none()
        .then(|| Arc::new(prepared.plan.preview().clone()));
    let profile = SpeedProfile::preset(config.speed_preset);
    let mut total_strokes = prepared.plan.strokes.len();
    let mut details = format!(
        "Ready ({total_strokes} strokes). Focus {}, then press Ctrl+Shift+F9.",
        config.target.label()
    );
    let mut arm_until = None;
    let mut waiting_command = None;
    let mut last_publish = None;
    let mut next_dispatch = Instant::now();
    let mut not_before = next_dispatch;
    let mut last_checkpoint_cursor = execution.cursor();

    let mut capture = CaptureSchedule::default();
    let mut view = 0;
    let mut camera = OrbitCamera::default();
    let orbit_base_pitch = config.brush;
    let mut orbit_initialized = false;
    let mut finished_strokes = 0;
    let mut elapsed_views = Duration::ZERO;

    loop {
        let before = execution.status().state;
        if stop.load(Ordering::Acquire) {
            execution.stop();
            if before == ExecutionState::Ready {
                *output.lock().unwrap() = Progress {
                    state: ExecutionState::Stopped,
                    total: total_strokes,
                    preparing: false,
                    detail: "Stopped before dispatch.".into(),
                    expected_target: expected_target.clone(),
                    ..Progress::default()
                };
                ctx.request_repaint();
                return Ok(());
            }
        } else {
            for command in waiting_command
                .take()
                .into_iter()
                .chain(commands.try_iter())
            {
                match command {
                    Command::Pause => {
                        arm_until = None;
                        if execution.pause() {
                            details = "Paused. No further strokes were sent.".into();
                        }
                    }
                    Command::StartResume
                        if matches!(
                            execution.status().state,
                            ExecutionState::Ready | ExecutionState::Paused
                        ) =>
                    {
                        arm_until = None;
                        if let Err(error) = config.target.ready(config.geometry) {
                            details = error;
                        } else if let Err(error) = check_resume_view(&config, orbit_initialized) {
                            details = error;
                        } else {
                            begin(&mut execution, &mut details, &mut next_dispatch);
                            not_before = Instant::now() + Duration::from_millis(200);
                        }
                    }
                    Command::ArmStartResume
                        if matches!(
                            execution.status().state,
                            ExecutionState::Ready | ExecutionState::Paused
                        ) =>
                    {
                        arm_until = Some(Instant::now() + Duration::from_secs(10));
                        not_before = Instant::now() + Duration::from_millis(200);
                        details = format!(
                            "Armed for 10 seconds. Switch to {} to begin.",
                            config.target.label()
                        );
                    }
                    _ => {}
                }
            }
            if let Some(until) = arm_until {
                if Instant::now() >= until {
                    arm_until = None;
                    details = format!(
                        "Start window expired without {} in focus.",
                        config.target.label()
                    );
                } else if Instant::now() >= not_before
                    && config.target.ready(config.geometry).is_ok()
                {
                    arm_until = None;
                    match check_resume_view(&config, orbit_initialized) {
                        Ok(()) => begin(&mut execution, &mut details, &mut next_dispatch),
                        Err(error) => details = error,
                    }
                }
            }
        }
        let now = Instant::now();
        if execution.status().state == ExecutionState::Running {
            if let Err(error) = config.target.ready(config.geometry) {
                execution.interrupt(error);
            } else if now >= next_dispatch && now >= not_before {
                if let Some(orbit) = config.orbit
                    && !orbit_initialized
                {
                    if let Err(error) =
                        capture_orbit_view(&mut config, orbit, view, &mut camera, stop)
                            .and_then(|()| {
                                config.brush = OrbitView::at(view).grid_pitch(orbit_base_pitch);
                                prepare_view(&config)
                            })
                            .map(|first| prepared = first)
                    {
                        stop_orbit(ctx, output, error, finished_strokes, elapsed_views);
                        return Ok(());
                    }
                    orbit_initialized = true;
                    total_strokes = prepared.plan.strokes.len();
                    execution = Execution::new(Arc::clone(&prepared.plan));
                    execution.set_min_delay(config.delay);
                    execution.start();
                    capture = CaptureSchedule::default();
                    continue;
                }
                if config.record_timelapse && capture.last.is_none() {
                    let views = if config.orbit.is_some() {
                        OrbitView::COUNT
                    } else {
                        1
                    };
                    capture.begin(execution.cursor(), total_strokes, views);
                    recording.capture(&config);
                }
                if !bucket_done {
                    match run_bucket_prefill(&config, &prepared, stop) {
                        Ok(()) => bucket_done = true,
                        Err(reason) => {
                            execution.interrupt(reason);
                        }
                    }
                }
                if execution.status().state == ExecutionState::Running
                    && !hard_brush_done
                    && let Some(pt) = config.hard_brush_tool
                {
                    match config.target.click_ui(config.geometry, pt, stop) {
                        Ok(()) => hard_brush_done = true,
                        Err(reason) => {
                            execution.interrupt(reason);
                        }
                    }
                }
                if execution.status().state == ExecutionState::Running {
                    let wait = execution.tick(now, |stroke, brush, color| {
                        if stop.load(Ordering::Acquire) {
                            return Err("Emergency stop requested.".into());
                        }
                        dispatch(&config, &prepared, profile, stroke, brush, color, stop)
                    });
                    if let Some(wait) = wait {
                        next_dispatch = Instant::now() + wait;
                    }
                    if stop.load(Ordering::Acquire) {
                        execution.stop();
                    }
                }

                let cur = execution.cursor();
                if cur >= last_checkpoint_cursor + 25 && cur < total_strokes {
                    checkpoint.save(&config, &prepared, &execution);
                    last_checkpoint_cursor = cur;
                }
            }
        }

        let status = execution.status();
        let state = status.state;
        if config.record_timelapse && capture.due(status.completed_strokes, execution.is_finished())
        {
            recording.capture(&config);
        }
        if config.orbit.is_some()
            && state == ExecutionState::Completed
            && view + 1 < OrbitView::COUNT
        {
            elapsed_views += status.elapsed;
            finished_strokes += status.completed_strokes;
            view += 1;
            orbit_initialized = false;
            let mut progress = output.lock().unwrap();
            progress.sent = finished_strokes;
            progress.total = finished_strokes + total_strokes;
            progress.elapsed = elapsed_views;
            progress.orbit_fraction = Some(view as f32 / OrbitView::COUNT as f32);
            progress.detail = format!("Turning to view {}/{}…", view + 1, OrbitView::COUNT);
            drop(progress);
            ctx.request_repaint();
            execution = Execution::new(Arc::clone(&prepared.plan));
            execution.start();
            continue;
        }
        let final_state = execution.is_finished();
        if before != state && state == ExecutionState::Paused {
            hard_brush_done = !config.select_hard_brush || config.hard_brush_tool.is_none();
            checkpoint.save(&config, &prepared, &execution);
            last_checkpoint_cursor = status.completed_strokes;
        }

        if final_state
            || before != state
            || last_publish
                .is_none_or(|instant: Instant| instant.elapsed() >= Duration::from_millis(75))
        {
            let delivered = finished_strokes + status.completed_strokes;
            if final_state {
                if state == ExecutionState::Completed {
                    if config.checkpoint_target.is_some() {
                        PaintCheckpoint::clear();
                    }
                } else {
                    checkpoint.save(&config, &prepared, &execution);
                }
            }

            let detail = match state {
                ExecutionState::Completed if config.orbit.is_some() => format!(
                    "Painted {delivered} strokes across {} views. Full silhouettes in detail views: {}/{}. Inspect fingers and feet before saving.",
                    OrbitView::COUNT,
                    camera.framed_details,
                    OrbitView::COUNT - OrbitView::SIDES,
                ),
                ExecutionState::Completed => format!(
                    "Finished {delivered} strokes in {:.1} s. Run Post-Paint Verify to inspect coverage.",
                    status.elapsed.as_secs_f64()
                ),
                ExecutionState::Stopped => {
                    format!("Stopped after {delivered} strokes.")
                }
                _ => status.interruption_reason.map_or_else(
                    || {
                        if config.orbit.is_some() && state == ExecutionState::Running {
                            let kind = match OrbitView::at(view) {
                                OrbitView::Level => "level",
                                OrbitView::Downward => "detail from above",
                                OrbitView::Upward => "detail from below",
                            };
                            format!(
                                "Painting view {}/{} ({kind}). Esc stops.",
                                view + 1,
                                OrbitView::COUNT
                            )
                        } else {
                            details.clone()
                        }
                    },
                    str::to_owned,
                ),
            };
            let observed_eta = if state != ExecutionState::Running || status.completed_strokes == 0
            {
                status.estimated_remaining
            } else {
                (status.elapsed / status.completed_strokes as u32)
                    .saturating_mul((status.total_strokes - status.completed_strokes) as u32)
                    .max(status.estimated_remaining)
            };
            *output.lock().unwrap() = Progress {
                state,
                sent: delivered,
                total: finished_strokes + status.total_strokes,
                elapsed: elapsed_views + status.elapsed,
                eta: observed_eta,
                color: status.active_color,
                checkpoint_error: checkpoint.error.clone(),
                detail,
                preparing: false,
                armed: arm_until.is_some(),
                orbit_fraction: config.orbit.map(|_| {
                    let progress = status.completed_strokes as f32 / status.total_strokes as f32;
                    (view as f32 + progress) / OrbitView::COUNT as f32
                }),
                expected_target: expected_target.clone(),
            };
            last_publish = Some(Instant::now());
            ctx.request_repaint();
        }
        if final_state {
            return Ok(());
        }
        let now = Instant::now();
        if state == ExecutionState::Running && now >= next_dispatch && now >= not_before {
            if let Ok(command) = commands.try_recv() {
                waiting_command = Some(command);
            }
        } else {
            let wait = if state == ExecutionState::Running {
                next_dispatch
                    .max(not_before)
                    .saturating_duration_since(now)
                    .clamp(Duration::from_millis(1), Duration::from_millis(30))
            } else if arm_until.is_some() {
                Duration::from_millis(30)
            } else {
                Duration::from_millis(100)
            };
            if let Ok(command) = commands.recv_timeout(wait) {
                waiting_command = Some(command);
            }
        }
    }
}

pub(super) fn prepare_view(config: &Config) -> Result<Prepared, String> {
    let mut options = PrepareOptions::new(
        config.canvas,
        config.brush,
        &config.swatches,
        config.mode,
        config.coarse_radius,
    );
    options.quality = config.quality;
    options.dither = config.dither;
    options.alpha_threshold = config.alpha_threshold.max(1);
    options.artwork_fit = config.artwork_fit;
    options.brush_range = config.brush_range;
    options.body_mask = config.body_mask.as_ref().map(|mask| BodyMask {
        mask,
        space: MaskSpace::Capture {
            origin: config.geometry.origin,
        },
    });
    let prepared = external::prepare_with_options(config.artwork.as_deref(), &options)
        .map_err(|error| error.to_string())?;
    if prepared.plan.strokes.is_empty() {
        return Err("The artwork has no paintable pixels in the box. Check fit, transparency and the silhouette.".into());
    }
    Ok(prepared)
}

#[derive(Default)]
struct CaptureSchedule {
    last: Option<usize>,
    stride: usize,
}

impl CaptureSchedule {
    fn begin(&mut self, cursor: usize, total: usize, views: usize) {
        // Each view gets a before shot, evenly spaced updates, and its own result.
        let intervals = TIMELAPSE_MAX_FRAMES / views - 1;
        self.stride = (total - cursor).div_ceil(intervals).max(15);
        self.last = Some(cursor);
    }

    fn due(&mut self, cursor: usize, finished: bool) -> bool {
        let Some(last) = self.last else {
            return false;
        };
        // One tick can acknowledge several strokes or finish exactly on a sample.
        if cursor <= last || (!finished && cursor - last < self.stride) {
            return false;
        }
        self.last = Some(cursor);
        true
    }
}

pub(super) fn view_changed(a: &RgbaImage, b: &RgbaImage, viewport_right: u32) -> bool {
    if a.dimensions() != b.dimensions() {
        return false;
    }
    let w = viewport_right.min(a.width());
    let h = a.height();
    let mut changed = 0;
    for row in 0..32 {
        let y = h / 8 + row * (h - h / 8) / 32;
        for col in 0..40 {
            let x = col * w / 40;
            let a = a.get_pixel(x, y).0;
            let b = b.get_pixel(x, y).0;
            changed += (0..3).any(|i| a[i].abs_diff(b[i]) > 25) as usize;
        }
    }
    changed * 25 >= 40 * 32
}

fn capture_editor(config: &Config) -> Result<RgbaImage, String> {
    config.target.ready(config.geometry)?;
    let (geometry, frame) = config.target.capture_client_with_geometry()?;
    if geometry != config.geometry {
        return Err("Rust moved or resized. Re-capture the tattoo editor.".into());
    }
    let matching = config
        .swatches
        .iter()
        .filter(|swatch| {
            let [x, y] = std::array::from_fn(|i| (swatch.point[i] - geometry.origin[i]) as u32);
            frame
                .get_pixel_checked(x, y)
                .is_some_and(|p| (0..3).all(|c| p[c].abs_diff(swatch.color[c]) <= 35))
        })
        .count();
    if matching * 4 < config.swatches.len() * 3 {
        return Err(
            "The tattoo palette is no longer visible. No strokes sent at this view.".into(),
        );
    }
    Ok(frame)
}

fn orbit_mask(frame: &RgbaImage, sidebar_x: u32) -> Option<Mask> {
    let mut mask = vision::detect_body_silhouette(frame, Some(sidebar_x))?;
    // Keep brush paths away from the editor buttons, FPS label and keyboard icon,
    // even if the body intersects these UI elements at a steep angle.
    let [w, h] = mask.size;
    let row_count = (frame.height() / 10 * h).div_ceil(mask.bounds.height());
    mask.marked[..(row_count * w) as usize].fill(false);
    for (y, row) in mask.marked.chunks_exact_mut(w as usize).enumerate() {
        if y >= (h * 94 / 100) as usize {
            row[..(w / 10) as usize].fill(false);
        }
        if y >= (h * 92 / 100) as usize {
            row[(w * 96 / 100) as usize..].fill(false);
        }
    }
    Some(mask)
}

struct OrbitFrame {
    mask: Mask,
    rect: PixelRect,
    samples: usize,
    clipped: usize,
}

impl OrbitFrame {
    fn from_mask(mask: Mask) -> Option<Self> {
        let rect = vision::suggest_mask_zone_placement(&mask, BodyZone::FullBody)?;
        let [w, h] = mask.size.map(|axis| axis as usize);
        let mut samples = 0;
        let mut clipped = 0;
        let top = h.div_ceil(10);
        for (y, row) in mask.marked.chunks_exact(w).enumerate() {
            let count = row.iter().filter(|&&inside| inside).count();
            samples += count;
            if y <= top || y + 2 >= h {
                clipped += count;
            } else {
                clipped += row[..2]
                    .iter()
                    .chain(&row[w - 2..])
                    .filter(|&&inside| inside)
                    .count();
                // The two protected HUD corners are not usable viewport even if
                // the silhouette does not reach the bottom or side itself.
                if y + 2 >= h * 94 / 100 && row[w / 10] {
                    clipped += 1;
                }
                if y + 2 >= h * 92 / 100 && row[w * 96 / 100 - 1] {
                    clipped += 1;
                }
            }
        }
        Some(Self {
            mask,
            rect,
            samples,
            clipped,
        })
    }

    fn better_framed_than(&self, other: &Self) -> bool {
        // Do not mistake a small occluded fragment for an unclipped character.
        self.samples * 5 >= other.samples * 3 && self.clipped < other.clipped
    }
}

fn set_orbit_tilt(
    config: &Config,
    orbit: Orbit,
    camera: &mut OrbitCamera,
    tilt: i32,
    stop: &AtomicBool,
) -> Result<(), String> {
    if tilt != camera.tilt {
        config.target.orbit_viewport(
            config.geometry,
            orbit.sidebar_x,
            [0, tilt - camera.tilt],
            stop,
        )?;
        camera.tilt = tilt;
    }
    Ok(())
}

fn capture_orbit_view(
    config: &mut Config,
    orbit: Orbit,
    index: usize,
    camera: &mut OrbitCamera,
    stop: &AtomicBool,
) -> Result<(), String> {
    let before = capture_editor(config)?;
    let view = OrbitView::at(index);
    let tilt = view.tilt(index, orbit.step);
    if index == 0 {
        config
            .target
            .widen_viewport(config.geometry, orbit.sidebar_x, stop)?;
    } else {
        let yaw = OrbitView::yaw_before(index, orbit.step);
        if yaw != 0 {
            // Return to the unpitched station before sweeping horizontally.
            set_orbit_tilt(config, orbit, camera, 0, stop)?;
            config
                .target
                .orbit_viewport(config.geometry, orbit.sidebar_x, [yaw, 0], stop)?;
        }
        set_orbit_tilt(config, orbit, camera, tilt, stop)?;
    }

    let capture = || -> Result<_, String> {
        let frame = capture_editor(config)?;
        let fit = orbit_mask(&frame, orbit.sidebar_x).and_then(OrbitFrame::from_mask);
        Ok((frame, fit))
    };
    let (mut frame, mut fit) = capture()?;
    let diagonal = index >= OrbitView::PRIMARY;
    if view != OrbitView::Level && fit.as_ref().is_none_or(|fit| !diagonal && fit.clipped > 0) {
        // The diagonal passes deliberately retain steep close-ups: a cropped
        // torso is fine when that view exposes a sole or the inside of a hand.
        // On primary passes, seek a fuller silhouette instead.
        let alternative = if diagonal {
            tilt.signum() * (orbit.step * 2 / 3)
        } else {
            tilt + tilt.signum() * (orbit.step / 3)
        };
        set_orbit_tilt(config, orbit, camera, alternative, stop)?;
        let (candidate, candidate_fit) = capture()?;
        if candidate_fit.as_ref().is_some_and(|candidate| {
            fit.as_ref()
                .is_none_or(|original| candidate.better_framed_than(original))
        }) {
            (frame, fit) = (candidate, candidate_fit);
        } else {
            set_orbit_tilt(config, orbit, camera, tilt, stop)?;
            // Mouse motion is not a camera API: always re-capture after moving
            // back rather than using coordinates from the earlier shot.
            (frame, fit) = capture()?;
        }
    }
    if index != 0 && !view_changed(&before, &frame, orbit.sidebar_x) {
        return Err(
            "Rust did not turn the character. Check the Tattoo Chair and orbit step.".into(),
        );
    }
    let fit = fit.ok_or("No body silhouette at this camera view.")?;
    if view != OrbitView::Level && fit.clipped == 0 {
        camera.framed_details += 1;
    }
    let rect = fit.rect;
    let origin = config.geometry.origin;
    config.canvas = Canvas {
        first: [origin[0] + rect.left as i32, origin[1] + rect.top as i32],
        last: [
            origin[0] + rect.right as i32 - 1,
            origin[1] + rect.bottom as i32 - 1,
        ],
    };
    config.body_mask = Some(Arc::new(fit.mask));
    Ok(())
}

fn check_resume_view(config: &Config, initialized: bool) -> Result<(), String> {
    let Some(orbit) = config.orbit.filter(|_| initialized) else {
        return Ok(());
    };
    let frame = capture_editor(config)?;
    let current = orbit_mask(&frame, orbit.sidebar_x);
    if current
        .as_ref()
        .zip(config.body_mask.as_deref())
        .is_some_and(|(a, b)| {
            let mut both = 0;
            let mut either = 0;
            for y in (0..frame.height() as i32).step_by(12) {
                for x in (0..orbit.sidebar_x as i32).step_by(12) {
                    let a = a.at_screen([x, y]);
                    let b = b.at_screen([x, y]);
                    both += usize::from(a && b);
                    either += usize::from(a || b);
                }
            }
            both > 0 && both * 100 >= either * 94
        })
    {
        Ok(())
    } else {
        Err("The camera moved during pause. Stop and capture the new view before painting.".into())
    }
}

fn stop_orbit(
    ctx: &egui::Context,
    output: &Mutex<Progress>,
    error: String,
    sent: usize,
    elapsed: Duration,
) {
    *output.lock().unwrap() = Progress {
        state: ExecutionState::Stopped,
        sent,
        total: sent,
        elapsed,
        preparing: false,
        detail: format!("Orbit stopped after {sent} strokes: {error}"),
        ..Progress::default()
    };
    ctx.request_repaint();
}

fn begin(execution: &mut Execution, details: &mut String, next_dispatch: &mut Instant) {
    if execution.start() || execution.resume() {
        *details = "Painting in the target window. Ctrl+Shift+F10 or Esc stops.".into();
        *next_dispatch = Instant::now();
    }
}

fn solid_canvas_color(image: &RgbaImage) -> Option<[u8; 3]> {
    let mut pixels = image.pixels();
    let first = pixels.next()?;
    (first[3] == 255 && pixels.all(|p| p == first)).then(|| [first[0], first[1], first[2]])
}

fn run_bucket_prefill(
    config: &Config,
    prepared: &Prepared,
    stop: &AtomicBool,
) -> Result<(), String> {
    let Some(bucket_pt) = config.bucket_tool else {
        return Ok(());
    };
    let Some(solid_rgb) = solid_canvas_color(prepared.plan.preview()) else {
        return Ok(());
    };
    let Some(swatch) = prepared.swatches.iter().find(|s| s.color == solid_rgb) else {
        return Ok(());
    };
    let canvas_center = [
        ((i64::from(config.canvas.first[0]) + i64::from(config.canvas.last[0])) / 2) as i32,
        ((i64::from(config.canvas.first[1]) + i64::from(config.canvas.last[1])) / 2) as i32,
    ];
    config.target.click_ui(config.geometry, bucket_pt, stop)?;
    config
        .target
        .click_ui(config.geometry, swatch.point, stop)?;
    config
        .target
        .click_ui(config.geometry, canvas_center, stop)?;
    if let Some(brush1) = config.brush_slot1.or(config.brush_points[0]) {
        config.target.click_ui(config.geometry, brush1, stop)?;
    }
    Ok(())
}

#[derive(Default)]
struct Timelapse {
    frames: TimelapseFrames,
    error: Option<String>,
}

impl Timelapse {
    fn capture(&mut self, config: &Config) {
        let (origin, size) = if let Some(orbit) = config.orbit {
            (
                config.geometry.origin,
                [orbit.sidebar_x, config.geometry.size[1]],
            )
        } else {
            (
                config.canvas.first,
                std::array::from_fn(|i| config.canvas.first[i].abs_diff(config.canvas.last[i]) + 1),
            )
        };
        self.record(config.target.capture_region(origin, size));
    }

    fn record(&mut self, frame: Result<RgbaImage, String>) {
        if let Err(error) = frame.and_then(|image| self.frames.push(image)) {
            self.error.get_or_insert(error);
        }
    }
}

#[derive(Default)]
struct CheckpointState {
    writer: Option<CheckpointWriter>,
    error: Option<String>,
}

impl CheckpointState {
    fn save(&mut self, config: &Config, prepared: &Prepared, execution: &Execution) {
        let cursor = execution.cursor();
        if config.checkpoint_target.is_none() || cursor == 0 || cursor >= execution.total_strokes()
        {
            return;
        }
        let result = self.write(config, prepared, cursor, execution.status().elapsed);
        if result.is_err() && self.error.is_none() {
            crate::state::log_error("checkpoint");
        }
        self.error = result.err();
    }

    fn write(
        &mut self,
        config: &Config,
        prepared: &Prepared,
        cursor: usize,
        elapsed: Duration,
    ) -> Result<(), String> {
        let writer = match &self.writer {
            Some(writer) => writer,
            None => self.writer.insert(PaintCheckpoint::begin(
                config
                    .checkpoint_target
                    .clone()
                    .expect("checked before saving"),
                config.artwork_sig,
                config.checkpoint_label.clone(),
                config.canvas,
                prepared,
            )?),
        };
        writer.save_progress(cursor, elapsed.as_millis() as u64)
    }
}

fn dispatch(
    config: &Config,
    prepared: &Prepared,
    profile: SpeedProfile,
    stroke: wipeink_core::plan::Stroke,
    select_brush: bool,
    select_color: bool,
    stop: &AtomicBool,
) -> Result<(), String> {
    if select_color {
        let rgb = [stroke.color[0], stroke.color[1], stroke.color[2]];
        let swatch = prepared
            .swatches
            .iter()
            .find(|swatch| swatch.color == rgb)
            .ok_or("A planned ink color is missing from calibration.")?;
        if config.verify_swatches {
            let actual = config.target.sample(config.geometry, swatch.point)?;
            if rgb
                .iter()
                .zip(actual)
                .any(|(&expected, actual)| expected.abs_diff(actual) > 48)
            {
                return Err(
                    "A calibrated palette swatch changed significantly. Re-capture or disable strict swatch check.".into(),
                );
            }
        }
        config
            .target
            .click_ui(config.geometry, swatch.point, stop)?;
    }
    if select_brush || (select_color && config.verify_brush_slider) {
        if let (Some(track), Some(ratio)) =
            (config.brush_slider, prepared.slider_ratio(stroke.radius))
        {
            config.target.set_slider_ratio(
                config.geometry,
                track,
                ratio,
                config.verify_brush_slider,
                profile,
                stop,
            )?;
        } else if let Some(point) = config.brush_points[usize::from(stroke.radius != 0)] {
            config.target.click_ui(config.geometry, point, stop)?;
        } else if stroke.radius != 0 {
            return Err("The planned brush size is not calibrated. Recapture the Size slider before resuming.".into());
        }
    }
    if stop.load(Ordering::Acquire) {
        return Err("Emergency stop requested.".into());
    }
    let first = prepared
        .mapping
        .screen(stroke.start)
        .ok_or("Stroke start falls outside calibration.")?;
    let last = prepared
        .mapping
        .screen(stroke.end)
        .ok_or("Stroke end falls outside calibration.")?;
    config
        .target
        .drag_with_profile(config.geometry, first, last, profile, stop)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn timelapse_reserves_a_result_for_every_orbit_view() {
        let mut recorded = 0;
        for view in 0..OrbitView::COUNT {
            let total = 3000 + view;
            let mut schedule = CaptureSchedule::default();
            schedule.begin(0, total, OrbitView::COUNT);
            let mut captures = vec![0];
            for cursor in (8..total).step_by(8) {
                if schedule.due(cursor, false) {
                    captures.push(cursor);
                }
            }
            assert!(schedule.due(total, true));
            captures.push(total);
            assert!(!schedule.due(total, true));
            assert_eq!(captures.len(), TIMELAPSE_MAX_FRAMES / OrbitView::COUNT);
            assert!(captures[1] >= total / 3);
            assert!(captures[2] >= 2 * total / 3);
            recorded += captures.len();
        }
        assert_eq!(recorded, TIMELAPSE_MAX_FRAMES);
    }

    #[test]
    fn timelapse_uses_remaining_strokes_and_keeps_short_or_stopped_results() {
        let mut schedule = CaptureSchedule::default();
        assert!(!schedule.due(0, true));
        schedule.begin(100_000, 100_030, 1);
        assert!(schedule.due(100_015, false));
        assert!(!schedule.due(100_015, false));
        assert!(schedule.due(100_030, true));
        assert!(!schedule.due(100_030, true));

        schedule.begin(0, 1, 1);
        assert!(schedule.due(1, true));
        schedule.begin(0, 5000, 1);
        assert!(schedule.due(5, true));
        assert!(!schedule.due(5, true));
    }

    #[test]
    fn timelapse_partial_capture_reports_error_and_finishes_export_on_exit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("partial.gif");
        let output = path.clone();
        let mut recording = Timelapse::default();
        recording.record(Ok(RgbaImage::new(0, 4)));
        recording.record(Ok(RgbaImage::from_pixel(8, 4, Rgba([40, 50, 60, 255]))));

        let exports = TimelapseExports::default();
        let job = exports.clone();
        let paint_thread = thread::current().id();
        job.submit(&egui::Context::default(), recording, move || {
            assert_ne!(thread::current().id(), paint_thread);
            Ok(output)
        });
        drop(job);
        assert!(exports.poll().unwrap().is_err());
        assert!(exports.pending());
        drop(exports);
        let image = image::open(path).unwrap().into_rgba8();
        assert_eq!(image.get_pixel(0, 0), &Rgba([40, 50, 60, 255]));
    }

    #[test]
    fn camera_change_ignores_toolbar_and_sidebar_but_detects_a_new_view() {
        let mut frame = RgbaImage::from_pixel(600, 400, Rgba([51, 47, 44, 255]));
        let first = frame.clone();
        for (x, y, p) in frame.enumerate_pixels_mut() {
            if x >= 460 || y < 48 {
                *p = Rgba([240, 240, 240, 255]);
            }
        }
        assert!(!view_changed(&first, &frame, 460));
        for y in 120..350 {
            for x in 180..300 {
                frame.put_pixel(x, y, Rgba([191, 131, 94, 255]));
            }
        }
        assert!(view_changed(&first, &frame, 460));
    }

    #[test]
    fn detail_framing_keeps_the_whole_model_over_a_clipped_or_tiny_fragment() {
        let frame = |rect: PixelRect| {
            let size = [100, 100];
            OrbitFrame::from_mask(Mask {
                bounds: PixelRect::new(0, 0, size[0], size[1]),
                size,
                marked: (0..100)
                    .flat_map(|y| {
                        (0..100).map(move |x| {
                            (rect.left..rect.right).contains(&x)
                                && (rect.top..rect.bottom).contains(&y)
                        })
                    })
                    .collect(),
            })
            .unwrap()
        };
        let clipped = frame(PixelRect::new(30, 20, 70, 100));
        let whole = frame(PixelRect::new(32, 18, 68, 96));
        let fragment = frame(PixelRect::new(45, 28, 54, 43));
        assert!(whole.better_framed_than(&clipped));
        assert!(!fragment.better_framed_than(&clipped));
        assert!(!clipped.better_framed_than(&whole));
    }

    #[test]
    fn bucket_cannot_replace_transparent_or_multicolored_artwork() {
        let mut image = RgbaImage::from_pixel(15, 15, Rgba([40, 50, 60, 255]));
        assert_eq!(solid_canvas_color(&image), Some([40, 50, 60]));
        image.put_pixel(4, 8, Rgba([40, 50, 60, 0]));
        assert_eq!(solid_canvas_color(&image), None);
        image.put_pixel(4, 8, Rgba([125, 60, 64, 255]));
        assert_eq!(solid_canvas_color(&image), None);
    }
}
