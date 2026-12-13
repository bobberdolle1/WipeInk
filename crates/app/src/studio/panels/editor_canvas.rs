use std::sync::Arc;

use eframe::egui::{
    self, Color32, CursorIcon, Painter, PointerButton, Pos2, Rect, Response, Sense, Stroke, Ui,
    Vec2, pos2, vec2,
};
use wipeink_core::{
    art, body,
    project::{self, Source},
};

use super::{Inspector, Studio, tr};
use crate::widgets::{self, ACCENT, BASE, LINE, MUTED};

const HANDLE: f32 = 9.0;

#[derive(Clone, Copy)]
struct Gizmo {
    center: Pos2,
    origin: Pos2,
    extent: Vec2,
    corners: [Pos2; 4],
}

impl Gizmo {
    fn new(frame: body::LayerFrame, placement: &body::Placement, canvas: Rect) -> Self {
        let pixels = canvas.width() / body::WIDTH as f32;
        let origin = canvas.min + Vec2::from(frame.origin) * pixels;
        let extent = Vec2::from(frame.extent) * pixels;
        let center = origin + extent * Vec2::from(placement.offset);
        let half = Vec2::from(frame.size) * (pixels * 0.5);
        let (s, c) = placement.rotation.rem_euclid(360.0).to_radians().sin_cos();
        let x = vec2(c, s) * half.x;
        let y = vec2(-s, c) * half.y;
        Self {
            center,
            origin,
            extent,
            corners: [
                center - x - y,
                center + x - y,
                center + x + y,
                center - x + y,
            ],
        }
    }

    fn handle(self, point: Pos2) -> bool {
        self.corners
            .iter()
            .any(|corner| point.distance(*corner) <= HANDLE)
    }

    fn contains(self, point: Pos2) -> bool {
        let delta = point - self.corners[0];
        [self.corners[1], self.corners[3]]
            .into_iter()
            .all(|corner| {
                let edge = corner - self.corners[0];
                (0.0..=edge.length_sq()).contains(&delta.dot(edge))
            })
    }

    fn paint_image(self, painter: &Painter, texture: &egui::TextureHandle, mirror: bool) {
        let mut mesh = egui::Mesh::with_texture(texture.id());
        let (left, right) = if mirror { (1.0, 0.0) } else { (0.0, 1.0) };
        let uv = [
            pos2(left, 0.0),
            pos2(right, 0.0),
            pos2(right, 1.0),
            pos2(left, 1.0),
        ];
        mesh.vertices
            .extend(
                self.corners
                    .into_iter()
                    .zip(uv)
                    .map(|(pos, uv)| egui::epaint::Vertex {
                        pos,
                        uv,
                        color: Color32::WHITE,
                    }),
            );
        mesh.indices.extend([0, 1, 2, 0, 2, 3]);
        painter.add(mesh);
    }

    fn draw(self, painter: &Painter) {
        for (index, corner) in self.corners.iter().enumerate() {
            painter.line_segment(
                [*corner, self.corners[(index + 1) % 4]],
                Stroke::new(1.35, ACCENT),
            );
        }
        for corner in self.corners {
            painter.rect_filled(Rect::from_center_size(corner, Vec2::splat(10.0)), 2, BASE);
            painter.rect_filled(Rect::from_center_size(corner, Vec2::splat(7.5)), 1, ACCENT);
        }
        painter.circle_stroke(self.center, 3.0, Stroke::new(1.3, ACCENT));
    }
}

#[derive(Clone, Copy)]
pub(super) struct TransformDrag {
    start: Pos2,
    offset: [f32; 2],
    scale: f32,
    extent: Vec2,
    resize_center: Option<Pos2>,
}

impl TransformDrag {
    fn update(self, pointer: Pos2, snap: bool, placement: &mut body::Placement) {
        if let Some(center) = self.resize_center {
            let ratio = pointer.distance(center) / self.start.distance(center).max(1.0);
            placement.scale = (self.scale * ratio).clamp(0.1, 3.0);
        } else {
            let delta = pointer - self.start;
            for i in 0..2 {
                let offset = self.offset[i] + delta[i] / self.extent[i];
                let threshold = 6.0_f32.min(self.extent[i] * 0.12);
                placement.offset[i] = if snap && (offset * self.extent[i]).abs() <= threshold {
                    0.0
                } else {
                    offset.clamp(-1.0, 1.0)
                };
            }
        }
    }
}

fn fit_rect(frame: Rect, size: Vec2) -> Rect {
    let scale = (frame.width() / size.x).min(frame.height() / size.y);
    Rect::from_center_size(frame.center(), size * scale)
}

fn checkerboard(painter: &Painter, rect: Rect) {
    let clipped = rect.intersect(painter.clip_rect());
    if !clipped.is_positive() {
        return;
    }
    let tile = 16.0;
    painter.rect_filled(clipped, 0, Color32::from_rgb(63, 63, 71));
    let start = ((clipped.min - rect.min) / tile).floor();
    let end = ((clipped.max - rect.min) / tile).ceil();
    for y in start.y as usize..end.y as usize {
        let first = start.x as usize;
        for x in (first + (first + y) % 2..end.x as usize).step_by(2) {
            let min = rect.min + vec2(x as f32, y as f32) * tile;
            let square = Rect::from_min_size(min, Vec2::splat(tile));
            painter.rect_filled(square.intersect(clipped), 0, Color32::from_rgb(80, 80, 88));
        }
    }
}

fn guides(painter: &Painter, canvas: Rect, origin: Pos2, center: Pos2, moving: bool) {
    let rect = canvas.intersect(painter.clip_rect());
    let style = |aligned: bool| {
        if moving && aligned {
            Stroke::new(1.5, ACCENT)
        } else {
            Stroke::new(1.0, Color32::from_white_alpha(92))
        }
    };
    if rect.is_positive() {
        painter.vline(origin.x, rect.y_range(), style(origin.x == center.x));
        painter.hline(rect.x_range(), origin.y, style(origin.y == center.y));
    }
}

fn region_at(view: body::View, rect: Rect, pos: Pos2) -> Option<body::Region> {
    let uv = (pos - rect.min) / rect.size();
    body::region_at(
        view,
        (uv.x * body::WIDTH as f32) as u32,
        (uv.y * body::HEIGHT as f32) as u32,
    )
}

impl Studio {
    fn pick_region(&mut self, rect: Rect, point: Pos2) {
        let selected = self.project.selected;
        if let Some(region) = region_at(self.project.view, rect, point)
            && region != self.project.layers[selected].placement.region
        {
            self.checkpoint();
            self.project.layers[selected].placement.region = region;
            self.changed();
        }
    }

    pub(super) fn editor_canvas(&mut self, ui: &mut Ui, height: f32) {
        let lang = self.prefs.lang;
        let layer = &self.project.layers[self.project.selected];
        let current = self
            .textures
            .original_asset
            .as_ref()
            .is_some_and(|image| Arc::ptr_eq(image, &self.project.assets[layer.asset].image));
        let visible = layer.visible && layer.opacity > 0.0;
        let locked = layer.locked;
        let size = vec2(ui.available_width(), height);
        if self.editor.compare && visible && current {
            let gap = ui.spacing().item_spacing.x;
            let side_by_side = size.x > 390.0;
            let pane = if side_by_side {
                vec2((size.x - gap) * 0.5, size.y - 28.0)
            } else {
                vec2(size.x, size.y * 0.5 - 32.0)
            };
            let layout = if side_by_side {
                egui::Layout::left_to_right(egui::Align::Min)
            } else {
                egui::Layout::top_down(egui::Align::Min)
            };
            ui.allocate_ui_with_layout(size, layout, |ui| {
                for (title, texture) in [
                    (tr(lang, "ДО", "BEFORE"), self.textures.original.as_ref()),
                    (tr(lang, "ПОСЛЕ", "AFTER"), self.textures.processed.as_ref()),
                ] {
                    ui.vertical(|ui| {
                        ui.set_width(pane.x);
                        widgets::eyebrow(ui, title);
                        widgets::preview(
                            ui,
                            texture,
                            pane,
                            tr(lang, "Обработка…", "Rendering…"),
                            Sense::hover(),
                        );
                    });
                }
            });
            return;
        }
        let (frame, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let painter = ui.painter_at(frame);
        painter.rect_filled(frame, 8, BASE);
        painter.rect_stroke(frame, 8, Stroke::new(1.0, LINE), egui::StrokeKind::Inside);
        let single =
            self.project.source == Source::Selected || self.mask_enabled || self.editor.compare;
        // Move the textured quad directly while the paint worker catches up.
        // A multi-layer composite keeps its full stack and a live wireframe.
        let direct = !single
            && self.project.source == Source::Flat
            && visible
            && current
            && self.rendering
            && matches!(layer.placement.mode, body::Mode::Fit | body::Mode::Fill)
            && (self.project.layers.len() == 1 || self.textures.layout.is_none());
        let texture = if single || direct {
            self.textures
                .processed
                .as_ref()
                .filter(|_| visible && current)
        } else {
            self.textures.layout.as_ref()
        };
        let Some(texture) = texture else {
            if self.editor.drag.is_some() && !locked {
                self.transform_drag(ui, &response);
            }
            let label = if !visible && single {
                tr(
                    lang,
                    "Слой скрыт или прозрачен",
                    "Layer is hidden or transparent",
                )
            } else {
                tr(lang, "Обработка…", "Rendering…")
            };
            painter.text(
                frame.center(),
                egui::Align2::CENTER_CENTER,
                label,
                egui::FontId::proportional(14.0),
                MUTED,
            );
            return;
        };
        let natural = if direct {
            vec2(body::WIDTH as f32, body::HEIGHT as f32)
        } else {
            texture.resolution_vec2()
        };
        let fitted = fit_rect(frame.shrink(16.0), natural);
        let image_size = fitted.size() * self.editor.zoom;
        if response.dragged_by(PointerButton::Middle) {
            self.editor.pan += response.drag_delta();
        }
        let max_pan = ((image_size - fitted.size()) * 0.5).max(Vec2::ZERO);
        self.editor.pan = self.editor.pan.clamp(-max_pan, max_pan);
        let rect = Rect::from_center_size(fitted.center() + self.editor.pan, image_size);
        if self.project.source != Source::Mannequin || single {
            checkerboard(&painter, rect);
        }
        if !direct {
            painter.image(
                texture.id(),
                rect,
                Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        if !visible || !current {
            return;
        }
        if self.mask_enabled {
            if !locked {
                self.mask_input(ui, response, rect);
            }
            return;
        }
        if !locked
            && self.project.source == Source::Mannequin
            && response.clicked()
            && !self.rendering
            && let Some(point) = response
                .interact_pointer_pos()
                .filter(|p| rect.contains(*p))
        {
            self.pick_region(rect, point);
            return;
        }
        let placement = &layer.placement;
        let gizmo = if single {
            let extent = fit_rect(
                frame.shrink(16.0),
                vec2(body::WIDTH as f32, body::HEIGHT as f32),
            )
            .size()
                * self.editor.zoom;
            Gizmo {
                center: rect.center(),
                origin: rect.center(),
                extent,
                corners: [
                    rect.left_top(),
                    rect.right_top(),
                    rect.right_bottom(),
                    rect.left_bottom(),
                ],
            }
        } else {
            let view = (self.project.source == Source::Mannequin).then_some(self.project.view);
            let Some(processed) = &self.textures.processed else {
                return;
            };
            let Some(frame) =
                body::layer_frame(view, placement, processed.resolution_vec2().into())
            else {
                return;
            };
            Gizmo::new(frame, placement, rect)
        };
        if direct {
            gizmo.paint_image(&painter.with_clip_rect(rect), texture, placement.mirror);
        }
        if locked {
            return;
        }
        if self.editor.guides {
            guides(
                &painter,
                rect,
                gizmo.origin,
                gizmo.center,
                self.editor.drag.is_some(),
            );
        }
        gizmo.draw(&painter);
        self.transform_input(ui, response, gizmo);
    }

    fn transform_input(&mut self, ui: &Ui, response: Response, gizmo: Gizmo) {
        let selected = self.project.selected;
        let placement = &self.project.layers[selected].placement;
        if let Some(point) = response.hover_pos() {
            if gizmo.handle(point) {
                ui.ctx().set_cursor_icon(CursorIcon::ResizeNwSe);
            } else if gizmo.contains(point) {
                ui.ctx().set_cursor_icon(CursorIcon::Grab);
            }
        }
        if response.drag_started_by(PointerButton::Primary)
            && let Some(start) = ui.input(|input| input.pointer.press_origin())
            && (gizmo.handle(start) || gizmo.contains(start))
        {
            self.editor.drag = Some(TransformDrag {
                start,
                offset: placement.offset,
                scale: placement.scale,
                extent: gizmo.extent,
                resize_center: gizmo.handle(start).then_some(gizmo.center),
            });
        }
        self.transform_drag(ui, &response);
    }

    fn transform_drag(&mut self, ui: &Ui, response: &Response) {
        let selected = self.project.selected;
        let placement = &self.project.layers[selected].placement;
        if let Some(drag) = self.editor.drag
            && (response.dragged_by(PointerButton::Primary)
                || response.drag_stopped_by(PointerButton::Primary))
            && let Some(point) = ui.input(|i| i.pointer.interact_pos())
        {
            ui.ctx().set_cursor_icon(if drag.resize_center.is_some() {
                CursorIcon::ResizeNwSe
            } else {
                CursorIcon::Grabbing
            });
            let snap = self.editor.snap && !ui.input(|i| i.modifiers.alt);
            let mut next = placement.clone();
            drag.update(point, snap, &mut next);
            if next != *placement {
                self.begin_edit(true);
                if self.project.source == Source::Selected {
                    self.project.source = Source::Flat;
                    if next.mode == body::Mode::Solid {
                        next.mode = body::Mode::Fit;
                    }
                    self.editor.inspector = Inspector::Layout;
                }
                self.project.layers[selected].placement = next;
                self.sync_mirrored_partner(selected);
                self.changed();
            }
        }
    }

    fn mask_input(&mut self, ui: &Ui, response: Response, rect: Rect) {
        if let Some(pos) = response.hover_pos().filter(|p| rect.contains(*p)) {
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
            ui.painter_at(rect).circle_stroke(
                pos,
                self.mask_size * rect.width().min(rect.height()),
                Stroke::new(1.5, ACCENT),
            );
        }
        if !(response.dragged_by(PointerButton::Primary)
            || response.clicked()
            || response.drag_stopped_by(PointerButton::Primary))
        {
            return;
        }
        let Some(pos) = ui
            .input(|i| i.pointer.interact_pos())
            .filter(|p| rect.contains(*p))
        else {
            self.last_mask = None;
            return;
        };
        let point = (pos - rect.min) / rect.size();
        let start = self.last_mask.map(Vec2::from).unwrap_or(point);
        let distance = ((point - start) * rect.size()).length() / rect.width().min(rect.height());
        if self.last_mask.is_some() && distance < self.mask_size * 0.2 {
            return;
        }
        let selected = self.project.selected;
        let count = self.project.layers[selected].settings.mask.len();
        let total: usize = self
            .project
            .layers
            .iter()
            .map(|layer| layer.settings.mask.len())
            .sum();
        let capacity = (project::MAX_MASK_STROKES - total + count).min(art::MAX_MASK_STROKES);
        if capacity == 0 {
            self.fail(tr(
                self.prefs.lang,
                "Лимит масок. Очистите маску другого слоя.",
                "Mask limit reached. Clear another layer's mask.",
            ));
            return;
        }
        let steps =
            ((distance / (self.mask_size * 0.55)).ceil() as usize).clamp(1, capacity.min(64));
        self.begin_edit(true);
        let mask = &mut self.project.layers[selected].settings.mask;
        mask.drain(..(count + steps).saturating_sub(capacity));
        for i in 1..=steps {
            let t = i as f32 / steps as f32;
            let sample = start * (1.0 - t) + point * t;
            mask.push(art::MaskStroke {
                x: sample.x,
                y: sample.y,
                radius: self.mask_size,
                erase: self.mask_erase,
            });
        }
        self.last_mask = Some(point.into());
        self.changed();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapping_uses_screen_distance_and_does_not_accumulate_drift() {
        let drag = TransformDrag {
            start: pos2(100.0, 100.0),
            offset: [0.25, -0.25],
            scale: 1.0,
            extent: vec2(200.0, 400.0),
            resize_center: None,
        };
        let mut placement = body::Placement::default();
        drag.update(pos2(54.0, 208.0), true, &mut placement);
        assert_eq!(placement.offset[0], 0.0);
        assert!((placement.offset[1] - 0.02).abs() < 1e-5);
        drag.update(pos2(54.0, 208.0), false, &mut placement);
        assert!((placement.offset[0] - 0.02).abs() < 1e-5);
    }
}
