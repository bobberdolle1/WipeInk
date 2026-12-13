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
    total: f64,
    priced: usize,
    done: f64,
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
            )
        });
        costs.remaining(&prepared.plan, status.completed_strokes, status.elapsed)
    }
}

impl Costs {
    fn new(timing: PaintTiming, plan: &Plan) -> Self {
        Self {
            timing,
            total: estimate_paint_seconds(plan, timing),
            priced: 0,
            done: 0.0,
        }
    }

    fn remaining(&mut self, plan: &Plan, sent: usize, elapsed: Duration) -> Duration {
        if sent == plan.strokes.len() {
            return Duration::ZERO;
        }
        // Price each acknowledged stroke only once, including a restored prefix.
        self.done += self.timing.range_seconds(plan, self.priced..sent);
        self.priced = sent;
        // One second of prior weight keeps the first tool click from dominating.
        let scale = if sent == 0 {
            1.0
        } else {
            (elapsed.as_secs_f64() + 1.0) / (self.done + 1.0)
        };
        Duration::from_secs_f64((self.total - self.done).max(0.0) * scale)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wipeink_core::plan::{Quality, Stroke, plan};

    #[test]
    fn slow_prefix_scales_remaining_tool_changes_without_charging_setup_twice() {
        let mut plan = plan(&image::RgbaImage::new(1, 1), Quality::Balanced, 0).unwrap();
        let dot = Stroke {
            start: [0, 0],
            end: [0, 0],
            radius: 0,
            color: [0, 0, 0, 255],
        };
        plan.strokes = vec![
            dot,
            dot,
            Stroke {
                color: [255; 4],
                ..dot
            },
        ];
        let timing = PaintTiming {
            pitch_px: 1,
            step_px: 1,
            step_ms: 0.0,
            drag_ms: 0.0,
            dot_ms: 100.0,
            swatch_ms: 900.0,
            brush_ms: 0.0,
            brush_on_color_change: false,
            initial_ms: 0.0,
            delay_ms: 0.0,
        };
        let mut costs = Costs::new(timing, &plan);
        assert_eq!(
            costs.remaining(&plan, 0, Duration::ZERO),
            Duration::from_millis(2100)
        );
        assert_eq!(
            costs.remaining(&plan, 1, Duration::from_secs(3)),
            Duration::from_millis(2200)
        );
        let elapsed = Duration::from_millis(3200);
        let estimate = costs.remaining(&plan, 2, elapsed);
        assert_eq!(estimate, Duration::from_secs(2));
        assert_eq!(
            Costs::new(timing, &plan).remaining(&plan, 2, elapsed),
            estimate
        );
        assert_eq!(
            costs.remaining(&plan, 3, Duration::from_secs(5)),
            Duration::ZERO
        );
    }
}
