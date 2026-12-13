mod eta;
mod guard;

use std::{
    borrow::Cow,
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
    plan::{BrushShape, Quality},
    vision::{self, BodyZone, EditorKind, Mask, PixelRect},
};

use super::external_paint::feedback::error_text;
use super::i18n::{Lang, tr};
use super::session::{CheckpointTarget, CheckpointWriter, PaintCheckpoint};
use super::session::{
    TIMELAPSE_MAX_FRAMES, TimelapseFrames, encode_timelapse_gif, timelapse_output_path,
};
use crate::external_win::{DesktopTarget, Geometry, Point, SpeedPreset, SpeedProfile, TattooView};
use guard::{Selection, Watchdog, capture_editor};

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
    pub band: Band,
}

const AXES: [TattooView; 4] = [
    TattooView::Front,
    TattooView::Right,
    TattooView::Back,
    TattooView::Left,
];
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Band {
    Upper,
    Hips,
    Legs,
}

// Relative vertical travel at 1080p. A narrow pass between the two tall
// frames covers the fingers and thighs hidden by the toolbar in the leg view.
const BANDS: [(Band, u32); 3] = [(Band::Upper, 44), (Band::Hips, 276), (Band::Legs, 294)];
const ORBIT_VIEWS: usize = AXES.len() * BANDS.len();

pub(super) struct Config {
    pub target: DesktopTarget,
    pub geometry: Geometry,
    pub editor: Option<EditorKind>,
    pub canvas: Canvas,
    pub brush: u32,
    pub brush_slider: Option<[Point; 2]>,
    pub verify_brush_slider: bool,
    pub brush_points: [Option<Point>; 2],
    pub brush_range: Option<BrushRange>,
    pub substrate: Option<([u8; 3], u8)>,
    pub skin_tint: u8,
    pub overlap: f32,
    pub coarse_radius: u8,
    pub quality: Quality,
    pub dither: bool,
    pub ordered_dither: bool,
    pub use_line_tool: bool,
    pub use_square_brush: bool,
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
    pub brush_pitch: Option<f32>,
    pub brush_slot1: Option<Point>,
    pub pose_tool: Option<Point>,
    pub auto_t_pose: bool,
    pub record_timelapse: bool,
    pub artwork_sig: u64,
    pub checkpoint_label: String,
    pub checkpoint_target: Option<CheckpointTarget>,
    pub prepared: Option<Prepared>,
    pub checkpoint_resume: Option<CheckpointResume>,
    pub orbit: Option<Orbit>,
}

// Render status in the UI's current language, including after a language switch
// while paused. The worker doesn't have to format text on every progress update.
#[derive(Clone)]
enum Detail {
    Preparing,
    Ready,
    Armed,
    Expired,
    Running,
    Paused,
    StoppedBeforeStart,
    Stopped,
    Completed,
    Turning(usize),
    PaintingView(usize),
    OrbitCompleted,
    OrbitStopped(String),
    Error(String),
}

#[derive(Clone)]
pub(super) struct Progress {
    pub state: ExecutionState,
    pub sent: usize,
    pub total: usize,
    pub elapsed: Duration,
    pub eta: Duration,
    pub color: Option<[u8; 4]>,
    detail: Detail,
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
            detail: Detail::Preparing,
            preparing: true,
            armed: false,
            orbit_fraction: None,
            expected_target: None,
            checkpoint_error: None,
        }
    }
}

impl Progress {
    pub(super) fn label(&self, lang: Lang) -> &'static str {
        match self.state {
            ExecutionState::Ready if self.preparing => tr(lang, "Подготовка", "Preparing"),
            ExecutionState::Ready => tr(lang, "Готово к запуску", "Ready"),
            ExecutionState::Running => tr(lang, "Нанесение", "Painting"),
            ExecutionState::Paused => tr(lang, "Пауза", "Paused"),
            ExecutionState::Stopped => tr(lang, "Остановлено", "Stopped"),
            ExecutionState::Completed => tr(lang, "Завершено", "Completed"),
        }
    }

    pub(super) fn guidance(&self, lang: Lang, target: &str) -> Cow<'_, str> {
        let sent = self.sent;
        let views = ORBIT_VIEWS;
        match &self.detail {
            Detail::Preparing => tr(lang, "Планируем штрихи…", "Planning brush strokes…").into(),
            Detail::Ready => if lang.is_ru() {
                format!(
                    "Штрихов: {}. Переключитесь на {target} и нажмите Ctrl+Shift+F9.",
                    self.total
                )
            } else {
                format!(
                    "Ready ({} strokes). Focus {target}, then press Ctrl+Shift+F9.",
                    self.total
                )
            }
            .into(),
            Detail::Armed => if lang.is_ru() {
                format!("Для запуска переключитесь на {target} в течение 10 секунд.")
            } else {
                format!("Switch to {target} within 10 seconds to begin.")
            }
            .into(),
            Detail::Expired => if lang.is_ru() {
                format!("Время запуска истекло: окно {target} не было активным.")
            } else {
                format!("Start window expired without {target} in focus.")
            }
            .into(),
            Detail::Running => tr(
                lang,
                "Идёт нанесение. Для остановки нажмите Ctrl+Shift+F10 или Esc.",
                "Painting in the target window. Press Ctrl+Shift+F10 or Esc to stop.",
            )
            .into(),
            Detail::Paused => tr(
                lang,
                "Пауза. Новые штрихи не отправляются.",
                "Paused. No further strokes were sent.",
            )
            .into(),
            Detail::StoppedBeforeStart => tr(
                lang,
                "Остановлено до отправки штрихов.",
                "Stopped before sending strokes.",
            )
            .into(),
            Detail::Stopped => format!(
                "{}: {sent}.",
                tr(lang, "Остановлено. Штрихов", "Stopped. Strokes sent")
            )
            .into(),
            Detail::Completed => {
                let seconds = self.elapsed.as_secs_f64();
                if lang.is_ru() {
                    format!("Нанесено штрихов: {sent} за {seconds:.1} с. Проверьте покрытие перед сохранением.")
                } else {
                    format!("Finished {sent} strokes in {seconds:.1} s. Verify coverage before saving.")
                }.into()
            }
            Detail::Turning(view) => format!(
                "{} {view}/{views}…",
                tr(lang, "Переход к проходу", "Preparing pass")
            )
            .into(),
            Detail::PaintingView(view) => format!(
                "{} {}/{views}. {}",
                tr(lang, "Проход", "Painting pass"),
                view + 1,
                tr(lang, "Esc - остановить.", "Press Esc to stop."),
            )
            .into(),
            Detail::OrbitCompleted => {
                format!(
                    "{}: {sent}. {}",
                    tr(lang, "Штрихов", "Strokes"),
                    tr(
                        lang,
                        "Пройдены 4 ракурса на трёх уровнях. Проверьте руки и ступни перед сохранением.",
                        "Painted four angles at three heights. Check hands and feet before saving.",
                    )
                ).into()
            }
            Detail::OrbitStopped(error) => format!(
                "{} ({sent}): {}",
                tr(
                    lang,
                    "Круговое нанесение остановлено. Штрихов",
                    "Orbit stopped. Strokes sent"
                ),
                error_text(lang, error),
            )
            .into(),
            Detail::Error(error) => error_text(lang, error),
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
                let result = crate::external_win::with_escape_stop(&interrupt, || {
                    run(&ctx, config, &interrupt, &rx, &handle, &mut recording)
                });
                if recording.error.is_some() || !recording.frames.is_empty() {
                    exports.submit(&ctx, recording, timelapse_output_path);
                }
                if let Err(detail) = result {
                    let mut progress = handle.lock().unwrap();
                    *progress = Progress {
                        state: ExecutionState::Stopped,
                        preparing: false,
                        detail: Detail::Error(detail),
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
    let mut bucket = config
        .bucket_tool
        .filter(|_| config.bucket_prefill)
        .map_or(Bucket::Done, Bucket::Fill);
    let mut hard_brush_done = !config.select_hard_brush;
    let mut checkpoint = CheckpointState::default();
    let mut execution = if let Some(resume) = config.checkpoint_resume.take() {
        bucket = Bucket::Done;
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
    let mut details = Detail::Ready;
    let mut arm_until = None;
    let mut waiting_command = None;
    let mut last_publish = None;
    let mut next_dispatch = Instant::now();
    let mut not_before = next_dispatch;
    let mut last_checkpoint_cursor = execution.cursor();

    let mut capture = CaptureSchedule::default();
    let mut view = 0;
    let mut orbit_initialized = false;
    let mut finished_strokes = 0;
    let mut elapsed_views = Duration::ZERO;
    let mut eta = eta::ViewEta::default();
    let mut watchdog = Watchdog::default();

    loop {
        let before = execution.status().state;
        let mut started = false;
        if stop.load(Ordering::Acquire) {
            execution.stop();
            if before == ExecutionState::Ready {
                *output.lock().unwrap() = Progress {
                    state: ExecutionState::Stopped,
                    total: total_strokes,
                    preparing: false,
                    detail: Detail::StoppedBeforeStart,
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
                        if execution.pause() || execution.status().state == ExecutionState::Paused {
                            details = Detail::Paused;
                        } else if execution.status().state == ExecutionState::Ready {
                            details = Detail::Ready;
                        }
                    }
                    Command::StartResume
                        if matches!(
                            execution.status().state,
                            ExecutionState::Ready | ExecutionState::Paused
                        ) =>
                    {
                        arm_until = None;
                        begin(&mut execution, &mut details, &mut next_dispatch);
                        started = true;
                        not_before = Instant::now() + Duration::from_millis(200);
                    }
                    Command::ArmStartResume
                        if matches!(
                            execution.status().state,
                            ExecutionState::Ready | ExecutionState::Paused
                        ) =>
                    {
                        arm_until = Some(Instant::now() + Duration::from_secs(10));
                        not_before = Instant::now() + Duration::from_millis(200);
                        details = Detail::Armed;
                    }
                    _ => {}
                }
            }
            if let Some(until) = arm_until {
                if Instant::now() >= until {
                    arm_until = None;
                    details = Detail::Expired;
                } else if Instant::now() >= not_before
                    && config.target.ready(config.geometry).is_ok()
                {
                    arm_until = None;
                    begin(&mut execution, &mut details, &mut next_dispatch);
                    started = true;
                }
            }
        }
        let now = Instant::now();
        if execution.status().state == ExecutionState::Running {
            let dispatch_due = now >= next_dispatch && now >= not_before;
            let ready = config.target.ready(config.geometry).and_then(|()| {
                if started {
                    watchdog.swatch = None;
                    watchdog.refresh(|| {
                        check_resume_view(&config, orbit_initialized, Selection::Editor)
                    })
                } else if !dispatch_due {
                    let selection = watchdog.swatch.map_or(Selection::Editor, Selection::Stroke);
                    watchdog.poll(now, || guard::verify(&config, selection))
                } else {
                    Ok(())
                }
            });
            if let Err(error) = ready {
                execution.interrupt(error);
            } else if dispatch_due {
                if let Some(orbit) = config.orbit
                    && !orbit_initialized
                {
                    if let Err(error) = capture_orbit_view(&mut config, orbit, view, stop)
                        .and_then(|()| prepare_view(&config))
                        .map(|first| prepared = first)
                    {
                        stop_orbit(ctx, output, error, finished_strokes, elapsed_views);
                        return Ok(());
                    }
                    orbit_initialized = true;
                    watchdog.swatch = None;
                    eta = eta::ViewEta::default();
                    total_strokes = prepared.plan.strokes.len();
                    execution = Execution::new(Arc::clone(&prepared.plan));
                    execution.set_min_delay(config.delay);
                    execution.start();
                    capture = CaptureSchedule::default();
                    continue;
                }
                if config.record_timelapse && capture.last.is_none() {
                    let views = if config.orbit.is_some() {
                        ORBIT_VIEWS
                    } else {
                        1
                    };
                    capture.begin(execution.cursor(), total_strokes, views);
                    recording.capture(&config);
                }
                if !matches!(bucket, Bucket::Done) {
                    match run_bucket_prefill(&config, &prepared, &mut bucket, stop) {
                        Ok(()) => bucket = Bucket::Done,
                        Err(reason) => {
                            execution.interrupt(reason);
                        }
                    }
                }
                if execution.status().state == ExecutionState::Running
                    && !hard_brush_done
                    && let Some(hb) = config.hard_brush_tool
                {
                    let pt = if config.editor == Some(EditorKind::SignEditor)
                        && config.use_square_brush
                    {
                        let pitch = config.brush_pitch.unwrap_or(0.0);
                        [hb[0] + pitch.round() as i32, hb[1]]
                    } else {
                        hb
                    };
                    match click_ui(&config, pt, stop) {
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
                        dispatch(
                            &config,
                            &prepared,
                            profile,
                            stroke,
                            (brush, color),
                            stop,
                            &mut watchdog,
                        )
                    });
                    if let Some(wait) = wait {
                        next_dispatch = Instant::now() + wait;
                    }
                    if stop.load(Ordering::Acquire) {
                        execution.stop();
                    }
                }

                let cur = execution.cursor();
                if cur >= last_checkpoint_cursor + 25
                    && cur < total_strokes
                    && execution.status().state == ExecutionState::Running
                {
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
        if config.orbit.is_some() && state == ExecutionState::Completed && view + 1 < ORBIT_VIEWS {
            elapsed_views += status.elapsed;
            finished_strokes += status.completed_strokes;
            view += 1;
            orbit_initialized = false;
            let mut progress = output.lock().unwrap();
            progress.sent = finished_strokes;
            progress.total = finished_strokes + total_strokes;
            progress.elapsed = elapsed_views;
            progress.orbit_fraction = Some(view as f32 / ORBIT_VIEWS as f32);
            progress.detail = Detail::Turning(view + 1);
            drop(progress);
            ctx.request_repaint();
            execution = Execution::new(Arc::clone(&prepared.plan));
            execution.start();
            continue;
        }
        let final_state = execution.is_finished();
        // Resume can fail its first check or dispatch in this very iteration.
        // Do not lose that pause (or its checkpoint) to Paused -> Running -> Paused.
        let paused_now = state == ExecutionState::Paused && (started || before != state);
        if paused_now {
            arm_until = None;
            hard_brush_done = !config.select_hard_brush;
            checkpoint.save(&config, &prepared, &execution);
            last_checkpoint_cursor = status.completed_strokes;
            if status.interruption_reason.is_some() {
                // Starts queued before the worker reported the fault cannot authorize a retry.
                commands.try_iter().for_each(drop);
            }
        }

        if final_state
            || before != state
            || paused_now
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
                ExecutionState::Completed if config.orbit.is_some() => Detail::OrbitCompleted,
                ExecutionState::Completed => Detail::Completed,
                ExecutionState::Stopped => Detail::Stopped,
                ExecutionState::Paused if matches!(details, Detail::Armed | Detail::Expired) => {
                    details.clone()
                }
                _ => status.interruption_reason.map_or_else(
                    || {
                        if config.orbit.is_some() && state == ExecutionState::Running {
                            Detail::PaintingView(view)
                        } else {
                            details.clone()
                        }
                    },
                    |error| Detail::Error(error.to_owned()),
                ),
            };
            let observed_eta = eta.remaining(&config, &prepared, &status);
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
                    (view as f32 + progress) / ORBIT_VIEWS as f32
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
    options.ordered_dither = config.ordered_dither;
    options.brush_shape =
        if config.use_square_brush && config.editor == Some(EditorKind::SignEditor) {
            BrushShape::Square
        } else {
            BrushShape::Disk
        };
    options.alpha_threshold = config.alpha_threshold.max(1);
    options.artwork_fit = config.artwork_fit;
    options.brush_range = config.brush_range;
    options.substrate = config.substrate;
    options.skin_tint = config.skin_tint;
    options.overlap = config.overlap;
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
            changed += (0..3).any(|i| a[i].abs_diff(b[i]) > 18) as usize;
        }
    }
    changed * 60 >= 40 * 32
}

const BAD_FRAMING: &str =
    "Orbit could not frame the model safely. Reset the view and capture the Tattoo Chair again.";

struct OrbitFrame {
    mask: Mask,
    rect: PixelRect,
}

impl OrbitFrame {
    fn detect(frame: &RgbaImage, sidebar_x: u32) -> Result<Self, String> {
        vision::detect_body_silhouette(frame, Some(sidebar_x))
            .and_then(Self::from_mask)
            .ok_or_else(|| BAD_FRAMING.into())
    }

    fn for_pass(frame: &RgbaImage, sidebar_x: u32, band: Band) -> Result<Self, String> {
        if band == Band::Upper {
            let mut fit = Self::detect(frame, sidebar_x)?;
            erode_grazing_edges(&mut fit.mask);
            return Ok(fit);
        }
        // The legs can be disconnected below the toolbar. Keep both, but never
        // include controls or the monitor in the paintable part of the frame.
        let h = frame.height();
        let w = sidebar_x.min(frame.width());
        let bounds = if band == Band::Hips {
            PixelRect::new(w / 5, h * 41 / 100, w * 4 / 5, h * 7 / 10)
        } else {
            PixelRect::new(w / 4, h / 10, w * 3 / 4, h)
        };
        let mut mask = vision::extract_body_mask(frame, bounds);
        let rect =
            vision::suggest_mask_zone_placement(&mask, BodyZone::FullBody).ok_or(BAD_FRAMING)?;
        let area = mask.marked.iter().filter(|&&inside| inside).count();
        let min_width = if band == Band::Legs { h / 16 } else { h / 8 };
        let min_area_div = if band == Band::Legs { 40 } else { 20 };
        if rect.top > bounds.top + bounds.height() / 9
            || rect.bottom < bounds.bottom - bounds.height() * 2 / 9
            || rect.left <= bounds.left
            || rect.right >= bounds.right
            || rect.width() < min_width
            || area * min_area_div < mask.marked.len()
            || area * 2 > mask.marked.len()
        {
            return Err(BAD_FRAMING.into());
        }
        erode_grazing_edges(&mut mask);
        Ok(Self { mask, rect })
    }

    fn from_mask(mut mask: Mask) -> Option<Self> {
        // Inspect the untrimmed outline: deleting pixels under the HUD would
        // turn a cropped model into an apparently safe placement.
        let mut rect = vision::suggest_mask_zone_placement(&mask, BodyZone::FullBody)?;
        let viewport = mask.bounds;
        let width = viewport.width();
        let height = viewport.height();
        let margin = (width.min(height) / 100).max(2);
        // The upper pass ends at the waist. Keep the head clear of the top toolbar
        // and allow T-pose arms up to 2:1 aspect ratio while rejecting zoomed close-ups.
        if rect.top < viewport.top + height / 10 + margin
            || rect.height() * 2 < height
            || rect.width() * 10 < rect.height()
            || rect.width() > rect.height() * 2
        {
            return None;
        }
        let [w, h] = mask.size.map(|axis| axis as usize);
        let margin_cols = (w / 100).max(2);
        let rect_rows = ((rect.height() as usize * h) / height.max(1) as usize).max(1);
        let mut left_touch_rows = 0_usize;
        let mut right_touch_rows = 0_usize;
        for row in mask.marked.chunks_exact(w) {
            if row[..margin_cols.min(w)].contains(&true) {
                left_touch_rows += 1;
            }
            if row[w.saturating_sub(margin_cols)..].contains(&true) {
                right_touch_rows += 1;
            }
        }
        let touches_left = rect.left < viewport.left + margin;
        let touches_right = rect.right + margin > viewport.right;
        if touches_left || touches_right {
            if !is_t_pose_rect(rect)
                || left_touch_rows * 4 > rect_rows
                || right_touch_rows * 4 > rect_rows
            {
                return None;
            }
            // Trim edge columns so outstretched fingertips stay off window borders and UI sidebars.
            for row in mask.marked.chunks_exact_mut(w) {
                row[..margin_cols.min(w)].fill(false);
                row[w.saturating_sub(margin_cols)..].fill(false);
            }
            rect = vision::suggest_mask_zone_placement(&mask, BodyZone::FullBody)?;
        }
        let mut samples = 0_usize;
        for (y, row) in mask.marked.chunks_exact(w).enumerate() {
            if (y >= h * 94 / 100 && row[..w / 10].contains(&true))
                || (y >= h * 92 / 100 && row[w * 96 / 100..].contains(&true))
            {
                return None;
            }
            samples += row.iter().filter(|&&inside| inside).count();
        }
        // A T-pose can be wider than tall, but unlike an overhead close-up
        // it occupies only a fraction of a height-by-height square.
        let area = samples as f32 / (w * h) as f32;
        let height_sq = (rect.height() as f32).powi(2);
        let body_area = area * width as f32 * height as f32;
        (area >= 0.02 && body_area <= height_sq * 0.5).then_some(Self { mask, rect })
    }
}

/// Trims 6% (clamped to 2..=10 px) off left and right edges of each horizontal marked run
/// of width >= 24 px so Orbit avoids grazing `dot(N, V)` fade at silhouette borders.
fn erode_grazing_edges(mask: &mut Mask) {
    let width = mask.size[0] as usize;
    if width == 0 {
        return;
    }
    for row in mask.marked.chunks_exact_mut(width) {
        let mut x = 0;
        while x < width {
            if !row[x] {
                x += 1;
                continue;
            }
            let start = x;
            while x < width && row[x] {
                x += 1;
            }
            let run_w = x - start;
            if run_w >= 24 {
                let trim = ((run_w as f32 * 0.06).round() as usize).clamp(2, 10);
                row[start..start + trim].fill(false);
                row[x - trim..x].fill(false);
            }
        }
    }
}

/// T-pose stretches arms outward so body width reaches >= 72% of its height.
fn is_t_pose_rect(rect: PixelRect) -> bool {
    rect.height() > 0 && rect.width() * 100 >= rect.height() * 72
}

/// Clicks the top-bar CyclePose button up to 3 times at Orbit start until the
/// detected character silhouette spreads into T-pose (`width >= 0.72 * height`).
fn ensure_t_pose(
    config: &Config,
    sidebar_x: u32,
    pose_pt: Point,
    stop: &AtomicBool,
) -> Result<(), String> {
    for attempt in 0..=3 {
        if stop.load(Ordering::Acquire) {
            return Err("Emergency stop requested.".into());
        }
        let frame = capture_editor(config, Selection::Editor)?;
        if let Some(mask) = vision::detect_body_silhouette(&frame, Some(sidebar_x))
            && let Some(rect) = vision::suggest_mask_zone_placement(&mask, BodyZone::FullBody)
            && is_t_pose_rect(rect)
        {
            return Ok(());
        }
        if attempt < 3 {
            click_ui(config, pose_pt, stop)?;
            thread::sleep(Duration::from_millis(350));
        }
    }
    Ok(())
}

fn capture_orbit_view(
    config: &mut Config,
    orbit: Orbit,
    index: usize,
    stop: &AtomicBool,
) -> Result<(), String> {
    let before = capture_editor(config, Selection::Editor)?;
    let target = &config.target;
    let geometry = config.geometry;
    if index == 0 {
        target.tattoo_view(geometry, TattooView::Reset, stop)?;
        guard::verify(config, Selection::Editor)?;
        target.widen_viewport(geometry, orbit.sidebar_x, stop)?;
        if config.auto_t_pose
            && let Some(pose_pt) = config.pose_tool
        {
            ensure_t_pose(config, orbit.sidebar_x, pose_pt, stop)?;
        }
    }
    let (band, counts) = BANDS[index / AXES.len()];
    target.tattoo_view(geometry, AXES[index % AXES.len()], stop)?;
    if index.is_multiple_of(AXES.len()) {
        guard::verify(config, Selection::Editor)?;
        target.pan_tattoo(
            geometry,
            orbit.sidebar_x,
            (geometry.size[1] * counts / 1080) as i32,
            stop,
        )?;
    }
    let frame = capture_editor(config, Selection::Editor)?;
    if index != 0 && !view_changed(&before, &frame, orbit.sidebar_x) {
        return Err("Rust did not change the view. Check Num Lock and the Tattoo Chair.".into());
    }
    let fit = OrbitFrame::for_pass(&frame, orbit.sidebar_x, band)?;
    config.orbit = Some(Orbit { band, ..orbit });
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

fn check_resume_view(
    config: &Config,
    initialized: bool,
    selection: Selection,
) -> Result<(), String> {
    let Some(orbit) = config.orbit.filter(|_| initialized) else {
        return guard::verify(config, selection);
    };
    let captured = Instant::now();
    let frame = capture_editor(config, selection)?;
    let current = OrbitFrame::for_pass(&frame, orbit.sidebar_x, orbit.band)?;
    if config.body_mask.as_deref().is_some_and(|previous| {
        let mut both = 0;
        let mut either = 0;
        for y in (0..frame.height() as i32).step_by(12) {
            for x in (0..orbit.sidebar_x as i32).step_by(12) {
                let a = current.mask.at_screen([x, y]);
                let b = previous.at_screen([x, y]);
                both += usize::from(a && b);
                either += usize::from(a || b);
            }
        }
        both > 0 && both * 100 >= either * 94
    }) {
        guard::ensure_fresh(captured)
    } else {
        Err("The camera moved. Stop and capture the new view before painting.".into())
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
        detail: Detail::OrbitStopped(error),
        ..Progress::default()
    };
    ctx.request_repaint();
}

fn begin(execution: &mut Execution, details: &mut Detail, next_dispatch: &mut Instant) {
    if execution.start() || execution.resume() {
        *details = Detail::Running;
        *next_dispatch = Instant::now();
    }
}

fn solid_canvas_color(image: &RgbaImage) -> Option<[u8; 3]> {
    let mut pixels = image.pixels();
    let first = pixels.next()?;
    (first[3] == 255 && pixels.all(|p| p == first)).then(|| [first[0], first[1], first[2]])
}

fn click_ui(config: &Config, point: Point, stop: &AtomicBool) -> Result<(), String> {
    guard::verify(config, Selection::Editor)?;
    config.target.click_ui(config.geometry, point, stop)
}

enum Bucket {
    Fill(Point),
    RestoreBrush,
    Done,
}

fn run_bucket_prefill(
    config: &Config,
    prepared: &Prepared,
    bucket: &mut Bucket,
    stop: &AtomicBool,
) -> Result<(), String> {
    if let Bucket::Fill(bucket_pt) = *bucket {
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
        click_ui(config, bucket_pt, stop)?;
        click_ui(config, swatch.point, stop)?;
        guard::verify(config, Selection::Bucket(*swatch))?;
        // A release/settle error can happen after the fill landed. On explicit
        // resume, restore the brush without repeating the canvas click.
        *bucket = Bucket::RestoreBrush;
        config
            .target
            .click_ui(config.geometry, canvas_center, stop)?;
    }
    if let Some(brush1) = config.brush_slot1.or(config.brush_points[0]) {
        click_ui(config, brush1, stop)?;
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
    (select_brush, select_color): (bool, bool),
    stop: &AtomicBool,
    watchdog: &mut Watchdog,
) -> Result<(), String> {
    let first_in_view = watchdog.swatch.is_none();
    if select_color {
        let rgb = [stroke.color[0], stroke.color[1], stroke.color[2]];
        let swatch = prepared
            .swatches
            .iter()
            .find(|swatch| swatch.color == rgb)
            .ok_or("A planned ink color is missing from calibration.")?;
        guard::verify(config, Selection::Brush)?;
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
        watchdog.swatch = Some(*swatch);
    }
    let selection = Selection::Stroke(
        watchdog
            .swatch
            .ok_or("A planned ink color is missing from calibration.")?,
    );
    let fixed_tattoo_brush =
        prepared.brush_range.is_none() && config.editor == Some(EditorKind::TattooChair);
    if !fixed_tattoo_brush && (select_brush || (select_color && config.verify_brush_slider)) {
        if let Some(track) = config.brush_slider {
            let span = track[0][0].abs_diff(track[1][0]).max(1);
            let ratio = match prepared.slider_ratio_with_overlap(stroke.radius, config.overlap) {
                Some(ratio) if config.verify_brush_slider && span >= 20 => {
                    // Keep verified slider targets slightly inside the track endpoints so
                    // `slider_position_matches` uses its +/-3 px band rather than exact 1-px ends.
                    let margin = (2.0 / span as f32).min(0.015);
                    ratio.clamp(margin, 1.0 - margin)
                }
                Some(ratio) => ratio,
                // Use the first visible fill column, not a fictional diameter
                // range. Zero fill can be indistinguishable from a missing fill.
                None if config.verify_brush_slider && stroke.radius == 0 => {
                    (2.0 / span as f32).min(0.02)
                }
                None => {
                    return Err("The planned brush size is not calibrated. Recapture the Size slider before resuming.".into());
                }
            };
            guard::verify(config, selection)?;
            config.target.set_slider_ratio(
                config.geometry,
                track,
                ratio,
                config.verify_brush_slider,
                profile,
                stop,
            )?;
        } else if let Some(point) = config.brush_points[usize::from(stroke.radius != 0)] {
            guard::verify(config, selection)?;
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
    // A single tick may dispatch multiple strokes. Check at the point of use,
    // including after potentially slow UI interactions, not just once per tick.
    watchdog.before_stroke(Instant::now(), select_brush || select_color, || {
        guard::after_selection(select_color, || {
            if stop.load(Ordering::Acquire) {
                return Err("Emergency stop requested.".into());
            }
            check_resume_view(config, first_in_view, selection)
        })
    })?;
    let min_line_span = (prepared.physical_diameter(stroke.radius) / 2).max(6);
    let span = first[0].abs_diff(last[0]).max(first[1].abs_diff(last[1]));
    if config.use_line_tool
        && config.editor.is_some()
        && first != last
        && should_use_line_tool(span, min_line_span, profile)
    {
        config
            .target
            .line_tool_stroke(config.geometry, first, last, profile, stop)
    } else {
        config
            .target
            .drag_with_profile(config.geometry, first, last, profile, stop)
    }
}

fn should_use_line_tool(span: u32, min_line_span: u32, profile: SpeedProfile) -> bool {
    if span < min_line_span {
        return false;
    }
    let line_ms = profile.move_delay_ms().max(8)
        + profile.press_dwell_ms().max(20)
        + profile.release_dwell_ms().max(18)
        + 8;
    let step_px = u64::from(profile.step_px.max(1));
    let steps = u64::from(span).div_ceil(step_px);
    let step_ms = profile.step_dwell_ms().max(profile.move_delay_ms());
    let drag_ms = profile.move_delay_ms()
        + profile.press_dwell_ms()
        + profile.release_dwell_ms()
        + steps.saturating_sub(1) * step_ms;
    drag_ms > line_ms
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn timelapse_reserves_a_result_for_every_orbit_view() {
        let mut recorded = 0;
        for view in 0..ORBIT_VIEWS {
            let total = 3000 + view;
            let mut schedule = CaptureSchedule::default();
            schedule.begin(0, total, ORBIT_VIEWS);
            let mut captures = vec![0];
            for cursor in (8..total).step_by(8) {
                if schedule.due(cursor, false) {
                    captures.push(cursor);
                }
            }
            assert!(schedule.due(total, true));
            captures.push(total);
            assert!(!schedule.due(total, true));
            assert_eq!(captures.len(), TIMELAPSE_MAX_FRAMES / ORBIT_VIEWS);
            for (i, &cursor) in captures.iter().enumerate() {
                assert!(cursor >= i * total / (captures.len() - 1));
            }
            recorded += captures.len();
        }
        assert!(recorded <= TIMELAPSE_MAX_FRAMES);
        assert!(TIMELAPSE_MAX_FRAMES - recorded < ORBIT_VIEWS);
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
    fn orbit_requires_a_full_upright_model_clear_of_the_edges_and_toolbar() {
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
        };
        assert!(frame(PixelRect::new(32, 18, 68, 96)).is_some());
        assert!(frame(PixelRect::new(43, 16, 57, 91)).is_some());
        // Rust Tattoo Chair extends lower legs to the bottom edge at max zoom-out.
        assert!(frame(PixelRect::new(30, 20, 70, 100)).is_some());
        for rect in [
            PixelRect::new(45, 28, 54, 43),
            PixelRect::new(38, 0, 62, 92),
            PixelRect::new(38, 9, 62, 92),
            PixelRect::new(0, 18, 36, 96),
            PixelRect::new(70, 18, 100, 96),
            PixelRect::new(5, 18, 40, 96),
            PixelRect::new(20, 20, 80, 80),
            PixelRect::new(12, 25, 88, 77),
        ] {
            assert!(frame(rect).is_none(), "{rect:?}");
        }
    }

    #[test]
    fn orbit_accepts_t_pose_hands_at_edges_but_rejects_clipped_torso() {
        let mut image = RgbaImage::from_pixel(320, 220, Rgba([42, 42, 42, 255]));
        for (x, y, p) in image.enumerate_pixels_mut() {
            if ((18..218).contains(&x) && (62..77).contains(&y))
                || ((104..132).contains(&x) && (29..208).contains(&y))
            {
                *p = Rgba([130, 95, 70, 255]);
            }
        }
        assert!(OrbitFrame::detect(&image, 236).is_ok());

        // Narrow outstretched T-pose hands touching the left viewport edge remain valid and trimmed.
        for y in 62..77 {
            for x in 0..18 {
                image.put_pixel(x, y, Rgba([130, 95, 70, 255]));
            }
        }
        let fit = OrbitFrame::detect(&image, 236).expect("T-pose hands at left edge");
        assert!(!fit.mask.at_screen([0, 68]));
        assert!(!fit.mask.at_screen([1, 68]));

        // A tall clipped torso hitting the left edge must still be rejected.
        for y in 40..195 {
            for x in 0..50 {
                image.put_pixel(x, y, Rgba([130, 95, 70, 255]));
            }
        }
        assert!(OrbitFrame::detect(&image, 236).is_err());
    }

    #[test]
    fn orbit_legs_side_profile_and_slim_view_change_succeed() {
        let mut front = RgbaImage::from_pixel(400, 300, Rgba([42, 42, 42, 255]));
        let mut side = front.clone();
        for (x, y, p) in front.enumerate_pixels_mut() {
            if (20..280).contains(&y) && ((120..145).contains(&x) || (160..185).contains(&x)) {
                *p = Rgba([125, 92, 68, 255]);
            }
        }
        // Slim single side-profile leg ~24 px wide (8% of 300px height), muted camo contrast (+22 RGB).
        for (x, y, p) in side.enumerate_pixels_mut() {
            if (20..280).contains(&y) && (140..164).contains(&x) {
                *p = Rgba([64, 72, 66, 255]);
            }
        }
        assert!(view_changed(&front, &side, 300));
        assert!(OrbitFrame::for_pass(&side, 300, Band::Legs).is_ok());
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

    #[test]
    fn erode_grazing_edges_trims_wide_runs_and_preserves_narrow_limbs() {
        let width = 360_usize;
        let height = 4_usize;
        let mut marked = vec![false; width * height];
        // Row 0: narrow 20 px run (10..30) must be preserved.
        marked[10..30].fill(true);
        // Row 1: threshold 24 px run (10..34) trims 2 px each side -> 12..32.
        marked[width + 10..width + 34].fill(true);
        // Row 2: 100 px run (20..120) trims 6 px each side -> 26..114.
        marked[2 * width + 20..2 * width + 120].fill(true);
        // Row 3: 300 px run (10..310) trims clamped 10 px each side -> 20..300.
        marked[3 * width + 10..3 * width + 310].fill(true);

        let mut mask = Mask {
            bounds: PixelRect::new(0, 0, width as u32, height as u32),
            size: [width as u32, height as u32],
            marked,
        };
        erode_grazing_edges(&mut mask);

        let row = |y: usize| &mask.marked[y * width..(y + 1) * width];
        assert!(row(0)[10..30].iter().all(|&b| b));
        assert!(!row(0)[9] && !row(0)[30]);

        assert!(!row(1)[11] && row(1)[12]);
        assert!(row(1)[31] && !row(1)[32]);

        assert!(!row(2)[25] && row(2)[26]);
        assert!(row(2)[113] && !row(2)[114]);

        assert!(!row(3)[19] && row(3)[20]);
        assert!(row(3)[299] && !row(3)[300]);
    }

    #[test]
    fn line_tool_breakeven_skips_short_fast_runs_and_triggers_on_long_or_safe() {
        let fast = SpeedProfile::preset(SpeedPreset::Fast);
        let balanced = SpeedProfile::preset(SpeedPreset::Balanced);
        let safe = SpeedProfile::preset(SpeedPreset::Safe);

        // Below min_line_span always stays on drag/click.
        assert!(!should_use_line_tool(4, 6, safe));

        // Short runs on Fast/Turbo stay on stepped drag instead of paying 54ms Shift overhead.
        assert!(!should_use_line_tool(40, 6, fast));
        assert!(!should_use_line_tool(300, 6, fast));
        // Long sign/frame runs on Fast cross the breakeven and use Line Tool.
        assert!(should_use_line_tool(800, 6, fast));

        // Safe and Balanced cross over earlier.
        assert!(!should_use_line_tool(24, 6, safe));
        assert!(should_use_line_tool(80, 6, safe));
        assert!(should_use_line_tool(300, 6, balanced));
    }

    #[test]
    fn t_pose_aspect_distinguishes_arms_down_from_t_pose() {
        assert!(!is_t_pose_rect(PixelRect::new(0, 0, 120, 400)));
        assert!(!is_t_pose_rect(PixelRect::new(0, 0, 280, 400)));
        assert!(is_t_pose_rect(PixelRect::new(0, 0, 288, 400)));
        assert!(is_t_pose_rect(PixelRect::new(0, 0, 380, 400)));
    }
}
