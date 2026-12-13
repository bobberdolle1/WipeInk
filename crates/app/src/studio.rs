mod controls;
#[cfg(windows)]
mod external_job;
#[cfg(windows)]
mod external_paint;
mod i18n;
mod library;
mod panels;
mod session;
mod shell;
#[cfg(windows)]
use library::EXAMPLES;

use std::{
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

use eframe::egui::{self, Ui};
use image::RgbaImage;
use wipeink_core::{
    art, body,
    creative::{TextAlign, TextRenderSpec},
    project::{self, Asset, Layer, Project, Source},
};

use self::i18n::{Lang, StudioPrefs, tr};
use crate::{
    monitor::Monitor,
    render::{Rendered, Worker},
    state::LocalState,
    widgets,
};

const MAX_UNDO: usize = 14;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(super) enum Page {
    #[default]
    Home,
    Designer,
    Library,
    Paint,
    Projects,
    Settings,
    Help,
}

#[derive(Default)]
struct Textures {
    original: Option<egui::TextureHandle>,
    original_asset: Option<Arc<RgbaImage>>,
    processed: Option<egui::TextureHandle>,
    layout: Option<egui::TextureHandle>,
}

enum Replace {
    New,
    Open(PathBuf),
    Recover(Box<Project>),
    Quit,
}

struct Import {
    name: String,
    result: mpsc::Receiver<Result<RgbaImage, String>>,
}

pub(crate) struct Studio {
    pub(super) project: Project,
    path: Option<PathBuf>,
    pub(super) local: LocalState,
    pub(super) prefs: StudioPrefs,
    pub(super) page: Page,
    undo: Vec<Project>,
    redo: Vec<Project>,
    pub(super) drag_checkpoint: Option<Project>,
    mask_size: f32,
    mask_enabled: bool,
    mask_erase: bool,
    last_mask: Option<[f32; 2]>,
    pub(super) generation: u64,
    worker: Worker,
    pub(super) rendered: Option<Rendered>,
    textures: Textures,
    pub(super) rendering: bool,
    pub(super) text_spec: TextRenderSpec,
    dirty: bool,
    next_autosave: Option<Instant>,
    draft: Option<PathBuf>,
    shell: shell::Shell,
    controls: controls::Controls,
    library: library::Library,
    editor: panels::Editor,
    replace: Option<Replace>,
    allow_close: bool,
    pub(super) dialog: rfd::FileDialog,
    import: Option<Import>,
    pub(super) monitor: Monitor,
    #[cfg(windows)]
    external_paint: external_paint::ExternalPaint,
}

impl Studio {
    pub(crate) fn new(ctx: egui::Context, path: Option<PathBuf>) -> Self {
        let local = LocalState::new();
        let prefs = StudioPrefs::load();
        let path = path.or_else(|| local.startup_project());
        let draft = local.recovery().filter(|path| path.is_file());
        ctx.set_zoom_factor(local.prefs.ui_scale);
        let mut monitor = Monitor::default();
        monitor.ru = prefs.lang.is_ru();
        #[cfg(windows)]
        let mut external_paint = external_paint::ExternalPaint::load();
        #[cfg(windows)]
        external_paint.scan_windows(&ctx, None);

        let mut app = Self {
            project: Project {
                source: prefs.source,
                ..Project::default()
            },
            path: None,
            local,
            prefs,
            page: Page::Home,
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
            text_spec: TextRenderSpec {
                text: "[CLAN] RUST".to_owned(),
                font_family: "Impact".to_owned(),
                font_size_px: 96.0,
                fill_rgba: [255, 255, 255, 255],
                outline_rgba: [15, 15, 15, 255],
                outline_width: 5.0,
                shadow: true,
                bold: true,
                align: TextAlign::Center,
                padding_px: 12,
            },
            dirty: false,
            next_autosave: None,
            draft,
            shell: shell::Shell::default(),
            controls: controls::Controls::default(),
            library: library::Library::default(),
            editor: panels::Editor::default(),
            replace: None,
            allow_close: false,
            dialog: rfd::FileDialog::new(),
            import: None,
            monitor,
            #[cfg(windows)]
            external_paint,
        };
        if let Some(path) = path {
            app.open_path(path);
        }
        app
    }

    pub(super) fn tell(&mut self, message: impl Into<String>) {
        self.shell.notify(message.into(), false);
    }

    pub(super) fn fail(&mut self, message: impl Into<String>) {
        self.shell.notify(message.into(), true);
        crate::state::log_error("studio");
    }

    pub(super) fn request_render(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.rendered = None;
        self.worker.submit(self.generation, &self.project);
        self.rendering = true;
    }

    fn apply_render(&mut self, ctx: &egui::Context, output: Rendered) {
        if let Some((asset, image)) = &output.selected {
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
        self.textures.layout = match (self.project.source, output.high_res.as_deref()) {
            (Source::Flat, Some(image)) => Some(widgets::upload(ctx, "flat layout", image)),
            (Source::Mannequin, Some(ink)) => {
                let mut mannequin = body::canvas(self.project.view);
                image::imageops::overlay(&mut mannequin, ink, 0, 0);
                Some(widgets::upload(ctx, "body studio", &mannequin))
            }
            _ => None,
        };
        self.rendered = Some(output);
        self.rendering = false;
    }

    pub(super) fn push_undo(&mut self, previous: Project) {
        if self.undo.len() >= MAX_UNDO {
            self.undo.remove(0);
        }
        self.undo.push(previous);
        self.redo.clear();
    }

    pub(super) fn checkpoint(&mut self) {
        self.push_undo(self.project.clone());
    }

    fn mark_dirty(&mut self) {
        self.dirty = true;
        self.next_autosave = Some(Instant::now() + Duration::from_secs(8));
    }

    pub(super) fn changed(&mut self) {
        self.mark_dirty();
        self.request_render();
    }

    fn undo(&mut self) {
        if let Some(project) = self.undo.pop() {
            self.redo
                .push(std::mem::replace(&mut self.project, project));
            self.changed();
            self.tell(tr(self.prefs.lang, "Отменено", "Undone"));
        }
    }

    fn redo(&mut self) {
        if let Some(project) = self.redo.pop() {
            self.undo
                .push(std::mem::replace(&mut self.project, project));
            self.changed();
            self.tell(tr(self.prefs.lang, "Повторено", "Redone"));
        }
    }

    fn import_file(&mut self, ctx: &egui::Context, path: PathBuf) {
        if self.import.is_some() {
            self.fail(tr(
                self.prefs.lang,
                "Идёт импорт другого изображения…",
                "Another image is currently importing.",
            ));
            return;
        }
        let fallback_name = tr(self.prefs.lang, "Эскиз", "Sketch");
        let name = path
            .file_stem()
            .and_then(|value| value.to_str())
            .unwrap_or(fallback_name)
            .to_owned();
        let (tx, rx) = mpsc::sync_channel(1);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(art::load(&path).map_err(|error| error.to_string()));
            ctx.request_repaint();
        });
        self.import = Some(Import { name, result: rx });
        self.tell(tr(
            self.prefs.lang,
            "Загрузка эскиза…",
            "Importing artwork…",
        ));
    }

    fn choose_art(&mut self, ctx: &egui::Context) {
        if let Some(path) = self
            .dialog
            .clone()
            .set_title(tr(
                self.prefs.lang,
                "WipeInk - Выбрать картинку",
                "WipeInk - Import artwork",
            ))
            .add_filter(
                tr(self.prefs.lang, "Изображения", "Artwork"),
                &["png", "jpg", "jpeg", "webp", "bmp", "svg"],
            )
            .pick_file()
        {
            self.import_file(ctx, path);
        }
    }

    fn import_paste(&mut self) {
        let lang = self.prefs.lang;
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
                    Some(image) => self.add_art(
                        tr(lang, "Из буфера", "Clipboard").into(),
                        image,
                        body::Mode::Fit,
                    ),
                    None => self.fail(tr(
                        lang,
                        "Некорректные данные изображения в буфере.",
                        "Clipboard image data was invalid.",
                    )),
                }
            }
            Ok(_) => self.fail(tr(
                lang,
                "Неверный размер: максимум 8192 пикселя по стороне и 24 Мп.",
                "Invalid size: maximum 8192 px per side and 24 MP.",
            )),
            Err(error) => self.fail(format!(
                "{}: {error}",
                tr(lang, "В буфере нет картинки", "Clipboard has no image")
            )),
        }
    }

    pub(super) fn set_standalone_sketch(
        &mut self,
        name: String,
        image: RgbaImage,
        style: art::Style,
    ) {
        self.checkpoint();
        let mut next = Project::default();
        next.title.clone_from(&name);
        next.palette = self.project.palette.clone();
        next.view = self.project.view;
        next.quality = self.project.quality;
        next.custom_radius = self.project.custom_radius;
        next.dither = self.project.dither;
        next.assets.push(Asset {
            name,
            image: Arc::new(image),
        });
        next.layers.push(Layer {
            asset: 0,
            settings: art::Adjustments {
                style,
                ..Default::default()
            },
            ..Layer::default()
        });
        self.project = next;
        self.textures = Textures::default();
        self.page = Page::Designer;
        self.changed();
        self.tell(tr(
            self.prefs.lang,
            "Текстовый эскиз готов: можно перейти в «Нанесение».",
            "Text sketch ready: continue to Paint.",
        ));
    }

    fn add_art(&mut self, name: String, image: RgbaImage, mode: body::Mode) {
        let total: u64 = self
            .project
            .assets
            .iter()
            .map(|asset| u64::from(asset.image.width()) * u64::from(asset.image.height()))
            .sum();
        let px = u64::from(image.width()) * u64::from(image.height());
        if self.project.layers.len() >= project::MAX_LAYERS
            || self.project.assets.len() >= project::MAX_ASSETS
            || total + px > project::MAX_TOTAL_PIXELS
        {
            self.fail(tr(
                self.prefs.lang,
                "Достигнут лимит слоёв проекта. Удалите лишние слои.",
                "Project image budget reached.",
            ));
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
        let mut placement = body::Placement {
            mode,
            ..Default::default()
        };
        if !placement.region.visible_in(facing) {
            placement.region = body::Region::ALL
                .into_iter()
                .find(|region| region.visible_in(facing))
                .unwrap_or_default();
        }
        self.project.layers.push(Layer {
            asset,
            settings: art::Adjustments {
                style: art::Style::FullColor,
                ..Default::default()
            },
            placement,
            ..Layer::default()
        });
        self.project.selected = self.project.layers.len() - 1;
        self.page = Page::Designer;
        self.changed();
        self.tell(tr(
            self.prefs.lang,
            "Эскиз загружен - можно убрать фон или сразу перейти в «Нанесение».",
            "Artwork loaded - adjust or continue to Paint.",
        ));
    }

    fn select_layer(&mut self, layer: usize) {
        if layer != self.project.selected && layer < self.project.layers.len() {
            self.project.selected = layer;
            if self.project.source == Source::Selected {
                self.mark_dirty();
            }
            self.request_render();
        }
    }

    fn remove_layer(&mut self) {
        if self
            .project
            .layers
            .get(self.project.selected)
            .is_none_or(|layer| layer.locked)
        {
            return;
        }
        self.checkpoint();
        let layer = self.project.layers.remove(self.project.selected);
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
        self.project.selected = self
            .project
            .selected
            .min(self.project.layers.len().saturating_sub(1));
        self.changed();
        self.tell(tr(self.prefs.lang, "Слой удалён", "Layer removed"));
    }

    fn duplicate_layer(&mut self) {
        let Some(layer) = self.project.layers.get(self.project.selected) else {
            return;
        };
        if self.project.layers.len() >= project::MAX_LAYERS
            || self
                .project
                .layers
                .iter()
                .map(|l| l.settings.mask.len())
                .sum::<usize>()
                + layer.settings.mask.len()
                > project::MAX_MASK_STROKES
        {
            self.fail(tr(
                self.prefs.lang,
                "Достигнут лимит слоёв или масок.",
                "Layer or mask limit reached.",
            ));
            return;
        }
        let mut layer = layer.clone();
        layer.locked = false;
        self.checkpoint();
        self.project.selected += 1;
        self.project.layers.insert(self.project.selected, layer);
        self.changed();
    }

    fn recover_button(&mut self, ui: &mut Ui) {
        let lang = self.prefs.lang;
        let Some(path) = self.draft.as_ref() else {
            return;
        };
        if widgets::action(ui, tr(lang, "Восстановить черновик", "Recover draft")).clicked()
        {
            // Save or discard in the replacement prompt can clear the recovery file.
            match project::load(path) {
                Ok(project) => self.ask_replace(Replace::Recover(Box::new(project)), ui.ctx()),
                Err(error) => self.fail(format!(
                    "{}: {error}",
                    tr(
                        lang,
                        "Не удалось восстановить черновик",
                        "Draft recovery failed"
                    )
                )),
            }
        }
    }

    fn clear_draft(&mut self) {
        self.local.clear_recovery();
        self.draft = None;
    }

    fn ask_replace(&mut self, action: Replace, ctx: &egui::Context) {
        if self.dirty {
            self.replace = Some(action);
        } else {
            self.perform(action, ctx);
        }
    }

    fn perform(&mut self, action: Replace, ctx: &egui::Context) {
        match action {
            Replace::New => self.install(
                Project {
                    source: self.prefs.source,
                    ..Project::default()
                },
                None,
                Page::Designer,
            ),
            Replace::Open(path) => self.open_path(path),
            Replace::Recover(project) => {
                self.install(*project, None, Page::Designer);
                self.mark_dirty();
                self.tell(tr(
                    self.prefs.lang,
                    "Черновик восстановлен в полном разрешении.",
                    "Draft recovered in full resolution.",
                ));
            }
            Replace::Quit => {
                self.allow_close = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    fn install(&mut self, project: Project, path: Option<PathBuf>, page: Page) {
        #[cfg(windows)]
        self.external_paint.reset();
        self.project = project;
        self.path = path;
        self.undo.clear();
        self.redo.clear();
        self.drag_checkpoint = None;
        self.editor = panels::Editor::default();
        self.mask_enabled = false;
        self.last_mask = None;
        self.textures = Textures::default();
        self.import = None;
        self.dirty = false;
        self.next_autosave = None;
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
                    self.install(project, None, Page::Designer);
                    self.mark_dirty();
                    self.tell(tr(self.prefs.lang, "Пак открыт", "Pack opened"));
                    self.record_library_use(&path);
                }
                Err(error) => self.fail(format!(
                    "{}: {error}",
                    tr(
                        self.prefs.lang,
                        "Не удалось открыть пак",
                        "Cannot open pack"
                    )
                )),
            }
            return;
        }
        match project::load(&path) {
            Ok(project) => {
                self.install(project, Some(path.clone()), Page::Designer);
                self.tell(tr(self.prefs.lang, "Проект открыт", "Project opened"));
                self.remember(&path);
            }
            Err(error) => self.fail(format!(
                "{}: {error}",
                tr(
                    self.prefs.lang,
                    "Не удалось открыть проект",
                    "Cannot open project"
                )
            )),
        }
    }

    fn choose_open(&mut self, ctx: &egui::Context) {
        if let Some(path) = self
            .dialog
            .clone()
            .set_title(tr(
                self.prefs.lang,
                "WipeInk - Открыть проект или пак",
                "WipeInk - Open project or pack",
            ))
            .add_filter(
                tr(self.prefs.lang, "Файлы WipeInk", "WipeInk files"),
                &["wipeink", "wipeinkpack"],
            )
            .pick_file()
        {
            self.ask_replace(Replace::Open(path), ctx);
        }
    }

    fn remember(&mut self, path: &Path) {
        if let Err(error) = self.local.remember(path, self.project.layers.len()) {
            self.fail(format!(
                "{}: {error}",
                tr(
                    self.prefs.lang,
                    "Ошибка списка недавних файлов",
                    "Recent files error"
                )
            ));
        }
    }

    fn save(&mut self, save_as: bool) -> bool {
        let path = if save_as || self.path.is_none() {
            let dialog = self
                .dialog
                .clone()
                .set_title(tr(
                    self.prefs.lang,
                    "WipeInk - Сохранить проект",
                    "WipeInk - Save project",
                ))
                .add_filter(
                    tr(self.prefs.lang, "Проект WipeInk", "WipeInk project"),
                    &["wipeink"],
                )
                .set_file_name("Tattoo.wipeink");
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
                self.clear_draft();
                self.tell(tr(self.prefs.lang, "Проект сохранён", "Project saved"));
                self.remember(&path);
                true
            }
            Err(error) => {
                self.fail(format!(
                    "{}: {error}",
                    tr(self.prefs.lang, "Ошибка сохранения", "Save error")
                ));
                false
            }
        }
    }

    fn export_pack(&mut self) {
        let lang = self.prefs.lang;
        if self.project.layers.is_empty() {
            self.fail(tr(
                lang,
                "Добавьте эскиз в пак.",
                "Add artwork to the pack first.",
            ));
            return;
        }
        let Some(path) = self
            .dialog
            .clone()
            .set_title(tr(lang, "WipeInk - Экспорт пака", "WipeInk - Export pack"))
            .add_filter(tr(lang, "Пакет WipeInk", "WipeInk pack"), &["wipeinkpack"])
            .set_file_name("Tattoo.wipeinkpack")
            .save_file()
        else {
            return;
        };
        let path = extension(path, "wipeinkpack");
        if !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("wipeinkpack"))
        {
            self.fail(tr(
                lang,
                "Укажите расширение .wipeinkpack.",
                "Use the .wipeinkpack extension.",
            ));
            return;
        }
        match project::pack_save(&path, &self.project) {
            Ok(()) => self.tell(tr(lang, "Пак экспортирован", "Pack exported")),
            Err(error) => self.fail(format!(
                "{}: {error}",
                tr(lang, "Ошибка экспорта пака", "Pack export error")
            )),
        }
    }

    fn export_png(&mut self) {
        if self.rendering {
            self.fail(tr(
                self.prefs.lang,
                "Дождитесь окончания обработки эскиза.",
                "Wait until rendering completes.",
            ));
            return;
        }
        let Some(image) = self.rendered.as_ref().and_then(|r| r.high_res.as_deref()) else {
            self.fail(tr(
                self.prefs.lang,
                "Нет изображения для экспорта.",
                "Nothing to export.",
            ));
            return;
        };
        let Some(path) = self
            .dialog
            .clone()
            .set_title(tr(
                self.prefs.lang,
                "WipeInk - Экспорт PNG",
                "WipeInk - Export PNG",
            ))
            .add_filter(
                tr(self.prefs.lang, "Изображение PNG", "PNG image"),
                &["png"],
            )
            .set_file_name("Tattoo.png")
            .save_file()
        else {
            return;
        };
        match image.save_with_format(extension(path, "png"), image::ImageFormat::Png) {
            Ok(()) => self.tell(tr(self.prefs.lang, "PNG экспортирован", "PNG exported")),
            Err(error) => self.fail(format!(
                "{}: {error}",
                tr(self.prefs.lang, "Ошибка экспорта PNG", "PNG export error")
            )),
        }
    }

    fn copy_result(&mut self) {
        let lang = self.prefs.lang;
        let Some(image) = self.rendered.as_ref().and_then(|r| r.high_res.as_deref()) else {
            self.fail(tr(
                lang,
                "Нет готового изображения для копирования.",
                "No rendered image to copy.",
            ));
            return;
        };
        let data = arboard::ImageData {
            width: image.width() as usize,
            height: image.height() as usize,
            bytes: std::borrow::Cow::Borrowed(image.as_raw()),
        };
        match arboard::Clipboard::new().and_then(|mut clipboard| clipboard.set_image(data)) {
            Ok(()) => self.tell(tr(lang, "Изображение скопировано", "Image copied")),
            Err(error) => self.fail(format!(
                "{}: {error}",
                tr(lang, "Ошибка буфера обмена", "Clipboard error")
            )),
        }
    }

    fn prefs_write(&mut self) {
        if let Err(error) = self.local.persist() {
            self.fail(format!(
                "{}: {error}",
                tr(self.prefs.lang, "Ошибка настроек", "Settings error")
            ));
        }
    }

    fn background(&mut self, ctx: &egui::Context) {
        self.poll_library(ctx);
        if let Some(import) = &self.import {
            match import.result.try_recv() {
                Ok(result) => {
                    let import = self.import.take().unwrap();
                    match result {
                        Ok(image) => self.add_art(import.name, image, body::Mode::Fit),
                        Err(error) => self.fail(format!(
                            "{}: {error}",
                            tr(self.prefs.lang, "Ошибка импорта", "Import error")
                        )),
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.import = None;
                    self.fail(tr(
                        self.prefs.lang,
                        "Импорт прерван.",
                        "Import interrupted.",
                    ));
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
                if let Some(path) = self.local.recovery() {
                    match project::save(&path, &self.project) {
                        Ok(()) => self.draft = Some(path),
                        Err(error) => self.fail(format!(
                            "{}: {error}",
                            tr(self.prefs.lang, "Ошибка автосохранения", "Recovery error")
                        )),
                    }
                }
            } else {
                ctx.request_repaint_after(due.saturating_duration_since(Instant::now()));
            }
        }
        #[cfg(windows)]
        {
            if self.external_paint.swatches_dirty_for_palette {
                self.external_paint.swatches_dirty_for_palette = false;
                if matches!(
                    self.project.palette.name.as_str(),
                    "Studio Ink" | "Rust 32" | "Rust 64"
                ) {
                    let mut cols = Vec::with_capacity(self.external_paint.profile.swatches.len());
                    for sw in &self.external_paint.profile.swatches {
                        if !cols.contains(&sw.color) && cols.len() < project::MAX_PALETTE_COLORS {
                            cols.push(sw.color);
                        }
                    }
                    if !cols.is_empty() {
                        self.project.palette.name = if cols.len() > 32 {
                            "Rust 64".into()
                        } else {
                            "Rust 32".into()
                        };
                        self.project.palette.colors = cols;
                        self.request_render();
                    }
                }
            }
            if let Some(entry) = self
                .external_paint
                .tick(ctx, self.generation, self.prefs.lang)
            {
                let summary = format!(
                    "{} · {} ({} {}, {:.1} s)",
                    entry.plan,
                    if entry.finished {
                        tr(self.prefs.lang, "готово", "completed")
                    } else {
                        tr(self.prefs.lang, "остановлено", "stopped")
                    },
                    entry.strokes,
                    tr(self.prefs.lang, "штрихов", "strokes"),
                    entry.elapsed_ms as f64 / 1000.0
                );
                let ok = entry.finished;
                if let Err(err) = self.local.log(entry) {
                    self.fail(format!("{summary} · {err}"));
                } else if ok {
                    self.tell(summary);
                } else {
                    self.fail(summary);
                }
            }
            if self.external_paint.hotkey_start_requested {
                self.external_paint.hotkey_start_requested = false;
                self.start_external_painting(ctx, false);
            }
        }
    }

    fn replacement_prompt(&mut self, ctx: &egui::Context) {
        let lang = self.prefs.lang;
        if self.replace.is_some() {
            egui::Modal::new(egui::Id::unique("unsaved-project")).show(ctx, |ui| {
                ui.set_max_width((ctx.content_rect().width() - 48.).min(445.));
                ui.heading(tr(lang, "Сохранить изменения?", "Keep project changes?"));
                ui.label(tr(
                    lang,
                    "Сохранить текущий проект перед продолжением?",
                    "Save before continuing, or discard unsaved changes.",
                ));
                ui.horizontal_wrapped(|ui| {
                    let save =
                        widgets::action(ui, tr(lang, "Сохранить", "Save and continue")).clicked();
                    let discard = ui.button(tr(lang, "Не сохранять", "Discard")).clicked();
                    if (discard || (save && self.save(false)))
                        && let Some(action) = self.replace.take()
                    {
                        if discard && !matches!(action, Replace::Recover(_)) {
                            self.clear_draft();
                        }
                        self.perform(action, ctx);
                    }
                    if ui.button(tr(lang, "Отмена", "Cancel")).clicked() {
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
        #[cfg(windows)]
        if ctx.input(|input| input.viewport().close_requested()) {
            self.external_paint.stop();
        }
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
        if self.replace.is_none() {
            self.whats_new(&ctx);
        }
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

pub(super) fn is_camo_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower.contains("camo") || lower.contains("камуфляж")
}

/// Detects whether an artwork image still has an opaque uniform backdrop around its outer edges.
pub(super) fn has_opaque_background(image: &RgbaImage) -> bool {
    let (w, h) = image.dimensions();
    if w < 8 || h < 8 {
        return false;
    }
    let mut border = Vec::with_capacity(((w + h) * 2) as usize);
    for x in 0..w {
        border.push(image.get_pixel(x, 0).0);
        border.push(image.get_pixel(x, h - 1).0);
    }
    for y in 1..h - 1 {
        border.push(image.get_pixel(0, y).0);
        border.push(image.get_pixel(w - 1, y).0);
    }
    let opaque_count = border.iter().filter(|px| px[3] >= 235).count();
    if opaque_count * 100 < border.len() * 82 {
        return false;
    }
    let ref_px = image.get_pixel(0, 0).0;
    let similar = border
        .iter()
        .filter(|px| {
            px[3] >= 235
                && px[0].abs_diff(ref_px[0]) <= 28
                && px[1].abs_diff(ref_px[1]) <= 28
                && px[2].abs_diff(ref_px[2]) <= 28
        })
        .count();
    similar * 100 >= border.len() * 72
}
