use eframe::egui::{self, RichText, Ui};
use wipeink_core::project::{self, Layer, MAX_NAME_BYTES};

use super::{Studio, tr};
use crate::widgets::{self, ACCENT, Icon, MUTED, WARN, icon_button};

struct Reorder(usize);

fn can_move(layers: &[Layer], from: usize, to: usize) -> bool {
    from != to
        && layers
            .get(from.min(to)..=from.max(to))
            .is_some_and(|span| !span.iter().any(|layer| layer.locked))
}

impl Studio {
    pub(in crate::studio) fn layer_name(&self, index: usize) -> &str {
        let layer = &self.project.layers[index];
        if layer.name.is_empty() {
            &self.project.assets[layer.asset].name
        } else {
            &layer.name
        }
    }

    fn move_layer(&mut self, from: usize, to: usize) {
        if can_move(&self.project.layers, from, to) {
            self.checkpoint();
            let layer = self.project.layers.remove(from);
            self.project.layers.insert(to, layer);
            self.project.selected = to;
            self.changed();
        }
    }

    pub(super) fn mirror_duplicate_layer(&mut self) {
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
        let mut copy = layer.clone();
        copy.locked = false;
        copy.placement = super::editor_properties::mirrored_placement(&copy.placement);
        self.checkpoint();
        self.project.selected += 1;
        self.project.layers.insert(self.project.selected, copy);
        self.changed();
    }

    fn edit_name(&mut self, index: usize) {
        self.editor.rename = Some((index, self.layer_name(index).to_owned()));
        self.editor.focus_text = true;
    }

    pub(super) fn rename_dialog(&mut self, ctx: &egui::Context) {
        let lang = self.prefs.lang;
        let Some((index, mut name)) = self.editor.rename.take() else {
            return;
        };
        let Some(layer) = self.project.layers.get(index).filter(|layer| !layer.locked) else {
            return;
        };
        let mut accept = false;
        let mut cancel = false;
        let result = egui::Modal::new(egui::Id::unique("rename-layer")).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 64.0).clamp(160.0, 360.0));
            ui.heading(tr(lang, "Имя слоя", "Layer name"));
            let response = ui.add(
                egui::TextEdit::singleline(&mut name)
                    .desired_width(f32::INFINITY)
                    .char_limit(MAX_NAME_BYTES)
                    .hint_text(&self.project.assets[layer.asset].name),
            );
            if std::mem::take(&mut self.editor.focus_text) {
                response.request_focus();
            }
            let valid = name.trim().len() <= MAX_NAME_BYTES;
            if !valid {
                ui.colored_label(
                    WARN,
                    tr(lang, "Не более 512 байт UTF-8", "At most 512 UTF-8 bytes"),
                );
            }
            ui.horizontal_wrapped(|ui| {
                accept =
                    valid && response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                accept |= ui
                    .add_enabled(valid, egui::Button::new(tr(lang, "Применить", "Apply")))
                    .clicked();
                cancel = ui.button(tr(lang, "Отмена", "Cancel")).clicked();
            });
        });
        if accept {
            let name = name.trim();
            let name = if name == self.project.assets[layer.asset].name {
                ""
            } else {
                name
            };
            if name != layer.name {
                self.checkpoint();
                self.project.layers[index].name = name.to_owned();
                self.mark_dirty();
            }
        } else if !(result.should_close() || cancel) {
            self.editor.rename = Some((index, name));
        }
    }

    pub(super) fn layer_stack(&mut self, ui: &mut Ui) {
        let lang = self.prefs.lang;
        let count = self.project.layers.len();
        let selected = self.project.selected;
        let locked = self.project.layers[selected].locked;
        ui.spacing_mut().item_spacing.x = 5.0;
        ui.horizontal_wrapped(|ui| {
            widgets::eyebrow(ui, &format!("{} · {count}", tr(lang, "СЛОИ", "LAYERS")));
            if icon_button(
                ui,
                Icon::Plus,
                tr(lang, "Добавить изображение слоем", "Add an image layer"),
            )
            .clicked()
            {
                self.choose_art(ui.ctx());
            }
            for (to, icon, label) in [
                (
                    selected + 1,
                    Icon::Up,
                    tr(lang, "Слой выше", "Move layer up"),
                ),
                (
                    selected.saturating_sub(1),
                    Icon::Down,
                    tr(lang, "Слой ниже", "Move layer down"),
                ),
            ] {
                ui.add_enabled_ui(can_move(&self.project.layers, selected, to), |ui| {
                    if icon_button(ui, icon, label).clicked() {
                        self.move_layer(selected, to);
                    }
                });
            }
            ui.add_enabled_ui(!locked, |ui| {
                if icon_button(
                    ui,
                    Icon::Copy,
                    tr(lang, "Дублировать слой", "Duplicate layer"),
                )
                .clicked()
                {
                    self.duplicate_layer();
                }
                if icon_button(
                    ui,
                    Icon::Compare,
                    tr(lang, "Зеркальная копия", "Mirror pair"),
                )
                .clicked()
                {
                    self.mirror_duplicate_layer();
                }
                if icon_button(ui, Icon::Delete, tr(lang, "Удалить слой", "Remove layer")).clicked()
                {
                    self.remove_layer();
                }
            });
        });
        if count != self.project.layers.len() || selected != self.project.selected {
            return;
        }
        let mut drop = None;
        egui::ScrollArea::vertical()
            .id_salt("editor-layers")
            .max_height(155.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for index in (0..count).rev() {
                    ui.push_id(index, |ui| {
                        ui.horizontal(|ui| {
                            let layer = &self.project.layers[index];
                            let (locked, visible, opacity) =
                                (layer.locked, layer.visible, layer.opacity);
                            let eye = if visible { Icon::Eye } else { Icon::Hidden };
                            let tip = if visible {
                                tr(lang, "Скрыть слой", "Hide layer")
                            } else {
                                tr(lang, "Показать слой", "Show layer")
                            };
                            ui.add_enabled_ui(!locked, |ui| {
                                if icon_button(ui, eye, tip).clicked() {
                                    self.checkpoint();
                                    self.project.layers[index].visible = !visible;
                                    self.changed();
                                }
                            });
                            let lock = if locked { Icon::Lock } else { Icon::Unlock };
                            let tip = if locked {
                                tr(lang, "Разблокировать слой", "Unlock layer")
                            } else {
                                tr(lang, "Заблокировать слой", "Lock layer")
                            };
                            if icon_button(ui, lock, tip).clicked() {
                                self.checkpoint();
                                self.project.layers[index].locked = !locked;
                                self.mark_dirty();
                            }
                            let sense = if locked {
                                egui::Sense::click()
                            } else {
                                egui::Sense::click_and_drag()
                            };
                            let width = (ui.available_width() - 48.0).max(38.0);
                            let response = ui
                                .add_sized(
                                    egui::vec2(width, 28.0),
                                    egui::Button::selectable(
                                        index == selected,
                                        self.layer_name(index),
                                    )
                                    .truncate()
                                    .sense(sense),
                                )
                                .on_hover_text(if locked {
                                    tr(lang, "Слой заблокирован", "Layer locked")
                                } else {
                                    tr(
                                        lang,
                                        "Тяните для смены порядка. Двойной щелчок: переименовать.",
                                        "Drag to reorder. Double-click to rename.",
                                    )
                                });
                            if response.clicked() {
                                self.select_layer(index);
                            }
                            if !locked {
                                if response.double_clicked() {
                                    self.edit_name(index);
                                }
                                response.dnd_set_drag_payload(Reorder(index));
                                if let Some(from) = response.dnd_hover_payload::<Reorder>()
                                    && can_move(&self.project.layers, from.0, index)
                                {
                                    let y = if from.0 < index {
                                        response.rect.top()
                                    } else {
                                        response.rect.bottom()
                                    };
                                    ui.painter().hline(
                                        response.rect.x_range(),
                                        y,
                                        egui::Stroke::new(2.0, ACCENT),
                                    );
                                }
                                if let Some(from) = response.dnd_release_payload::<Reorder>() {
                                    drop = Some((from.0, index));
                                }
                            }
                            ui.small(
                                RichText::new(format!("{:.0}%", opacity * 100.0))
                                    .color(if index == selected { ACCENT } else { MUTED }),
                            );
                        });
                    });
                }
            });
        if let Some((from, to)) = drop {
            self.move_layer(from, to);
        }
        let index = self.project.selected;
        let mut opacity = self.project.layers[index].opacity * 100.0;
        ui.add_enabled_ui(!self.project.layers[index].locked, |ui| {
            ui.spacing_mut().slider_width = (ui.available_width() - 178.0).clamp(64.0, 160.0);
            if ui
                .add(
                    egui::Slider::new(&mut opacity, 0.0..=100.0)
                        .suffix("%")
                        .text(tr(lang, "Непрозрачность", "Opacity")),
                )
                .on_hover_text(tr(
                    lang,
                    "Влияет и на PNG, и на нанесение",
                    "Affects both PNG and painting",
                ))
                .changed()
            {
                self.begin_edit(ui.input(|i| i.pointer.primary_down()));
                self.project.layers[index].opacity = opacity / 100.0;
                self.changed();
            }
            if ui
                .small_button(tr(lang, "Переименовать", "Rename"))
                .on_hover_text(tr(
                    lang,
                    "Изменить имя этого слоя, не затрагивая копии.",
                    "Rename this layer without affecting duplicates.",
                ))
                .clicked()
            {
                self.edit_name(index);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reordering_cannot_move_a_locked_neighbor_indirectly() {
        let mut layers = vec![Layer::default(); 4];
        layers[1].locked = true;
        assert!(!can_move(&layers, 0, 2));
        assert!(!can_move(&layers, 2, 1));
        assert!(!can_move(&layers, 1, 0));
        assert!(can_move(&layers, 3, 2));
    }
}
