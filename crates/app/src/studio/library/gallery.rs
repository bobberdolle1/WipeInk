use eframe::egui::{self, Color32, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2, vec2};
use image::RgbaImage;
use wipeink_core::art;

use super::{
    Category, Design, KITS, Lang, Preset, PresetKit, Studio, community::custom_catalog_snippet,
    store, tr,
};
use crate::{
    studio::Replace,
    widgets::{self, ACCENT, BASE, Icon, MUTED, WARN},
};

pub(super) const PAPER: Color32 = Color32::from_rgb(222, 215, 201);

enum Action {
    Preview(Design),
    Favorite(Design),
    Use(Design),
    ExportPack(usize),
    CopySnippet(usize),
    Close,
}

pub(super) fn cached_thumbnail(
    ctx: &egui::Context,
    key: &str,
    load: impl FnOnce() -> Option<RgbaImage>,
) -> Option<egui::TextureHandle> {
    let id = egui::Id::unique(("library-thumbnail", key));
    if let Some(texture) = ctx.data(|data| data.get_temp(id)) {
        return texture;
    }
    let texture = load().map(|image| widgets::upload(ctx, key, &image));
    ctx.data_mut(|data| data.insert_temp(id, texture.clone()));
    texture
}

pub(super) fn paint_image(
    ui: &Ui,
    frame: Rect,
    texture: &egui::TextureHandle,
    background: Color32,
) {
    let painter = ui.painter_at(frame);
    painter.rect_filled(frame, 9, background);
    let native = texture.resolution_vec2();
    let ratios = (frame.size() - Vec2::splat(16.0)) / native;
    let fit = native * ratios.x.min(ratios.y);
    painter.image(
        texture.id(),
        Rect::from_center_size(frame.center(), fit),
        Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
        Color32::WHITE,
    );
}

fn cover(
    ui: &mut Ui,
    size: Vec2,
    title: &str,
    tip: &str,
    empty: &str,
    texture: impl FnOnce(&egui::Context) -> Option<egui::TextureHandle>,
) -> bool {
    let (frame, response) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(frame) {
        if let Some(texture) = texture(ui.ctx()) {
            paint_image(ui, frame, &texture, PAPER);
        } else {
            let painter = ui.painter_at(frame);
            painter.rect_filled(frame, 9, BASE);
            painter.text(
                frame.center(),
                egui::Align2::CENTER_CENTER,
                empty,
                egui::FontId::proportional(13.0),
                MUTED,
            );
        }
        if response.hovered() || response.has_focus() {
            ui.painter()
                .rect_stroke(frame, 9, Stroke::new(2.0, ACCENT), StrokeKind::Inside);
        }
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tip)
        .clicked()
}

fn star(ui: &mut Ui, design: Design, favorite: bool, lang: Lang) -> Option<Action> {
    let tip = if favorite {
        tr(lang, "Убрать из избранного", "Remove from favorites")
    } else {
        tr(lang, "Добавить в избранное", "Add to favorites")
    };
    let button = ui.add_sized(Vec2::splat(32.0), egui::Button::selectable(favorite, ""));
    let color = if favorite { ACCENT } else { MUTED };
    widgets::draw_icon(
        ui.painter(),
        Icon::Star,
        Rect::from_center_size(button.rect.center(), Vec2::splat(19.0)),
        color,
    );
    button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
    button
        .on_hover_text(tip)
        .clicked()
        .then_some(Action::Favorite(design))
}

impl Studio {
    pub(in crate::studio) fn example_texture(
        &self,
        ctx: &egui::Context,
        preset: &Preset,
    ) -> Option<egui::TextureHandle> {
        cached_thumbnail(ctx, preset.title.1, || {
            let image = art::decode(preset.bytes).ok()?;
            Some(if image.width().max(image.height()) > 224 {
                store::thumbnail(&image, 224)
            } else {
                image
            })
        })
    }

    pub(in crate::studio) fn preset_cover(&self, ui: &mut Ui, preset: &Preset, size: Vec2) -> bool {
        let lang = self.prefs.lang;
        let title = tr(lang, preset.title.0, preset.title.1);
        let description = tr(lang, preset.description.0, preset.description.1);
        cover(
            ui,
            size,
            title,
            description,
            tr(lang, "Нет превью", "No preview"),
            |ctx| self.example_texture(ctx, preset),
        )
    }

    pub(in crate::studio) fn show_library(&mut self, ui: &mut Ui) {
        let lang = self.prefs.lang;
        widgets::heading(
            ui,
            tr(lang, "КОЛЛЕКЦИЯ", "COLLECTION"),
            tr(lang, "Библиотека", "Design library"),
            tr(
                lang,
                "Нажмите на дизайн, чтобы рассмотреть его. Звезда добавит работу в избранное.",
                "Click a design to preview it. Use the star to keep it in Favorites.",
            ),
        );
        let busy = self.library.pending.is_some();
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(!busy, |ui| {
                if widgets::action(ui, tr(lang, "Импорт дизайна", "Import design"))
                    .on_hover_text(tr(
                        lang,
                        "Сохранить копию картинки или пака в «Мои дизайны»",
                        "Copy an image or pack into Custom",
                    ))
                    .clicked()
                {
                    self.import_design();
                }
            });
            let empty = self.project.layers.is_empty();
            let save = ui.add_enabled(
                !busy && !empty,
                egui::Button::new(tr(lang, "Сохранить как пресет", "Save as preset")),
            );
            if save
                .on_hover_text(tr(
                    lang,
                    "Сохранить копию текущего проекта со всеми слоями и правками",
                    "Save an editable copy of this project, including every layer and adjustment",
                ))
                .on_disabled_hover_text(if empty {
                    tr(
                        lang,
                        "Сначала добавьте слой в редакторе",
                        "Add a layer in the editor first",
                    )
                } else {
                    tr(lang, "Идёт сохранение…", "Saving…")
                })
                .clicked()
            {
                self.save_library_preset();
            }
            if busy {
                ui.spinner();
                ui.label(tr(lang, "Сохранение…", "Saving…"));
            }
            let camo_label = tr(lang, "Студия камуфляжа", "Camo Studio");
            if ui
                .selectable_label(self.library.camo.open, RichText::new(camo_label).strong())
                .on_hover_text(tr(
                    lang,
                    "Открыть процедурный генератор бесшовного камуфляжа",
                    "Open the procedural seamless camouflage generator",
                ))
                .clicked()
            {
                self.library.camo.open = !self.library.camo.open;
            }
        });
        if let Err(error) = self.library.store.root() {
            ui.colored_label(
                WARN,
                format!(
                    "{}: {error}",
                    tr(
                        lang,
                        "Локальная библиотека недоступна",
                        "Local library unavailable"
                    )
                ),
            );
        }
        ui.add_space(6.0);
        self.preset_gallery(ui, false);
    }

    fn library_filters(&mut self, ui: &mut Ui) {
        let lang = self.prefs.lang;
        let library = &mut self.library;
        ui.horizontal_wrapped(|ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
            widgets::draw_icon(ui.painter(), Icon::Search, rect, MUTED);
            let width = (ui.available_width() - 112.0).clamp(90.0, 410.0);
            library.refresh |= ui
                .add(
                    egui::TextEdit::singleline(&mut library.query)
                        .desired_width(width)
                        .hint_text(tr(lang, "Поиск по библиотеке", "Search designs")),
                )
                .on_hover_text(tr(
                    lang,
                    "Название, описание или категория на русском и английском",
                    "Search names, descriptions and categories in English or Russian",
                ))
                .changed();
            if !library.query.is_empty()
                && widgets::icon_button(ui, Icon::Close, tr(lang, "Очистить поиск", "Clear search"))
                    .clicked()
            {
                library.query.clear();
                library.refresh = true;
            }
            if library.refresh {
                library.results();
            }
            let found_count = match library.category {
                Category::Kits => matching_kits(&library.query).len(),
                Category::Community => library.community.matching_count(&library.query),
                _ => library.results.len(),
            };
            ui.small(
                RichText::new(format!("{}: {}", tr(lang, "Найдено", "Found"), found_count))
                    .color(MUTED),
            );
        });
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            for category in Category::ALL {
                let label = category.label(lang);
                if ui
                    .selectable_value(&mut library.category, category, label)
                    .on_hover_text(label)
                    .changed()
                {
                    library.results();
                }
            }
        });
        ui.add_space(4.0);
    }

    fn design_title(&self, design: Design) -> &str {
        match design {
            Design::Builtin(p) => tr(self.prefs.lang, p.title.0, p.title.1),
            Design::Custom(index) => &self.library.store.items.custom[index].title,
        }
    }

    fn use_tip(&self, design: Design, paint: bool) -> &'static str {
        let lang = self.prefs.lang;
        match design {
            Design::Custom(_) => tr(
                lang,
                "Открыть копию со всеми слоями в редакторе",
                "Open an editable copy with all its layers",
            ),
            Design::Builtin(_) if paint => tr(
                lang,
                "Добавить слой и перейти к нанесению",
                "Add a layer and continue to Paint",
            ),
            Design::Builtin(_) => tr(
                lang,
                "Добавить как новый слой в редакторе",
                "Add as a new layer in the editor",
            ),
        }
    }

    fn favorite(&self, design: Design) -> bool {
        let items = &self.library.store.items;
        items.favorites.contains(items.key(design))
    }

    fn design_card(&self, ui: &mut Ui, design: Design, paint: bool) -> Option<Action> {
        let lang = self.prefs.lang;
        let title = self.design_title(design);
        let mut action = None;
        widgets::card(ui, |ui| {
            let width = ui.available_width();
            let size = vec2(width, (width * 0.78).clamp(112.0, 185.0));
            let preview = match design {
                Design::Builtin(p) => self.preset_cover(ui, p, size),
                Design::Custom(index) => {
                    let store = &self.library.store;
                    let empty = if store.items.custom[index].visible {
                        tr(lang, "Нет превью", "No preview")
                    } else {
                        tr(lang, "Нет видимых слоёв", "No visible ink")
                    };
                    cover(
                        ui,
                        size,
                        title,
                        tr(lang, "Увеличить", "Large preview"),
                        empty,
                        |ctx| {
                            cached_thumbnail(ctx, store.items.key(design), || {
                                store.image(index, false)
                            })
                        },
                    )
                }
            };
            let title_clicked = ui
                .add(
                    egui::Label::new(RichText::new(title).strong())
                        .truncate()
                        .sense(Sense::click()),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(title)
                .clicked();
            if preview || title_clicked {
                action = Some(Action::Preview(design));
            }
            ui.small(RichText::new(design.category().label(lang)).color(MUTED));
            ui.horizontal(|ui| {
                let label = match design {
                    Design::Custom(_) => tr(lang, "Открыть", "Open"),
                    Design::Builtin(_) => tr(lang, "Выбрать", "Use"),
                };
                if ui
                    .add_sized(
                        vec2((width - 32.0 - ui.spacing().item_spacing.x).max(64.0), 32.0),
                        egui::Button::new(label),
                    )
                    .on_hover_text(self.use_tip(design, paint))
                    .clicked()
                {
                    action = Some(Action::Use(design));
                }
                if let Some(toggle) = star(ui, design, self.favorite(design), lang) {
                    action = Some(toggle);
                }
            });
            if let Design::Custom(index) = design {
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .small_button(tr(lang, "Экспорт пака", "Export pack"))
                        .on_hover_text(tr(
                            lang,
                            "Сохранить дизайн как файл .wipeinkpack для публикации",
                            "Save design as a .wipeinkpack file to share",
                        ))
                        .clicked()
                    {
                        action = Some(Action::ExportPack(index));
                    }
                    if ui
                        .small_button(tr(lang, "Копировать JSON", "Copy JSON"))
                        .on_hover_text(tr(
                            lang,
                            "Скопировать JSON-фрагмент для community/catalog.json",
                            "Copy catalog JSON snippet for community/catalog.json",
                        ))
                        .clicked()
                    {
                        action = Some(Action::CopySnippet(index));
                    }
                });
            }
        });
        action
    }

    fn large_preview(
        &mut self,
        ctx: &egui::Context,
        design: Design,
        paint: bool,
    ) -> Option<Action> {
        let lang = self.prefs.lang;
        let screen = ctx.content_rect().size();
        let width = (screen.x - 56.0).clamp(160.0, 660.0);
        let height = (screen.y - 218.0).clamp(90.0, width);
        let mut action = None;
        let mut dark = self.library.dark_preview;
        let visible = match design {
            Design::Builtin(_) => true,
            Design::Custom(index) => self.library.store.items.custom[index].visible,
        };
        if self.library.large.is_none() && visible {
            let image = match design {
                Design::Builtin(p) => art::decode(p.bytes).ok(),
                Design::Custom(index) => self.library.store.image(index, true),
            };
            self.library.large =
                Some(image.map(|image| widgets::upload(ctx, "library-preview", &image)));
        }
        let modal = egui::Modal::new(egui::Id::unique("library-preview")).show(ctx, |ui| {
            ui.set_width(width);
            ui.horizontal(|ui| {
                if widgets::icon_button(ui, Icon::Close, tr(lang, "Закрыть", "Close")).clicked()
                {
                    action = Some(Action::Close);
                }
                let title = self.design_title(design);
                ui.add(egui::Label::new(RichText::new(title).size(20.0).strong()).truncate())
                    .on_hover_text(title);
            });
            let (frame, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
            if let Some(Some(texture)) = &self.library.large {
                paint_image(ui, frame, texture, if dark { BASE } else { PAPER });
            } else {
                ui.painter().text(
                    frame.center(),
                    egui::Align2::CENTER_CENTER,
                    if visible {
                        tr(lang, "Превью недоступно", "Preview unavailable")
                    } else {
                        tr(lang, "Нет видимых слоёв", "No visible ink")
                    },
                    egui::FontId::proportional(15.0),
                    MUTED,
                );
            }
            match design {
                Design::Builtin(p) => {
                    ui.colored_label(MUTED, tr(lang, p.description.0, p.description.1))
                }
                Design::Custom(index) => ui.colored_label(
                    MUTED,
                    format!(
                        "{}: {}",
                        tr(lang, "Слоёв", "Layers"),
                        self.library.store.items.custom[index].layers
                    ),
                ),
            };
            ui.horizontal_wrapped(|ui| {
                let label = if matches!(design, Design::Custom(_)) {
                    tr(lang, "Открыть в редакторе", "Open in editor")
                } else {
                    tr(lang, "Выбрать", "Use design")
                };
                if widgets::action(ui, label)
                    .on_hover_text(self.use_tip(design, paint))
                    .clicked()
                {
                    action = Some(Action::Use(design));
                }
                if let Some(toggle) = star(ui, design, self.favorite(design), lang) {
                    action = Some(toggle);
                }
                if let Design::Custom(index) = design {
                    if ui
                        .button(tr(lang, "Экспорт пака", "Export pack"))
                        .on_hover_text(tr(
                            lang,
                            "Сохранить дизайн как файл .wipeinkpack для публикации",
                            "Save design as a .wipeinkpack file to share",
                        ))
                        .clicked()
                    {
                        action = Some(Action::ExportPack(index));
                    }
                    if ui
                        .button(tr(lang, "Копировать JSON", "Copy JSON"))
                        .on_hover_text(tr(
                            lang,
                            "Скопировать JSON-фрагмент для community/catalog.json",
                            "Copy catalog JSON snippet for community/catalog.json",
                        ))
                        .clicked()
                    {
                        action = Some(Action::CopySnippet(index));
                    }
                }
                ui.checkbox(&mut dark, tr(lang, "Тёмный фон", "Dark background"))
                    .on_hover_text(tr(
                        lang,
                        "Меняет только фон превью",
                        "Only changes the preview background",
                    ));
            });
        });
        self.library.dark_preview = dark;
        if modal.should_close() {
            Some(Action::Close)
        } else {
            action
        }
    }

    pub(in crate::studio) fn preset_gallery(&mut self, ui: &mut Ui, jump_to_paint: bool) {
        self.library_filters(ui);
        let lang = self.prefs.lang;
        if self.library.category == Category::Camo {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .selectable_label(
                        self.library.camo.open,
                        RichText::new(tr(lang, "Студия камуфляжа", "Camo Studio")).strong(),
                    )
                    .on_hover_text(tr(
                        lang,
                        "Создать свой бесшовный камуфляж по биому и сиду",
                        "Create custom seamless camo by biome and seed",
                    ))
                    .clicked()
                {
                    self.library.camo.open = !self.library.camo.open;
                }
                ui.small(
                    RichText::new(tr(
                        lang,
                        "Генератор бесшовных текстур 512x512 с палитрами биомов",
                        "512x512 seamless texture generator with biome palettes",
                    ))
                    .color(MUTED),
                );
            });
            ui.add_space(4.0);
        }
        self.show_camo_studio(ui);

        if self.library.category == Category::Community {
            self.show_community_catalog(ui);
            return;
        }

        if self.library.category == Category::Kits {
            let kits = matching_kits(&self.library.query);
            if kits.is_empty() {
                ui.colored_label(
                    MUTED,
                    tr(
                        lang,
                        "Ничего не найдено. Попробуйте другое название.",
                        "No matches. Try another name.",
                    ),
                );
                if ui.button(tr(lang, "Все комплекты", "All kits")).clicked() {
                    self.library.query.clear();
                    self.library.refresh = true;
                }
            } else {
                self.render_kits(ui, &kits, jump_to_paint);
            }
            return;
        }

        if self.library.category == Category::All && self.library.query.trim().is_empty() {
            let kits = matching_kits("");
            if !kits.is_empty() {
                widgets::eyebrow(ui, tr(lang, "КОМПЛЕКТЫ ДЛЯ МАНЕКЕНА", "MANNEQUIN KITS"));
                self.render_kits(ui, &kits, jump_to_paint);
                ui.add_space(8.0);
                widgets::eyebrow(ui, tr(lang, "ДИЗАЙНЫ", "DESIGNS"));
            }
        }

        let mut action = None;
        if self.library.results.is_empty() {
            let message = if !self.library.query.trim().is_empty() {
                tr(
                    lang,
                    "Ничего не найдено. Попробуйте другое название.",
                    "No matches. Try another name.",
                )
            } else {
                match self.library.category {
                    Category::Recent => tr(
                        lang,
                        "Здесь будут последние выбранные дизайны.",
                        "Designs you use will appear here.",
                    ),
                    Category::Favorites => tr(
                        lang,
                        "Нажмите на звезду рядом с понравившимся дизайном.",
                        "Click a design’s star to add it here.",
                    ),
                    _ => tr(
                        lang,
                        "Импортируйте картинку или сохраните свой проект как пресет.",
                        "Import artwork or save a project as a preset.",
                    ),
                }
            };
            ui.colored_label(MUTED, message);
            if ui.button(tr(lang, "Все дизайны", "All designs")).clicked() {
                self.library.select(Category::All);
            }
        }
        let columns = ((ui.available_width() + 10.0) / 202.0)
            .floor()
            .clamp(1.0, 7.0) as usize;
        for row in self.library.results.chunks(columns) {
            ui.columns(columns, |cols| {
                for (col, design) in cols.iter_mut().zip(row) {
                    if let Some(clicked) = self.design_card(col, *design, jump_to_paint) {
                        action = Some(clicked);
                    }
                }
            });
        }
        if let Some(design) = self.library.preview {
            action = self.large_preview(ui.ctx(), design, jump_to_paint);
        }
        let Some(action) = action else { return };
        match action {
            Action::Preview(design) => {
                self.library.preview = Some(design);
                ui.ctx().request_repaint();
            }
            Action::Favorite(design) => {
                if let Err(error) = self.library.store.toggle(design) {
                    self.fail(format!(
                        "{}: {error}",
                        tr(
                            lang,
                            "Не удалось изменить избранное",
                            "Could not update favorites"
                        )
                    ));
                }
                self.library.refresh = true;
            }
            Action::ExportPack(index) => {
                self.export_custom_pack(index);
            }
            Action::CopySnippet(index) => {
                let snippet = custom_catalog_snippet(&self.library.store.items.custom[index].title);
                ui.ctx().copy_text(snippet);
                self.tell(tr(
                    lang,
                    "JSON для каталога скопирован в буфер обмена.",
                    "Catalog JSON snippet copied to clipboard.",
                ));
            }
            Action::Use(_) | Action::Close => {
                self.library.preview = None;
                self.library.large = None;
                if let Action::Use(design) = action {
                    match design {
                        Design::Builtin(p) => self.apply_preset(p, jump_to_paint),
                        Design::Custom(index) => match self.library.store.pack_path(index) {
                            Ok(path) => self.ask_replace(Replace::Open(path), ui.ctx()),
                            Err(error) => self.fail(format!(
                                "{}: {error}",
                                tr(lang, "Не удалось открыть дизайн", "Could not open design")
                            )),
                        },
                    }
                }
            }
        }
    }

    fn render_kits(&mut self, ui: &mut Ui, kits: &[&'static PresetKit], jump_to_paint: bool) {
        let lang = self.prefs.lang;
        let columns = ((ui.available_width() + 10.0) / 280.0)
            .floor()
            .clamp(1.0, 4.0) as usize;
        let mut selected_kit: Option<(&'static PresetKit, bool)> = None;
        for row in kits.chunks(columns) {
            ui.columns(columns, |cols| {
                for (col, kit) in cols.iter_mut().zip(row) {
                    widgets::card(col, |ui| {
                        let title = tr(lang, kit.title.0, kit.title.1);
                        let desc = tr(lang, kit.description.0, kit.description.1);
                        ui.horizontal(|ui| {
                            let thumb_count = kit.layers.len().min(4);
                            let avail = ui.available_width();
                            let side = ((avail - (thumb_count.saturating_sub(1) as f32) * 6.0)
                                / thumb_count.max(1) as f32)
                                .clamp(40.0, 68.0);
                            for (idx, layer) in kit.layers.iter().take(4).enumerate() {
                                let key = format!("kit-{}-{idx}", kit.id);
                                let (frame, _) =
                                    ui.allocate_exact_size(vec2(side, side), Sense::hover());
                                if ui.is_rect_visible(frame) {
                                    if let Some(tex) = cached_thumbnail(ui.ctx(), &key, || {
                                        let image = art::decode(layer.bytes).ok()?;
                                        Some(if image.width().max(image.height()) > 128 {
                                            store::thumbnail(&image, 128)
                                        } else {
                                            image
                                        })
                                    }) {
                                        paint_image(ui, frame, &tex, PAPER);
                                    } else {
                                        ui.painter().rect_filled(frame, 6, BASE);
                                    }
                                }
                            }
                        });
                        ui.add_space(4.0);
                        ui.add(egui::Label::new(RichText::new(title).strong()).truncate())
                            .on_hover_text(title);
                        ui.small(
                            RichText::new(format!(
                                "{} {} · {}",
                                kit.layers.len(),
                                tr(lang, "слоёв", "layers"),
                                tr(lang, "Манекен", "Mannequin")
                            ))
                            .color(MUTED),
                        );
                        ui.add(
                            egui::Label::new(RichText::new(desc).small().color(MUTED)).truncate(),
                        )
                        .on_hover_text(desc);
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            if jump_to_paint {
                                if widgets::action(
                                    ui,
                                    tr(lang, "Применить и нанести", "Apply & Paint"),
                                )
                                .clicked()
                                {
                                    selected_kit = Some((*kit, true));
                                }
                            } else {
                                if widgets::action(ui, tr(lang, "В редактор", "Open in Editor"))
                                    .clicked()
                                {
                                    selected_kit = Some((*kit, false));
                                }
                                if ui.button(tr(lang, "Нанести", "Paint")).clicked() {
                                    selected_kit = Some((*kit, true));
                                }
                            }
                        });
                    });
                }
            });
        }
        if let Some((kit, to_paint)) = selected_kit {
            self.apply_kit(kit, to_paint);
        }
    }
}

fn matching_kits(query: &str) -> Vec<&'static PresetKit> {
    let trimmed = query.trim().to_lowercase();
    if trimmed.is_empty() {
        return KITS.iter().collect();
    }
    KITS.iter()
        .filter(|kit| {
            let mut searchable = format!(
                "{} {} {} {} Комплекты Kits Манекен Mannequin",
                kit.title.0, kit.title.1, kit.description.0, kit.description.1
            );
            for layer in kit.layers {
                searchable.push(' ');
                searchable.push_str(layer.name.0);
                searchable.push(' ');
                searchable.push_str(layer.name.1);
            }
            let lower = searchable.to_lowercase();
            trimmed.split_whitespace().all(|word| lower.contains(word))
        })
        .collect()
}
