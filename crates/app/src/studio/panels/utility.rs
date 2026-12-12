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
            tr(lang, "Настройки и проекты", "Settings & Projects"),
            tr(
                lang,
                "Язык, масштаб, оверлей-монитор, история сессий и палитра.",
                "Language, UI scale, monitor overlay, session history, and palette.",
            ),
        );

        // 1. Language, scale, autosave
        widgets::card(ui, |ui| {
            ui.heading(tr(lang, "Интерфейс и язык", "Interface & Language"));
            let mut new_lang = self.prefs.lang;
            ui.horizontal(|ui| {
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
        });

        // 2. Monitor overlay
        widgets::card(ui, |ui| {
            ui.heading(tr(
                lang,
                "Оверлей-монитор поверх игры",
                "Session Monitor Overlay",
            ));
            self.monitor.ru = lang.is_ru();
            self.monitor.settings_ui(ui);
        });

        // 3. Projects, Packs, Recovery & Session History
        ui.columns(2, |cols| {
            widgets::card(&mut cols[0], |ui| {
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
                if let Some(path) = self.local.recovery().filter(|p| p.is_file())
                    && widgets::action(ui, tr(lang, "Восстановить черновик", "Recover draft"))
                        .clicked()
                {
                    self.ask_replace(Replace::Recover(path), &ctx);
                }
                if !self.local.prefs.recent.is_empty() {
                    ui.separator();
                    ui.small(tr(lang, "Недавние проекты:", "Recent projects:"));
                    let mut open = None;
                    for path in &self.local.prefs.recent {
                        if ui.button(display_file(path)).clicked() {
                            open = Some(path.clone());
                        }
                    }
                    if let Some(path) = open {
                        self.ask_replace(Replace::Open(path), &ctx);
                    }
                }
            });

            widgets::card(&mut cols[1], |ui| {
                ui.heading(tr(lang, "История нанесений", "Session History"));
                if self.local.prefs.history.is_empty() {
                    ui.label(
                        RichText::new(tr(lang, "Пока нет завершённых сессий.", "No sessions yet."))
                            .color(MUTED),
                    );
                } else {
                    egui::ScrollArea::vertical()
                        .id_salt("settings-history-scroll")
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
                                            "{:.1}s",
                                            entry.elapsed_ms as f64 / 1000.0
                                        ));
                                        ui.end_row();
                                    }
                                });
                        });
                }
            });
        });

        // 5. Optional Mannequin (Body Studio) toggle
        widgets::card(ui, |ui| {
            ui.heading(tr(
                lang,
                "Дополнительно: манекен (Body Studio)",
                "Advanced: Mannequin Layout (Body Studio)",
            ));
            self.source_selector(ui);
            self.body_mannequin_section(ui);
        });

        // 6. Palette editor (collapsible so Settings stays crisp)
        let mut palette = self.project.palette.clone();
        widgets::card(ui, |ui| {
            ui.collapsing(
                tr(
                    lang,
                    "🎨 Палитра проекта (редактор цветов)",
                    "🎨 Project Palette Editor",
                ),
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
                                .set_title("WipeInk — Import palette")
                                .add_filter("Palette profile", &["json"])
                                .pick_file()
                        {
                            let mut bytes = Vec::new();
                            match fs::File::open(path)
                                .and_then(|file| file.take(65_537).read_to_end(&mut bytes))
                            {
                                Ok(size) if size <= 65_536 => {
                                    match art::Palette::from_profile_json(&bytes) {
                                        Ok(profile) => palette = profile,
                                        Err(error) => {
                                            self.fail(format!("Palette profile rejected: {error}"))
                                        }
                                    }
                                }
                                Ok(_) => self.fail("Palette profile exceeds 64 KiB."),
                                Err(error) => {
                                    self.fail(format!("Cannot read palette profile: {error}"))
                                }
                            }
                        }
                        if ui.button(tr(lang, "Экспорт JSON", "Export")).clicked()
                            && let Some(path) = self
                                .dialog
                                .clone()
                                .set_title("WipeInk — Export palette")
                                .add_filter("Palette profile", &["json"])
                                .set_file_name("Palette.json")
                                .save_file()
                        {
                            match palette.to_profile_json() {
                                Ok(bytes) => match atomic_write(&extension(path, "json"), &bytes) {
                                    Ok(()) => self.tell("Palette exported"),
                                    Err(error) => self.fail(format!("Export failed: {error}")),
                                },
                                Err(error) => self.fail(format!("Export failed: {error}")),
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
                                        .add_enabled(can_remove, egui::Button::new("Удалить"))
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

        // 7. Hotkeys & Diagnostics
        widgets::card(ui, |ui| {
            ui.collapsing(
                tr(
                    lang,
                    "⌨ Горячие клавиши и диагностика",
                    "⌨ Shortcuts & Diagnostics",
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
                                (
                                    "Ctrl+I / Ctrl+O / Ctrl+S",
                                    tr(
                                        lang,
                                        "Импорт / Открыть / Сохранить",
                                        "Import / Open / Save",
                                    ),
                                ),
                                (
                                    "Ctrl+Z / Ctrl+Y",
                                    tr(lang, "Отмена / Повтор", "Undo / Redo"),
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

fn display_file(path: &Path) -> &str {
    path.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("Project file")
}

fn atomic_write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut temporary =
        tempfile::NamedTempFile::new_in(path.parent().unwrap_or_else(|| Path::new(".")))?;
    temporary.write_all(bytes)?;
    temporary.as_file().sync_all()?;
    temporary.persist(path)?;
    Ok(())
}
