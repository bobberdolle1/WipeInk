mod editor_canvas;
mod editor_layers;
mod editor_properties;
mod editor_text;
mod utility;

use eframe::egui::{self, RichText, Ui};
use wipeink_core::project::Source;

use super::{Page, Studio, i18n::tr};
use crate::widgets::{self, Icon, MUTED, SUCCESS, icon_button};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Inspector {
    Tone,
    Crop,
    Layout,
}

pub(super) struct Editor {
    inspector: Inspector,
    compare: bool,
    guides: bool,
    snap: bool,
    live_symmetry: bool,
    zoom: f32,
    pan: egui::Vec2,
    drag: Option<editor_canvas::TransformDrag>,
    text_open: bool,
    focus_text: bool,
    rename: Option<(usize, String)>,
}

impl Default for Editor {
    fn default() -> Self {
        Self {
            inspector: Inspector::Tone,
            compare: false,
            guides: true,
            snap: true,
            live_symmetry: false,
            zoom: 1.0,
            pan: egui::Vec2::ZERO,
            drag: None,
            text_open: false,
            focus_text: false,
            rename: None,
        }
    }
}

impl Studio {
    pub(super) fn open_text_editor(&mut self) {
        self.page = Page::Designer;
        self.editor.text_open = true;
        self.editor.focus_text = true;
        self.editor.rename = None;
    }

    fn set_source(&mut self, source: Source) {
        if source == self.project.source {
            return;
        }
        if !self.project.layers.is_empty() {
            self.checkpoint();
            self.mark_dirty();
        }
        self.project.source = source;
        self.prefs.source = source;
        self.prefs.save();
        self.textures.layout = None;
        self.request_render();
    }

    pub(super) fn source_selector(&mut self, ui: &mut Ui) {
        let lang = self.prefs.lang;
        let mut source = self.project.source;
        ui.horizontal_wrapped(|ui| {
            ui.strong(tr(lang, "Нанесение и PNG:", "Paint & PNG:"));
            ui.selectable_value(
                &mut source,
                Source::Selected,
                tr(lang, "Выбранный слой", "Selected layer"),
            )
            .on_hover_text(tr(
                lang,
                "Только эскиз в полном разрешении, без размещения на холсте.",
                "Only the full-resolution sketch, without layout transforms.",
            ));
            ui.selectable_value(
                &mut source,
                Source::Flat,
                tr(lang, "Все слои", "All layers"),
            )
            .on_hover_text(tr(
                lang,
                "Общий холст 360 × 480. Перетаскивайте слои и углы рамки.",
                "Shared 360 × 480 canvas. Drag layers or their corner handles.",
            ));
            ui.selectable_value(
                &mut source,
                Source::Mannequin,
                tr(lang, "Манекен", "Mannequin"),
            )
            .on_hover_text(tr(
                lang,
                "Только краска на видимых участках манекена, 360 × 480.",
                "Ink on visible body regions only, 360 × 480.",
            ));
        });
        if source != self.project.source {
            self.mask_enabled = false;
            self.editor.compare = false;
            self.editor.inspector = if source == Source::Selected {
                Inspector::Tone
            } else {
                Inspector::Layout
            };
            self.set_source(source);
        }
    }

    pub(super) fn designer(&mut self, ui: &mut Ui) {
        let lang = self.prefs.lang;
        if self.project.layers.is_empty() {
            self.empty_designer(ui);
        } else {
            ui.horizontal_wrapped(|ui| {
                if icon_button(
                    ui,
                    Icon::Star,
                    tr(lang, "Сохранить в библиотеку", "Save as a library preset"),
                )
                .clicked()
                {
                    self.save_library_preset();
                }
                if ui
                    .button(tr(lang, "Экспорт PNG", "Export PNG"))
                    .on_hover_text(tr(
                        lang,
                        "Сохранить выбранный результат без фона",
                        "Save the current output without a backdrop",
                    ))
                    .clicked()
                {
                    self.export_png();
                }
                if ui
                    .button(tr(lang, "Экспорт пака", "Export pack"))
                    .on_hover_text(tr(
                        lang,
                        "Сохранить все слои и настройки в .wipeinkpack",
                        "Save every editable layer and setting to .wipeinkpack",
                    ))
                    .clicked()
                {
                    self.export_pack();
                }
                if widgets::action(ui, tr(lang, "К нанесению", "Continue to Paint")).clicked()
                {
                    self.page = Page::Paint;
                }
            });
            self.source_selector(ui);
            self.editor_workspace(ui);
        }
        self.finish_gesture(ui);
        if self.editor.text_open {
            self.text_studio_section(ui.ctx());
        }
        if self.editor.rename.is_some() {
            self.rename_dialog(ui.ctx());
        }
    }

    fn empty_designer(&mut self, ui: &mut Ui) {
        let lang = self.prefs.lang;
        widgets::heading(
            ui,
            tr(lang, "РЕДАКТОР", "EDITOR"),
            tr(lang, "Добавьте первый слой", "Add your first layer"),
            tr(
                lang,
                "Перетащите сюда PNG, JPG, WebP, BMP или SVG, откройте проект или начните с надписи.",
                "Drop a PNG, JPG, WebP, BMP or SVG here, open a project or start with text.",
            ),
        );
        widgets::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                if widgets::action(ui, tr(lang, "Выбрать изображение", "Import artwork")).clicked()
                {
                    self.choose_art(ui.ctx());
                }
                if ui.button(tr(lang, "Из буфера", "Paste artwork")).clicked() {
                    self.import_paste();
                }
                if ui
                    .button(tr(lang, "Текст / Тег клана", "Text / Clan tag"))
                    .clicked()
                {
                    self.open_text_editor();
                }
                if ui
                    .button(tr(lang, "Открыть проект или пак", "Open project or pack"))
                    .clicked()
                {
                    self.choose_open(ui.ctx());
                }
                self.recover_button(ui);
            });
        });
        ui.add_space(12.0);
        if ui
            .button(tr(
                lang,
                "Выбрать дизайн в библиотеке",
                "Choose a library design",
            ))
            .clicked()
        {
            self.page = Page::Library;
        }
    }

    fn editor_workspace(&mut self, ui: &mut Ui) {
        let width = ui.available_width();
        let height = (ui.clip_rect().height() - 105.0).clamp(410.0, 1000.0);
        if width >= 735.0 {
            let pane = (width * 0.32).clamp(330.0, 386.0);
            let canvas = width - pane - ui.spacing().item_spacing.x;
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(
                    egui::vec2(canvas, height),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| self.editor_stage(ui, height),
                );
                ui.vertical(|ui| {
                    ui.set_width(pane);
                    egui::ScrollArea::vertical()
                        .id_salt("editor-inspector")
                        .max_height(height)
                        .auto_shrink([false, true])
                        .show(ui, |ui| self.inspector(ui));
                });
            });
        } else {
            self.editor_stage(ui, height.min(width * 1.1).max(325.0));
            self.inspector(ui);
        }
    }

    fn editor_stage(&mut self, ui: &mut Ui, height: f32) {
        let lang = self.prefs.lang;
        let wide = ui.available_width() >= 350.0;
        let canvas_height = (height - if wide { 100.0 } else { 145.0 }).max(235.0);
        if self.project.source == Source::Mannequin {
            self.view_selector(ui);
        }
        if wide {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(34.0);
                    self.editor_tools(ui);
                });
                self.editor_canvas(ui, canvas_height);
            });
        } else {
            ui.horizontal_wrapped(|ui| self.editor_tools(ui));
            self.editor_canvas(ui, canvas_height);
        }
        ui.horizontal_wrapped(|ui| {
            if let Some(image) = self.rendered.as_ref().and_then(|r| r.high_res.as_deref()) {
                ui.label(
                    RichText::new(format!("{} × {} px", image.width(), image.height()))
                        .color(MUTED),
                );
            }
            ui.spacing_mut().slider_width = 88.0;
            ui.add(
                egui::Slider::new(&mut self.editor.zoom, 0.5..=4.0)
                    .show_value(false)
                    .logarithmic(true),
            )
            .on_hover_text(tr(
                lang,
                "Масштаб просмотра. Средняя кнопка мыши перемещает холст.",
                "View zoom. Drag with the middle mouse button to pan.",
            ));
            if ui
                .small_button(format!("{:.0}%", self.editor.zoom * 100.0))
                .on_hover_text(tr(lang, "Вписать в окно", "Fit to window"))
                .clicked()
            {
                self.editor.zoom = 1.0;
                self.editor.pan = egui::Vec2::ZERO;
            }
            ui.checkbox(&mut self.editor.guides, tr(lang, "Направляющие", "Guides"))
                .on_hover_text(tr(lang, "Показать оси центра", "Show center lines"));
            ui.checkbox(&mut self.editor.snap, tr(lang, "Привязка", "Snap"))
                .on_hover_text(tr(
                    lang,
                    "Привязка к центру. Удерживайте Alt для точной настройки.",
                    "Snap to the center. Hold Alt for fine positioning.",
                ));
        });
        ui.horizontal_wrapped(|ui| {
            let hint = if self.editor.compare {
                tr(
                    lang,
                    "Сравнение выбранного слоя",
                    "Comparing the selected layer",
                )
            } else if self.mask_enabled {
                tr(lang, "Маска выбранного слоя", "Selected layer mask")
            } else {
                match self.project.source {
                    Source::Selected => tr(
                        lang,
                        "Перетащите слой или угол рамки, чтобы перейти на общий холст.",
                        "Drag the layer or a corner to switch to the shared canvas.",
                    ),
                    Source::Flat => tr(
                        lang,
                        "Тяните слой для перемещения, угол — для изменения размера.",
                        "Drag to move the layer. Drag a corner to scale.",
                    ),
                    Source::Mannequin => tr(
                        lang,
                        "Щёлкните по телу, чтобы выбрать участок. Тяните рамку для настройки.",
                        "Click a body region to target it. Drag the frame to adjust.",
                    ),
                }
            };
            ui.small(RichText::new(hint).color(MUTED));
            if let Some(Ok(plan)) = self.rendered.as_ref().map(|r| &r.plan) {
                ui.small(
                    RichText::new(format!(
                        "{}: {}",
                        tr(lang, "Штрихов", "Strokes"),
                        plan.strokes.len()
                    ))
                    .color(SUCCESS),
                );
            }
        });
    }

    fn editor_tools(&mut self, ui: &mut Ui) {
        let lang = self.prefs.lang;
        if icon_button(
            ui,
            Icon::Import,
            tr(lang, "Добавить изображение слоем", "Import an image layer"),
        )
        .clicked()
        {
            self.choose_art(ui.ctx());
        }
        if icon_button(
            ui,
            Icon::Paste,
            tr(lang, "Вставить изображение", "Paste artwork"),
        )
        .clicked()
        {
            self.import_paste();
        }
        if icon_button(
            ui,
            Icon::Library,
            tr(lang, "Добавить из библиотеки", "Add from library"),
        )
        .clicked()
        {
            self.page = Page::Library;
        }
        if icon_button(
            ui,
            Icon::Text,
            tr(lang, "Текст / Тег клана", "Text / Clan tag"),
        )
        .clicked()
        {
            self.open_text_editor();
        }
        if icon_button(
            ui,
            Icon::Move,
            tr(
                lang,
                "Перемещение и размер на общем холсте",
                "Move and resize on the shared canvas",
            ),
        )
        .clicked()
        {
            self.mask_enabled = false;
            self.editor.compare = false;
            self.editor.inspector = Inspector::Layout;
            if self.project.source == Source::Selected {
                self.set_source(Source::Flat);
            }
        }
        if icon_button(
            ui,
            Icon::Scale,
            tr(lang, "Кадрирование выбранного слоя", "Crop selected layer"),
        )
        .clicked()
        {
            self.editor.inspector = Inspector::Crop;
            self.editor.compare = false;
            self.mask_enabled = false;
        }
        if icon_button(
            ui,
            Icon::Paint,
            tr(
                lang,
                "Включить или выключить кисть маски",
                "Toggle layer mask brush",
            ),
        )
        .clicked()
        {
            self.editor.inspector = Inspector::Crop;
            self.editor.compare = false;
            self.mask_enabled = !self.mask_enabled;
        }
        if icon_button(
            ui,
            Icon::Compare,
            tr(
                lang,
                "Сравнить оригинал и правки выбранного слоя",
                "Compare original and edited layer",
            ),
        )
        .clicked()
        {
            self.editor.compare = !self.editor.compare;
            self.mask_enabled = false;
        }
    }

    fn begin_edit(&mut self, dragging: bool) {
        if self.drag_checkpoint.is_none() {
            if dragging {
                self.drag_checkpoint = Some(self.project.clone());
            } else {
                self.checkpoint();
            }
        }
    }

    fn finish_gesture(&mut self, ui: &Ui) {
        if !ui.input(|i| i.pointer.primary_down()) {
            self.last_mask = None;
            self.editor.drag = None;
            if let Some(snapshot) = self.drag_checkpoint.take() {
                self.push_undo(snapshot);
            }
        }
    }
}
