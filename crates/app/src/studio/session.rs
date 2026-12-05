use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use eframe::egui::{self, RichText, Ui};
use wipeink_core::plan::{Quality, Simulator, SimulatorState};

use super::Studio;
use crate::{
    monitor::{Action, RunState, Snapshot},
    state::Entry,
    widgets::{self, ACCENT, MUTED},
};

#[derive(Default)]
pub(super) struct Session {
    sim: Option<Simulator>,
    texture: Option<egui::TextureHandle>,
    next_frame: Option<Instant>,
    region: Option<String>,
    title: String,
    generation: u64,
    logged: bool,
}

impl Studio {
    pub(super) fn planner(&mut self, ui: &mut Ui) {
        widgets::heading(
            ui,
            "04 / PAINT",
            "Paint Planner",
            "Plan opaque brushwork for the native practice editor or rehearse on the software canvas.",
        );
        let mut quality = self.project.quality;
        let mut radius = self.project.custom_radius;
        let mut dither = self.project.dither;
        let mut body_target = self.body_target;
        widgets::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut body_target, false, "Flat artwork");
                ui.selectable_value(&mut body_target, true, "Current body view");
                egui::ComboBox::from_id_salt("quality")
                    .selected_text(quality.label())
                    .show_ui(ui, |ui| {
                        for entry in Quality::ALL {
                            ui.selectable_value(&mut quality, entry, entry.label());
                        }
                    });
                if quality == Quality::Custom {
                    ui.add(egui::Slider::new(&mut radius, 0..=32).text("Radius (sim px)"));
                }
                ui.checkbox(&mut dither, "Dither");
                ui.label(RichText::new(self.project.palette.name.as_str()).color(MUTED));
                if ui.button("Edit palette").clicked() {
                    self.page = super::Page::Settings;
                }
            });
        });
        if (quality, radius, dither)
            != (
                self.project.quality,
                self.project.custom_radius,
                self.project.dither,
            )
        {
            self.checkpoint();
            self.project.quality = quality;
            self.project.custom_radius = radius;
            self.project.dither = dither;
            self.body_target = body_target;
            self.changed();
        } else if body_target != self.body_target {
            self.body_target = body_target;
            self.request_render();
        }
        let plan = (!self.rendering)
            .then(|| {
                self.rendered
                    .as_ref()
                    .and_then(|output| output.plan.as_ref().ok())
                    .cloned()
            })
            .flatten();
        if let Some(plan) = &plan {
            let metrics = &plan.metrics;
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!("{} strokes", plan.strokes.len()))
                        .size(19.0)
                        .strong(),
                );
                ui.label(format!("{:.1}% coverage", 100.0 * metrics.coverage));
                ui.label(format!("{:.1}% error", 100.0 * metrics.error));
                ui.label(format!("{} color changes", metrics.color_changes));
                ui.label(format!(
                    "≈ {:.2} ms local raster work",
                    metrics.estimated_time.as_secs_f64() * 1000.0
                ));
            });
        } else if self.rendering {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Updating the paint plan…");
            });
        } else if let Some(Err(message)) = self.rendered.as_ref().map(|output| &output.plan) {
            ui.label(RichText::new(message).color(MUTED));
        }
        #[cfg(windows)]
        self.desktop_paint_panel(ui);
        let width = ((ui.available_width() - 13.0) / 2.0).max(170.0);
        let height = (ui.clip_rect().bottom() - ui.cursor().top() - 170.0)
            .clamp(145.0, (width * 0.84).clamp(190.0, 365.0));
        let surface = (self.body_target && !self.rendering)
            .then(|| self.textures.surface.as_ref().map(|(_, tex)| tex))
            .flatten();
        let show_recording =
            self.session.texture.is_some() && self.session.generation == self.generation;
        let mut guide_delta = 0;
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                widgets::eyebrow(ui, "01   PALETTE TARGET");
                let (_, area) = widgets::preview_over(
                    ui,
                    self.textures.target.as_ref(),
                    surface,
                    egui::vec2(width, height),
                    "No target yet",
                    egui::Sense::hover(),
                );
                if let Some(plan) = &plan
                    && let Some(index) = self.guide
                    && let Some(stroke) = plan.strokes.get(index)
                {
                    let size = self
                        .textures
                        .target
                        .as_ref()
                        .map_or(egui::Vec2::splat(1.0), egui::TextureHandle::resolution_vec2);
                    let at = |[x, y]: [u32; 2]| {
                        area.min
                            + egui::vec2(
                                (x as f32 + 0.5) * area.width() / size.x,
                                (y as f32 + 0.5) * area.height() / size.y,
                            )
                    };
                    let p = ui.painter_at(area);
                    p.line_segment(
                        [at(stroke.start), at(stroke.end)],
                        egui::Stroke::new(3.0, ACCENT),
                    );
                    p.circle_stroke(
                        at(stroke.start),
                        5.0,
                        egui::Stroke::new(2.0, egui::Color32::WHITE),
                    );
                    p.circle_filled(at(stroke.end), 3.0, ACCENT);
                }
            });
            ui.vertical(|ui| {
                widgets::eyebrow(
                    ui,
                    if show_recording {
                        "02   SESSION CANVAS"
                    } else {
                        "02   SIMULATED RESULT"
                    },
                );
                let result = if show_recording {
                    &self.session.texture
                } else {
                    &self.textures.simulated
                };
                widgets::preview_over(
                    ui,
                    result.as_ref(),
                    surface,
                    egui::vec2(width, height),
                    "No simulation yet",
                    egui::Sense::hover(),
                );
            });
        });
        let ctx = ui.ctx().clone();
        let state = self.session.sim.as_ref().map(Simulator::state);
        let running = state == Some(SimulatorState::Running);
        let paused = state == Some(SimulatorState::Paused);
        #[cfg(windows)]
        let native_busy = self.desktop_paint.busy();
        #[cfg(not(windows))]
        let native_busy = false;
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(
                plan.is_some() && !running && !paused && !native_busy,
                |ui| {
                    if widgets::action(ui, "Rehearse in software")
                        .on_hover_text(
                            "Preview the same brush model without desktop mouse messages",
                        )
                        .clicked()
                        && let Some(plan) = &plan
                    {
                        self.start_session(&ctx, Arc::clone(plan));
                    }
                },
            );
            if running && ui.button("Pause").clicked() {
                self.session_action(Action::Pause, &ctx);
            }
            if paused && ui.button("Resume").clicked() {
                self.session_action(Action::Resume, &ctx);
            }
            if (running || paused)
                && ui
                    .button("Stop")
                    .on_hover_text("Esc · Cancel immediately")
                    .clicked()
            {
                self.stop_session();
            }
            if self.session.sim.is_some() && !running {
                if ui.button("Undo stroke").clicked()
                    && let Some(sim) = &mut self.session.sim
                    && sim.undo()
                {
                    self.session.update_texture(&ctx);
                }
                if ui.button("Redo stroke").clicked()
                    && let Some(sim) = &mut self.session.sim
                    && sim.redo()
                {
                    self.session.update_texture(&ctx);
                }
                if !paused && ui.button("Clear session canvas").clicked() {
                    self.session = Session::default();
                }
            }
            if ui.button("Open monitor").clicked() {
                self.monitor.open = true;
            }
        });
        if let Some(sim) = &self.session.sim {
            let status = sim.status();
            let label = if show_recording {
                "Current plan"
            } else {
                "Earlier plan"
            };
            ui.add(egui::ProgressBar::new(status.progress).text(format!(
                "{label} · {} / {} strokes",
                status.completed_strokes, status.total_strokes
            )));
        }
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(plan.is_some(), egui::Button::new("Manual guide"))
                .on_hover_text("Highlight a stroke in local canvas coordinates. Draw it yourself.")
                .clicked()
            {
                self.guide = if self.guide.is_some() { None } else { Some(0) };
            }
            if let Some(index) = self.guide
                && let Some(plan) = &plan
                && let Some(stroke) = plan.strokes.get(index)
            {
                if ui
                    .add_enabled(index > 0, egui::Button::new("Previous"))
                    .clicked()
                {
                    guide_delta = -1;
                }
                if ui
                    .add_enabled(index + 1 < plan.strokes.len(), egui::Button::new("Next"))
                    .clicked()
                {
                    guide_delta = 1;
                }
                ui.label(format!(
                    "{} / {} · ({}, {}) to ({}, {}) · radius {}",
                    index + 1,
                    plan.strokes.len(),
                    stroke.start[0],
                    stroke.start[1],
                    stroke.end[0],
                    stroke.end[1],
                    stroke.radius
                ));
                ui.colored_label(
                    egui::Color32::from_rgb(stroke.color[0], stroke.color[1], stroke.color[2]),
                    "Ink",
                );
            }
        });
        if let Some(index) = &mut self.guide {
            *index = index.saturating_add_signed(guide_delta);
        }
    }

    #[cfg(windows)]
    pub(super) fn software_session_busy(&self) -> bool {
        self.session.sim.as_ref().is_some_and(|sim| {
            matches!(
                sim.state(),
                SimulatorState::Running | SimulatorState::Paused
            )
        })
    }

    fn start_session(&mut self, ctx: &egui::Context, plan: Arc<wipeink_core::plan::Plan>) {
        #[cfg(windows)]
        if self.desktop_paint.has_closed_run() {
            self.desktop_paint.reset();
        }
        let mut sim = Simulator::new(plan);
        sim.set_stroke_latency(Duration::from_millis(self.frame_ms));
        if !sim.start() {
            return;
        }
        self.session = Session {
            sim: Some(sim),
            generation: self.generation,
            next_frame: Some(Instant::now()),
            region: if self.body_target {
                Some(format!("{} view", self.project.view.label()))
            } else {
                Some("Flat artwork".into())
            },
            title: if self.body_target {
                "Body-view simulation".into()
            } else {
                "Flat artwork simulation".into()
            },
            ..Default::default()
        };
        self.session.update_texture(ctx);
        self.tell("Standalone simulation running · Esc stops it immediately.");
        ctx.request_repaint();
    }

    pub(super) fn tick_session(&mut self, ctx: &egui::Context) {
        let Some(sim) = &mut self.session.sim else {
            return;
        };
        if sim.state() != SimulatorState::Running {
            return;
        }
        if ctx.input(|input| input.viewport().minimized.unwrap_or(false)) {
            sim.pause();
            self.session.next_frame = None;
            self.tell("Simulation paused because the main window was minimized.");
            return;
        }
        let cadence = Duration::from_secs_f64(1.0 / f64::from(self.frame_hz));
        let now = Instant::now();
        let next = self.session.next_frame.unwrap_or(now);
        if now >= next {
            let count = sim.advance(cadence / 2);
            let completed = sim.state() == SimulatorState::Completed;
            let comparison = completed.then(|| sim.comparison());
            if count > 0 || completed {
                self.session.update_texture(ctx);
            }
            if let Some(comparison) = comparison {
                self.log_session(true);
                self.tell(if comparison.error == 0.0 {
                    "Simulation complete · Replay matches the planned canvas."
                } else {
                    "Simulation complete · Replay differs from the planned canvas."
                });
                return;
            }
            self.session.next_frame = Some(now + cadence);
            ctx.request_repaint_after(cadence);
        } else {
            ctx.request_repaint_after(next - now);
        }
    }

    pub(super) fn stop_session(&mut self) {
        if self.session.sim.as_mut().is_some_and(Simulator::cancel) {
            self.log_session(false);
            self.tell("Simulation stopped · Partial canvas retained.");
        }
    }

    fn log_session(&mut self, finished: bool) {
        if self.session.logged {
            return;
        }
        if let Some(sim) = &self.session.sim {
            let status = sim.status();
            self.session.logged = true;
            let entry = Entry {
                plan: self.session.title.clone(),
                strokes: status.completed_strokes,
                elapsed_ms: status.elapsed.as_millis() as u64,
                finished,
            };
            if let Err(error) = self.local.log(entry) {
                self.fail(format!(
                    "Session ended, but local history could not be saved: {error}"
                ));
            }
        }
    }

    fn session_action(&mut self, action: Action, ctx: &egui::Context) {
        if let Some(sim) = &mut self.session.sim {
            match action {
                Action::Pause => {
                    sim.pause();
                    self.session.next_frame = None;
                }
                Action::Resume => {
                    if sim.resume() {
                        self.session.next_frame = Some(Instant::now());
                        ctx.request_repaint();
                    }
                }
                Action::Cancel => self.stop_session(),
            }
        }
    }

    pub(super) fn monitor_ui(&mut self, ctx: &egui::Context) {
        if !self.monitor.open {
            return;
        }
        #[cfg(windows)]
        if self.desktop_monitor(ctx) {
            return;
        }
        let mut snapshot = Snapshot {
            guidance: "Open Paint Planner to rehearse or step through a design.".into(),
            ..Snapshot::default()
        };
        if let Some(sim) = &self.session.sim {
            let status = sim.status();
            snapshot.state = match status.state {
                SimulatorState::Running => RunState::Running,
                SimulatorState::Paused => RunState::Paused,
                SimulatorState::Cancelled | SimulatorState::Completed => RunState::Finished,
                SimulatorState::Ready => RunState::Idle,
            };
            snapshot.guidance = format!(
                "{} / {} strokes · {:?}",
                status.completed_strokes, status.total_strokes, status.state
            );
            snapshot.progress = status.progress;
            snapshot.elapsed = status.elapsed;
            snapshot.eta = Some(status.estimated_remaining);
            snapshot.color = status.active_color.map(color32);
            snapshot.region.clone_from(&self.session.region);
        }
        if let Some(index) = self.guide
            && let Some(output) = &self.rendered
            && let Ok(plan) = &output.plan
            && let Some(stroke) = plan.strokes.get(index)
        {
            snapshot.guidance = format!(
                "Manual step {} · ({}, {}) to ({}, {})",
                index + 1,
                stroke.start[0],
                stroke.start[1],
                stroke.end[0],
                stroke.end[1]
            );
            snapshot.color = Some(color32(stroke.color));
            if matches!(snapshot.state, RunState::Idle | RunState::Finished) {
                snapshot.progress = (index + 1) as f32 / plan.strokes.len() as f32;
                snapshot.region = Some(if self.body_target {
                    format!("{} view", self.project.view.label())
                } else {
                    "Flat artwork".into()
                });
            }
        }
        if let Some(action) = self.monitor.show(ctx, &snapshot) {
            self.session_action(action, ctx);
        }
    }
}

impl Session {
    fn update_texture(&mut self, ctx: &egui::Context) {
        let Some(sim) = &self.sim else { return };
        let canvas = sim.canvas();
        let color = egui::ColorImage::from_rgba_unmultiplied(
            [canvas.width() as usize, canvas.height() as usize],
            canvas.as_raw(),
        );
        if let Some(texture) = &mut self.texture {
            texture.set(color, egui::TextureOptions::LINEAR);
        } else {
            self.texture =
                Some(ctx.load_texture("session canvas", color, egui::TextureOptions::LINEAR));
        }
    }
}

fn color32([r, g, b, a]: [u8; 4]) -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(r, g, b, a)
}
