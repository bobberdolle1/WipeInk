//! A foreground Rust HWND can outlive the editor inside it.
mod indicator;
use super::{Config, Duration, EditorKind, Geometry, Instant, Point, RgbaImage, Swatch, vision};
use crate::external_win::TargetKind;

const MISSING: &str = "Rust editor missing or changed. Input halted. Check the palette and Size slider before resuming.";
const UNREADABLE: &str = "Cannot read the Rust editor. Input halted. Uncover the game and check the editor before resuming.";
const MOVED: &str = "The calibrated window moved, resized, or changed DPI. Review the calibration.";
const STALE: &str = "Rust editor capture is too old. Check window responsiveness before resuming.";
const WRONG_COLOR: &str = "Cannot confirm the selected color. Check for one selection frame on the requested swatch and recapture the palette if needed.";
const WRONG_BRUSH: &str = "Cannot confirm hard brush #3. Check for one selection frame on slot #3 and recapture the brush row if needed.";
const WRONG_SQUARE_BRUSH: &str = "Cannot confirm square brush #4. Check for one selection frame on slot #4 and recapture the brush row if needed.";

const MAX_AGE: Duration = Duration::from_millis(250);
const MAX_STROKES: usize = 16;

#[derive(Clone, Copy)]
pub(super) enum Selection {
    Editor,
    Brush,
    Bucket(Swatch),
    Stroke(Swatch),
}

#[derive(Default)]
pub(super) struct Watchdog {
    pub(super) swatch: Option<Swatch>,
    checked: Option<Instant>,
    strokes: usize,
}

impl Watchdog {
    pub(super) fn refresh(
        &mut self,
        verify: impl FnOnce() -> Result<(), String>,
    ) -> Result<(), String> {
        self.checked = None;
        let captured = Instant::now();
        verify()?;
        self.checked = Some(captured);
        self.strokes = 0;
        Ok(())
    }

    pub(super) fn poll(
        &mut self,
        now: Instant,
        verify: impl FnOnce() -> Result<(), String>,
    ) -> Result<(), String> {
        if self.strokes >= MAX_STROKES
            || self
                .checked
                .is_none_or(|last| now.saturating_duration_since(last) >= MAX_AGE)
        {
            self.refresh(verify)?;
        }
        Ok(())
    }

    pub(super) fn before_stroke(
        &mut self,
        now: Instant,
        tools_changed: bool,
        verify: impl FnOnce() -> Result<(), String>,
    ) -> Result<(), String> {
        if tools_changed {
            self.refresh(verify)?;
        } else {
            self.poll(now, verify)?;
        }
        self.strokes += 1;
        Ok(())
    }
}

pub(super) fn verify(config: &Config, selection: Selection) -> Result<(), String> {
    if config.target.kind() == TargetKind::Rust || config.orbit.is_some() {
        capture_editor(config, selection)?;
    }
    Ok(())
}

/// A captured Unity frame can still show the previous swatch just after a click.
/// Wait only for this transition, without clicking again or accepting a stale frame.
pub(super) fn after_selection(
    changed: bool,
    mut verify: impl FnMut() -> Result<(), String>,
) -> Result<(), String> {
    let start = Instant::now();
    loop {
        match verify() {
            Err(error) if changed && error == WRONG_COLOR && start.elapsed() < MAX_AGE => {
                std::thread::sleep(Duration::from_millis(16));
            }
            result => return result,
        }
    }
}

pub(super) fn ensure_fresh(captured: Instant) -> Result<(), String> {
    if captured.elapsed() >= MAX_AGE {
        return Err(STALE.into());
    }
    Ok(())
}

pub(super) fn capture_editor(config: &Config, selection: Selection) -> Result<RgbaImage, String> {
    config.target.ready(config.geometry)?;
    let editor = config.editor.ok_or(MISSING)?;
    if config.orbit.is_some() && editor != EditorKind::TattooChair {
        return Err(MISSING.into());
    }
    let square_brush = editor == EditorKind::SignEditor && config.use_square_brush;
    let wrong_brush = if square_brush {
        WRONG_SQUARE_BRUSH
    } else {
        WRONG_BRUSH
    };
    let anchors = Anchors {
        geometry: config.geometry,
        editor,
        swatches: &config.swatches,
        slider: config.brush_slider.ok_or(MISSING)?,
        bucket: config.bucket_tool.filter(|_| config.bucket_prefill),
        hard_brush: if config.select_hard_brush || editor == EditorKind::SignEditor {
            Some(config.hard_brush_tool.ok_or(wrong_brush)?)
        } else {
            None
        },
        square_brush,
    };
    let captured = Instant::now();
    let frame = anchors.validate(config.target.capture_client_with_geometry(), selection)?;
    // Focus, the window identity and DPI can change during capture/detection.
    config.target.ready(config.geometry)?;
    ensure_fresh(captured)?;
    Ok(frame)
}

struct Anchors<'a> {
    geometry: Geometry,
    editor: EditorKind,
    swatches: &'a [Swatch],
    slider: [Point; 2],
    bucket: Option<Point>,
    hard_brush: Option<Point>,
    pub square_brush: bool,
}

impl Anchors<'_> {
    fn validate(
        &self,
        capture: Result<(Geometry, RgbaImage), String>,
        selection: Selection,
    ) -> Result<RgbaImage, String> {
        let (geometry, frame) = capture.map_err(|_| UNREADABLE)?;
        if geometry != self.geometry {
            return Err(MOVED.into());
        }
        if [frame.width(), frame.height()] != geometry.size {
            return Err(UNREADABLE.into());
        }
        let rows = match self.editor {
            EditorKind::TattooChair => 8,
            EditorKind::SignEditor => 16,
        };
        // Reject stale, incomplete and manual single-color calibrations. Compare
        // the actual click points too, not just colors somewhere in the frame.
        if self.swatches.len() != usize::from(rows) * 4
            || !self.swatches.iter().all(|swatch| {
                let [x, y] = std::array::from_fn(|i| swatch.point[i].abs_diff(geometry.origin[i]));
                geometry.contains(swatch.point)
                    && frame.get_pixel_checked(x, y).is_some_and(|p| {
                        p[3] >= 224 && (0..3).all(|c| p[c].abs_diff(swatch.color[c]) <= 35)
                    })
            })
        {
            return Err(MISSING.into());
        }

        let layout = vision::detect_editor_layout(&frame).ok_or(MISSING)?;
        let grid = &layout.palette.detection.grid.calibration;
        let track = layout.slider.ok_or(MISSING)?;
        let aligned = |point: Point, observed: vision::Point| {
            let local = [observed.x.round() as i32, observed.y.round() as i32];
            geometry.contains(point)
                && (0..2).all(|i| (point[i] - geometry.origin[i]).abs_diff(local[i]) <= 3)
        };
        let tool_matches = |expected: Option<Point>, actual: Option<vision::PixelPoint>| {
            expected.is_none_or(|p| actual.is_some_and(|a| aligned(p, a.to_point())))
        };
        if layout.editor_kind != self.editor
            || layout.palette.detection.ambiguous
            || grid.columns != 4
            || grid.rows != rows
            || layout.palette.swatches.len() != self.swatches.len()
            || !layout
                .palette
                .swatches
                .iter()
                .zip(self.swatches)
                .all(|(live, saved)| aligned(saved.point, live.center))
            || !aligned(self.slider[0], track.track_start)
            || !aligned(self.slider[1], track.track_end)
            || !tool_matches(self.bucket, layout.bucket_tool)
        {
            return Err(MISSING.into());
        }
        let square_brush = self.editor == EditorKind::SignEditor && self.square_brush;
        let wrong_brush = if square_brush {
            WRONG_SQUARE_BRUSH
        } else {
            WRONG_BRUSH
        };
        if !tool_matches(self.hard_brush, layout.hard_brush_tool) {
            return Err(wrong_brush.into());
        }
        if square_brush
            && let (Some(third), Some(pitch), Some(expected_third)) =
                (layout.hard_brush_tool, layout.brush_pitch, self.hard_brush)
        {
            let expected_slot4 = [expected_third[0] + pitch.round() as i32, expected_third[1]];
            let observed_slot4 = vision::Point {
                x: third.x as f32 + pitch,
                y: third.y as f32,
            };
            if !aligned(expected_slot4, observed_slot4) {
                return Err(WRONG_SQUARE_BRUSH.into());
            }
        }
        self.check_selection(
            &frame,
            layout.hard_brush_tool.zip(layout.brush_pitch),
            selection,
        )?;
        Ok(frame)
    }

    fn check_selection(
        &self,
        frame: &RgbaImage,
        brush_row: Option<(vision::PixelPoint, f32)>,
        selection: Selection,
    ) -> Result<(), String> {
        let square_brush = self.editor == EditorKind::SignEditor && self.square_brush;
        let wrong_brush = if square_brush {
            WRONG_SQUARE_BRUSH
        } else {
            WRONG_BRUSH
        };
        if matches!(selection, Selection::Brush | Selection::Stroke(_))
            && (self.hard_brush.is_some() || self.editor == EditorKind::SignEditor)
        {
            let (third, pitch) = brush_row.ok_or(wrong_brush)?;
            let active = if square_brush {
                indicator::square_brush(frame, third, pitch)
            } else {
                indicator::hard_brush(frame, third, pitch)
            };
            if !active {
                return Err(wrong_brush.into());
            }
        }
        if let Selection::Stroke(swatch) | Selection::Bucket(swatch) = selection
            && !indicator::swatch(frame, self.swatches, self.geometry.origin, swatch)
        {
            return Err(WRONG_COLOR.into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;
    use std::sync::Arc;
    use wipeink_core::{
        execution::{Execution, ExecutionState},
        plan::{Quality, Stroke, plan},
    };

    fn synthetic_editor(rows: u32) -> (Geometry, RgbaImage, Vec<Swatch>) {
        let geometry = Geometry {
            origin: [-1000, 20],
            size: [960, 660],
            dpi: 96,
        };
        let mut frame = RgbaImage::from_pixel(960, 660, Rgba([42, 41, 39, 255]));
        for y in [105, 133, 160] {
            for row in y..y + 8 {
                for x in 780..920 {
                    frame.put_pixel(x, row, Rgba([115, 148, 56, 255]));
                }
            }
        }
        let mut swatches = Vec::new();
        for r in 0..rows {
            for c in 0..4 {
                let x = 780 + 32 * c;
                let y = 225 + 26 * r;
                let color = [80 + 45 * c as u8, 65 + 12 * r as u8, 190 - 38 * c as u8];
                for row in y..y + 18 {
                    for col in x..x + 22 {
                        frame.put_pixel(col, row, Rgba([color[0], color[1], color[2], 255]));
                    }
                }
                swatches.push(Swatch {
                    point: [
                        geometry.origin[0] + x as i32 + 11,
                        geometry.origin[1] + y as i32 + 9,
                    ],
                    color,
                });
            }
        }
        (geometry, frame, swatches)
    }

    fn outline(frame: &mut RgbaImage, [x, y]: [u32; 2], [rx, ry]: [u32; 2]) {
        for row in y - ry..=y + ry {
            for col in x - rx..=x + rx {
                if col.abs_diff(x) == rx || row.abs_diff(y) == ry {
                    frame.put_pixel(col, row, Rgba([245, 245, 245, 255]));
                }
            }
        }
    }

    fn green_halo(frame: &mut RgbaImage, [cx, cy]: [u32; 2], radius: i32) {
        let inner = (radius * 2 / 3).max(3);
        for dy in -radius..=radius {
            for dx in -radius..=radius {
                let d2 = dx * dx + dy * dy;
                if d2 <= radius * radius {
                    let px = (cx as i32 + dx) as u32;
                    let py = (cy as i32 + dy) as u32;
                    let color = if d2 <= inner * inner {
                        Rgba([255, 255, 255, 255])
                    } else {
                        Rgba([115, 166, 69, 255])
                    };
                    frame.put_pixel(px, py, color);
                }
            }
        }
    }

    #[test]
    fn swatch_proof_is_unique_and_separate_from_the_color_sample() {
        let (geometry, mut frame, swatches) = synthetic_editor(8);
        let selected = swatches[0];
        let read =
            |image: &RgbaImage| indicator::swatch(image, &swatches, geometry.origin, selected);
        assert!(!read(&frame));
        outline(&mut frame, [791, 234], [13, 11]);
        assert!(read(&frame));
        assert!(!indicator::swatch(
            &frame,
            &swatches,
            geometry.origin,
            swatches[1]
        ));
        outline(&mut frame, [823, 234], [13, 11]);
        assert!(!read(&frame));
    }

    #[test]
    fn hard_brush_requires_the_third_green_halo_not_bright_icon_or_soft_slot() {
        let mut frame = RgbaImage::from_pixel(210, 80, Rgba([21, 21, 12, 255]));
        let third = vision::PixelPoint::new(75, 40);
        let read = |image: &RgbaImage| indicator::hard_brush(image, third, 25.0);
        for slot in 0..7 {
            for y in 35..=45 {
                for x in 20..=30 {
                    frame.put_pixel(x + slot * 25, y, Rgba([250, 250, 250, 255]));
                }
            }
        }
        assert!(!read(&frame));
        let mut square_only = frame.clone();
        outline(&mut square_only, [75, 40], [10, 10]);
        assert!(!read(&square_only));
        let mut soft = frame.clone();
        green_halo(&mut soft, [50, 40], 11);
        assert!(!read(&soft));
        green_halo(&mut frame, [75, 40], 11);
        assert!(read(&frame));
        green_halo(&mut frame, [50, 40], 11);
        assert!(!read(&frame));
    }

    #[test]
    fn sign_strokes_need_both_indicators_even_after_a_successful_tool_change() {
        let (geometry, mut frame, swatches) = synthetic_editor(16);
        let anchors = Anchors {
            geometry,
            editor: EditorKind::SignEditor,
            swatches: &swatches,
            slider: [[-219, 129], [-81, 129]],
            bucket: None,
            hard_brush: Some([-196, 94]),
            square_brush: false,
        };
        let row = Some((vision::PixelPoint::new(804, 74), 25.0));
        let stroke = Selection::Stroke(swatches[0]);
        assert_eq!(
            anchors
                .check_selection(&frame, row, Selection::Brush)
                .unwrap_err(),
            WRONG_BRUSH
        );
        green_halo(&mut frame, [804, 74], 11);
        anchors
            .check_selection(&frame, row, Selection::Brush)
            .unwrap();
        // Real Sign Editor 4x16 palette draws no outline, so intact swatches succeed.
        anchors.check_selection(&frame, row, stroke).unwrap();
        // Competing frame on a different swatch or occluded target swatch must reject.
        let mut occluded = frame.clone();
        for y in 225..243 {
            for x in 780..802 {
                occluded.put_pixel(x, y, Rgba([42, 41, 39, 255]));
            }
        }
        assert_eq!(
            anchors.check_selection(&occluded, row, stroke).unwrap_err(),
            WRONG_COLOR
        );
        let mut competing = frame.clone();
        outline(&mut competing, [823, 234], [13, 11]);
        assert_eq!(
            anchors
                .check_selection(&competing, row, stroke)
                .unwrap_err(),
            WRONG_COLOR
        );
        // Moving the green halo onto slot #2 must halt with WRONG_BRUSH.
        green_halo(&mut frame, [779, 74], 11);
        assert_eq!(
            anchors.check_selection(&frame, row, stroke).unwrap_err(),
            WRONG_BRUSH
        );
    }

    #[test]
    fn sign_square_brush_requires_slot4_halo_and_rejects_slot3() {
        let (geometry, mut frame, swatches) = synthetic_editor(16);
        let anchors = Anchors {
            geometry,
            editor: EditorKind::SignEditor,
            swatches: &swatches,
            slider: [[-219, 129], [-81, 129]],
            bucket: None,
            hard_brush: Some([-196, 94]),
            square_brush: true,
        };
        let row = Some((vision::PixelPoint::new(804, 74), 25.0));
        let stroke = Selection::Stroke(swatches[0]);

        let mut slot3_only = frame.clone();
        green_halo(&mut slot3_only, [804, 74], 11);
        assert_eq!(
            anchors
                .check_selection(&slot3_only, row, stroke)
                .unwrap_err(),
            WRONG_SQUARE_BRUSH
        );

        green_halo(&mut frame, [829, 74], 11);
        anchors
            .check_selection(&frame, row, Selection::Brush)
            .unwrap();
        anchors.check_selection(&frame, row, stroke).unwrap();
    }

    #[test]
    fn stale_capture_after_a_tool_change_cannot_authorize_the_first_stroke() {
        let mut job = execution();
        let mut watchdog = Watchdog::default();
        let now = Instant::now();
        watchdog.refresh(|| Ok(())).unwrap();
        job.tick(now, |_, brush, color| {
            watchdog.before_stroke(now, brush || color, || ensure_fresh(now - MAX_AGE))?;
            panic!("dispatched with a stale frame after changing tools")
        });
        assert_eq!(job.status().state, ExecutionState::Paused);
        assert_eq!(job.status().interruption_reason, Some(STALE));
        assert_eq!(job.cursor(), 0);
    }

    #[test]
    fn stale_color_blocks_bucket_and_pauses_each_attempt_before_acknowledgment() {
        let (geometry, frame, swatches) = synthetic_editor(8);
        let anchors = Anchors {
            geometry,
            editor: EditorKind::TattooChair,
            swatches: &swatches,
            slider: [[-219, 129], [-81, 129]],
            bucket: None,
            hard_brush: None,
            square_brush: false,
        };
        assert_eq!(
            anchors
                .validate(
                    Ok((geometry, frame.clone())),
                    Selection::Bucket(swatches[0])
                )
                .unwrap_err(),
            WRONG_COLOR
        );
        let mut job = execution();
        for attempt in 0..2 {
            if attempt != 0 {
                assert!(job.resume());
            }
            job.tick(Instant::now(), |_, _, _| {
                anchors.validate(
                    Ok((geometry, frame.clone())),
                    Selection::Stroke(swatches[0]),
                )?;
                panic!("dispatched a stroke without selection evidence")
            });
            assert_eq!(job.status().state, ExecutionState::Paused);
            assert_eq!(job.status().interruption_reason, Some(WRONG_COLOR));
            assert_eq!(job.cursor(), 0);
        }
    }

    fn execution() -> Execution {
        let mut plan = plan(&RgbaImage::new(1, 1), Quality::Balanced, 0).unwrap();
        plan.strokes = vec![
            Stroke {
                start: [0, 0],
                end: [0, 0],
                radius: 0,
                color: [80, 65, 190, 255],
            };
            MAX_STROKES + 2
        ];
        let mut execution = Execution::new(Arc::new(plan));
        execution.start();
        execution
    }

    #[test]
    fn lost_editor_pauses_at_the_next_unacknowledged_stroke_and_blocks_resume() {
        let (geometry, frame, swatches) = synthetic_editor(8);
        let anchors = Anchors {
            geometry,
            editor: EditorKind::TattooChair,
            swatches: &swatches,
            slider: [[-219, 129], [-81, 129]],
            bucket: None,
            hard_brush: None,
            square_brush: false,
        };
        let mut watchdog = Watchdog::default();
        let mut job = execution();
        let now = Instant::now();
        let mut sent = 0;
        // A tick can contain several callbacks. Keep time fixed so only the
        // stroke bound can detect the disappearance, even on a slow test host.
        while job.status().state == ExecutionState::Running {
            job.tick(now, |_, brush, color| {
                watchdog.before_stroke(now, brush || color, || {
                    let live = if sent == 0 {
                        frame.clone()
                    } else {
                        RgbaImage::new(960, 660)
                    };
                    anchors
                        .validate(Ok((geometry, live)), Selection::Editor)
                        .map(drop)
                })?;
                sent += 1;
                Ok(())
            });
        }
        assert_eq!(sent, MAX_STROKES);
        assert_eq!(job.cursor(), sent);
        assert_eq!(job.status().state, ExecutionState::Paused);
        assert_eq!(job.status().interruption_reason, Some(MISSING));

        let mut no_controls = frame.clone();
        for y in 105..168 {
            for x in 780..920 {
                no_controls.put_pixel(x, y, Rgba([42, 41, 39, 255]));
            }
        }
        let mut moved = geometry;
        moved.dpi += 24;
        for (capture, reason) in [
            (Ok((geometry, no_controls)), MISSING),
            (Ok((moved, frame)), MOVED),
            (Err("capture failed".into()), UNREADABLE),
        ] {
            assert!(job.resume());
            let mut capture = Some(capture);
            job.tick(now, |_, _, _| {
                watchdog.before_stroke(now, false, || {
                    anchors
                        .validate(capture.take().unwrap(), Selection::Editor)
                        .map(drop)
                })?;
                sent += 1;
                Ok(())
            });
            assert_eq!(job.status().state, ExecutionState::Paused);
            assert_eq!(job.status().interruption_reason, Some(reason));
            assert_eq!(job.cursor(), MAX_STROKES);
            assert_eq!(sent, MAX_STROKES);
        }
    }

    #[test]
    fn wrong_editor_or_expired_frame_cannot_authorize_even_one_more_stroke() {
        // Every saved click point and the slider still match, but the live
        // grid is a different editor with eight extra rows.
        let (geometry, frame, swatches) = synthetic_editor(16);
        let wrong_editor = Anchors {
            geometry,
            editor: EditorKind::TattooChair,
            swatches: &swatches[..32],
            slider: [[-219, 129], [-81, 129]],
            bucket: None,
            hard_brush: None,
            square_brush: false,
        };
        let mut job = execution();
        let mut watchdog = Watchdog::default();
        watchdog.refresh(|| Ok(())).unwrap();
        let expired = Instant::now() + MAX_AGE;
        let mut capture = Some((geometry, frame));
        job.tick(expired, |_, _, _| {
            watchdog.before_stroke(expired, false, || {
                wrong_editor
                    .validate(Ok(capture.take().unwrap()), Selection::Editor)
                    .map(drop)
            })?;
            panic!("sent input to a different editor")
        });
        assert_eq!(job.status().state, ExecutionState::Paused);
        assert_eq!(job.status().interruption_reason, Some(MISSING));
        assert_eq!(job.cursor(), 0);
    }

    #[test]
    fn real_rust_sign_and_tattoo_anchors_validate_and_halt_on_missing_editor() {
        let geometry = Geometry {
            origin: [0, 0],
            size: [1920, 1080],
            dpi: 96,
        };
        let mut sign = RgbaImage::from_pixel(1920, 1080, Rgba([56, 49, 41, 255]));
        for y in 0..1080 {
            for x in 1450..1920 {
                sign.put_pixel(x, y, Rgba([21, 21, 12, 255]));
            }
        }
        // Top bar Undo #3 at (348, 60) + 7 brush slots with faint #1 and green halo on #3.
        for i in 0..8_u32 {
            let x0 = 24 + i * 96;
            let bg = if i == 0 {
                Rgba([175, 55, 38, 255])
            } else {
                Rgba([113, 138, 67, 255])
            };
            for y in 24..96 {
                for x in x0..x0 + 72 {
                    sign.put_pixel(x, y, bg);
                }
            }
        }
        let brush_xs = [1560_i32, 1607, 1656, 1703, 1750, 1801, 1848];
        green_halo(&mut sign, [1656, 232], 21);
        for (idx, &cx) in brush_xs.iter().enumerate() {
            let color = if idx == 0 {
                Rgba([96, 96, 95, 255])
            } else {
                Rgba([255, 255, 255, 255])
            };
            for dy in -8_i32..=8 {
                for dx in -8_i32..=8 {
                    if dx * dx + dy * dy <= 64 {
                        sign.put_pixel((cx + dx) as u32, (232 + dy) as u32, color);
                    }
                }
            }
        }
        for y0 in [270_u32, 306, 342] {
            for y in y0..y0 + 28 {
                for x in 1648..1836 {
                    sign.put_pixel(x, y, Rgba([71, 83, 53, 255]));
                }
                for x in 1836..1895 {
                    sign.put_pixel(x, y, Rgba([64, 75, 50, 255]));
                }
            }
        }
        let mut sign_swatches = Vec::new();
        for r in 0..16_u32 {
            for c in 0..4_u32 {
                let color = [
                    (15 + c * 60 + r * 3) as u8,
                    (20 + r * 14) as u8,
                    (35 + c * 40 + r * 7) as u8,
                ];
                let sx = 1512 + c * 96;
                let sy = 470 + r * 27;
                for y in sy..sy + 25 {
                    for x in sx..sx + 93 {
                        sign.put_pixel(x, y, Rgba([color[0], color[1], color[2], 255]));
                    }
                }
                sign_swatches.push(Swatch {
                    point: [sx as i32 + 46, sy as i32 + 12],
                    color,
                });
            }
        }
        let layout = vision::detect_editor_layout(&sign).expect("real-signature Sign layout");
        assert_eq!(layout.undo_tool, Some(vision::PixelPoint::new(348, 60)));
        let track = layout.slider.unwrap();
        let hb = layout.hard_brush_tool.unwrap();
        let anchors = Anchors {
            geometry,
            editor: EditorKind::SignEditor,
            swatches: &sign_swatches,
            slider: [
                [
                    track.track_start.x.round() as i32,
                    track.track_start.y.round() as i32,
                ],
                [
                    track.track_end.x.round() as i32,
                    track.track_end.y.round() as i32,
                ],
            ],
            bucket: None,
            hard_brush: Some([hb.x as i32, hb.y as i32]),
            square_brush: false,
        };
        anchors
            .validate(Ok((geometry, sign)), Selection::Stroke(sign_swatches[0]))
            .unwrap();
        // Missing/closed editor must immediately halt with MISSING.
        let closed = RgbaImage::from_pixel(1920, 1080, Rgba([30, 30, 30, 255]));
        assert_eq!(
            anchors
                .validate(Ok((geometry, closed)), Selection::Editor)
                .unwrap_err(),
            MISSING
        );
    }
}
