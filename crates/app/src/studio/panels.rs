mod utility;

use eframe::egui::{self, RichText, Ui};
use wipeink_core::{art, body, project};

use super::{Page, Studio};
use crate::widgets::{self, ACCENT, MUTED};

impl Studio {
    fn layer_picker(&mut self, ui: &mut Ui) {
        let count = self.project.layers.len();
        if count == 0 {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            let mut selected = self.selected;
            egui::ComboBox::from_id_salt("project-layer")
                .selected_text(format!(
                    "{:02}  {}",
                    selected + 1,
                    self.project.assets[self.project.layers[selected].asset].name
                ))
                .show_ui(ui, |ui| {
                    for (index, layer) in self.project.layers.iter().enumerate().rev() {
                        ui.selectable_value(
                            &mut selected,
                            index,
                            format!(
                                "{:02}  {} · {}",
                                index + 1,
                                self.project.assets[layer.asset].name,
                                layer.placement.region.label()
                            ),
                        );
                    }
                });
            self.select_layer(selected);
            if ui
                .button("Duplicate")
                .on_hover_text("Add another instance of this artwork")
                .clicked()
            {
                self.duplicate_layer();
            }
            for (shift, title) in [(-1isize, "Move down"), (1, "Move up")] {
                let other = self
                    .selected
                    .checked_add_signed(shift)
                    .filter(|index| *index < count);
                if ui
                    .add_enabled(other.is_some(), egui::Button::new(title))
                    .clicked()
                    && let Some(other) = other
                {
                    self.checkpoint();
                    self.project.layers.swap(self.selected, other);
                    self.selected = other;
                    self.changed();
                }
            }
            if ui
                .button("Remove layer")
                .on_hover_text("Undo restores a removed layer")
                .clicked()
            {
                self.remove_layer();
            }
            ui.label(
                RichText::new(format!(
                    "{count} layer{}",
                    if count == 1 { "" } else { "s" }
                ))
                .color(MUTED),
            );
        });
    }

    pub(super) fn designer(&mut self, ui: &mut Ui) {
        widgets::heading(
            ui,
            "01 / EDIT",
            "Tattoo Designer",
            "Shape the source artwork. Every edit is reversible, and the original stays intact.",
        );
        if self.project.layers.is_empty() {
            widgets::card(ui, |ui| {
                ui.heading("Bring your own artwork");
                ui.label("Drag a PNG, JPEG, WebP, BMP, or SVG here, import from disk, or paste a clipboard image.");
                if widgets::action(ui, "Import artwork").clicked() {
                    self.choose_art(&ui.ctx().clone());
                }
                if ui.button("Browse original examples").clicked() {
                    self.page = Page::Library;
                }
            });
            return;
        }
        self.layer_picker(ui);
        if self.project.layers.is_empty() {
            return;
        }
        ui.horizontal(|ui| {
            if widgets::action(ui, "Place on body").clicked() {
                self.page = Page::Body;
            }
            if ui.button("Plan flat artwork").clicked() {
                self.body_target = false;
                self.request_render();
                self.page = Page::Planner;
            }
        });
        let mut settings = self.project.layers[self.selected].settings.clone();
        let width = ((ui.available_width() - 13.0) / 2.0).max(160.0);
        let height = (ui.clip_rect().bottom() - ui.cursor().top() - 310.0)
            .clamp(170.0, (width * 0.79).clamp(200.0, 365.0));
        let mut mask_point = None;
        let mut began = false;
        let mut ended = false;
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                widgets::eyebrow(ui, "01   ORIGINAL");
                widgets::preview(
                    ui,
                    self.textures.original.as_ref(),
                    egui::vec2(width, height),
                    "Preparing source…",
                    egui::Sense::hover(),
                );
            });
            ui.vertical(|ui| {
                widgets::eyebrow(ui, "02   PROCESSED");
                let sense = if self.mask_enabled {
                    egui::Sense::click_and_drag()
                } else {
                    egui::Sense::hover()
                };
                let (response, rect) = widgets::preview(
                    ui,
                    self.textures.processed.as_ref(),
                    egui::vec2(width, height),
                    "Preparing preview…",
                    sense,
                );
                if self.mask_enabled && self.textures.processed.is_some() {
                    began = response.drag_started() || response.clicked();
                    ended = response.drag_stopped() || response.clicked();
                    if (response.dragged() || response.clicked())
                        && let Some(pos) = response
                            .interact_pointer_pos()
                            .filter(|pos| rect.contains(*pos))
                    {
                        mask_point = Some([
                            (pos.x - rect.min.x) / rect.width(),
                            (pos.y - rect.min.y) / rect.height(),
                        ]);
                    }
                    if let Some(pos) = response.hover_pos().filter(|pos| rect.contains(*pos)) {
                        ui.painter().circle_stroke(
                            pos,
                            self.mask_size * rect.width().min(rect.height()),
                            egui::Stroke::new(1.0, ACCENT),
                        );
                    }
                }
            });
        });
        let mut modified_by_mask = false;
        if began {
            self.last_mask = None;
        }
        if let Some(point) = mask_point {
            let mask_total: usize = self
                .project
                .layers
                .iter()
                .map(|layer| layer.settings.mask.len())
                .sum();
            let capacity = (32_768usize.saturating_sub(mask_total) + settings.mask.len())
                .min(art::MAX_MASK_STROKES);
            let last = self.last_mask.unwrap_or(point);
            let dx: f32 = point[0] - last[0];
            let dy: f32 = point[1] - last[1];
            let steps = ((dx.hypot(dy) / (self.mask_size * 0.55)).ceil() as usize).clamp(1, 64);
            if capacity > 0 && (self.last_mask.is_none() || dx.hypot(dy) >= self.mask_size * 0.2) {
                for i in 1..=steps {
                    if settings.mask.len() == capacity {
                        settings.mask.remove(0);
                    }
                    let t = i as f32 / steps as f32;
                    settings.mask.push(art::MaskStroke {
                        x: last[0] + dx * t,
                        y: last[1] + dy * t,
                        radius: self.mask_size,
                        erase: self.mask_erase,
                    });
                }
                self.last_mask = Some(point);
                modified_by_mask = true;
            }
        }
        if ended {
            self.last_mask = None;
        }
        let mut dragged = false;
        let mut drag_ended = ended;
        widgets::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                egui::ComboBox::from_id_salt("style").selected_text(settings.style.label()).show_ui(ui, |ui| {
                    for style in art::Style::ALL { ui.selectable_value(&mut settings.style, style, style.label()); }
                });
                egui::ComboBox::from_id_salt("filter").selected_text(settings.filter.label()).show_ui(ui, |ui| {
                    for filter in art::Filter::ALL { ui.selectable_value(&mut settings.filter, filter, filter.label()); }
                });
                if ui.button("Rotate 90°").clicked() { settings.rotation = (settings.rotation + 1) % 4; }
                ui.checkbox(&mut settings.mirror, "Mirror");
                ui.checkbox(&mut settings.invert, "Invert");
                ui.checkbox(&mut settings.remove_background, "Remove edge background").on_hover_text("Removes contiguous colors near the source edges; inspect hairline details.");
            });
            ui.columns(2, |cols| {
                for (column, responses) in [
                    (
                        0,
                        [
                            ("Brightness", &mut settings.brightness, -1.0..=1.0),
                            ("Contrast", &mut settings.contrast, -1.0..=1.0),
                            ("Saturation", &mut settings.saturation, -1.0..=1.0),
                            ("Gamma", &mut settings.gamma, 0.1..=4.0),
                        ],
                    ),
                    (
                        1,
                        [
                            ("Sharpness", &mut settings.sharpness, 0.0..=1.0),
                            ("Threshold", &mut settings.threshold, 0.0..=1.0),
                            ("Size", &mut settings.resize, 0.05..=1.0),
                            ("Crop top", &mut settings.crop[1], 0.0..=1.0),
                        ],
                    ),
                ] {
                    for (label, value, range) in responses {
                        let response =
                            cols[column].add(egui::Slider::new(value, range).text(label));
                        dragged |= response.dragged();
                        drag_ended |= response.drag_stopped();
                    }
                }
            });
            ui.collapsing("Crop and alpha mask", |ui| {
                let left_limit = (settings.crop[2] - 0.01).max(0.0);
                let top_limit = (settings.crop[3] - 0.01).max(0.0);
                let right_limit = (settings.crop[0] + 0.01).min(1.0);
                let bottom_limit = (settings.crop[1] + 0.01).min(1.0);
                for (index, label, range) in [
                    (0, "Left", 0.0..=left_limit),
                    (1, "Top", 0.0..=top_limit),
                    (2, "Right", right_limit..=1.0),
                    (3, "Bottom", bottom_limit..=1.0),
                ] {
                    let response =
                        ui.add(egui::Slider::new(&mut settings.crop[index], range).text(label));
                    dragged |= response.dragged();
                    drag_ended |= response.drag_stopped();
                }
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut self.mask_enabled, "Edit mask on the processed preview");
                    if self.mask_enabled {
                        ui.selectable_value(&mut self.mask_erase, true, "Erase alpha");
                        ui.selectable_value(&mut self.mask_erase, false, "Restore alpha");
                        ui.add(egui::Slider::new(&mut self.mask_size, 0.006..=0.25).text("Radius"));
                    }
                    if ui.button("Clear mask").clicked() {
                        settings.mask.clear();
                    }
                });
            });
            if ui.button("Reset artwork edits").clicked() {
                settings = art::Adjustments::default();
            }
        });
        if self.project.layers[self.selected].settings != settings {
            if dragged || (modified_by_mask && !ended) {
                if self.drag_checkpoint.is_none() {
                    self.drag_checkpoint = Some(self.project.clone());
                }
            } else if self.drag_checkpoint.is_none() {
                self.checkpoint();
            }
            self.project.layers[self.selected].settings = settings;
            self.changed();
        }
        if drag_ended && let Some(snapshot) = self.drag_checkpoint.take() {
            self.push_undo(snapshot);
        }
    }

    pub(super) fn body(&mut self, ui: &mut Ui) {
        widgets::heading(
            ui,
            "02 / PLACE",
            "Body Studio",
            "Compose on an original mannequin. Region charts are local previews, not a verified game skin or seamless UV map.",
        );
        let mut view = self.project.view;
        ui.horizontal_wrapped(|ui| {
            for item in body::View::ALL {
                ui.selectable_value(&mut view, item, item.label());
            }
            if !self.project.layers.is_empty() && widgets::action(ui, "Plan this view").clicked() {
                self.body_target = true;
                self.request_render();
                self.page = Page::Planner;
            }
        });
        if view != self.project.view {
            self.checkpoint();
            self.project.view = view;
            self.changed();
        }
        self.layer_picker(ui);
        let view_width = (ui.available_width() * 0.56).clamp(260.0, 530.0);
        let view_height = (ui.clip_rect().bottom() - ui.cursor().top() - 14.0).clamp(210.0, 540.0);
        let mut placement = self
            .project
            .layers
            .get(self.selected)
            .map(|layer| layer.placement.clone());
        let mut selected_region = None;
        let mut recipe = None;
        let mut dragging = false;
        let mut drag_ended = false;
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                let (response, rect) = widgets::preview(ui, self.textures.body.as_ref(), egui::vec2(view_width, view_height), "Preparing mannequin…", egui::Sense::click());
                if !self.rendering && let Some(pos) = response.hover_pos().filter(|pos| rect.contains(*pos)) {
                    let x = (((pos.x - rect.min.x) / rect.width()) * body::WIDTH as f32) as u32;
                    let y = (((pos.y - rect.min.y) / rect.height()) * body::HEIGHT as f32) as u32;
                    if let Some(region) = body::region_at(view, x, y) {
                        ui.label(RichText::new(region.label()).color(ACCENT));
                        if response.clicked() { selected_region = Some(region); }
                    }
                }
            });
            ui.vertical(|ui| {
                if let Some(placement) = &mut placement {
                    ui.heading("Placement");
                    if !placement.region.visible_in(view) {
                        ui.label(RichText::new("This layer's region is occluded in this view.").color(ACCENT));
                    }
                    egui::ComboBox::from_id_salt("region").selected_text(placement.region.label()).show_ui(ui, |ui| {
                        for region in body::Region::ALL.into_iter().filter(|region| region.visible_in(view)) {
                            ui.selectable_value(&mut placement.region, region, region.label());
                        }
                    });
                    egui::ComboBox::from_id_salt("placement-mode").selected_text(placement.mode.label()).show_ui(ui, |ui| {
                        for mode in body::Mode::ALL { ui.selectable_value(&mut placement.mode, mode, mode.label()); }
                    });
                    let [x, y] = &mut placement.offset;
                    for (value, range, label) in [(&mut placement.scale, 0.1..=3.0, "Scale"), (&mut placement.rotation, -180.0..=180.0, "Rotation °"), (x, -1.0..=1.0, "Offset X"), (y, -1.0..=1.0, "Offset Y")] {
                        let response = ui.add(egui::Slider::new(value, range).text(label));
                        dragging |= response.dragged();
                        drag_ended |= response.drag_stopped();
                    }
                    ui.checkbox(&mut placement.mirror, "Mirror artwork");
                    ui.separator();
                    ui.menu_button("Composition templates", |ui| {
                        for item in Recipe::ALL {
                            if ui.button(item.label()).clicked() { recipe = Some(item); ui.close(); }
                        }
                    });
                    ui.label(RichText::new("Templates append editable regional layers. For seams, inspect adjacent views and align manually.").color(MUTED).size(12.0));
                } else {
                    ui.label("Import artwork to place layers on the mannequin.");
                    if widgets::action(ui, "Import artwork").clicked() { self.choose_art(&ui.ctx().clone()); }
                }
            });
        });
        if let Some(mut placement) = placement {
            if let Some(region) = selected_region {
                placement.region = region;
            }
            if self.project.layers[self.selected].placement != placement {
                if dragging {
                    if self.drag_checkpoint.is_none() {
                        self.drag_checkpoint = Some(self.project.clone());
                    }
                } else if self.drag_checkpoint.is_none() {
                    self.checkpoint();
                }
                self.project.layers[self.selected].placement = placement;
                self.changed();
            }
        }
        if drag_ended && let Some(snapshot) = self.drag_checkpoint.take() {
            self.push_undo(snapshot);
        }
        if let Some(recipe) = recipe {
            self.recipe(recipe);
        }
    }

    fn recipe(&mut self, recipe: Recipe) {
        use body::{Mode, Region::*};
        let Some(mut layer) = self.project.layers.get(self.selected).cloned() else {
            return;
        };
        let regions: &[body::Region] = match recipe {
            Recipe::Single => &[layer.placement.region],
            Recipe::Sleeve => &[LeftShoulder, LeftUpperArm, LeftForearm],
            Recipe::Backpiece => &[UpperBack, LowerBack],
            Recipe::Chestpiece => &[Chest, Abdomen],
            Recipe::Symmetry => &[
                LeftShoulder,
                RightShoulder,
                LeftUpperArm,
                RightUpperArm,
                LeftForearm,
                RightForearm,
            ],
            Recipe::FullBody => &[
                Neck,
                Chest,
                Abdomen,
                UpperBack,
                LowerBack,
                LeftFlank,
                RightFlank,
                Hips,
                LeftShoulder,
                RightShoulder,
                LeftUpperArm,
                RightUpperArm,
                LeftForearm,
                RightForearm,
                LeftThigh,
                RightThigh,
                LeftCalf,
                RightCalf,
            ],
            Recipe::Blackout
            | Recipe::Solid
            | Recipe::Gradient
            | Recipe::Pattern
            | Recipe::Camouflage => &[layer.placement.region],
        };
        let generated_fill = matches!(recipe, Recipe::Blackout | Recipe::Solid | Recipe::Gradient);
        if self.project.layers.len() + regions.len() > project::MAX_LAYERS
            || (generated_fill && !self.can_add_pixels(2))
            || (!generated_fill
                && self
                    .project
                    .layers
                    .iter()
                    .map(|item| item.settings.mask.len())
                    .sum::<usize>()
                    + layer.settings.mask.len() * regions.len()
                    > project::MAX_MASK_STROKES)
        {
            self.fail("Composition would exceed the project layer or mask budget.");
            return;
        }
        self.checkpoint();
        if generated_fill {
            let first = if recipe == Recipe::Blackout {
                [20, 17, 16]
            } else {
                self.project.palette.colors[0]
            };
            let last = *self.project.palette.colors.last().unwrap();
            let mut image = image::RgbaImage::new(2, 1);
            image.put_pixel(0, 0, image::Rgba([first[0], first[1], first[2], 255]));
            image.put_pixel(1, 0, image::Rgba([last[0], last[1], last[2], 255]));
            layer.asset = self.project.assets.len();
            self.project.assets.push(project::Asset {
                name: recipe.label().into(),
                image: std::sync::Arc::new(image),
            });
            layer.settings = art::Adjustments {
                style: art::Style::FullColor,
                ..Default::default()
            };
        }
        let original_mode = layer.placement.mode;
        layer.placement.mode = match recipe {
            Recipe::Blackout | Recipe::Solid => Mode::Solid,
            Recipe::Gradient => Mode::Gradient,
            Recipe::Pattern | Recipe::Camouflage => Mode::Tile,
            Recipe::FullBody => Mode::Fill,
            _ => original_mode,
        };
        if recipe == Recipe::Camouflage {
            layer.settings.filter = art::Filter::Posterize;
        }
        self.selected = self.project.layers.len();
        for (index, &region) in regions.iter().enumerate() {
            layer.placement.region = region;
            layer.placement.offset = [0.0, 0.0];
            layer.placement.mirror = recipe == Recipe::Symmetry && index % 2 == 1;
            self.project.layers.push(layer.clone());
        }
        if recipe == Recipe::Backpiece {
            self.project.view = body::View::Rear;
        }
        if recipe == Recipe::Chestpiece {
            self.project.view = body::View::Front;
        }
        self.changed();
        self.tell(format!(
            "{} added · Review all visible regions before planning.",
            recipe.label()
        ));
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Recipe {
    Single,
    Sleeve,
    Backpiece,
    Chestpiece,
    FullBody,
    Symmetry,
    Blackout,
    Solid,
    Gradient,
    Pattern,
    Camouflage,
}

impl Recipe {
    const ALL: [Self; 11] = [
        Self::Single,
        Self::Sleeve,
        Self::Backpiece,
        Self::Chestpiece,
        Self::FullBody,
        Self::Symmetry,
        Self::Blackout,
        Self::Solid,
        Self::Gradient,
        Self::Pattern,
        Self::Camouflage,
    ];
    fn label(self) -> &'static str {
        match self {
            Self::Single => "Single tattoo",
            Self::Sleeve => "Left sleeve",
            Self::Backpiece => "Backpiece",
            Self::Chestpiece => "Chestpiece",
            Self::FullBody => "Full body",
            Self::Symmetry => "Symmetric arms",
            Self::Blackout => "Blackout",
            Self::Solid => "Solid fill",
            Self::Gradient => "Gradient fill",
            Self::Pattern => "Pattern fill",
            Self::Camouflage => "Camouflage tile",
        }
    }
}
