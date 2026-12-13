use std::ops::RangeInclusive;

use eframe::egui::{self, RichText, Ui};
use wipeink_core::{
    art, body,
    project::{self, Layer, Source},
};

use super::super::{has_opaque_background, i18n::Lang, is_camo_name};
use super::{Inspector, Studio, tr};
use crate::widgets::{self, MUTED, WARN};

pub(super) fn mirrored_placement(placement: &body::Placement) -> body::Placement {
    let mut mirrored = placement.clone();
    mirrored.region = placement.region.mirrored();
    mirrored.mirror = !placement.mirror;
    mirrored.offset[0] = -placement.offset[0];
    mirrored
}

pub(super) fn sync_mirrored_partner_in_layers(
    layers: &mut [Layer],
    source: Source,
    index: usize,
) -> bool {
    let Some(src) = layers.get(index) else {
        return false;
    };
    let src_asset = src.asset;
    let src_placement = src.placement.clone();
    let target_region = if source == Source::Mannequin {
        src_placement.region.mirrored()
    } else {
        src_placement.region
    };
    let require_opposite_mirror =
        source != Source::Mannequin || target_region == src_placement.region;
    let Some(partner) = layers.iter_mut().enumerate().find_map(|(i, layer)| {
        (i != index
            && !layer.locked
            && layer.asset == src_asset
            && (source != Source::Mannequin || layer.placement.region == target_region)
            && (!require_opposite_mirror || layer.placement.mirror != src_placement.mirror))
            .then_some(layer)
    }) else {
        return false;
    };
    partner.placement = body::Placement {
        region: if source == Source::Mannequin {
            target_region
        } else {
            partner.placement.region
        },
        scale: src_placement.scale,
        rotation: -src_placement.rotation,
        offset: [-src_placement.offset[0], src_placement.offset[1]],
        mirror: !src_placement.mirror,
        mode: src_placement.mode,
    };
    true
}

fn slider(ui: &mut Ui, label: &str, value: &mut f32, range: RangeInclusive<f32>) {
    ui.add(
        egui::Slider::new(value, range)
            .clamping(egui::SliderClamping::Edits)
            .max_decimals(3)
            .text(label),
    )
    .on_hover_text(label);
}

fn style_label(lang: Lang, style: art::Style) -> &'static str {
    use art::Style::*;
    tr(
        lang,
        match style {
            Blackwork => "Блэкворк",
            FineLine => "Тонкие линии",
            Tribal => "Трайбл",
            Dotwork => "Дотворк",
            Traditional => "Традиционный",
            PixelArt => "Пиксельный",
            Grayscale => "Оттенки серого",
            FullColor => "Полноцветный",
            HighContrast => "Контрастный",
            Custom => "Свой стиль",
        },
        style.label(),
    )
}

fn filter_label(lang: Lang, filter: art::Filter) -> &'static str {
    use art::Filter::*;
    tr(
        lang,
        match filter {
            None => "Без фильтра",
            Threshold => "Порог",
            Edges => "Выделение границ",
            Posterize => "Постеризация",
            Outline => "Выделение контуров",
            Simplify => "Упрощение форм",
        },
        filter.label(),
    )
}

fn region_label(lang: Lang, region: body::Region) -> &'static str {
    use body::Region::*;
    tr(
        lang,
        match region {
            Head => "Голова",
            Neck => "Шея",
            Chest => "Грудь",
            Abdomen => "Живот",
            UpperBack => "Верх спины",
            LowerBack => "Поясница",
            LeftFlank => "Левый бок",
            RightFlank => "Правый бок",
            Hips => "Таз",
            LeftShoulder => "Левое плечо",
            RightShoulder => "Правое плечо",
            LeftUpperArm => "Левый бицепс",
            RightUpperArm => "Правый бицепс",
            LeftForearm => "Левое предплечье",
            RightForearm => "Правое предплечье",
            LeftHand => "Левая кисть",
            RightHand => "Правая кисть",
            LeftThigh => "Левое бедро",
            RightThigh => "Правое бедро",
            LeftCalf => "Левая голень",
            RightCalf => "Правая голень",
            LeftFoot => "Левая стопа",
            RightFoot => "Правая стопа",
        },
        region.label(),
    )
}

fn mode_label(lang: Lang, mode: body::Mode) -> &'static str {
    tr(
        lang,
        match mode {
            body::Mode::Fit => "Вписать",
            body::Mode::Fill => "Заполнить",
            body::Mode::Tile => "Повторить",
            body::Mode::Solid => "Сплошной цвет",
            body::Mode::Gradient => "Градиент",
        },
        mode.label(),
    )
}

impl Studio {
    pub(super) fn inspector(&mut self, ui: &mut Ui) {
        let lang = self.prefs.lang;
        widgets::card(ui, |ui| self.layer_stack(ui));
        if self.project.layers.is_empty() {
            return;
        }
        widgets::card(ui, |ui| {
            widgets::eyebrow(ui, tr(lang, "СВОЙСТВА", "PROPERTIES"));
            ui.horizontal_wrapped(|ui| {
                for (tab, label) in [
                    (Inspector::Tone, tr(lang, "Цвет", "Color")),
                    (Inspector::Crop, tr(lang, "Обрезка", "Crop")),
                    (Inspector::Layout, tr(lang, "Позиция", "Position")),
                ] {
                    if ui
                        .selectable_value(&mut self.editor.inspector, tab, label)
                        .clicked()
                    {
                        self.mask_enabled = false;
                        self.editor.compare = false;
                    }
                }
            });
            if self.project.layers[self.project.selected].locked {
                ui.colored_label(
                    WARN,
                    tr(
                        lang,
                        "Слой заблокирован. Нажмите на замок в списке слоёв.",
                        "Layer locked. Click its padlock in the layer list to edit.",
                    ),
                );
            } else {
                ui.spacing_mut().slider_width = (ui.available_width() - 166.0).clamp(62.0, 180.0);
                match self.editor.inspector {
                    Inspector::Tone | Inspector::Crop => self.image_controls(ui),
                    Inspector::Layout if self.project.source == Source::Selected => {
                        ui.small(
                            RichText::new(tr(
                                lang,
                                "Отдельный эскиз экспортируется без размещения.",
                                "The standalone sketch is exported without layout transforms.",
                            ))
                            .color(MUTED),
                        );
                        if widgets::action(ui, tr(lang, "На общий холст", "Use shared canvas"))
                            .clicked()
                        {
                            self.set_source(Source::Flat);
                        }
                    }
                    Inspector::Layout => self.body_mannequin_section(ui),
                }
            }
            ui.separator();
            let mut dither = self.project.dither;
            if ui
                .checkbox(&mut dither, tr(lang, "Дизеринг", "Dithering"))
                .on_hover_text(tr(
                    lang,
                    "Сглаживает переходы в палитре нанесения. Не меняет PNG.",
                    "Diffuse color error across the paint palette. Does not change the PNG.",
                ))
                .changed()
            {
                self.checkpoint();
                self.project.dither = dither;
                #[cfg(windows)]
                {
                    self.external_paint.profile.dither = dither;
                    self.external_paint.profile.save();
                }
                self.changed();
            }
        });
    }

    fn image_controls(&mut self, ui: &mut Ui) {
        let lang = self.prefs.lang;
        let selected = self.project.selected;
        let layer = &self.project.layers[selected];
        // The brush history can contain thousands of samples. Leave it in place
        // until a control actually changes the recipe.
        let original = art::Adjustments {
            mask: Vec::new(),
            ..layer.settings
        };
        let mut settings = original.clone();
        let mut clear_mask = false;
        if self.editor.inspector == Inspector::Tone {
            let asset = &self.project.assets[layer.asset];
            if !settings.remove_background
                && !is_camo_name(&asset.name)
                && has_opaque_background(&asset.image)
            {
                ui.small(
                    RichText::new(tr(
                        lang,
                        "По краям обнаружен сплошной фон.",
                        "Solid background detected at the edges.",
                    ))
                    .color(WARN),
                );
            }
            ui.horizontal_wrapped(|ui| {
                ui.toggle_value(
                    &mut settings.remove_background,
                    tr(lang, "Убрать фон", "Remove background"),
                )
                .on_hover_text(tr(
                    lang,
                    "Убирает однотонную область, связанную с краями.",
                    "Remove the solid color connected to the edges.",
                ));
                ui.toggle_value(&mut settings.invert, tr(lang, "Инверсия", "Invert"))
                    .on_hover_text(tr(
                        lang,
                        "Заменить цвета противоположными",
                        "Invert RGB colors",
                    ));
            });
            for (value, range, title) in [
                (
                    &mut settings.brightness,
                    -1.0..=1.0,
                    tr(lang, "Яркость", "Brightness"),
                ),
                (
                    &mut settings.contrast,
                    -1.0..=1.0,
                    tr(lang, "Контраст", "Contrast"),
                ),
                (
                    &mut settings.saturation,
                    -1.0..=1.0,
                    tr(lang, "Насыщенность", "Saturation"),
                ),
                (
                    &mut settings.sharpness,
                    0.0..=1.0,
                    tr(lang, "Резкость", "Sharpness"),
                ),
                (&mut settings.gamma, 0.1..=4.0, tr(lang, "Гамма", "Gamma")),
                (
                    &mut settings.threshold,
                    0.0..=1.0,
                    tr(lang, "Порог", "Threshold"),
                ),
            ] {
                slider(ui, title, value, range);
            }
            ui.horizontal_wrapped(|ui| {
                if ui
                    .button(tr(lang, "Чёрно-белый", "Black & grey"))
                    .on_hover_text(tr(
                        lang,
                        "Убрать цвет и усилить контраст",
                        "Desaturate and boost contrast",
                    ))
                    .clicked()
                {
                    settings.saturation = -1.0;
                    settings.contrast = settings.contrast.max(0.25);
                }
                if ui
                    .button(tr(lang, "Трафарет", "Stencil"))
                    .on_hover_text(tr(
                        lang,
                        "Выделить чёткие контуры рисунка",
                        "Extract crisp outlines for tracing",
                    ))
                    .clicked()
                {
                    settings.style = art::Style::FineLine;
                    settings.filter = art::Filter::Outline;
                    settings.contrast = settings.contrast.max(0.3);
                }
            });
            egui::ComboBox::from_id_salt("editor-style")
                .width(ui.available_width())
                .selected_text(style_label(lang, settings.style))
                .show_ui(ui, |ui| {
                    for style in art::Style::ALL {
                        ui.selectable_value(&mut settings.style, style, style_label(lang, style));
                    }
                })
                .response
                .on_hover_text(tr(lang, "Стиль рисунка", "Artwork style"));
            egui::ComboBox::from_id_salt("editor-filter")
                .width(ui.available_width())
                .selected_text(filter_label(lang, settings.filter))
                .show_ui(ui, |ui| {
                    for filter in art::Filter::ALL {
                        ui.selectable_value(
                            &mut settings.filter,
                            filter,
                            filter_label(lang, filter),
                        );
                    }
                })
                .response
                .on_hover_text(tr(
                    lang,
                    "Фильтр после применения стиля",
                    "Filter applied after styling",
                ));
        } else {
            let [left, top, right, bottom] = settings.crop;
            for (index, label, range) in [
                (0, tr(lang, "Слева", "Left"), 0.0..=(right - 0.01).max(0.0)),
                (1, tr(lang, "Сверху", "Top"), 0.0..=(bottom - 0.01).max(0.0)),
                (2, tr(lang, "Справа", "Right"), (left + 0.01).min(1.0)..=1.0),
                (3, tr(lang, "Снизу", "Bottom"), (top + 0.01).min(1.0)..=1.0),
            ] {
                slider(ui, label, &mut settings.crop[index], range);
            }
            slider(
                ui,
                tr(lang, "Разрешение", "Resolution"),
                &mut settings.resize,
                0.05..=1.0,
            );
            ui.separator();
            if ui
                .checkbox(
                    &mut self.mask_enabled,
                    tr(lang, "Кисть маски", "Mask brush"),
                )
                .on_hover_text(tr(
                    lang,
                    "Рисуйте по выбранному слою. Исходный файл не изменится.",
                    "Paint on the selected layer without altering the source.",
                ))
                .changed()
            {
                self.editor.compare = false;
            }
            if self.mask_enabled {
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut self.mask_erase, true, tr(lang, "Стереть", "Erase"));
                    ui.selectable_value(
                        &mut self.mask_erase,
                        false,
                        tr(lang, "Вернуть", "Restore"),
                    );
                });
                slider(
                    ui,
                    tr(lang, "Радиус", "Radius"),
                    &mut self.mask_size,
                    0.006..=0.25,
                );
            }
            clear_mask = ui
                .add_enabled(
                    !layer.settings.mask.is_empty(),
                    egui::Button::new(tr(lang, "Очистить маску", "Clear mask")),
                )
                .clicked();
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(tr(lang, "Поворот 90°", "Rotate 90°"))
                .on_hover_text(tr(
                    lang,
                    "Повернуть исходное изображение по часовой стрелке",
                    "Rotate the sketch clockwise",
                ))
                .clicked()
            {
                settings.rotation = (settings.rotation + 1) % 4;
            }
            ui.toggle_value(&mut settings.mirror, tr(lang, "Отразить", "Mirror"))
                .on_hover_text(tr(
                    lang,
                    "Отразить эскиз по горизонтали",
                    "Flip the sketch horizontally",
                ));
        });
        if ui
            .button(tr(lang, "Сбросить правки", "Reset edits"))
            .on_hover_text(tr(
                lang,
                "Сбросить цвет, кадрирование и маску, сохранив положение.",
                "Clear color, crop and mask edits, keeping the placement.",
            ))
            .clicked()
        {
            settings = art::Adjustments::default();
            clear_mask = true;
        }
        if settings != original || (clear_mask && !layer.settings.mask.is_empty()) {
            self.begin_edit(ui.input(|i| i.pointer.primary_down()));
            let recipe = &mut self.project.layers[selected].settings;
            if !clear_mask {
                settings.mask = std::mem::take(&mut recipe.mask);
            }
            *recipe = settings;
            self.changed();
        }
    }

    pub(super) fn view_selector(&mut self, ui: &mut Ui) {
        let lang = self.prefs.lang;
        let mut view = self.project.view;
        ui.horizontal_wrapped(|ui| {
            for item in body::View::ALL {
                let label = tr(
                    lang,
                    match item {
                        body::View::Front => "Спереди",
                        body::View::Rear => "Сзади",
                        body::View::Left => "Слева",
                        body::View::Right => "Справа",
                    },
                    item.label(),
                );
                ui.selectable_value(&mut view, item, label);
            }
            ui.separator();
            ui.checkbox(
                &mut self.editor.live_symmetry,
                tr(lang, "Симметрия", "Live symmetry"),
            )
            .on_hover_text(tr(
                lang,
                "Синхронно двигает, масштабирует и отражает парный слой на противоположной стороне",
                "Keep the mirrored partner layer synchronized during transforms",
            ));
        });
        if view != self.project.view {
            self.checkpoint();
            self.project.view = view;
            self.textures.layout = None;
            self.changed();
        }
    }

    pub(super) fn sync_mirrored_partner(&mut self, index: usize) {
        if self.editor.live_symmetry {
            let source = self.project.source;
            sync_mirrored_partner_in_layers(&mut self.project.layers, source, index);
        }
    }

    fn apply_full_sleeve(&mut self, selected: usize, right_side: bool) {
        let Some(base) = self.project.layers.get(selected).cloned() else {
            return;
        };
        let (upper, fore) = if right_side {
            (body::Region::RightUpperArm, body::Region::RightForearm)
        } else {
            (body::Region::LeftUpperArm, body::Region::LeftForearm)
        };
        let needed = if self.editor.live_symmetry { 3 } else { 1 };
        let mask_cost = base.settings.mask.len() * needed;
        let current_masks: usize = self
            .project
            .layers
            .iter()
            .map(|l| l.settings.mask.len())
            .sum();
        if self.project.layers.len() + needed > project::MAX_LAYERS
            || current_masks + mask_cost > project::MAX_MASK_STROKES
        {
            self.fail(tr(
                self.prefs.lang,
                "Достигнут лимит слоёв или масок.",
                "Layer or mask limit reached.",
            ));
            return;
        }
        self.checkpoint();
        self.project.layers[selected].placement.region = upper;
        let mut insert_at = selected + 1;
        let mut forearm = base.clone();
        forearm.locked = false;
        forearm.placement.region = fore;
        forearm.placement.offset = [0.0, 0.0];
        self.project.layers.insert(insert_at, forearm);
        insert_at += 1;

        if self.editor.live_symmetry {
            for arm_region in [upper, fore] {
                let mut pair = base.clone();
                pair.locked = false;
                pair.placement = mirrored_placement(&body::Placement {
                    region: arm_region,
                    ..base.placement.clone()
                });
                pair.placement.rotation = -base.placement.rotation;
                self.project.layers.insert(insert_at, pair);
                insert_at += 1;
            }
        }
        self.changed();
        self.tell(tr(
            self.prefs.lang,
            "Рукав применён на плечо и предплечье.",
            "Full sleeve applied to upper arm and forearm.",
        ));
    }

    pub(in crate::studio) fn body_mannequin_section(&mut self, ui: &mut Ui) {
        let lang = self.prefs.lang;
        let selected = self.project.selected;
        let mut placement = self.project.layers[selected].placement.clone();
        if self.project.source == Source::Mannequin {
            if !placement.region.visible_in(self.project.view) {
                ui.colored_label(
                    WARN,
                    tr(
                        lang,
                        "Слой не виден с этой стороны.",
                        "Layer hidden in this view.",
                    ),
                );
            }
            egui::ComboBox::from_id_salt("editor-region")
                .selected_text(region_label(lang, placement.region))
                .show_ui(ui, |ui| {
                    for region in body::Region::ALL
                        .into_iter()
                        .filter(|region| region.visible_in(self.project.view))
                    {
                        ui.selectable_value(
                            &mut placement.region,
                            region,
                            region_label(lang, region),
                        );
                    }
                })
                .response
                .on_hover_text(tr(lang, "Участок тела", "Body region"));
        }
        egui::ComboBox::from_id_salt("editor-layout")
            .selected_text(mode_label(lang, placement.mode))
            .show_ui(ui, |ui| {
                for mode in body::Mode::ALL {
                    ui.selectable_value(&mut placement.mode, mode, mode_label(lang, mode));
                }
            })
            .response
            .on_hover_text(tr(
                lang,
                "Как разместить слой на холсте или теле",
                "How to fit this layer to the canvas or region",
            ));
        if placement.mode == body::Mode::Solid {
            ui.small(tr(
                lang,
                "Заливка цветом первого пикселя.",
                "Fill with the first pixel's color.",
            ));
        } else {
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
                slider(ui, label, value, range);
            }
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(
                    &mut placement.mirror,
                    tr(lang, "Отразить слой", "Mirror layer"),
                );
                ui.checkbox(
                    &mut self.editor.live_symmetry,
                    tr(lang, "Синхронная симметрия", "Live symmetry"),
                )
                .on_hover_text(tr(
                    lang,
                    "Синхронно обновлять парный зеркальный слой при правках",
                    "Keep the mirrored partner layer synchronized as you adjust",
                ));
            });
        }
        let mut mirror_pair = false;
        let mut full_sleeve = false;
        ui.horizontal_wrapped(|ui| {
            if placement.mode != body::Mode::Solid
                && ui
                    .button(tr(lang, "По центру", "Center"))
                    .on_hover_text(tr(
                        lang,
                        "Обнулить смещение X и Y, сохранив участок, масштаб и поворот",
                        "Reset X and Y offset while keeping region, scale, and rotation",
                    ))
                    .clicked()
            {
                placement.offset = [0.0, 0.0];
            }
            if ui
                .button(tr(lang, "Зеркальная копия", "Mirror pair"))
                .on_hover_text(tr(
                    lang,
                    "Создать отражённый дубликат слоя на симметричной стороне",
                    "Create a horizontally mirrored duplicate on the opposite region",
                ))
                .clicked()
            {
                mirror_pair = true;
            }
            if self.project.source == Source::Mannequin
                && ui
                    .button(tr(lang, "Весь рукав", "Full sleeve"))
                    .on_hover_text(tr(
                        lang,
                        "Разместить эскиз на плечо и предплечье выбранной стороны (или обеих при симметрии)",
                        "Place artwork across upper arm and forearm (both arms when Live symmetry is on)",
                    ))
                    .clicked()
            {
                full_sleeve = true;
            }
            if ui
                .button(tr(lang, "Сбросить положение", "Reset placement"))
                .on_hover_text(tr(
                    lang,
                    "Вписать в центр, сохранив участок тела",
                    "Fit to center, keeping the body region",
                ))
                .clicked()
            {
                placement = body::Placement {
                    region: placement.region,
                    ..Default::default()
                };
            }
        });
        if self.project.layers[selected].placement != placement {
            self.begin_edit(ui.input(|i| i.pointer.primary_down()));
            self.project.layers[selected].placement = placement.clone();
            self.sync_mirrored_partner(selected);
            self.changed();
        }
        if mirror_pair {
            self.mirror_duplicate_layer();
        }
        if full_sleeve {
            let right = matches!(
                placement.region,
                body::Region::RightShoulder
                    | body::Region::RightUpperArm
                    | body::Region::RightForearm
                    | body::Region::RightHand
            );
            self.apply_full_sleeve(selected, right);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mirrored_placement_flips_region_mirror_and_x_offset() {
        let left = body::Placement {
            region: body::Region::LeftUpperArm,
            scale: 1.25,
            rotation: 15.0,
            offset: [0.35, -0.2],
            mirror: false,
            mode: body::Mode::Fit,
        };
        let right = mirrored_placement(&left);
        assert_eq!(right.region, body::Region::RightUpperArm);
        assert!(right.mirror);
        assert_eq!(right.offset, [-0.35, -0.2]);
        assert_eq!(right.scale, 1.25);
        assert_eq!(right.rotation, 15.0);
        assert_eq!(right.mode, body::Mode::Fit);

        let chest = body::Placement {
            region: body::Region::Chest,
            offset: [-0.25, 0.1],
            mirror: true,
            ..Default::default()
        };
        let mirrored_chest = mirrored_placement(&chest);
        assert_eq!(mirrored_chest.region, body::Region::Chest);
        assert!(!mirrored_chest.mirror);
        assert_eq!(mirrored_chest.offset, [0.25, 0.1]);
    }

    #[test]
    fn live_symmetry_syncs_partner_scale_rotation_and_offset() {
        let mut layers = vec![
            Layer {
                asset: 0,
                placement: body::Placement {
                    region: body::Region::LeftUpperArm,
                    scale: 1.4,
                    rotation: 22.0,
                    offset: [0.2, -0.1],
                    mirror: false,
                    mode: body::Mode::Fit,
                },
                ..Layer::default()
            },
            Layer {
                asset: 0,
                placement: body::Placement {
                    region: body::Region::RightUpperArm,
                    scale: 1.0,
                    rotation: 0.0,
                    offset: [0.0, 0.0],
                    mirror: false,
                    mode: body::Mode::Fit,
                },
                ..Layer::default()
            },
        ];
        assert!(sync_mirrored_partner_in_layers(
            &mut layers,
            Source::Mannequin,
            0
        ));
        assert_eq!(layers[1].placement.region, body::Region::RightUpperArm);
        assert_eq!(layers[1].placement.scale, 1.4);
        assert_eq!(layers[1].placement.rotation, -22.0);
        assert_eq!(layers[1].placement.offset, [-0.2, -0.1]);
        assert!(layers[1].placement.mirror);

        // Unpaired region uses mirror flag distinction on Flat canvas.
        layers[1].locked = true;
        assert!(!sync_mirrored_partner_in_layers(
            &mut layers,
            Source::Mannequin,
            0
        ));
    }
}
