#[cfg(windows)]
mod desktop_paint;
mod panels;
mod session;

use std::{
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

use eframe::egui::{self, RichText, Ui};
use image::RgbaImage;
use wipeink_core::{
    art, body,
    project::{self, Asset, Layer, Project},
};

use crate::{
    monitor::Monitor,
    render::{Rendered, Worker},
    state::LocalState,
    vision_panel::VisionPanel,
    widgets::{self, ACCENT, MUTED, SUCCESS, SURFACE},
};
use session::Session;

const EXAMPLES: [(&str, &str, &[u8]); 3] = [
    (
        "Last Light",
        "A warm, bold mountain crest.",
        include_bytes!("../../../examples/last-light.svg"),
    ),
    (
        "Tide Mark",
        "Fine linework with a single rust accent.",
        include_bytes!("../../../examples/tide-mark.svg"),
    ),
    (
        "Wayfinder",
        "A geometric compass with high contrast.",
        include_bytes!("../../../examples/wayfinder.svg"),
    ),
];
const MAX_UNDO: usize = 14;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Home,
    Designer,
    Body,
    Vision,
    Planner,
    Library,
    History,
    Settings,
    Diagnostics,
    Help,
}

const NAV: [(Page, &str, &str); 10] = [
    (Page::Home, "00", "Home"),
    (Page::Designer, "01", "Tattoo Designer"),
    (Page::Body, "02", "Body Studio"),
    (Page::Vision, "03", "Smart Vision"),
    (Page::Planner, "04", "Paint Planner"),
    (Page::Library, "05", "Preset Library"),
    (Page::History, "06", "Session History"),
    (Page::Settings, "07", "Settings"),
    (Page::Diagnostics, "08", "Diagnostics"),
    (Page::Help, "09", "Help & shortcuts"),
];

#[derive(Default)]
struct Textures {
    original: Option<egui::TextureHandle>,
    original_asset: Option<Arc<RgbaImage>>,
    processed: Option<egui::TextureHandle>,
    body: Option<egui::TextureHandle>,
    surface: Option<(body::View, egui::TextureHandle)>,
    target: Option<egui::TextureHandle>,
    simulated: Option<egui::TextureHandle>,
}

#[derive(Clone)]
enum Replace {
    New,
    Open(PathBuf),
    Pack(PathBuf),
    Recover(PathBuf),
    Quit,
}

struct Import {
    name: String,
    result: mpsc::Receiver<Result<RgbaImage, String>>,
}

pub(crate) struct Studio {
    project: Project,
    path: Option<PathBuf>,
    local: LocalState,
    page: Page,
    selected: usize,
    undo: Vec<Project>,
    redo: Vec<Project>,
    drag_checkpoint: Option<Project>,
    mask_size: f32,
    mask_enabled: bool,
    mask_erase: bool,
    last_mask: Option<[f32; 2]>,
    generation: u64,
    worker: Worker,
    rendered: Option<Rendered>,
    textures: Textures,
    rendering: bool,
    body_target: bool,
    dirty: bool,
    next_autosave: Option<Instant>,
    status: String,
    error: bool,
    replace: Option<Replace>,
    allow_close: bool,
    dialog: rfd::FileDialog,
    import: Option<Import>,
    vision: VisionPanel,
    monitor: Monitor,
    session: Session,
    #[cfg(windows)]
    desktop_paint: desktop_paint::DesktopPaint,
    guide: Option<usize>,
    frame_ms: u64,
    frame_hz: u32,
}

impl Studio {
    pub(crate) fn new(ctx: egui::Context, path: Option<PathBuf>) -> Self {
        let local = LocalState::new();
        ctx.set_zoom_factor(local.prefs.ui_scale);
        let mut app = Self {
            project: Project::default(),
            path: None,
            local,
            page: Page::Home,
            selected: 0,
            undo: Vec::new(),
            redo: Vec::new(),
            drag_checkpoint: None,
            mask_size: 0.045,
            mask_enabled: false,
            mask_erase: true,
            last_mask: None,
            generation: 0,
            worker: Worker::new(ctx),
            rendered: None,
            textures: Textures::default(),
            rendering: false,
            body_target: false,
            dirty: false,
            next_autosave: None,
            status: "Ready · No game connection".into(),
            error: false,
            replace: None,
            allow_close: false,
            dialog: rfd::FileDialog::new(),
            import: None,
            vision: VisionPanel::default(),
            monitor: Monitor::default(),
            session: Session::default(),
            #[cfg(windows)]
            desktop_paint: desktop_paint::DesktopPaint::default(),
            guide: None,
            frame_ms: 0,
            frame_hz: 60,
        };
        if let Some(path) = path {
            app.open_path(path);
        } else {
            app.request_render();
        }
        app
    }

    fn tell(&mut self, message: impl Into<String>) {
        self.status = message.into();
        self.error = false;
    }

    fn fail(&mut self, message: impl Into<String>) {
        self.status = message.into();
        self.error = true;
    }

    fn request_render(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.worker.submit(
            self.generation,
            &self.project,
            self.selected,
            self.body_target,
        );
        self.rendering = true;
        self.guide = None;
    }

    fn apply_render(&mut self, ctx: &egui::Context, output: Rendered) {
        if let Some((_, asset, image)) = &output.selected {
            let original = &self.project.assets[*asset].image;
            if !self
                .textures
                .original_asset
                .as_ref()
                .is_some_and(|cached| Arc::ptr_eq(cached, original))
            {
                let size = original.width().max(original.height());
                let thumbnail =
                    (size > 900).then(|| image::imageops::thumbnail(original.as_ref(), 900, 900));
                self.textures.original = Some(widgets::upload(
                    ctx,
                    "original",
                    thumbnail.as_ref().unwrap_or(original),
                ));
                self.textures.original_asset = Some(Arc::clone(original));
            }
            self.textures.processed = Some(widgets::upload(ctx, "processed", image));
        } else {
            self.textures.original = None;
            self.textures.original_asset = None;
            self.textures.processed = None;
        }
        let mut mannequin = body::canvas(self.project.view);
        if self
            .textures
            .surface
            .as_ref()
            .is_none_or(|(view, _)| *view != self.project.view)
        {
            self.textures.surface = Some((
                self.project.view,
                widgets::upload(ctx, "standalone surface", &mannequin),
            ));
        }
        image::imageops::overlay(&mut mannequin, &output.body_ink, 0, 0);
        self.textures.body = Some(widgets::upload(ctx, "body studio", &mannequin));
        self.textures.target = (output.target.width() > 0)
            .then(|| widgets::upload(ctx, "palette target", &output.target));
        self.textures.simulated = output
            .plan
            .as_ref()
            .ok()
            .map(|plan| widgets::upload(ctx, "simulated strokes", plan.preview()));
        self.rendered = Some(output);
        self.rendering = false;
    }

    fn push_undo(&mut self, previous: Project) {
        if self.undo.len() >= MAX_UNDO {
            self.undo.remove(0);
        }
        self.undo.push(previous);
        self.redo.clear();
    }

    fn checkpoint(&mut self) {
        self.push_undo(self.project.clone());
    }

    fn changed(&mut self) {
        self.dirty = true;
        self.next_autosave = Some(Instant::now() + Duration::from_secs(8));
        self.request_render();
    }

    fn undo(&mut self) {
        if let Some(project) = self.undo.pop() {
            self.redo
                .push(std::mem::replace(&mut self.project, project));
            self.selected = self
                .selected
                .min(self.project.layers.len().saturating_sub(1));
            self.changed();
            self.tell("Undone");
        }
    }

    fn redo(&mut self) {
        if let Some(project) = self.redo.pop() {
            self.undo
                .push(std::mem::replace(&mut self.project, project));
            self.selected = self
                .selected
                .min(self.project.layers.len().saturating_sub(1));
            self.changed();
            self.tell("Redone");
        }
    }

    fn import_file(&mut self, ctx: &egui::Context, path: PathBuf) {
        if self.import.is_some() {
            self.fail("One image is already importing. Wait for it to finish first.");
            return;
        }
        let name = path
            .file_stem()
            .and_then(|value| value.to_str())
            .unwrap_or("Imported artwork")
            .to_owned();
        let (tx, rx) = mpsc::sync_channel(1);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(art::load(&path).map_err(|error| error.to_string()));
            ctx.request_repaint();
        });
        self.import = Some(Import { name, result: rx });
        self.tell("Importing local artwork…");
    }

    fn choose_art(&mut self, ctx: &egui::Context) {
        if let Some(path) = self
            .dialog
            .clone()
            .set_title("WipeInk — Import artwork")
            .add_filter("Artwork", &["png", "jpg", "jpeg", "webp", "bmp", "svg"])
            .pick_file()
        {
            self.import_file(ctx, path);
        }
    }

    fn import_paste(&mut self) {
        let image = arboard::Clipboard::new().and_then(|mut clipboard| clipboard.get_image());
        match image {
            Ok(raw)
                if raw.width > 0
                    && raw.height > 0
                    && raw.width <= 8192
                    && raw.height <= 8192
                    && raw.width * raw.height <= 24_000_000 =>
            {
                match RgbaImage::from_raw(
                    raw.width as u32,
                    raw.height as u32,
                    raw.bytes.into_owned(),
                ) {
                    Some(image) => {
                        self.add_art("Clipboard artwork".into(), image, art::Style::FullColor)
                    }
                    None => self.fail("Clipboard image contains invalid pixel data."),
                }
            }
            Ok(_) => self.fail("Clipboard image exceeds 8,192 px per side or 24 million pixels."),
            Err(error) => self.fail(format!("Copy an image, then try Clipboard again. {error}")),
        }
    }

    fn can_add_pixels(&self, pixels: u64) -> bool {
        let total: u64 = self
            .project
            .assets
            .iter()
            .map(|asset| u64::from(asset.image.width()) * u64::from(asset.image.height()))
            .sum();
        self.project.assets.len() < project::MAX_ASSETS
            && total + pixels <= project::MAX_TOTAL_PIXELS
    }

    fn add_art(&mut self, name: String, image: RgbaImage, style: art::Style) {
        if self.project.layers.len() >= project::MAX_LAYERS
            || !self.can_add_pixels(u64::from(image.width()) * u64::from(image.height()))
        {
            self.fail(
                "Project image budget reached. Remove unused layers or import into a new project.",
            );
            return;
        }
        self.checkpoint();
        let asset = self.project.assets.len();
        if asset == 0 {
            self.project.title.clone_from(&name);
        }
        self.project.assets.push(Asset {
            name,
            image: Arc::new(image),
        });
        let facing = self.project.view;
        let mut placement = body::Placement::default();
        if !placement.region.visible_in(facing) {
            placement.region = body::Region::ALL
                .into_iter()
                .find(|region| region.visible_in(facing))
                .unwrap_or_default();
        }
        self.project.layers.push(Layer {
            asset,
            settings: art::Adjustments {
                style,
                ..Default::default()
            },
            placement,
        });
        self.selected = self.project.layers.len() - 1;
        self.page = Page::Designer;
        self.changed();
        self.tell("Artwork imported · Adjust it in Designer or place it in Body Studio.");
    }

    fn select_layer(&mut self, layer: usize) {
        if layer != self.selected && layer < self.project.layers.len() {
            self.selected = layer;
            self.request_render();
        }
    }

    fn remove_layer(&mut self) {
        if self.selected >= self.project.layers.len() {
            return;
        }
        self.checkpoint();
        let layer = self.project.layers.remove(self.selected);
        if !self
            .project
            .layers
            .iter()
            .any(|entry| entry.asset == layer.asset)
        {
            self.project.assets.remove(layer.asset);
            for entry in &mut self.project.layers {
                if entry.asset > layer.asset {
                    entry.asset -= 1;
                }
            }
        }
        self.selected = self
            .selected
            .min(self.project.layers.len().saturating_sub(1));
        self.changed();
        self.tell("Layer removed · Undo restores it.");
    }

    fn duplicate_layer(&mut self) {
        if self.project.layers.len() >= 256 {
            self.fail("Project layer budget reached (256 layers).");
        } else if let Some(layer) = self.project.layers.get(self.selected).cloned() {
            self.checkpoint();
            self.selected += 1;
            self.project.layers.insert(self.selected, layer);
            self.changed();
        }
    }

    fn ask_replace(&mut self, action: Replace, ctx: &egui::Context) {
        #[cfg(windows)]
        self.desktop_paint.pause();
        if self.dirty {
            self.replace = Some(action);
        } else {
            self.perform(action, ctx);
        }
    }

    fn perform(&mut self, action: Replace, ctx: &egui::Context) {
        match action {
            Replace::New => self.install(Project::default(), None, Page::Home),
            Replace::Open(path) => self.open_path(path),
            Replace::Pack(path) => match project::pack_load(&path) {
                Ok(project) => {
                    self.install(project, None, Page::Body);
                    self.changed();
                    self.tell(
                        "Pack opened as a new project. Save a local copy to keep your changes.",
                    );
                }
                Err(error) => self.fail(format!("Cannot open tattoo pack: {error}")),
            },
            Replace::Recover(path) => match project::load(&path) {
                Ok(project) => {
                    self.install(project, None, Page::Body);
                    self.changed();
                    self.tell("Recovered local draft. Use Save As to give it a permanent home.");
                }
                Err(error) => self.fail(format!("Cannot recover draft: {error}")),
            },
            Replace::Quit => {
                self.allow_close = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    fn install(&mut self, project: Project, path: Option<PathBuf>, page: Page) {
        self.stop_session();
        self.session = Session::default();
        #[cfg(windows)]
        self.desktop_paint.reset();
        self.project = project;
        self.path = path;
        self.selected = 0;
        self.undo.clear();
        self.redo.clear();
        self.drag_checkpoint = None;
        self.textures = Textures::default();
        self.rendered = None;
        self.import = None;
        self.dirty = false;
        self.next_autosave = None;
        self.body_target = page == Page::Body;
        self.page = page;
        self.request_render();
    }

    fn open_path(&mut self, path: PathBuf) {
        if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("wipeinkpack"))
        {
            match project::pack_load(&path) {
                Ok(project) => {
                    self.install(project, None, Page::Body);
                    self.changed();
                    self.tell("Tattoo pack opened · Save As creates your own project.");
                }
                Err(error) => self.fail(format!("Cannot open tattoo pack: {error}")),
            }
            return;
        }
        match project::load(&path) {
            Ok(project) => {
                self.install(project, Some(path.clone()), Page::Designer);
                self.tell("Project opened");
                self.remember(&path);
            }
            Err(error) => self.fail(format!("Cannot open project: {error}")),
        }
    }

    fn choose_open(&mut self, ctx: &egui::Context) {
        if let Some(path) = self
            .dialog
            .clone()
            .set_title("WipeInk — Open project")
            .add_filter("WipeInk files", &["wipeink", "wipeinkpack"])
            .pick_file()
        {
            self.ask_replace(Replace::Open(path), ctx);
        }
    }

    fn remember(&mut self, path: &Path) {
        if let Err(error) = self.local.remember(path) {
            self.fail(format!(
                "Project is available, but recent files could not be updated: {error}"
            ));
        }
    }

    fn save(&mut self, save_as: bool) -> bool {
        let path = if save_as || self.path.is_none() {
            let dialog = self
                .dialog
                .clone()
                .set_title("WipeInk — Save project")
                .add_filter("WipeInk project", &["wipeink"])
                .set_file_name("Untitled.wipeink");
            let dialog = if let Some(dir) = self.path.as_deref().and_then(Path::parent) {
                dialog.set_directory(dir)
            } else {
                dialog
            };
            dialog.save_file().map(|path| extension(path, "wipeink"))
        } else {
            self.path.clone()
        };
        let Some(path) = path else { return false };
        match project::save(&path, &self.project) {
            Ok(()) => {
                self.path = Some(path.clone());
                self.dirty = false;
                self.next_autosave = None;
                self.local.clear_recovery();
                self.tell("Project saved · Original assets and edits are embedded.");
                self.remember(&path);
                true
            }
            Err(error) => {
                self.fail(format!("Project not saved: {error}"));
                false
            }
        }
    }

    fn export_png(&mut self) {
        if self.rendering {
            self.fail("Wait until the current preview finishes updating.");
            return;
        }
        let Some(output) = &self.rendered else { return };
        let Some(image) = (match self.page {
            Page::Body => Some(&output.body_ink),
            Page::Planner => output.plan.as_ref().ok().map(|plan| plan.preview()),
            _ => output.selected.as_ref().map(|(_, _, image)| image),
        }) else {
            self.fail("There is no current preview to export.");
            return;
        };
        let Some(path) = self
            .dialog
            .clone()
            .set_title("WipeInk — Export PNG")
            .add_filter("PNG image", &["png"])
            .set_file_name("Tattoo.png")
            .save_file()
        else {
            return;
        };
        match image.save_with_format(extension(path, "png"), image::ImageFormat::Png) {
            Ok(()) => self.tell("Exported transparent PNG"),
            Err(error) => self.fail(format!("PNG not exported: {error}")),
        }
    }

    fn prefs_write(&mut self) {
        if let Err(error) = self.local.persist() {
            self.fail(format!("Settings were not saved: {error}"));
        }
    }

    fn background(&mut self, ctx: &egui::Context) {
        if let Some(import) = &self.import {
            match import.result.try_recv() {
                Ok(result) => {
                    let import = self.import.take().unwrap();
                    match result {
                        Ok(image) => self.add_art(import.name, image, art::Style::FullColor),
                        Err(error) => self.fail(format!("Cannot import artwork: {error}")),
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.import = None;
                    self.fail("Image import stopped unexpectedly.");
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(output) = self.worker.take_latest(self.generation) {
            self.apply_render(ctx, output);
        }
        if self.local.prefs.autosave
            && self.dirty
            && let Some(due) = self.next_autosave
        {
            if Instant::now() >= due {
                self.next_autosave = None;
                if let Some(path) = self.local.recovery()
                    && let Err(error) = project::save(&path, &self.project)
                {
                    self.fail(format!("Recovery draft not saved: {error}"));
                }
            } else {
                ctx.request_repaint_after(due.saturating_duration_since(Instant::now()));
            }
        }
        self.tick_session(ctx);
        #[cfg(windows)]
        self.tick_desktop_paint(ctx);
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        use egui::{Key, Modifiers};
        let key = |m, k| ctx.input_mut(|input| input.consume_key(m, k));
        if self.replace.is_some() {
            if key(Modifiers::NONE, Key::Escape) {
                self.replace = None;
            }
            return;
        }
        if key(Modifiers::CTRL | Modifiers::SHIFT, Key::S) {
            self.save(true);
        } else if key(Modifiers::CTRL, Key::S) {
            self.save(false);
        }
        if key(Modifiers::CTRL, Key::O) {
            self.choose_open(ctx);
        }
        if key(Modifiers::CTRL, Key::I) {
            self.choose_art(ctx);
        }
        if !ctx.egui_wants_keyboard_input() {
            if key(Modifiers::CTRL, Key::Z) {
                self.undo();
            }
            if key(Modifiers::CTRL, Key::Y) {
                self.redo();
            }
        }
        if key(Modifiers::NONE, Key::Escape) {
            #[cfg(windows)]
            self.stop_desktop_paint();
            self.stop_session();
        }
    }

    fn shell(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        egui::Panel::top("toolbar")
            .frame(egui::Frame::new().fill(SURFACE).inner_margin(10))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if widgets::action(ui, "Import artwork")
                        .on_hover_text("Ctrl+I · Local raster or vector image")
                        .clicked()
                    {
                        self.choose_art(&ctx);
                    }
                    if ui
                        .button("Clipboard")
                        .on_hover_text("Read image data from the clipboard")
                        .clicked()
                    {
                        self.import_paste();
                    }
                    ui.separator();
                    if ui
                        .button("Open")
                        .on_hover_text("Ctrl+O · Open a project or pack")
                        .clicked()
                    {
                        self.choose_open(&ctx);
                    }
                    if ui
                        .button("Save")
                        .on_hover_text("Ctrl+S · Save editable project")
                        .clicked()
                    {
                        self.save(false);
                    }
                    if ui.button("Save As").on_hover_text("Ctrl+Shift+S").clicked() {
                        self.save(true);
                    }
                    if ui
                        .button("Export PNG")
                        .on_hover_text("Export this workspace's current transparent preview")
                        .clicked()
                    {
                        self.export_png();
                    }
                    ui.separator();
                    if ui
                        .add_enabled(!self.undo.is_empty(), egui::Button::new("Undo"))
                        .clicked()
                    {
                        self.undo();
                    }
                    if ui
                        .add_enabled(!self.redo.is_empty(), egui::Button::new("Redo"))
                        .clicked()
                    {
                        self.redo();
                    }
                });
            });
        egui::Panel::bottom("status")
            .frame(egui::Frame::new().fill(SURFACE).inner_margin(8))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (dot, _) =
                        ui.allocate_exact_size(egui::vec2(8.0, 12.0), egui::Sense::hover());
                    ui.painter().circle_filled(
                        dot.center(),
                        3.2,
                        if self.error { ACCENT } else { SUCCESS },
                    );
                    ui.label(RichText::new(&self.status).color(if self.error {
                        ACCENT
                    } else {
                        MUTED
                    }));
                    if self.dirty {
                        ui.label(RichText::new("UNSAVED").color(ACCENT).size(11.0));
                    }
                    if self.rendering {
                        ui.spinner();
                    }
                });
            });
        egui::Panel::left("navigation")
            .exact_size(179.0)
            .frame(egui::Frame::new().fill(SURFACE).inner_margin(13))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    widgets::logo(ui, 0.85);
                    ui.label(RichText::new("WipeInk").size(23.0).strong());
                });
                widgets::eyebrow(ui, "TATTOO STUDIO");
                ui.add_space(16.0);
                for (page, index, text) in NAV {
                    let label = format!("{index}   {text}");
                    let button = egui::Button::selectable(self.page == page, label)
                        .min_size(egui::vec2(ui.available_width(), 37.0));
                    if ui.add(button).clicked() {
                        self.page = page;
                    }
                }
                ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                    ui.label(RichText::new("STANDALONE ONLY").color(MUTED).size(11.0));
                });
            });
        egui::CentralPanel::default().frame(egui::Frame::new().fill(widgets::BASE).inner_margin(23)).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                if !self.project.layers.is_empty() {
                    ui.label(RichText::new(self.project.title.as_str()).size(12.0).color(MUTED));
                }
                match self.page {
                    Page::Home => self.home(ui),
                    Page::Designer => self.designer(ui),
                    Page::Body => self.body(ui),
                    Page::Vision => {
                        widgets::heading(ui, "03 / CALIBRATE", "Smart Vision", "Review a local screenshot, then correct and apply only the swatches you trust.");
                        if let Some(palette) = self.vision.show(ui, self.dialog.clone()) {
                            self.checkpoint();
                            self.project.palette = palette;
                            self.changed();
                            self.tell("Screenshot palette applied to the project");
                        }
                    }
                    Page::Planner => self.planner(ui),
                    Page::Library => self.library(ui),
                    Page::History => self.history(ui),
                    Page::Settings => self.settings(ui),
                    Page::Diagnostics => self.diagnostics(ui),
                    Page::Help => self.help(ui),
                }
            });
        });
    }

    fn replacement_prompt(&mut self, ctx: &egui::Context) {
        if let Some(action) = self.replace.clone() {
            egui::Modal::new(egui::Id::unique("unsaved-project")).show(ctx, |ui| {
                ui.heading("Keep your project changes?");
                ui.label("Save before continuing, or discard the current unsaved changes.");
                ui.horizontal(|ui| {
                    if widgets::action(ui, "Save and continue").clicked() && self.save(false) {
                        self.replace = None;
                        self.perform(action.clone(), ctx);
                    }
                    if ui.button("Discard changes").clicked() {
                        self.local.clear_recovery();
                        self.replace = None;
                        self.perform(action, ctx);
                    }
                    if ui.button("Cancel").clicked() {
                        self.replace = None;
                    }
                });
            });
        }
    }
}

impl eframe::App for Studio {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.background(ctx);
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if ctx.input(|input| input.viewport().close_requested()) && !self.allow_close && self.dirty
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.replace = Some(Replace::Quit);
        }
        self.dialog = rfd::FileDialog::new().set_parent(frame);
        self.shortcuts(&ctx);
        let dropped = ctx.input(|input| {
            input
                .raw
                .dropped_files
                .first()
                .map(|file| file.path().to_path_buf())
        });
        if self.replace.is_none()
            && let Some(path) = dropped
        {
            if path.extension().is_some_and(|ext| {
                ext.eq_ignore_ascii_case("wipeink") || ext.eq_ignore_ascii_case("wipeinkpack")
            }) {
                self.ask_replace(Replace::Open(path), &ctx);
            } else {
                self.import_file(&ctx, path);
            }
        }
        self.shell(ui);
        self.monitor_ui(&ctx);
        self.replacement_prompt(&ctx);
    }
}

fn extension(path: PathBuf, ext: &str) -> PathBuf {
    if path.extension().is_none() {
        path.with_extension(ext)
    } else {
        path
    }
}
