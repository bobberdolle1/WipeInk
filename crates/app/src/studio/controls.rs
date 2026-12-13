mod bindings;
pub(in crate::studio) mod update;

use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

use eframe::egui::{self, Key, RichText, Ui};
use serde::{Deserialize, Serialize};

use super::{Lang, Page, Studio, session, tr};
use crate::widgets::{self, ACCENT, MUTED, WARN};
pub(super) use bindings::Action;
use bindings::{Bindings, Chord, Problem};

const FILE: &str = "wipeink_controls.json";
const MAX_PREFS_BYTES: u64 = 16_384;

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct Preferences {
    seen_version: Option<update::Version>,
    shortcuts: Bindings,
}

impl Preferences {
    fn load(dir: &Path) -> io::Result<Self> {
        let file = match File::open(dir.join(FILE)) {
            Ok(file) => file,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(err) => return Err(err),
        };
        let mut bytes = Vec::new();
        file.take(MAX_PREFS_BYTES + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_PREFS_BYTES {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let prefs: Self = serde_json::from_slice(&bytes)?;
        if !prefs.shortcuts.valid() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(prefs)
    }

    fn save(&self, dir: &Path) -> io::Result<()> {
        fs::create_dir_all(dir)?;
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        file.write_all(&serde_json::to_vec_pretty(self)?)?;
        file.as_file().sync_all()?;
        file.persist(dir.join(FILE))?;
        Ok(())
    }
}

pub(super) struct Controls {
    dir: Option<PathBuf>,
    prefs: Preferences,
    storage_error: bool,
    updates: update::Updates,
    news: bool,
    fullscreen: bool,
    capture: Option<Action>,
    problem: Option<Problem>,
}

impl Default for Controls {
    fn default() -> Self {
        Self::load(session::app_data_dir())
    }
}

impl Controls {
    fn load(dir: Option<PathBuf>) -> Self {
        let loaded = dir.as_deref().and_then(|dir| Preferences::load(dir).ok());
        let storage_error = loaded.is_none();
        let prefs = loaded.unwrap_or_default();
        let news = match prefs.seen_version {
            Some(seen) => seen < update::current(),
            // Versions before 0.4.2 had no version marker. Do not interrupt a new installation.
            None => dir.as_deref().is_some_and(|dir| {
                [
                    "preferences.json",
                    "wipeink_studio_prefs.json",
                    "wipeink_external_calibration.json",
                    "wipeink_checkpoint.json",
                    "recovery.wipeink",
                ]
                .iter()
                .any(|file| dir.join(file).is_file())
            }),
        };
        let mut controls = Self {
            dir,
            prefs,
            storage_error,
            updates: update::Updates::default(),
            news,
            fullscreen: false,
            capture: None,
            problem: None,
        };
        if !news && !storage_error {
            controls.mark_seen();
        }
        controls
    }

    fn mark_seen(&mut self) {
        let current = update::current();
        if self.prefs.seen_version.is_none_or(|seen| seen < current) {
            self.prefs.seen_version = Some(current);
            self.persist();
        }
    }

    fn persist(&mut self) {
        self.storage_error = self
            .dir
            .as_deref()
            .is_none_or(|dir| self.prefs.save(dir).is_err());
    }

    pub(super) fn hint(&self, action: Action) -> String {
        self.prefs.shortcuts.get(action).into()
    }

    fn assign(&mut self, action: Action, chord: Chord) {
        match self.prefs.shortcuts.assign(action, chord) {
            Err(problem) => self.problem = Some(problem),
            Ok(()) => {
                self.capture = None;
                self.problem = None;
                self.persist();
            }
        }
    }

    fn capture_ui(&mut self, ctx: &egui::Context, lang: Lang) {
        let Some(action) = self.capture else { return };
        let modal = egui::Modal::new(egui::Id::unique("editor-binding")).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 48.0).clamp(120.0, 410.0));
            widgets::eyebrow(ui, tr(lang, "НОВОЕ СОЧЕТАНИЕ", "NEW SHORTCUT"));
            ui.heading(action.label(lang));
            ui.label(tr(
                lang,
                "Нажмите Ctrl + букву или F1–F12. Можно добавить Shift, а к F-клавишам — Ctrl.",
                "Press Ctrl + a letter or F1–F12. You can add Shift, or Ctrl to a function key.",
            ));
            match self.problem {
                Some(Problem::Conflict(other)) => {
                    ui.colored_label(
                        WARN,
                        format!(
                            "{}: {}",
                            tr(lang, "Уже назначено", "Already used by"),
                            other.label(lang)
                        ),
                    );
                }
                Some(Problem::Reserved) => {
                    ui.colored_label(
                        WARN,
                        tr(
                            lang,
                            "Недоступное сочетание. Выберите другое.",
                            "Shortcut unavailable. Choose another.",
                        ),
                    );
                }
                None => {}
            }
            ui.horizontal_wrapped(|ui| {
                let standard = String::from(action.standard());
                if ui
                    .button(format!(
                        "{}: {standard}",
                        tr(lang, "По умолчанию", "Default")
                    ))
                    .on_hover_text(tr(
                        lang,
                        "Восстановить это сочетание",
                        "Restore this shortcut",
                    ))
                    .clicked()
                {
                    self.assign(action, action.standard());
                }
                if ui
                    .button(tr(lang, "Отмена · Esc", "Cancel · Esc"))
                    .clicked()
                {
                    self.capture = None;
                }
            });
        });
        if modal.should_close() {
            self.capture = None;
        }
    }

    fn binding_row(&mut self, ui: &mut Ui, action: Action, lang: Lang) {
        ui.horizontal_wrapped(|ui| {
            let chord = self.prefs.shortcuts.get(action);
            let button = egui::Button::new(RichText::new(String::from(chord)).strong())
                .selected(chord != action.standard());
            if ui
                .add_sized([138.0, 31.0], button)
                .on_hover_text(tr(
                    lang,
                    "Нажмите, чтобы изменить сочетание",
                    "Click to change shortcut",
                ))
                .clicked()
            {
                self.problem = None;
                self.capture = Some(action);
            }
            ui.label(action.label(lang));
        });
    }

    fn bindings_ui(&mut self, ui: &mut Ui, lang: Lang) {
        widgets::card(ui, |ui| {
            widgets::eyebrow(ui, tr(lang, "КЛАВИШИ РЕДАКТОРА", "EDITOR SHORTCUTS"));
            ui.label(RichText::new(tr(
                lang,
                "Нажмите на сочетание, чтобы изменить его. Во время ввода текста сочетания редактора не действуют.",
                "Click a shortcut to change it. Editor shortcuts are inactive while typing.",
            )).color(MUTED));
            if ui.available_width() >= 710.0 {
                ui.columns(2, |cols| {
                    for (index, action) in Action::ALL.into_iter().enumerate() {
                        self.binding_row(
                            &mut cols[index / Action::ALL.len().div_ceil(2)],
                            action,
                            lang,
                        );
                    }
                });
            } else {
                for action in Action::ALL {
                    self.binding_row(ui, action, lang);
                }
            }
            ui.label(
                RichText::new(tr(
                    lang,
                    "Esc и Ctrl+Shift+F8/F9/F10 закреплены за управлением нанесением.",
                    "Esc and Ctrl+Shift+F8/F9/F10 are reserved for painting controls.",
                ))
                .small()
                .color(MUTED),
            );
            if ui
                .button(tr(lang, "Сбросить сочетания", "Reset shortcuts"))
                .on_hover_text(tr(
                    lang,
                    "Не меняет другие настройки",
                    "Leaves other settings unchanged",
                ))
                .clicked()
            {
                self.prefs.shortcuts = Bindings::default();
                self.persist();
            }
            if self.storage_error {
                ui.colored_label(
                    WARN,
                    tr(
                        lang,
                        "Ошибка файла настроек клавиш. Изменения могут не сохраниться.",
                        "Shortcut settings file error. Changes may not persist.",
                    ),
                );
            }
        });
        self.capture_ui(ui.ctx(), lang);
    }
}

fn take_shortcut<T>(ctx: &egui::Context, map: impl Fn(&egui::Event) -> Option<T>) -> Option<T> {
    ctx.input_mut(|input| {
        let (index, value) = input
            .events
            .iter()
            .enumerate()
            .find_map(|(index, event)| map(event).map(|value| (index, value)))?;
        input.events.remove(index);
        Some(value)
    })
}

impl Studio {
    pub(super) fn shortcuts(&mut self, ctx: &egui::Context) {
        let escape = ctx.input(|input| input.key_pressed(Key::Escape));
        // Stop even over a modal or a focused text field. Leave Esc for that widget too.
        #[cfg(windows)]
        if escape {
            self.external_paint.stop();
        }
        if self.replace.is_some() {
            if escape {
                self.replace = None;
                ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, Key::Escape));
            }
            return;
        }
        if self.controls.news {
            return;
        }
        if let Some(action) = self.controls.capture {
            if !escape && let Some(chord) = take_shortcut(ctx, Chord::from_event) {
                self.controls.assign(action, chord);
            }
            return;
        }
        if ctx.egui_wants_keyboard_input()
            || ctx.memory(|memory| memory.top_modal_layer().is_some())
            || egui::Popup::is_any_open(ctx)
        {
            return;
        }
        if escape {
            if self.is_fullscreen() {
                self.toggle_fullscreen(ctx);
            }
            return;
        }
        let action = take_shortcut(ctx, |event| self.controls.prefs.shortcuts.action(event));
        match action {
            Some(Action::Import) => self.choose_art(ctx),
            Some(Action::Open) => self.choose_open(ctx),
            Some(Action::Save | Action::SaveAs) => {
                self.save(action == Some(Action::SaveAs));
            }
            Some(Action::Paste) => self.import_paste(),
            Some(Action::Undo) => self.undo(),
            Some(Action::Redo) => self.redo(),
            Some(Action::Copy) => self.copy_result(),
            Some(Action::Fullscreen) => self.toggle_fullscreen(ctx),
            None => {}
        }
    }

    pub(super) fn controls_ui(&mut self, ui: &mut Ui) {
        let lang = self.prefs.lang;
        self.controls.updates.ui(ui, lang);
        self.controls.bindings_ui(ui, lang);
    }

    pub(super) fn reset_controls(&mut self, ctx: &egui::Context) {
        if self.is_fullscreen() {
            self.toggle_fullscreen(ctx);
        }
        self.controls.capture = None;
        self.controls.problem = None;
        self.controls.prefs.shortcuts = Bindings::default();
        self.controls.persist();
    }

    pub(super) fn toggle_fullscreen(&mut self, ctx: &egui::Context) {
        self.controls.fullscreen = !self.controls.fullscreen;
        if self.controls.fullscreen {
            self.page = Page::Designer;
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.controls.fullscreen));
    }

    pub(super) fn is_fullscreen(&self) -> bool {
        self.controls.fullscreen
    }

    pub(super) fn show_news(&mut self) {
        self.controls.news = true;
    }

    pub(super) fn whats_new(&mut self, ctx: &egui::Context) {
        if !self.controls.news || self.replace.is_some() || self.controls.capture.is_some() {
            return;
        }
        let lang = self.prefs.lang;
        let rect = ctx.content_rect();
        let modal = egui::Modal::new(egui::Id::unique("release-notes")).show(ctx, |ui| {
            ui.set_width((rect.width() - 48.0).clamp(120.0, 470.0));
            widgets::eyebrow(ui, concat!("WIPEINK   /   v", env!("CARGO_PKG_VERSION")));
            ui.heading(tr(lang, "Что нового", "What’s new"));
            egui::ScrollArea::vertical()
                .max_height((rect.height() - 180.0).max(80.0))
                .show(ui, |ui| {
                    for (title, body) in [
                        (
                            tr(lang, "Новая главная", "A new home"),
                            tr(lang, "Начните с чистого листа, откройте недавний проект или восстановите работу.", "Start fresh, open a recent project or recover your work."),
                        ),
                        (
                            tr(lang, "Библиотека", "Design library"),
                            tr(lang, "Ищите дизайны, отмечайте избранное и сохраняйте свои эскизы как шаблоны.", "Search designs, mark favorites and save your own work as presets."),
                        ),
                        (
                            tr(lang, "Слои на холсте", "Layers on canvas"),
                            tr(lang, "Перемещайте и масштабируйте слои мышью, меняйте порядок и прозрачность.", "Move and resize layers with the mouse, reorder them and adjust opacity."),
                        ),
                        (
                            tr(lang, "Клавиши и обновления", "Shortcuts and updates"),
                            tr(lang, "Настройте клавиши для полноэкранного режима и копирования результата. Проверка обновлений — в настройках, только по запросу.", "Customize fullscreen and copy shortcuts. Check for updates manually in Settings."),
                        ),
                    ] {
                        ui.label(RichText::new(title).strong().color(ACCENT));
                        ui.label(body);
                    }
                });
            if widgets::action(ui, tr(lang, "Продолжить", "Continue"))
                .on_hover_text(tr(lang, "Открыть снова можно в разделе «Помощь»", "Reopen these notes from Help"))
                .clicked()
            {
                self.controls.news = false;
            }
        });
        if modal.should_close() {
            self.controls.news = false;
        }
        self.controls.mark_seen();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upgrades_show_notes_once_and_keep_custom_shortcuts() {
        let dir = tempfile::tempdir().unwrap();
        let load = || Controls::load(Some(dir.path().to_owned()));
        fs::write(dir.path().join("wipeink_studio_prefs.json"), b"{}").unwrap();
        let mut first = load();
        assert!(first.news);
        first.mark_seen();
        first.assign(Action::Undo, "Ctrl+Shift+U".to_owned().try_into().unwrap());
        let mut next = load();
        assert!(!next.news);
        assert_eq!(next.hint(Action::Undo), "Ctrl+Shift+U");
        next.prefs.seen_version = Some([0, 0, 0]);
        next.persist();
        let upgraded = load();
        assert!(upgraded.news);
        assert_eq!(upgraded.hint(Action::Undo), "Ctrl+Shift+U");
    }

    #[test]
    fn saving_preferences_on_a_clean_install_does_not_trigger_upgrade_notes() {
        let dir = tempfile::tempdir().unwrap();
        let load = || Controls::load(Some(dir.path().to_owned()));
        assert!(!load().news);
        fs::write(dir.path().join("preferences.json"), b"{}").unwrap();
        assert!(!load().news);
    }
}
