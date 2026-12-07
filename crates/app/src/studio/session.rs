use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use eframe::egui;
use image::{
    Delay, Frame, RgbaImage,
    codecs::gif::{GifEncoder, Repeat},
    imageops::FilterType,
};
use serde::{Deserialize, Serialize};
use wipeink_core::plan::{self, Plan, Quality, Stroke};

use super::{Studio, i18n::tr};
use crate::monitor::{RunState, Snapshot};

const CHECKPOINT_FILE: &str = "wipeink_checkpoint.json";
const MAX_CHECKPOINT_BYTES: u64 = 16 * 1024 * 1024;
const MAX_CHECKPOINT_STROKES: usize = 150_000;
pub(super) const TIMELAPSE_MAX_WIDTH: u32 = 480;
pub(super) const TIMELAPSE_MAX_FRAMES: usize = 80;

pub(super) fn app_data_dir() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("WIPEINK_DATA_DIR").filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(path));
    }
    if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("WipeInk"))
    } else {
        std::env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/state"))
            })
            .map(|p| p.join("wipeink"))
    }
}

pub(super) fn checkpoint_path() -> Option<PathBuf> {
    app_data_dir().map(|dir| dir.join(CHECKPOINT_FILE))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct SavedStroke {
    pub start: [u32; 2],
    pub end: [u32; 2],
    pub radius: u8,
    pub color: [u8; 4],
}

impl From<Stroke> for SavedStroke {
    fn from(s: Stroke) -> Self {
        Self {
            start: s.start,
            end: s.end,
            radius: s.radius,
            color: s.color,
        }
    }
}

impl From<SavedStroke> for Stroke {
    fn from(s: SavedStroke) -> Self {
        Self {
            start: s.start,
            end: s.end,
            radius: s.radius,
            color: s.color,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct CheckpointSwatch {
    pub point: [i32; 2],
    pub color: [u8; 3],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct PaintCheckpoint {
    pub version: u32,
    pub artwork_sig: u64,
    pub label: String,
    pub cursor: usize,
    pub total_strokes: usize,
    pub elapsed_ms: u64,
    pub canvas_first: [i32; 2],
    pub canvas_last: [i32; 2],
    pub brush_diameter: u32,
    pub brush_range: Option<[f32; 2]>,
    pub swatches: Vec<CheckpointSwatch>,
    pub mapping_size: [u32; 2],
    pub estimated_time_ms: u64,
    pub strokes: Vec<SavedStroke>,
}

impl PaintCheckpoint {
    pub(super) fn is_resumable(&self) -> bool {
        self.version == 1
            && self.cursor > 0
            && self.cursor < self.total_strokes
            && self.strokes.len() == self.total_strokes
            && !self.swatches.is_empty()
            && self.brush_diameter > 0
    }

    pub(super) fn progress_percent(&self) -> u8 {
        if self.total_strokes == 0 {
            return 0;
        }
        ((self.cursor * 100) / self.total_strokes).clamp(1, 99) as u8
    }

    pub(super) fn to_plan(&self) -> Result<Arc<Plan>, String> {
        let w = self.mapping_size[0].max(1);
        let h = self.mapping_size[1].max(1);
        let blank = RgbaImage::new(w, h);
        let mut plan = plan::plan(&blank, Quality::Turbo, 0).map_err(|e| e.to_string())?;
        plan.strokes = self.strokes.iter().copied().map(Stroke::from).collect();
        plan.metrics.estimated_time = Duration::from_millis(self.estimated_time_ms);
        Ok(Arc::new(plan))
    }

    pub(super) fn load() -> Option<Self> {
        let path = checkpoint_path()?;
        Self::load_from(&path)
    }

    pub(super) fn load_from(path: &Path) -> Option<Self> {
        let file = File::open(path).ok()?;
        let mut bytes = Vec::new();
        if file
            .take(MAX_CHECKPOINT_BYTES + 1)
            .read_to_end(&mut bytes)
            .is_err()
            || bytes.len() as u64 > MAX_CHECKPOINT_BYTES
        {
            return None;
        }
        let cp: Self = serde_json::from_slice(&bytes).ok()?;
        cp.is_resumable().then_some(cp)
    }

    pub(super) fn save(&self) -> bool {
        let Some(path) = checkpoint_path() else {
            return false;
        };
        self.save_to(&path)
    }

    pub(super) fn save_to(&self, path: &Path) -> bool {
        if !self.is_resumable() || self.strokes.len() > MAX_CHECKPOINT_STROKES {
            return false;
        }
        let Some(dir) = path.parent() else {
            return false;
        };
        if fs::create_dir_all(dir).is_err() {
            return false;
        }
        let Ok(bytes) = serde_json::to_vec(self) else {
            return false;
        };
        if bytes.len() as u64 > MAX_CHECKPOINT_BYTES {
            return false;
        }
        if let Ok(mut tmp) = tempfile::NamedTempFile::new_in(dir)
            && tmp.write_all(&bytes).is_ok()
            && tmp.as_file().sync_all().is_ok()
        {
            return tmp.persist(path).is_ok();
        }
        false
    }

    pub(super) fn clear() {
        if let Some(path) = checkpoint_path() {
            let _ = fs::remove_file(path);
        }
    }
}

pub(super) fn resize_for_timelapse(image: &RgbaImage, max_width: u32) -> RgbaImage {
    let (w, h) = image.dimensions();
    if w == 0 || h == 0 || w <= max_width {
        return image.clone();
    }
    let target_w = max_width.max(1);
    let target_h = ((u64::from(h) * u64::from(target_w)) / u64::from(w)).max(1) as u32;
    image::imageops::resize(image, target_w, target_h, FilterType::Triangle)
}

pub(super) fn timelapse_output_path() -> Option<PathBuf> {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let file_name = format!("wipeink_timelapse_{ts}.gif");

    let pictures_dir = if cfg!(windows) {
        std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("Pictures").join("WipeInk"))
    } else {
        std::env::var_os("XDG_PICTURES_DIR")
            .map(|p| PathBuf::from(p).join("WipeInk"))
            .or_else(|| {
                std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Pictures").join("WipeInk"))
            })
    };

    if let Some(dir) = pictures_dir
        && fs::create_dir_all(&dir).is_ok()
    {
        return Some(dir.join(file_name));
    }

    let fallback = app_data_dir()?.join("timelapses");
    if fs::create_dir_all(&fallback).is_ok() {
        Some(fallback.join(file_name))
    } else {
        None
    }
}

pub(super) fn encode_timelapse_gif(
    frames: &[RgbaImage],
    frame_delay_ms: u32,
    path: &Path,
) -> Result<(), String> {
    if frames.is_empty() {
        return Err("No timelapse frames captured.".into());
    }
    let Some(dir) = path.parent() else {
        return Err("Invalid timelapse output path.".into());
    };
    fs::create_dir_all(dir).map_err(|e| format!("Cannot create timelapse directory: {e}"))?;

    let base = resize_for_timelapse(&frames[0], TIMELAPSE_MAX_WIDTH);
    let (target_w, target_h) = base.dimensions();
    if target_w == 0 || target_h == 0 {
        return Err("Timelapse frame has zero size.".into());
    }

    let mut tmp = tempfile::NamedTempFile::new_in(dir)
        .map_err(|e| format!("Cannot create temporary GIF file: {e}"))?;
    {
        let mut encoder = GifEncoder::new_with_speed(tmp.as_file_mut(), 10);
        encoder
            .set_repeat(Repeat::Infinite)
            .map_err(|e| format!("GIF repeat configuration failed: {e}"))?;
        let last_idx = frames.len().saturating_sub(1);
        let gif_frames = frames
            .iter()
            .take(TIMELAPSE_MAX_FRAMES)
            .enumerate()
            .map(|(i, raw)| {
                let resized = if i == 0 {
                    base.clone()
                } else {
                    let candidate = resize_for_timelapse(raw, TIMELAPSE_MAX_WIDTH);
                    if candidate.dimensions() == (target_w, target_h) {
                        candidate
                    } else {
                        image::imageops::resize(
                            &candidate,
                            target_w,
                            target_h,
                            FilterType::Triangle,
                        )
                    }
                };
                let delay_ms = if i == last_idx {
                    frame_delay_ms.max(700)
                } else {
                    frame_delay_ms.max(40)
                };
                Frame::from_parts(resized, 0, 0, Delay::from_numer_denom_ms(delay_ms, 1))
            });
        encoder
            .encode_frames(gif_frames)
            .map_err(|e| format!("GIF encoding failed: {e}"))?;
    }
    tmp.as_file()
        .sync_all()
        .map_err(|e| format!("GIF sync failed: {e}"))?;
    tmp.persist(path)
        .map_err(|e| format!("GIF save failed: {e}"))?;
    Ok(())
}

impl Studio {
    pub(super) fn monitor_ui(&mut self, ctx: &egui::Context) {
        if !self.monitor.open {
            return;
        }
        #[cfg(windows)]
        if self.external_monitor(ctx) {
            return;
        }
        let lang = self.prefs.lang;
        let snapshot = Snapshot {
            guidance: tr(
                lang,
                "Откройте вкладку «Нанесение», выберите окно Rust и нажмите СТАРТ.",
                "Open Paint, select the Rust window, and press START.",
            )
            .into(),
            state: RunState::Idle,
            ..Snapshot::default()
        };
        let _ = self.monitor.show(ctx, &snapshot);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;
    use wipeink_core::execution::Execution;

    #[test]
    fn checkpoint_roundtrip_and_execution_resume_state() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("wipeink_checkpoint.json");
        let strokes = vec![
            SavedStroke {
                start: [1, 2],
                end: [10, 2],
                radius: 0,
                color: [220, 40, 40, 255],
            },
            SavedStroke {
                start: [1, 4],
                end: [10, 4],
                radius: 1,
                color: [40, 200, 80, 255],
            },
            SavedStroke {
                start: [1, 6],
                end: [10, 6],
                radius: 1,
                color: [40, 200, 80, 255],
            },
        ];
        let cp = PaintCheckpoint {
            version: 1,
            artwork_sig: 0x1234_5678,
            label: "Test Tattoo".into(),
            cursor: 1,
            total_strokes: 3,
            elapsed_ms: 1450,
            canvas_first: [100, 100],
            canvas_last: [200, 200],
            brush_diameter: 2,
            brush_range: Some([2.0, 24.0]),
            swatches: vec![
                CheckpointSwatch {
                    point: [500, 300],
                    color: [220, 40, 40],
                },
                CheckpointSwatch {
                    point: [520, 300],
                    color: [40, 200, 80],
                },
            ],
            mapping_size: [50, 50],
            estimated_time_ms: 4200,
            strokes,
        };
        assert!(cp.is_resumable());
        assert_eq!(cp.progress_percent(), 33);
        assert!(cp.save_to(&path));

        let loaded = PaintCheckpoint::load_from(&path).expect("checkpoint should reload");
        assert_eq!(loaded, cp);
        let plan = loaded.to_plan().expect("plan should reconstruct");
        assert_eq!(plan.strokes.len(), 3);
        assert_eq!(plan.metrics.estimated_time, Duration::from_millis(4200));

        let exec = Execution::from_checkpoint(plan, loaded.cursor, loaded.elapsed_ms);
        assert_eq!(exec.cursor(), 1);
        assert_eq!(exec.total_strokes(), 3);
        assert_eq!(exec.status().elapsed, Duration::from_millis(1450));

        let mut completed = cp.clone();
        completed.cursor = 3;
        assert!(!completed.is_resumable());
    }

    #[test]
    fn timelapse_gif_helper_resizes_caps_and_encodes_valid_gif() {
        let dir = tempfile::tempdir().unwrap();
        let gif_path = dir.path().join("timelapse.gif");
        let frames: Vec<RgbaImage> = (0..4)
            .map(|i| {
                RgbaImage::from_fn(960, 540, |x, _| {
                    if x < (i + 1) * 200 {
                        Rgba([220, 90, 50, 255])
                    } else {
                        Rgba([30, 30, 35, 255])
                    }
                })
            })
            .collect();

        let resized = resize_for_timelapse(&frames[0], TIMELAPSE_MAX_WIDTH);
        assert_eq!(resized.dimensions(), (480, 270));

        encode_timelapse_gif(&frames, 120, &gif_path).expect("GIF should encode");
        let bytes = fs::read(&gif_path).unwrap();
        assert!(bytes.starts_with(b"GIF89a"));
    }
}
