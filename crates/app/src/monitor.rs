use std::sync::{Arc, LazyLock};
use std::time::Duration;

use eframe::egui::{self, Color32, RichText, Ui};

const EMBER: Color32 = Color32::from_rgb(238, 119, 72);
const MUTED: Color32 = Color32::from_rgb(199, 186, 181);
const TITLE: &str = "WipeInk Monitor";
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
    Running,
    Paused,
    Finished,
}

impl RunState {
    fn label(self, ru: bool) -> &'static str {
        match (self, ru) {
            (Self::Idle, true) => "Готов",
            (Self::Running, true) => "Рисует",
            (Self::Paused, true) => "Пауза",
            (Self::Finished, true) => "Готово",
            (Self::Idle, false) => "Ready",
            (Self::Running, false) => "In progress",
            (Self::Paused, false) => "Paused",
            (Self::Finished, false) => "Complete",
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
                "Показывать мини-окно монитора поверх игры"
            } else {
                "Show monitor window"
            },
        );
        ui.horizontal(|ui| {
            ui.selectable_value(
                &mut self.expanded,
                false,
                if ru {
                    "Компактный"
                } else {
                    "Compact"
                },
            );
            ui.selectable_value(
                &mut self.expanded,
                true,
                if ru {
                    "Расширенный"
                } else {
                    "Expanded"
                },
            );
        });
        ui.add(
            egui::Slider::new(&mut self.opacity, 65..=100)
                .suffix("%")
                .text(if ru {
                    "Прозрачность окна"
                } else {
                    "Panel opacity"
                }),
        )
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
            [446.0, 226.0]
        } else {
            [336.0, 158.0]
        };
        let builder = egui::ViewportBuilder::default()
            .with_title(TITLE)
            .with_icon(window_icon())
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
            .fill(Color32::from_rgba_unmultiplied(25, 25, 28, alpha))
            .inner_margin(12);
        egui::CentralPanel::no_frame()
            .frame(frame)
            .show(ui, |ui| {
                *ui.visuals_mut() = egui::Visuals::dark();
                ui.horizontal(|ui| {
                    ui.label(RichText::new("WIPEINK").strong().color(EMBER));
                    ui.label(RichText::new(snapshot.state.label(ru)).color(MUTED));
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
                            .clicked()
                        {
                            self.expanded = !self.expanded;
                            ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
                        }
                    });
                });

                ui.add(
                    egui::ProgressBar::new(snapshot.progress)
                        .fill(EMBER)
                        .show_percentage(),
                );
                let eta = snapshot.eta.map_or_else(|| "—".to_owned(), clock);
                ui.label(
                    RichText::new(if ru {
                        format!("Прошло {}    Осталось ~{eta}", clock(snapshot.elapsed))
                    } else {
                        format!("Elapsed {}    ETA {eta}", clock(snapshot.elapsed))
                    })
                    .monospace(),
                );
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
                    ui.add(egui::Label::new(guidance).truncate());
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
        RunState::Idle | RunState::Finished => return None,
    };
    ui.horizontal(|ui| {
        let clicked = ui.button(label).clicked();
        let cancel = ui.button(if ru { "Стоп" } else { "Cancel" }).clicked();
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
        ui.label(RichText::new(if ru { "Цвет:" } else { "Ink:" }).color(MUTED));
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
            ui.label("—");
        }
        ui.separator();
        ui.label(RichText::new(if ru { "Окно:" } else { "Region:" }).color(MUTED));
        ui.add(egui::Label::new(snapshot.region.as_deref().unwrap_or("—")).truncate());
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
