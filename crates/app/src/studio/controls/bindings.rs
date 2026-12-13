use std::collections::BTreeMap;

use eframe::egui::{Event, Key};
use serde::{Deserialize, Serialize};

use super::{Lang, tr};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub(in crate::studio) enum Action {
    Import,
    Open,
    Save,
    SaveAs,
    Paste,
    Undo,
    Redo,
    Copy,
    Fullscreen,
}

impl Action {
    pub(super) const ALL: [Self; 9] = [
        Self::Import,
        Self::Open,
        Self::Save,
        Self::SaveAs,
        Self::Paste,
        Self::Undo,
        Self::Redo,
        Self::Copy,
        Self::Fullscreen,
    ];

    pub(super) fn label(self, lang: Lang) -> &'static str {
        match self {
            Self::Import => tr(lang, "Импорт изображения", "Import image"),
            Self::Open => tr(lang, "Открыть проект", "Open project"),
            Self::Save => tr(lang, "Сохранить", "Save"),
            Self::SaveAs => tr(lang, "Сохранить как…", "Save as…"),
            Self::Paste => tr(lang, "Вставить изображение", "Paste image"),
            Self::Undo => tr(lang, "Отменить", "Undo"),
            Self::Redo => tr(lang, "Повторить", "Redo"),
            Self::Copy => tr(lang, "Копировать результат", "Copy result"),
            Self::Fullscreen => tr(lang, "На весь экран", "Fullscreen editor"),
        }
    }

    pub(super) fn standard(self) -> Chord {
        Chord {
            ctrl: self != Self::Fullscreen,
            shift: self == Self::SaveAs,
            key: match self {
                Self::Import => Key::I,
                Self::Open => Key::O,
                Self::Save | Self::SaveAs => Key::S,
                Self::Paste => Key::V,
                Self::Undo => Key::Z,
                Self::Redo => Key::Y,
                Self::Copy => Key::C,
                Self::Fullscreen => Key::F11,
            },
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub(super) struct Chord {
    ctrl: bool,
    shift: bool,
    key: Key,
}

impl From<Chord> for String {
    fn from(chord: Chord) -> Self {
        let ctrl = if chord.ctrl { "Ctrl+" } else { "" };
        let shift = if chord.shift { "Shift+" } else { "" };
        format!("{ctrl}{shift}{}", chord.key.name())
    }
}

impl TryFrom<String> for Chord {
    type Error = &'static str;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        let ctrl = value.strip_prefix("Ctrl+");
        let rest = ctrl.unwrap_or(&value);
        let shift = rest.strip_prefix("Shift+");
        Ok(Self {
            ctrl: ctrl.is_some(),
            shift: shift.is_some(),
            key: Key::from_name(shift.unwrap_or(rest)).ok_or("unknown key")?,
        })
    }
}

impl Chord {
    pub(super) fn from_event(event: &Event) -> Option<Self> {
        match event {
            // egui-winit translates these commands *instead of* delivering the key press.
            Event::Copy => Some(Action::Copy.standard()),
            Event::Paste(_) | Event::PasteImage(_) => Some(Action::Paste.standard()),
            Event::Key {
                key,
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } if !modifiers.alt && !modifiers.mac_cmd => Some(Self {
                ctrl: modifiers.ctrl,
                shift: modifiers.shift,
                key: *key,
            }),
            _ => None,
        }
    }

    fn allowed(self, action: Action) -> bool {
        if self.ctrl && self.shift && matches!(self.key, Key::F8 | Key::F9 | Key::F10) {
            return false; // Registered desktop painting controls, even when currently inactive.
        }
        if (Key::F1..=Key::F12).contains(&self.key) {
            return true;
        }
        if !self.ctrl || !(Key::A..=Key::Z).contains(&self.key) {
            return false;
        }
        // Never reinterpret a native clipboard event as a different project operation.
        self.shift
            || match self.key {
                Key::C => action == Action::Copy,
                Key::V => action == Action::Paste,
                Key::X => false,
                _ => true,
            }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Problem {
    Reserved,
    Conflict(Action),
}

/// Save only custom chords, by action name so adding a command cannot shift existing bindings.
#[derive(Default, Serialize, Deserialize)]
#[serde(transparent)]
pub(super) struct Bindings(BTreeMap<Action, Chord>);

impl Bindings {
    pub(super) fn get(&self, action: Action) -> Chord {
        self.0
            .get(&action)
            .copied()
            .unwrap_or_else(|| action.standard())
    }

    pub(super) fn action(&self, event: &Event) -> Option<Action> {
        let chord = Chord::from_event(event)?;
        Action::ALL
            .into_iter()
            .find(|&action| self.get(action) == chord)
    }

    fn check(&self, action: Action, chord: Chord) -> Result<(), Problem> {
        if !chord.allowed(action) {
            return Err(Problem::Reserved);
        }
        if let Some(other) = Action::ALL
            .into_iter()
            .find(|&other| other != action && self.get(other) == chord)
        {
            return Err(Problem::Conflict(other));
        }
        Ok(())
    }

    pub(super) fn valid(&self) -> bool {
        self.0
            .iter()
            .all(|(&action, &chord)| self.check(action, chord).is_ok())
    }

    pub(super) fn assign(&mut self, action: Action, chord: Chord) -> Result<(), Problem> {
        self.check(action, chord)?;
        if chord == action.standard() {
            self.0.remove(&action);
        } else {
            self.0.insert(action, chord);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Modifiers;

    fn press(key: Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    #[test]
    fn modifiers_are_exact_and_reserved_shortcuts_cannot_be_loaded() {
        let bindings = Bindings::default();
        let save_as = press(Key::S, Modifiers::CTRL | Modifiers::SHIFT);
        assert_eq!(bindings.action(&save_as), Some(Action::SaveAs));
        assert_eq!(
            bindings.action(&press(Key::S, Modifiers::CTRL | Modifiers::ALT)),
            None
        );
        for json in [
            r#"{"Open":"Ctrl+Shift+F10"}"#,
            r#"{"Save":"Escape"}"#,
            r#"{"Save":"Ctrl+O"}"#,
            r#"{"Save":"Ctrl+V","Paste":"F12"}"#,
        ] {
            assert!(!serde_json::from_str::<Bindings>(json).unwrap().valid());
        }
    }

    #[test]
    fn native_clipboard_events_respect_custom_bindings() {
        let mut bindings = Bindings::default();
        let paste = Event::PasteImage(Default::default());
        assert_eq!(bindings.action(&paste), Some(Action::Paste));
        assert_eq!(bindings.action(&Event::Copy), Some(Action::Copy));
        let replacement = press(Key::V, Modifiers::CTRL | Modifiers::SHIFT);
        let chord = Chord::from_event(&replacement).unwrap();
        bindings.assign(Action::Paste, chord).unwrap();
        assert_eq!(bindings.action(&paste), None);
        assert_eq!(bindings.action(&Event::Paste("text".into())), None);
        assert_eq!(bindings.action(&replacement), Some(Action::Paste));
        assert_eq!(
            bindings.assign(Action::Copy, chord),
            Err(Problem::Conflict(Action::Paste))
        );
        assert_eq!(bindings.action(&Event::Copy), Some(Action::Copy));
    }
}
