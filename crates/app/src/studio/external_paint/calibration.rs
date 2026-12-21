use super::*;
use crate::external_win::{SliderMode, SpeedProfile};
use crate::studio::external_job::guard::{Anchors, Selection};

pub(super) const SIGN_OPACITY_DEFAULT: u8 = 255;
pub(super) const TATTOO_OPACITY_DEFAULT: u8 = 153;
pub(super) const TATTOO_SKIN_TINT: u8 = 166;
const PROBE_RATIO_LOW: f32 = 0.05;
const PROBE_RATIO_HIGH: f32 = 0.45;
const TATTOO_PROBE_RATIO_HIGH: f32 = 0.95;

pub(super) struct ProbeOutcome {
    pub(super) editor: EditorKind,
    pub(super) geometry: Geometry,
    pub(super) cleaned_frame: RgbaImage,
    pub(super) slider_min_px: f32,
    pub(super) brush_min_px: u32,
    pub(super) brush_max_px: u32,
    pub(super) deadzone_ratio: f32,
    pub(super) opacity: u8,
    pub(super) fixed_brush: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct ProbeMeasurement {
    pub(super) slider_min_px: f32,
    pub(super) small: u32,
    pub(super) large: u32,
    pub(super) deadzone_ratio: f32,
    pub(super) opacity: u8,
    pub(super) fixed_brush: bool,
}

impl EditorBrushCal {
    fn matches(
        &self,
        editor: EditorKind,
        size: [u32; 2],
        dpi: u32,
        display: DisplaySettings,
    ) -> bool {
        self.editor == editor
            && self.window_size == size
            && self.dpi == dpi
            && self.display == display
    }
}

impl CalibrationProfile {
    pub(super) fn default_for_editor(editor: EditorKind, height: u32) -> (f32, u32, u32, u8) {
        let scale = (height.max(432) as f32 / 1080.0).clamp(0.4, 4.0);
        match editor {
            EditorKind::SignEditor => {
                // Real Rust 1920x1080 Sign Editor: RAZMER = 1.0 + 99.0 * r,
                // pure opaque Sign albedo (opacity = 255).
                let slider_min = (1.0 * scale).max(1.0);
                let min_px = (3.0 * scale).round().clamp(2.0, 64.0) as u32;
                let max_px = (100.0 * scale).round().clamp(min_px as f32, 512.0) as u32;
                (slider_min, min_px, max_px, SIGN_OPACITY_DEFAULT)
            }
            EditorKind::TattooChair => {
                // Real Rust 1920x1080 Tattoo Chair: fixed 4x4 px brush across all slider
                // values, effective skin opacity ~ 0.60 (153/255).
                let dot = (4.0 * scale).round().clamp(2.0, 64.0);
                let px = dot as u32;
                (dot, px, px, TATTOO_OPACITY_DEFAULT)
            }
        }
    }

    pub(super) fn apply_editor_calibration(
        &mut self,
        editor: EditorKind,
        window_size: [u32; 2],
        dpi: u32,
    ) {
        if let Some(saved) = self
            .editor_calibrations
            .iter()
            .find(|c| c.matches(editor, window_size, dpi, self.display))
            .copied()
        {
            self.slider_min_px = saved.slider_min_px;
            self.brush_min_px = saved.brush_min_px;
            self.brush_max_px = saved.brush_max_px;
            self.opacity = saved.opacity;
        } else {
            let (slider_min, min_px, max_px, opacity) =
                Self::default_for_editor(editor, window_size[1]);
            self.slider_min_px = slider_min;
            self.brush_min_px = min_px;
            self.brush_max_px = max_px;
            self.opacity = opacity;
        }
        self.sanitize();
    }

    pub(super) fn record_editor_calibration(
        &mut self,
        editor: EditorKind,
        window_size: [u32; 2],
        dpi: u32,
        probed: bool,
    ) {
        self.sanitize();
        let entry = EditorBrushCal {
            editor,
            window_size,
            dpi,
            display: self.display,
            slider_min_px: self.slider_min_px,
            brush_min_px: self.brush_min_px,
            brush_max_px: self.brush_max_px,
            opacity: self.opacity,
            probed,
        };
        self.editor_calibrations
            .retain(|c| !c.matches(editor, window_size, dpi, self.display));
        self.editor_calibrations.insert(0, entry);
        self.editor_calibrations.truncate(8);
    }

    pub(super) fn clear_editor_calibration(
        &mut self,
        editor: EditorKind,
        window_size: [u32; 2],
        dpi: u32,
    ) {
        self.editor_calibrations
            .retain(|c| !c.matches(editor, window_size, dpi, self.display));
        self.apply_editor_calibration(editor, window_size, dpi);
    }

    pub(super) fn is_probed_for(
        &self,
        editor: EditorKind,
        window_size: [u32; 2],
        dpi: u32,
    ) -> bool {
        self.editor_calibrations
            .iter()
            .any(|c| c.probed && c.matches(editor, window_size, dpi, self.display))
    }

    pub(super) fn is_fixed_brush(&self) -> bool {
        self.brush_max_px <= self.brush_min_px
    }

    pub(super) fn fixed_nib(&self) -> Option<u32> {
        (self.editor_kind == Some(EditorKind::TattooChair) && self.is_fixed_brush())
            .then_some(self.brush_min_px)
    }

    pub(super) fn measured_fixed(&self, geometry: Geometry) -> bool {
        self.fixed_nib().is_some_and(|px| {
            self.editor_calibrations.iter().any(|cal| {
                cal.probed
                    && cal.matches(
                        EditorKind::TattooChair,
                        geometry.size,
                        geometry.dpi,
                        self.display,
                    )
                    && cal.brush_min_px == px
                    && cal.brush_max_px == px
            })
        })
    }

    pub(super) fn effective_slider_min_px(&self) -> f32 {
        self.slider_min_px
            .clamp(1.0, self.brush_min_px.max(1) as f32)
    }

    pub(super) fn ink_opacity(&self) -> u8 {
        self.opacity
    }

    pub(super) fn skin_tint(&self) -> u8 {
        if self.editor_kind == Some(EditorKind::TattooChair) && self.opacity < 255 {
            TATTOO_SKIN_TINT
        } else {
            0
        }
    }

    pub(super) fn grid_pitch(&self, height: u32, orbit: bool) -> u32 {
        if self.editor_kind.is_none() || self.slider_track.is_none() {
            return self.brush_min_px.max(1);
        }
        if let Some(diameter) = self.fixed_nib() {
            // Leave overlap on curved limbs without changing the measured nib.
            return (diameter / 2).max(2).min(diameter);
        }
        let fine = (self.brush_min_px * 2).div_ceil(3).max(1);
        let preferred = if orbit {
            height.div_ceil(180).max(fine)
        } else {
            fine
        };
        preferred.min((self.brush_max_px * 2 / 3).max(fine)).max(1)
    }

    pub(super) fn canvas_grid(
        &self,
        height: u32,
        orbit: bool,
        canvas: Option<Canvas>,
        quality: Quality,
    ) -> (u32, f32) {
        let adjustable =
            self.editor_kind.is_some() && self.slider_track.is_some() && !self.is_fixed_brush();
        let square = adjustable
            && self.editor_kind == Some(EditorKind::SignEditor)
            && self.prefer_square_brush;
        // A square can tile without overlap. Never round a fractional
        // calibrated minimum down to a cell smaller than the stamp.
        let mut pitch = self.grid_pitch(height, orbit);
        if square {
            let minimum = self.effective_slider_min_px().ceil() as u32;
            pitch = if matches!(quality, Quality::HighQuality | Quality::UltraDetail) {
                minimum
            } else {
                pitch.max(minimum)
            };
        }
        if self.editor_kind == Some(EditorKind::SignEditor)
            && let Some((tex_w, tex_h)) = self.native_canvas_preset.tex_size()
            && let Some(canvas) = canvas
        {
            let canvas_w =
                (i64::from(canvas.last[0]) - i64::from(canvas.first[0]) + 1).max(1) as u32;
            let canvas_h =
                (i64::from(canvas.last[1]) - i64::from(canvas.first[1]) + 1).max(1) as u32;
            // Smallest step that fits at most `texels` complete cells. One
            // leftover screen pixel must not halve the resolution of a tile.
            let min_step = |extent, texels| extent / (texels + 1) + 1;
            pitch = pitch
                .max(min_step(canvas_w, tex_w))
                .max(min_step(canvas_h, tex_h));
        }
        (pitch, if adjustable && !square { OVERLAP } else { 1.0 })
    }

    pub(super) fn accepts_pitch(&self, pitch: u32, overlap: f32) -> bool {
        if pitch == 0 {
            return false;
        }
        if self.is_fixed_brush() {
            return pitch <= self.brush_min_px.max(1);
        }
        (self.effective_slider_min_px()..=self.brush_max_px as f32)
            .contains(&(pitch as f32 * overlap))
    }
}

impl ExternalPaint {
    pub(super) fn calibration_issue(
        &self,
        lang: Lang,
        pitch: u32,
        overlap: f32,
    ) -> Option<&'static str> {
        let _attached = self.attached.as_ref()?;
        if self.probe_rx.is_some() {
            return Some(tr(
                lang,
                "Идёт автоматический замер кисти…",
                "Auto-probing brush…",
            ));
        }
        if self.detected_editor == Some(EditorKind::SignEditor)
            && (self.hard_brush_tool.is_none()
                || (self.profile.prefer_square_brush && self.brush_pitch.is_none()))
        {
            return Some(if self.profile.prefer_square_brush {
                tr(
                    lang,
                    "Ряд кистей (№3/№4) не найден. Откройте панель кистей и обновите захват.",
                    "Brush row (#3/#4) not found. Show the brushes and recapture.",
                )
            } else {
                tr(
                    lang,
                    "Твёрдая кисть №3 не найдена. Откройте панель кистей и обновите захват.",
                    "Hard brush #3 not found. Show the brushes and recapture.",
                )
            });
        }
        if self.detected_editor.is_some()
            && self.profile.slider_track.is_some()
            && !self.profile.accepts_pitch(pitch, overlap)
        {
            return Some(tr(
                lang,
                "Диапазон кисти не позволяет перекрыть сетку. Проверьте оба диаметра.",
                "The brush range cannot cover this grid. Check both diameters.",
            ));
        }
        None
    }

    pub(super) fn surface_color(&self, canvas: Canvas) -> Option<([u8; 3], u8)> {
        if self.detected_editor.is_none() || self.profile.ink_opacity() == 255 {
            return None;
        }
        let attached = self.attached.as_ref()?;
        let origin = attached.geometry.origin;
        let mask = if self.uses_body_mask() {
            self.body_mask.as_deref()
        } else {
            None
        };
        let mut sums = [0u32; 3];
        let mut n = 0;
        let mut skin = [0u32; 3];
        let mut samples = 0;
        let chair = self.detected_editor == Some(EditorKind::TattooChair);
        // Sample a bounded lattice, not the sidebar or the background outside
        // the silhouette. Use individual substrate pixels for the final preview.
        for row in 0..32 {
            for col in 0..32 {
                let [x, y] = std::array::from_fn(|i| {
                    let span = canvas.last[i] - canvas.first[i] + 1;
                    canvas.first[i] - origin[i] + (2 * [col, row][i] + 1) * span / 64
                });
                if mask.is_some_and(|m| !m.at_screen([x, y])) {
                    continue;
                }
                let [r, g, b, _] = attached.capture.get_pixel(x as u32, y as u32).0;
                let rgb = [r, g, b].map(u32::from);
                // Ignore dark clothing, hair and previously painted areas when
                // there is enough bare skin to estimate the local illumination.
                if chair && vision::is_skin_sample([r, g, b]) {
                    for i in 0..3 {
                        skin[i] += rgb[i];
                    }
                    samples += 1;
                }
                for i in 0..3 {
                    sums[i] += rgb[i];
                }
                n += 1;
            }
        }
        if samples >= 16 {
            sums = skin;
            n = samples;
        }
        (n > 0).then(|| (sums.map(|sum| (sum / n) as u8), self.profile.opacity))
    }

    pub(super) fn apply_probe_outcome(
        &mut self,
        ctx: &egui::Context,
        outcome: ProbeOutcome,
        lang: Lang,
    ) {
        if let Some(attached) = &mut self.attached {
            attached.geometry = outcome.geometry;
            attached.capture_tex =
                widgets::upload(ctx, "external-target-capture", &outcome.cleaned_frame);
            attached.capture = Arc::new(outcome.cleaned_frame);
        }
        self.profile.slider_min_px = outcome.slider_min_px;
        self.profile.brush_min_px = outcome.brush_min_px;
        self.profile.brush_max_px = outcome.brush_max_px;
        self.profile.brush_deadzone_ratio = outcome.deadzone_ratio;
        self.profile.opacity = outcome.opacity;
        self.profile.record_editor_calibration(
            outcome.editor,
            outcome.geometry.size,
            outcome.geometry.dpi,
            true,
        );
        self.profile.save();
        self.preflight = preflight::Preflight::default();
        self.last_placement = None;
        self.last_expected_target = None;
        self.verification = None;

        let opacity_pct = (f32::from(outcome.opacity) * 100.0 / 255.0).round();
        let summary = if outcome.fixed_brush {
            if lang.is_ru() {
                format!(
                    "Авто-замер готов: кисть {} пкс (фикс.), укрывистость {opacity_pct:.0}%.",
                    outcome.brush_min_px
                )
            } else {
                format!(
                    "Auto-probe complete: {} px (fixed), opacity {opacity_pct:.0}%.",
                    outcome.brush_min_px
                )
            }
        } else if lang.is_ru() {
            format!(
                "Авто-замер готов: {}..{} пкс, укрывистость {opacity_pct:.0}%.",
                outcome.brush_min_px, outcome.brush_max_px
            )
        } else {
            format!(
                "Auto-probe complete: {}..{} px, opacity {opacity_pct:.0}%.",
                outcome.brush_min_px, outcome.brush_max_px
            )
        };
        self.report(summary, false);
    }

    pub(super) fn should_auto_probe_on_start(&self) -> bool {
        if !self.profile.auto_probe_on_start
            || self.probe_rx.is_some()
            || self.rotate_rx.is_some()
            || self.busy()
            || self.profile.slider_track.is_none()
            || self.profile.swatches.is_empty()
        {
            return false;
        }
        let Some(attached) = &self.attached else {
            return false;
        };
        let Some(editor) = self.detected_editor else {
            return false;
        };
        if self.undo_tool.is_none() {
            return false;
        }
        let geom = attached.geometry;
        // The chair stamps into a body texture. Zoom changes its projected
        // diameter even if the desktop geometry and palette stay identical.
        let single_chair = editor == EditorKind::TattooChair && !self.orbits_body();
        if (!single_chair && self.profile.is_probed_for(editor, geom.size, geom.dpi))
            || self.probe_attempted == Some((editor, geom.size, geom.dpi))
        {
            return false;
        }
        let probe_rect = if editor == EditorKind::SignEditor {
            self.detected_sign_canvas
                .or_else(|| self.canvas_pixel_rect())
        } else {
            self.canvas_pixel_rect()
        };
        probe_rect.is_some_and(|r| r.width() >= 96 && r.height() >= 64)
    }

    pub(super) fn start_auto_probe(&mut self, ctx: &egui::Context, lang: Lang, then_start: bool) {
        if self.busy() || self.rotate_rx.is_some() || self.probe_rx.is_some() {
            return;
        }
        let Some(attached) = &self.attached else {
            self.report(
                tr(
                    lang,
                    "Сначала захватите окно Rust.",
                    "Capture the Rust window first.",
                ),
                true,
            );
            return;
        };
        let Some(editor) = self.detected_editor else {
            self.report(
                tr(
                    lang,
                    "Редактор Rust не распознан.",
                    "Rust editor not detected.",
                ),
                true,
            );
            return;
        };
        let Some(slider_track) = self.profile.slider_track else {
            self.report(
                tr(
                    lang,
                    "Слайдер РАЗМЕР не найден.",
                    "Size slider not detected.",
                ),
                true,
            );
            return;
        };
        if self.profile.swatches.is_empty() {
            self.report(
                tr(
                    lang,
                    "Палитра цветов не найдена.",
                    "Palette swatches not detected.",
                ),
                true,
            );
            return;
        }
        let probe_rect = if editor == EditorKind::SignEditor {
            self.detected_sign_canvas
                .or_else(|| self.canvas_pixel_rect())
        } else {
            self.canvas_pixel_rect()
        };
        let Some(rect) = probe_rect.filter(|r| r.width() >= 96 && r.height() >= 64) else {
            self.report(
                tr(
                    lang,
                    "Разместите рамку на чистом участке холста (от 96x64 пкс).",
                    "Place the box on a clean canvas area (at least 96x64 px).",
                ),
                true,
            );
            return;
        };

        if self.stop.load(Ordering::Acquire) {
            return;
        }
        let target = attached.target.clone();
        let expected_geometry = attached.geometry;
        self.probe_attempted = Some((editor, expected_geometry.size, expected_geometry.dpi));
        self.pending_start_after_probe = then_start;
        let swatches = self.profile.external_swatches();
        let body_mask = (editor == EditorKind::TattooChair)
            .then(|| self.body_mask.clone())
            .flatten();
        let fallback_hard_brush = self.hard_brush_tool;
        let fallback_brush_pitch = self.brush_pitch;
        let prefer_square_brush = self.profile.prefer_square_brush;
        let stop = Arc::clone(&self.stop);
        let restore_hwnd = if then_start {
            None
        } else {
            external_win::current_app_hwnd()
        };
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::sync_channel(1);
        self.probe_rx = Some(rx);
        self.report(
            tr(
                lang,
                "Выполняется авто-замер кисти в Rust…",
                "Running automatic brush probe in Rust…",
            ),
            false,
        );

        thread::Builder::new()
            .name("auto-brush-probe".into())
            .spawn(move || {
                let res = external_win::with_escape_stop(&stop, || {
                    run_auto_probe_worker(
                        target,
                        expected_geometry,
                        editor,
                        rect,
                        body_mask.as_deref(),
                        &swatches,
                        slider_track,
                        fallback_hard_brush,
                        fallback_brush_pitch,
                        prefer_square_brush,
                        &stop,
                        restore_hwnd,
                        lang,
                    )
                });
                let _ = tx.send(res);
                ctx.request_repaint();
            })
            .ok();
    }

    pub(super) fn calibration_ui(
        &mut self,
        ui: &mut Ui,
        ctx: &egui::Context,
        lang: Lang,
        save: &mut bool,
    ) {
        if self.detected_editor.is_none()
            || self.attached.is_none()
            || self.profile.slider_track.is_none()
        {
            return;
        }
        let editor = self.detected_editor.unwrap();
        let geom = self.attached.as_ref().unwrap().geometry;
        let can_probe = !self.busy()
            && self.rotate_rx.is_none()
            && self.probe_rx.is_none()
            && !self.pending_start_after_probe;

        if self.probe_rx.is_some() || self.pending_start_after_probe {
            ui.horizontal_wrapped(|ui| {
                ui.spinner();
                ui.small(tr(lang, "Авто-замер кисти…", "Auto-probing brush…"));
            });
        }

        ui.add_enabled_ui(can_probe, |ui| {
            egui::CollapsingHeader::new(tr(
                lang,
                "Расширенные настройки кисти",
                "Advanced brush settings",
            ))
            .id_salt("surface-measurements")
            .default_open(false)
            .show(ui, |ui| {
                if self.picker.is_none() && ui
                    .checkbox(
                        &mut self.profile.auto_probe_on_start,
                        tr(lang, "Авто-замер кисти при старте", "Auto-probe brush on start"),
                    )
                    .on_hover_text(tr(
                        lang,
                        "Поставить две точки и отменить их через Undo. Для одиночной тату повторять замер после нового захвата: масштаб камеры меняет размер отпечатка.",
                        "Measure two marks and undo them. For a single tattoo view, repeat after each new capture because zoom changes the stamp size.",
                    ))
                    .changed()
                {
                    *save = true;
                }
                let p = &mut self.profile;
                let mut changed = false;
                ui.horizontal_wrapped(|ui| {
                    let min_changed = ui
                        .add(
                            egui::DragValue::new(&mut p.brush_min_px)
                                .range(1..=64)
                                .prefix("min ")
                                .suffix(" px"),
                        )
                        .changed();
                    p.brush_max_px = p.brush_max_px.max(p.brush_min_px);
                    let max_changed = ui
                        .add(
                            egui::DragValue::new(&mut p.brush_max_px)
                                .range(p.brush_min_px..=512)
                                .prefix("max ")
                                .suffix(" px"),
                        )
                        .changed();
                    let mut opacity = 100.0 * f32::from(p.opacity) / 255.0;
                    let alpha_changed = ui
                        .add(
                            egui::DragValue::new(&mut opacity)
                                .range(1.0..=100.0)
                                .suffix(" %")
                                .max_decimals(1),
                        )
                        .changed();
                    if alpha_changed {
                        p.opacity = (opacity * 2.55).round().clamp(1.0, 255.0) as u8;
                    }
                    if min_changed {
                        p.slider_min_px = p.slider_min_px.min(p.brush_min_px as f32);
                    }
                    changed = min_changed || max_changed || alpha_changed;
                });
                if changed {
                    p.record_editor_calibration(editor, geom.size, geom.dpi, false);
                    *save = true;
                }
                if ui
                    .checkbox(
                        &mut p.use_line_tool,
                        tr(lang, "Линии Shift+ЛКМ", "Line Tool (Shift+LMB)"),
                    )
                    .on_hover_text(tr(
                        lang,
                        "Рисовать прямые линии через Shift+ЛКМ вместо пошагового перетаскивания.",
                        "Draw straight spans using Shift+LMB instead of stepped cursor drags.",
                    ))
                    .changed()
                {
                    *save = true;
                }
                if editor == EditorKind::SignEditor
                    && ui
                        .checkbox(
                            &mut p.prefer_square_brush,
                            tr(
                                lang,
                                "Квадратная кисть №4 (таблички)",
                                "Square brush #4 (Signs)",
                            ),
                        )
                        .on_hover_text(tr(
                            lang,
                            "Использовать квадратную кисть №4 вместо круглой №3 на табличках и картинах.",
                            "Use square brush #4 instead of circular brush #3 on Signs and paintings.",
                        ))
                        .changed()
                {
                    *save = true;
                }
                if ui
                    .checkbox(
                        &mut p.ordered_dither,
                        tr(
                            lang,
                            "Упорядоченный дизеринг 2x2",
                            "Ordered 2x2 dither (compact PNG)",
                        ),
                    )
                    .on_hover_text(tr(
                        lang,
                        "Матрица Байера 2x2 даёт повторяющийся узор, который сильно уменьшает размер PNG при сохранении.",
                        "Bayer 2x2 ordered dithering produces repeating patterns that compress much smaller in Rust PNG saves.",
                    ))
                    .changed()
                {
                    *save = true;
                }
                if editor == EditorKind::TattooChair
                    && ui
                        .checkbox(
                            &mut p.auto_t_pose,
                            tr(lang, "Авто Т-поза в Orbit", "Auto T-pose in Orbit"),
                        )
                        .on_hover_text(tr(
                            lang,
                            "Автоматически переключает персонажа в Т-позу кнопкой позы перед облётом Orbit, чтобы руки не закрывали бока.",
                            "Automatically cycles into T-pose before Orbit painting so arms do not block the ribcage.",
                        ))
                        .changed()
                {
                    *save = true;
                }
                if editor == EditorKind::SignEditor {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr(
                            lang,
                            "Пресет текстуры холста:",
                            "Native canvas preset:",
                        ));
                        egui::ComboBox::from_id_salt("native-canvas-preset")
                            .selected_text(p.native_canvas_preset.label(lang))
                            .show_ui(ui, |ui| {
                                for preset in NativeCanvasPreset::ALL {
                                    if ui
                                        .selectable_value(
                                            &mut p.native_canvas_preset,
                                            preset,
                                            preset.label(lang),
                                        )
                                        .changed()
                                    {
                                        *save = true;
                                    }
                                }
                            });
                    });
                }
                let mut trigger_reprobe = false;
                ui.horizontal_wrapped(|ui| {
                    if self.picker.is_none() && ui
                        .small_button(tr(lang, "Повторить замер сейчас", "Re-probe now"))
                        .clicked()
                    {
                        trigger_reprobe = true;
                    }
                    if ui
                        .small_button(tr(lang, "Сбросить по умолчанию", "Reset defaults"))
                        .clicked()
                    {
                        self.profile.clear_editor_calibration(editor, geom.size, geom.dpi);
                        self.probe_attempted = None;
                        *save = true;
                    }
                });
                if trigger_reprobe {
                    self.start_auto_probe(ctx, lang, false);
                }
            });
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn run_auto_probe_worker(
    target: DesktopTarget,
    expected_geometry: Geometry,
    editor: EditorKind,
    rect: PixelRect,
    body_mask: Option<&Mask>,
    swatches: &[Swatch],
    slider_track: [Point; 2],
    fallback_hard_brush: Option<PixelPoint>,
    fallback_brush_pitch: Option<f32>,
    prefer_square_brush: bool,
    stop: &AtomicBool,
    restore_hwnd: Option<isize>,
    lang: Lang,
) -> Result<ProbeOutcome, String> {
    // Allow the UI button click to release completely before focusing Rust.
    thread::sleep(Duration::from_millis(80));
    if stop.load(Ordering::Acquire) {
        return Err(tr(lang, "Замер отменён.", "Probe cancelled.").into());
    }
    let (geom, base_frame) = target.focus_and_capture(None)?;
    let probe_result = (|| -> Result<ProbeOutcome, String> {
        if geom != expected_geometry {
            return Err(tr(
                lang,
                "Окно Rust изменилось. Обновите захват.",
                "Rust window changed. Recapture first.",
            )
            .into());
        }
        let layout = vision::detect_editor_layout(&base_frame).ok_or_else(|| {
            tr(
                lang,
                "Редактор Rust не открыт. Откройте редактор и повторите замер.",
                "Rust editor is not open. Open the editor and retry.",
            )
        })?;
        if layout.editor_kind != editor {
            return Err(tr(
                lang,
                "Режим редактора изменился. Обновите захват.",
                "Editor mode changed. Recapture first.",
            )
            .into());
        }

        let undo = layout.undo_tool.ok_or_else(|| {
            tr(
                lang,
                "Не найдена кнопка отмены. Пробные точки не поставлены.",
                "Undo not found. No test marks were placed.",
            )
        })?;
        let mut hard_brush = None;
        let mut square_brush = None;
        if editor == EditorKind::SignEditor {
            let hb = layout
                .hard_brush_tool
                .or(fallback_hard_brush)
                .ok_or_else(|| {
                    tr(
                        lang,
                        "Твёрдая кисть №3 не найдена.",
                        "Hard brush #3 not found.",
                    )
                })?;
            hard_brush = Some(geom.client_to_screen(hb.as_f32()));
            if prefer_square_brush {
                let pitch = layout.brush_pitch.or(fallback_brush_pitch).ok_or_else(|| {
                    tr(
                        lang,
                        "Шаг ряда кистей для квадратной кисти №4 не найден.",
                        "Brush row pitch not found for square brush #4.",
                    )
                })?;
                square_brush = Some(geom.client_to_screen([hb.x as f32 + pitch, hb.y as f32]));
            }
        }
        let anchors = Anchors::for_probe(
            geom,
            editor,
            swatches,
            slider_track,
            hard_brush,
            square_brush,
        );
        let capture = |selection| anchors.capture(&target, selection, |_| Ok(()));
        let (pt1_local, pt2_local, swatch) =
            pick_probe_swatch_and_points(&base_frame, rect, body_mask, swatches).ok_or_else(
                || {
                    tr(
                        lang,
                        "Не удалось подобрать чистую область для двух пробных точек.",
                        "Could not find a clean area for two probe marks.",
                    )
                },
            )?;

        if let Some(brush) = square_brush.or(hard_brush) {
            capture(Selection::Editor)?;
            target.click_ui(geom, brush, stop)?;
            thread::sleep(Duration::from_millis(60));
        }
        capture(Selection::Brush)?;
        target.click_ui(geom, swatch.point, stop)?;
        thread::sleep(Duration::from_millis(70));
        let ink = Selection::Stroke(swatch);
        let before = capture(ink)?;

        let profile = SpeedProfile::preset(SpeedPreset::Safe);
        let pt1_screen = [
            geom.origin[0] + pt1_local[0] as i32,
            geom.origin[1] + pt1_local[1] as i32,
        ];
        let pt2_screen = [
            geom.origin[0] + pt2_local[0] as i32,
            geom.origin[1] + pt2_local[1] as i32,
        ];

        let ratio_high = if editor == EditorKind::TattooChair {
            TATTOO_PROBE_RATIO_HIGH
        } else {
            PROBE_RATIO_HIGH
        };

        // Tap dot 1 at low slider ratio, then dot 2 at high slider ratio.
        for (ratio, point) in [(PROBE_RATIO_LOW, pt1_screen), (ratio_high, pt2_screen)] {
            target.set_slider_ratio(
                geom,
                slider_track,
                ratio,
                SliderMode::Verified,
                profile,
                stop,
            )?;
            capture(ink)?;
            target.click_with_profile(geom, point, profile, stop)?;
            thread::sleep(Duration::from_millis(50));
            capture(ink)?;
        }

        // Park cursor back on the sidebar swatch so it never occludes either probe dot.
        target.click_ui(geom, swatch.point, stop)?;
        thread::sleep(Duration::from_millis(100));
        let after = capture(ink)?;
        let reading = measure_probe_marks(
            &before,
            &after,
            rect,
            swatch.color,
            pt1_local,
            pt2_local,
            editor,
        );

        let reading = reading.ok_or_else(|| {
            tr(
                lang,
                "Не удалось подтвердить обе пробные точки. Проверьте холст.",
                "Could not confirm both test marks. Inspect the canvas.",
            )
        })?;
        let cleaned_frame = undo_probe_marks(
            &before,
            after,
            rect,
            [pt1_local, pt2_local],
            lang,
            |frame| {
                target.ready(geom)?;
                if vision::detect_editor_layout(frame)
                    .is_none_or(|live| live.editor_kind != editor || live.undo_tool != Some(undo))
                {
                    return Err(tr(
                        lang,
                        "Не удалось подтвердить кнопку отмены.",
                        "Could not verify Undo.",
                    )
                    .into());
                }
                target.click_ui(geom, geom.client_to_screen(undo.as_f32()), stop)?;
                thread::sleep(Duration::from_millis(110));
                target.ready(geom)?;
                let (now, frame) = target.capture_client_with_geometry()?;
                if now != geom {
                    return Err(tr(
                        lang,
                        "Окно изменилось во время замера.",
                        "Window changed during probe.",
                    )
                    .into());
                }
                Ok(frame)
            },
        )?;

        Ok(ProbeOutcome {
            editor,
            geometry: geom,
            cleaned_frame,
            slider_min_px: reading.slider_min_px,
            brush_min_px: reading.small,
            brush_max_px: reading.large,
            deadzone_ratio: reading.deadzone_ratio,
            opacity: if editor == EditorKind::SignEditor {
                SIGN_OPACITY_DEFAULT
            } else {
                reading.opacity
            },
            fixed_brush: reading.fixed_brush,
        })
    })();

    let outcome = probe_result?;
    if stop.load(Ordering::Acquire) {
        return Err(tr(lang, "Замер отменён.", "Probe cancelled.").into());
    }
    target.ready(geom)?;
    if restore_hwnd.is_some() {
        target.focus_and_capture(restore_hwnd)?;
    }
    Ok(outcome)
}

fn pick_probe_swatch_and_points(
    frame: &RgbaImage,
    rect: PixelRect,
    body_mask: Option<&Mask>,
    swatches: &[Swatch],
) -> Option<([u32; 2], [u32; 2], Swatch)> {
    if swatches.is_empty() || rect.width() < 48 || rect.height() < 32 {
        return None;
    }
    let (pt1, pt2) = if let Some(mask) = body_mask {
        let mut found = None;
        let min_sep = (rect.width() / 4).max(36);
        let y_start = rect.top + 16;
        let y_end = rect.bottom.saturating_sub(16);
        let x_start = rect.left + 16;
        let x_end = rect.right.saturating_sub(16);
        let safe_pt = |cx: u32, cy: u32| {
            (-10_i32..=10).step_by(5).all(|dy| {
                (-10_i32..=10)
                    .step_by(5)
                    .all(|dx| mask.at_screen([cx as i32 + dx, cy as i32 + dy]))
            })
        };
        'rows: for y in (y_start..y_end).step_by(6) {
            let mut left_x = None;
            for x in (x_start..x_end).step_by(6) {
                if safe_pt(x, y) {
                    if left_x.is_none() {
                        left_x = Some(x);
                    } else if let Some(lx) = left_x
                        && x >= lx + min_sep
                    {
                        found = Some(([lx, y], [x, y]));
                        break 'rows;
                    }
                }
            }
        }
        found?
    } else {
        let y = rect.top + rect.height() / 2;
        let margin_x = (rect.width() / 5).clamp(28, 120).min(rect.width() / 3);
        (
            [rect.left + margin_x, y],
            [rect.right.saturating_sub(margin_x + 1), y],
        )
    };

    let bg = sample_mean_rgb(frame, [pt1, pt2]);
    let best = swatches.iter().copied().max_by_key(|sw| {
        (0..3)
            .map(|c| {
                let d = i32::from(sw.color[c]) - i32::from(bg[c]);
                d * d
            })
            .sum::<i32>()
    })?;
    Some((pt1, pt2, best))
}

fn sample_mean_rgb(frame: &RgbaImage, points: [[u32; 2]; 2]) -> [u8; 3] {
    let mut sums = [0_u32; 3];
    let mut count = 0_u32;
    for [cx, cy] in points {
        for dy in -2_i32..=2 {
            for dx in -2_i32..=2 {
                let x = (cx as i32 + dx).clamp(0, frame.width() as i32 - 1) as u32;
                let y = (cy as i32 + dy).clamp(0, frame.height() as i32 - 1) as u32;
                let p = frame.get_pixel(x, y).0;
                for c in 0..3 {
                    sums[c] += u32::from(p[c]);
                }
                count += 1;
            }
        }
    }
    if count == 0 {
        return [128; 3];
    }
    sums.map(|s| (s / count) as u8)
}

fn mark_visible(before: &RgbaImage, frame: &RgbaImage, [x, y]: [u32; 2]) -> bool {
    let a = before.get_pixel(x, y);
    let b = frame.get_pixel(x, y);
    (0..3).any(|c| a[c].abs_diff(b[c]) >= 16)
}

// An extra Undo could remove the user's preceding stroke. Never retry a click
// or assume an unchanged frame means the previous click was ignored.
fn undo_probe_marks(
    before: &RgbaImage,
    mut frame: RgbaImage,
    rect: PixelRect,
    [first, second]: [[u32; 2]; 2],
    lang: Lang,
    mut undo: impl FnMut(&RgbaImage) -> Result<RgbaImage, String>,
) -> Result<RgbaImage, String> {
    for expect_second in [true, false] {
        if frame.dimensions() != before.dimensions()
            || !mark_visible(before, &frame, first)
            || mark_visible(before, &frame, second) != expect_second
        {
            break;
        }
        frame = undo(&frame)?;
        if canvas_is_clean(before, &frame, rect) {
            return Ok(frame);
        }
    }
    Err(tr(
        lang,
        "Не удалось подтвердить очистку пробных точек.",
        "Could not confirm removal of test marks.",
    )
    .into())
}

pub(super) fn canvas_is_clean(before: &RgbaImage, after: &RgbaImage, rect: PixelRect) -> bool {
    if before.dimensions() != after.dimensions()
        || rect.right > before.width()
        || rect.bottom > before.height()
    {
        return false;
    }
    (rect.top..rect.bottom)
        .all(|y| (rect.left..rect.right).all(|x| !mark_visible(before, after, [x, y])))
}

fn measure_probe_marks(
    before: &RgbaImage,
    after: &RgbaImage,
    rect: PixelRect,
    ink: [u8; 3],
    pt1: [u32; 2],
    pt2: [u32; 2],
    editor: EditorKind,
) -> Option<ProbeMeasurement> {
    if before.dimensions() != after.dimensions()
        || rect.right > before.width()
        || rect.bottom > before.height()
        || pt1[0] >= pt2[0]
    {
        return None;
    }
    let split_x = ((pt1[0] + pt2[0]) / 2).clamp(rect.left + 1, rect.right.saturating_sub(1));
    let left_zone = PixelRect::new(rect.left, rect.top, split_x, rect.bottom);
    let right_zone = PixelRect::new(split_x, rect.top, rect.right, rect.bottom);

    let chair = editor == EditorKind::TattooChair;
    let (d1, op1) = measure_single_mark(before, after, left_zone, ink, pt1, chair)?;
    let (d2, op2) = measure_single_mark(before, after, right_zone, ink, pt2, chair)?;

    let projected = chair && d1.max(d2) >= 8;
    if d1.abs_diff(d2) <= 2 || (projected && d1.abs_diff(d2) * 4 <= d1.max(d2)) {
        // At close zoom a texel can span several screen pixels. Reserve the
        // larger diameter at edges instead of extrapolating a variable slider.
        let fixed = if projected { d1.max(d2) } else { (d1 + d2) / 2 }.clamp(1, 64);
        let opacity = ((u16::from(op1) + u16::from(op2)) / 2) as u8;
        return Some(ProbeMeasurement {
            slider_min_px: fixed as f32,
            small: fixed,
            large: fixed,
            deadzone_ratio: 0.0,
            opacity,
            fixed_brush: true,
        });
    }
    if d1 > d2 + 2 {
        return None;
    }
    let r1 = PROBE_RATIO_LOW;
    let r2 = if chair {
        TATTOO_PROBE_RATIO_HIGH
    } else {
        PROBE_RATIO_HIGH
    };
    let span_r = r2 - r1;
    let slope = (d2 as f32 - d1 as f32) / span_r;
    let raw_d0 = d1 as f32 - slope * r1;
    let d0 = raw_d0.clamp(1.0, 64.0);
    let deadzone_ratio = if raw_d0 < 1.0 && slope > f32::EPSILON {
        (r1 - (d1 as f32 - 1.0) / slope).clamp(0.0, 0.95)
    } else {
        0.0
    };
    let d100 = (d1 as f32 + slope * (1.0 - r1))
        .round()
        .clamp(d2 as f32, 512.0) as u32;
    let min_paint = if d0 < 3.0 && d1 <= 10 {
        3.min(d100)
    } else {
        d0.round().clamp(1.0, 64.0) as u32
    };
    Some(ProbeMeasurement {
        slider_min_px: d0,
        small: min_paint,
        large: d100,
        deadzone_ratio,
        opacity: op2,
        fixed_brush: false,
    })
}

fn measure_single_mark(
    before: &RgbaImage,
    after: &RgbaImage,
    zone: PixelRect,
    ink: [u8; 3],
    [cx, cy]: [u32; 2],
    chair: bool,
) -> Option<(u32, u8)> {
    let mut peak = 0_u32;
    let mut outer = (u32::MAX, u32::MAX, 0_u32, 0_u32);
    for y in zone.top..zone.bottom {
        for x in zone.left..zone.right {
            let a = before.get_pixel(x, y).0;
            let b = after.get_pixel(x, y).0;
            let max_ch = (0..3).map(|c| a[c].abs_diff(b[c])).max().unwrap_or(0);
            if max_ch >= 16 {
                let l1: u32 = (0..3).map(|c| u32::from(a[c].abs_diff(b[c]))).sum();
                peak = peak.max(l1);
                outer.0 = outer.0.min(x);
                outer.1 = outer.1.min(y);
                outer.2 = outer.2.max(x + 1);
                outer.3 = outer.3.max(y + 1);
            }
        }
    }
    if peak == 0 || outer.2 <= outer.0 || outer.3 <= outer.1 {
        return None;
    }
    let mut core = (u32::MAX, u32::MAX, 0_u32, 0_u32);
    let mut signal = 0_i64;
    let mut power = 0_i64;
    for y in outer.1..outer.3 {
        for x in outer.0..outer.2 {
            let a = before.get_pixel(x, y).0;
            let b = after.get_pixel(x, y).0;
            let l1: u32 = (0..3).map(|c| u32::from(a[c].abs_diff(b[c]))).sum();
            if l1 * 2 >= peak {
                core.0 = core.0.min(x);
                core.1 = core.1.min(y);
                core.2 = core.2.max(x + 1);
                core.3 = core.3.max(y + 1);
                for c in 0..3 {
                    let ch = i64::from(ink[c]) - i64::from(a[c]);
                    let delta = i64::from(b[c]) - i64::from(a[c]);
                    signal += ch * delta;
                    power += ch * ch;
                }
            }
        }
    }
    if core.2 <= core.0 || core.3 <= core.1 || power == 0 || signal <= 0 {
        return None;
    }
    let cw = core.2 - core.0;
    let ch = core.3 - core.1;
    let major = cw.max(ch);
    if major > 512 || !(core.0..core.2).contains(&cx) || !(core.1..core.3).contains(&cy) {
        return None;
    }
    let diameter = if chair && major >= 8 {
        // Curvature and the underlying texel grid squash the footprint.
        // Accept a compact ellipse, not a streak or two disconnected marks.
        if major > 64 || major > 2 * cw.min(ch) || !mark_visible(before, after, [cx, cy]) {
            return None;
        }
        major
    } else {
        if cw.abs_diff(ch) > (major / 3).max(4) {
            return None;
        }
        (cw + ch).div_ceil(2)
    };
    let alpha = (signal as f64 / power as f64).clamp(0.10, 1.0);
    let opacity = (alpha * 255.0).round().clamp(1.0, 255.0) as u8;
    Some((diameter, opacity))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_only_removes_confirmed_probes_and_never_touches_earlier_art() {
        let rect = PixelRect::new(0, 0, 96, 64);
        let mut original = RgbaImage::from_pixel(96, 64, Rgba([155, 115, 73, 255]));
        original.put_pixel(1, 1, Rgba([43, 43, 43, 255]));
        let dots = [[25, 32], [73, 32]];
        let mut one = original.clone();
        one.put_pixel(25, 32, Rgba([0, 0, 0, 255]));
        let mut two = one.clone();
        two.put_pixel(73, 32, Rgba([0, 0, 0, 255]));
        let mut wrong = original.clone();
        wrong.put_pixel(73, 32, Rgba([0, 0, 0, 255]));
        for (start, responses, success) in [
            (&two, vec![&one, &original], true),
            (&two, vec![&original], true), // editor grouped the pair
            (&two, vec![&two], false),     // click unconfirmed
            (&two, vec![&wrong], false),
            (&two, vec![&one, &one], false), // still one pixel, never undo a third time
            (&one, vec![], false),
        ] {
            let mut replies = responses.into_iter();
            let result = undo_probe_marks(&original, start.clone(), rect, dots, Lang::En, |_| {
                Ok(replies.next().expect("unexpected undo").clone())
            });
            assert!(replies.next().is_none());
            assert_eq!(result.is_ok(), success);
            if let Ok(frame) = result {
                assert_eq!(frame, original);
            }
        }
    }

    #[test]
    fn probe_measures_variable_sign_dots_and_fixed_tattoo_dots() {
        let wood = Rgba([187, 156, 127, 255]);
        let before = RgbaImage::from_pixel(500, 240, wood);
        let rect = PixelRect::new(20, 20, 480, 220);

        // Variable Sign Editor dots: r1=0.05 -> 6 px, r2=0.45 -> 45 px, black ink at ~82% opacity.
        let mut after_sign = before.clone();
        let draw_disk =
            |img: &mut RgbaImage, cx: i32, cy: i32, diameter: f32, ink: [u8; 3], a: f32| {
                let r = diameter * 0.5;
                for y in (cy - r.ceil() as i32 - 1)..=(cy + r.ceil() as i32 + 1) {
                    for x in (cx - r.ceil() as i32 - 1)..=(cx + r.ceil() as i32 + 1) {
                        let dist = (((x - cx).pow(2) + (y - cy).pow(2)) as f32).sqrt();
                        if dist <= r {
                            let rgb = [0, 1, 2].map(|c| {
                                ((1.0 - a) * f32::from(wood[c]) + a * f32::from(ink[c])).round()
                                    as u8
                            });
                            img.put_pixel(x as u32, y as u32, Rgba([rgb[0], rgb[1], rgb[2], 255]));
                        }
                    }
                }
            };
        draw_disk(&mut after_sign, 120, 120, 6.0, [0, 0, 0], 0.82);
        draw_disk(&mut after_sign, 360, 120, 45.0, [0, 0, 0], 0.82);
        let m = measure_probe_marks(
            &before,
            &after_sign,
            rect,
            [0, 0, 0],
            [120, 120],
            [360, 120],
            EditorKind::SignEditor,
        )
        .expect("variable sign probe must measure");
        assert!(!m.fixed_brush);
        assert!(m.small >= 2 && m.small <= 4);
        assert!((94..=105).contains(&m.large), "large={}", m.large);
        assert!((195..=220).contains(&m.opacity), "opacity={}", m.opacity);

        // Fixed Tattoo Chair dots: both r1 and r2 produce 4x4 px dots.
        let mut after_tattoo = before.clone();
        for (cx, cy) in [(120_u32, 120_u32), (360, 120)] {
            for y in cy - 2..cy + 2 {
                for x in cx - 2..cx + 2 {
                    after_tattoo.put_pixel(x, y, Rgba([75, 65, 55, 255]));
                }
            }
        }
        let fixed = measure_probe_marks(
            &before,
            &after_tattoo,
            rect,
            [0, 0, 0],
            [120, 120],
            [360, 120],
            EditorKind::TattooChair,
        )
        .expect("fixed tattoo probe must succeed when small == large");
        assert!(fixed.fixed_brush);
        assert_eq!(fixed.small, 4);
        assert_eq!(fixed.large, 4);
        assert!(canvas_is_clean(&before, &before, rect));
        assert!(!canvas_is_clean(&before, &after_tattoo, rect));
    }

    #[test]
    fn zoomed_chair_probes_use_projected_width_but_reject_streaks_and_displaced_dots() {
        let before = RgbaImage::from_pixel(120, 80, Rgba([210, 165, 140, 255]));
        let rect = PixelRect::new(0, 0, 120, 80);
        let sample = |left: PixelRect| {
            let mut after = before.clone();
            for area in [left, PixelRect::new(78, 35, 91, 46)] {
                for y in area.top..area.bottom {
                    for x in area.left..area.right {
                        after.put_pixel(x, y, Rgba([155, 140, 141, 255]));
                    }
                }
            }
            measure_probe_marks(
                &before,
                &after,
                rect,
                [0, 221, 255],
                [24, 40],
                [84, 40],
                EditorKind::TattooChair,
            )
        };
        let m = sample(PixelRect::new(19, 38, 29, 43)).unwrap();
        assert!(m.fixed_brush);
        assert_eq!((m.small, m.large), (13, 13));
        assert!(sample(PixelRect::new(10, 38, 39, 43)).is_none());
        assert!(sample(PixelRect::new(30, 38, 40, 43)).is_none());
    }

    #[test]
    fn highest_contrast_swatch_prefers_extreme_against_wood() {
        let wood = RgbaImage::from_pixel(120, 80, Rgba([187, 156, 127, 255]));
        let swatches = [
            Swatch {
                point: [100, 10],
                color: [170, 140, 115],
            },
            Swatch {
                point: [100, 20],
                color: [0, 0, 0],
            },
            Swatch {
                point: [100, 30],
                color: [255, 255, 255],
            },
        ];
        let (_, _, best) =
            pick_probe_swatch_and_points(&wood, PixelRect::new(0, 0, 120, 80), None, &swatches)
                .unwrap();
        assert_eq!(best.color, [0, 0, 0]);
    }
}
