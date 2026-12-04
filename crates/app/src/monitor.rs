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
    fn label(self) -> &'static str {
        match self {
            Self::Idle => "Ready",
            Self::Running => "In progress",
            Self::Paused => "Paused",
            Self::Finished => "Complete",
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
    expanded: bool,
    opacity: u8,
    click_through: bool,
}

impl Default for Monitor {
    fn default() -> Self {
        Self {
            open: false,
            expanded: false,
            opacity: 100,
            click_through: false,
        }
    }
}

impl Monitor {
    pub(crate) fn settings_ui(&mut self, ui: &mut Ui) {
        ui.checkbox(&mut self.open, "Show monitor window");
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.expanded, false, "Compact");
            ui.selectable_value(&mut self.expanded, true, "Expanded");
        });
        ui.add(
            egui::Slider::new(&mut self.opacity, 65..=100)
                .suffix("%")
                .text("Panel opacity"),
        )
        .on_hover_text("Transparency depends on desktop and graphics support.");
        ui.add_enabled(
            CLICK_THROUGH,
            egui::Checkbox::new(&mut self.click_through, "Click-through"),
        )
        .on_disabled_hover_text("Click-through is not available on this platform.");
        if self.click_through {
            ui.small("Turn off click-through here to move or use the monitor.");
        } else {
            ui.small("Drag the monitor's title bar to position it.");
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
                    ui.label(RichText::new(snapshot.state.label()).color(MUTED));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let label = if self.expanded { "Compact" } else { "Expand" };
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
                    RichText::new(format!("Elapsed {}    ETA {eta}", clock(snapshot.elapsed)))
                        .monospace(),
                );
                ink_and_region(ui, snapshot);

                let guidance = if snapshot.guidance.is_empty() {
                    "No session guidance yet."
                } else {
                    snapshot.guidance.as_str()
                };
                if self.expanded {
                    ui.separator();
                    ui.label(RichText::new("GUIDANCE").small().strong().color(MUTED));
                    egui::ScrollArea::vertical()
                        .max_height(61.0)
                        .show(ui, |ui| ui.label(guidance));
                } else {
                    ui.add(egui::Label::new(guidance).truncate());
                }
                ui.add_enabled_ui(!self.click_through, |ui| controls_ui(ui, snapshot.state))
                    .inner
            })
            .inner
    }
}

fn controls_ui(ui: &mut Ui, state: RunState) -> Option<Action> {
    let (label, action) = match state {
        RunState::Running => ("Pause", Action::Pause),
        RunState::Paused => ("Resume", Action::Resume),
        RunState::Idle | RunState::Finished => return None,
    };
    ui.horizontal(|ui| {
        let clicked = ui.button(label).clicked();
        let cancel = ui.button("Cancel").clicked();
        if clicked {
            Some(action)
        } else {
            cancel.then_some(Action::Cancel)
        }
    })
    .inner
}

fn ink_and_region(ui: &mut Ui, snapshot: &Snapshot) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("Ink:").color(MUTED));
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
        ui.label(RichText::new("Region:").color(MUTED));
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
