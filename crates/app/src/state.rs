use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

pub(crate) const MAX_RECENTS: usize = 12;
const MAX_HISTORY: usize = 80;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Entry {
    pub plan: String,
    pub strokes: usize,
    pub elapsed_ms: u64,
    pub finished: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Preferences {
    pub seen_intro: bool,
    pub autosave: bool,
    pub ui_scale: f32,
    pub recent: Vec<PathBuf>,
    pub history: Vec<Entry>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            seen_intro: false,
            autosave: true,
            ui_scale: 1.0,
            recent: Vec::new(),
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
            prefs.ui_scale = prefs.ui_scale.clamp(0.85, 1.35);
            Some(prefs)
        });
        Self {
            dir,
            prefs: prefs.unwrap_or_default(),
        }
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

    pub(crate) fn remember(&mut self, path: &Path) -> io::Result<()> {
        self.prefs.recent.retain(|entry| entry != path);
        self.prefs.recent.insert(0, path.to_owned());
        self.prefs.recent.truncate(MAX_RECENTS);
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
