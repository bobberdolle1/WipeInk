use std::{
    collections::BTreeSet,
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

use eframe::egui::{self, RichText, Ui};
use image::RgbaImage;
use wipeink_core::{
    execution::{Execution, ExecutionState},
    plan::{self, Plan, Quality},
};

use super::Studio;
use crate::{
    monitor::{Action, RunState, Snapshot},
    practice::{CalibrationStep, Practice},
    state::Entry,
    widgets::{self, ACCENT, MUTED, SUCCESS},
};

const CALIBRATION_POINTS: [(CalibrationStep, &str); 4] = [
    (CalibrationStep::CanvasFirst, "Canvas top-left"),
    (CalibrationStep::CanvasLast, "Canvas bottom-right"),
    (CalibrationStep::PaletteFirst, "First swatch center"),
    (CalibrationStep::PaletteLast, "Last swatch center"),
];

struct Prepared {
    plan: Arc<Plan>,
    colors: Vec<[u8; 4]>,
}

struct Painting {
    editor: Practice,
    execution: Execution,
    reference: Arc<Plan>,
    generation: u64,
    region: String,
    verified: Option<bool>,
    logged: bool,
    displayed_revision: Option<u64>,
    preview_time: Instant,
    live_preview: Option<egui::TextureHandle>,
}

#[derive(Default)]
pub(super) struct DesktopPaint {
    loading: Option<mpsc::Receiver<Result<Prepared, String>>>,
    output: Option<Painting>,
    generation: u64,
    region: String,
    extra_delay_ms: u64,
}

impl Studio {
    pub(super) fn desktop_paint_panel(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let software_busy = self.software_session_busy();
        let available = !software_busy
            && !self.rendering
            && self
                .rendered
                .as_ref()
                .is_some_and(|r| r.target.width() != 0);
        let mut outcome = Ok(());
        let mut picked = false;
        let mut close = false;
        let mut show_monitor = false;
        widgets::card(ui, |ui| {
            widgets::eyebrow(ui, "WINDOWS / POINTER PAINTING");
            ui.label("Paint by selecting actual swatches and dragging the brush in WipeInk's native practice editor. Rust is not a selectable destination.");
            if self.desktop_paint.loading.is_some() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Preparing opaque brush strokes…");
                });
                return;
            }
            let Some(painting) = &mut self.desktop_paint.output else {
                ui.add_enabled_ui(available, |ui| {
                    picked = widgets::action(ui, "Open native practice editor").clicked();
                });
                return;
            };
            let snapshot = painting.editor.snapshot();
            let state = painting.execution.status().state;
            let stale = painting.generation != self.generation;
            let running = state == ExecutionState::Running;
            let finished = matches!(state, ExecutionState::Stopped | ExecutionState::Completed);
            let can_resume = !software_busy
                && !stale
                && snapshot.visible
                && snapshot.calibration.valid
                && !snapshot.stop_requested;
            if stale {
                ui.colored_label(
                    ACCENT,
                    "Design or palette changed. Close this practice editor and prepare a new plan.",
                );
            } else if !snapshot.visible {
                ui.colored_label(
                    ACCENT,
                    "Editor hidden or closed. Restore it before resuming, or open a fresh editor.",
                );
            }
            if !running && !finished && !stale && snapshot.visible {
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .button(if snapshot.calibration.valid {
                            "Verify alignment again"
                        } else {
                            "Verify editor alignment"
                        })
                        .clicked()
                    {
                        outcome = painting.editor.complete_calibration();
                    }
                    if (snapshot.calibration.captured.iter().any(Option::is_some)
                        || snapshot.calibration.armed.is_some())
                        && ui.button("Use editor defaults").clicked()
                    {
                        outcome = painting.editor.use_generated_calibration();
                    }
                    ui.menu_button("Manual calibration", |ui| {
                        for (i, (point, label)) in CALIBRATION_POINTS.into_iter().enumerate() {
                            let label = if snapshot.calibration.captured[i].is_some() {
                                format!("Replace {label}")
                            } else {
                                label.to_owned()
                            };
                            if ui.button(label).clicked() {
                                outcome = painting.editor.arm_calibration(point);
                                ui.close();
                            }
                        }
                    });
                    if let Some(armed) = snapshot.calibration.armed {
                        let label = CALIBRATION_POINTS
                            .iter()
                            .find(|(step, _)| *step == armed)
                            .map_or("marked point", |(_, label)| *label);
                        ui.colored_label(ACCENT, format!("Click {label} in the native editor."));
                    } else if snapshot.calibration.valid {
                        ui.colored_label(SUCCESS, "Alignment verified");
                    }
                });
            }
            let mut action = None;
            ui.horizontal_wrapped(|ui| {
                if state == ExecutionState::Ready {
                    ui.add_enabled_ui(can_resume, |ui| {
                        if widgets::action(ui, "Start pointer painting")
                            .on_hover_text("Clear this practice canvas and start the current plan.")
                            .clicked()
                        {
                            action = Some(PaintAction::Start);
                        }
                    });
                }
                if running && ui.button("Pause painting").clicked() {
                    action = Some(PaintAction::Pause);
                }
                if state == ExecutionState::Paused
                    && ui
                        .add_enabled(can_resume, egui::Button::new("Resume painting"))
                        .clicked()
                {
                    action = Some(PaintAction::Resume);
                }
                if matches!(state, ExecutionState::Running | ExecutionState::Paused)
                    && ui
                        .button("Emergency stop")
                        .on_hover_text("Esc also stops painting in either WipeInk window.")
                        .clicked()
                {
                    action = Some(PaintAction::Stop);
                }
                show_monitor = ui.button("Show paint monitor").clicked();
                if !running {
                    close = ui.button("Close practice editor").clicked();
                }
                ui.add_enabled(
                    !running,
                    egui::Slider::new(&mut self.desktop_paint.extra_delay_ms, 0..=50)
                        .text("Extra delay (ms)"),
                );
            });
            if let Some(action) = action {
                outcome =
                    painting.action(action, self.desktop_paint.extra_delay_ms, self.generation);
                ctx.request_repaint();
            }
            let status = painting.execution.status();
            ui.add(egui::ProgressBar::new(status.progress).text(format!(
                "{} · {} / {} strokes",
                status.state.label(),
                status.completed_strokes,
                status.total_strokes
            )));
            ui.small(format!(
                "Strokes received by native canvas: {}",
                snapshot.stroke_count
            ));
            if let Some(reason) = status.interruption_reason {
                ui.colored_label(ACCENT, reason);
            }
            if let Some(verified) = painting.verified {
                let (color, message) = if verified {
                    (SUCCESS, "Native canvas matches the brush plan.")
                } else {
                    (
                        ACCENT,
                        "Native canvas differs from the brush plan. Inspect the result.",
                    )
                };
                ui.colored_label(color, message);
            }
            if let Some(texture) = &painting.live_preview {
                let width = ui.available_width().clamp(100.0, 330.0);
                let size = texture.resolution_vec2();
                let height = (width * size.y / size.x).min(190.0);
                ui.collapsing("Live practice canvas", |ui| {
                    widgets::preview(
                        ui,
                        Some(texture),
                        egui::vec2(width, height),
                        "",
                        egui::Sense::hover(),
                    );
                });
            }
            ui.label(RichText::new("Opaque brush: pixels below 50% alpha are omitted. Pause and verify the editor if its geometry changes.").color(MUTED).size(12.0));
        });
        if close {
            self.desktop_paint.reset();
        }
        if show_monitor {
            self.monitor.open = true;
        }
        if let Err(message) = outcome {
            self.fail(message);
        }
        if picked && let Some(rendered) = &self.rendered {
            let region = if self.body_target {
                format!("{} view", self.project.view.label())
            } else {
                "Flat artwork".into()
            };
            let request = self.desktop_paint.prepare(
                &ctx,
                rendered.target.clone(),
                self.project.quality,
                self.project.custom_radius,
                self.generation,
                region,
            );
            match request {
                Ok(()) => self.tell("Preparing desktop brush plan…"),
                Err(message) => self.fail(message),
            }
        }
    }

    pub(super) fn tick_desktop_paint(&mut self, ctx: &egui::Context) {
        if let Some(loading) = &self.desktop_paint.loading {
            match loading.try_recv() {
                Ok(result) => {
                    self.desktop_paint.loading = None;
                    if self.generation == self.desktop_paint.generation {
                        match result.and_then(|prepared| self.desktop_paint.open(prepared)) {
                            Ok(()) => self.tell(
                                "Native practice editor opened. Verify alignment before starting.",
                            ),
                            Err(error) => self.fail(error),
                        }
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.desktop_paint.loading = None;
                    self.fail("Desktop planning did not complete.");
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        let Some(painting) = &mut self.desktop_paint.output else {
            return;
        };
        let snapshot = painting.editor.snapshot();
        if snapshot.stop_requested {
            painting.stop();
        } else if painting.execution.status().state == ExecutionState::Running {
            if painting.generation != self.generation {
                painting.interrupt("Design or palette changed. Prepare a new painting plan.");
            } else if !snapshot.visible || !snapshot.calibration.valid {
                painting.interrupt("Practice editor hidden or alignment invalid. Restore or recalibrate it, then resume.");
            } else if ctx.input(|input| input.viewport().minimized.unwrap_or(false)) {
                painting
                    .interrupt("Studio minimized. Resume when both WipeInk windows are visible.");
            } else if let Some(next) = painting
                .execution
                .tick(Instant::now(), |stroke, radius, color| {
                    painting.editor.dispatch(stroke, color, radius)
                })
            {
                ctx.request_repaint_after(next.max(Duration::from_millis(1)));
            }
        } else if matches!(
            painting.execution.status().state,
            ExecutionState::Ready | ExecutionState::Paused
        ) {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        let status = painting.execution.status();
        let terminal = matches!(
            status.state,
            ExecutionState::Completed | ExecutionState::Stopped
        );
        if painting.displayed_revision != Some(snapshot.revision)
            && (terminal || painting.preview_time.elapsed() >= Duration::from_millis(100))
        {
            painting.preview_time = Instant::now();
            painting.displayed_revision = Some(snapshot.revision);
            let canvas = painting.editor.canvas();
            let pixels = egui::ColorImage::from_rgba_unmultiplied(
                [canvas.width() as usize, canvas.height() as usize],
                canvas.as_raw(),
            );
            if let Some(texture) = &mut painting.live_preview {
                texture.set(pixels, egui::TextureOptions::LINEAR);
            } else {
                painting.live_preview = Some(ctx.load_texture(
                    "native practice paint",
                    pixels,
                    egui::TextureOptions::LINEAR,
                ));
            }
        }
        if terminal && !painting.logged {
            let completed = status.state == ExecutionState::Completed;
            let entry = Entry {
                plan: "Windows pointer practice".into(),
                strokes: status.completed_strokes,
                elapsed_ms: status.elapsed.as_millis() as u64,
                finished: completed,
            };
            painting.logged = true;
            let message = if completed {
                let actual = painting.editor.canvas();
                let matches = plan::compare_canvases(painting.reference.preview(), &actual)
                    .is_some_and(|diff| diff.error == 0.0);
                painting.verified = Some(matches);
                if matches {
                    "Pointer painting complete · Native canvas matches the brush plan."
                } else {
                    "Pointer painting complete · Native canvas differs from the brush plan."
                }
            } else {
                "Pointer painting stopped · Partial native canvas retained."
            };
            match self.local.log(entry) {
                Ok(()) if painting.verified == Some(false) => self.fail(message),
                Ok(()) => self.tell(message),
                Err(error) => self.fail(format!("{message} History could not be saved: {error}")),
            }
        }
    }

    pub(super) fn stop_desktop_paint(&mut self) {
        if let Some(painting) = &mut self.desktop_paint.output {
            painting.stop();
        }
    }

    pub(super) fn desktop_monitor(&mut self, ctx: &egui::Context) -> bool {
        let Some(painting) = &mut self.desktop_paint.output else {
            return false;
        };
        let status = painting.execution.status();
        if status.state == ExecutionState::Ready {
            return false;
        }
        let state = match status.state {
            ExecutionState::Ready => RunState::Idle,
            ExecutionState::Running => RunState::Running,
            ExecutionState::Paused => RunState::Paused,
            ExecutionState::Stopped | ExecutionState::Completed => RunState::Finished,
        };
        let snapshot = Snapshot {
            guidance: status.interruption_reason.map_or_else(
                || {
                    format!(
                        "Native practice · {} / {} accepted",
                        status.completed_strokes, status.total_strokes
                    )
                },
                str::to_owned,
            ),
            progress: status.progress,
            elapsed: status.elapsed,
            eta: Some(status.estimated_remaining),
            color: status
                .active_color
                .map(|[r, g, b, a]| egui::Color32::from_rgba_unmultiplied(r, g, b, a)),
            region: Some(painting.region.clone()),
            state,
        };
        if let Some(action) = self.monitor.show(ctx, &snapshot) {
            let action = match action {
                Action::Pause => PaintAction::Pause,
                Action::Resume => PaintAction::Resume,
                Action::Cancel => PaintAction::Stop,
            };
            if let Err(error) =
                painting.action(action, self.desktop_paint.extra_delay_ms, self.generation)
            {
                self.fail(error);
            }
            ctx.request_repaint();
        }
        true
    }
}

impl DesktopPaint {
    pub(super) fn reset(&mut self) {
        if let Some(painting) = &mut self.output {
            painting.stop();
        }
        self.output = None;
        self.loading = None;
    }

    pub(super) fn pause(&mut self) {
        if let Some(painting) = &mut self.output {
            painting.interrupt("Studio opened a project dialog. Resume explicitly.");
        }
    }

    pub(super) fn busy(&self) -> bool {
        self.output.as_ref().is_some_and(|p| {
            matches!(
                p.execution.status().state,
                ExecutionState::Running | ExecutionState::Paused
            )
        })
    }

    pub(super) fn has_closed_run(&self) -> bool {
        self.output
            .as_ref()
            .is_some_and(|p| p.execution.is_finished())
    }

    fn prepare(
        &mut self,
        ctx: &egui::Context,
        image: RgbaImage,
        quality: Quality,
        radius: u8,
        generation: u64,
        region: String,
    ) -> Result<(), String> {
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("desktop-brush-plan".into())
            .spawn(move || {
                let _ = tx.send(prepare(image, quality, radius));
                ctx.request_repaint();
            })
            .map_err(|error| format!("Cannot start desktop planner: {error}"))?;
        self.loading = Some(rx);
        self.generation = generation;
        self.region = region;
        Ok(())
    }

    fn open(&mut self, prepared: Prepared) -> Result<(), String> {
        let (width, height) = prepared.plan.preview().dimensions();
        let editor = Practice::open([width, height], prepared.colors)?;
        self.output = Some(Painting {
            editor,
            execution: Execution::new(Arc::clone(&prepared.plan)),
            reference: prepared.plan,
            generation: self.generation,
            region: self.region.clone(),
            verified: None,
            logged: false,
            displayed_revision: None,
            preview_time: Instant::now(),
            live_preview: None,
        });
        Ok(())
    }
}

#[derive(Clone, Copy)]
enum PaintAction {
    Start,
    Pause,
    Resume,
    Stop,
}

impl Painting {
    fn action(&mut self, action: PaintAction, delay: u64, generation: u64) -> Result<(), String> {
        match action {
            PaintAction::Start | PaintAction::Resume => {
                let snapshot = self.editor.snapshot();
                if self.generation != generation
                    || !snapshot.visible
                    || !snapshot.calibration.valid
                    || snapshot.stop_requested
                {
                    return Err(
                        "The current design and an aligned, visible practice editor are required."
                            .into(),
                    );
                }
                self.execution.set_min_delay(Duration::from_millis(delay));
                if matches!(action, PaintAction::Start) {
                    self.editor.clear()?;
                    self.execution.start();
                } else {
                    self.execution.resume();
                }
            }
            PaintAction::Pause => {
                if self.execution.pause() {
                    self.editor.abort();
                }
            }
            PaintAction::Stop => self.stop(),
        }
        Ok(())
    }

    fn interrupt(&mut self, reason: &str) {
        if self.execution.interrupt(reason.to_owned()) {
            self.editor.abort();
        }
    }

    fn stop(&mut self) {
        if self.execution.stop() {
            self.editor.abort();
        }
    }
}

fn prepare(mut target: RgbaImage, quality: Quality, radius: u8) -> Result<Prepared, String> {
    for pixel in target.pixels_mut() {
        if pixel[3] < 128 {
            pixel.0 = [0; 4];
        } else {
            pixel[3] = 255;
        }
    }
    let plan = plan::plan(&target, quality, radius).map_err(|error| error.to_string())?;
    if plan.strokes.is_empty() {
        return Err("Nothing to paint. Use opaque artwork or select a visible body region.".into());
    }
    let colors = plan
        .strokes
        .iter()
        .map(|stroke| stroke.color)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    Ok(Prepared {
        plan: Arc::new(plan),
        colors,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn practice_target_drops_sub_half_alpha_and_collapses_swatches() {
        let mut target = RgbaImage::new(4, 1);
        for (x, alpha) in [0_u8, 127, 128, 200].into_iter().enumerate() {
            target.put_pixel(x as u32, 0, Rgba([22, 65, 170, alpha]));
        }
        let prepared = prepare(target, Quality::UltraDetail, 0).unwrap();
        assert_eq!(prepared.colors, vec![[22, 65, 170, 255]]);
        assert_eq!(prepared.plan.preview().get_pixel(0, 0).0, [0; 4]);
        assert_eq!(prepared.plan.preview().get_pixel(1, 0).0, [0; 4]);
        assert_eq!(
            prepared.plan.preview().get_pixel(2, 0).0,
            [22, 65, 170, 255]
        );
        assert_eq!(
            prepared.plan.preview().get_pixel(3, 0).0,
            [22, 65, 170, 255]
        );
    }

    #[test]
    #[ignore = "requires an interactive Windows desktop"]
    fn native_mouse_execution_uses_swatches_and_brush_and_replays_exactly() {
        let mut target = RgbaImage::new(73, 57);
        for y in 8..42 {
            for x in 10..42 {
                target.put_pixel(x, y, Rgba([40, 85, 156, 255]));
            }
        }
        for x in 5..58 {
            target.put_pixel(x, 49, Rgba([225, 85, 25, 255]));
        }
        let prepared = prepare(target, Quality::HighQuality, 0).unwrap();
        assert!(prepared.plan.strokes.iter().any(|stroke| stroke.radius > 0));
        assert!(
            prepared
                .plan
                .strokes
                .iter()
                .any(|stroke| stroke.radius == 0)
        );
        let mut desktop = DesktopPaint::default();
        desktop.open(prepared).unwrap();
        let painting = desktop.output.as_mut().unwrap();
        assert!(!painting.editor.snapshot().calibration.valid);
        assert!(painting.action(PaintAction::Start, 0, 0).is_err());
        painting.editor.complete_calibration().unwrap();
        painting.action(PaintAction::Start, 0, 0).unwrap();
        drive_native(painting);
        let prefix = painting.execution.status().completed_strokes;
        assert!(prefix > 0 && prefix < painting.reference.strokes.len());
        painting.action(PaintAction::Pause, 0, 0).unwrap();
        drive_native(painting);
        assert_eq!(painting.execution.status().completed_strokes, prefix);
        painting.action(PaintAction::Resume, 0, 0).unwrap();
        let deadline = Instant::now() + Duration::from_secs(8);
        while painting.execution.status().state == ExecutionState::Running
            && Instant::now() < deadline
        {
            drive_native(painting);
        }
        let status = painting.execution.status();
        assert_eq!(
            status.state,
            ExecutionState::Completed,
            "{:?}",
            status.interruption_reason
        );
        assert_eq!(
            painting.editor.snapshot().stroke_count as usize,
            painting.reference.strokes.len()
        );
        assert_eq!(painting.editor.canvas(), *painting.reference.preview());
    }

    fn drive_native(painting: &mut Painting) {
        if let Some(wait) = painting
            .execution
            .tick(Instant::now(), |stroke, radius, color| {
                painting.editor.dispatch(stroke, color, radius)
            })
        {
            std::thread::sleep(wait.max(Duration::from_millis(1)));
        }
    }
}
