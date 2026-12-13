use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

pub(crate) const MAX_RECENTS: usize = 12;
pub(crate) const UI_SCALE: std::ops::RangeInclusive<f32> = 0.85..=2.0;
const MAX_HISTORY: usize = 80;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Entry {
    pub plan: String,
    pub strokes: usize,
    pub elapsed_ms: u64,
    pub finished: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct RecentInfo {
    pub layers: usize,
    pub last_used: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Preferences {
    pub reopen_last: bool,
    pub autosave: bool,
    pub ui_scale: f32,
    pub recent: Vec<PathBuf>,
    // Keep `recent` readable by previous releases, without opening project files on Home.
    pub recent_info: BTreeMap<PathBuf, RecentInfo>,
    pub history: Vec<Entry>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            reopen_last: false,
            autosave: true,
            ui_scale: 1.0,
            recent: Vec::new(),
            recent_info: BTreeMap::new(),
            history: Vec::new(),
        }
    }
}

pub(crate) struct LocalState {
    dir: Option<PathBuf>,
    pub prefs: Preferences,
}

impl LocalState {
    pub(crate) fn new() -> Self {
        let dir = state_root();
        let prefs = dir.as_ref().and_then(|dir| {
            let mut json = Vec::new();
            File::open(dir.join("preferences.json"))
                .ok()?
                .take(524_289)
                .read_to_end(&mut json)
                .ok()?;
            if json.len() > 524_288 {
                return None;
            }
            let mut prefs: Preferences = serde_json::from_slice(&json).ok()?;
            prefs.recent.truncate(MAX_RECENTS);
            prefs.history.truncate(MAX_HISTORY);
            prefs.ui_scale = prefs.ui_scale.clamp(*UI_SCALE.start(), *UI_SCALE.end());
            Some(prefs)
        });
        Self {
            dir,
            prefs: prefs.unwrap_or_default(),
        }
    }

    pub(crate) fn startup_project(&self) -> Option<PathBuf> {
        if !self.prefs.reopen_last || self.recovery().is_some_and(|path| path.is_file()) {
            return None;
        }
        self.prefs
            .recent
            .first()
            .filter(|path| path.is_file())
            .cloned()
    }

    pub(crate) fn recovery(&self) -> Option<PathBuf> {
        let dir = self.dir.as_ref()?;
        fs::create_dir_all(dir).ok()?;
        Some(dir.join("recovery.wipeink"))
    }

    pub(crate) fn clear_recovery(&self) {
        if let Some(path) = self.recovery() {
            let _ = fs::remove_file(path);
        }
    }

    pub(crate) fn remember(&mut self, path: &Path, layers: usize) -> io::Result<()> {
        let prefs = &mut self.prefs;
        prefs.recent.retain(|entry| entry != path);
        prefs.recent.insert(0, path.to_owned());
        prefs.recent.truncate(MAX_RECENTS);
        prefs
            .recent_info
            .retain(|path, _| prefs.recent.contains(path));
        let last_used = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        prefs
            .recent_info
            .insert(path.to_owned(), RecentInfo { layers, last_used });
        self.persist()
    }

    pub(crate) fn log(&mut self, entry: Entry) -> io::Result<()> {
        self.prefs.history.insert(0, entry);
        self.prefs.history.truncate(MAX_HISTORY);
        self.persist()
    }

    pub(crate) fn persist(&self) -> io::Result<()> {
        let dir = self.dir.as_ref().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "No per-user settings directory is available",
            )
        })?;
        fs::create_dir_all(dir)?;
        let bytes = serde_json::to_vec_pretty(&self.prefs)?;
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        file.write_all(&bytes)?;
        file.as_file().sync_all()?;
        file.persist(dir.join("preferences.json"))?;
        Ok(())
    }
}

// Only fixed categories are recorded. Never persist free-form errors, file names,
// window titles or screenshot contents in a diagnostic report.
const ERROR_LOG_LIMIT: u64 = 8192;

pub(crate) fn log_error(category: &'static str) {
    let Some(dir) = state_root() else { return };
    let path = dir.join("errors.log");
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let rotate = path
        .metadata()
        .is_ok_and(|info| info.len() >= ERROR_LOG_LIMIT);
    if let Ok(mut file) = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .append(!rotate)
        .truncate(rotate)
        .open(path)
    {
        let time = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let _ = writeln!(file, "{time} {category}");
    }
}

pub(crate) fn recent_errors() -> String {
    let mut text = String::new();
    if let Some(dir) = state_root()
        && let Ok(file) = File::open(dir.join("errors.log"))
        && file
            .take(ERROR_LOG_LIMIT + 128)
            .read_to_string(&mut text)
            .is_ok()
    {
        return diagnostic_events(&text);
    }
    String::new()
}

fn diagnostic_events(text: &str) -> String {
    text.lines()
        .rev()
        .filter(|line| {
            line.split_once(' ').is_some_and(|(time, category)| {
                time.parse::<u64>().is_ok()
                    && matches!(
                        category,
                        "studio" | "paint" | "checkpoint" | "gif" | "interrupted"
                    )
            })
        })
        .take(10)
        .collect::<Vec<_>>()
        .join("\n")
}

fn state_root() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("WIPEINK_DATA_DIR").filter(|path| !path.is_empty()) {
        return Some(PathBuf::from(path));
    }
    if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(|path| PathBuf::from(path).join("WipeInk"))
    } else {
        std::env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/state"))
            })
            .map(|path| path.join("wipeink"))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn startup_respects_opt_in_missing_files_and_recovery() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("art.wipeink");
        let mut local = super::LocalState {
            dir: Some(dir.path().into()),
            prefs: super::Preferences::default(),
        };
        std::fs::write(&path, []).unwrap();
        local.remember(&path, 3).unwrap();
        local.remember(&path, 4).unwrap();
        assert_eq!(local.prefs.recent.len(), 1);
        assert_eq!(local.prefs.recent_info[&path].layers, 4);
        assert_eq!(local.startup_project(), None);
        local.prefs.reopen_last = true;
        assert_eq!(local.startup_project().as_ref(), Some(&path));
        std::fs::write(local.recovery().unwrap(), []).unwrap();
        assert_eq!(local.startup_project(), None);
        local.clear_recovery();
        std::fs::remove_file(path).unwrap();
        assert_eq!(local.startup_project(), None);
    }

    #[test]
    fn diagnostics_exclude_untrusted_or_private_text() {
        let events = "100 studio\n101 paint C:/Users/example\n102 secret\n103 checkpoint\n";
        assert_eq!(
            super::diagnostic_events(events),
            "103 checkpoint\n100 studio"
        );
    }
}
