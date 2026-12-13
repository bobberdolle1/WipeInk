use eframe::egui::{self, Color32, Painter, Rect, Response, Stroke, StrokeKind, Ui, Vec2, vec2};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Icon {
    Home,
    Editor,
    Library,
    Paint,
    Projects,
    Settings,
    Help,
    Tattoo,
    Pattern,
    Picture,
    Text,
    Import,
    Paste,
    Save,
    Undo,
    Redo,
    Copy,
    Star,
    Search,
    Eye,
    Hidden,
    Lock,
    Unlock,
    Delete,
    Up,
    Down,
    Plus,
    Move,
    Scale,
    Compare,
    Close,
    Camera,
    Refresh,
    Fullscreen,
    Arrow,
}

pub(crate) fn icon_button(ui: &mut Ui, icon: Icon, tooltip: &str) -> Response {
    let response = ui.add_sized(
        Vec2::splat(32.0),
        egui::Button::new("").frame_when_inactive(false),
    );
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), tooltip));
    let color = ui.style().interact(&response).fg_stroke.color;
    draw_icon(
        ui.painter(),
        icon,
        Rect::from_center_size(response.rect.center(), Vec2::splat(19.0)),
        color,
    );
    response.on_hover_text(tooltip)
}

/// Line glyphs share a 24-point grid; no dependence on platform symbol fonts.
pub(crate) fn draw_icon(p: &Painter, icon: Icon, rect: Rect, color: Color32) {
    let unit = rect.width().min(rect.height()) / 24.0;
    let at = |x: i8, y: i8| rect.center() + vec2(f32::from(x) - 12., f32::from(y) - 12.) * unit;
    let stroke = Stroke::new((1.85 * unit).max(1.0), color);
    let line = |pts: &[(i8, i8)]| {
        for pair in pts.windows(2) {
            let [(x, y), (a, b)] = [pair[0], pair[1]];
            p.line_segment([at(x, y), at(a, b)], stroke);
        }
    };
    let outline = |x, y, a, b| {
        p.rect_stroke(
            Rect::from_min_max(at(x, y), at(a, b)),
            2.,
            stroke,
            StrokeKind::Middle,
        );
    };
    let ring = |x, y, r: f32| {
        p.circle_stroke(at(x, y), r * unit, stroke);
    };
    use Icon::*;
    match icon {
        Home => line(&[
            (2, 11),
            (12, 3),
            (22, 11),
            (20, 10),
            (20, 21),
            (15, 21),
            (15, 14),
            (9, 14),
            (9, 21),
            (4, 21),
            (4, 10),
        ]),
        Editor => {
            line(&[(3, 21), (4, 15), (16, 3), (21, 8), (9, 20), (3, 21)]);
            line(&[(13, 6), (18, 11)]);
        }
        Library => {
            outline(3, 3, 9, 10);
            outline(14, 3, 21, 10);
            outline(3, 14, 9, 21);
            outline(14, 14, 21, 21);
        }
        Paint => {
            line(&[(8, 14), (18, 3), (21, 6), (11, 17), (8, 14)]);
            line(&[(8, 14), (5, 15), (3, 21), (9, 20), (11, 17)]);
        }
        Projects => line(&[
            (3, 20),
            (3, 4),
            (10, 4),
            (13, 7),
            (21, 7),
            (21, 20),
            (3, 20),
            (6, 11),
            (21, 11),
        ]),
        Settings => {
            for (y, x) in [(5, 8), (12, 16), (19, 10)] {
                line(&[(2, y), (x - 2, y)]);
                line(&[(x + 2, y), (22, y)]);
                ring(x, y, 2.4);
            }
        }
        Help => {
            ring(12, 12, 9.5);
            line(&[
                (9, 9),
                (10, 7),
                (14, 7),
                (15, 9),
                (15, 11),
                (12, 13),
                (12, 15),
            ]);
            p.circle_filled(at(12, 18), unit, color);
        }
        Tattoo => {
            line(&[
                (12, 22),
                (10, 15),
                (4, 18),
                (7, 12),
                (2, 5),
                (10, 8),
                (12, 2),
                (14, 8),
                (22, 5),
                (17, 12),
                (20, 18),
                (14, 15),
                (12, 22),
            ]);
            ring(12, 11, 1.4);
        }
        Pattern => {
            outline(3, 3, 21, 21);
            line(&[(3, 14), (8, 12), (9, 6), (15, 3)]);
            line(&[(9, 21), (11, 16), (17, 14), (18, 10), (21, 9)]);
        }
        Picture => {
            outline(2, 4, 22, 20);
            ring(8, 9, 1.7);
            line(&[(3, 18), (8, 14), (12, 17), (17, 11), (22, 17)]);
        }
        Text => {
            line(&[(4, 8), (4, 4), (20, 4), (20, 8)]);
            line(&[(12, 4), (12, 20)]);
            line(&[(7, 20), (17, 20)]);
        }
        Import => {
            line(&[(3, 14), (3, 21), (21, 21), (21, 14)]);
            line(&[(12, 16), (12, 3)]);
            line(&[(6, 9), (12, 3), (18, 9)]);
        }
        Paste => {
            outline(8, 2, 16, 7);
            line(&[(8, 5), (4, 5), (4, 22), (20, 22), (20, 5), (16, 5)]);
            line(&[(8, 12), (16, 12)]);
            line(&[(8, 16), (13, 16)]);
        }
        Save => {
            line(&[(3, 3), (16, 3), (21, 8), (21, 21), (3, 21), (3, 3)]);
            line(&[(8, 3), (8, 9), (15, 9), (15, 3)]);
            outline(8, 14, 16, 21);
        }
        Undo | Redo => {
            let x = |n| if icon == Undo { n } else { 24 - n };
            line(&[(x(9), 3), (x(3), 9), (x(9), 15)]);
            line(&[(x(3), 9), (x(15), 9), (x(19), 11), (x(21), 15), (x(21), 20)]);
        }
        Copy => {
            outline(8, 8, 21, 21);
            line(&[(5, 16), (3, 16), (3, 3), (16, 3), (16, 5)]);
        }
        Star => line(&[
            (12, 2),
            (15, 9),
            (22, 10),
            (17, 15),
            (18, 22),
            (12, 18),
            (6, 22),
            (7, 15),
            (2, 10),
            (9, 9),
            (12, 2),
        ]),
        Search => {
            ring(10, 10, 7.);
            line(&[(15, 15), (22, 22)]);
        }
        Eye | Hidden => {
            line(&[
                (2, 12),
                (7, 7),
                (12, 6),
                (17, 7),
                (22, 12),
                (17, 17),
                (12, 18),
                (7, 17),
                (2, 12),
            ]);
            ring(12, 12, 3.);
            if icon == Hidden {
                line(&[(2, 2), (22, 22)]);
            }
        }
        Lock | Unlock => {
            outline(4, 10, 20, 21);
            line(&[
                (8, 10),
                (8, 5),
                (10, 3),
                (14, 3),
                (16, 5),
                (16, if icon == Lock { 10 } else { 7 }),
            ]);
            line(&[(12, 14), (12, 17)]);
        }
        Delete => {
            line(&[(3, 6), (21, 6)]);
            line(&[(9, 6), (9, 3), (15, 3), (15, 6)]);
            line(&[(5, 6), (7, 21), (17, 21), (19, 6)]);
            line(&[(10, 10), (10, 17)]);
            line(&[(14, 10), (14, 17)]);
        }
        Up => line(&[(5, 15), (12, 8), (19, 15)]),
        Down => line(&[(5, 9), (12, 16), (19, 9)]),
        Plus | Move => {
            line(&[(2, 12), (22, 12)]);
            line(&[(12, 2), (12, 22)]);
            if icon == Move {
                line(&[(6, 8), (2, 12), (6, 16)]);
                line(&[(18, 8), (22, 12), (18, 16)]);
                line(&[(8, 6), (12, 2), (16, 6)]);
                line(&[(8, 18), (12, 22), (16, 18)]);
            }
        }
        Scale => {
            line(&[(3, 21), (21, 3)]);
            line(&[(3, 13), (3, 21), (11, 21)]);
            line(&[(13, 3), (21, 3), (21, 11)]);
        }
        Compare => {
            outline(2, 5, 22, 19);
            line(&[(12, 1), (12, 23)]);
            line(&[(5, 15), (9, 11)]);
        }
        Close => {
            line(&[(5, 5), (19, 19)]);
            line(&[(5, 19), (19, 5)]);
        }
        Camera => {
            line(&[
                (2, 7),
                (7, 7),
                (9, 4),
                (15, 4),
                (17, 7),
                (22, 7),
                (22, 20),
                (2, 20),
                (2, 7),
            ]);
            ring(12, 13, 4.);
        }
        Refresh => {
            line(&[
                (20, 10),
                (18, 6),
                (13, 3),
                (7, 4),
                (3, 8),
                (3, 15),
                (7, 20),
                (14, 21),
                (20, 17),
            ]);
            line(&[(13, 10), (20, 10), (20, 3)]);
        }
        Fullscreen => {
            for (x, y, dx, dy) in [
                (3, 3, 6, 6),
                (3, 21, 6, -6),
                (21, 3, -6, 6),
                (21, 21, -6, -6),
            ] {
                line(&[(x + dx, y), (x, y), (x, y + dy)]);
            }
        }
        Arrow => {
            line(&[(3, 12), (20, 12)]);
            line(&[(14, 6), (20, 12), (14, 18)]);
        }
    }
}
