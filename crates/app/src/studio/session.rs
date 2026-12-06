use eframe::egui;

use super::{Studio, i18n::tr};
use crate::monitor::{RunState, Snapshot};

impl Studio {
    pub(super) fn monitor_ui(&mut self, ctx: &egui::Context) {
        if !self.monitor.open {
            return;
        }
        #[cfg(windows)]
        if self.external_monitor(ctx) {
            return;
        }
        let lang = self.prefs.lang;
        let snapshot = Snapshot {
            guidance: tr(
                lang,
                "Откройте вкладку «Нанесение», выберите окно Rust и нажмите СТАРТ.",
                "Open Paint, select the Rust window, and press START.",
            )
            .into(),
            state: RunState::Idle,
            ..Snapshot::default()
        };
        let _ = self.monitor.show(ctx, &snapshot);
    }
}
