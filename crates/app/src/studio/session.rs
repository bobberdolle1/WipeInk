use std::{
    fs::{self, File},
    hash::{BuildHasher, RandomState},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use eframe::egui;
use image::{
    Delay, Frame, RgbaImage,
    codecs::gif::{GifEncoder, Repeat},
};
use serde::{Deserialize, Serialize};
use wipeink_core::{
    art::{MAX_PALETTE_COLORS, adaptive::MAX_INKS},
    external::{BrushRange, Canvas, Mapping, Prepared},
    plan::{BrushShape, Plan, Stroke},
};

use super::{Studio, i18n::tr};
use crate::monitor::{RunState, Snapshot};

const CHECKPOINT_FILE: &str = "wipeink_checkpoint.json";
const CHECKPOINT_VERSION: u32 = 2;
const MAX_PROGRESS_BYTES: u64 = 512;
const MAX_CHECKPOINT_BYTES: u64 = 16 * 1024 * 1024;
pub(super) const MAX_CHECKPOINT_STROKES: usize = 150_000;
const TIMELAPSE_MAX_SIDE: u32 = 480;
pub(super) const TIMELAPSE_MAX_FRAMES: usize = 80;
// An isolated round stamp must span at least the diagonal of a square cell.
pub(super) const OVERLAP: f32 = 1.5;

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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct CheckpointTarget {
    pub origin: [i32; 2],
    pub size: [u32; 2],
    pub dpi: u32,
    pub hwnd: i64,
    pub target_label: String,
    pub editor_mode: String,
    pub brush_slider: Option<[[i32; 2]; 2]>,
    #[serde(default)]
    pub hex_field: Option<[i32; 2]>,
    #[serde(default)]
    pub overlapping_disks: bool,
    #[serde(default)]
    pub fixed_diameter: Option<u32>,
    pub view_sig: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct CheckpointSwatch {
    pub point: [i32; 2],
    pub color: [u8; 3],
}

// Borrow the worker's recording for serialization; own it only on reload.
#[derive(Serialize, Deserialize)]
struct SavedPlan<S> {
    version: u32,
    run_nonce: u64,
    target: CheckpointTarget,
    artwork_sig: u64,
    label: String,
    canvas_first: [i32; 2],
    canvas_last: [i32; 2],
    brush_diameter: u32,
    brush_range: Option<[f32; 2]>,
    #[serde(default)]
    brush_shape: BrushShape,
    swatches: Vec<CheckpointSwatch>,
    reference_pixels: usize,
    strokes: S,
}

impl<S: AsRef<[Stroke]>> SavedPlan<S> {
    fn validate(&self) -> Result<Mapping, String> {
        let target = &self.target;
        let strokes = self.strokes.as_ref();
        if self.version != CHECKPOINT_VERSION {
            return Err("Incompatible checkpoint version. Start a new run.".into());
        }
        if !(2..=MAX_CHECKPOINT_STROKES).contains(&strokes.len()) {
            return Err("Invalid checkpoint stroke count.".into());
        }
        if target.hwnd == 0
            || target.dpi == 0
            || target.target_label.trim().is_empty()
            || target.editor_mode.trim().is_empty()
            || target.size.contains(&0)
            || (0..2).any(|axis| {
                target.origin[axis]
                    .checked_add_unsigned(target.size[axis] - 1)
                    .is_none()
            })
        {
            return Err("Missing or invalid checkpoint target identity.".into());
        }
        let inside = |point: [i32; 2]| {
            (0..2).all(|axis| {
                point[axis] >= target.origin[axis]
                    && point[axis].abs_diff(target.origin[axis]) < target.size[axis]
            })
        };
        let canvas = Canvas {
            first: self.canvas_first,
            last: self.canvas_last,
        };
        if !inside(canvas.first) || !inside(canvas.last) {
            return Err("Saved canvas lies outside the target window.".into());
        }
        let overlap = if target.overlapping_disks {
            OVERLAP
        } else {
            1.0
        };
        let mapping = Mapping::with_brush(
            canvas,
            self.brush_diameter,
            overlap,
            target.fixed_diameter,
            self.brush_shape,
        )
        .map_err(|e| e.to_string())?;
        if strokes
            .iter()
            .any(|s| s.offset_px != [0; 2] && mapping.screen_stroke(s).is_none())
        {
            return Err("Saved physical stroke falls outside its calibrated cell.".into());
        }
        let valid_control = |point: [i32; 2]| {
            inside(point)
                && !(0..2)
                    .all(|axis| (canvas.first[axis]..=canvas.last[axis]).contains(&point[axis]))
        };
        let range = match (target.brush_slider, self.brush_range) {
            (None, None) if !target.overlapping_disks && target.fixed_diameter.is_none() => None,
            // The chair has a visible slider, but its fixed nib has no adjustable range.
            (Some([a, b]), None)
                if !target.overlapping_disks
                    && target
                        .fixed_diameter
                        .is_some_and(|px| (self.brush_diameter..=64).contains(&px))
                    && self.brush_shape == BrushShape::Disk
                    && target.editor_mode
                        == wipeink_core::vision::EditorKind::TattooChair.label()
                    && a != b
                    && valid_control(a)
                    && valid_control(b)
                    && strokes.iter().all(|stroke| stroke.radius == 0) =>
            {
                None
            }
            (Some([a, b]), Some([min, max]))
                if target.fixed_diameter.is_none()
                    && a != b
                    && valid_control(a)
                    && valid_control(b)
                    && min >= 1.0
                    && (if target.overlapping_disks {
                        min <= self.brush_diameter as f32 * overlap
                            || ((max - min).abs() <= f32::EPSILON
                                && min >= self.brush_diameter as f32)
                    } else {
                        min == self.brush_diameter as f32
                            || (self.brush_shape == BrushShape::Square
                                && target.editor_mode
                                    == wipeink_core::vision::EditorKind::SignEditor.label()
                                && min <= self.brush_diameter as f32)
                    })
                    && max.is_finite()
                    && max >= self.brush_diameter as f32 * overlap =>
            {
                Some(BrushRange {
                    min_diameter_px: min,
                    max_diameter_px: max,
                })
            }
            _ => return Err("Invalid saved brush calibration.".into()),
        };
        let limit = if target.hex_field.is_some() {
            MAX_INKS
        } else {
            MAX_PALETTE_COLORS
        };
        if !(1..=limit).contains(&self.swatches.len()) {
            return Err("Invalid checkpoint palette size.".into());
        }
        for (i, swatch) in self.swatches.iter().enumerate() {
            if !valid_control(swatch.point)
                || target.hex_field.is_some_and(|field| field != swatch.point)
                || self.swatches[..i].iter().any(|s| {
                    s.color == swatch.color
                        || (target.hex_field.is_none() && s.point == swatch.point)
                })
            {
                return Err("Invalid saved palette calibration.".into());
            }
        }
        let max_radius =
            range.map(|r| r.max_coarse_radius_with_overlap(self.brush_diameter, overlap));
        // Adjacent strokes generally share a palette entry and brush size.
        for batch in strokes.chunk_by(|a, b| a.color == b.color && a.radius == b.radius) {
            let stroke = batch[0];
            if stroke.color[3] != 255
                || !self.swatches.iter().any(|s| stroke.color[..3] == s.color)
                || max_radius.is_some_and(|max| stroke.radius > max)
            {
                return Err("Saved strokes do not match the palette or brush.".into());
            }
        }
        Ok(mapping)
    }
}

#[derive(Clone, Debug)]
pub(super) struct PaintCheckpoint {
    pub target: CheckpointTarget,
    pub artwork_sig: u64,
    pub label: String,
    pub cursor: usize,
    pub total_strokes: usize,
    pub elapsed_ms: u64,
    pub canvas_first: [i32; 2],
    pub canvas_last: [i32; 2],
    pub brush_diameter: u32,
    pub brush_range: Option<[f32; 2]>,
    pub brush_shape: BrushShape,
    pub swatches: Arc<[CheckpointSwatch]>,
    pub plan: Arc<Plan>,
    pub writer: CheckpointWriter,
}

#[derive(Clone, Debug)]
pub(super) struct CheckpointWriter {
    plan_path: PathBuf,
    progress_path: PathBuf,
    plan_id: u64,
    total_strokes: usize,
}

#[derive(Serialize, Deserialize)]
struct SavedProgress {
    plan_id: u64,
    cursor: usize,
    elapsed_ms: u64,
    // Older v2 writers omitted this field. A present checksum must be a number.
    #[serde(default, deserialize_with = "read_checksum")]
    checksum: Option<u64>,
}

fn read_checksum<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Option<u64>, D::Error> {
    u64::deserialize(input).map(Some)
}

impl CheckpointWriter {
    fn new(path: &Path, plan_id: u64, total_strokes: usize) -> Self {
        Self {
            plan_path: path.to_owned(),
            progress_path: path.with_extension("progress.json"),
            plan_id,
            total_strokes,
        }
    }

    // Continue the plan hash over fixed-width fields to detect cursor corruption
    // even when the changed cursor is still in range.
    fn progress_checksum(&self, cursor: usize, elapsed_ms: u64) -> u64 {
        let hash = fnv1a(self.plan_id, &(cursor as u64).to_le_bytes());
        fnv1a(hash, &elapsed_ms.to_le_bytes())
    }

    fn read_progress(&self) -> Result<SavedProgress, String> {
        let bytes = read_bounded(&self.progress_path, MAX_PROGRESS_BYTES)
            .map_err(|e| format!("Cannot read checkpoint progress: {e}"))?;
        let progress: SavedProgress = serde_json::from_slice(&bytes)
            .map_err(|e| format!("Invalid checkpoint progress: {e}"))?;
        if progress.plan_id != self.plan_id {
            return Err("Checkpoint progress belongs to a different plan.".into());
        }
        if let Some(checksum) = progress.checksum
            && checksum != self.progress_checksum(progress.cursor, progress.elapsed_ms)
        {
            return Err("Invalid checkpoint progress: checksum mismatch.".into());
        }
        Ok(progress)
    }

    // A preview may stay open while another instance replaces either file.
    // Recheck the immutable bytes and the cursor before sending any input.
    fn current_progress(&self) -> Result<SavedProgress, String> {
        let bytes = read_bounded(&self.plan_path, MAX_CHECKPOINT_BYTES)
            .map_err(|e| format!("Cannot read checkpoint: {e}"))?;
        if plan_id(&bytes) != self.plan_id {
            return Err("Checkpoint progress belongs to a different plan.".into());
        }
        self.read_progress()
    }

    pub(super) fn verify_resume(&self, cursor: usize, elapsed_ms: u64) -> Result<(), String> {
        let progress = self.current_progress()?;
        if progress.cursor != cursor || progress.elapsed_ms != elapsed_ms {
            return Err(
                "Checkpoint progress changed. Review the saved position before resuming.".into(),
            );
        }
        Ok(())
    }

    pub(super) fn finish(&self) -> Result<(), String> {
        self.current_progress()?;
        PaintCheckpoint::clear_at(&self.plan_path)
    }

    fn write_progress(&self, cursor: usize, elapsed_ms: u64) -> Result<(), String> {
        let bytes = serde_json::to_vec(&SavedProgress {
            plan_id: self.plan_id,
            cursor,
            elapsed_ms,
            checksum: Some(self.progress_checksum(cursor, elapsed_ms)),
        })
        .map_err(|e| e.to_string())?;
        write_atomic(&self.progress_path, &bytes)
    }

    pub(super) fn save_progress(&self, cursor: usize, elapsed_ms: u64) -> Result<(), String> {
        if cursor == 0 || cursor >= self.total_strokes {
            return Err("Checkpoint cursor is not resumable.".into());
        }
        let current = self.read_progress()?;
        if cursor < current.cursor || elapsed_ms < current.elapsed_ms {
            return Err("Checkpoint progress cannot move backwards.".into());
        }
        if cursor == current.cursor && elapsed_ms == current.elapsed_ms {
            return Ok(());
        }
        self.write_progress(cursor, elapsed_ms)
    }
}

// Stable FNV-1a over the exact immutable file, including a fresh nonce even for
// repeated runs of the same artwork. Detects mismatched saves, not authenticity.
fn plan_id(bytes: &[u8]) -> u64 {
    fnv1a(0xcbf29ce484222325, bytes)
}

fn fnv1a(seed: u64, bytes: &[u8]) -> u64 {
    bytes.iter().fold(seed, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
    })
}

fn read_bounded(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let file = File::open(path)?;
    let len = file.metadata()?.len();
    if len > limit {
        return Err(io::Error::other("Checkpoint exceeds the size limit."));
    }
    let mut bytes = Vec::with_capacity(len as usize);
    file.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(io::Error::other("Checkpoint exceeds the size limit."));
    }
    Ok(bytes)
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let dir = path.parent().ok_or("Invalid checkpoint path.")?;
    let save = || -> io::Result<()> {
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        tmp.write_all(bytes)?;
        tmp.as_file().sync_all()?;
        tmp.persist(path)?;
        Ok(())
    };
    save().map_err(|e| format!("Cannot save checkpoint: {e}"))
}

impl PaintCheckpoint {
    pub(super) fn progress_percent(&self) -> u8 {
        ((self.cursor * 100) / self.total_strokes).clamp(1, 99) as u8
    }

    pub(super) fn begin(
        target: CheckpointTarget,
        artwork_sig: u64,
        label: String,
        canvas: Canvas,
        prepared: &Prepared,
    ) -> Result<CheckpointWriter, String> {
        let path = checkpoint_path().ok_or("Checkpoint directory unavailable.")?;
        Self::begin_at(&path, target, artwork_sig, label, canvas, prepared)
    }

    pub(super) fn begin_at(
        path: &Path,
        target: CheckpointTarget,
        artwork_sig: u64,
        label: String,
        canvas: Canvas,
        prepared: &Prepared,
    ) -> Result<CheckpointWriter, String> {
        let saved = SavedPlan {
            version: CHECKPOINT_VERSION,
            run_nonce: RandomState::new().hash_one(()),
            target,
            artwork_sig,
            label,
            canvas_first: canvas.first,
            canvas_last: canvas.last,
            brush_diameter: prepared.mapping.pitch(),
            brush_range: prepared
                .brush_range
                .map(|r| [r.min_diameter_px, r.max_diameter_px]),
            brush_shape: prepared.plan.brush_shape,
            swatches: prepared
                .swatches
                .iter()
                .map(|s| CheckpointSwatch {
                    point: s.point,
                    color: s.color,
                })
                .collect(),
            reference_pixels: prepared.plan.metrics.reference_pixels,
            strokes: prepared.plan.strokes.as_slice(),
        };
        if saved.validate()? != prepared.mapping {
            return Err("Checkpoint canvas does not match the prepared grid.".into());
        }
        let bytes = serde_json::to_vec(&saved).map_err(|e| e.to_string())?;
        if bytes.len() as u64 > MAX_CHECKPOINT_BYTES {
            return Err("Checkpoint exceeds the size limit.".into());
        }
        let writer = CheckpointWriter::new(path, plan_id(&bytes), saved.strokes.len());
        fs::create_dir_all(path.parent().ok_or("Invalid checkpoint path.")?)
            .map_err(|e| format!("Cannot create checkpoint directory: {e}"))?;
        write_atomic(path, &bytes)?;
        // Claim the progress slot for this run. Until the first partial cursor
        // is committed, neither an old writer nor a reader can use it.
        writer.write_progress(0, 0)?;
        Ok(writer)
    }

    pub(super) fn load() -> Result<Option<Self>, String> {
        let path = checkpoint_path().ok_or("Checkpoint directory unavailable.")?;
        Self::load_from(&path)
    }

    pub(super) fn load_from(path: &Path) -> Result<Option<Self>, String> {
        let bytes = match read_bounded(path, MAX_CHECKPOINT_BYTES) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                if path
                    .with_extension("progress.json")
                    .try_exists()
                    .map_err(|e| e.to_string())?
                {
                    return Err("Checkpoint plan is missing.".into());
                }
                return Ok(None);
            }
            Err(e) => return Err(format!("Cannot read checkpoint: {e}")),
        };
        let saved: SavedPlan<Vec<Stroke>> = serde_json::from_slice(&bytes).map_err(|e| {
            format!("Incompatible or damaged checkpoint. Older plans lack target identity: {e}")
        })?;
        let total_strokes = saved.strokes.len();
        let writer = CheckpointWriter::new(path, plan_id(&bytes), total_strokes);
        drop(bytes);
        let progress = writer.read_progress()?;
        if progress.cursor == 0 || progress.cursor >= total_strokes {
            return Err("Checkpoint cursor is not resumable.".into());
        }
        let mapping = saved.validate()?;
        let plan = Plan::replay_with_shape(
            mapping.size(),
            saved.strokes,
            saved.reference_pixels,
            saved.brush_shape,
        )
        .map_err(|e| format!("Invalid checkpoint plan: {e}"))?;
        Ok(Some(Self {
            target: saved.target,
            artwork_sig: saved.artwork_sig,
            label: saved.label,
            cursor: progress.cursor,
            total_strokes,
            elapsed_ms: progress.elapsed_ms,
            canvas_first: saved.canvas_first,
            canvas_last: saved.canvas_last,
            brush_diameter: saved.brush_diameter,
            brush_range: saved.brush_range,
            brush_shape: saved.brush_shape,
            swatches: saved.swatches.into(),
            plan: Arc::new(plan),
            writer,
        }))
    }

    pub(super) fn clear() -> Result<(), String> {
        let path = checkpoint_path().ok_or("Checkpoint directory unavailable.")?;
        Self::clear_at(&path)
    }

    fn clear_at(path: &Path) -> Result<(), String> {
        for file in [path.with_extension("progress.json").as_path(), path] {
            if let Err(error) = fs::remove_file(file)
                && error.kind() != io::ErrorKind::NotFound
            {
                return Err(format!("Cannot delete checkpoint: {error}"));
            }
        }
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct TimelapseFrames(Vec<RgbaImage>);

impl TimelapseFrames {
    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(super) fn push(&mut self, image: RgbaImage) -> Result<(), String> {
        let (w, h) = image.dimensions();
        if w == 0 || h == 0 {
            return Err("Timelapse frame has zero size.".into());
        }
        let (tw, th) = self.0.first().map_or_else(
            || {
                let longest = w.max(h).max(TIMELAPSE_MAX_SIDE);
                let scale = |side| {
                    (u64::from(side) * u64::from(TIMELAPSE_MAX_SIDE) / u64::from(longest)).max(1)
                        as u32
                };
                (scale(w), scale(h))
            },
            RgbaImage::dimensions,
        );
        let frame = if (w, h) == (tw, th) {
            image
        } else {
            // Box averaging writes straight to the small output, without a full-size scratch image.
            image::imageops::thumbnail(&image, tw, th)
        };
        if self.0.len() == TIMELAPSE_MAX_FRAMES {
            self.0.pop();
        }
        self.0.push(frame);
        Ok(())
    }
}

pub(super) fn timelapse_output_path() -> Result<PathBuf, String> {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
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
        return Ok(dir.join(file_name));
    }

    let fallback = app_data_dir().ok_or("Cannot locate a timelapse output directory.")?;
    Ok(fallback.join("timelapses").join(file_name))
}

pub(super) fn encode_timelapse_gif(
    frames: TimelapseFrames,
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

    let mut tmp = tempfile::NamedTempFile::new_in(dir)
        .map_err(|e| format!("Cannot create temporary GIF file: {e}"))?;
    {
        let mut encoder = GifEncoder::new_with_speed(tmp.as_file_mut(), 10);
        encoder
            .set_repeat(Repeat::Infinite)
            .map_err(|e| format!("GIF repeat configuration failed: {e}"))?;
        let last_idx = frames.0.len() - 1;
        let gif_frames = frames.0.into_iter().enumerate().map(|(i, image)| {
            let delay_ms = if i == last_idx {
                frame_delay_ms.max(700)
            } else {
                frame_delay_ms.max(40)
            };
            Frame::from_parts(image, 0, 0, Delay::from_numer_denom_ms(delay_ms, 1))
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
    use std::time::Duration;

    use super::*;
    use image::Rgba;
    use wipeink_core::{
        execution::Execution,
        external::{self, Mode, Swatch},
    };

    fn fixture() -> (CheckpointTarget, Canvas, Prepared) {
        let target = CheckpointTarget {
            origin: [-100, 0],
            size: [900, 600],
            dpi: 120,
            hwnd: 123,
            target_label: "Test window".into(),
            editor_mode: "Tattoo".into(),
            brush_slider: Some([[500, 250], [620, 250]]),
            hex_field: None,
            overlapping_disks: false,
            fixed_diameter: None,
            view_sig: Some(456),
        };
        let canvas = Canvas {
            first: [-50, 100],
            last: [50, 200],
        };
        let swatches = [
            Swatch {
                point: [500, 300],
                color: [220, 40, 40],
            },
            Swatch {
                point: [520, 300],
                color: [40, 200, 80],
            },
        ];
        let image = RgbaImage::from_fn(50, 50, |x, y| match (x, y) {
            (10..=20, 10..=20) => Rgba([0; 4]),
            (0..=23, _) => Rgba([220, 40, 40, 255]),
            _ => Rgba([40, 200, 80, 255]),
        });
        let mut options = external::PrepareOptions::new(canvas, 2, &swatches, Mode::Artwork, 3);
        options.brush_range = Some(BrushRange {
            min_diameter_px: 2.0,
            max_diameter_px: 24.0,
        });
        let prepared = external::prepare_with_options(Some(&image), &options).unwrap();
        (target, canvas, prepared)
    }

    fn begin_fixture(path: &Path) -> CheckpointWriter {
        let (target, canvas, prepared) = fixture();
        PaintCheckpoint::begin_at(path, target, 123, "Test".into(), canvas, &prepared).unwrap()
    }

    #[test]
    fn checkpoint_roundtrip_and_execution_resume_state() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(CHECKPOINT_FILE);
        let (target, canvas, prepared) = fixture();
        let writer =
            PaintCheckpoint::begin_at(&path, target.clone(), 123, "Test".into(), canvas, &prepared)
                .unwrap();
        writer.save_progress(1, 1450).unwrap();
        let loaded = PaintCheckpoint::load_from(&path).unwrap().unwrap();
        assert_eq!(loaded.target, target);
        assert_eq!(loaded.brush_shape, BrushShape::Disk);
        assert_eq!(loaded.plan.brush_shape, BrushShape::Disk);
        assert_eq!(loaded.plan.preview(), prepared.plan.preview());
        assert_eq!(loaded.plan.strokes, prepared.plan.strokes);
        assert_eq!(loaded.plan.preview().get_pixel(15, 15)[3], 0);
        assert_eq!(loaded.plan.preview().get_pixel(35, 15)[3], 255);
        assert_eq!(loaded.plan.metrics.painted_pixels, 2500 - 121);
        let exec = Execution::from_checkpoint(loaded.plan, loaded.cursor, loaded.elapsed_ms);
        assert_eq!(exec.cursor(), 1);
        assert_eq!(exec.total_strokes(), prepared.plan.strokes.len());
        assert_eq!(exec.status().elapsed, Duration::from_millis(1450));
    }

    #[test]
    fn only_a_calibrated_hex_field_can_share_one_point_between_inks() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(CHECKPOINT_FILE);
        let (mut target, canvas, mut prepared) = fixture();
        let field = prepared.swatches[0].point;
        prepared.swatches[1].point = field;
        let save = |target| {
            PaintCheckpoint::begin_at(&path, target, 123, "Painting".into(), canvas, &prepared)
        };
        assert!(save(target.clone()).is_err());
        target.editor_mode = "Sign / Art / Neon".into();
        target.hex_field = Some([610, 300]);
        assert!(save(target.clone()).is_err());
        target.hex_field = Some(field);
        let writer = save(target.clone()).unwrap();
        writer.save_progress(1, 90).unwrap();
        let loaded = PaintCheckpoint::load_from(&path).unwrap().unwrap();
        assert_eq!(loaded.target, target);
        assert_eq!(loaded.plan.preview(), prepared.plan.preview());
    }

    #[test]
    fn hex_checkpoint_retains_inks_beyond_a_byte_on_resume() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(CHECKPOINT_FILE);
        let (mut target, canvas, sample) = fixture();
        let field = [500, 300];
        target.hex_field = Some(field);
        target.editor_mode = "Sign / Art / Neon".into();
        let image = RgbaImage::from_fn(50, 50, |x, y| Rgba([x as u8, (y % 16) as u8, 80, 255]));
        let mut options = external::PrepareOptions::new(canvas, 2, &[], Mode::Artwork, 0);
        options.brush_range = sample.brush_range;
        options.picker = Some(external::InkPicker { field, limit: 800 });
        let prepared = external::prepare_with_options(Some(&image), &options).unwrap();
        let writer =
            PaintCheckpoint::begin_at(&path, target, 123, "Painting".into(), canvas, &prepared)
                .unwrap();
        writer.save_progress(320, 5000).unwrap();
        let saved = PaintCheckpoint::load_from(&path).unwrap().unwrap();
        assert_eq!(saved.cursor, 320);
        assert_eq!(saved.plan.preview(), &image);
        assert_eq!(saved.swatches[799].color, [49, 15, 80]);
    }

    #[test]
    fn checkpoint_preserves_square_brush_shape() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(CHECKPOINT_FILE);
        let (mut target, mut canvas, sample) = fixture();
        target.editor_mode = wipeink_core::vision::EditorKind::SignEditor.label().into();
        canvas.last = [49, 199];
        let image = RgbaImage::from_pixel(50, 50, Rgba([220, 40, 40, 255]));
        let mut options =
            external::PrepareOptions::new(canvas, 2, &sample.swatches, Mode::Artwork, 3);
        options.brush_range = Some(BrushRange {
            min_diameter_px: 1.33,
            max_diameter_px: 24.0,
        });
        options.brush_shape = BrushShape::Square;
        let prepared = external::prepare_with_options(Some(&image), &options).unwrap();
        assert_eq!(prepared.plan.brush_shape, BrushShape::Square);
        let writer =
            PaintCheckpoint::begin_at(&path, target, 123, "Square".into(), canvas, &prepared)
                .unwrap();
        writer.save_progress(1, 200).unwrap();
        let loaded = PaintCheckpoint::load_from(&path).unwrap().unwrap();
        assert_eq!(loaded.brush_shape, BrushShape::Square);
        assert_eq!(loaded.plan.brush_shape, BrushShape::Square);
        assert_eq!(loaded.plan.preview(), &image);
        assert_eq!(loaded.plan.strokes, prepared.plan.strokes);
    }

    #[test]
    fn overlapping_brush_checkpoint_preserves_grid_and_slider_endpoints() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(CHECKPOINT_FILE);
        let (mut target, canvas, sample) = fixture();
        target.overlapping_disks = true;
        let mut options = external::PrepareOptions::new(
            canvas,
            4,
            &sample.swatches,
            Mode::Solid(sample.swatches[0].color),
            2,
        );
        options.brush_range = sample.brush_range;
        options.overlap = super::OVERLAP;
        let prepared = external::prepare_with_options(None, &options).unwrap();
        let writer = PaintCheckpoint::begin_at(
            &path,
            target.clone(),
            123,
            "Overlap".into(),
            canvas,
            &prepared,
        )
        .unwrap();
        writer.save_progress(1, 100).unwrap();
        let loaded = PaintCheckpoint::load_from(&path).unwrap().unwrap();
        assert_eq!(loaded.target, target);
        assert_eq!(loaded.plan.preview(), prepared.plan.preview());
        target.overlapping_disks = false;
        assert!(
            PaintCheckpoint::begin_at(
                &path,
                target,
                123,
                "Different footprint".into(),
                canvas,
                &prepared
            )
            .is_err()
        );
    }

    #[test]
    fn fixed_chair_restores_exact_ink_prefix_and_refuses_a_different_nib() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(CHECKPOINT_FILE);
        let (mut target, canvas, sample) = fixture();
        target.editor_mode = wipeink_core::vision::EditorKind::TattooChair.label().into();
        target.fixed_diameter = Some(5);
        let image = RgbaImage::from_fn(48, 48, |x, _| {
            let [r, g, b] = sample.swatches[usize::from(x >= 24)].color;
            Rgba([r, g, b, 255])
        });
        let mut options =
            external::PrepareOptions::new(canvas, 2, &sample.swatches, Mode::Artwork, 0);
        options.fixed_diameter = target.fixed_diameter;
        options.skin_tint = 166;
        options.layer_stroke_limit = Some(MAX_CHECKPOINT_STROKES);
        let mut prepared = external::prepare_with_options(Some(&image), &options).unwrap();
        let expected = prepared.take_verification_ink();
        assert_eq!(expected, image);
        assert!(prepared.plan.strokes.iter().any(|s| s.offset_px != [0; 2]));
        assert!(prepared.plan.preview().pixels().any(|p| p[3] == 0));
        let strokes = &prepared.plan.strokes;
        let split = strokes
            .iter()
            .position(|s| s.color != strokes[0].color)
            .unwrap();
        let save = |target| {
            PaintCheckpoint::begin_at(&path, target, 42, "Chair".into(), canvas, &prepared)
        };
        let writer = save(target.clone()).unwrap();
        writer.save_progress(split, 280).unwrap();
        let saved = PaintCheckpoint::load_from(&path).unwrap().unwrap();
        assert_eq!(saved.plan.preview(), prepared.plan.preview());
        let background = RgbaImage::from_pixel(101, 101, Rgba([166, 110, 87, 255]));
        let continuous =
            external::surface::simulate(&prepared, &background, canvas.first, 153, 1.0);
        let mut restored = external::prepare_with_options(Some(&image), &options).unwrap();
        assert_eq!(restored.take_verification_ink(), expected);
        assert_eq!(restored.plan.strokes, saved.plan.strokes);
        for s in &saved.plan.strokes {
            let [a, b] = prepared.mapping.screen_stroke(s).unwrap();
            assert_eq!(a[0].abs_diff(b[0]), 2 * s.start[0].abs_diff(s.end[0]));
            assert_eq!(a[1].abs_diff(b[1]), 2 * s.start[1].abs_diff(s.end[1]));
        }
        Arc::get_mut(&mut restored.plan)
            .unwrap()
            .strokes
            .truncate(split);
        let partial = external::surface::simulate(&restored, &background, canvas.first, 153, 1.0);
        restored.plan = Arc::clone(&saved.plan);
        let resumed = external::surface::simulate_from(
            &restored,
            &partial,
            canvas.first,
            153,
            1.0,
            saved.cursor,
        );
        assert_eq!(resumed, continuous);
        let mut execution = Execution::from_checkpoint(saved.plan, saved.cursor, saved.elapsed_ms);
        assert!(execution.resume());
        let mut next = split;
        while !execution.is_finished() {
            execution.tick(std::time::Instant::now(), |stroke, brush, color| {
                assert_eq!(stroke, strokes[next]);
                if next == split {
                    assert!(brush && color);
                }
                next += 1;
                Ok(())
            });
        }
        assert_eq!(next, strokes.len());
        let mut bad: SavedPlan<Vec<Stroke>> =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        bad.strokes[0].offset_px = [2, 0];
        assert!(bad.validate().is_err());
        bad.strokes[0].offset_px = [1, 0];
        bad.strokes[0].start = [47, 0];
        bad.strokes[0].end = [47, 0];
        assert!(bad.validate().is_err());
        for width in [None, Some(4), Some(6)] {
            target.fixed_diameter = width;
            assert!(save(target.clone()).is_err());
        }
    }

    #[test]
    fn checkpoint_progress_reuses_immutable_plan_and_rejects_torn_pairs() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(CHECKPOINT_FILE);
        let writer = begin_fixture(&path);
        let original = fs::read(&path).unwrap();
        assert!(PaintCheckpoint::load_from(&path).is_err());
        writer.save_progress(1, 100).unwrap();
        let loaded = PaintCheckpoint::load_from(&path).unwrap().unwrap();
        loaded.writer.save_progress(2, 220).unwrap();
        assert_eq!(fs::read(&path).unwrap(), original);
        let progress = fs::read(&writer.progress_path).unwrap();
        assert!(progress.len() < 128);
        assert!(writer.save_progress(1, 230).is_err());
        assert!(writer.save_progress(writer.total_strokes, 500).is_err());
        let latest = PaintCheckpoint::load_from(&path).unwrap().unwrap();
        assert_eq!((latest.cursor, latest.elapsed_ms), (2, 220));

        // Even another run of the identical plan must not inherit the cursor.
        let replacement = begin_fixture(&path);
        replacement.save_progress(1, 80).unwrap();
        assert!(loaded.writer.save_progress(3, 300).is_err());
        fs::write(&writer.progress_path, progress).unwrap();
        assert!(PaintCheckpoint::load_from(&path).is_err());
    }

    #[test]
    fn checkpoint_rechecks_the_reviewed_position_and_only_finishes_its_own_run() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(CHECKPOINT_FILE);
        let writer = begin_fixture(&path);
        writer.save_progress(1, 100).unwrap();
        let saved = PaintCheckpoint::load_from(&path).unwrap().unwrap();
        let resume = || saved.writer.verify_resume(saved.cursor, saved.elapsed_ms);
        resume().unwrap();
        writer.save_progress(1, 101).unwrap();
        assert!(resume().is_err());
        writer.save_progress(2, 200).unwrap();
        assert!(resume().is_err());
        let replacement = begin_fixture(&path);
        replacement.save_progress(1, 100).unwrap();
        assert!(resume().is_err());
        assert!(writer.finish().is_err());
        let active = PaintCheckpoint::load_from(&path).unwrap().unwrap();
        active.writer.verify_resume(1, 100).unwrap();
        active.writer.finish().unwrap();
        assert!(PaintCheckpoint::load_from(&path).unwrap().is_none());
        assert!(active.writer.verify_resume(1, 100).is_err());
    }

    #[test]
    fn checkpoint_cannot_resume_after_only_the_plan_was_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(CHECKPOINT_FILE);
        let writer = begin_fixture(&path);
        writer.save_progress(1, 100).unwrap();
        let progress = fs::read(&writer.progress_path).unwrap();
        begin_fixture(&path);
        fs::write(&writer.progress_path, progress).unwrap();
        assert!(writer.verify_resume(1, 100).is_err());
        assert!(writer.finish().is_err());
        assert!(path.exists());
    }

    #[test]
    fn checkpoint_rejects_in_range_progress_corruption_on_load_and_save() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(CHECKPOINT_FILE);
        let writer = begin_fixture(&path);
        writer.save_progress(2, 200).unwrap();
        let original = fs::read(&writer.progress_path).unwrap();
        for (field, value) in [
            ("cursor", serde_json::json!(1)),
            ("cursor", serde_json::json!(3)),
            ("elapsed_ms", serde_json::json!(199)),
            ("checksum", serde_json::Value::Null),
        ] {
            let mut progress: serde_json::Value = serde_json::from_slice(&original).unwrap();
            progress[field] = value;
            fs::write(&writer.progress_path, progress.to_string()).unwrap();
            assert!(PaintCheckpoint::load_from(&path).is_err());
            assert!(writer.save_progress(3, 300).is_err());
        }
    }

    #[test]
    fn legacy_progress_resumes_at_the_failed_stroke_after_another_interruption() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(CHECKPOINT_FILE);
        let writer = begin_fixture(&path);
        let start = writer.total_strokes - 2;
        let legacy = serde_json::json!({
            "plan_id": writer.plan_id, "cursor": start, "elapsed_ms": 100
        });
        fs::write(&writer.progress_path, legacy.to_string()).unwrap();
        let saved = PaintCheckpoint::load_from(&path).unwrap().unwrap();
        let mut execution =
            Execution::from_checkpoint(Arc::clone(&saved.plan), saved.cursor, saved.elapsed_ms);
        assert!(execution.resume());
        let mut next = start;
        while execution.status().state == wipeink_core::execution::ExecutionState::Running {
            execution.tick(std::time::Instant::now(), |stroke, _, _| {
                assert_eq!(stroke, saved.plan.strokes[next]);
                if next == start + 1 {
                    return Err("Interrupted before acknowledgement".into());
                }
                next += 1;
                Ok(())
            });
        }
        assert_eq!(execution.cursor(), start + 1);
        saved.writer.save_progress(execution.cursor(), 200).unwrap();
        let retry = PaintCheckpoint::load_from(&path).unwrap().unwrap();
        let mut execution = Execution::from_checkpoint(retry.plan, retry.cursor, retry.elapsed_ms);
        assert!(execution.resume());
        execution.tick(std::time::Instant::now(), |stroke, brush, color| {
            assert!(brush && color);
            assert_eq!(stroke, saved.plan.strokes[next]);
            next += 1;
            Ok(())
        });
        assert_eq!(next, writer.total_strokes);
        assert!(execution.is_finished());
    }

    #[test]
    fn checkpoint_rejects_missing_identity_and_misplaced_controls() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(CHECKPOINT_FILE);
        let (target, canvas, prepared) = fixture();
        let save = |target| {
            PaintCheckpoint::begin_at(&path, target, 123, "Test".into(), canvas, &prepared)
        };
        let writer = save(target.clone()).unwrap();
        writer.save_progress(1, 100).unwrap();
        for invalid in [
            CheckpointTarget {
                editor_mode: String::new(),
                ..target.clone()
            },
            CheckpointTarget {
                size: [0, 100],
                ..target.clone()
            },
            CheckpointTarget {
                brush_slider: Some([[0, 150], [620, 250]]),
                ..target.clone()
            },
            CheckpointTarget {
                size: [550, 600],
                ..target.clone()
            },
        ] {
            assert!(save(invalid).is_err());
        }
        let loaded = PaintCheckpoint::load_from(&path).unwrap().unwrap();
        assert_eq!(loaded.target, target);
        assert_eq!(loaded.cursor, 1);
    }

    #[test]
    fn checkpoint_rejects_legacy_missing_oversized_and_corrupt_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(CHECKPOINT_FILE);
        assert!(PaintCheckpoint::load_from(&path).unwrap().is_none());
        fs::write(&path, br#"{"version":1,"cursor":1,"total_strokes":2}"#).unwrap();
        assert!(
            PaintCheckpoint::load_from(&path)
                .unwrap_err()
                .contains("identity")
        );
        File::create(&path)
            .unwrap()
            .set_len(MAX_CHECKPOINT_BYTES + 1)
            .unwrap();
        assert!(PaintCheckpoint::load_from(&path).is_err());

        let writer = begin_fixture(&path);
        writer.save_progress(1, 10).unwrap();
        let mut saved: SavedPlan<Vec<Stroke>> =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        saved.strokes[0].end = [u32::MAX, 0];
        let invalid = serde_json::to_vec(&saved).unwrap();
        fs::write(&path, &invalid).unwrap();
        // Re-key the progress so the invalid coordinates must fail replay.
        let invalid_writer = CheckpointWriter::new(&path, plan_id(&invalid), saved.strokes.len());
        invalid_writer.write_progress(1, 10).unwrap();
        assert!(
            PaintCheckpoint::load_from(&path)
                .unwrap_err()
                .contains("stroke")
        );
        fs::remove_file(&path).unwrap();
        assert!(PaintCheckpoint::load_from(&path).is_err());
        let writer = begin_fixture(&path);
        writer.write_progress(writer.total_strokes, 10).unwrap();
        assert!(PaintCheckpoint::load_from(&path).is_err());
        fs::write(&writer.progress_path, b"{").unwrap();
        assert!(PaintCheckpoint::load_from(&path).is_err());
        fs::remove_file(&writer.progress_path).unwrap();
        assert!(PaintCheckpoint::load_from(&path).is_err());
    }

    #[test]
    fn timelapse_bounds_landscape_portrait_and_thin_frames_at_capture() {
        for (w, h, expected) in [
            (960, 540, (480, 270)),
            (270, 960, (135, 480)),
            (1, 2000, (1, 480)),
            (2000, 1, (480, 1)),
            (75, 120, (75, 120)),
        ] {
            let mut frames = TimelapseFrames::default();
            frames.push(RgbaImage::new(w, h)).unwrap();
            assert_eq!(frames.0[0].dimensions(), expected);
        }
    }

    #[test]
    fn timelapse_gif_keeps_the_final_frame_and_hold_at_capacity() {
        use image::{AnimationDecoder, codecs::gif::GifDecoder};

        let dir = tempfile::tempdir().unwrap();
        let gif_path = dir.path().join("timelapse.gif");
        let mut frames = TimelapseFrames::default();
        for _ in 0..TIMELAPSE_MAX_FRAMES {
            frames
                .push(RgbaImage::from_pixel(8, 4, Rgba([20, 20, 20, 255])))
                .unwrap();
        }
        let final_color = Rgba([225, 15, 50, 255]);
        frames
            .push(RgbaImage::from_pixel(16, 8, final_color))
            .unwrap();
        encode_timelapse_gif(frames, 120, &gif_path).unwrap();
        let reader = std::io::BufReader::new(fs::File::open(gif_path).unwrap());
        let decoded = GifDecoder::new(reader)
            .unwrap()
            .into_frames()
            .collect_frames()
            .unwrap();
        assert_eq!(decoded.len(), TIMELAPSE_MAX_FRAMES);
        assert_eq!(decoded[0].delay().numer_denom_ms(), (120, 1));
        let last = decoded.last().unwrap();
        assert_eq!(last.delay().numer_denom_ms(), (700, 1));
        assert_eq!(last.buffer().dimensions(), (8, 4));
        assert!(last.buffer().pixels().all(|pixel| *pixel == final_color));
    }

    #[test]
    fn timelapse_invalid_frames_or_output_do_not_publish_a_gif() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("empty.gif");
        let mut frames = TimelapseFrames::default();
        assert!(frames.push(RgbaImage::new(0, 4)).is_err());
        assert!(encode_timelapse_gif(frames, 120, &path).is_err());
        assert!(!path.exists());

        fs::write(&path, b"existing file").unwrap();
        let mut frames = TimelapseFrames::default();
        frames.push(RgbaImage::new(4, 4)).unwrap();
        assert!(encode_timelapse_gif(frames, 120, &path.join("out.gif")).is_err());
        assert_eq!(fs::read(path).unwrap(), b"existing file");
    }
}
