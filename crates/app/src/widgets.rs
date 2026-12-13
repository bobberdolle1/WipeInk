use eframe::egui::{self, Color32, RichText, Stroke, Ui, Vec2};
use image::RgbaImage;

mod icons;
pub(crate) use icons::{Icon, draw_icon, icon_button};

pub(crate) const INK: Color32 = Color32::from_rgb(241, 238, 230);
pub(crate) const MUTED: Color32 = Color32::from_rgb(167, 168, 172);
pub(crate) const ACCENT: Color32 = Color32::from_rgb(245, 139, 86);
pub(crate) const LINE: Color32 = Color32::from_rgb(59, 59, 66);
pub(crate) const BASE: Color32 = Color32::from_rgb(21, 21, 24);
pub(crate) const SURFACE: Color32 = Color32::from_rgb(31, 31, 36);
pub(crate) const ERROR: Color32 = Color32::from_rgb(253, 127, 114);
pub(crate) const SUCCESS: Color32 = Color32::from_rgb(141, 196, 158);
pub(crate) const WARN: Color32 = Color32::from_rgb(245, 186, 86);

pub(crate) fn theme(ctx: &egui::Context) {
    install_cyrillic_font(ctx);
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BASE;
    visuals.window_fill = SURFACE;
    visuals.faint_bg_color = Color32::from_rgb(27, 27, 32);
    visuals.extreme_bg_color = BASE;
    visuals.override_text_color = Some(INK);
    visuals.hyperlink_color = ACCENT;
    visuals.selection.bg_fill = Color32::from_rgb(104, 57, 43);
    visuals.selection.stroke = Stroke::new(1.0, ACCENT);
    visuals.widgets.noninteractive.bg_fill = SURFACE;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
    visuals.widgets.inactive.bg_fill = Color32::from_rgb(42, 42, 49);
    visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(42, 42, 49);
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, LINE);
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(73, 52, 48);
    visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(73, 52, 48);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT);
    visuals.widgets.active.bg_fill = Color32::from_rgb(83, 53, 46);
    visuals.widgets.active.weak_bg_fill = Color32::from_rgb(83, 53, 46);
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, ACCENT);
    ctx.set_theme(egui::Theme::Dark);
    ctx.set_visuals(visuals);
    ctx.global_style_mut(|style| {
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(11.0, 6.0);
        style.spacing.interact_size.y = 32.0;
        style.animation_time = 0.14;
        style
            .text_styles
            .insert(egui::TextStyle::Heading, egui::FontId::proportional(20.0));
        style
            .text_styles
            .insert(egui::TextStyle::Body, egui::FontId::proportional(14.5));
        style
            .text_styles
            .insert(egui::TextStyle::Button, egui::FontId::proportional(14.0));
    });
}

pub(crate) fn eyebrow(ui: &mut Ui, label: &str) {
    ui.label(RichText::new(label).size(11.0).strong().color(ACCENT));
}

pub(crate) fn heading(ui: &mut Ui, kicker: &str, title: &str, note: &str) {
    eyebrow(ui, kicker);
    ui.label(
        RichText::new(title)
            .size(if ui.available_width() < 580.0 {
                24.0
            } else {
                30.0
            })
            .strong(),
    );
    ui.label(RichText::new(note).size(15.0).color(MUTED));
    ui.add_space(12.0);
}

pub(crate) fn action(ui: &mut Ui, label: &str) -> egui::Response {
    ui.add(egui::Button::new(RichText::new(label).strong().color(BASE)).fill(ACCENT))
}

pub(crate) fn card<R>(ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new()
        .fill(SURFACE)
        .stroke(Stroke::new(1.0, LINE))
        .corner_radius(10)
        .inner_margin(15)
        .show(ui, content)
        .inner
}

pub(crate) fn upload(ctx: &egui::Context, name: &str, image: &RgbaImage) -> egui::TextureHandle {
    ctx.load_texture(
        name,
        egui::ColorImage::from_rgba_unmultiplied(
            [image.width() as usize, image.height() as usize],
            image.as_raw(),
        ),
        egui::TextureOptions::LINEAR,
    )
}

pub(crate) fn preview(
    ui: &mut Ui,
    texture: Option<&egui::TextureHandle>,
    size: Vec2,
    empty: &str,
    sense: egui::Sense,
) -> (egui::Response, egui::Rect) {
    preview_over(ui, texture, None, size, empty, sense)
}

pub(crate) fn preview_over(
    ui: &mut Ui,
    texture: Option<&egui::TextureHandle>,
    surface: Option<&egui::TextureHandle>,
    size: Vec2,
    empty: &str,
    sense: egui::Sense,
) -> (egui::Response, egui::Rect) {
    let (frame, response) = ui.allocate_exact_size(size.max(egui::vec2(30.0, 30.0)), sense);
    let p = ui.painter_at(frame);
    p.rect_filled(frame, 7, BASE);
    let mut image_rect = frame.shrink(8.0);
    if let Some(texture) = texture {
        let natural = texture.resolution_vec2();
        let scale = (image_rect.width() / natural.x).min(image_rect.height() / natural.y);
        image_rect = egui::Rect::from_center_size(frame.center(), natural * scale);
        let uv = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
        if let Some(surface) = surface {
            p.image(surface.id(), image_rect, uv, Color32::WHITE);
        } else {
            let tile = 14.0;
            let x_count = (image_rect.width() / tile).ceil() as usize;
            let y_count = (image_rect.height() / tile).ceil() as usize;
            p.rect_filled(image_rect, 0, Color32::from_rgb(72, 72, 77));
            for y in 0..y_count {
                for x in (y % 2..x_count).step_by(2) {
                    let rect = egui::Rect::from_min_size(
                        image_rect.min + egui::vec2(x as f32 * tile, y as f32 * tile),
                        egui::vec2(tile, tile),
                    );
                    p.rect_filled(
                        rect.intersect(image_rect),
                        0,
                        Color32::from_rgb(97, 96, 101),
                    );
                }
            }
        }
        p.image(texture.id(), image_rect, uv, Color32::WHITE);
    } else {
        p.text(
            frame.center(),
            egui::Align2::CENTER_CENTER,
            empty,
            egui::FontId::proportional(14.0),
            MUTED,
        );
    }
    (response, image_rect)
}

pub(crate) fn badge(ui: &mut Ui, label: &str, ok: bool) {
    let (bg, border, fg) = if ok {
        (
            Color32::from_rgb(33, 55, 43),
            Color32::from_rgb(76, 145, 102),
            SUCCESS,
        )
    } else {
        (
            Color32::from_rgb(64, 44, 30),
            Color32::from_rgb(164, 102, 58),
            WARN,
        )
    };
    // Reserve the entire chip before painting so horizontal_wrapped moves it
    // to the next row rather than wrapping its text in the leftover space.
    let text = ui
        .painter()
        .layout_no_wrap(label.to_owned(), egui::FontId::proportional(12.5), fg);
    let (rect, _) = ui.allocate_exact_size(text.size() + Vec2::new(18., 10.), egui::Sense::hover());
    ui.painter().rect(
        rect,
        6,
        bg,
        Stroke::new(1.0, border),
        egui::StrokeKind::Inside,
    );
    ui.painter().galley(rect.min + Vec2::new(9., 5.), text, fg);
}

fn install_cyrillic_font(ctx: &egui::Context) {
    #[cfg(windows)]
    {
        if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf") {
            let mut fonts = egui::FontDefinitions::default();
            fonts.font_data.insert(
                "segoe_ui".to_owned(),
                std::sync::Arc::new(egui::FontData::from_owned(bytes)),
            );
            if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
                family.insert(0, "segoe_ui".to_owned());
            }
            ctx.set_fonts(fonts);
            return;
        }
    }
    let _ = ctx;
}

pub(crate) fn logo(ui: &mut Ui, scale: f32) {
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(28.0 * scale, 32.0 * scale), egui::Sense::hover());
    let v = |x: f32, y: f32| rect.min + egui::vec2(x * scale, y * scale);
    ui.painter().add(egui::Shape::line(
        vec![
            v(2.0, 8.0),
            v(8.0, 24.0),
            v(14.0, 15.0),
            v(20.0, 24.0),
            v(26.0, 8.0),
        ],
        Stroke::new(3.0 * scale, ACCENT),
    ));
    ui.painter()
        .circle_filled(v(14.0, 6.0), 2.0 * scale, ACCENT);
}
