use eframe::egui;
use wipeink_core::{
    art, body,
    creative::{TextAlign, render_text_art},
};

use super::{Studio, tr};
use crate::widgets::{self, Icon, icon_button};

enum TextAction {
    Standalone,
    Layer,
}

impl Studio {
    pub(super) fn text_studio_section(&mut self, ctx: &egui::Context) {
        let lang = self.prefs.lang;
        let mut pending = None;
        let mut close = false;
        let has_layers = !self.project.layers.is_empty();
        let spec = &mut self.text_spec;
        let modal = egui::Modal::new(egui::Id::unique("text-studio")).show(ctx, |ui| {
            let screen = ctx.content_rect().size();
            ui.set_width((screen.x - 64.0).clamp(210.0, 525.0));
            ui.horizontal_wrapped(|ui| {
                ui.heading(tr(lang, "Текст / Тег клана", "Text / Clan tag"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = icon_button(ui, Icon::Close, tr(lang, "Закрыть", "Close")).clicked();
                });
            });
            egui::ScrollArea::vertical()
                .id_salt("text-options")
                .max_height((screen.y - 155.0).max(130.0))
                .show(ui, |ui| {
                    let input = ui.add(
                        egui::TextEdit::multiline(&mut spec.text)
                            .desired_rows(2)
                            .desired_width(f32::INFINITY)
                            .hint_text("[CLAN] RUST"),
                    );
                    if std::mem::take(&mut self.editor.focus_text) {
                        input.request_focus();
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr(lang, "Шрифт", "Font"));
                        egui::ComboBox::from_id_salt("text-studio-font")
                            .selected_text(&spec.font_family)
                            .show_ui(ui, |ui| {
                                for font in ["Segoe UI", "Arial", "Impact", "Consolas", "Tahoma"] {
                                    if ui
                                        .selectable_label(spec.font_family == font, font)
                                        .clicked()
                                    {
                                        spec.font_family = font.to_owned();
                                    }
                                }
                            });
                        ui.checkbox(&mut spec.bold, tr(lang, "Жирный", "Bold"));
                        ui.checkbox(&mut spec.shadow, tr(lang, "Тень", "Shadow"));
                    });
                    ui.add(
                        egui::Slider::new(&mut spec.font_size_px, 24.0..=220.0)
                            .integer()
                            .suffix(" px")
                            .text(tr(lang, "Размер", "Size")),
                    );
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr(lang, "Выравнивание", "Align"));
                        for (alignment, label) in [
                            (TextAlign::Left, tr(lang, "Слева", "Left")),
                            (TextAlign::Center, tr(lang, "По центру", "Center")),
                            (TextAlign::Right, tr(lang, "Справа", "Right")),
                        ] {
                            ui.selectable_value(&mut spec.align, alignment, label);
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        for (label, color) in [
                            (tr(lang, "Цвет текста", "Text color"), &mut spec.fill_rgba),
                            (tr(lang, "Обводка", "Outline"), &mut spec.outline_rgba),
                        ] {
                            ui.label(label);
                            ui.color_edit_button_srgba_unmultiplied(color)
                                .on_hover_text(label);
                        }
                    });
                    ui.add(
                        egui::Slider::new(&mut spec.outline_width, 0.0..=12.0)
                            .fixed_decimals(1)
                            .suffix(" px")
                            .text(tr(lang, "Обводка", "Outline")),
                    );
                });
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                if has_layers
                    && widgets::action(ui, tr(lang, "Добавить слоем", "Add layer"))
                        .on_hover_text(tr(
                            lang,
                            "Сохранить текущие слои и добавить текст сверху",
                            "Keep all existing layers and add text above them",
                        ))
                        .clicked()
                {
                    pending = Some(TextAction::Layer);
                }
                let button = if has_layers {
                    ui.button(tr(lang, "Заменить эскиз", "Replace design"))
                } else {
                    widgets::action(ui, tr(lang, "Создать эскиз", "Create sketch"))
                };
                if button
                    .on_hover_text(tr(
                        lang,
                        "Создать отдельный эскиз, заменив текущую композицию.",
                        "Make a standalone sketch, replacing the current composition.",
                    ))
                    .clicked()
                {
                    pending = Some(TextAction::Standalone);
                }
            });
        });
        if close || modal.should_close() {
            self.editor.text_open = false;
            return;
        }
        if let Some(action) = pending {
            match render_text_art(spec) {
                Ok(img) if img.width() > 0 && img.height() > 0 => {
                    let name = spec
                        .text
                        .lines()
                        .map(str::trim)
                        .find(|line| !line.is_empty())
                        .unwrap_or(tr(lang, "Текст", "Text"))
                        .chars()
                        .take(24)
                        .collect();
                    match action {
                        TextAction::Standalone => {
                            self.set_standalone_sketch(name, img, art::Style::FullColor)
                        }
                        TextAction::Layer => self.add_art(name, img, body::Mode::Fit),
                    }
                    self.editor.text_open = false;
                    self.editor.compare = false;
                    self.mask_enabled = false;
                }
                Ok(_) => self.fail(tr(
                    lang,
                    "Введите текст для создания эскиза.",
                    "Enter text to generate artwork.",
                )),
                Err(error) => self.fail(format!(
                    "{}: {error}",
                    tr(lang, "Ошибка рендера текста", "Text render error")
                )),
            }
        }
    }
}
