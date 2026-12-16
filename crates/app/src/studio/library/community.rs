use std::{collections::HashSet, sync::mpsc};

use eframe::egui::{self, RichText, Ui, Vec2, vec2};
use serde::{Deserialize, Serialize};
use wipeink_core::art;

use super::{
    Studio,
    gallery::{PAPER, cached_thumbnail, paint_image},
    store,
};
use crate::{
    studio::{
        controls::update::{FetchError, fetch_community_file, valid_community_rel_path},
        i18n::{Lang, tr},
    },
    widgets::{self, ACCENT, BASE, MUTED, SUCCESS, WARN},
};

const COMMUNITY_README_URL: &str =
    "https://github.com/bobberdolle1/WipeInk/blob/main/community/README.md";
const MAX_CATALOG_BYTES: usize = 256 * 1024;
const MAX_ASSET_BYTES: usize = 16 * 1024 * 1024;
const MAX_CATALOG_ITEMS: usize = 256;

const BUNDLED_CATALOG: &[u8] = include_bytes!("../../../../../community/catalog.json");

const BUNDLED_DESIGNS: &[(&str, &[u8])] = &[
    (
        "designs/sign-gulls-pilot.svg",
        include_bytes!("../../../../../community/designs/sign-gulls-pilot.svg"),
    ),
    (
        "designs/logo-gulls.svg",
        include_bytes!("../../../../../community/designs/logo-gulls.svg"),
    ),
    (
        "designs/sign-gulls-fish.svg",
        include_bytes!("../../../../../community/designs/sign-gulls-fish.svg"),
    ),
    (
        "designs/sign-loot-room.svg",
        include_bytes!("../../../../../community/designs/sign-loot-room.svg"),
    ),
    (
        "designs/sign-shop-open.svg",
        include_bytes!("../../../../../community/designs/sign-shop-open.svg"),
    ),
    (
        "designs/sign-danger-turret.svg",
        include_bytes!("../../../../../community/designs/sign-danger-turret.svg"),
    ),
    (
        "designs/tattoo-biomech-heart.svg",
        include_bytes!("../../../../../community/designs/tattoo-biomech-heart.svg"),
    ),
    (
        "designs/tattoo-rust-AK-crest.svg",
        include_bytes!("../../../../../community/designs/tattoo-rust-AK-crest.svg"),
    ),
    (
        "designs/sleeve-lightning-storm.svg",
        include_bytes!("../../../../../community/designs/sleeve-lightning-storm.svg"),
    ),
    (
        "designs/camo-arctic-slate.svg",
        include_bytes!("../../../../../community/designs/camo-arctic-slate.svg"),
    ),
    (
        "designs/logo-clan-wolfpack.svg",
        include_bytes!("../../../../../community/designs/logo-clan-wolfpack.svg"),
    ),
];

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(super) struct Catalog {
    pub(super) version: u32,
    pub(super) items: Vec<CatalogEntry>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(super) struct CatalogEntry {
    pub(super) id: String,
    pub(super) title_ru: String,
    pub(super) title_en: String,
    #[serde(default)]
    pub(super) description_ru: String,
    #[serde(default)]
    pub(super) description_en: String,
    pub(super) author: String,
    pub(super) category: String,
    #[serde(default)]
    pub(super) tags: Vec<String>,
    pub(super) format: String,
    pub(super) path: String,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum CommunityFilter {
    #[default]
    All,
    Tattoos,
    Sleeves,
    Signs,
    Camo,
    Logos,
    Packs,
}

impl CommunityFilter {
    const ALL: [Self; 7] = [
        Self::All,
        Self::Tattoos,
        Self::Sleeves,
        Self::Signs,
        Self::Camo,
        Self::Logos,
        Self::Packs,
    ];

    fn label(self, lang: Lang) -> &'static str {
        match self {
            Self::All => tr(lang, "Все", "All"),
            Self::Tattoos => tr(lang, "Тату", "Tattoos"),
            Self::Sleeves => tr(lang, "Рукава", "Sleeves"),
            Self::Signs => tr(lang, "Таблички", "Signs"),
            Self::Camo => tr(lang, "Камуфляж", "Camo"),
            Self::Logos => tr(lang, "Логотипы", "Logos"),
            Self::Packs => tr(lang, "Наборы", "Packs"),
        }
    }

    fn matches(self, entry: &CatalogEntry) -> bool {
        match self {
            Self::All => true,
            Self::Tattoos => entry.category == "tattoos",
            Self::Sleeves => entry.category == "sleeves",
            Self::Signs => entry.category == "signs",
            Self::Camo => entry.category == "camo",
            Self::Logos => entry.category == "logos",
            Self::Packs => entry.category == "packs" || entry.format == "wipeinkpack",
        }
    }
}

enum StatusMessage {
    Ok(String),
    Warn(String),
}

struct DownloadedDesign {
    title: String,
    bytes: Vec<u8>,
    is_pack: bool,
}

struct PendingInstall {
    id: String,
    rx: mpsc::Receiver<Result<DownloadedDesign, String>>,
}

pub(super) struct CommunityCatalog {
    catalog: Catalog,
    bundled_mode: bool,
    filter: CommunityFilter,
    status: Option<StatusMessage>,
    refresh_rx: Option<mpsc::Receiver<Result<Catalog, String>>>,
    install_rx: Option<PendingInstall>,
}

impl Default for CommunityCatalog {
    fn default() -> Self {
        let catalog = parse_and_validate_catalog(BUNDLED_CATALOG).unwrap_or(Catalog {
            version: 1,
            items: Vec::new(),
        });
        Self {
            catalog,
            bundled_mode: true,
            filter: CommunityFilter::All,
            status: None,
            refresh_rx: None,
            install_rx: None,
        }
    }
}

impl CommunityCatalog {
    pub(super) fn matching_count(&self, query: &str) -> usize {
        self.catalog
            .items
            .iter()
            .filter(|entry| entry.matches(self.filter, query))
            .count()
    }
}

impl CatalogEntry {
    fn title(&self, lang: Lang) -> &str {
        match lang {
            Lang::Ru => {
                if self.title_ru.trim().is_empty() {
                    &self.title_en
                } else {
                    &self.title_ru
                }
            }
            Lang::En => {
                if self.title_en.trim().is_empty() {
                    &self.title_ru
                } else {
                    &self.title_en
                }
            }
        }
    }

    fn description(&self, lang: Lang) -> &str {
        match lang {
            Lang::Ru => {
                if self.description_ru.trim().is_empty() {
                    &self.description_en
                } else {
                    &self.description_ru
                }
            }
            Lang::En => {
                if self.description_en.trim().is_empty() {
                    &self.description_ru
                } else {
                    &self.description_en
                }
            }
        }
    }

    fn matches(&self, filter: CommunityFilter, query: &str) -> bool {
        if !filter.matches(self) {
            return false;
        }
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return true;
        }
        let mut searchable = format!(
            "{} {} {} {} {} {} {}",
            self.title_ru,
            self.title_en,
            self.description_ru,
            self.description_en,
            self.author,
            self.category,
            self.format
        );
        for tag in &self.tags {
            searchable.push(' ');
            searchable.push_str(tag);
        }
        let lower = searchable.to_lowercase();
        trimmed
            .to_lowercase()
            .split_whitespace()
            .all(|word| lower.contains(word))
    }
}

fn bundled_bytes(path: &str) -> Option<&'static [u8]> {
    BUNDLED_DESIGNS
        .iter()
        .find(|(rel, _)| *rel == path)
        .map(|(_, bytes)| *bytes)
}

fn allowed_format(ext: &str) -> bool {
    matches!(
        ext,
        "svg" | "png" | "jpg" | "jpeg" | "webp" | "bmp" | "wipeinkpack"
    )
}

pub(super) fn parse_and_validate_catalog(bytes: &[u8]) -> Result<Catalog, String> {
    let catalog: Catalog =
        serde_json::from_slice(bytes).map_err(|err| format!("Invalid JSON: {err}"))?;
    if catalog.version != 1 {
        return Err(format!("Unsupported catalog version: {}", catalog.version));
    }
    if catalog.items.len() > MAX_CATALOG_ITEMS {
        return Err(format!(
            "Too many catalog items: {} (max {MAX_CATALOG_ITEMS})",
            catalog.items.len()
        ));
    }
    let mut seen_ids = HashSet::with_capacity(catalog.items.len());
    for item in &catalog.items {
        if item.id.trim().is_empty()
            || item.id.len() > 64
            || !item
                .id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            return Err(format!("Invalid catalog item id: {:?}", item.id));
        }
        if !seen_ids.insert(item.id.as_str()) {
            return Err(format!("Duplicate catalog item id: {}", item.id));
        }
        if item.title_ru.trim().is_empty() && item.title_en.trim().is_empty() {
            return Err(format!("Catalog item {} is missing a title", item.id));
        }
        if item.author.trim().is_empty() {
            return Err(format!("Catalog item {} is missing an author", item.id));
        }
        if !valid_community_rel_path(&item.path) || !item.path.starts_with("designs/") {
            return Err(format!(
                "Catalog item {} has unsafe path: {:?}",
                item.id, item.path
            ));
        }
        let format = item.format.to_ascii_lowercase();
        if !allowed_format(&format) {
            return Err(format!(
                "Catalog item {} has unsupported format: {:?}",
                item.id, item.format
            ));
        }
        let ext = item
            .path
            .rsplit('.')
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        if !allowed_format(&ext) {
            return Err(format!(
                "Catalog item {} has unsupported file extension: {:?}",
                item.id, item.path
            ));
        }
    }
    Ok(catalog)
}

fn format_fetch_error(lang: Lang, err: FetchError) -> String {
    match err {
        FetchError::InvalidPath => tr(
            lang,
            "Некорректный путь в каталоге.",
            "Invalid catalog resource path.",
        )
        .to_owned(),
        FetchError::Network => tr(
            lang,
            "Не удалось связаться с GitHub. Показан встроенный каталог.",
            "Could not reach GitHub. Showing bundled catalog.",
        )
        .to_owned(),
        FetchError::Http(code) => format!(
            "{} (HTTP {code})",
            tr(lang, "GitHub вернул ошибку", "GitHub returned an error")
        ),
        FetchError::TooLarge => tr(
            lang,
            "Файл превышает допустимый размер.",
            "File exceeds maximum allowed size.",
        )
        .to_owned(),
    }
}

fn slugify(input: &str) -> String {
    let mut slug = String::new();
    let mut prev_dash = false;
    for ch in input.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
    }
    let trimmed = slug.trim_matches('-').to_owned();
    if trimmed.is_empty() {
        "custom-design".to_owned()
    } else {
        trimmed
    }
}

pub(super) fn custom_catalog_snippet(title: &str) -> String {
    let clean_title = if title.trim().is_empty() {
        "Custom Design"
    } else {
        title.trim()
    };
    let slug = slugify(clean_title);
    let entry = CatalogEntry {
        id: slug.clone(),
        title_ru: clean_title.to_owned(),
        title_en: clean_title.to_owned(),
        description_ru: "Пользовательский набор слоёв WipeInk.".to_owned(),
        description_en: "Custom layered WipeInk design pack.".to_owned(),
        author: "YourName".to_owned(),
        category: "packs".to_owned(),
        tags: vec!["custom".to_owned(), "pack".to_owned()],
        format: "wipeinkpack".to_owned(),
        path: format!("designs/{slug}.wipeinkpack"),
    };
    serde_json::to_string_pretty(&entry).unwrap_or_default()
}

fn bundled_thumbnail(ctx: &egui::Context, path: &str) -> Option<egui::TextureHandle> {
    let bytes = bundled_bytes(path)?;
    let key = format!("community:{path}");
    cached_thumbnail(ctx, &key, || {
        let image = art::decode(bytes).ok()?;
        Some(if image.width().max(image.height()) > 224 {
            store::thumbnail(&image, 224)
        } else {
            image
        })
    })
}

fn category_label(lang: Lang, category: &str) -> &str {
    match category {
        "tattoos" => tr(lang, "Тату", "Tattoos"),
        "sleeves" => tr(lang, "Рукава", "Sleeves"),
        "signs" => tr(lang, "Таблички", "Signs"),
        "camo" => tr(lang, "Камуфляж", "Camo"),
        "logos" => tr(lang, "Логотипы", "Logos"),
        "packs" => tr(lang, "Наборы", "Packs"),
        _ => category,
    }
}

impl Studio {
    fn poll_community_tasks(&mut self) {
        let lang = self.prefs.lang;

        if let Some(rx) = &self.library.community.refresh_rx {
            match rx.try_recv() {
                Ok(Ok(catalog)) => {
                    let count = catalog.items.len();
                    self.library.community.catalog = catalog;
                    self.library.community.bundled_mode = false;
                    self.library.community.status = Some(StatusMessage::Ok(format!(
                        "{}: {count}",
                        tr(
                            lang,
                            "Каталог обновлён с GitHub, дизайнов",
                            "Catalog refreshed from GitHub, items"
                        )
                    )));
                    self.library.community.refresh_rx = None;
                }
                Ok(Err(message)) => {
                    self.library.community.status = Some(StatusMessage::Warn(message));
                    self.library.community.refresh_rx = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.library.community.status = Some(StatusMessage::Warn(
                        tr(
                            lang,
                            "Не удалось обновить каталог.",
                            "Could not refresh the catalog.",
                        )
                        .to_owned(),
                    ));
                    self.library.community.refresh_rx = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }

        let mut completed_install: Option<Result<DownloadedDesign, String>> = None;
        if let Some(pending) = &self.library.community.install_rx {
            match pending.rx.try_recv() {
                Ok(result) => completed_install = Some(result),
                Err(mpsc::TryRecvError::Disconnected) => {
                    completed_install = Some(Err(tr(
                        lang,
                        "Загрузка дизайна прервана.",
                        "Design download interrupted.",
                    )
                    .to_owned()));
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(result) = completed_install {
            self.library.community.install_rx = None;
            match result {
                Ok(design) => {
                    self.library.community.status = Some(StatusMessage::Ok(format!(
                        "{}: {}",
                        tr(lang, "Дизайн добавлен в «Мои дизайны»", "Added to Custom"),
                        design.title
                    )));
                    self.import_design_bytes(design.title, design.bytes, design.is_pack);
                }
                Err(message) => {
                    self.library.community.status = Some(StatusMessage::Warn(message.clone()));
                    self.fail(message);
                }
            }
        }
    }

    fn start_community_refresh(&mut self, ctx: &egui::Context) {
        let lang = self.prefs.lang;
        let (tx, rx) = mpsc::sync_channel(1);
        let ctx = ctx.clone();
        self.library.community.status = None;
        let worker = std::thread::Builder::new()
            .name("community-refresh".into())
            .spawn(move || {
                let outcome = match fetch_community_file("catalog.json", MAX_CATALOG_BYTES) {
                    Ok(bytes) => parse_and_validate_catalog(&bytes),
                    Err(err) => Err(format_fetch_error(lang, err)),
                };
                let _ = tx.send(outcome);
                ctx.request_repaint();
            });
        if worker.is_ok() {
            self.library.community.refresh_rx = Some(rx);
        } else {
            self.library.community.status = Some(StatusMessage::Warn(
                tr(
                    lang,
                    "Не удалось запустить фоновую загрузку.",
                    "Could not start background refresh.",
                )
                .to_owned(),
            ));
        }
    }

    fn install_community_entry(&mut self, ctx: &egui::Context, entry: &CatalogEntry) {
        let lang = self.prefs.lang;
        if self.library.pending.is_some() || self.library.community.install_rx.is_some() {
            return;
        }
        let title = entry.title(lang).to_owned();
        let is_pack = entry.format.eq_ignore_ascii_case("wipeinkpack")
            || entry.path.ends_with(".wipeinkpack");
        if self.library.community.bundled_mode
            && let Some(bytes) = bundled_bytes(&entry.path)
        {
            self.library.community.status = Some(StatusMessage::Ok(format!(
                "{}: {title}",
                tr(lang, "Установлено в «Мои дизайны»", "Installed into Custom")
            )));
            self.import_design_bytes(title, bytes.to_vec(), is_pack);
            return;
        }

        let rel_path = entry.path.clone();
        let entry_id = entry.id.clone();
        let (tx, rx) = mpsc::sync_channel(1);
        let ctx = ctx.clone();
        self.library.community.status = None;
        let worker = std::thread::Builder::new()
            .name("community-install".into())
            .spawn(move || {
                let outcome = match fetch_community_file(&rel_path, MAX_ASSET_BYTES) {
                    Ok(bytes) => Ok(DownloadedDesign {
                        title,
                        bytes,
                        is_pack,
                    }),
                    Err(err) => Err(format_fetch_error(lang, err)),
                };
                let _ = tx.send(outcome);
                ctx.request_repaint();
            });
        if worker.is_ok() {
            self.library.community.install_rx = Some(PendingInstall { id: entry_id, rx });
        } else {
            self.fail(tr(
                lang,
                "Не удалось запустить установку дизайна.",
                "Could not start design install.",
            ));
        }
    }

    pub(super) fn show_community_catalog(&mut self, ui: &mut Ui) {
        self.poll_community_tasks();
        let lang = self.prefs.lang;
        let refreshing = self.library.community.refresh_rx.is_some();
        let installing_id = self
            .library
            .community
            .install_rx
            .as_ref()
            .map(|pending| pending.id.clone());
        let busy = self.library.pending.is_some() || installing_id.is_some();

        widgets::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                widgets::eyebrow(ui, tr(lang, "КАТАЛОГ СООБЩЕСТВА", "COMMUNITY CATALOG"));
                let mode_text = if self.library.community.bundled_mode {
                    tr(lang, "Встроенный стартовый набор", "Bundled starter pack")
                } else {
                    tr(lang, "Синхронизировано с GitHub", "Synced from GitHub")
                };
                let mode_color = if self.library.community.bundled_mode {
                    MUTED
                } else {
                    SUCCESS
                };
                ui.small(RichText::new(mode_text).color(mode_color));
            });

            ui.horizontal_wrapped(|ui| {
                if refreshing {
                    ui.spinner();
                    ui.label(tr(
                        lang,
                        "Загружаем каталог с GitHub…",
                        "Fetching catalog from GitHub…",
                    ));
                } else if widgets::action(ui, tr(lang, "Обновить с GitHub", "Refresh from GitHub"))
                    .on_hover_text(tr(
                        lang,
                        "Загрузить актуальный community/catalog.json с GitHub",
                        "Fetch the latest community/catalog.json from GitHub",
                    ))
                    .clicked()
                {
                    self.start_community_refresh(ui.ctx());
                }
                ui.hyperlink_to(
                    tr(lang, "Как отправить свой дизайн", "Submit a design"),
                    COMMUNITY_README_URL,
                );
            });

            ui.horizontal_wrapped(|ui| {
                for filter in CommunityFilter::ALL {
                    let selected = self.library.community.filter == filter;
                    if ui.selectable_label(selected, filter.label(lang)).clicked() {
                        self.library.community.filter = filter;
                    }
                }
            });

            if let Some(status) = &self.library.community.status {
                match status {
                    StatusMessage::Ok(text) => {
                        ui.colored_label(SUCCESS, text);
                    }
                    StatusMessage::Warn(text) => {
                        ui.colored_label(WARN, text);
                    }
                }
            }
        });

        ui.add_space(6.0);

        let query = self.library.query.clone();
        let filter = self.library.community.filter;
        let items: Vec<CatalogEntry> = self
            .library
            .community
            .catalog
            .items
            .iter()
            .filter(|entry| entry.matches(filter, &query))
            .cloned()
            .collect();

        if items.is_empty() {
            ui.colored_label(
                MUTED,
                tr(
                    lang,
                    "В этом фильтре пока нет работ сообщества.",
                    "No community designs match this filter.",
                ),
            );
            if ui.button(tr(lang, "Показать все", "Show all")).clicked() {
                self.library.community.filter = CommunityFilter::All;
                self.library.query.clear();
            }
            return;
        }

        let columns = ((ui.available_width() + 10.0) / 250.0)
            .floor()
            .clamp(1.0, 4.0) as usize;
        let mut clicked_install: Option<CatalogEntry> = None;

        for row in items.chunks(columns) {
            ui.columns(columns, |cols| {
                for (col, entry) in cols.iter_mut().zip(row) {
                    let width = col.available_width().max(150.0);
                    let preview_size = vec2((width - 28.0).max(120.0), 144.0);
                    widgets::card(col, |ui| {
                        let (frame, _) = ui.allocate_exact_size(preview_size, egui::Sense::hover());
                        if ui.is_rect_visible(frame) {
                            if let Some(texture) = bundled_thumbnail(ui.ctx(), &entry.path) {
                                paint_image(ui, frame, &texture, PAPER);
                            } else {
                                let painter = ui.painter_at(frame);
                                painter.rect_filled(frame, 9, BASE);
                                painter.text(
                                    frame.center(),
                                    egui::Align2::CENTER_CENTER,
                                    entry.format.to_ascii_uppercase(),
                                    egui::FontId::proportional(20.0),
                                    ACCENT,
                                );
                            }
                        }

                        let title = entry.title(lang);
                        ui.add(egui::Label::new(RichText::new(title).strong()).truncate())
                            .on_hover_text(title);

                        ui.horizontal_wrapped(|ui| {
                            ui.small(RichText::new(format!("@{}", entry.author)).color(ACCENT));
                            ui.small(
                                RichText::new(format!(
                                    "{} / {}",
                                    category_label(lang, &entry.category),
                                    entry.format.to_ascii_uppercase()
                                ))
                                .color(MUTED),
                            );
                        });

                        let desc = entry.description(lang);
                        if !desc.is_empty() {
                            ui.add(
                                egui::Label::new(RichText::new(desc).small().color(MUTED)).wrap(),
                            );
                        }

                        let this_installing = installing_id.as_deref() == Some(entry.id.as_str());
                        ui.add_enabled_ui(!busy, |ui| {
                            let label = if this_installing {
                                tr(lang, "Загрузка…", "Downloading…")
                            } else {
                                tr(lang, "Установить в «Мои»", "Install to Custom")
                            };
                            if ui
                                .add_sized(
                                    Vec2::new((width - 28.0).max(80.0), 32.0),
                                    egui::Button::new(label),
                                )
                                .clicked()
                            {
                                clicked_install = Some(entry.clone());
                            }
                        });
                    });
                }
            });
        }

        if let Some(entry) = clicked_install {
            self.install_community_entry(ui.ctx(), &entry);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_catalog_is_valid_decodes_cleanly_and_camo_is_opaque() {
        let catalog = parse_and_validate_catalog(BUNDLED_CATALOG)
            .expect("bundled catalog.json must parse and validate cleanly");
        assert_eq!(catalog.version, 1);
        assert_eq!(catalog.items.len(), BUNDLED_DESIGNS.len());

        for item in &catalog.items {
            let bytes = bundled_bytes(&item.path)
                .unwrap_or_else(|| panic!("missing bundled bytes for {}", item.path));
            let image = art::decode(bytes)
                .unwrap_or_else(|err| panic!("failed to decode {}: {err}", item.path));
            let first = *image.get_pixel(0, 0);
            assert!(
                image.pixels().any(|p| p[3] > 128 && *p != first),
                "bundled design looks blank: {}",
                item.path
            );
            if item.category == "camo" {
                assert!(
                    image.pixels().all(|p| p[3] == 255),
                    "community camo must stay 100% opaque: {}",
                    item.path
                );
            }
        }
    }

    #[test]
    fn catalog_validator_rejects_traversal_bad_versions_and_oversized_lists() {
        let traversal = br#"{
          "version": 1,
          "items": [{
            "id": "bad",
            "title_ru": "Bad",
            "title_en": "Bad",
            "author": "alice",
            "category": "signs",
            "format": "svg",
            "path": "designs/../secret.svg"
          }]
        }"#;
        assert!(parse_and_validate_catalog(traversal).is_err());

        let external = br#"{
          "version": 1,
          "items": [{
            "id": "bad2",
            "title_ru": "Bad",
            "title_en": "Bad",
            "author": "alice",
            "category": "signs",
            "format": "svg",
            "path": "https://evil.example/a.svg"
          }]
        }"#;
        assert!(parse_and_validate_catalog(external).is_err());

        let wrong_version = br#"{"version": 2, "items": []}"#;
        assert!(parse_and_validate_catalog(wrong_version).is_err());

        let mut many_items = Vec::new();
        for i in 0..=MAX_CATALOG_ITEMS {
            many_items.push(CatalogEntry {
                id: format!("item-{i}"),
                title_ru: "T".into(),
                title_en: "T".into(),
                description_ru: String::new(),
                description_en: String::new(),
                author: "bob".into(),
                category: "signs".into(),
                tags: Vec::new(),
                format: "svg".into(),
                path: "designs/sign-loot-room.svg".into(),
            });
        }
        let oversized = serde_json::to_vec(&Catalog {
            version: 1,
            items: many_items,
        })
        .unwrap();
        assert!(parse_and_validate_catalog(&oversized).is_err());
    }

    #[test]
    fn custom_catalog_snippet_builds_valid_json() {
        let json = custom_catalog_snippet("Arctic Wolf Pack");
        let parsed: CatalogEntry = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.id, "arctic-wolf-pack");
        assert_eq!(parsed.format, "wipeinkpack");
        assert_eq!(parsed.path, "designs/arctic-wolf-pack.wipeinkpack");
    }
}
