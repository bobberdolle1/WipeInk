use std::{
    fs::{self, File},
    io::{Read, Write},
    path::PathBuf,
};

use serde::{Deserialize, Serialize};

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
    pub use_mannequin_layout: bool,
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
    let dir = if let Some(path) = std::env::var_os("WIPEINK_DATA_DIR").filter(|p| !p.is_empty()) {
        PathBuf::from(path)
    } else if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("WipeInk"))?
    } else {
        std::env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/state"))
            })?
            .join("wipeink")
    };
    Some(dir.join(STUDIO_PREFS_FILE))
}
