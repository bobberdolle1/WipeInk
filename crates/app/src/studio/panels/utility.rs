use std::{
    fs,
    io::{Read, Write},
    path::Path,
};

use eframe::egui::{self, RichText, Ui};
use wipeink_core::{art, project};

use super::super::{
    Replace, Studio, extension,
    i18n::{Lang, tr},
};
use crate::widgets::{self, ACCENT, MUTED, SUCCESS};

impl Studio {
    pub(in super::super) fn settings_tab(&mut self, ui: &mut Ui) {
        let lang = self.prefs.lang;
        let ctx = ui.ctx().clone();
        widgets::heading(
            ui,
            tr(lang, "НАСТРОЙКИ", "SETTINGS"),
            tr(lang, "Параметры студии", "Studio preferences"),
            tr(
                lang,
                "Интерфейс, сочетания клавиш, обновления и диагностика.",
                "Interface, shortcuts, updates and diagnostics.",
            ),
        );

        widgets::card(ui, |ui| {
            ui.heading(tr(lang, "Интерфейс и язык", "Interface & Language"));
            let mut new_lang = self.prefs.lang;
            ui.horizontal_wrapped(|ui| {
                ui.label(tr(lang, "Язык / Language:", "Language / Язык:"));
                ui.selectable_value(&mut new_lang, Lang::Ru, "Русский (RU)");
                ui.selectable_value(&mut new_lang, Lang::En, "English (EN)");
            });
            if new_lang != self.prefs.lang {
                self.prefs.lang = new_lang;
                self.monitor.ru = new_lang.is_ru();
                self.prefs.save();
            }

            if ui
                .add(
                    egui::Slider::new(&mut self.local.prefs.ui_scale, crate::state::UI_SCALE)
                        .text(tr(lang, "Масштаб интерфейса", "UI scale")),
                )
                .changed()
            {
                ctx.set_zoom_factor(self.local.prefs.ui_scale);
                self.prefs_write();
            }
            if ui
                .checkbox(
                    &mut self.local.prefs.autosave,
                    tr(
                        lang,
                        "Автосохранение черновика",
                        "Keep local recovery drafts",
                    ),
                )
                .changed()
            {
                self.prefs_write();
            }
            if ui
                .checkbox(
                    &mut self.local.prefs.reopen_last,
                    tr(
                        lang,
                        "Открывать последний проект при запуске",
                        "Reopen the last project at startup",
                    ),
                )
                .on_hover_text(tr(
                    lang,
                    "Если остался черновик, сначала откроется главная с кнопкой восстановления.",
                    "An available recovery draft takes priority and opens Home instead.",
                ))
                .changed()
            {
                self.prefs_write();
            }
        });
        self.controls_ui(ui);
        widgets::card(ui, |ui| {
            ui.heading(tr(
                lang,
                "Оверлей-монитор поверх игры",
                "Session Monitor Overlay",
            ));
            self.monitor.ru = lang.is_ru();
            self.monitor.settings_ui(ui);
        });

        self.diagnostics(ui);
        widgets::card(ui, |ui| {
            ui.heading(tr(lang, "Сброс настроек", "Restore defaults"));
            ui.label(tr(lang,"Интерфейс, горячие клавиши и калибровка вернутся к исходным значениям. Проекты, история и библиотека сохранятся.","Reset the interface, shortcuts and calibration. Projects, history and the library will be kept."));
            if ui
                .button(tr(lang, "Сбросить настройки…", "Reset settings…"))
                .clicked()
            {
                self.shell.confirm_reset = true;
            }
        });
        if self.shell.confirm_reset {
            let modal = egui::Modal::new(egui::Id::unique("reset-studio")).show(&ctx, |ui| {
                ui.set_max_width((ctx.content_rect().width() - 60.).min(380.));
                ui.heading(tr(lang, "Сбросить настройки?", "Reset settings?"));
                ui.label(tr(
                    lang,
                    "Придётся заново настроить сочетания клавиш и калибровку нанесения.",
                    "You will need to reconfigure shortcuts and paint calibration.",
                ));
                ui.horizontal_wrapped(|ui| {
                    if widgets::action(ui, tr(lang, "Сбросить", "Reset")).clicked() {
                        self.shell.confirm_reset = false;
                        self.reset_settings(&ctx);
                    }
                    if ui.button(tr(lang, "Отмена", "Cancel")).clicked() {
                        self.shell.confirm_reset = false;
                    }
                });
            });
            if modal.should_close() {
                self.shell.confirm_reset = false;
            }
        }
    }

    fn reset_settings(&mut self, ctx: &egui::Context) {
        #[cfg(windows)]
        if !self.external_paint.reset_preferences() {
            self.fail(tr(self.prefs.lang,"Не удалось сбросить калибровку. Завершите нанесение и проверьте доступ к папке настроек.","Could not reset calibration. Finish painting and check access to the settings directory."));
            return;
        }
        let prefs = &mut self.local.prefs;
        *prefs = crate::state::Preferences {
            recent: std::mem::take(&mut prefs.recent),
            recent_info: std::mem::take(&mut prefs.recent_info),
            history: std::mem::take(&mut prefs.history),
            ..Default::default()
        };
        self.prefs = Default::default();
        self.prefs.save();
        self.monitor = Default::default();
        self.monitor.ru = self.prefs.lang.is_ru();
        ctx.set_zoom_factor(self.local.prefs.ui_scale);
        self.tell(tr(
            self.prefs.lang,
            "Восстановлены исходные настройки",
            "Defaults restored",
        ));
        self.reset_controls(ctx);
        self.prefs_write();
    }

    pub(in super::super) fn projects_tab(&mut self, ui: &mut Ui) {
        let lang = self.prefs.lang;
        let ctx = ui.ctx().clone();
        widgets::heading(
            ui,
            "WIPEINK",
            tr(lang, "Проекты", "Projects"),
            tr(
                lang,
                "Сохраните слои в проекте или пакете. Экспорт PNG объединяет их в одно изображение.",
                "Projects and packs keep your layers. PNG exports a single flat image.",
            ),
        );
        widgets::card(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.heading(tr(lang, "Проекты и черновики", "Projects & Drafts"));
            ui.horizontal_wrapped(|ui| {
                if ui.button(tr(lang, "Новый проект", "New project")).clicked() {
                    self.ask_replace(Replace::New, &ctx);
                }
                if ui
                    .button(tr(lang, "Открыть .wipeink", "Open project"))
                    .clicked()
                {
                    self.choose_open(&ctx);
                }
                if ui.button(tr(lang, "Сохранить как…", "Save As…")).clicked() {
                    self.save(true);
                }
                if ui.button(tr(lang, "Экспорт PNG", "Export PNG")).clicked() {
                    self.export_png();
                }
                if ui
                    .button(tr(lang, "Экспорт пакета", "Export pack"))
                    .clicked()
                {
                    self.export_pack();
                }
            });
            self.recover_button(ui);
            ui.separator();
            ui.strong(tr(lang, "Недавние проекты", "Recent projects"));
            self.recent_projects(ui, usize::MAX);
        });

        widgets::card(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.heading(tr(lang, "История нанесений", "Session History"));
            if self.local.prefs.history.is_empty() {
                ui.label(
                    RichText::new(tr(lang, "Пока нет завершённых сессий.", "No sessions yet."))
                        .color(MUTED),
                );
            } else {
                egui::ScrollArea::both()
                    .id_salt("projects-history-scroll")
                    .max_height(180.0)
                    .show(ui, |ui| {
                        egui::Grid::new("history-grid")
                            .num_columns(4)
                            .striped(true)
                            .spacing([12.0, 6.0])
                            .show(ui, |ui| {
                                for title in [
                                    tr(lang, "Окно", "Target"),
                                    tr(lang, "Итог", "Status"),
                                    tr(lang, "Штрихи", "Strokes"),
                                    tr(lang, "Время", "Time"),
                                ] {
                                    ui.strong(title);
                                }
                                ui.end_row();
                                for entry in &self.local.prefs.history {
                                    ui.label(&entry.plan);
                                    ui.colored_label(
                                        if entry.finished { SUCCESS } else { ACCENT },
                                        if entry.finished {
                                            tr(lang, "Готово", "Done")
                                        } else {
                                            tr(lang, "Стоп", "Stopped")
                                        },
                                    );
                                    ui.label(entry.strokes.to_string());
                                    ui.label(format!(
                                        "{:.1} {}",
                                        entry.elapsed_ms as f64 / 1000.0,
                                        tr(lang, "с", "s")
                                    ));
                                    ui.end_row();
                                }
                            });
                    });
            }
        });
        let mut palette = self.project.palette.clone();
        widgets::card(ui, |ui| {
            ui.collapsing(
                tr(lang, "Палитра проекта", "Project palette"),
                |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr(lang, "Профиль:", "Profile:"));
                        ui.text_edit_singleline(&mut palette.name);
                        if ui.button(tr(lang, "Сбросить", "Reset")).clicked() {
                            palette = art::Palette::default();
                        }
                        if ui.button(tr(lang, "Импорт JSON", "Import")).clicked()
                            && let Some(path) = self
                                .dialog
                                .clone()
                                .set_title(tr(
                                    lang,
                                    "WipeInk — Импорт палитры",
                                    "WipeInk — Import palette",
                                ))
                                .add_filter(
                                    tr(lang, "Профиль палитры", "Palette profile"),
                                    &["json"],
                                )
                                .pick_file()
                        {
                            let mut bytes = Vec::new();
                            match fs::File::open(path)
                                .and_then(|file| file.take(65_537).read_to_end(&mut bytes))
                            {
                                Ok(size) if size <= 65_536 => {
                                    match art::Palette::from_profile_json(&bytes) {
                                        Ok(profile) => palette = profile,
                                        Err(error) => self.fail(format!(
                                            "{}: {error}",
                                            tr(
                                                lang,
                                                "Недопустимый профиль палитры",
                                                "Palette profile rejected"
                                            )
                                        )),
                                    }
                                }
                                Ok(_) => self.fail(tr(
                                    lang,
                                    "Профиль палитры больше 64 КиБ.",
                                    "Palette profile exceeds 64 KiB.",
                                )),
                                Err(error) => self.fail(format!(
                                    "{}: {error}",
                                    tr(
                                        lang,
                                        "Не удалось прочитать профиль палитры",
                                        "Cannot read palette profile"
                                    )
                                )),
                            }
                        }
                        if ui.button(tr(lang, "Экспорт JSON", "Export")).clicked()
                            && let Some(path) = self
                                .dialog
                                .clone()
                                .set_title(tr(
                                    lang,
                                    "WipeInk — Экспорт палитры",
                                    "WipeInk — Export palette",
                                ))
                                .add_filter(
                                    tr(lang, "Профиль палитры", "Palette profile"),
                                    &["json"],
                                )
                                .set_file_name("Palette.json")
                                .save_file()
                        {
                            match palette.to_profile_json() {
                                Ok(bytes) => match atomic_write(&extension(path, "json"), &bytes) {
                                    Ok(()) => self.tell(tr(
                                        lang,
                                        "Палитра экспортирована",
                                        "Palette exported",
                                    )),
                                    Err(error) => self.fail(format!(
                                        "{}: {error}",
                                        tr(lang, "Ошибка экспорта", "Export failed")
                                    )),
                                },
                                Err(error) => self.fail(format!(
                                    "{}: {error}",
                                    tr(lang, "Ошибка экспорта", "Export failed")
                                )),
                            }
                        }
                    });
                    let mut remove = None;
                    ui.horizontal_wrapped(|ui| {
                        let can_remove = palette.colors.len() > 1;
                        for (index, color) in palette.colors.iter_mut().enumerate() {
                            ui.push_id(index, |ui| {
                                let response = ui.color_edit_button_srgb(color);
                                response.context_menu(|ui| {
                                    if ui
                                        .add_enabled(
                                            can_remove,
                                            egui::Button::new(tr(lang, "Удалить", "Delete")),
                                        )
                                        .clicked()
                                    {
                                        remove = Some(index);
                                        ui.close();
                                    }
                                });
                            });
                        }
                        if ui
                            .add_enabled(
                                palette.colors.len() < project::MAX_PALETTE_COLORS,
                                egui::Button::new("+"),
                            )
                            .clicked()
                        {
                            palette.colors.push([128, 128, 128]);
                        }
                    });
                    if let Some(index) = remove {
                        palette.colors.remove(index);
                    }
                },
            );
        });
        if palette != self.project.palette
            && !palette.name.trim().is_empty()
            && palette.name.len() <= project::MAX_NAME_BYTES
        {
            self.checkpoint();
            self.project.palette = palette;
            self.changed();
        }
    }

    fn diagnostics(&mut self, ui: &mut Ui) {
        let lang = self.prefs.lang;
        let ctx = ui.ctx().clone();
        widgets::card(ui, |ui| {
            ui.collapsing(
                tr(
                    lang,
                    "Диагностика и клавиши нанесения",
                    "Diagnostics & paint shortcuts",
                ),
                |ui| {
                    egui::Grid::new("shortcuts")
                        .striped(true)
                        .spacing([26.0, 6.0])
                        .show(ui, |ui| {
                            for (key, meaning) in [
                                (
                                    "Ctrl+Shift+F9",
                                    tr(
                                        lang,
                                        "Старт / продолжить нанесение",
                                        "Start / resume painting",
                                    ),
                                ),
                                (
                                    "Ctrl+Shift+F10 / Esc",
                                    tr(lang, "Экстренная остановка", "Emergency stop"),
                                ),
                                (
                                    "Ctrl+Shift+F8",
                                    tr(
                                        lang,
                                        "Ручной захват точки под курсором",
                                        "Manual hover capture",
                                    ),
                                ),
                            ] {
                                ui.monospace(key);
                                ui.label(meaning);
                                ui.end_row();
                            }
                        });
                    ui.separator();
                    let report = format!(
                        "WipeInk {} | {} {} | assets={} layers={} swatches={} render={}",
                        env!("CARGO_PKG_VERSION"),
                        std::env::consts::OS,
                        std::env::consts::ARCH,
                        self.project.assets.len(),
                        self.project.layers.len(),
                        self.project.palette.colors.len(),
                        self.rendered.as_ref().map_or_else(
                            || "—".to_owned(),
                            |value| format!("{:.1} ms", value.elapsed.as_secs_f64() * 1000.0)
                        )
                    );
                    ui.monospace(&report);
                    if ui.button(tr(lang, "Копировать отчёт без личных данных", "Copy privacy-safe report")).clicked() {
                        let mut report = format!(
                            "{report}\nUI zoom={:.0}% | pixels/point={:.2}",
                            ctx.zoom_factor() * 100.0, ctx.pixels_per_point()
                        );
                        #[cfg(windows)]
                        if let Some(attached) = &self.external_paint.attached {
                            let [w, h] = attached.geometry.size;
                            report.push_str(&format!("\nCapture={w}x{h} dpi={} editor={:?} swatches={} slider={}",
                                attached.geometry.dpi, self.external_paint.detected_editor,
                                self.external_paint.profile.swatches.len(),
                                self.external_paint.profile.slider_track.is_some()));
                        }
                        let events = crate::state::recent_errors();
                        if !events.is_empty() {
                            report.push_str("\nRecent events (Unix time):\n");
                            report.push_str(&events);
                        }
                        ctx.copy_text(report);
                        self.tell(tr(lang, "Отчёт скопирован", "Report copied"));
                    }
                    ui.small(tr(lang,
                        "Локальный журнал errors.log: только время и категория ошибки. Отчёт не отправляется автоматически.",
                        "Local errors.log contains time and category only. Reports are never sent automatically."));
                },
            );
        });
    }
}

fn atomic_write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut temporary =
        tempfile::NamedTempFile::new_in(path.parent().unwrap_or_else(|| Path::new(".")))?;
    temporary.write_all(bytes)?;
    temporary.as_file().sync_all()?;
    temporary.persist(path)?;
    Ok(())
}
