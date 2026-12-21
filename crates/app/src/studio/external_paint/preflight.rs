//! Plan at the configured grid pitch, with the captured palette and clipping mask.
//! Keep one request in flight. A stale result must never authorize Resume.
use super::*;
use crate::studio::external_job::prepare_view;
use wipeink_core::external::Prepared;

#[derive(Default)]
pub(super) struct Preflight {
    inputs: Option<Inputs>,
    touchup: Option<Arc<RgbaImage>>,
    pending: Option<mpsc::Receiver<Result<Preview, String>>>,
    pub(super) result: Option<Result<Preview, String>>,
}

impl Preflight {
    pub(super) fn for_touchup(image: RgbaImage) -> Self {
        Self {
            touchup: Some(Arc::new(image)),
            ..Self::default()
        }
    }

    pub(super) fn is_touchup(&self) -> bool {
        self.touchup.is_some()
    }

    // Only the exact preview the user reviewed can authorize a launch. A start
    // request during planning is rejected, never queued for the worker to finish.
    pub(super) fn take_ready(&mut self, touchup: bool, lang: Lang) -> Result<Preview, String> {
        if self.is_touchup() != touchup {
            return Err(tr(
                lang,
                "Проверьте режим нанесения и запустите план из приложения.",
                "Check the painting mode and start the plan from the app.",
            )
            .into());
        }
        let Some(result) = &self.result else {
            return Err(tr(
                lang,
                "Дождитесь расчёта плана и повторите запуск.",
                "Wait for the plan, then start again.",
            )
            .into());
        };
        let preview = result.as_ref().map_err(Clone::clone)?;
        if let Some(reason) = preview.blocker {
            return Err(reason.into());
        }
        if !preview.can_start() {
            return Err(tr(
                lang,
                "Подтвердите длительное нанесение в разделе «Запуск».",
                "Confirm the long run in the Paint section.",
            )
            .into());
        }
        let preview = self.result.take().unwrap()?;
        *self = Self::default();
        Ok(preview)
    }

    pub(super) fn pending(&self) -> bool {
        self.pending.is_some()
    }
}

struct Inputs {
    profile: CalibrationProfile,
    view: View,
    mask: Option<Arc<Mask>>,
}

#[derive(PartialEq)]
struct View {
    generation: u64,
    hwnd: isize,
    geometry: Geometry,
    editor: Option<EditorKind>,
    orbit: bool,
    masked: bool,
    solid: Option<[u8; 3]>,
    delay: u64,
    verify_slider: bool,
    tools: [Option<PixelPoint>; 3],
    quality: Quality,
    radius: u8,
    lang: Lang,
}

pub(super) struct Preview {
    pub config: Config,
    pub strokes: usize,
    pub colors: usize,
    pub seconds: f64,
    pub compatible: bool,
    pub confirmed: bool,
    pub blocker: Option<&'static str>,
    pub simulation: Option<simulation::Simulation>,
}

impl ExternalPaint {
    pub(super) fn update_preflight(
        &mut self,
        ctx: &egui::Context,
        artwork: Option<Arc<RgbaImage>>,
        quality: Quality,
        radius: u8,
        generation: u64,
        lang: Lang,
    ) {
        let cache = &mut self.preflight;
        if let Some(rx) = &cache.pending {
            match rx.try_recv() {
                Ok(result) => cache.result = Some(result),
                Err(mpsc::TryRecvError::Disconnected) => {
                    cache.result = Some(Err(tr(
                        lang,
                        "Планирование штрихов прервано.",
                        "Planning worker stopped.",
                    )
                    .into()))
                }
                Err(mpsc::TryRecvError::Empty) => return,
            }
            cache.pending = None;
        }
        let is_touchup = self.preflight.is_touchup();
        if !self.is_prepared()
            || (!is_touchup && !self.solid && artwork.is_none())
            || self.rect_drag.is_some()
            || self.rotate_rx.is_some()
            || self.job.is_some()
        {
            self.preflight = Preflight::default();
            return;
        }
        let attached = self.attached.as_ref().unwrap();
        if self.selected_hwnd != Some(attached.target.hwnd()) {
            self.preflight = Preflight::default();
            return;
        }
        let view = View {
            generation,
            hwnd: attached.target.hwnd(),
            geometry: attached.geometry,
            editor: self.detected_editor,
            orbit: self.orbits_body(),
            masked: self.uses_body_mask(),
            solid: self.solid.then(|| self.fill_color()).flatten(),
            delay: self.delay,
            verify_slider: self.verify_brush_slider,
            tools: [self.bucket_tool, self.hard_brush_tool, self.brush_slot1],
            quality,
            radius,
            lang,
        };
        if self.preflight.inputs.as_ref().is_some_and(|inputs| {
            inputs.view == view
                && inputs.profile == self.profile
                && match (&inputs.mask, &self.body_mask) {
                    (None, None) => true,
                    (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                    _ => false,
                }
        }) {
            return;
        }
        self.preflight.inputs = Some(Inputs {
            view,
            profile: self.profile.clone(),
            mask: self.body_mask.clone(),
        });
        self.preflight.result = None;
        let artwork = self.preflight.touchup.clone().or(artwork);
        let config = match self.make_config(artwork, quality, radius, is_touchup, lang) {
            Ok(config) => config,
            Err(error) => {
                self.preflight.result = Some(Err(error));
                return;
            }
        };
        let blocker = self.calibration_issue(lang, config.brush, config.overlap);
        let frame = config
            .editor
            .map(|_| (Arc::clone(&attached.capture), self.profile.ink_opacity()));
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        let checkpoint = self.saved_checkpoint.clone();
        match thread::Builder::new()
            .name("paint-preflight".into())
            .spawn(move || {
                let _ = tx.send(Preview::build(
                    config,
                    checkpoint.as_deref(),
                    &ctx,
                    frame,
                    blocker,
                ));
                ctx.request_repaint();
            }) {
            Ok(_) => self.preflight.pending = Some(rx),
            Err(error) => self.preflight.result = Some(Err(error.to_string())),
        }
    }
}

// Orbit re-plans after moving the camera. Even a small plan for the
// captured view places no upper bound on the cost of the full run.
fn needs_confirmation(strokes: usize, seconds: f64, orbit: bool) -> bool {
    orbit || strokes >= 50_000 || seconds >= 600.0
}

impl Preview {
    pub(super) fn needs_confirmation(&self) -> bool {
        needs_confirmation(self.strokes, self.seconds, self.config.orbit.is_some())
    }

    pub(super) fn can_start(&self) -> bool {
        self.blocker.is_none() && (!self.needs_confirmation() || self.confirmed)
    }

    fn build(
        mut config: Config,
        checkpoint: Option<&PaintCheckpoint>,
        ctx: &egui::Context,
        frame: Option<(Arc<RgbaImage>, u8)>,
        blocker: Option<&'static str>,
    ) -> Result<Self, String> {
        let prepared = prepare_view(&config, frame.as_ref().map(|(image, _)| image.as_ref()))?;
        let plan = &prepared.plan;
        let mut colors = std::collections::HashSet::new();
        colors.extend(plan.strokes.iter().map(|s| s.color));
        let timing = plan_timing(&config, prepared.mapping.pitch());
        let seconds = execution::estimate_paint_seconds(plan, timing);
        let strokes = plan.strokes.len();
        let compatible = checkpoint.is_some_and(|cp| {
            config.checkpoint_target.as_ref().is_some_and(|target| {
                compatible_plan(&prepared, cp, target, config.artwork_sig, config.canvas)
            })
        });
        let simulation = frame.map(|(image, opacity)| {
            simulation::Simulation::build(ctx, &config, &prepared, &image, opacity)
        });
        config.prepared = Some(prepared);
        Ok(Self {
            config,
            simulation,
            blocker,
            strokes,
            colors: colors.len(),
            seconds,
            compatible,
            confirmed: false,
        })
    }
}

fn compatible_plan(
    prepared: &Prepared,
    cp: &PaintCheckpoint,
    target: &CheckpointTarget,
    artwork_sig: u64,
    canvas: Canvas,
) -> bool {
    &cp.target == target
        && cp.artwork_sig == artwork_sig
        && cp.canvas_first == canvas.first
        && cp.canvas_last == canvas.last
        && cp.brush_diameter == prepared.mapping.pitch()
        && cp.brush_range
            == prepared
                .brush_range
                .map(|r| [r.min_diameter_px, r.max_diameter_px])
        && prepared
            .swatches
            .iter()
            .map(|s| (s.point, s.color))
            .eq(cp.swatches.iter().map(|s| (s.point, s.color)))
        && prepared.plan.brush_shape == cp.brush_shape
        && prepared.plan.strokes == cp.plan.strokes
        && prepared.plan.preview() == cp.plan.preview()
}

pub(in crate::studio) fn plan_timing(config: &Config, pitch: u32) -> execution::PaintTiming {
    let mut timing = paint_timing(config.speed_preset, pitch, config.bucket_prefill);
    timing.delay_ms = config.delay.as_secs_f64() * 1000.0;
    timing.brush_on_color_change = config.verify_brush_slider;
    if config.picker.is_some() {
        timing.swatch_ms += 1000.0;
    }
    if config.use_line_tool && config.editor.is_some() && config.speed_preset == SpeedPreset::Safe {
        timing.step_px = u32::MAX;
        timing.drag_ms = 54.0;
    }
    if config.brush_slider.is_none() {
        timing.brush_ms = if config.brush_points[0].is_some() {
            timing.swatch_ms
        } else {
            0.0
        };
    }
    if config.select_hard_brush {
        timing.initial_ms += timing.swatch_ms;
    }
    timing
}

pub(super) fn paint_timing(
    preset: SpeedPreset,
    pitch_px: u32,
    bucket: bool,
) -> execution::PaintTiming {
    let t = preset.timing_ms();
    execution::PaintTiming {
        pitch_px,
        step_px: t.step_px,
        step_ms: t.stroke_step_ms,
        drag_ms: t.stroke_overhead_ms,
        dot_ms: t.move_delay_ms + t.click_dwell_ms,
        swatch_ms: t.ui_click_ms,
        brush_ms: t.slider_set_ms,
        brush_on_color_change: false,
        initial_ms: if bucket { t.ui_click_ms * 4.0 } else { 0.0 },
        delay_ms: 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn high_cost_or_unknown_total_requires_confirmation() {
        assert!(!needs_confirmation(49_999, 599.9, false));
        assert!(needs_confirmation(50_000, 30.0, false));
        assert!(needs_confirmation(187_475, 30.0, false));
        assert!(needs_confirmation(100, 600.0, false));
        assert!(needs_confirmation(100, 1.0, true));
    }

    #[test]
    fn checkpoint_requires_matching_window_artwork_canvas_palette_and_plan() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("wipeink_checkpoint.json");
        let target = CheckpointTarget {
            origin: [0, 0],
            size: [800, 600],
            dpi: 96,
            hwnd: 12,
            target_label: "Practice".into(),
            editor_mode: "manual".into(),
            brush_slider: None,
            hex_field: None,
            overlapping_disks: false,
            fixed_diameter: None,
            view_sig: Some(31),
        };
        let canvas = Canvas {
            first: [30, 30],
            last: [130, 130],
        };
        let color = [211, 34, 30];
        let swatches = [Swatch {
            color,
            point: [500, 60],
        }];
        let mut prepared =
            external::prepare(None, canvas, 2, &swatches, Mode::Solid(color), 0).unwrap();
        let sig = 37;
        let writer = PaintCheckpoint::begin_at(
            &path,
            target.clone(),
            sig,
            "Practice".into(),
            canvas,
            &prepared,
        )
        .unwrap();
        writer.save_progress(1, 150).unwrap();
        let cp = PaintCheckpoint::load_from(&path).unwrap().unwrap();
        let matches = |target: &CheckpointTarget, art, canvas| {
            compatible_plan(&prepared, &cp, target, art, canvas)
        };
        assert!(matches(&target, sig, canvas));
        assert!(!matches(&target, sig + 1, canvas));
        assert!(!matches(
            &target,
            sig,
            Canvas {
                first: [35, 30],
                ..canvas
            }
        ));
        for different in [
            CheckpointTarget {
                hwnd: 13,
                ..target.clone()
            },
            CheckpointTarget {
                origin: [20, 40],
                ..target.clone()
            },
            CheckpointTarget {
                size: [1024, 768],
                ..target.clone()
            },
            CheckpointTarget {
                dpi: 144,
                ..target.clone()
            },
            CheckpointTarget {
                editor_mode: "another".into(),
                ..target.clone()
            },
            CheckpointTarget {
                view_sig: Some(32),
                ..target.clone()
            },
            CheckpointTarget {
                fixed_diameter: Some(4),
                ..target.clone()
            },
            CheckpointTarget {
                brush_slider: Some([[410, 20], [510, 20]]),
                ..target.clone()
            },
        ] {
            assert!(!matches(&different, sig, canvas));
        }
        prepared.swatches[0].point[0] += 1;
        assert!(!compatible_plan(&prepared, &cp, &target, sig, canvas));
        prepared.swatches[0] = swatches[0];
        Arc::get_mut(&mut prepared.plan).unwrap().strokes.swap(0, 1);
        assert!(!compatible_plan(&prepared, &cp, &target, sig, canvas));
        let blank = RgbaImage::new(50, 50);
        let report = vision::find_missed_pixels(cp.plan.preview(), &blank, None);
        assert_eq!(report.missed_pixels, 2500);
        assert_eq!(report.coverage, 0.0);
    }

    #[test]
    fn signature_detects_a_single_unsampled_pixel_change() {
        let mut art = RgbaImage::new(256, 256);
        let sig = artwork_signature(&art);
        art.put_pixel(1, 0, Rgba([0, 0, 0, 255]));
        assert_ne!(artwork_signature(&art), sig);
    }
}
