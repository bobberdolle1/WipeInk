use std::sync::{Arc, LazyLock};
use std::time::Duration;

use eframe::egui::{self, Color32, RichText, Ui};

use crate::widgets::{ACCENT, BASE, ERROR, MUTED, SUCCESS};

const CLICK_THROUGH: bool = cfg!(any(target_os = "windows", target_os = "macos"));

pub(crate) fn window_icon() -> Arc<egui::IconData> {
    static ICON: LazyLock<Arc<egui::IconData>> = LazyLock::new(|| {
        let rgba = image::load_from_memory_with_format(
            include_bytes!("../../../assets/wipeink.png"),
            image::ImageFormat::Png,
        )
        .expect("WipeInk window icon must be a valid PNG")
        .into_rgba8();
        let (width, height) = rgba.dimensions();
        Arc::new(egui::IconData {
            rgba: rgba.into_raw(),
            width,
            height,
        })
    });
    Arc::clone(&ICON)
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum RunState {
    #[default]
    Idle,
    Preparing,
    Running,
    Paused,
    Finished,
    Stopped,
}

impl RunState {
    fn label(self, ru: bool) -> &'static str {
        match (self, ru) {
            (Self::Idle, true) => "Готов",
            (Self::Preparing, true) => "Подготовка",
            (Self::Running, true) => "Рисует",
            (Self::Paused, true) => "Пауза",
            (Self::Finished, true) => "Готово",
            (Self::Stopped, true) => "Остановлено",
            (Self::Idle, false) => "Ready",
            (Self::Preparing, false) => "Preparing",
            (Self::Running, false) => "In progress",
            (Self::Paused, false) => "Paused",
            (Self::Finished, false) => "Complete",
            (Self::Stopped, false) => "Stopped",
        }
    }
}

#[derive(Clone, Default)]
pub(crate) struct Snapshot {
    pub(crate) guidance: String,
    /// A fraction between zero and one.
    pub(crate) progress: f32,
    pub(crate) elapsed: Duration,
    pub(crate) eta: Option<Duration>,
    pub(crate) color: Option<Color32>,
    pub(crate) region: Option<String>,
    pub(crate) state: RunState,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    Pause,
    Resume,
    Cancel,
}

pub(crate) struct Monitor {
    pub(crate) open: bool,
    pub(crate) ru: bool,
    expanded: bool,
    opacity: u8,
    click_through: bool,
}

impl Default for Monitor {
    fn default() -> Self {
        Self {
            open: false,
            ru: true,
            expanded: false,
            opacity: 100,
            click_through: false,
        }
    }
}

impl Monitor {
    pub(crate) fn settings_ui(&mut self, ui: &mut Ui) {
        let ru = self.ru;
        ui.checkbox(
            &mut self.open,
            if ru {
                "Монитор поверх окон"
            } else {
                "Always-on-top monitor"
            },
        )
        .on_hover_text(if ru {
            "Показывать ход нанесения и управление в отдельном окне."
        } else {
            "Show progress and controls in a separate window."
        });
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(
                &mut self.expanded,
                false,
                if ru {
                    "Компактный"
                } else {
                    "Compact"
                },
            )
            .on_hover_text(if ru {
                "Краткий статус в одну строку."
            } else {
                "One-line status."
            });
            ui.selectable_value(
                &mut self.expanded,
                true,
                if ru {
                    "Расширенный"
                } else {
                    "Expanded"
                },
            )
            .on_hover_text(if ru {
                "Показать полный текст статуса."
            } else {
                "Show full session guidance."
            });
        });
        ui.label(if ru {
            "Непрозрачность окна"
        } else {
            "Panel opacity"
        });
        ui.add(egui::Slider::new(&mut self.opacity, 65..=100).suffix("%"))
            .on_hover_text(if ru {
                "Зависит от поддержки прозрачности видеодрайвером."
            } else {
                "Transparency depends on desktop and graphics support."
            });
        ui.add_enabled(
            CLICK_THROUGH,
            egui::Checkbox::new(
                &mut self.click_through,
                if ru {
                    "Пропускать клики сквозь окно"
                } else {
                    "Click-through"
                },
            ),
        )
        .on_hover_text(if ru {
            "Клики будут попадать в окно под монитором. Управление в мониторе отключится."
        } else {
            "Pass clicks to the window underneath. This disables monitor controls."
        })
        .on_disabled_hover_text(if ru {
            "Недоступно на этой платформе."
        } else {
            "Click-through is not available on this platform."
        });
        if self.click_through {
            ui.small(if ru {
                "Отключите здесь, чтобы перетащить монитор."
            } else {
                "Turn off click-through here to move or use the monitor."
            });
        } else {
            ui.small(if ru {
                "Перетаскивайте монитор за заголовок."
            } else {
                "Drag the monitor's title bar to position it."
            });
        }
    }

    pub(crate) fn show(&mut self, ctx: &egui::Context, snapshot: &Snapshot) -> Option<Action> {
        if !self.open || ctx.embed_viewports() {
            return None;
        }
        if snapshot.state == RunState::Running {
            ctx.request_repaint_after(Duration::from_secs(1));
        }

        let size = if self.expanded {
            [446.0, 262.0]
        } else {
            [356.0, 186.0]
        };
        let builder = egui::ViewportBuilder::default()
            .with_title(if self.ru {
                "Монитор WipeInk"
            } else {
                "WipeInk Monitor"
            })
            .with_icon(window_icon())
            .with_position([16.0, 112.0])
            .with_inner_size(size)
            .with_resizable(false)
            .with_maximize_button(false)
            .with_minimize_button(false)
            .with_active(false)
            .with_taskbar(false)
            .with_always_on_top()
            .with_transparent(true)
            .with_mouse_passthrough(CLICK_THROUGH && self.click_through);
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("wipeink-session-monitor"),
            builder,
            |ui, class| {
                if class != egui::ViewportClass::Immediate {
                    return None;
                }
                if ui.input(|input| input.viewport().close_requested()) {
                    self.open = false;
                    ctx.request_repaint_of(egui::ViewportId::ROOT);
                    return None;
                }
                self.viewport_ui(ui, snapshot)
            },
        )
    }

    fn viewport_ui(&mut self, ui: &mut Ui, snapshot: &Snapshot) -> Option<Action> {
        let ru = self.ru;
        let alpha = (u16::from(self.opacity) * 255 / 100) as u8;
        let frame = egui::Frame::new()
            .fill(Color32::from_rgba_unmultiplied(
                BASE.r(),
                BASE.g(),
                BASE.b(),
                alpha,
            ))
            .inner_margin(12);
        egui::CentralPanel::no_frame()
            .frame(frame)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.horizontal(|ui| {
                    ui.label(RichText::new("WIPEINK").strong().color(ACCENT));
                    let state_color = match snapshot.state {
                        RunState::Finished => SUCCESS,
                        RunState::Stopped => ERROR,
                        RunState::Running => ACCENT,
                        RunState::Idle | RunState::Paused | RunState::Preparing => MUTED,
                    };
                    ui.label(RichText::new(snapshot.state.label(ru)).color(state_color));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let label = if self.expanded {
                            if ru { "Свернуть" } else { "Compact" }
                        } else if ru {
                            "Подробнее"
                        } else {
                            "Expand"
                        };
                        if ui
                            .add_enabled(!self.click_through, egui::Button::new(label))
                            .on_hover_text(if ru {
                                "Изменить размер окна монитора."
                            } else {
                                "Switch monitor size."
                            })
                            .clicked()
                        {
                            self.expanded = !self.expanded;
                            ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
                        }
                    });
                });

                ui.add(
                    egui::ProgressBar::new(snapshot.progress)
                        .fill(ACCENT)
                        .show_percentage(),
                );
                let eta = snapshot.eta.map_or_else(|| "-".to_owned(), clock);
                ui.horizontal_wrapped(|ui| {
                    ui.small(if ru { "Прошло" } else { "Elapsed" });
                    ui.monospace(clock(snapshot.elapsed));
                    ui.separator();
                    ui.small(if ru { "Осталось" } else { "ETA" });
                    ui.monospace(eta);
                });
                ink_and_region(ui, snapshot, ru);

                let guidance = if snapshot.guidance.is_empty() {
                    if ru {
                        "Ожидание запуска."
                    } else {
                        "No session guidance yet."
                    }
                } else {
                    snapshot.guidance.as_str()
                };
                if self.expanded {
                    ui.separator();
                    ui.label(
                        RichText::new(if ru { "СТАТУС" } else { "GUIDANCE" })
                            .small()
                            .strong()
                            .color(MUTED),
                    );
                    egui::ScrollArea::vertical()
                        .max_height(61.0)
                        .show(ui, |ui| ui.label(guidance));
                } else {
                    ui.add(egui::Label::new(guidance).truncate())
                        .on_hover_text(guidance);
                }
                ui.add_enabled_ui(!self.click_through, |ui| {
                    controls_ui(ui, snapshot.state, ru)
                })
                .inner
            })
            .inner
    }
}

fn controls_ui(ui: &mut Ui, state: RunState, ru: bool) -> Option<Action> {
    let (label, action) = match state {
        RunState::Running => (if ru { "Пауза" } else { "Pause" }, Action::Pause),
        RunState::Paused => (if ru { "Продолжить" } else { "Resume" }, Action::Resume),
        RunState::Idle | RunState::Preparing | RunState::Finished | RunState::Stopped => {
            return None;
        }
    };
    ui.horizontal_wrapped(|ui| {
        let clicked = ui
            .button(label)
            .on_hover_text(match (action, ru) {
                (Action::Pause, true) => "Приостановить нанесение.",
                (Action::Pause, false) => "Pause painting.",
                (_, true) => "Вернитесь в окно нанесения в течение 10 секунд.",
                (_, false) => "Return to the target window within 10 seconds.",
            })
            .clicked();
        let cancel = ui
            .button(RichText::new(if ru { "Стоп" } else { "Stop" }).color(ERROR))
            .on_hover_text(if ru {
                "Остановить текущий сеанс."
            } else {
                "Stop this session."
            })
            .clicked();
        if clicked {
            Some(action)
        } else {
            cancel.then_some(Action::Cancel)
        }
    })
    .inner
}

fn ink_and_region(ui: &mut Ui, snapshot: &Snapshot, ru: bool) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(if ru { "План:" } else { "Plan:" }).color(MUTED))
            .on_hover_text(if ru {
                "Цвет следующего штриха по плану, не замер на холсте."
            } else {
                "Next planned stroke color, not a reading from the canvas."
            });
        if let Some(color) = snapshot.color {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
            ui.painter().rect_filled(rect, 3_u8, color);
            ui.monospace(format!(
                "#{:02X}{:02X}{:02X}",
                color.r(),
                color.g(),
                color.b()
            ));
        } else {
            ui.label("-");
        }
        ui.separator();
        ui.label(RichText::new(if ru { "Окно:" } else { "Window:" }).color(MUTED));
        let region = snapshot.region.as_deref().unwrap_or("-");
        ui.add(egui::Label::new(region).truncate())
            .on_hover_text(region);
    });
}

fn clock(duration: Duration) -> String {
    let seconds = duration.as_secs();
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if h == 0 {
        format!("{m:02}:{s:02}")
    } else {
        format!("{h}:{m:02}:{s:02}")
    }
}
