#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(windows)]
mod external_hotkeys;
#[cfg(windows)]
mod external_win;
mod monitor;
#[cfg(windows)]
mod practice;
mod render;
mod state;
mod studio;
mod widgets;

use eframe::egui;

fn main() -> eframe::Result<()> {
    tracing_subscriber::fmt().with_target(false).init();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(concat!(
                "WipeInk ",
                env!("CARGO_PKG_VERSION"),
                " - Tattoo Studio"
            ))
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size([720.0, 500.0])
            .with_icon(monitor::window_icon()),
        ..Default::default()
    };
    eframe::run_native(
        "WipeInk - Tattoo Studio",
        options,
        Box::new(|cc| {
            widgets::theme(&cc.egui_ctx);
            let path = std::env::args_os().nth(1).map(std::path::PathBuf::from);
            Ok(Box::new(studio::Studio::new(cc.egui_ctx.clone(), path)))
        }),
    )
}
