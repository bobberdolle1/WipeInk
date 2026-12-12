#[cfg(windows)]
mod external_job;
#[cfg(windows)]
mod external_paint;
mod i18n;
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
    creative::{TextAlign, TextRenderSpec},
    project::{self, Asset, Layer, Project, Source},
};

use self::i18n::{Lang, StudioPrefs, tr};
use crate::{
    monitor::Monitor,
    render::{Rendered, Worker},
    state::LocalState,
    widgets::{self, ACCENT, MUTED, SUCCESS, SURFACE},
};

pub(super) struct Preset {
    title: (&'static str, &'static str),
    description: (&'static str, &'static str),
    bytes: &'static [u8],
    camo_button: Option<(&'static str, &'static str)>,
}

const fn tattoo(
    title: (&'static str, &'static str),
    description: (&'static str, &'static str),
    bytes: &'static [u8],
) -> Preset {
    Preset {
        title,
        description,
        bytes,
        camo_button: None,
    }
}

const fn camo(
    title: (&'static str, &'static str),
    description: (&'static str, &'static str),
    bytes: &'static [u8],
    button: (&'static str, &'static str),
) -> Preset {
    Preset {
        title,
        description,
        bytes,
        camo_button: Some(button),
    }
}

pub(super) const EXAMPLES: &[Preset] = &[
    tattoo(
        ("Змей", "Serpent"),
        (
            "Силуэт змеи с крупными просветами.",
            "A coiled snake with bold negative space.",
        ),
        include_bytes!("../../../examples/tattoo-serpent.svg"),
    ),
    tattoo(
        ("Ворон", "Raven"),
        ("Чёрный ворон в полёте.", "A black raven in flight."),
        include_bytes!("../../../examples/tattoo-raven.svg"),
    ),
    tattoo(
        ("Олдскульный кинжал", "Traditional Dagger"),
        (
            "Крупный контур, сталь и бордовый акцент.",
            "Bold outlines, steel and a burgundy accent.",
        ),
        include_bytes!("../../../examples/tattoo-trad-dagger.svg"),
    ),
    tattoo(
        ("Затмение", "Eclipse"),
        (
            "Солнечный диск с лучами и просветом.",
            "A sun disc with cutouts and radial rays.",
        ),
        include_bytes!("../../../examples/tattoo-sunburst.svg"),
    ),
    camo(
        ("Камуфляж в стиле MultiCam", "MultiCam-style Camo"),
        (
            "Неровные песочные, оливковые и коричневые пятна.",
            "Organic tan, olive and brown patches.",
        ),
        include_bytes!("../../../examples/camo-multicam.svg"),
        ("MultiCam", "MultiCam"),
    ),
    camo(
        ("Камуфляж в стиле ЕМР", "EMR-style Camo"),
        (
            "Приглушённая зелёная цифра.",
            "Muted green digital pixel clusters.",
        ),
        include_bytes!("../../../examples/camo-emr.svg"),
        ("ЕМР", "EMR"),
    ),
    camo(
        ("Лесной камуфляж", "Forest Camo"),
        (
            "Зелёные и коричневые пятна.",
            "Green and brown woodland patches.",
        ),
        include_bytes!("../../../examples/camo-forest.svg"),
        ("Лес", "Forest"),
    ),
    camo(
        ("Зимний камуфляж", "Winter Camo"),
        (
            "Снежно-серая осколочная графика.",
            "Angular snow-grey patches.",
        ),
        include_bytes!("../../../examples/camo-snow.svg"),
        ("Зима", "Winter"),
    ),
    camo(
        ("Пустынный камуфляж", "Desert Camo"),
        ("Песочно-коричневый рисунок.", "Sand-and-brown patches."),
        include_bytes!("../../../examples/camo-desert.svg"),
        ("Пустыня", "Desert"),
    ),
    camo(
        ("Ночной камуфляж", "Urban Camo"),
        ("Тёмно-графитовый рисунок.", "Dark charcoal pattern."),
        include_bytes!("../../../examples/camo-urban.svg"),
        ("Город", "Urban"),
    ),
    tattoo(
        ("Last Light", "Last Light"),
        ("Горный хребет в тёплой палитре.", "Warm mountain crest."),
        include_bytes!("../../../examples/last-light.svg"),
    ),
    tattoo(
        ("Tide Mark", "Tide Mark"),
        (
            "Тонкие линии с цветовым акцентом.",
            "Fine linework with a rust accent.",
        ),
        include_bytes!("../../../examples/tide-mark.svg"),
    ),
    tattoo(
        ("Wayfinder", "Wayfinder"),
        (
            "Контрастный геометрический компас.",
            "High-contrast geometric compass.",
        ),
        include_bytes!("../../../examples/wayfinder.svg"),
    ),
];
const MAX_UNDO: usize = 14;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Page {
    Designer,
    Paint,
    Settings,
}

impl Page {
    const ALL: [Self; 3] = [Self::Designer, Self::Paint, Self::Settings];

    const fn label(self, lang: Lang) -> &'static str {
        match (self, lang) {
            (Self::Designer, Lang::Ru) => "🎨 Эскиз",
            (Self::Paint, Lang::Ru) => "🖌 Нанесение",
            (Self::Settings, Lang::Ru) => "⚙ Настройки",
            (Self::Designer, Lang::En) => "🎨 Sketch",
            (Self::Paint, Lang::En) => "🖌 Paint",
            (Self::Settings, Lang::En) => "⚙ Settings",
        }
    }
}

#[derive(Default)]
struct Textures {
    original: Option<egui::TextureHandle>,
    original_asset: Option<Arc<RgbaImage>>,
    processed: Option<egui::TextureHandle>,
    layout: Option<egui::TextureHandle>,
}

#[derive(Clone)]
enum Replace {
    New,
    Open(PathBuf),
    Recover(PathBuf),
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
    status: String,
    error: bool,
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
        let initial_lang = prefs.lang;
        ctx.set_zoom_factor(local.prefs.ui_scale);
        let mut monitor = Monitor::default();
        monitor.ru = prefs.lang.is_ru();
        #[cfg(windows)]
        let mut external_paint = external_paint::ExternalPaint::load();
        #[cfg(windows)]
        external_paint.scan_windows(&ctx, false);

        let mut app = Self {
            project: Project {
                source: prefs.source,
                ..Project::default()
            },
            path: None,
            local,
            prefs,
            page: Page::Designer,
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
            status: tr(initial_lang, "Готов к работе", "Ready").into(),
            error: false,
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
        } else {
            app.request_render();
        }
        app
    }

    pub(super) fn tell(&mut self, message: impl Into<String>) {
        self.status = message.into();
        self.error = false;
    }

    pub(super) fn fail(&mut self, message: impl Into<String>) {
        self.status = message.into();
        crate::state::log_error("studio");
        self.error = true;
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
            .set_title("WipeInk — Выбрать картинку")
            .add_filter("Artwork", &["png", "jpg", "jpeg", "webp", "bmp", "svg"])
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
                        art::Style::FullColor,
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
                "Картинка в буфере слишком большая (> 8192 px).",
                "Clipboard image exceeds 8192 px.",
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
            placement: body::Placement::default(),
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

    fn add_art(&mut self, name: String, image: RgbaImage, style: art::Style) {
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
        self.project.selected = self.project.layers.len() - 1;
        self.page = Page::Designer;
        self.changed();
        self.tell(tr(
            self.prefs.lang,
            "Эскиз загружен — можно убрать фон или сразу перейти в «Нанесение».",
            "Artwork loaded — adjust or continue to Paint.",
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
        if self.project.selected >= self.project.layers.len() {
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
        if self.project.layers.len() >= 256 {
            self.fail("Лимит слоёв (256).");
        } else if let Some(layer) = self.project.layers.get(self.project.selected).cloned() {
            self.checkpoint();
            self.project.selected += 1;
            self.project.layers.insert(self.project.selected, layer);
            self.changed();
        }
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
            Replace::Recover(path) => match project::load(&path) {
                Ok(project) => {
                    let page = if project.layers.is_empty() {
                        Page::Designer
                    } else {
                        Page::Paint
                    };
                    self.install(project, None, page);
                    self.mark_dirty();
                    self.tell(tr(
                        self.prefs.lang,
                        "Черновик восстановлен в полном разрешении.",
                        "Draft recovered in full resolution.",
                    ));
                }
                Err(error) => self.fail(format!("Не удалось восстановить черновик: {error}")),
            },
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
                    let page = if project.layers.is_empty() {
                        Page::Designer
                    } else {
                        Page::Paint
                    };
                    self.install(project, None, page);
                    self.mark_dirty();
                    self.tell(tr(self.prefs.lang, "Пак открыт", "Pack opened"));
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
                let page = if project.layers.is_empty() {
                    Page::Designer
                } else {
                    Page::Paint
                };
                self.install(project, Some(path.clone()), page);
                self.tell(tr(self.prefs.lang, "Проект открыт", "Project opened"));
                self.remember(&path);
            }
            Err(error) => self.fail(format!("Cannot open project: {error}")),
        }
    }

    fn choose_open(&mut self, ctx: &egui::Context) {
        if let Some(path) = self
            .dialog
            .clone()
            .set_title(tr(
                self.prefs.lang,
                "WipeInk — Открыть проект или пак",
                "WipeInk — Open project or pack",
            ))
            .add_filter("WipeInk files", &["wipeink", "wipeinkpack"])
            .pick_file()
        {
            self.ask_replace(Replace::Open(path), ctx);
        }
    }

    fn remember(&mut self, path: &Path) {
        if let Err(error) = self.local.remember(path) {
            self.fail(format!("Recent files error: {error}"));
        }
    }

    fn save(&mut self, save_as: bool) -> bool {
        let path = if save_as || self.path.is_none() {
            let dialog = self
                .dialog
                .clone()
                .set_title("WipeInk — Сохранить проект")
                .add_filter("WipeInk project", &["wipeink"])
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
                self.local.clear_recovery();
                self.tell(tr(self.prefs.lang, "Проект сохранён", "Project saved"));
                self.remember(&path);
                true
            }
            Err(error) => {
                self.fail(format!("Save error: {error}"));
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
            .set_title(tr(lang, "WipeInk — Экспорт пака", "WipeInk — Export pack"))
            .add_filter("WipeInk pack", &["wipeinkpack"])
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
            .set_title("WipeInk — Экспорт PNG")
            .add_filter("PNG image", &["png"])
            .set_file_name("Tattoo.png")
            .save_file()
        else {
            return;
        };
        match image.save_with_format(extension(path, "png"), image::ImageFormat::Png) {
            Ok(()) => self.tell(tr(self.prefs.lang, "PNG экспортирован", "PNG exported")),
            Err(error) => self.fail(format!("PNG export error: {error}")),
        }
    }

    fn prefs_write(&mut self) {
        if let Err(error) = self.local.persist() {
            self.fail(format!("Settings error: {error}"));
        }
    }

    fn background(&mut self, ctx: &egui::Context) {
        if let Some(import) = &self.import {
            match import.result.try_recv() {
                Ok(result) => {
                    let import = self.import.take().unwrap();
                    match result {
                        Ok(image) => self.add_art(import.name, image, art::Style::FullColor),
                        Err(error) => self.fail(format!("Import error: {error}")),
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.import = None;
                    self.fail("Import interrupted.");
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
                    self.fail(format!("Recovery error: {error}"));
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
            self.external_paint.stop();
        }
    }

    fn shell(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let lang = self.prefs.lang;

        // Top 3-tab navigation + quick file actions
        egui::Panel::top("toolbar")
            .frame(
                egui::Frame::new()
                    .fill(SURFACE)
                    .inner_margin(egui::Margin::symmetric(14, 9)),
            )
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    widgets::logo(ui, 0.72);
                    ui.label(RichText::new("WipeInk").size(19.0).strong());
                    ui.add_space(10.0);

                    // 3 clean primary tabs
                    for tab in Page::ALL {
                        let selected = self.page == tab;
                        let btn = egui::Button::selectable(
                            selected,
                            RichText::new(tab.label(lang)).size(14.5).strong(),
                        )
                        .min_size(egui::vec2(126.0, 32.0));
                        if ui.add(btn).clicked() {
                            self.page = tab;
                        }
                    }

                    ui.separator();
                    if ui
                        .button(tr(lang, "📂 Импорт", "📂 Import"))
                        .on_hover_text("Ctrl+I")
                        .clicked()
                    {
                        self.choose_art(&ctx);
                    }
                    if ui.button(tr(lang, "📋 Буфер", "📋 Paste")).clicked() {
                        self.import_paste();
                    }
                    if ui
                        .button(tr(lang, "💾 Сохранить", "💾 Save"))
                        .on_hover_text("Ctrl+S")
                        .clicked()
                    {
                        self.save(false);
                    }
                    if ui
                        .add_enabled(!self.undo.is_empty(), egui::Button::new("↶"))
                        .on_hover_text("Ctrl+Z")
                        .clicked()
                    {
                        self.undo();
                    }
                    if ui
                        .add_enabled(!self.redo.is_empty(), egui::Button::new("↷"))
                        .on_hover_text("Ctrl+Y")
                        .clicked()
                    {
                        self.redo();
                    }

                    if ui.small_button(lang.code()).clicked() {
                        self.prefs.lang = match lang {
                            Lang::Ru => Lang::En,
                            Lang::En => Lang::Ru,
                        };
                        self.monitor.ru = self.prefs.lang.is_ru();
                        self.prefs.save();
                    }
                    #[cfg(windows)]
                    {
                        let (label, active) = self.external_paint.topbar_status(lang);
                        let color = if active { SUCCESS } else { MUTED };
                        let (dot, response) =
                            ui.allocate_exact_size(egui::vec2(8.0, 12.0), egui::Sense::hover());
                        ui.painter().circle_filled(dot.center(), 3.5, color);
                        if ui.available_width() >= 120.0 {
                            ui.add(
                                egui::Label::new(RichText::new(label).size(12.5).color(color))
                                    .truncate(),
                            );
                        } else {
                            response.on_hover_text(label);
                        }
                    }
                });
            });

        egui::Panel::bottom("status")
            .frame(egui::Frame::new().fill(SURFACE).inner_margin(7))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (dot, _) =
                        ui.allocate_exact_size(egui::vec2(8.0, 12.0), egui::Sense::hover());
                    ui.painter().circle_filled(
                        dot.center(),
                        3.2,
                        if self.error { ACCENT } else { SUCCESS },
                    );
                    ui.label(RichText::new(&self.status).size(12.5).color(if self.error {
                        ACCENT
                    } else {
                        MUTED
                    }));
                    if self.dirty {
                        ui.label(
                            RichText::new(tr(lang, "НЕ СОХРАНЕНО", "UNSAVED"))
                                .color(ACCENT)
                                .size(11.0),
                        );
                    }
                    if self.rendering {
                        ui.spinner();
                    }
                });
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(widgets::BASE).inner_margin(16))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| match self.page {
                        Page::Designer => self.designer(ui),
                        Page::Paint => {
                            #[cfg(windows)]
                            self.paint_workspace(ui);
                            #[cfg(not(windows))]
                            ui.label("External desktop painting is available on Windows.");
                        }
                        Page::Settings => self.settings_tab(ui),
                    });
            });
    }

    fn replacement_prompt(&mut self, ctx: &egui::Context) {
        let lang = self.prefs.lang;
        if let Some(action) = self.replace.clone() {
            egui::Modal::new(egui::Id::unique("unsaved-project")).show(ctx, |ui| {
                ui.heading(tr(lang, "Сохранить изменения?", "Keep project changes?"));
                ui.label(tr(
                    lang,
                    "Сохранить текущий проект перед продолжением?",
                    "Save before continuing, or discard unsaved changes.",
                ));
                ui.horizontal(|ui| {
                    if widgets::action(ui, tr(lang, "Сохранить", "Save and continue")).clicked()
                        && self.save(false)
                    {
                        self.replace = None;
                        self.perform(action.clone(), ctx);
                    }
                    if ui.button(tr(lang, "Не сохранять", "Discard")).clicked() {
                        self.local.clear_recovery();
                        self.replace = None;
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

/// Detects whether an artwork image still has an opaque uniform backdrop around its outer edges.
pub(super) fn is_camo_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower.contains("camo") || lower.contains("камуфляж")
}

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
