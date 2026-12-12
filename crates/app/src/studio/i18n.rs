use std::{
    fs::{self, File},
    io::{Read, Write},
    path::PathBuf,
};

use serde::{Deserialize, Serialize};
use wipeink_core::project::Source;

const STUDIO_PREFS_FILE: &str = "wipeink_studio_prefs.json";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Lang {
    Ru,
    En,
}

impl Default for Lang {
    fn default() -> Self {
        #[cfg(windows)]
        {
            if crate::external_win::system_prefers_russian() {
                Self::Ru
            } else {
                Self::En
            }
        }
        #[cfg(not(windows))]
        {
            Self::En
        }
    }
}

impl Lang {
    pub(crate) const fn is_ru(self) -> bool {
        matches!(self, Self::Ru)
    }

    pub(crate) const fn code(self) -> &'static str {
        match self {
            Self::Ru => "RU",
            Self::En => "EN",
        }
    }
}

#[inline]
pub(crate) const fn tr(lang: Lang, ru: &'static str, en: &'static str) -> &'static str {
    match lang {
        Lang::Ru => ru,
        Lang::En => en,
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct StudioPrefs {
    pub lang: Lang,
    #[serde(alias = "use_mannequin_layout", deserialize_with = "read_source")]
    pub source: Source,
}

fn read_source<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Source, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Preference {
        Source(Source),
        Legacy(bool),
    }
    Ok(match Preference::deserialize(input)? {
        Preference::Source(source) => source,
        Preference::Legacy(true) => Source::Mannequin,
        Preference::Legacy(false) => Source::Selected,
    })
}

impl StudioPrefs {
    pub(crate) fn load() -> Self {
        let Some(path) = prefs_path() else {
            return Self::default();
        };
        let mut bytes = Vec::new();
        let Ok(file) = File::open(path) else {
            return Self::default();
        };
        if file.take(131_073).read_to_end(&mut bytes).is_err() || bytes.len() > 131_072 {
            return Self::default();
        }
        serde_json::from_slice(&bytes).unwrap_or_default()
    }

    pub(crate) fn save(&self) {
        let Some(path) = prefs_path() else {
            return;
        };
        let Some(dir) = path.parent() else {
            return;
        };
        if fs::create_dir_all(dir).is_err() {
            return;
        }
        let Ok(bytes) = serde_json::to_vec_pretty(self) else {
            return;
        };
        if let Ok(mut tmp) = tempfile::NamedTempFile::new_in(dir)
            && tmp.write_all(&bytes).is_ok()
            && tmp.as_file().sync_all().is_ok()
        {
            let _ = tmp.persist(path);
        }
    }
}

fn prefs_path() -> Option<PathBuf> {
    super::session::app_data_dir().map(|dir| dir.join(STUDIO_PREFS_FILE))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_mannequin_preference_keeps_its_meaning() {
        for (old, expected) in [(true, Source::Mannequin), (false, Source::Selected)] {
            let prefs: StudioPrefs = serde_json::from_value(serde_json::json!({
                "lang": "En",
                "use_mannequin_layout": old,
            }))
            .unwrap();
            assert_eq!(prefs.source, expected);
        }
    }
}
