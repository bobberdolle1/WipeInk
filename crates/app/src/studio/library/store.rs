use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    time::Duration,
};

use eframe::egui;
use image::RgbaImage;
use serde::{Deserialize, Serialize};
use tempfile::TempDir;
use wipeink_core::{
    art,
    project::{self, Asset, Layer, Project},
};

use super::{Category, Design, EXAMPLES, Studio, tr};
use crate::studio::session;

const INDEX: &str = "library.json";
const PACK: &str = "design.wipeinkpack";
const MAX_INDEX: u64 = 4 * 1024 * 1024;
const MAX_RECENT: usize = 16;

#[derive(Deserialize, Serialize)]
pub(super) struct Custom {
    id: String,
    pub(super) title: String,
    pub(super) layers: usize,
    pub(super) visible: bool,
}

#[derive(Default, Deserialize, Serialize)]
pub(super) struct Items {
    pub(super) favorites: HashSet<String>,
    pub(super) recent: Vec<String>,
    pub(super) custom: Vec<Custom>,
}

impl Items {
    pub(super) fn key(&self, design: Design) -> &str {
        match design {
            Design::Builtin(p) => p.title.1,
            Design::Custom(index) => &self.custom[index].id,
        }
    }

    pub(super) fn lookup(&self, id: &str) -> Option<Design> {
        EXAMPLES
            .iter()
            .find(|p| p.title.1 == id)
            .map(Design::Builtin)
            .or_else(|| {
                self.custom
                    .iter()
                    .position(|item| item.id == id)
                    .map(Design::Custom)
            })
    }
}

pub(super) struct Store {
    pub(super) items: Items,
    root: Result<PathBuf, io::Error>,
}

impl Default for Store {
    fn default() -> Self {
        let root = session::app_data_dir()
            .map(|dir| dir.join("library"))
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "WIPEINK_DATA_DIR"));
        match root.and_then(Self::load) {
            Ok(store) => store,
            // Never replace an unreadable index with an empty one.
            Err(error) => Self {
                items: Items::default(),
                root: Err(error),
            },
        }
    }
}

impl Store {
    pub(super) fn load(root: PathBuf) -> io::Result<Self> {
        let items: Items = match File::open(root.join(INDEX)) {
            Ok(file) => {
                let mut bytes = Vec::new();
                file.take(MAX_INDEX + 1).read_to_end(&mut bytes)?;
                if bytes.len() as u64 > MAX_INDEX {
                    return Err(io::ErrorKind::FileTooLarge.into());
                }
                serde_json::from_slice(&bytes)?
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Items::default(),
            Err(error) => return Err(error),
        };
        if items.custom.iter().any(|entry| {
            !entry.id.strip_prefix("local-").is_some_and(|suffix| {
                !suffix.is_empty() && suffix.bytes().all(|c| c.is_ascii_alphanumeric())
            })
        }) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(Self {
            items,
            root: Ok(root),
        })
    }

    pub(super) fn root(&self) -> io::Result<&Path> {
        self.root
            .as_deref()
            .map_err(|error| io::Error::new(error.kind(), error.to_string()))
    }

    fn write(&self) -> io::Result<()> {
        let root = self.root()?;
        fs::create_dir_all(root)?;
        let bytes = serde_json::to_vec(&self.items)?;
        if bytes.len() as u64 > MAX_INDEX {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        let mut file = tempfile::NamedTempFile::new_in(root)?;
        file.write_all(&bytes)?;
        file.as_file().sync_all()?;
        file.persist(root.join(INDEX))?;
        Ok(())
    }

    pub(super) fn toggle(&mut self, design: Design) -> io::Result<()> {
        let key = match design {
            Design::Builtin(p) => p.title.1,
            Design::Custom(index) => &self.items.custom[index].id,
        };
        if let Some(old) = self.items.favorites.take(key) {
            if let Err(error) = self.write() {
                self.items.favorites.insert(old);
                return Err(error);
            }
        } else {
            self.items.favorites.insert(key.to_owned());
            if let Err(error) = self.write() {
                self.items.favorites.remove(key);
                return Err(error);
            }
        }
        Ok(())
    }

    pub(super) fn remember(&mut self, id: &str) -> io::Result<()> {
        let recent = &mut self.items.recent;
        if recent.first().is_some_and(|first| first == id) {
            return Ok(());
        }
        recent.retain(|entry| entry != id);
        recent.insert(0, id.to_owned());
        recent.truncate(MAX_RECENT);
        self.write()
    }

    pub(super) fn pack_id<'a>(&self, path: &'a Path) -> Option<&'a str> {
        let folder = path.parent()?;
        let id = folder.file_name()?.to_str()?;
        (folder.parent()? == self.root().ok()?
            && path.file_name()? == PACK
            && self.items.custom.iter().any(|entry| entry.id == id))
        .then_some(id)
    }

    pub(super) fn pack_path(&self, index: usize) -> io::Result<PathBuf> {
        Ok(self.root()?.join(&self.items.custom[index].id).join(PACK))
    }

    pub(super) fn image(&self, index: usize, large: bool) -> Option<RgbaImage> {
        let entry = &self.items.custom[index];
        if !entry.visible {
            return None;
        }
        let file = if large {
            "preview.png"
        } else {
            "thumbnail.png"
        };
        art::load(&self.root().ok()?.join(&entry.id).join(file)).ok()
    }

    fn commit(&mut self, prepared: Prepared) -> io::Result<()> {
        let Prepared { directory, item } = prepared;
        self.items.custom.push(item);
        if let Err(error) = self.write() {
            self.items.custom.pop();
            return Err(error);
        }
        // The temporary directory owns the files until the index has committed.
        let _ = directory.keep();
        Ok(())
    }
}

struct Prepared {
    directory: TempDir,
    item: Custom,
}

pub(super) struct Job(mpsc::Receiver<io::Result<Prepared>>);

enum Input {
    Save(Project, Option<Arc<RgbaImage>>),
    Import(PathBuf),
    ImportBytes {
        title: String,
        bytes: Vec<u8>,
        is_pack: bool,
    },
}

fn import_bytes_project(title: String, bytes: &[u8], is_pack: bool) -> io::Result<Project> {
    if is_pack {
        let mut tmp = tempfile::NamedTempFile::new()?;
        tmp.write_all(bytes)?;
        tmp.as_file().sync_all()?;
        return project::pack_load(tmp.path()).map_err(io::Error::other);
    }
    let image = art::decode(bytes).map_err(io::Error::other)?;
    let title = if title.trim().is_empty() {
        "Community design".to_owned()
    } else {
        title
    };
    Ok(Project {
        assets: vec![Asset {
            name: title.clone(),
            image: Arc::new(image),
        }],
        title,
        layers: vec![Layer::default()],
        ..Project::default()
    })
}

fn import(path: &Path) -> io::Result<Project> {
    if path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("wipeinkpack"))
    {
        return project::pack_load(path).map_err(io::Error::other);
    }
    let image = art::load(path).map_err(io::Error::other)?;
    let title = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    Ok(Project {
        assets: vec![Asset {
            name: title.clone(),
            image: Arc::new(image),
        }],
        title,
        layers: vec![Layer::default()],
        ..Project::default()
    })
}

pub(super) fn thumbnail(image: &RgbaImage, side: u32) -> RgbaImage {
    let (w, h) = image.dimensions();
    let long = w.max(h);
    let fit = |dim: u32| ((dim * side + long / 2) / long).max(1);
    image::imageops::thumbnail(image, fit(w), fit(h))
}

fn prepare(root: &Path, input: Input) -> io::Result<Prepared> {
    let (project, rendered) = match input {
        Input::Import(path) => (import(&path)?, None),
        Input::ImportBytes {
            title,
            bytes,
            is_pack,
        } => (import_bytes_project(title, &bytes, is_pack)?, None),
        Input::Save(project, preview) => (project, preview),
    };
    if project.layers.is_empty() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    fs::create_dir_all(root)?;
    let directory = tempfile::Builder::new().prefix("local-").tempdir_in(root)?;
    let dir = directory.path();
    project::pack_save(&dir.join(PACK), &project).map_err(io::Error::other)?;
    let preview = rendered.or_else(|| crate::render::preview(&project));
    let visible = preview
        .as_ref()
        .is_some_and(|image| image.pixels().any(|p| p[3] != 0));
    if let Some(image) = preview.filter(|_| visible) {
        let max_side = image.width().max(image.height());
        for (file, side) in [("preview.png", 800), ("thumbnail.png", 224)] {
            let resized = (max_side > side).then(|| thumbnail(&image, side));
            resized
                .as_ref()
                .unwrap_or(&image)
                .save(dir.join(file))
                .map_err(io::Error::other)?;
        }
    }
    let id = dir
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let title = if project.title.trim().is_empty() {
        project.assets[project.layers[project.selected].asset]
            .name
            .clone()
    } else {
        project.title
    };
    let item = Custom {
        id,
        title,
        layers: project.layers.len(),
        visible,
    };
    Ok(Prepared { directory, item })
}

impl Studio {
    fn start_library_job(&mut self, input: Input) {
        let lang = self.prefs.lang;
        let root = match self.library.store.root() {
            Ok(root) => root.to_owned(),
            Err(error) => {
                self.fail(format!(
                    "{}: {error}",
                    tr(lang, "Библиотека недоступна", "Library unavailable")
                ));
                return;
            }
        };
        let (tx, rx) = mpsc::sync_channel(1);
        std::thread::spawn(move || {
            let _ = tx.send(prepare(&root, input));
        });
        self.library.pending = Some(Job(rx));
        self.tell(tr(
            lang,
            "Сохраняем дизайн в библиотеку…",
            "Saving design to library…",
        ));
    }

    pub(in crate::studio) fn save_library_preset(&mut self) {
        let lang = self.prefs.lang;
        if self.project.layers.is_empty() {
            self.fail(tr(
                lang,
                "Сначала добавьте слой в проект.",
                "Add a layer to the project first.",
            ));
        } else if self.library.pending.is_some() {
            self.fail(tr(
                lang,
                "Дождитесь сохранения дизайна.",
                "Wait for the current design to finish saving.",
            ));
        } else {
            let preview = self
                .rendered
                .as_ref()
                .and_then(|output| output.high_res.clone());
            self.start_library_job(Input::Save(self.project.clone(), preview));
        }
    }

    pub(super) fn import_design(&mut self) {
        let lang = self.prefs.lang;
        if let Some(path) = self
            .dialog
            .clone()
            .set_title(tr(lang, "Импорт в библиотеку", "Import into library"))
            .add_filter(
                tr(lang, "Изображения и паки", "Artwork and packs"),
                &["png", "jpg", "jpeg", "webp", "bmp", "svg", "wipeinkpack"],
            )
            .pick_file()
        {
            self.start_library_job(Input::Import(path));
        }
    }

    pub(super) fn import_design_bytes(&mut self, title: String, bytes: Vec<u8>, is_pack: bool) {
        self.start_library_job(Input::ImportBytes {
            title,
            bytes,
            is_pack,
        });
    }

    pub(super) fn export_custom_pack(&mut self, index: usize) {
        let lang = self.prefs.lang;
        let Ok(src) = self.library.store.pack_path(index) else {
            self.fail(tr(lang, "Пак дизайна не найден.", "Design pack not found."));
            return;
        };
        let suggested = format!(
            "{}.wipeinkpack",
            self.library.store.items.custom[index].title
        );
        if let Some(dest) = self
            .dialog
            .clone()
            .set_title(tr(lang, "Экспорт пака .wipeinkpack", "Export .wipeinkpack"))
            .set_file_name(&suggested)
            .add_filter("WipeInk Pack", &["wipeinkpack"])
            .save_file()
        {
            match fs::copy(&src, &dest) {
                Ok(_) => self.tell(tr(
                    lang,
                    "Пак экспортирован для обмена.",
                    "Pack exported for sharing.",
                )),
                Err(error) => self.fail(format!(
                    "{}: {error}",
                    tr(
                        lang,
                        "Не удалось экспортировать пак",
                        "Could not export pack"
                    )
                )),
            }
        }
    }

    pub(in crate::studio) fn poll_library(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.library.pending else {
            return;
        };
        let result = match job.0.try_recv() {
            Ok(result) => result.and_then(|prepared| self.library.store.commit(prepared)),
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(100));
                return;
            }
            Err(mpsc::TryRecvError::Disconnected) => Err(io::ErrorKind::Interrupted.into()),
        };
        self.library.pending = None;
        let lang = self.prefs.lang;
        match result {
            Ok(()) => {
                self.library.select(Category::Custom);
                self.tell(tr(
                    lang,
                    "Сохранено в «Мои дизайны».",
                    "Saved to Library · Custom.",
                ));
            }
            Err(error) => self.fail(format!(
                "{}: {error}",
                tr(
                    lang,
                    "Не удалось сохранить дизайн в библиотеке",
                    "Could not save library design"
                )
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imported_copies_keep_independent_favorites_and_editable_layers_after_restart() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let source = root.join("Эскиз.png");
        RgbaImage::from_pixel(120, 40, image::Rgba([90, 50, 20, 255]))
            .save(&source)
            .unwrap();
        let mut store = Store::load(root.into()).unwrap();
        let mut project = import(&source).unwrap();
        project.layers[0].settings.rotation = 1;
        let pack = root.join("original.wipeinkpack");
        project::pack_save(&pack, &project).unwrap();
        for path in [&source, &pack] {
            store
                .commit(prepare(root, Input::Import(path.to_owned())).unwrap())
                .unwrap();
            fs::remove_file(path).unwrap();
        }
        store.toggle(Design::Custom(1)).unwrap();
        let first = store.pack_path(0).unwrap();
        let second = store.pack_path(1).unwrap();
        for path in [&first, &second, &first] {
            store.remember(store.pack_id(path).unwrap()).unwrap();
        }
        let loaded = Store::load(root.into()).unwrap();
        assert_eq!(
            loaded.items.recent,
            [
                loaded.pack_id(&first).unwrap(),
                loaded.pack_id(&second).unwrap()
            ]
        );
        assert!(
            !loaded
                .items
                .favorites
                .contains(loaded.pack_id(&first).unwrap())
        );
        assert!(
            loaded
                .items
                .favorites
                .contains(loaded.pack_id(&second).unwrap())
        );
        assert_eq!(loaded.image(0, false).unwrap().dimensions(), (120, 40));
        assert_eq!(loaded.image(1, true).unwrap().dimensions(), (40, 120));
        assert_eq!(project::pack_load(&second).unwrap().layers, project.layers);
    }

    #[test]
    fn index_cannot_point_to_a_pack_outside_the_library() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join(INDEX), br#"{"favorites":[],"recent":[],"custom":[{"id":"local-/../../outside","title":"invalid","layers":1,"visible":true}]}"#).unwrap();
        assert!(Store::load(tmp.path().into()).is_err());
    }
}
