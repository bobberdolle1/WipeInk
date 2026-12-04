use std::{
    fs,
    io::{Read, Write},
    path::Path,
};

use eframe::egui::{self, RichText, Ui};
use wipeink_core::{art, project};

use super::super::{EXAMPLES, Page, Replace, Studio, extension};
use crate::widgets::{self, ACCENT, MUTED, SUCCESS};

impl Studio {
    pub(in super::super) fn home(&mut self, ui: &mut Ui) {
        widgets::eyebrow(ui, "WIPEINK / PRIVATE WORKSPACE");
        ui.label(
            RichText::new("Your body.\nYour canvas.")
                .size(51.0)
                .strong(),
        );
        ui.label(
            RichText::new(
                "Design locally. Place on the mannequin. Rehearse on an independent canvas.",
            )
            .color(MUTED)
            .size(16.0),
        );
        ui.add_space(11.0);
        ui.horizontal_wrapped(|ui| {
            if widgets::action(ui, "Start with artwork").clicked() {
                self.choose_art(&ui.ctx().clone());
            }
            if ui.button("Try a built-in design").clicked() {
                self.page = Page::Library;
            }
            if ui.button("New empty project").clicked() {
                self.ask_replace(Replace::New, &ui.ctx().clone());
            }
        });
        ui.add_space(20.0);
        if !self.local.prefs.seen_intro {
            widgets::card(ui, |ui| {
                widgets::eyebrow(ui, "FIRST LAUNCH");
                ui.heading("Set up your studio");
                ui.label("1. Import an image or choose a built-in design.\n2. Adjust the artwork, then place it on one or more body regions.\n3. Preview strokes, rehearse locally, then save an editable project.");
                ui.checkbox(
                    &mut self.local.prefs.autosave,
                    "Keep a private local recovery draft",
                );
                if ui.button("Finish setup").clicked() {
                    self.local.prefs.seen_intro = true;
                    self.prefs_write();
                }
            });
            ui.add_space(10.0);
        }
        ui.columns(2, |cols| {
            widgets::card(&mut cols[0], |ui| {
                widgets::eyebrow(ui, "RECENT PROJECTS");
                if self.local.prefs.recent.is_empty() { ui.label("Saved projects will appear here."); }
                let mut open = None;
                for path in &self.local.prefs.recent {
                    if ui.button(display_file(path)).clicked() { open = Some(path.clone()); }
                }
                if let Some(path) = open { self.ask_replace(Replace::Open(path), &ui.ctx().clone()); }
            });
            widgets::card(&mut cols[1], |ui| {
                widgets::eyebrow(ui, "WIPE RECOVERY");
                ui.label("Reopen your own saved design and recalibrate manually. WipeInk does not recover anything from a server or game.");
                if let Some(path) = self.local.recovery().filter(|path| path.is_file()) {
                    if widgets::action(ui, "Recover local draft").clicked() { self.ask_replace(Replace::Recover(path), &ui.ctx().clone()); }
                } else {
                    ui.label(RichText::new("No interrupted draft found.").color(MUTED));
                }
                if ui.button("Open a previous design").clicked() { self.choose_open(&ui.ctx().clone()); }
            });
        });
    }

    pub(in super::super) fn library(&mut self, ui: &mut Ui) {
        widgets::heading(
            ui,
            "05 / COLLECT",
            "Preset Library",
            "Start from original artwork or share an editable composition with a Tattoo Pack.",
        );
        let mut selected = None;
        let styles = [
            art::Style::FullColor,
            art::Style::FullColor,
            art::Style::FullColor,
        ];
        for (index, (name, description, bytes)) in EXAMPLES.into_iter().enumerate() {
            widgets::card(ui, |ui| {
                ui.horizontal(|ui| {
                    if let Some(texture) = self.example_texture(ui.ctx(), index, bytes) {
                        widgets::preview(
                            ui,
                            Some(&texture),
                            egui::vec2(65.0, 65.0),
                            "",
                            egui::Sense::hover(),
                        );
                    }
                    ui.vertical(|ui| {
                        ui.heading(name);
                        ui.label(RichText::new(description).color(MUTED));
                        if ui.button("Add artwork").clicked() {
                            selected = Some((name, bytes, styles[index]));
                        }
                    });
                });
            });
        }
        if let Some((name, bytes, style)) = selected {
            match art::decode(bytes) {
                Ok(image) => self.add_art(name.to_owned(), image, style),
                Err(error) => {
                    self.fail(format!("The built-in image could not be decoded: {error}"))
                }
            }
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button("Open tattoo pack").clicked()
                && let Some(path) = self.dialog.clone().set_title("WipeInk — Open Tattoo Pack").add_filter("Tattoo Pack", &["wipeinkpack"]).pick_file()
            { self.ask_replace(Replace::Pack(path), &ui.ctx().clone()); }
            if ui.add_enabled(!self.project.layers.is_empty(), egui::Button::new("Export current project as pack")).clicked()
                && let Some(path) = self.dialog.clone().set_title("WipeInk — Export Tattoo Pack").add_filter("Tattoo Pack", &["wipeinkpack"]).set_file_name("Tattoo.wipeinkpack").save_file()
            {
                match project::pack_save(&extension(path, "wipeinkpack"), &self.project) {
                    Ok(()) => self.tell("Tattoo Pack exported · Share only art that you have permission to redistribute."),
                    Err(error) => self.fail(format!("Tattoo Pack not exported: {error}")),
                }
            }
        });
        ui.label(RichText::new("Packs embed source images and edits. Check for private or third-party artwork before sharing.").color(MUTED));
    }

    fn example_texture(
        &self,
        ctx: &egui::Context,
        index: usize,
        bytes: &[u8],
    ) -> Option<egui::TextureHandle> {
        let key = egui::Id::unique(("built-in-artwork", index));
        if let Some(texture) = ctx.data(|data| data.get_temp(key)) {
            return Some(texture);
        }
        let image = art::decode(bytes).ok()?;
        let thumb = image::imageops::thumbnail(&image, 110, 110);
        let texture = widgets::upload(ctx, EXAMPLES[index].0, &thumb);
        ctx.data_mut(|data| data.insert_temp(key, texture.clone()));
        Some(texture)
    }

    pub(in super::super) fn history(&mut self, ui: &mut Ui) {
        widgets::heading(
            ui,
            "06 / REVIEW",
            "Session History",
            "Local rehearsal statistics. Game outcomes and images are never recorded here.",
        );
        if self.local.prefs.history.is_empty() {
            widgets::card(ui, |ui| {
                ui.heading("No sessions yet");
                ui.label("Run or stop a standalone simulation to record its session summary here.");
                if widgets::action(ui, "Open Paint Planner").clicked() {
                    self.page = Page::Planner;
                }
            });
            return;
        }
        egui::Grid::new("history-grid")
            .num_columns(4)
            .striped(true)
            .spacing([20.0, 12.0])
            .show(ui, |ui| {
                for title in ["Local target", "Outcome", "Strokes", "Elapsed"] {
                    ui.strong(title);
                }
                ui.end_row();
                for entry in &self.local.prefs.history {
                    ui.label(&entry.plan);
                    ui.colored_label(
                        if entry.finished { SUCCESS } else { ACCENT },
                        if entry.finished {
                            "Completed"
                        } else {
                            "Stopped"
                        },
                    );
                    ui.label(entry.strokes.to_string());
                    ui.label(format!("{:.2} s", entry.elapsed_ms as f64 / 1000.0));
                    ui.end_row();
                }
            });
    }

    pub(in super::super) fn settings(&mut self, ui: &mut Ui) {
        widgets::heading(
            ui,
            "07 / CONFIGURE",
            "Settings",
            "Controls for the local workspace, palette, display and simulator.",
        );
        widgets::card(ui, |ui| {
            ui.heading("Privacy and accessibility");
            if ui
                .checkbox(&mut self.local.prefs.autosave, "Keep local recovery drafts")
                .changed()
            {
                self.prefs_write();
            }
            if ui
                .add(
                    egui::Slider::new(&mut self.local.prefs.ui_scale, 0.85..=1.35).text("UI scale"),
                )
                .changed()
            {
                ui.ctx().set_zoom_factor(self.local.prefs.ui_scale);
                self.prefs_write();
            }
            ui.label(
                RichText::new(
                    "No telemetry, AI model downloads, user account, or network access required.",
                )
                .color(MUTED),
            );
        });
        widgets::card(ui, |ui| {
            ui.heading("Native session monitor");
            self.monitor.settings_ui(ui);
            ui.separator();
            ui.heading("Simulator timing");
            ui.add(egui::Slider::new(&mut self.frame_hz, 5..=120).text("Frame rate cap (Hz)"));
            ui.add(
                egui::Slider::new(&mut self.frame_ms, 0..=50).text("Simulated stroke latency (ms)"),
            );
        });
        let mut palette = self.project.palette.clone();
        widgets::card(ui, |ui| {
            ui.heading("Project palette");
            ui.label(RichText::new("Reference swatches, not verified in-game colors. Click a swatch to correct its RGB value.").color(MUTED));
            ui.horizontal_wrapped(|ui| {
                ui.label("Profile name");
                ui.text_edit_singleline(&mut palette.name);
                if ui.button("Reset to reference").clicked() {
                    palette = art::Palette::default();
                }
                if ui.button("Import profile").clicked()
                    && let Some(path) = self
                        .dialog
                        .clone()
                        .set_title("WipeInk — Import palette")
                        .add_filter("Palette profile", &["json"])
                        .pick_file()
                {
                    let mut bytes = Vec::new();
                    match fs::File::open(path)
                        .and_then(|file| file.take(65_537).read_to_end(&mut bytes))
                    {
                        Ok(size) if size <= 65_536 => match art::Palette::from_profile_json(&bytes)
                        {
                            Ok(profile) => palette = profile,
                            Err(error) => self.fail(format!("Palette profile rejected: {error}")),
                        },
                        Ok(_) => self.fail("Palette profile exceeds 64 KiB."),
                        Err(error) => self.fail(format!("Cannot read palette profile: {error}")),
                    }
                }
                if ui.button("Export profile").clicked()
                    && let Some(path) = self
                        .dialog
                        .clone()
                        .set_title("WipeInk — Export palette")
                        .add_filter("Palette profile", &["json"])
                        .set_file_name("Palette.json")
                        .save_file()
                {
                    match palette.to_profile_json() {
                        Ok(bytes) => match atomic_write(&extension(path, "json"), &bytes) {
                            Ok(()) => self.tell("Palette profile exported"),
                            Err(error) => {
                                self.fail(format!("Palette profile not exported: {error}"))
                            }
                        },
                        Err(error) => self.fail(format!("Palette profile not exported: {error}")),
                    }
                }
            });
            let mut remove = None;
            ui.horizontal_wrapped(|ui| {
                let can_remove = palette.colors.len() > 1;
                for (index, color) in palette.colors.iter_mut().enumerate() {
                    ui.push_id(index, |ui| {
                        let response = ui
                            .color_edit_button_srgb(color)
                            .on_hover_text(format!("Swatch {} · right-click to remove", index + 1));
                        response.context_menu(|ui| {
                            if ui
                                .add_enabled(can_remove, egui::Button::new("Remove swatch"))
                                .clicked()
                            {
                                remove = Some(index);
                                ui.close();
                            }
                        });
                    });
                }
                if ui
                    .add_enabled(
                        palette.colors.len() < project::MAX_PALETTE_COLORS,
                        egui::Button::new("+ swatch"),
                    )
                    .clicked()
                {
                    palette.colors.push([128, 128, 128]);
                }
            });
            if let Some(index) = remove {
                palette.colors.remove(index);
            }
        });
        if palette != self.project.palette
            && !palette.name.trim().is_empty()
            && palette.name.len() <= project::MAX_NAME_BYTES
        {
            self.checkpoint();
            self.project.palette = palette;
            self.changed();
        }
    }

    pub(in super::super) fn diagnostics(&mut self, ui: &mut Ui) {
        widgets::heading(
            ui,
            "08 / INSPECT",
            "Diagnostics",
            "Inspect the current studio workload. Export a small report without paths, filenames, screenshots, or input data.",
        );
        let report = format!(
            "WipeInk {}\nHost: {} {}\nGame integration: absent\nLocal ML models: none\nAsset count: {}\nLayer count: {}\nPalette colors: {}\nMost recent render + plan: {}\n",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH,
            self.project.assets.len(),
            self.project.layers.len(),
            self.project.palette.colors.len(),
            self.rendered.as_ref().map_or_else(
                || "not measured".to_owned(),
                |value| format!("{:.2} ms", value.elapsed.as_secs_f64() * 1000.0)
            )
        );
        widgets::card(ui, |ui| {
            ui.monospace(&report);
            if ui.button("Export redacted report").clicked()
                && let Some(path) = self
                    .dialog
                    .clone()
                    .set_title("WipeInk — Export diagnostics")
                    .add_filter("Text report", &["txt"])
                    .set_file_name("WipeInk-diagnostics.txt")
                    .save_file()
            {
                match atomic_write(&extension(path, "txt"), report.as_bytes()) {
                    Ok(()) => self.tell("Redacted report exported"),
                    Err(error) => self.fail(format!("Report not exported: {error}")),
                }
            }
        });
    }

    pub(in super::super) fn help(&mut self, ui: &mut Ui) {
        widgets::heading(
            ui,
            "09 / LEARN",
            "Help & shortcuts",
            "Artwork and project files live on your device. WipeInk never operates another application.",
        );
        widgets::card(ui, |ui| {
            ui.heading("A design in three steps");
            ui.label("Import an image and use Tattoo Designer to clean it up. In Body Studio, choose a view, click a region on the mannequin, and place or duplicate the layer. In Paint Planner, review the target and use Start simulator or Manual guide.");
            ui.label(RichText::new("Manual guide coordinates refer to the displayed design, not another window. Verify visible regions, brush behavior, and placement manually before saving anything in Rust.").color(ACCENT));
        });
        egui::Grid::new("shortcuts")
            .striped(true)
            .spacing([26.0, 9.0])
            .show(ui, |ui| {
                for (key, meaning) in [
                    ("Ctrl+I", "Import artwork"),
                    ("Ctrl+O", "Open project or Tattoo Pack"),
                    ("Ctrl+S", "Save project"),
                    ("Ctrl+Shift+S", "Save As"),
                    ("Ctrl+Z / Ctrl+Y", "Undo / redo project edit"),
                    ("Esc", "Stop simulation or dismiss a confirmation"),
                    ("Tab / Shift+Tab", "Move focus in the current window"),
                ] {
                    ui.monospace(key);
                    ui.label(meaning);
                    ui.end_row();
                }
            });
        ui.label(RichText::new("Independent community tool. Not affiliated with or approved by Facepunch or Easy Anti-Cheat.").color(MUTED));
    }
}

fn display_file(path: &Path) -> &str {
    path.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("Project file")
}

fn atomic_write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut temporary =
        tempfile::NamedTempFile::new_in(path.parent().unwrap_or_else(|| Path::new(".")))?;
    temporary.write_all(bytes)?;
    temporary.as_file().sync_all()?;
    temporary.persist(path)?;
    Ok(())
}
