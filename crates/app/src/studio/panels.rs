mod utility;

use eframe::egui::{self, RichText, Ui};
use wipeink_core::{
    art, body,
    creative::{TextAlign, render_text_art},
};

use super::{
    EXAMPLES, Page, Replace, Studio, has_opaque_background,
    i18n::{Lang, tr},
    is_camo_name,
};
use crate::widgets::{self, ACCENT, MUTED, SUCCESS, WARN};

impl Studio {
    fn layer_picker(&mut self, ui: &mut Ui) {
        let lang = self.prefs.lang;
        let count = self.project.layers.len();
        if count == 0 {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            let mut selected = self.selected;
            egui::ComboBox::from_id_salt("project-layer")
                .selected_text(format!(
                    "{:02}  {}",
                    selected + 1,
                    self.project.assets[self.project.layers[selected].asset].name
                ))
                .show_ui(ui, |ui| {
                    for (index, layer) in self.project.layers.iter().enumerate().rev() {
                        ui.selectable_value(
                            &mut selected,
                            index,
                            format!(
                                "{:02}  {}",
                                index + 1,
                                self.project.assets[layer.asset].name,
                            ),
                        );
                    }
                });
            self.select_layer(selected);
            if ui.button(tr(lang, "Дублировать", "Duplicate")).clicked() {
                self.duplicate_layer();
            }
            if count > 1 {
                for (shift, title) in [
                    (-1isize, tr(lang, "Вниз", "Down")),
                    (1, tr(lang, "Вверх", "Up")),
                ] {
                    let other = self
                        .selected
                        .checked_add_signed(shift)
                        .filter(|index| *index < count);
                    if ui
                        .add_enabled(other.is_some(), egui::Button::new(title))
                        .clicked()
                        && let Some(other) = other
                    {
                        self.checkpoint();
                        self.project.layers.swap(self.selected, other);
                        self.selected = other;
                        self.changed();
                    }
                }
            }
            if ui
                .button(tr(lang, "Удалить слой", "Remove layer"))
                .clicked()
            {
                self.remove_layer();
            }
            ui.label(
                RichText::new(format!(
                    "{count} {}",
                    tr(
                        lang,
                        if count == 1 { "слой" } else { "слоёв" },
                        if count == 1 { "layer" } else { "layers" }
                    )
                ))
                .color(MUTED),
            );
        });
    }

    pub(super) fn designer(&mut self, ui: &mut Ui) {
        let lang = self.prefs.lang;
        let ctx = ui.ctx().clone();

        if self.project.layers.is_empty() {
            widgets::heading(
                ui,
                tr(lang, "ШАГ 1 / ЭСКИЗ", "STEP 1 / SKETCH"),
                tr(
                    lang,
                    "Загрузите эскиз татуировки",
                    "Load your tattoo sketch",
                ),
                tr(
                    lang,
                    "Перетащите PNG, JPG, WebP, BMP или SVG сюда, вставьте из буфера обмена или выберите готовый шаблон.",
                    "Drag & drop PNG, JPG, WebP, BMP, or SVG here, paste from clipboard, or pick a built-in design.",
                ),
            );
            widgets::card(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if widgets::action(ui, tr(lang, "📂 Выбрать картинку", "📂 Import artwork"))
                        .clicked()
                    {
                        self.choose_art(&ctx);
                    }
                    if ui
                        .button(tr(lang, "📋 Вставить из буфера", "📋 Paste clipboard"))
                        .clicked()
                    {
                        self.import_paste();
                    }
                    if ui
                        .button(tr(lang, "📁 Открыть проект (.wipeink)", "📁 Open project"))
                        .clicked()
                    {
                        self.choose_open(&ctx);
                    }
                    if let Some(path) = self.local.recovery().filter(|p| p.is_file())
                        && ui
                            .button(tr(lang, "♻ Восстановить черновик", "♻ Recover draft"))
                            .clicked()
                    {
                        self.ask_replace(Replace::Recover(path), &ctx);
                    }
                });
            });
            ui.add_space(6.0);
            self.text_studio_section(ui);
            ui.add_space(10.0);
            widgets::eyebrow(
                ui,
                tr(lang, "ГОТОВЫЕ ЭСКИЗЫ И ШАБЛОНЫ", "BUILT-IN TATTOO PRESETS"),
            );
            self.preset_gallery(ui, false);
            return;
        }

        // Top action row when artwork is loaded
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(tr(lang, "🎨 Подготовка эскиза", "🎨 Sketch Editor"))
                    .size(22.0)
                    .strong(),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::action(ui, tr(lang, "Далее: Нанесение →", "Next: Paint →")).clicked()
                {
                    self.page = Page::Paint;
                }
            });
        });
        self.layer_picker(ui);
        if self.project.layers.is_empty() {
            return;
        }

        // Direct 1-click opaque background warning (skip intentional edge-to-edge camo fills)
        let layer_idx = self.selected;
        let show_bg_warn = self.project.layers.get(layer_idx).is_some_and(|layer| {
            let asset = &self.project.assets[layer.asset];
            !layer.settings.remove_background
                && !is_camo_name(&asset.name)
                && has_opaque_background(&asset.image)
        });
        if show_bg_warn {
            widgets::card(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "⚠ У картинки замечен сплошной фон по краям: лучше убрать, чтобы не закрасить лишнее.",
                            "⚠ Solid background detected around artwork edges: remove it for clean tattoo edges.",
                        ))
                        .color(WARN)
                        .size(13.5),
                    );
                    if widgets::action(ui, tr(lang, "✂ Убрать фон", "✂ Remove background"))
                        .clicked()
                    {
                        self.checkpoint();
                        self.project.layers[layer_idx].settings.remove_background = true;
                        self.changed();
                    }
                });
            });
        }

        let mut settings = self.project.layers[self.selected].settings.clone();
        let width = ((ui.available_width() - 13.0) / 2.0).max(160.0);
        let height = (ui.clip_rect().bottom() - ui.cursor().top() - 280.0)
            .clamp(170.0, (width * 0.78).clamp(200.0, 360.0));
        let mut mask_point = None;
        let mut began = false;
        let mut ended = false;
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                widgets::eyebrow(ui, tr(lang, "ОРИГИНАЛ", "ORIGINAL"));
                widgets::preview(
                    ui,
                    self.textures.original.as_ref(),
                    egui::vec2(width, height),
                    tr(lang, "Загрузка…", "Preparing…"),
                    egui::Sense::hover(),
                );
            });
            ui.vertical(|ui| {
                widgets::eyebrow(
                    ui,
                    tr(lang, "РЕЗУЛЬТАТ (ПАЛИТРА RUST)", "PROCESSED PREVIEW"),
                );
                let sense = if self.mask_enabled {
                    egui::Sense::click_and_drag()
                } else {
                    egui::Sense::hover()
                };
                let (response, rect) = widgets::preview(
                    ui,
                    self.textures.processed.as_ref(),
                    egui::vec2(width, height),
                    tr(lang, "Обработка…", "Preparing preview…"),
                    sense,
                );
                if self.mask_enabled && self.textures.processed.is_some() {
                    began = response.drag_started() || response.clicked();
                    ended = response.drag_stopped() || response.clicked();
                    if (response.dragged() || response.clicked())
                        && let Some(pos) = response
                            .interact_pointer_pos()
                            .filter(|pos| rect.contains(*pos))
                    {
                        mask_point = Some([
                            (pos.x - rect.min.x) / rect.width(),
                            (pos.y - rect.min.y) / rect.height(),
                        ]);
                    }
                    if let Some(pos) = response.hover_pos().filter(|pos| rect.contains(*pos)) {
                        ui.painter().circle_stroke(
                            pos,
                            self.mask_size * rect.width().min(rect.height()),
                            egui::Stroke::new(1.0, ACCENT),
                        );
                    }
                }
            });
        });

        let mut modified_by_mask = false;
        if began {
            self.last_mask = None;
        }
        if let Some(point) = mask_point {
            let mask_total: usize = self
                .project
                .layers
                .iter()
                .map(|layer| layer.settings.mask.len())
                .sum();
            let capacity = (32_768usize.saturating_sub(mask_total) + settings.mask.len())
                .min(art::MAX_MASK_STROKES);
            let last = self.last_mask.unwrap_or(point);
            let dx: f32 = point[0] - last[0];
            let dy: f32 = point[1] - last[1];
            let steps = ((dx.hypot(dy) / (self.mask_size * 0.55)).ceil() as usize).clamp(1, 64);
            if capacity > 0 && (self.last_mask.is_none() || dx.hypot(dy) >= self.mask_size * 0.2) {
                for i in 1..=steps {
                    if settings.mask.len() == capacity {
                        settings.mask.remove(0);
                    }
                    let t = i as f32 / steps as f32;
                    settings.mask.push(art::MaskStroke {
                        x: last[0] + dx * t,
                        y: last[1] + dy * t,
                        radius: self.mask_size,
                        erase: self.mask_erase,
                    });
                }
                self.last_mask = Some(point);
                modified_by_mask = true;
            }
        }
        if ended {
            self.last_mask = None;
        }

        let mut dragged = false;
        let mut drag_ended = ended;
        let mut dither = self.project.dither;
        widgets::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let bg_btn = egui::Button::selectable(
                    settings.remove_background,
                    tr(lang, "✂ Убрать фон", "✂ Remove background"),
                );
                if ui
                    .add(bg_btn)
                    .on_hover_text(tr(
                        lang,
                        "Автоматически удаляет однотонный фон по краям картинки",
                        "Removes contiguous background color near image edges",
                    ))
                    .clicked()
                {
                    settings.remove_background = !settings.remove_background;
                }
                if ui
                    .button(tr(lang, "↻ Поворот 90°", "↻ Rotate 90°"))
                    .clicked()
                {
                    settings.rotation = (settings.rotation + 1) % 4;
                }
                ui.checkbox(&mut settings.mirror, tr(lang, "⇄ Отразить", "⇄ Mirror"));
                ui.checkbox(&mut settings.invert, tr(lang, "◐ Инверсия", "◐ Invert"));
                ui.checkbox(&mut dither, tr(lang, "Дизеринг", "Dither"));
                if ui
                    .button(tr(lang, "⬛ Ч/Б тату", "⬛ Black & Grey"))
                    .on_hover_text(tr(
                        lang,
                        "Чёрно-белый контрастный режим для наколки",
                        "Crisp black-and-grey tattoo contrast preset",
                    ))
                    .clicked()
                {
                    settings.saturation = -1.0;
                    settings.contrast = settings.contrast.max(0.25);
                }
                if ui
                    .button(tr(lang, "🖋 Трафарет", "🖋 Stencil"))
                    .on_hover_text(tr(
                        lang,
                        "Выделить контуры как чёткий трафарет для быстрой набивки",
                        "Convert artwork to crisp outline stencil",
                    ))
                    .clicked()
                {
                    settings.style = art::Style::FineLine;
                    settings.filter = art::Filter::Outline;
                    settings.contrast = settings.contrast.max(0.3);
                }
                egui::ComboBox::from_id_salt("style")
                    .selected_text(settings.style.label())
                    .show_ui(ui, |ui| {
                        for style in art::Style::ALL {
                            ui.selectable_value(&mut settings.style, style, style.label());
                        }
                    });
                egui::ComboBox::from_id_salt("filter")
                    .selected_text(settings.filter.label())
                    .show_ui(ui, |ui| {
                        for filter in art::Filter::ALL {
                            ui.selectable_value(&mut settings.filter, filter, filter.label());
                        }
                    });
            });

            ui.columns(2, |cols| {
                for (column, responses) in [
                    (
                        0,
                        [
                            (
                                tr(lang, "Яркость", "Brightness"),
                                &mut settings.brightness,
                                -1.0..=1.0,
                            ),
                            (
                                tr(lang, "Контраст", "Contrast"),
                                &mut settings.contrast,
                                -1.0..=1.0,
                            ),
                            (
                                tr(lang, "Насыщенность", "Saturation"),
                                &mut settings.saturation,
                                -1.0..=1.0,
                            ),
                        ],
                    ),
                    (
                        1,
                        [
                            (
                                tr(lang, "Резкость", "Sharpness"),
                                &mut settings.sharpness,
                                0.0..=1.0,
                            ),
                            (
                                tr(lang, "Порог", "Threshold"),
                                &mut settings.threshold,
                                0.0..=1.0,
                            ),
                            (
                                tr(lang, "Масштаб", "Size"),
                                &mut settings.resize,
                                0.05..=1.0,
                            ),
                        ],
                    ),
                ] {
                    for (label, value, range) in responses {
                        let response =
                            cols[column].add(egui::Slider::new(value, range).text(label));
                        dragged |= response.dragged();
                        drag_ended |= response.drag_stopped();
                    }
                }
            });

            ui.horizontal_wrapped(|ui| {
                if ui
                    .button(tr(lang, "Сбросить правки", "Reset edits"))
                    .clicked()
                {
                    settings = art::Adjustments::default();
                }
                ui.collapsing(
                    tr(
                        lang,
                        "Обрезка (Crop) и ручная ластик-маска",
                        "Crop and manual alpha mask",
                    ),
                    |ui| {
                        let left_limit = (settings.crop[2] - 0.01).max(0.0);
                        let top_limit = (settings.crop[3] - 0.01).max(0.0);
                        let right_limit = (settings.crop[0] + 0.01).min(1.0);
                        let bottom_limit = (settings.crop[1] + 0.01).min(1.0);
                        for (index, label, range) in [
                            (0, tr(lang, "Слева", "Left"), 0.0..=left_limit),
                            (1, tr(lang, "Сверху", "Top"), 0.0..=top_limit),
                            (2, tr(lang, "Справа", "Right"), right_limit..=1.0),
                            (3, tr(lang, "Снизу", "Bottom"), bottom_limit..=1.0),
                        ] {
                            let response = ui.add(
                                egui::Slider::new(&mut settings.crop[index], range).text(label),
                            );
                            dragged |= response.dragged();
                            drag_ended |= response.drag_stopped();
                        }
                        ui.horizontal_wrapped(|ui| {
                            ui.checkbox(
                                &mut self.mask_enabled,
                                tr(
                                    lang,
                                    "Рисовать маску по превью справа",
                                    "Paint mask on preview",
                                ),
                            );
                            if self.mask_enabled {
                                ui.selectable_value(
                                    &mut self.mask_erase,
                                    true,
                                    tr(lang, "Стереть", "Erase"),
                                );
                                ui.selectable_value(
                                    &mut self.mask_erase,
                                    false,
                                    tr(lang, "Вернуть", "Restore"),
                                );
                                ui.add(
                                    egui::Slider::new(&mut self.mask_size, 0.006..=0.25).text(tr(
                                        lang,
                                        "Радиус",
                                        "Radius",
                                    )),
                                );
                            }
                            if ui
                                .button(tr(lang, "Очистить маску", "Clear mask"))
                                .clicked()
                            {
                                settings.mask.clear();
                            }
                        });
                    },
                );
            });
        });

        if dither != self.project.dither {
            self.checkpoint();
            self.project.dither = dither;
            self.external_paint.profile.dither = dither;
            self.external_paint.profile.save();
            self.changed();
        }
        if self.project.layers[self.selected].settings != settings {
            if dragged || (modified_by_mask && !ended) {
                if self.drag_checkpoint.is_none() {
                    self.drag_checkpoint = Some(self.project.clone());
                }
            } else if self.drag_checkpoint.is_none() {
                self.checkpoint();
            }
            self.project.layers[self.selected].settings = settings;
            self.changed();
        }
        if drag_ended && let Some(snapshot) = self.drag_checkpoint.take() {
            self.push_undo(snapshot);
        }

        self.text_studio_section(ui);

        // Optional stroke count badge
        if let Some(Ok(plan)) = self.rendered.as_ref().map(|r| &r.plan) {
            ui.small(
                RichText::new(format!(
                    "{}: {} {}",
                    tr(lang, "Предварительная оценка", "Estimated plan"),
                    plan.strokes.len(),
                    tr(lang, "штрихов", "strokes")
                ))
                .color(SUCCESS),
            );
        }
    }

    pub(super) fn example_texture(
        &self,
        ctx: &egui::Context,
        index: usize,
        bytes: &[u8],
    ) -> Option<egui::TextureHandle> {
        let key = egui::Id::unique(("built-in-artwork", index));
        if let Some(texture) = ctx.data(|data| data.get_temp(key)) {
            return Some(texture);
        }
        let image = art::decode(bytes).ok()?;
        let thumb = image::imageops::thumbnail(&image, 110, 110);
        let texture = widgets::upload(ctx, EXAMPLES[index].0, &thumb);
        ctx.data_mut(|data| data.insert_temp(key, texture.clone()));
        Some(texture)
    }

    pub(super) fn preset_gallery(&mut self, ui: &mut Ui, jump_to_paint: bool) {
        let lang = self.prefs.lang;
        let mut chosen = None;
        let cols = if ui.available_width() >= 960.0 {
            4
        } else if ui.available_width() >= 640.0 {
            3
        } else {
            2
        };
        for row in EXAMPLES.chunks(cols) {
            let n = row.len();
            ui.columns(cols, |col_uis| {
                for (offset, &(name_ru, name_en, desc_ru, bytes)) in row.iter().enumerate() {
                    let index = EXAMPLES
                        .iter()
                        .position(|item| item.0 == name_ru)
                        .unwrap_or(offset);
                    let title = tr(lang, name_ru, name_en);
                    let desc = match (index, lang) {
                        (0, Lang::En) => "Classic 8-pointed beveled star.",
                        (1, Lang::En) => "Three orthodox domes with crosses.",
                        (2, Lang::En) => "Crisp radial elbow/shoulder web.",
                        (3, Lang::En) => "Traditional dagger & crimson rose.",
                        (4, Lang::En) => "Seamless woodland camo for full-body fill.",
                        (5, Lang::En) => "Angular snow-biome winter camo.",
                        (6, Lang::En) => "Seamless sand-and-brown desert camo.",
                        (7, Lang::En) => "Dark charcoal stealth camo for night raids.",
                        (8, Lang::En) => "Warm, bold mountain crest.",
                        (9, Lang::En) => "Fine linework with a rust accent.",
                        (10, Lang::En) => "High-contrast geometric compass.",
                        _ => desc_ru,
                    };
                    widgets::card(&mut col_uis[offset], |ui| {
                        ui.horizontal(|ui| {
                            if let Some(texture) = self.example_texture(ui.ctx(), index, bytes) {
                                widgets::preview(
                                    ui,
                                    Some(&texture),
                                    egui::vec2(58.0, 58.0),
                                    "",
                                    egui::Sense::hover(),
                                );
                            }
                            ui.vertical(|ui| {
                                ui.strong(title);
                                ui.small(RichText::new(desc).color(MUTED));
                                if ui.button(tr(lang, "Выбрать", "Use")).clicked() {
                                    chosen = Some((title, bytes));
                                }
                            });
                        });
                    });
                }
                for empty in &mut col_uis[n..] {
                    empty.add_space(1.0);
                }
            });
        }
        if let Some((name, bytes)) = chosen {
            self.apply_preset_by_bytes(ui.ctx(), name, bytes, jump_to_paint);
        }
    }

    pub(super) fn apply_preset_by_bytes(
        &mut self,
        ctx: &egui::Context,
        name: &str,
        bytes: &[u8],
        jump_to_paint: bool,
    ) {
        match art::decode(bytes) {
            Ok(image) => {
                self.add_art(name.to_owned(), image, art::Style::FullColor);
                #[cfg(windows)]
                if is_camo_name(name) {
                    self.external_paint.profile.tile_repeat =
                        self.external_paint.profile.tile_repeat.max(2);
                    self.external_paint.profile.body_mask = true;
                    if self.external_paint.attached.is_some() {
                        self.external_paint
                            .place_canvas_on_zone(wipeink_core::vision::BodyZone::FullBody);
                    }
                    self.external_paint.refresh_body_mask(ctx);
                    self.external_paint.profile.save();
                }
                if jump_to_paint {
                    self.page = Page::Paint;
                }
            }
            Err(error) => self.fail(format!("Decode error: {error}")),
        }
    }

    pub(super) fn body_mannequin_section(&mut self, ui: &mut Ui) {
        let lang = self.prefs.lang;
        let mut view = self.project.view;
        ui.horizontal_wrapped(|ui| {
            for item in body::View::ALL {
                ui.selectable_value(&mut view, item, item.label());
            }
        });
        if view != self.project.view {
            self.checkpoint();
            self.project.view = view;
            self.changed();
        }
        let view_width = (ui.available_width() * 0.45).clamp(200.0, 340.0);
        let view_height = 300.0;
        let mut placement = self
            .project
            .layers
            .get(self.selected)
            .map(|layer| layer.placement.clone());
        let mut selected_region = None;
        let mut dragging = false;
        let mut drag_ended = false;
        ui.horizontal_top(|ui| {
            let (response, rect) = widgets::preview(
                ui,
                self.textures.body.as_ref(),
                egui::vec2(view_width, view_height),
                "...",
                egui::Sense::click(),
            );
            if !self.rendering
                && let Some(pos) = response.hover_pos().filter(|pos| rect.contains(*pos))
            {
                let x = (((pos.x - rect.min.x) / rect.width()) * body::WIDTH as f32) as u32;
                let y = (((pos.y - rect.min.y) / rect.height()) * body::HEIGHT as f32) as u32;
                if let Some(region) = body::region_at(view, x, y)
                    && response.clicked()
                {
                    selected_region = Some(region);
                }
            }
            ui.vertical(|ui| {
                if let Some(placement) = &mut placement {
                    egui::ComboBox::from_id_salt("region-opt")
                        .selected_text(placement.region.label())
                        .show_ui(ui, |ui| {
                            for region in body::Region::ALL
                                .into_iter()
                                .filter(|region| region.visible_in(view))
                            {
                                ui.selectable_value(&mut placement.region, region, region.label());
                            }
                        });
                    let [x, y] = &mut placement.offset;
                    for (value, range, label) in [
                        (
                            &mut placement.scale,
                            0.1..=3.0,
                            tr(lang, "Масштаб", "Scale"),
                        ),
                        (
                            &mut placement.rotation,
                            -180.0..=180.0,
                            tr(lang, "Поворот", "Rotation"),
                        ),
                        (x, -1.0..=1.0, "X"),
                        (y, -1.0..=1.0, "Y"),
                    ] {
                        let response = ui.add(egui::Slider::new(value, range).text(label));
                        dragging |= response.dragged();
                        drag_ended |= response.drag_stopped();
                    }
                    ui.checkbox(&mut placement.mirror, tr(lang, "Отразить", "Mirror"));
                }
            });
        });
        if let Some(mut placement) = placement {
            if let Some(region) = selected_region {
                placement.region = region;
            }
            if self
                .project
                .layers
                .get(self.selected)
                .is_some_and(|layer| layer.placement != placement)
            {
                if dragging {
                    if self.drag_checkpoint.is_none() {
                        self.drag_checkpoint = Some(self.project.clone());
                    }
                } else if self.drag_checkpoint.is_none() {
                    self.checkpoint();
                }
                self.project.layers[self.selected].placement = placement;
                self.changed();
            }
        }
        if drag_ended && let Some(snapshot) = self.drag_checkpoint.take() {
            self.push_undo(snapshot);
        }
    }

    fn text_studio_section(&mut self, ui: &mut Ui) {
        let lang = self.prefs.lang;
        #[derive(Clone, Copy)]
        enum TextAction {
            ReplaceSketch,
            AddLayer,
        }
        let mut pending: Option<TextAction> = None;
        let has_layers = !self.project.layers.is_empty();
        widgets::card(ui, |ui| {
            egui::CollapsingHeader::new(tr(lang, "Aa Текст / Тег клана", "Aa Text & Clan Tag"))
                .id_salt("text-studio-panel")
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut self.text_spec.text)
                            .desired_rows(2)
                            .desired_width(f32::INFINITY)
                            .hint_text("[CLAN] RUST"),
                    );
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr(lang, "Шрифт:", "Font:"));
                        egui::ComboBox::from_id_salt("text-studio-font")
                            .selected_text(&self.text_spec.font_family)
                            .show_ui(ui, |ui| {
                                for font in ["Segoe UI", "Arial", "Impact", "Consolas", "Tahoma"] {
                                    if ui
                                        .selectable_label(self.text_spec.font_family == font, font)
                                        .clicked()
                                    {
                                        self.text_spec.font_family = font.to_owned();
                                    }
                                }
                            });
                        ui.add(
                            egui::Slider::new(&mut self.text_spec.font_size_px, 24.0..=220.0)
                                .integer()
                                .suffix(" px")
                                .text(tr(lang, "Размер", "Size")),
                        );
                        ui.checkbox(&mut self.text_spec.bold, tr(lang, "Жирный", "Bold"));
                        ui.label(tr(lang, "Выравнивание:", "Align:"));
                        ui.selectable_value(&mut self.text_spec.align, TextAlign::Left, "L");
                        ui.selectable_value(&mut self.text_spec.align, TextAlign::Center, "C");
                        ui.selectable_value(&mut self.text_spec.align, TextAlign::Right, "R");
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr(lang, "Цвет текста:", "Text:"));
                        let mut fill_rgb = [
                            self.text_spec.fill_rgba[0],
                            self.text_spec.fill_rgba[1],
                            self.text_spec.fill_rgba[2],
                        ];
                        if ui.color_edit_button_srgb(&mut fill_rgb).changed() {
                            self.text_spec.fill_rgba = [fill_rgb[0], fill_rgb[1], fill_rgb[2], 255];
                        }
                        ui.label(tr(lang, "Обводка:", "Outline:"));
                        let mut outline_rgb = [
                            self.text_spec.outline_rgba[0],
                            self.text_spec.outline_rgba[1],
                            self.text_spec.outline_rgba[2],
                        ];
                        if ui.color_edit_button_srgb(&mut outline_rgb).changed() {
                            self.text_spec.outline_rgba =
                                [outline_rgb[0], outline_rgb[1], outline_rgb[2], 255];
                        }
                        ui.add(
                            egui::Slider::new(&mut self.text_spec.outline_width, 0.0..=12.0)
                                .fixed_decimals(1)
                                .suffix(" px"),
                        );
                        ui.checkbox(&mut self.text_spec.shadow, tr(lang, "Тень", "Shadow"));
                        if widgets::action(
                            ui,
                            tr(lang, "✨ Сделать эскизом", "✨ Make Text Sketch"),
                        )
                        .clicked()
                        {
                            pending = Some(TextAction::ReplaceSketch);
                        }
                        if has_layers
                            && ui
                                .button(tr(lang, "➕ Добавить слоем", "➕ Add Layer"))
                                .clicked()
                        {
                            pending = Some(TextAction::AddLayer);
                        }
                    });
                });
        });
        if let Some(action) = pending {
            match render_text_art(&self.text_spec) {
                Ok(img) if img.width() > 0 && img.height() > 0 => {
                    let first_line = self
                        .text_spec
                        .text
                        .lines()
                        .map(str::trim)
                        .find(|l| !l.is_empty())
                        .unwrap_or("Text");
                    let name: String = first_line.chars().take(24).collect();
                    match action {
                        TextAction::ReplaceSketch => {
                            self.set_standalone_sketch(name, img, art::Style::FullColor);
                        }
                        TextAction::AddLayer => {
                            self.add_art(name, img, art::Style::FullColor);
                        }
                    }
                }
                Ok(_) => {
                    self.fail(tr(
                        lang,
                        "Введите текст для создания эскиза.",
                        "Enter text to generate artwork.",
                    ));
                }
                Err(err) => {
                    self.fail(format!(
                        "{}: {err}",
                        tr(lang, "Ошибка рендера текста", "Text render error")
                    ));
                }
            }
        }
    }
}
