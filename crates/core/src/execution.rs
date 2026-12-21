//! Bounded replay of a plan through an acknowledging stroke dispatcher.

use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::plan::{Plan, Stroke};

const MAX_STROKES_PER_TICK: usize = 8;
const TICK_BUDGET: Duration = Duration::from_millis(4);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExecutionState {
    Ready,
    Running,
    Paused,
    Stopped,
    Completed,
}

impl ExecutionState {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Ready => "Ready",
            Self::Running => "Running",
            Self::Paused => "Paused",
            Self::Stopped => "Stopped",
            Self::Completed => "Completed",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ExecutionStatus<'a> {
    pub state: ExecutionState,
    pub completed_strokes: usize,
    pub total_strokes: usize,
    pub progress: f32,
    /// Color of the next unacknowledged stroke, not the current toolkit selection.
    pub active_color: Option<[u8; 4]>,
    /// Time spent running, excluding pauses.
    pub elapsed: Duration,
    pub estimated_remaining: Duration,
    pub interruption_reason: Option<&'a str>,
}

pub struct Execution {
    plan: Arc<Plan>,
    cursor: usize,
    state: ExecutionState,
    active_since: Option<Instant>,
    elapsed: Duration,
    dispatch_time: Duration,
    min_delay: Duration,
    /// Relative to `active_since`; also marks whether toolkit selection is known.
    last_ack_at: Option<Duration>,
    interruption_reason: Option<String>,
}

impl Execution {
    pub fn new(plan: Arc<Plan>) -> Self {
        Self {
            plan,
            cursor: 0,
            state: ExecutionState::Ready,
            active_since: None,
            elapsed: Duration::ZERO,
            dispatch_time: Duration::ZERO,
            min_delay: Duration::ZERO,
            last_ack_at: None,
            interruption_reason: None,
        }
    }

    /// Reconstructs an execution paused at a previously acknowledged stroke `cursor`
    /// with accumulated `elapsed_ms`. The next resumed stroke reselects both color
    /// and brush radius before replaying from `cursor`.
    pub fn from_checkpoint(plan: Arc<Plan>, cursor: usize, elapsed_ms: u64) -> Self {
        let clamped_cursor = cursor.min(plan.strokes.len());
        let state = if clamped_cursor >= plan.strokes.len() {
            ExecutionState::Completed
        } else {
            ExecutionState::Paused
        };
        let elapsed = Duration::from_millis(elapsed_ms);
        Self {
            plan,
            cursor: clamped_cursor,
            state,
            active_since: None,
            elapsed,
            dispatch_time: elapsed,
            min_delay: Duration::ZERO,
            last_ack_at: None,
            interruption_reason: None,
        }
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn total_strokes(&self) -> usize {
        self.plan.strokes.len()
    }

    /// Adds a nonblocking wait after each acknowledgment before sending the next stroke.
    pub fn set_min_delay(&mut self, delay: Duration) {
        self.min_delay = delay;
    }

    pub fn start(&mut self) -> bool {
        if self.state != ExecutionState::Ready {
            return false;
        }
        if self.plan.strokes.is_empty() {
            self.state = ExecutionState::Completed;
        } else {
            self.begin();
        }
        true
    }

    pub fn pause(&mut self) -> bool {
        self.pause_with_reason(None)
    }

    /// Pauses when the caller can no longer safely dispatch to its destination.
    pub fn interrupt(&mut self, reason: String) -> bool {
        self.pause_with_reason(Some(reason))
    }

    /// Allows the next tick to retry any unacknowledged stroke through the dispatcher.
    pub fn resume(&mut self) -> bool {
        if self.state != ExecutionState::Paused {
            return false;
        }
        self.begin();
        true
    }

    /// Permanently cancels an unfinished execution, even before its first start.
    pub fn stop(&mut self) -> bool {
        if self.is_finished() {
            return false;
        }
        let running_for = self
            .active_since
            .map_or(Duration::ZERO, |start| start.elapsed());
        self.halt(ExecutionState::Stopped, running_for);
        true
    }

    pub fn is_finished(&self) -> bool {
        matches!(
            self.state,
            ExecutionState::Stopped | ExecutionState::Completed
        )
    }

    pub fn status(&self) -> ExecutionStatus<'_> {
        self.status_at(Instant::now())
    }

    /// Sends due strokes in plan order, with a cap and a soft time budget between dispatches.
    ///
    /// The callback receives `(stroke, select_radius, select_color)`. It must validate its
    /// destination and return `Ok(())` only after successful dispatch and acknowledgment.
    /// An error pauses at the same stroke, which may have partially applied. A resumed run
    /// selects both tools again and replays the whole idempotent stroke.
    ///
    /// Returns the delay until another tick is due, or `None` when not running.
    pub fn tick(
        &mut self,
        now: Instant,
        send: impl FnMut(Stroke, bool, bool) -> Result<(), String>,
    ) -> Option<Duration> {
        self.tick_with_clock(now, send, Instant::now)
    }

    fn tick_with_clock(
        &mut self,
        now: Instant,
        mut send: impl FnMut(Stroke, bool, bool) -> Result<(), String>,
        mut clock: impl FnMut() -> Instant,
    ) -> Option<Duration> {
        let active_since = self.active_since?;
        let tick_started = clock();
        let active_time = now
            .max(tick_started)
            .saturating_duration_since(active_since);
        let wait = self.delay_at(active_time);
        if !wait.is_zero() {
            return Some(wait);
        }

        for _ in 0..MAX_STROKES_PER_TICK {
            let stroke = self.plan.strokes[self.cursor];
            let previous = self.last_ack_at.map(|_| self.plan.strokes[self.cursor - 1]);
            let select_radius = previous.is_none_or(|last| last.radius != stroke.radius);
            let select_color = previous.is_none_or(|last| last.color != stroke.color);
            let dispatch_started = clock();
            let result = send(stroke, select_radius, select_color);
            let acknowledged_at = clock();
            let tick_time = acknowledged_at.saturating_duration_since(tick_started);
            let running_for = active_time.saturating_add(tick_time);

            if let Err(reason) = result {
                self.interruption_reason = Some(reason);
                self.halt(ExecutionState::Paused, running_for);
                return None;
            }
            self.dispatch_time = self
                .dispatch_time
                .saturating_add(acknowledged_at.saturating_duration_since(dispatch_started));
            self.cursor += 1;
            if self.cursor == self.plan.strokes.len() {
                self.halt(ExecutionState::Completed, running_for);
                return None;
            }
            self.last_ack_at = Some(running_for);
            if !self.min_delay.is_zero() || tick_time >= TICK_BUDGET {
                break;
            }
        }

        Some(self.min_delay)
    }

    fn status_at(&self, now: Instant) -> ExecutionStatus<'_> {
        let total = self.plan.strokes.len();
        let remaining = total - self.cursor;
        let running_for = self
            .active_since
            .map_or(Duration::ZERO, |start| now.saturating_duration_since(start));
        let finished = self.is_finished();
        let estimated_remaining = if finished || remaining == 0 {
            Duration::ZERO
        } else {
            let dispatch = if self.cursor == 0 {
                self.plan.metrics.estimated_time
            } else if self.dispatch_time.is_zero() {
                self.plan
                    .metrics
                    .estimated_time
                    .mul_f64(remaining as f64 / total.max(1) as f64)
            } else {
                (self.dispatch_time / self.cursor as u32).saturating_mul(remaining as u32)
            };
            dispatch
                .saturating_add(self.min_delay.saturating_mul(remaining as u32 - 1))
                .saturating_add(self.delay_at(running_for))
        };
        ExecutionStatus {
            state: self.state,
            completed_strokes: self.cursor,
            total_strokes: total,
            progress: if total == 0 {
                if self.state == ExecutionState::Completed {
                    1.0
                } else {
                    0.0
                }
            } else {
                self.cursor as f32 / total as f32
            },
            active_color: if finished {
                None
            } else {
                self.plan
                    .strokes
                    .get(self.cursor)
                    .map(|stroke| stroke.color)
            },
            elapsed: self.elapsed.saturating_add(running_for),
            estimated_remaining,
            interruption_reason: self.interruption_reason.as_deref(),
        }
    }

    fn delay_at(&self, running_for: Duration) -> Duration {
        self.last_ack_at.map_or(Duration::ZERO, |at| {
            at.saturating_add(self.min_delay)
                .saturating_sub(running_for)
        })
    }

    fn begin(&mut self) {
        self.state = ExecutionState::Running;
        self.active_since = Some(Instant::now());
        self.interruption_reason = None;
    }

    fn pause_with_reason(&mut self, reason: Option<String>) -> bool {
        let Some(start) = self.active_since else {
            return false;
        };
        self.interruption_reason = reason;
        self.halt(ExecutionState::Paused, start.elapsed());
        true
    }

    fn halt(&mut self, state: ExecutionState, running_for: Duration) {
        self.elapsed = self.elapsed.saturating_add(running_for);
        self.active_since = None;
        self.last_ack_at = None;
        self.state = state;
    }
}

/// Physical pointer timing for a planned grid. All costs are in milliseconds.
#[derive(Clone, Copy, Debug)]
pub struct PaintTiming {
    pub pitch_px: u32,
    pub step_px: u32,
    pub step_ms: f64,
    pub drag_ms: f64,
    pub dot_ms: f64,
    pub swatch_ms: f64,
    pub brush_ms: f64,
    pub brush_on_color_change: bool,
    pub initial_ms: f64,
    pub delay_ms: f64,
}

impl PaintTiming {
    /// Cost of a contiguous range in its original plan, including tool changes
    /// at the boundary. Initial setup belongs to the first stroke only.
    pub fn range_seconds(self, plan: &Plan, range: std::ops::Range<usize>) -> f64 {
        let mut total = 0.0;
        for i in range {
            let stroke = plan.strokes[i];
            let previous = i.checked_sub(1).map(|p| plan.strokes[p]);
            total += if i == 0 {
                self.initial_ms
            } else {
                self.delay_ms
            };
            let color = previous.is_none_or(|last| last.color != stroke.color);
            if color {
                total += self.swatch_ms;
            }
            if previous.is_none_or(|last| last.radius != stroke.radius)
                || (color && self.brush_on_color_change)
            {
                total += self.brush_ms;
            }
            let length = stroke.start[0]
                .abs_diff(stroke.end[0])
                .max(stroke.start[1].abs_diff(stroke.end[1]));
            if length == 0 {
                total += self.dot_ms;
            } else {
                // The final movement is already covered by release dwell.
                let steps = (u64::from(length) * u64::from(self.pitch_px))
                    .div_ceil(u64::from(self.step_px.max(1)));
                total += self.drag_ms + steps.saturating_sub(1) as f64 * self.step_ms;
            }
        }
        total / 1000.0
    }
}

pub fn estimate_paint_seconds(plan: &Plan, timing: PaintTiming) -> f64 {
    timing.range_seconds(plan, 0..plan.strokes.len())
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use image::RgbaImage;

    use super::*;
    use crate::plan::{Quality, plan};

    const RED: [u8; 4] = [255, 0, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];

    fn stroke(x: u32, radius: u8, color: [u8; 4]) -> Stroke {
        Stroke {
            start: [x, 0],
            end: [x, 0],
            offset_px: [0; 2],
            radius,
            color,
        }
    }

    fn execution(strokes: Vec<Stroke>) -> Execution {
        let mut plan = plan(&RgbaImage::new(1, 1), Quality::Balanced, 0).unwrap();
        plan.strokes = strokes;
        Execution::new(Arc::new(plan))
    }

    fn tick_measured(
        execution: &mut Execution,
        now: Instant,
        dispatch_time: Duration,
        mut send: impl FnMut(Stroke, bool, bool) -> Result<(), String>,
    ) -> Option<Duration> {
        let clock = Cell::new(now);
        execution.tick_with_clock(
            now,
            |stroke, radius, color| {
                clock.set(clock.get() + dispatch_time);
                send(stroke, radius, color)
            },
            || clock.get(),
        )
    }

    #[test]
    fn requires_explicit_start_and_completes_an_empty_plan() {
        let mut empty = execution(vec![]);
        assert_eq!(empty.status().state, ExecutionState::Ready);
        assert_eq!(empty.status().progress, 0.0);
        assert_eq!(
            empty.tick(Instant::now(), |_, _, _| panic!("sent before start")),
            None
        );
        assert!(!empty.resume());
        assert!(empty.start());
        assert!(empty.is_finished());
        assert_eq!(empty.status().state, ExecutionState::Completed);
        assert_eq!(empty.status().progress, 1.0);
        assert!(!empty.start());
        assert_eq!(
            empty.tick(Instant::now(), |_, _, _| panic!("sent an empty plan")),
            None
        );
    }

    #[test]
    fn paces_from_acknowledgment_and_measures_dispatch_for_eta() {
        let mut execution = execution((0..3).map(|x| stroke(x, 0, RED)).collect());
        let delay = Duration::from_millis(10);
        let dispatch = Duration::from_millis(6);
        execution.set_min_delay(delay);
        assert!(execution.start());
        let start = execution.active_since.unwrap();
        let mut sent = Vec::new();
        let mut send = |stroke: Stroke, _, _| {
            sent.push(stroke.start[0]);
            Ok(())
        };

        assert_eq!(
            tick_measured(&mut execution, start, dispatch, &mut send),
            Some(delay)
        );
        let status = execution.status_at(start + dispatch);
        assert_eq!(status.completed_strokes, 1);
        assert_eq!(status.elapsed, dispatch);
        assert_eq!(status.estimated_remaining, delay * 2 + dispatch * 2);
        assert_eq!(
            tick_measured(&mut execution, start + delay, dispatch, &mut send),
            Some(dispatch),
        );
        let late = start + Duration::from_secs(30);
        assert_eq!(
            tick_measured(&mut execution, late, dispatch, &mut send),
            Some(delay)
        );
        assert_eq!(execution.status().completed_strokes, 2);
        assert_eq!(
            tick_measured(&mut execution, late + dispatch + delay, dispatch, &mut send),
            None,
        );
        assert_eq!(sent, [0, 1, 2]);
        let status = execution.status();
        assert_eq!(status.state, ExecutionState::Completed);
        assert_eq!(status.elapsed, late - start + dispatch * 2 + delay);
        assert_eq!(status.estimated_remaining, Duration::ZERO);
    }

    #[test]
    fn bounds_both_fast_batches_and_expensive_dispatches() {
        let total = 3 * MAX_STROKES_PER_TICK;
        let mut execution = execution((0..total as u32).map(|x| stroke(x, 0, RED)).collect());
        assert!(execution.start());
        let start = execution.active_since.unwrap();
        let mut next = 0;
        let mut send = |stroke: Stroke, _, _| {
            assert_eq!(stroke.start[0], next);
            next += 1;
            Ok(())
        };

        let slow = TICK_BUDGET * 2;
        assert_eq!(
            tick_measured(&mut execution, start, slow, &mut send),
            Some(Duration::ZERO)
        );
        assert_eq!(execution.status().completed_strokes, 1);
        let tick = start + Duration::from_secs(10);
        assert_eq!(
            tick_measured(&mut execution, tick, Duration::ZERO, &mut send),
            Some(Duration::ZERO)
        );
        assert_eq!(
            execution.status().completed_strokes,
            1 + MAX_STROKES_PER_TICK
        );
        assert_eq!(
            tick_measured(&mut execution, tick, Duration::ZERO, &mut send),
            Some(Duration::ZERO)
        );
        assert_eq!(
            tick_measured(&mut execution, tick, Duration::ZERO, &mut send),
            None
        );
        assert_eq!(next as usize, total);
    }

    #[test]
    fn selects_changed_tools_independently_and_reselects_both_after_pause() {
        let strokes = vec![
            stroke(0, 1, RED),
            stroke(1, 1, RED),
            stroke(2, 1, RED),
            stroke(3, 2, RED),
            stroke(4, 2, BLUE),
            stroke(5, 1, RED),
        ];
        let mut execution = execution(strokes);
        let delay = Duration::from_millis(10);
        execution.set_min_delay(delay);
        assert!(execution.start());
        let start = execution.active_since.unwrap();
        let mut selections = Vec::new();
        let mut send = |_, radius, color| {
            selections.push((radius, color));
            Ok(())
        };
        assert_eq!(
            tick_measured(&mut execution, start, Duration::ZERO, &mut send),
            Some(delay)
        );
        assert!(execution.pause());
        assert_eq!(execution.status().interruption_reason, None);
        assert_eq!(execution.status().completed_strokes, 1);
        assert_eq!(
            execution.tick(Instant::now(), |_, _, _| panic!("sent while paused")),
            None
        );
        assert!(execution.resume());
        let start = execution.active_since.unwrap();
        for step in 0..4 {
            assert_eq!(
                tick_measured(
                    &mut execution,
                    start + delay * step,
                    Duration::ZERO,
                    &mut send
                ),
                Some(delay)
            );
        }
        assert_eq!(
            tick_measured(&mut execution, start + delay * 4, Duration::ZERO, &mut send),
            None
        );
        assert_eq!(
            selections,
            [
                (true, true),
                (true, true),
                (false, false),
                (true, false),
                (false, true),
                (true, true)
            ]
        );
    }

    #[test]
    fn partial_dispatch_pauses_without_acknowledging_or_skipping_the_stroke() {
        let first = stroke(0, 0, RED);
        let second = stroke(1, 0, RED);
        let mut execution = execution(vec![first, second]);
        assert!(execution.start());
        let start = execution.active_since.unwrap();
        let mut pixels = [[0; 4]; 2];
        assert_eq!(
            tick_measured(&mut execution, start, Duration::ZERO, |stroke, _, _| {
                pixels[stroke.start[0] as usize] = stroke.color;
                if stroke == second {
                    Err("lost acknowledgment".into())
                } else {
                    Ok(())
                }
            }),
            None,
        );
        assert_eq!(pixels, [RED, RED]);
        let status = execution.status();
        assert_eq!(status.state, ExecutionState::Paused);
        assert_eq!(status.completed_strokes, 1);
        assert_eq!(status.progress, 0.5);
        assert_eq!(status.active_color, Some(RED));
        assert_eq!(status.interruption_reason, Some("lost acknowledgment"));
        assert_eq!(
            execution.tick(Instant::now(), |_, _, _| panic!("retried without resume")),
            None
        );

        assert!(execution.resume());
        assert_eq!(execution.status().interruption_reason, None);
        assert_eq!(
            execution.tick(Instant::now(), |stroke, radius, color| {
                assert_eq!(stroke, second);
                assert!(radius && color);
                pixels[stroke.start[0] as usize] = stroke.color;
                Ok(())
            }),
            None,
        );
        assert_eq!(pixels, [RED, RED]);
        assert_eq!(execution.status().state, ExecutionState::Completed);
        assert_eq!(execution.status().completed_strokes, 2);
    }

    #[test]
    fn stop_before_start_rejects_a_queued_start() {
        let mut job = execution(vec![stroke(0, 0, RED)]);
        assert!(job.stop());
        assert!(!job.start());
        assert!(!job.resume());
        assert_eq!(
            job.tick(Instant::now(), |_, _, _| panic!("sent after cancellation")),
            None
        );
        assert_eq!(job.status().state, ExecutionState::Stopped);
        assert_eq!(job.cursor(), 0);
    }

    #[test]
    fn stop_is_terminal_after_destination_loss() {
        let mut execution = execution(vec![stroke(0, 0, RED), stroke(1, 0, BLUE)]);
        execution.set_min_delay(Duration::from_secs(1));
        assert!(execution.start());
        assert_eq!(
            execution.tick(Instant::now(), |_, _, _| Ok(())),
            Some(Duration::from_secs(1))
        );
        assert!(execution.interrupt("destination hidden".into()));
        assert_eq!(
            execution.status().interruption_reason,
            Some("destination hidden")
        );
        assert!(execution.stop());
        assert!(execution.is_finished());
        assert!(!execution.resume());
        assert!(!execution.start());
        assert!(!execution.stop());
        assert_eq!(
            execution.tick(Instant::now(), |_, _, _| panic!("sent after stop")),
            None
        );
        let status = execution.status();
        assert_eq!(status.state, ExecutionState::Stopped);
        assert_eq!(status.completed_strokes, 1);
        assert_eq!(status.progress, 0.5);
        assert_eq!(status.active_color, None);
        assert_eq!(status.estimated_remaining, Duration::ZERO);
    }

    #[test]
    fn checkpoint_resumes_from_clamped_cursor_and_reselects_tools() {
        let strokes = vec![stroke(0, 1, RED), stroke(1, 1, RED), stroke(2, 2, BLUE)];
        let mut plan = plan(&RgbaImage::new(1, 1), Quality::Balanced, 0).unwrap();
        plan.strokes = strokes;
        let plan = Arc::new(plan);

        let mut resumed = Execution::from_checkpoint(Arc::clone(&plan), 1, 1500);
        assert_eq!(resumed.cursor(), 1);
        assert_eq!(resumed.total_strokes(), 3);
        let st = resumed.status();
        assert_eq!(st.state, ExecutionState::Paused);
        assert_eq!(st.completed_strokes, 1);
        assert_eq!(st.elapsed, Duration::from_millis(1500));
        assert!(resumed.resume());

        let mut replayed = Vec::new();
        assert_eq!(
            resumed.tick(Instant::now(), |s, sel_r, sel_c| {
                replayed.push((s.start[0], sel_r, sel_c));
                Ok(())
            }),
            None
        );
        assert_eq!(replayed, vec![(1, true, true), (2, true, true)]);
        assert_eq!(resumed.cursor(), 3);
        assert_eq!(resumed.status().state, ExecutionState::Completed);

        let clamped = Execution::from_checkpoint(plan, 999, 250);
        assert_eq!(clamped.cursor(), 3);
        assert!(clamped.is_finished());
        assert_eq!(clamped.status().state, ExecutionState::Completed);
        assert_eq!(clamped.status().progress, 1.0);
    }

    #[test]
    fn estimate_paint_seconds_accounts_for_points_switches_and_bucket() {
        let mut empty = plan(&RgbaImage::new(1, 1), Quality::Balanced, 0).unwrap();
        empty.strokes.clear();
        let mut timing = PaintTiming {
            pitch_px: 2,
            step_px: 8,
            step_ms: 5.0,
            drag_ms: 10.0,
            dot_ms: 15.0,
            swatch_ms: 100.0,
            brush_ms: 80.0,
            brush_on_color_change: false,
            initial_ms: 250.0,
            delay_ms: 7.0,
        };
        assert_eq!(estimate_paint_seconds(&empty, timing), 0.0);

        let mut p = empty;
        p.strokes = vec![
            Stroke {
                start: [0, 0],
                end: [0, 0],
                offset_px: [0; 2],
                radius: 1,
                color: RED,
            },
            Stroke {
                start: [0, 1],
                end: [16, 1],
                offset_px: [0; 2],
                radius: 1,
                color: RED,
            },
            Stroke {
                start: [0, 2],
                end: [0, 2],
                offset_px: [0; 2],
                radius: 2,
                color: BLUE,
            },
        ];
        // Two dots, one 32px drag with three intermediate steps, two waits.
        assert_eq!(estimate_paint_seconds(&p, timing), 0.679);
        assert_eq!(timing.range_seconds(&p, 1..2), 0.032);
        assert_eq!(timing.range_seconds(&p, 2..3), 0.202);
        timing.initial_ms = 0.0;
        timing.pitch_px = 1;
        assert_eq!(estimate_paint_seconds(&p, timing), 0.419);
        p.strokes[2].radius = 1;
        assert_eq!(estimate_paint_seconds(&p, timing), 0.339);
        timing.brush_on_color_change = true;
        assert_eq!(estimate_paint_seconds(&p, timing), 0.419);
    }
}
