//! A foreground Rust HWND can outlive the editor inside it.
mod indicator;
use super::{Config, Duration, EditorKind, Geometry, Instant, Point, RgbaImage, Swatch, vision};
use crate::external_win::TargetKind;
use std::sync::atomic::AtomicBool;

const MISSING: &str = "Rust editor missing or changed. Input halted. Check the palette and Size slider before resuming.";
const UNREADABLE: &str = "Cannot read the Rust editor. Input halted. Uncover the game and check the editor before resuming.";
const MOVED: &str = "The calibrated window moved, resized, or changed DPI. Review the calibration.";
const STALE: &str = "Rust editor capture is too old. Check window responsiveness before resuming.";
const WRONG_COLOR: &str = "Cannot confirm the selected color. Check for one selection frame on the requested swatch and recapture the palette if needed.";
const WRONG_BRUSH: &str = "Cannot confirm hard brush #3. Check for one selection frame on slot #3 and recapture the brush row if needed.";
const WRONG_SQUARE_BRUSH: &str = "Cannot confirm square brush #4. Check for one selection frame on slot #4 and recapture the brush row if needed.";

const WRONG_HEX: &str =
    "Rust did not confirm the requested HEX color. Check the picker and English keyboard layout.";
const HEX_FOCUS: &str = "The Rust HEX field is not selected. No color was typed.";

const MAX_AGE: Duration = Duration::from_millis(250);
const MAX_STROKES: usize = 16;

#[derive(Clone, Copy)]
pub(in crate::studio) enum Selection {
    Editor,
    Brush,
    SelectedText,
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
        let swatch = self.swatch.take();
        self.checked = None;
        self.strokes = 0;
        let captured = Instant::now();
        verify()?;
        self.swatch = swatch;
        self.checked = Some(captured);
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

/// Only type into a visibly selected game field, never the clipboard or game chat.
pub(super) fn enter_ink(config: &Config, ink: Swatch, stop: &AtomicBool) -> Result<(), String> {
    let picker = config.picker.ok_or(MISSING)?;
    let field = picker.inks.field;
    if config.target.kind() != TargetKind::Rust || field != ink.point {
        return Err(MISSING.into());
    }
    let target = &config.target;
    let geometry = config.geometry;
    target.require_english_keyboard()?;
    verify(config, Selection::Brush)?;
    target.click_ui(geometry, field, stop)?;
    target.send_hotkey(geometry, true, false, 0x1e, stop)?; // Ctrl+A
    verify(config, Selection::SelectedText)?;
    // Physical keys 0-9, A-F on the English layout.
    const SCANS: [u16; 16] = [
        0x0b, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x1e, 0x30, 0x2e, 0x20, 0x12,
        0x21,
    ];
    for byte in ink.color {
        for nibble in [byte >> 4, byte & 15] {
            target.send_hotkey(geometry, false, false, SCANS[nibble as usize], stop)?;
        }
    }
    // Enter also opens global chat on some Rust clients. Blur the input on the
    // inert preview instead, then verify the committed color before any stroke.
    target.click_ui(geometry, picker.sample, stop)?;
    after_selection(true, || verify(config, Selection::Stroke(ink)))
}

/// Unity fades between the old and new green halos. During that animation
/// neither brush can be confirmed. Observe fresh frames without clicking again.
pub(super) fn after_brush_click(config: &Config) -> Result<(), String> {
    wait_for_indicator(
        || verify(config, Selection::Brush),
        |error| matches!(error, WRONG_BRUSH | WRONG_SQUARE_BRUSH),
    )
}

pub(super) fn after_selection(
    changed: bool,
    verify: impl FnMut() -> Result<(), String>,
) -> Result<(), String> {
    wait_for_indicator(verify, |error| {
        changed && matches!(error, WRONG_COLOR | WRONG_HEX)
    })
}

fn wait_for_indicator(
    mut verify: impl FnMut() -> Result<(), String>,
    transitioning: impl Fn(&str) -> bool,
) -> Result<(), String> {
    let start = Instant::now();
    loop {
        match verify() {
            Err(error) if transitioning(&error) && start.elapsed() < MAX_AGE => {
                std::thread::sleep(Duration::from_millis(16));
            }
            result => return result,
        }
    }
}

fn ensure_fresh(captured: Instant) -> Result<(), String> {
    if captured.elapsed() >= MAX_AGE {
        return Err(STALE.into());
    }
    Ok(())
}

// DXGI device setup or a GPU stall can consume the whole first frame budget.
// Discard that observation, never replay input. Only a second independently
// checked, in-budget frame may authorize input. All other errors are final.
fn fresh_observation<T>(
    mut observe: impl FnMut() -> Result<(Instant, T), String>,
) -> Result<T, String> {
    let (captured, frame) = observe()?;
    if captured.elapsed() < MAX_AGE {
        return Ok(frame);
    }
    drop(frame);
    let (captured, frame) = observe()?;
    ensure_fresh(captured)?;
    Ok(frame)
}

pub(super) fn capture_editor(config: &Config, selection: Selection) -> Result<RgbaImage, String> {
    capture_checked(config, selection, |_| Ok(()))
}

pub(super) fn capture_checked(
    config: &Config,
    selection: Selection,
    check_view: impl Fn(&RgbaImage) -> Result<(), String>,
) -> Result<RgbaImage, String> {
    let editor = config.editor.ok_or(MISSING)?;
    if config.orbit.is_some() && editor != EditorKind::TattooChair {
        return Err(MISSING.into());
    }
    let square_brush = if editor == EditorKind::SignEditor && config.use_square_brush {
        let [x, y] = config.hard_brush_tool.ok_or(WRONG_SQUARE_BRUSH)?;
        let pitch = config.brush_pitch.ok_or(WRONG_SQUARE_BRUSH)?;
        Some([x.saturating_add(pitch.round() as i32), y])
    } else {
        None
    };
    let wrong_brush = if square_brush.is_some() {
        WRONG_SQUARE_BRUSH
    } else {
        WRONG_BRUSH
    };
    let anchors = Anchors {
        geometry: config.geometry,
        editor,
        swatches: &config.swatches,
        hex_field: config.picker.map(|p| (p.inks.field, p.sample)),
        slider: config.brush_slider.ok_or(MISSING)?,
        bucket: config.bucket_tool.filter(|_| config.bucket_prefill),
        hard_brush: if config.select_hard_brush || editor == EditorKind::SignEditor {
            Some(config.hard_brush_tool.ok_or(wrong_brush)?)
        } else {
            None
        },
        square_brush,
    };
    anchors.capture(&config.target, selection, check_view)
}

pub(in crate::studio) struct Anchors<'a> {
    geometry: Geometry,
    editor: EditorKind,
    swatches: &'a [Swatch],
    hex_field: Option<(Point, Point)>,
    slider: [Point; 2],
    bucket: Option<Point>,
    hard_brush: Option<Point>,
    square_brush: Option<Point>,
}

impl<'a> Anchors<'a> {
    pub(in crate::studio) fn for_probe(
        geometry: Geometry,
        editor: EditorKind,
        swatches: &'a [Swatch],
        slider: [Point; 2],
        hard_brush: Option<Point>,
        square_brush: Option<Point>,
    ) -> Self {
        Self {
            geometry,
            editor,
            swatches,
            slider,
            hard_brush,
            square_brush,
            hex_field: None,
            bucket: None,
        }
    }

    pub(in crate::studio) fn capture(
        &self,
        target: &super::DesktopTarget,
        selection: Selection,
        check_view: impl Fn(&RgbaImage) -> Result<(), String>,
    ) -> Result<RgbaImage, String> {
        fresh_observation(|| {
            target.ready(self.geometry)?;
            let captured = Instant::now();
            let frame = self.validate(target.capture_client_with_geometry(), selection)?;
            check_view(&frame)?;
            // Focus, the window identity and DPI can change during capture/detection.
            target.ready(self.geometry)?;
            Ok((captured, frame))
        })
    }

    fn aligned(&self, point: Point, observed: vision::Point) -> bool {
        let local = [observed.x.round() as i32, observed.y.round() as i32];
        self.geometry.contains(point)
            && (0..2).all(|i| (point[i] - self.geometry.origin[i]).abs_diff(local[i]) <= 3)
    }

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
        if let Some((field, sample)) = self.hex_field {
            let live = vision::detect_sign_picker_controls(&frame).ok_or(MISSING)?;
            if self.editor != EditorKind::SignEditor
                || self.bucket.is_some()
                || geometry.client_to_screen(live.field.as_f32()) != field
                || geometry.client_to_screen(live.sample.as_f32()) != sample
                || !self.aligned(self.slider[0], live.slider.track_start)
                || !self.aligned(self.slider[1], live.slider.track_end)
                || !self.aligned(
                    self.hard_brush.ok_or(MISSING)?,
                    live.hard_brush_tool.to_point(),
                )
                || matches!(selection, Selection::Bucket(_))
            {
                return Err(MISSING.into());
            }
            self.check_selection(
                &frame,
                Some((live.hard_brush_tool, live.brush_pitch)),
                if matches!(selection, Selection::Editor) {
                    Selection::Editor
                } else {
                    Selection::Brush
                },
            )?;
            if matches!(selection, Selection::SelectedText) && !live.text_selected {
                return Err(HEX_FOCUS.into());
            }
            if let Selection::Stroke(ink) = selection
                && (live.text_selected
                    || ink.point != field
                    || (0..3).any(|i| {
                        live.color[i].abs_diff(ink.color[i]) > u8::from(!live.tone_mapped)
                    }))
            {
                return Err(WRONG_HEX.into());
            }
            return Ok(frame);
        }
        if matches!(selection, Selection::SelectedText) {
            return Err(HEX_FOCUS.into());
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
        let tool_matches = |expected: Option<Point>, actual: Option<vision::PixelPoint>| {
            expected.is_none_or(|p| actual.is_some_and(|a| self.aligned(p, a.to_point())))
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
                .all(|(live, saved)| self.aligned(saved.point, live.center))
            || !self.aligned(self.slider[0], track.track_start)
            || !self.aligned(self.slider[1], track.track_end)
            || !tool_matches(self.bucket, layout.bucket_tool)
        {
            return Err(MISSING.into());
        }
        if !tool_matches(self.hard_brush, layout.hard_brush_tool) {
            return Err(if self.square_brush.is_some() {
                WRONG_SQUARE_BRUSH.into()
            } else {
                WRONG_BRUSH.into()
            });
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
        // Check the calibrated click before selection, too. The third slot
        // can stay fixed while a changed pitch moves the fourth slot.
        let wrong_brush = if let Some(expected) = self.square_brush {
            let (third, pitch) = brush_row.ok_or(WRONG_SQUARE_BRUSH)?;
            let observed = vision::Point {
                x: third.x as f32 + pitch,
                y: third.y as f32,
            };
            if !self.aligned(expected, observed) {
                return Err(WRONG_SQUARE_BRUSH.into());
            }
            WRONG_SQUARE_BRUSH
        } else {
            WRONG_BRUSH
        };
        if matches!(selection, Selection::Brush | Selection::Stroke(_))
            && (self.hard_brush.is_some() || self.editor == EditorKind::SignEditor)
        {
            let (third, pitch) = brush_row.ok_or(wrong_brush)?;
            let active = if self.square_brush.is_some() {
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
    fn a_fading_brush_can_settle_but_an_unreadable_editor_halts_immediately() {
        let mut frames = [Err(WRONG_SQUARE_BRUSH.into()), Ok(())].into_iter();
        wait_for_indicator(|| frames.next().unwrap(), |e| e == WRONG_SQUARE_BRUSH).unwrap();
        let mut lost = [Err(WRONG_HEX.into()), Err(UNREADABLE.into()), Ok(())].into_iter();
        assert_eq!(
            after_selection(true, || lost.next().unwrap()).unwrap_err(),
            UNREADABLE
        );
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
            hex_field: None,
            square_brush: None,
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
            hex_field: None,
            square_brush: Some([-171, 94]),
        };
        let third = vision::PixelPoint::new(804, 74);
        let row = Some((third, 25.0));
        let stroke = Selection::Stroke(swatches[0]);

        for changed in [None, Some((third, 35.0))] {
            assert_eq!(
                anchors
                    .check_selection(&frame, changed, Selection::Editor)
                    .unwrap_err(),
                WRONG_SQUARE_BRUSH
            );
        }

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
    fn cold_capture_requires_a_new_complete_observation_and_never_retries_a_mismatch() {
        let expired = Instant::now() - MAX_AGE;
        let mut frames = [Ok((expired, 1)), Ok((Instant::now(), 2))].into_iter();
        assert_eq!(fresh_observation(|| frames.next().unwrap()).unwrap(), 2);
        let mut frames = [(expired, 1), (expired, 2)].into_iter();
        assert_eq!(
            fresh_observation(|| Ok(frames.next().unwrap())).unwrap_err(),
            STALE
        );
        for error in [MISSING, MOVED, UNREADABLE, WRONG_COLOR] {
            for cold in [false, true] {
                let mut frames = cold
                    .then_some(Ok((expired, 1)))
                    .into_iter()
                    .chain([Err(error.to_owned())]);
                assert_eq!(
                    fresh_observation(|| frames.next().unwrap()).unwrap_err(),
                    error
                );
            }
        }
    }

    #[test]
    fn stale_capture_after_a_tool_change_cannot_authorize_the_first_stroke() {
        let mut job = execution();
        let mut watchdog = Watchdog {
            swatch: Some(Swatch {
                point: [20, 40],
                color: [80, 65, 190],
            }),
            ..Watchdog::default()
        };
        let now = Instant::now();
        watchdog.refresh(|| Ok(())).unwrap();
        job.tick(now, |_, brush, color| {
            watchdog.before_stroke(now, brush || color, || ensure_fresh(now - MAX_AGE))?;
            panic!("dispatched with a stale frame after changing tools")
        });
        assert_eq!(job.status().state, ExecutionState::Paused);
        assert_eq!(job.status().interruption_reason, Some(STALE));
        assert_eq!(job.cursor(), 0);
        assert!(watchdog.swatch.is_none());

        assert!(job.resume());
        job.tick(now, |_, _, _| {
            watchdog.before_stroke(now, false, || Err(UNREADABLE.into()))?;
            panic!("reused the check from before the tool change")
        });
        assert_eq!(job.status().interruption_reason, Some(UNREADABLE));
        assert_eq!(job.cursor(), 0);
    }

    #[test]
    fn probe_must_reconfirm_the_chair_and_ink_between_test_marks() {
        let (geometry, mut frame, swatches) = synthetic_editor(8);
        let probe = Anchors::for_probe(
            geometry,
            EditorKind::TattooChair,
            &swatches,
            [[-219, 129], [-81, 129]],
            None,
            None,
        );
        let ink = Selection::Stroke(swatches[0]);
        outline(&mut frame, [791, 234], [13, 11]);
        let frame = probe.validate(Ok((geometry, frame)), ink).unwrap();
        assert_eq!(
            probe
                .validate(Ok((geometry, frame)), Selection::Stroke(swatches[1]))
                .unwrap_err(),
            WRONG_COLOR
        );
        let closed = RgbaImage::from_pixel(960, 660, Rgba([42, 41, 39, 255]));
        assert_eq!(
            probe.validate(Ok((geometry, closed)), ink).unwrap_err(),
            MISSING
        );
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
            hex_field: None,
            square_brush: None,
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
                offset_px: [0; 2],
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
            hex_field: None,
            square_brush: None,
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
            hex_field: None,
            square_brush: None,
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
            hex_field: None,
            square_brush: None,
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
