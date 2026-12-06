use std::{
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
        self, BodyMask, BrushRange, Canvas, MaskSpace, Mode, PrepareOptions, Prepared, Swatch,
    },
    plan::Quality,
    vision::Mask,
};

use crate::external_win::{DesktopTarget, Geometry, Point, SpeedPreset, SpeedProfile};

#[derive(Clone, Copy)]
pub(super) enum Command {
    StartResume,
    ArmStartResume,
    Pause,
}

pub(super) struct Config {
    pub target: DesktopTarget,
    pub geometry: Geometry,
    pub canvas: Canvas,
    pub brush: u32,
    pub brush_slider: Option<[Point; 2]>,
    pub brush_points: [Option<Point>; 2],
    pub brush_range: Option<BrushRange>,
    pub coarse_radius: u8,
    pub quality: Quality,
    pub dither: bool,
    pub alpha_threshold: u8,
    pub body_mask: Option<Mask>,
    pub swatches: Vec<Swatch>,
    pub mode: Mode,
    pub artwork: Option<RgbaImage>,
    pub delay: Duration,
    pub speed_preset: SpeedPreset,
    pub verify_swatches: bool,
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
    pub expected_target: Option<Arc<RgbaImage>>,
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
            expected_target: None,
        }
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
    ) -> Result<Self, String> {
        stop.store(false, Ordering::Release);
        let ctx = ctx.clone();
        let status = Arc::new(Mutex::new(Progress::default()));
        let handle = Arc::clone(&status);
        let interrupt = Arc::clone(&stop);
        let (command, rx) = mpsc::sync_channel(4);
        let thread = thread::Builder::new()
            .name("external-paint-execution".into())
            .spawn(move || {
                let result = run(&ctx, config, &interrupt, &rx, &handle);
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
) -> Result<(), String> {
    let body_mask = config.body_mask.as_ref().map(|mask| BodyMask {
        mask,
        space: MaskSpace::Canvas,
    });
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
    options.brush_range = config.brush_range;
    options.body_mask = body_mask;

    let prepared = external::prepare_with_options(config.artwork.as_ref(), &options)
        .map_err(|error| error.to_string())?;
    config.artwork = None;
    config.body_mask = None;

    let expected_target = Some(Arc::new(prepared.plan.preview().clone()));
    let profile = SpeedProfile::preset(config.speed_preset);
    let mut execution = Execution::new(Arc::clone(&prepared.plan));
    execution.set_min_delay(config.delay);
    let mut details = format!(
        "Ready ({} strokes). Focus {}, then press Ctrl+Shift+F9.",
        prepared.plan.strokes.len(),
        config.target.label()
    );
    let mut arm_until = None;
    let mut waiting_command = None;
    let mut last_publish = None;
    let mut next_dispatch = Instant::now();
    let mut not_before = next_dispatch;
    loop {
        let before = execution.status().state;
        if stop.load(Ordering::Acquire) {
            execution.stop();
            if before == ExecutionState::Ready {
                *output.lock().unwrap() = Progress {
                    state: ExecutionState::Stopped,
                    total: prepared.plan.strokes.len(),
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
                    begin(&mut execution, &mut details, &mut next_dispatch);
                }
            }
        }
        let now = Instant::now();
        if execution.status().state == ExecutionState::Running {
            if let Err(error) = config.target.ready(config.geometry) {
                execution.interrupt(error);
            } else if now >= next_dispatch && now >= not_before {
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
        }
        let status = execution.status();
        let state = status.state;
        let final_state = execution.is_finished();
        if final_state
            || before != state
            || last_publish
                .is_none_or(|instant: Instant| instant.elapsed() >= Duration::from_millis(75))
        {
            let delivered = status.completed_strokes;
            let detail = match state {
                ExecutionState::Completed => format!(
                    "Finished {delivered} strokes in {:.1} s. Run Post-Paint Verify to inspect coverage.",
                    status.elapsed.as_secs_f64()
                ),
                ExecutionState::Stopped => {
                    format!("Stopped after {delivered} strokes.")
                }
                _ => status
                    .interruption_reason
                    .map_or_else(|| details.clone(), str::to_owned),
            };
            let observed_eta = if state != ExecutionState::Running || delivered == 0 {
                status.estimated_remaining
            } else {
                (status.elapsed / delivered as u32)
                    .saturating_mul((status.total_strokes - delivered) as u32)
                    .max(status.estimated_remaining)
            };
            *output.lock().unwrap() = Progress {
                state,
                sent: delivered,
                total: status.total_strokes,
                elapsed: status.elapsed,
                eta: observed_eta,
                color: status.active_color,
                detail,
                preparing: false,
                armed: arm_until.is_some(),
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

fn begin(execution: &mut Execution, details: &mut String, next_dispatch: &mut Instant) {
    if execution.start() || execution.resume() {
        *details = "Painting in the target window. Ctrl+Shift+F10 or Esc stops.".into();
        *next_dispatch = Instant::now();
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
    if select_brush {
        if let (Some([track_start, track_end]), Some(ratio)) =
            (config.brush_slider, prepared.slider_ratio(stroke.radius))
        {
            config.target.set_slider_ratio(
                config.geometry,
                track_start,
                track_end,
                ratio,
                profile,
                stop,
            )?;
        } else if let Some(point) = config.brush_points[usize::from(stroke.radius != 0)] {
            config.target.click_ui(config.geometry, point, stop)?;
        }
    }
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
