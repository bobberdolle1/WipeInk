use std::time::Duration;

use wipeink_core::{
    execution::{ExecutionState, ExecutionStatus, PaintTiming, estimate_paint_seconds},
    external::Prepared,
    plan::Plan,
};

use super::Config;
use crate::studio::external_paint::preflight::plan_timing;

/// The unplanned remainder of an orbit cannot be priced. Keep the current
/// view's estimate in sync with preflight and scale it by observed throughput.
#[derive(Default)]
pub(super) struct ViewEta {
    current: Option<Costs>,
}

struct Costs {
    timing: PaintTiming,
    delay: f64,
    hard_brush: bool,
    remaining: f64,
    priced: usize,
    expected: f64,
    observed: f64,
    sampled_at: Duration,
    resume_setup: Option<f64>,
}

impl ViewEta {
    pub(super) fn remaining(
        &mut self,
        config: &Config,
        prepared: &Prepared,
        status: &ExecutionStatus<'_>,
    ) -> Duration {
        if matches!(
            status.state,
            ExecutionState::Completed | ExecutionState::Stopped
        ) {
            return Duration::ZERO;
        }
        let costs = self.current.get_or_insert_with(|| {
            Costs::new(
                plan_timing(config, prepared.mapping.pitch()),
                &prepared.plan,
                config.select_hard_brush && config.hard_brush_tool.is_some(),
            )
        });
        costs.remaining(
            &prepared.plan,
            status.completed_strokes,
            status.elapsed,
            status.state,
        )
    }
}

impl Costs {
    fn new(mut timing: PaintTiming, plan: &Plan, hard_brush: bool) -> Self {
        // Configured waits are fixed, not a measure of dispatch speed.
        let delay = timing.delay_ms / 1000.0;
        timing.delay_ms = 0.0;
        Self {
            timing,
            delay,
            hard_brush,
            remaining: estimate_paint_seconds(plan, timing),
            priced: 0,
            expected: 0.0,
            observed: 0.0,
            sampled_at: Duration::ZERO,
            resume_setup: None,
        }
    }

    fn remaining(
        &mut self,
        plan: &Plan,
        sent: usize,
        elapsed: Duration,
        state: ExecutionState,
    ) -> Duration {
        if sent == plan.strokes.len() {
            return Duration::ZERO;
        }
        // Only acknowledgments update throughput. Polling during a wait or
        // retrying a failed dispatch must not slow down the entire suffix.
        if sent > self.priced {
            let cost = self.timing.range_seconds(plan, self.priced..sent);
            let waits = self.waits_until(sent);
            let active = elapsed.saturating_sub(self.sampled_at).as_secs_f64();
            let setup = self.resume_setup.take().unwrap_or_default();
            if active > waits {
                self.observed += active - waits;
                self.expected += cost + setup;
            }
            self.remaining -= cost;
            self.priced = sent;
            self.sampled_at = elapsed;
        }
        if state == ExecutionState::Paused {
            self.sampled_at = elapsed;
            if sent > 0 && self.resume_setup.is_none() {
                self.resume_setup = Some(self.reselection_seconds(plan, sent));
            }
        }

        // One second of prior weight keeps the first tool click from dominating.
        let scale = (self.observed + 1.0) / (self.expected + 1.0);
        let work = self.remaining.max(0.0) + self.resume_setup.unwrap_or_default();
        let mut waits = self.waits_until(plan.strokes.len());
        if sent > 0 && self.resume_setup.is_none() {
            let since_ack = elapsed.saturating_sub(self.sampled_at).as_secs_f64();
            waits -= since_ack.min(self.delay);
        }
        Duration::from_secs_f64(work * scale + waits)
    }

    fn waits_until(&self, end: usize) -> f64 {
        // Execution clears the previous acknowledgment on pause.
        let immediate = self.priced == 0 || self.resume_setup.is_some();
        (end - self.priced - usize::from(immediate)) as f64 * self.delay
    }

    fn reselection_seconds(&self, plan: &Plan, sent: usize) -> f64 {
        // Resume selects both tools. Add only what the plan boundary omits,
        // plus the hard brush click, never the one-time bucket prefill.
        let previous = &plan.strokes[sent - 1];
        let next = &plan.strokes[sent];
        let same_color = previous.color == next.color;
        let mut ms = if self.hard_brush {
            self.timing.swatch_ms
        } else {
            0.0
        };
        if same_color {
            ms += self.timing.swatch_ms;
        }
        if previous.radius == next.radius && (same_color || !self.timing.brush_on_color_change) {
            ms += self.timing.brush_ms;
        }
        ms / 1000.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wipeink_core::execution::ExecutionState::{Paused, Running};
    use wipeink_core::plan::{Quality, Stroke, plan};

    const DOT: Stroke = Stroke {
        start: [0, 0],
        end: [0, 0],
        offset_px: [0; 2],
        radius: 0,
        color: [0, 0, 0, 255],
    };
    const WHITE: Stroke = Stroke {
        color: [255; 4],
        ..DOT
    };
    const TIMING: PaintTiming = PaintTiming {
        pitch_px: 1,
        step_px: 1,
        step_ms: 100.0,
        drag_ms: 100.0,
        dot_ms: 100.0,
        swatch_ms: 900.0,
        brush_ms: 0.0,
        brush_on_color_change: false,
        initial_ms: 0.0,
        delay_ms: 0.0,
    };

    fn with_strokes(strokes: Vec<Stroke>) -> Plan {
        let mut plan = plan(&image::RgbaImage::new(1, 1), Quality::Balanced, 0).unwrap();
        plan.strokes = strokes;
        plan
    }

    #[test]
    fn slow_prefix_scales_remaining_tool_changes_without_charging_setup_twice() {
        let plan = with_strokes(vec![DOT, DOT, WHITE]);
        let mut costs = Costs::new(TIMING, &plan, false);
        assert_eq!(
            costs.remaining(&plan, 0, Duration::ZERO, Running),
            Duration::from_millis(2100)
        );
        assert_eq!(
            costs.remaining(&plan, 1, Duration::from_secs(3), Running),
            Duration::from_millis(2200)
        );
        let elapsed = Duration::from_millis(3200);
        let estimate = costs.remaining(&plan, 2, elapsed, Running);
        assert_eq!(estimate, Duration::from_secs(2));
        assert_eq!(
            Costs::new(TIMING, &plan, false).remaining(&plan, 2, elapsed, Running),
            estimate
        );
        assert_eq!(
            costs.remaining(&plan, 3, Duration::from_secs(5), Running),
            Duration::ZERO
        );
    }

    #[test]
    fn fast_prefix_scales_long_line_and_late_swatches_but_not_waits() {
        let line = Stroke {
            end: [10, 0],
            ..DOT
        };
        let plan = with_strokes(vec![DOT, line, WHITE, DOT]);
        let timing = PaintTiming {
            initial_ms: 500.0,
            delay_ms: 800.0,
            ..TIMING
        };
        let mut costs = Costs::new(timing, &plan, false);
        let mut eta = |sent, ms| costs.remaining(&plan, sent, Duration::from_millis(ms), Running);
        // 0.7x dispatch cost: a ten-step line, two color changes, three fixed waits.
        assert_eq!(eta(1, 750), Duration::from_millis(4500));
        assert_eq!(eta(1, 1250), Duration::from_secs(4));
        assert_eq!(eta(2, 2250), Duration::from_secs(3));
        assert_eq!(eta(3, 3750), Duration::from_millis(1500));
    }

    #[test]
    fn pause_replaces_pending_wait_with_only_the_missing_tool_selections() {
        let plan = with_strokes(vec![DOT, DOT, WHITE, DOT]);
        let timing = PaintTiming {
            initial_ms: 1400.0,
            brush_ms: 200.0,
            brush_on_color_change: true,
            delay_ms: 500.0,
            ..TIMING
        };
        let mut costs = Costs::new(timing, &plan, true);
        let mut eta =
            |sent, ms, state| costs.remaining(&plan, sent, Duration::from_millis(ms), state);
        assert_eq!(eta(1, 2600, Running), Duration::from_secs(4));
        // A failed attempt consumed six active seconds but acknowledged nothing.
        let paused = eta(1, 8600, Paused);
        assert_eq!(paused, Duration::from_millis(5500));
        assert_eq!(eta(1, 8600, Paused), paused);
        assert_eq!(eta(1, 8600, Running), paused);
        assert_eq!(eta(2, 10700, Running), Duration::from_millis(3400));
        // At a color boundary the plan already includes the swatch and slider.
        assert_eq!(eta(2, 10700, Paused), Duration::from_millis(3800));
        assert_eq!(
            Costs::new(timing, &plan, true).remaining(
                &plan,
                1,
                Duration::from_millis(2600),
                Paused
            ),
            paused
        );
    }

    #[test]
    fn restored_prefix_without_elapsed_time_does_not_imply_instant_dispatch() {
        let plan = with_strokes(vec![DOT, WHITE, DOT, WHITE]);
        let mut costs = Costs::new(TIMING, &plan, false);
        assert_eq!(
            costs.remaining(&plan, 2, Duration::ZERO, Paused),
            Duration::from_secs(2)
        );
        assert_eq!(
            costs.remaining(&plan, 3, Duration::from_secs(2), Running),
            Duration::from_millis(1500)
        );
    }
}
