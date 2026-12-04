//! Offline Smart Vision workspace. All automatic results are suggestions; correction
//! and palette transfer are explicit. Only the current screenshot and one reference
//! are retained. Nothing is captured or dispatched to another application.

use std::{
    path::PathBuf,
    sync::{Arc, mpsc},
    thread,
};

use eframe::egui::{self, Color32, Pos2, Rect, Stroke, StrokeKind, TextureHandle, Vec2};
use image::RgbaImage;
use wipeink_core::{
    art::Palette,
    vision::{
        self, Frame, FrameDifference, FrameGeometry, GridCalibration, GridSample, Mask, PixelRect,
        Point, SwatchChange,
    },
};

const ACCENT: Color32 = Color32::from_rgb(240, 151, 92);
const GUIDE: Color32 = Color32::from_rgb(99, 215, 213);
const WARNING: Color32 = Color32::from_rgb(253, 207, 100);
const CHANGED: Color32 = Color32::from_rgb(247, 119, 181);
const UV: Rect = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
const MAX_MARKS: usize = 64;

#[derive(Default)]
pub(crate) struct VisionPanel {
    current: Option<Document>,
    reference: Option<Snapshot>,
    load_job: Option<Job<Result<Option<Loaded>, String>>>,
    compare_job: Option<Job<(u64, Comparison)>>,
    highlight_job: Option<Job<(HighlightKey, Option<OverlayImage>)>>,
    compared: Option<u64>,
    highlighted: Option<HighlightKey>,
    comparison: Option<(FrameDifference, Option<Overlay>)>,
    highlight: Option<Overlay>,
    revision: u64,
    screenshot: u64,
    marks: MarkerTool,
    draft: GridDraft,
    guide_start: Option<Point>,
    viewport_drag: Option<[Point; 2]>,
    selected: Option<usize>,
    show_delta: bool,
    show_color: bool,
    tolerance: Option<u8>,
    zoom: Option<f32>,
    status: Option<String>,
}

#[derive(Clone)]
struct Snapshot {
    source: PathBuf,
    image: Arc<RgbaImage>,
    geometry: FrameGeometry,
    grid: Option<Arc<GridSample>>,
}

impl Snapshot {
    fn frame(&self) -> Frame<'_> {
        Frame {
            image: &self.image,
            geometry: &self.geometry,
            grid: self.grid.as_deref(),
        }
    }

    fn name(&self) -> String {
        self.source
            .file_name()
            .unwrap_or(self.source.as_os_str())
            .to_string_lossy()
            .into_owned()
    }
}

struct Automatic {
    grid: Arc<GridSample>,
    confidence: f32,
    ambiguous: bool,
}

struct Loaded {
    snapshot: Snapshot,
    automatic: Option<Automatic>,
    image: egui::ColorImage,
}

struct Document {
    snapshot: Snapshot,
    automatic: Option<Automatic>,
    texture: TextureHandle,
}

impl Document {
    fn is_automatic(&self) -> bool {
        self.automatic
            .as_ref()
            .zip(self.snapshot.grid.as_ref())
            .is_some_and(|(a, b)| Arc::ptr_eq(&a.grid, b))
    }
}

struct Job<T>(mpsc::Receiver<T>);

impl<T: Send + 'static> Job<T> {
    fn start(
        ctx: &egui::Context,
        name: &'static str,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Result<Self, String> {
        let ctx = ctx.clone();
        let (send, receive) = mpsc::sync_channel(1);
        thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                let _ = send.send(work());
                ctx.request_repaint();
            })
            .map_err(|error| format!("Could not start {name}: {error}"))?;
        Ok(Self(receive))
    }

    fn take(slot: &mut Option<Self>) -> Option<Result<T, &'static str>> {
        let outcome = match slot.as_ref()?.0.try_recv() {
            Ok(value) => Ok(value),
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => {
                Err("A screenshot worker stopped unexpectedly.")
            }
        };
        *slot = None;
        Some(outcome)
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum MarkerTool {
    #[default]
    Inspect,
    Corners,
    Viewport,
    Guide,
    Landmark,
}

struct GridDraft {
    rows: u16,
    columns: u16,
    points: Vec<Point>,
}

impl Default for GridDraft {
    fn default() -> Self {
        Self {
            rows: 4,
            columns: 8,
            points: Vec::new(),
        }
    }
}

impl GridDraft {
    fn blank(&self) -> GridCalibration {
        GridCalibration {
            corners: [Point::default(); 4],
            rows: self.rows,
            columns: self.columns,
        }
    }

    fn from_calibration(calibration: GridCalibration) -> Self {
        Self {
            rows: calibration.rows,
            columns: calibration.columns,
            points: calibration
                .corner_indices()
                .iter()
                .map(|&i| calibration.corners[i])
                .collect(),
        }
    }

    fn calibration(&self) -> Option<GridCalibration> {
        let mut calibration = self.blank();
        let indices = calibration.corner_indices();
        if self.points.len() != indices.len() {
            return None;
        }
        for (&index, &point) in indices.iter().zip(&self.points) {
            calibration.corners[index] = point;
        }
        Some(calibration)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct HighlightKey {
    screenshot: u64,
    color: [u8; 3],
    tolerance: u8,
}

struct OverlayImage {
    bounds: PixelRect,
    image: egui::ColorImage,
}

impl OverlayImage {
    fn new(mask: &Mask, color: Color32) -> Option<Self> {
        mask.marked.iter().any(|&marked| marked).then(|| Self {
            bounds: mask.bounds,
            image: egui::ColorImage::new(
                [mask.size[0] as usize, mask.size[1] as usize],
                mask.marked
                    .iter()
                    .map(|&marked| if marked { color } else { Color32::TRANSPARENT })
                    .collect(),
            ),
        })
    }

    fn upload(self, ctx: &egui::Context, name: &str) -> Overlay {
        Overlay {
            bounds: self.bounds,
            texture: ctx.load_texture(name, self.image, egui::TextureOptions::NEAREST),
        }
    }
}

struct Overlay {
    bounds: PixelRect,
    texture: TextureHandle,
}

struct Comparison {
    result: FrameDifference,
    overlay: Option<OverlayImage>,
}

impl VisionPanel {
    /// Returns colors only after an explicit **Apply palette** action.
    pub(crate) fn show(&mut self, ui: &mut egui::Ui, dialog: rfd::FileDialog) -> Option<Palette> {
        self.receive(ui.ctx());
        ui.label(
            "Use regular swatch grids and correct uncertain positions before applying the palette.",
        );
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    self.load_job.is_none(),
                    egui::Button::new("Open screenshot…"),
                )
                .clicked()
            {
                self.status = None;
                match Job::start(ui.ctx(), "screenshot import", move || {
                    open_screenshot(dialog)
                }) {
                    Ok(job) => self.load_job = Some(job),
                    Err(error) => self.status = Some(error),
                }
            }
            if ui
                .add_enabled(
                    self.current.is_some(),
                    egui::Button::new("Use current as reference"),
                )
                .clicked()
            {
                self.reference = self.current.as_ref().map(|doc| doc.snapshot.clone());
                self.invalidate_comparison();
            }
            if self.reference.is_some() && ui.button("Clear reference").clicked() {
                self.reference = None;
                self.invalidate_comparison();
            }
            if self.load_job.is_some() {
                ui.spinner();
                ui.label("Opening or analyzing screenshot…");
            }
        });
        if let Some(message) = &self.status {
            ui.colored_label(WARNING, message);
        }
        let Some(document) = &self.current else {
            ui.separator();
            ui.label("Open a screenshot to look for solid, evenly spaced swatches. If no good match is found, mark the outer swatch centers yourself.");
            ui.weak("No screen recording, game connection, or automated input.");
            return None;
        };
        let snapshot = &document.snapshot;
        ui.weak(format!(
            "{}  ·  {} × {} px",
            snapshot.name(),
            snapshot.image.width(),
            snapshot.image.height()
        ));
        if let Some(reference) = &self.reference {
            ui.weak(format!(
                "Reference: {}  ·  {} × {} px",
                reference.name(),
                reference.image.width(),
                reference.image.height()
            ));
            self.comparison_ui(ui);
        }
        ui.separator();
        self.tools_ui(ui);
        self.preview_ui(ui);
        let applied = self.palette_ui(ui);
        self.annotations_ui(ui);
        self.schedule(ui.ctx());
        applied
    }

    fn receive(&mut self, ctx: &egui::Context) {
        if let Some(result) = Job::take(&mut self.load_job) {
            match result {
                Ok(Ok(Some(Loaded {
                    snapshot,
                    automatic,
                    image,
                }))) => {
                    if self.reference.is_none() {
                        self.reference = self.current.as_ref().map(|doc| doc.snapshot.clone());
                    }
                    self.draft = automatic
                        .as_ref()
                        .map(|a| GridDraft::from_calibration(a.grid.calibration))
                        .unwrap_or_default();
                    self.current = Some(Document {
                        snapshot,
                        automatic,
                        texture: ctx.load_texture(
                            "vision-screenshot",
                            image,
                            egui::TextureOptions::LINEAR,
                        ),
                    });
                    self.screenshot = self.screenshot.wrapping_add(1);
                    self.status = None;
                    self.selected = None;
                    self.zoom = None;
                    self.highlight = None;
                    self.set_tool(MarkerTool::Inspect);
                    self.invalidate_comparison();
                }
                Ok(Ok(None)) => {}
                Ok(Err(message)) => self.status = Some(message),
                Err(message) => self.status = Some(message.into()),
            }
        }
        if let Some(result) = Job::take(&mut self.compare_job) {
            match result {
                Ok((revision, comparison)) if revision == self.revision => {
                    self.comparison = Some((
                        comparison.result,
                        comparison.overlay.map(|o| o.upload(ctx, "vision-changes")),
                    ));
                }
                Ok(_) => {}
                Err(message) => self.status = Some(message.into()),
            }
        }
        if let Some(result) = Job::take(&mut self.highlight_job) {
            match result {
                Ok((key, overlay)) if Some(key) == self.highlight_key() => {
                    self.highlight = overlay.map(|o| o.upload(ctx, "vision-color"));
                }
                Ok((key, _)) => {
                    if self.highlighted == Some(key) {
                        self.highlighted = None;
                    }
                }
                Err(message) => self.status = Some(message.into()),
            }
        }
    }

    fn schedule(&mut self, ctx: &egui::Context) {
        if self.compare_job.is_none()
            && self.compared != Some(self.revision)
            && let Some((reference, current)) = self.reference.as_ref().zip(self.current.as_ref())
        {
            let (before, after) = (reference.clone(), current.snapshot.clone());
            let revision = self.revision;
            self.compared = Some(revision);
            match Job::start(ctx, "frame comparison", move || {
                let result = vision::compare_frames(before.frame(), after.frame());
                let overlay = OverlayImage::new(
                    &result.pixels,
                    Color32::from_rgba_unmultiplied(245, 98, 167, 112),
                );
                (revision, Comparison { result, overlay })
            }) {
                Ok(job) => self.compare_job = Some(job),
                Err(error) => self.status = Some(error),
            }
        }
        if self.highlight_job.is_none()
            && let Some(key) = self.highlight_key()
            && self.highlighted != Some(key)
            && let Some(current) = &self.current
        {
            let image = Arc::clone(&current.snapshot.image);
            self.highlighted = Some(key);
            self.highlight = None;
            match Job::start(ctx, "color highlight", move || {
                let mask = vision::highlight_color(&image, key.color, key.tolerance);
                (
                    key,
                    OverlayImage::new(&mask, Color32::from_rgba_unmultiplied(255, 190, 62, 115)),
                )
            }) {
                Ok(job) => self.highlight_job = Some(job),
                Err(error) => self.status = Some(error),
            }
        }
    }

    fn invalidate_comparison(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.comparison = None;
    }

    fn highlight_key(&self) -> Option<HighlightKey> {
        if !self.show_color {
            return None;
        }
        let grid = self.current.as_ref()?.snapshot.grid.as_ref()?;
        let color = grid.swatches.get(self.selected?)?.color?;
        Some(HighlightKey {
            screenshot: self.screenshot,
            color,
            tolerance: self.tolerance.unwrap_or(24),
        })
    }

    fn comparison_ui(&mut self, ui: &mut egui::Ui) {
        if let Some((diff, _)) = &self.comparison {
            ui.horizontal_wrapped(|ui| {
                ui.label(format!(
                    "{:.1}% changed viewport samples",
                    100.0 * diff.changed_fraction
                ));
                ui.checkbox(&mut self.show_delta, "Show pixel changes");
            });
            let changes = [
                (diff.geometry.resolution, "resolution"),
                (diff.geometry.viewport, "viewport"),
                (diff.geometry.grid, "swatch grid"),
                (diff.geometry.guides, "guides"),
                (diff.geometry.landmarks, "landmarks"),
            ];
            let changed: Vec<_> = changes
                .iter()
                .filter_map(|&(flag, name)| flag.then_some(name))
                .collect();
            if !changed.is_empty() {
                ui.colored_label(WARNING, format!("Geometry changed: {}. Check alignment before interpreting color differences.", changed.join(", ")));
            }
            if let Some(swatches) = &diff.swatches {
                let changed = swatches
                    .iter()
                    .filter(|&&c| c == SwatchChange::Changed)
                    .count();
                let uncertain = swatches
                    .iter()
                    .filter(|&&c| c == SwatchChange::Uncertain)
                    .count();
                ui.weak(format!(
                    "Grid by row and column: {changed} changed, {uncertain} uncertain."
                ));
            } else {
                ui.weak("Swatch comparison requires matching row and column counts in both screenshots.");
            }
        } else if self.compare_job.is_some() || self.compared != Some(self.revision) {
            ui.weak("Comparing current screenshot to reference…");
        }
    }

    fn set_tool(&mut self, tool: MarkerTool) {
        self.marks = tool;
        self.guide_start = None;
        self.viewport_drag = None;
    }

    fn tools_ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            for (tool, title) in [
                (MarkerTool::Inspect, "Inspect"),
                (MarkerTool::Corners, "Calibrate grid"),
                (MarkerTool::Viewport, "Set viewport"),
                (MarkerTool::Guide, "Add guide"),
                (MarkerTool::Landmark, "Add landmark"),
            ] {
                if ui.selectable_label(self.marks == tool, title).clicked() {
                    self.set_tool(tool);
                }
            }
        });
        match self.marks {
            MarkerTool::Inspect => {
                ui.weak("Select a swatch on the screenshot or in the palette below.");
            }
            MarkerTool::Corners => self.calibration_ui(ui),
            MarkerTool::Viewport => {
                ui.weak("Drag a rectangle over the area to compare. The default viewport is the whole screenshot.");
            }
            MarkerTool::Guide => {
                ui.weak(if self.guide_start.is_some() {
                    "Click the second guide endpoint."
                } else {
                    "Click the first guide endpoint."
                });
            }
            MarkerTool::Landmark => {
                ui.weak("Click the location of a landmark. Remove or replace markers in the annotations list.");
            }
        }
        ui.add(
            egui::Slider::new(self.zoom.get_or_insert(1.0), 1.0..=4.0)
                .text("Preview zoom")
                .suffix("×"),
        );
    }

    fn calibration_ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            let previous = self.draft.blank().corner_indices();
            ui.label("Rows");
            let rows =
                ui.add(egui::DragValue::new(&mut self.draft.rows).range(1..=vision::MAX_GRID_SIDE));
            ui.label("Columns");
            let columns = ui.add(
                egui::DragValue::new(&mut self.draft.columns).range(1..=vision::MAX_GRID_SIDE),
            );
            if rows.changed() || columns.changed() {
                let keep = previous
                    .iter()
                    .zip(self.draft.blank().corner_indices())
                    .take_while(|(a, b)| a == b)
                    .count();
                self.draft.points.truncate(keep);
                self.status = None;
            }
            if ui.button("Pick centers again").clicked() {
                self.draft.points.clear();
                self.status = None;
            }
            if ui
                .add_enabled(
                    !self.draft.points.is_empty(),
                    egui::Button::new("Undo point"),
                )
                .clicked()
            {
                self.draft.points.pop();
                self.status = None;
            }
            let calibration = self.draft.calibration();
            if ui
                .add_enabled(calibration.is_some(), egui::Button::new("Sample grid"))
                .clicked()
                && let Some(calibration) = calibration
                && let Some(document) = &mut self.current
            {
                match vision::sample_grid(&document.snapshot.image, calibration) {
                    Ok(grid) => {
                        document.snapshot.grid = Some(Arc::new(grid));
                        self.status = None;
                        self.selected = None;
                        self.set_tool(MarkerTool::Inspect);
                        self.invalidate_comparison();
                    }
                    Err(error) => self.status = Some(error.to_string()),
                }
            }
        });
        if usize::from(self.draft.rows) * usize::from(self.draft.columns) > vision::MAX_GRID_CELLS {
            ui.colored_label(WARNING, "Use at most 256 cells.");
        }
        let indices = self.draft.blank().corner_indices();
        if let Some(&next) = indices.get(self.draft.points.len()) {
            ui.weak(format!(
                "Click the center of the {} swatch ({}/{}).",
                ["top-left", "top-right", "bottom-right", "bottom-left"][next],
                self.draft.points.len() + 1,
                indices.len()
            ));
        } else {
            ui.weak("Sample the marked centers, or pick them again to correct the grid.");
        }
    }

    fn preview_ui(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::both()
            .id_salt("vision-preview")
            .max_height(520.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                let Some(document) = &self.current else {
                    return;
                };
                let snapshot = &document.snapshot;
                let pixels = egui::vec2(
                    snapshot.image.width() as f32,
                    snapshot.image.height() as f32,
                );
                let fit =
                    ((ui.available_width() - 12.0).max(64.0) / pixels.x).min(485.0 / pixels.y);
                let size = pixels * (fit * self.zoom.unwrap_or(1.0));
                let sense = if self.marks == MarkerTool::Viewport {
                    egui::Sense::click_and_drag()
                } else {
                    egui::Sense::click()
                };
                let (box_rect, response) = ui.allocate_exact_size(size, sense);
                let projection = Projection {
                    rect: box_rect,
                    pixels,
                };
                let painter = ui.painter_at(box_rect);
                painter.rect_filled(box_rect, 0.0, Color32::from_gray(28));
                painter.image(document.texture.id(), box_rect, UV, Color32::WHITE);
                if self.show_delta
                    && let Some((_, Some(overlay))) = &self.comparison
                {
                    painter.image(
                        overlay.texture.id(),
                        projection.bounds(overlay.bounds),
                        UV,
                        Color32::WHITE,
                    );
                }
                if self.highlighted == self.highlight_key()
                    && let Some(overlay) = &self.highlight
                {
                    painter.image(
                        overlay.texture.id(),
                        projection.bounds(overlay.bounds),
                        UV,
                        Color32::WHITE,
                    );
                }
                if let Some(viewport) = snapshot.geometry.viewport {
                    outline(&painter, projection.bounds(viewport), GUIDE, 1.4);
                }
                if let Some([a, b]) = self.viewport_drag {
                    outline(
                        &painter,
                        projection.bounds(PixelRect::from_points(a, b)),
                        ACCENT,
                        1.6,
                    );
                }
                for (i, &[a, b]) in snapshot.geometry.guides.iter().enumerate() {
                    let a = projection.screen(a);
                    let b = projection.screen(b);
                    painter.line_segment([a, b], Stroke::new(3.0, Color32::BLACK));
                    painter.line_segment([a, b], Stroke::new(1.5, GUIDE));
                    pin(&painter, a, format!("G{}", i + 1), GUIDE);
                }
                if let Some(start) = self.guide_start {
                    pin(&painter, projection.screen(start), "1", GUIDE);
                }
                for (i, &point) in snapshot.geometry.landmarks.iter().enumerate() {
                    pin(
                        &painter,
                        projection.screen(point),
                        format!("L{}", i + 1),
                        GUIDE,
                    );
                }
                if let Some(grid) = &snapshot.grid {
                    let switches = self
                        .comparison
                        .as_ref()
                        .and_then(|(diff, _)| diff.swatches.as_deref());
                    for (i, swatch) in grid.swatches.iter().enumerate() {
                        let changed = switches.and_then(|changes| changes.get(i)).copied();
                        let bounds = projection.bounds(swatch.bounds);
                        let visible = Rect::from_center_size(
                            bounds.center(),
                            bounds.size().max(Vec2::splat(5.0)),
                        );
                        let selected = self.selected == Some(i);
                        let color = swatch_marker_color(swatch.confidence, changed, selected);
                        outline(&painter, visible, color, if selected { 2.4 } else { 1.0 });
                    }
                }
                if self.marks == MarkerTool::Corners {
                    for (i, &point) in self.draft.points.iter().enumerate() {
                        pin(
                            &painter,
                            projection.screen(point),
                            (i + 1).to_string(),
                            ACCENT,
                        );
                    }
                }
                if let Some(hover) = response.hover_pos() {
                    let point = projection.point(hover);
                    let rect = painter.clip_rect();
                    painter.text(
                        rect.left_bottom() + egui::vec2(6.0, -6.0),
                        egui::Align2::LEFT_BOTTOM,
                        format!("{} , {} px", point.x as u32, point.y as u32),
                        egui::FontId::monospace(11.0),
                        Color32::WHITE,
                    );
                }
                self.edit_preview(ui, response, projection);
            });
    }

    fn edit_preview(&mut self, ui: &egui::Ui, response: egui::Response, projection: Projection) {
        let tool = self.marks;
        let primary = egui::PointerButton::Primary;
        let pointer = response.interact_pointer_pos().map(|p| projection.point(p));
        if tool == MarkerTool::Viewport {
            if response.drag_started_by(primary)
                && let Some(point) = pointer
            {
                let start = ui
                    .input(|input| input.pointer.press_origin())
                    .map_or(point, |origin| projection.point(origin));
                self.viewport_drag = Some([start, point]);
            }
            if let Some(drag) = &mut self.viewport_drag
                && let Some(point) = pointer
            {
                drag[1] = point;
            }
            if response.drag_stopped_by(primary)
                && let Some([a, b]) = self.viewport_drag.take()
                && let Some(document) = &mut self.current
            {
                document.snapshot.geometry.viewport = Some(PixelRect::from_points(a, b));
                self.invalidate_comparison();
            }
            return;
        }
        if !response.clicked_by(primary) {
            return;
        }
        let (Some(point), Some(document)) = (pointer, &mut self.current) else {
            return;
        };
        let snapshot = &mut document.snapshot;
        match tool {
            MarkerTool::Inspect => {
                self.selected = snapshot.grid.as_ref().and_then(|grid| {
                    let at = projection.screen(point);
                    grid.swatches
                        .iter()
                        .enumerate()
                        .filter_map(|(i, s)| {
                            let distance = at.distance(projection.screen(s.center));
                            (projection.bounds(s.bounds).contains(at) || distance <= 8.0)
                                .then_some((i, distance))
                        })
                        .min_by(|a, b| a.1.total_cmp(&b.1))
                        .map(|(i, _)| i)
                });
            }
            MarkerTool::Corners => {
                if self.draft.points.len() < self.draft.blank().corner_indices().len() {
                    self.draft.points.push(point);
                }
            }
            MarkerTool::Guide => {
                if snapshot.geometry.guides.len() >= MAX_MARKS {
                    self.status = Some("Remove an existing guide before adding another.".into());
                } else if let Some(start) = self.guide_start.take() {
                    if start != point {
                        snapshot.geometry.guides.push([start, point]);
                        self.invalidate_comparison();
                    }
                } else {
                    self.guide_start = Some(point);
                }
            }
            MarkerTool::Landmark => {
                if snapshot.geometry.landmarks.len() < MAX_MARKS {
                    snapshot.geometry.landmarks.push(point);
                    self.invalidate_comparison();
                } else {
                    self.status = Some("Remove an existing landmark before adding another.".into());
                }
            }
            MarkerTool::Viewport => unreachable!("viewport handled above"),
        }
    }

    fn palette_ui(&mut self, ui: &mut egui::Ui) -> Option<Palette> {
        let document = self.current.as_mut()?;
        let mut restore = false;
        let mut clear = false;
        let mut applied = None;
        ui.heading("Sampled palette");
        ui.horizontal_wrapped(|ui| {
            if document.automatic.is_some()
                && !document.is_automatic()
                && ui.button("Restore auto grid").clicked()
            {
                restore = true;
            }
            if document.snapshot.grid.is_some() && ui.button("Clear grid").clicked() {
                clear = true;
            }
        });
        if let Some(grid) = &document.snapshot.grid {
            let uncertain = grid
                .swatches
                .iter()
                .filter(|s| s.confidence < vision::MIN_SAMPLE_CONFIDENCE)
                .count();
            let missing = grid.swatches.iter().filter(|s| s.color.is_none()).count();
            if let Some(auto) = document
                .automatic
                .as_ref()
                .filter(|_| document.is_automatic())
            {
                let text = format!(
                    "Automatic proposal  ·  {} × {}  ·  {:.0}% heuristic confidence",
                    grid.calibration.rows,
                    grid.calibration.columns,
                    auto.confidence * 100.0
                );
                if auto.confidence < 0.75 || auto.ambiguous {
                    ui.colored_label(WARNING, text);
                    ui.weak(if auto.ambiguous {
                        "Similar grids were found. Verify the proposed cells or calibrate manually."
                    } else {
                        "Evidence is weak. Verify the proposed cells or calibrate manually."
                    });
                } else {
                    ui.label(text);
                }
            } else {
                ui.label(format!(
                    "Manually calibrated  ·  {} × {}",
                    grid.calibration.rows, grid.calibration.columns
                ));
            }
            if uncertain > 0 {
                ui.colored_label(WARNING, format!("{uncertain} uncertain sample(s), {missing} without opaque color. Check the yellow cells before applying."));
            }
            let changes = self
                .comparison
                .as_ref()
                .and_then(|(diff, _)| diff.swatches.as_deref());
            egui::ScrollArea::horizontal()
                .id_salt("vision-swatches")
                .show(ui, |ui| {
                    for (row, cells) in grid
                        .swatches
                        .chunks(usize::from(grid.calibration.columns))
                        .enumerate()
                    {
                        ui.horizontal(|ui| {
                            for (column, cell) in cells.iter().enumerate() {
                                let i = row * usize::from(grid.calibration.columns) + column;
                                let selected = self.selected == Some(i);
                                let change = changes.and_then(|changes| changes.get(i)).copied();
                                let marker = swatch_marker_color(cell.confidence, change, selected);
                                let (label, fill) = cell
                                    .color
                                    .map_or(("—", Color32::from_gray(43)), |[r, g, b]| {
                                        (" ", Color32::from_rgb(r, g, b))
                                    });
                                let text = cell.color.map_or_else(
                                    || "No opaque RGB".to_owned(),
                                    |[r, g, b]| format!("#{r:02X}{g:02X}{b:02X}"),
                                );
                                let response = ui
                                    .add_sized(
                                        [28.0, 24.0],
                                        egui::Button::new(label).fill(fill).stroke(Stroke::new(
                                            if selected { 2.4 } else { 1.0 },
                                            marker,
                                        )),
                                    )
                                    .accessible_name(format!(
                                        "Row {}, column {}: {text}",
                                        row + 1,
                                        column + 1
                                    ))
                                    .on_hover_text(format!(
                                        "Row {}, column {} · {text} · {:.0}% local agreement{}",
                                        row + 1,
                                        column + 1,
                                        cell.confidence * 100.0,
                                        match change {
                                            Some(SwatchChange::Changed) =>
                                                " · changed vs reference",
                                            Some(SwatchChange::Uncertain) =>
                                                " · uncertain comparison",
                                            _ => "",
                                        }
                                    ));
                                if response.clicked() {
                                    self.selected = Some(i);
                                }
                            }
                        });
                    }
                });
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut self.show_color, "Highlight similar colors");
                if self.show_color {
                    ui.add(
                        egui::Slider::new(self.tolerance.get_or_insert(24), 1..=64)
                            .text("RGB tolerance"),
                    );
                    if self.selected.is_none() {
                        ui.weak("Select a swatch to highlight.");
                    }
                }
                if ui
                    .add_enabled(
                        missing == 0 && !clear && !restore,
                        egui::Button::new("Apply palette"),
                    )
                    .clicked()
                {
                    let source = &document.snapshot.source;
                    let name = source
                        .file_stem()
                        .and_then(|name| name.to_str())
                        .map_or_else(
                            || "Screenshot palette".into(),
                            |name| format!("{name} palette"),
                        );
                    applied = grid.palette(name);
                }
            });
        } else {
            ui.weak(
                "No grid selected. Use Calibrate grid to mark and sample the palette yourself.",
            );
        }
        if clear || restore {
            document.snapshot.grid = if restore {
                document.automatic.as_ref().map(|a| Arc::clone(&a.grid))
            } else {
                None
            };
            self.draft = document
                .snapshot
                .grid
                .as_ref()
                .map(|grid| GridDraft::from_calibration(grid.calibration))
                .unwrap_or_default();
            self.selected = None;
            self.status = None;
            self.invalidate_comparison();
        }
        applied
    }

    fn annotations_ui(&mut self, ui: &mut egui::Ui) {
        let Some(document) = &mut self.current else {
            return;
        };
        let geometry = &mut document.snapshot.geometry;
        let mut changed = false;
        ui.collapsing(
            format!(
                "Annotations  ·  {} guides  ·  {} landmarks",
                geometry.guides.len(),
                geometry.landmarks.len()
            ),
            |ui| {
                if let Some(r) = geometry.viewport {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(format!(
                            "Viewport: ({}, {}), {} × {} px",
                            r.left,
                            r.top,
                            r.width(),
                            r.height()
                        ));
                        if ui.button("Reset viewport").clicked() {
                            geometry.viewport = None;
                            changed = true;
                        }
                    });
                } else {
                    ui.weak("Viewport: whole screenshot");
                }
                let mut remove = None;
                for (i, &[a, b]) in geometry.guides.iter().enumerate() {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(format!(
                            "G{}  ({:.0}, {:.0}) to ({:.0}, {:.0})",
                            i + 1,
                            a.x,
                            a.y,
                            b.x,
                            b.y
                        ));
                        if ui.button("Remove guide").clicked() {
                            remove = Some(i);
                        }
                    });
                }
                if let Some(i) = remove {
                    geometry.guides.remove(i);
                    changed = true;
                }
                let mut remove = None;
                for (i, &p) in geometry.landmarks.iter().enumerate() {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(format!("L{}  ({:.0}, {:.0})", i + 1, p.x, p.y));
                        if ui.button("Remove landmark").clicked() {
                            remove = Some(i);
                        }
                    });
                }
                if let Some(i) = remove {
                    geometry.landmarks.remove(i);
                    changed = true;
                }
            },
        );
        if changed {
            self.status = None;
            self.invalidate_comparison();
        }
    }
}

struct Projection {
    rect: Rect,
    pixels: Vec2,
}

impl Projection {
    fn screen(&self, point: Point) -> Pos2 {
        self.rect.min
            + egui::vec2(point.x / self.pixels.x, point.y / self.pixels.y) * self.rect.size()
    }

    fn point(&self, screen: Pos2) -> Point {
        let f = (screen - self.rect.min) / self.rect.size();
        Point::new(
            (f.x.max(0.0) * self.pixels.x).min(self.pixels.x.next_down()),
            (f.y.max(0.0) * self.pixels.y).min(self.pixels.y.next_down()),
        )
    }

    fn bounds(&self, r: PixelRect) -> Rect {
        Rect::from_min_max(
            self.screen(Point::new(r.left as f32, r.top as f32)),
            self.screen(Point::new(r.right as f32, r.bottom as f32)),
        )
    }
}

fn outline(painter: &egui::Painter, rect: Rect, color: Color32, width: f32) {
    painter.rect_stroke(
        rect,
        0.0,
        Stroke::new(width + 2.0, Color32::from_black_alpha(180)),
        StrokeKind::Inside,
    );
    painter.rect_stroke(rect, 0.0, Stroke::new(width, color), StrokeKind::Inside);
}

fn pin(painter: &egui::Painter, pos: Pos2, label: impl ToString, color: Color32) {
    painter.circle_filled(pos, 4.5, Color32::BLACK);
    painter.circle_stroke(pos, 3.2, Stroke::new(1.6, color));
    painter.text(
        pos + egui::vec2(6.0, 0.0),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::monospace(11.0),
        color,
    );
}

fn swatch_marker_color(confidence: f32, change: Option<SwatchChange>, selected: bool) -> Color32 {
    if selected {
        Color32::WHITE
    } else if confidence < vision::MIN_SAMPLE_CONFIDENCE || change == Some(SwatchChange::Uncertain)
    {
        WARNING
    } else if change == Some(SwatchChange::Changed) {
        CHANGED
    } else {
        GUIDE
    }
}

fn open_screenshot(dialog: rfd::FileDialog) -> Result<Option<Loaded>, String> {
    let source = dialog
        .set_title("WipeInk — Open screenshot")
        .add_filter("Screenshot images", &["png", "jpg", "jpeg", "bmp", "webp"])
        .pick_file();
    source.map(load_screenshot).transpose()
}

fn load_screenshot(source: PathBuf) -> Result<Loaded, String> {
    let image =
        vision::load(&source).map_err(|error| format!("Could not open screenshot: {error}"))?;
    let automatic = vision::detect_grid(&image).map(|detection| Automatic {
        grid: Arc::new(detection.grid),
        confidence: detection.confidence,
        ambiguous: detection.ambiguous,
    });
    let preview = preview_image(&image);
    Ok(Loaded {
        snapshot: Snapshot {
            source,
            image: Arc::new(image),
            geometry: FrameGeometry::default(),
            grid: automatic.as_ref().map(|auto| Arc::clone(&auto.grid)),
        },
        automatic,
        image: preview,
    })
}

fn preview_image(image: &RgbaImage) -> egui::ColorImage {
    let (width, height) = image.dimensions();
    let longest = width.max(height);
    const PREVIEW_EDGE: u32 = 1600;
    let convert = |image: &RgbaImage| {
        egui::ColorImage::from_rgba_unmultiplied(
            [image.width() as usize, image.height() as usize],
            image.as_raw(),
        )
    };
    if longest <= PREVIEW_EDGE {
        return convert(image);
    }
    let scale = |extent: u32| {
        ((u64::from(extent) * u64::from(PREVIEW_EDGE) / u64::from(longest)) as u32).max(1)
    };
    let reduced = image::imageops::thumbnail(image, scale(width), scale(height));
    convert(&reduced)
}
