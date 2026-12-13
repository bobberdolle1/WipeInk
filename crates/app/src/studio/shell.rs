use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use eframe::egui::{
    self, Align2, Color32, FontId, Frame, Margin, Rect, RichText, Sense, Stroke, StrokeKind, Ui,
    Vec2, vec2,
};

use wipeink_core::project::Source;

use super::{
    Lang, Page, Replace, Studio,
    controls::Action,
    library::{Category, FEATURED},
    tr,
};
use crate::widgets::{
    self, ACCENT, BASE, ERROR, INK, Icon, LINE, MUTED, SUCCESS, SURFACE, WARN, draw_icon,
};

#[derive(Default)]
pub(super) struct Shell {
    current: Page,
    transition: Option<Instant>,
    notice: Option<Notice>,
    pub(super) confirm_reset: bool,
}

struct Notice {
    text: String,
    error: bool,
    until: Instant,
}

impl Shell {
    pub(super) fn notify(&mut self, text: String, error: bool) {
        self.notice = Some(Notice {
            text,
            error,
            until: Instant::now() + Duration::from_secs(if error { 8 } else { 3 }),
        });
    }

    fn show_notice(&mut self, ctx: &egui::Context) {
        let Some(notice) = &self.notice else { return };
        let remaining = notice.until.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            self.notice = None;
            return;
        }
        let accent = if notice.error { ERROR } else { SUCCESS };
        let mut close = false;
        egui::Area::new(egui::Id::unique("studio-notice"))
            .anchor(Align2::RIGHT_BOTTOM, [-16., -48.])
            .movable(false)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                ui.set_opacity((remaining.as_secs_f32() / 0.18).min(1.));
                Frame::new()
                    .fill(SURFACE)
                    .stroke(Stroke::new(1., accent))
                    .corner_radius(9)
                    .inner_margin(Margin::symmetric(12, 5))
                    .show(ui, |ui| {
                        ui.set_max_width((ctx.content_rect().width() - 60.).min(420.));
                        ui.horizontal(|ui| {
                            let (rect, _) = ui.allocate_exact_size(Vec2::splat(8.), Sense::hover());
                            ui.painter().circle_filled(rect.center(), 4., accent);
                            ui.add(egui::Label::new(&notice.text).wrap());
                        });
                    });
                close = ui
                    .interact(ui.min_rect(), ui.scope_id().with("close"), Sense::click())
                    .clicked();
            });
        if close {
            self.notice = None;
        } else {
            ctx.request_repaint_after(if remaining.as_millis() <= 180 {
                Duration::from_millis(16)
            } else {
                remaining - Duration::from_millis(180)
            });
        }
    }
}

impl Page {
    fn label(self, lang: Lang) -> &'static str {
        match self {
            Self::Home => tr(lang, "Главная", "Home"),
            Self::Designer => tr(lang, "Редактор", "Editor"),
            Self::Library => tr(lang, "Библиотека", "Library"),
            Self::Paint => tr(lang, "Нанесение", "Paint"),
            Self::Projects => tr(lang, "Проекты", "Projects"),
            Self::Settings => tr(lang, "Настройки", "Settings"),
            Self::Help => tr(lang, "Помощь", "Help"),
        }
    }
    fn icon(self) -> Icon {
        match self {
            Self::Home => Icon::Home,
            Self::Designer => Icon::Editor,
            Self::Library => Icon::Library,
            Self::Paint => Icon::Paint,
            Self::Projects => Icon::Projects,
            Self::Settings => Icon::Settings,
            Self::Help => Icon::Help,
        }
    }
}

impl Studio {
    pub(super) fn shell(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let width = ui.available_width();
        if self.is_fullscreen() && self.page != Page::Designer {
            self.toggle_fullscreen(&ctx);
        }
        let full = self.is_fullscreen();
        let compact = width < 1040. || ui.available_height() < 505.;
        if !full {
            egui::Panel::left("studio-navigation")
                .resizable(false)
                .exact_size(if compact { 58. } else { 194. })
                .frame(
                    Frame::new()
                        .fill(SURFACE)
                        .inner_margin(if compact { 7 } else { 12 }),
                )
                .show(ui, |ui| self.navigation(ui, compact));
        }
        egui::Panel::top("workspace-actions")
            .frame(
                Frame::new()
                    .fill(BASE)
                    .inner_margin(Margin::symmetric(if compact { 8 } else { 18 }, 9)),
            )
            .show(ui, |ui| self.toolbar(ui));
        if !full && ui.available_height() > 425. {
            egui::Panel::bottom("workspace-status")
                .frame(
                    Frame::new()
                        .fill(SURFACE)
                        .inner_margin(Margin::symmetric(16, 5)),
                )
                .show(ui, |ui| self.status_line(ui));
        }
        let margin = if width < 700. || full {
            8
        } else if self.page == Page::Designer {
            14
        } else {
            22
        };
        egui::CentralPanel::default()
            .frame(Frame::new().fill(BASE).inner_margin(margin))
            .show(ui, |ui| {
                if self.shell.current != self.page {
                    self.shell.current = self.page;
                    self.shell.transition = Some(Instant::now());
                }
                if let Some(start) = self.shell.transition {
                    let t = start.elapsed().as_secs_f32() / 0.14;
                    if t < 1. {
                        ui.set_opacity(1. - 0.4 * (1. - t).powi(2));
                        ctx.request_repaint();
                    } else {
                        self.shell.transition = None;
                    }
                }
                egui::ScrollArea::vertical()
                    .id_salt(self.page)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        match self.page {
                            Page::Home => self.home(ui),
                            Page::Designer => self.designer(ui),
                            Page::Library => self.show_library(ui),
                            Page::Paint => {
                                #[cfg(windows)]
                                self.paint_workspace(ui);
                                #[cfg(not(windows))]
                                ui.label(tr(
                                    self.prefs.lang,
                                    "Нанесение доступно только в Windows.",
                                    "Painting is available on Windows only.",
                                ));
                            }
                            Page::Projects => self.projects_tab(ui),
                            Page::Settings => self.settings_tab(ui),
                            Page::Help => self.help(ui),
                        }
                    });
            });
        self.shell.show_notice(&ctx);
    }

    fn navigation(&mut self, ui: &mut Ui, compact: bool) {
        let lang = self.prefs.lang;
        egui::ScrollArea::vertical()
            .id_salt("sidebar")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(4.);
                ui.horizontal(|ui| {
                    ui.add_space(if compact { 7. } else { 6. });
                    widgets::logo(ui, 1.0);
                    if !compact {
                        ui.label(RichText::new("WipeInk").strong().size(23.).color(INK));
                    }
                });
                ui.add_space(if compact { 6. } else { 25. });
                if !compact {
                    widgets::eyebrow(ui, tr(lang, "СТУДИЯ", "WORKSPACE"));
                }
                ui.spacing_mut().item_spacing.y = if compact { 3. } else { 5. };
                for page in [
                    Page::Home,
                    Page::Designer,
                    Page::Library,
                    Page::Paint,
                    Page::Projects,
                    Page::Settings,
                    Page::Help,
                ] {
                    if page == Page::Settings {
                        ui.add_space(8.);
                        ui.separator();
                        ui.add_space(8.);
                    }
                    let active = self.page == page;
                    let label = page.label(lang);
                    let (rect, response) = ui.allocate_exact_size(
                        vec2(ui.available_width(), if compact { 37. } else { 43. }),
                        Sense::click(),
                    );
                    let hovered = response.hovered() || response.has_focus();
                    let color = if active {
                        ACCENT
                    } else if hovered {
                        INK
                    } else {
                        MUTED
                    };
                    if active || hovered {
                        ui.painter().rect_filled(
                            rect,
                            8,
                            if active {
                                Color32::from_rgb(63, 44, 37)
                            } else {
                                LINE
                            },
                        );
                    }
                    let center = if compact {
                        rect.center()
                    } else {
                        rect.left_center() + vec2(23., 0.)
                    };
                    draw_icon(
                        ui.painter(),
                        page.icon(),
                        Rect::from_center_size(center, Vec2::splat(21.)),
                        color,
                    );
                    if !compact {
                        ui.painter().text(
                            rect.left_center() + vec2(45., 0.),
                            Align2::LEFT_CENTER,
                            label,
                            FontId::proportional(16.),
                            color,
                        );
                    }
                    response.widget_info(|| {
                        egui::WidgetInfo::selected(egui::Role::Tab, true, active, label)
                    });
                    if response
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(label)
                        .clicked()
                    {
                        self.page = page;
                    }
                }
                if !compact {
                    ui.add_space((ui.available_height() - 44.).max(12.));
                    if ui
                        .link(concat!("WipeInk  /  ", env!("CARGO_PKG_VERSION")))
                        .on_hover_text(tr(lang, "Что нового", "What's new"))
                        .clicked()
                    {
                        self.show_news();
                    }
                }
            });
    }

    fn toolbar(&mut self, ui: &mut Ui) {
        let lang = self.prefs.lang;
        let ctx = ui.ctx().clone();
        let wide = ui.available_width() > 605.;
        let full = self.is_fullscreen();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            if wide {
                ui.label(RichText::new(self.page.label(lang)).size(16.).strong());
                ui.add_space(8.);
                ui.separator();
            }
            let actions = [
                (
                    Action::Open,
                    Icon::Projects,
                    tr(lang, "Открыть проект или пакет", "Open a project or pack"),
                    true,
                ),
                (
                    Action::Import,
                    Icon::Import,
                    tr(lang, "Импортировать изображение", "Import artwork"),
                    self.import.is_none(),
                ),
                (
                    Action::Paste,
                    Icon::Paste,
                    tr(lang, "Вставить изображение", "Paste image"),
                    true,
                ),
                (
                    Action::Save,
                    Icon::Save,
                    tr(lang, "Сохранить проект", "Save project"),
                    true,
                ),
                (
                    Action::Undo,
                    Icon::Undo,
                    tr(lang, "Отменить", "Undo"),
                    !self.undo.is_empty(),
                ),
                (
                    Action::Redo,
                    Icon::Redo,
                    tr(lang, "Повторить", "Redo"),
                    !self.redo.is_empty(),
                ),
                (
                    Action::Copy,
                    Icon::Copy,
                    tr(lang, "Копировать результат", "Copy result"),
                    self.rendered.as_ref().is_some_and(|r| r.high_res.is_some()),
                ),
                (
                    Action::Fullscreen,
                    Icon::Fullscreen,
                    if full {
                        tr(lang, "Выйти из полноэкранного режима", "Exit fullscreen")
                    } else {
                        tr(lang, "Редактор на весь экран", "Fullscreen editor")
                    },
                    true,
                ),
            ];
            for (action, icon, label, enabled) in actions {
                if wide && matches!(action, Action::Undo | Action::Copy) {
                    ui.separator();
                }
                let button = ui
                    .add_enabled_ui(enabled, |ui| widgets::icon_button(ui, icon, label))
                    .inner;
                if button
                    .on_hover_ui(|ui| {
                        ui.monospace(self.controls.hint(action));
                    })
                    .clicked()
                {
                    match action {
                        Action::Open => self.choose_open(&ctx),
                        Action::Import => self.choose_art(&ctx),
                        Action::Paste => self.import_paste(),
                        Action::Save => {
                            self.save(false);
                        }
                        Action::Undo => self.undo(),
                        Action::Redo => self.redo(),
                        Action::Copy => self.copy_result(),
                        Action::Fullscreen => self.toggle_fullscreen(&ctx),
                        Action::SaveAs => unreachable!(),
                    }
                }
            }
            if wide {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let target = if lang.is_ru() { Lang::En } else { Lang::Ru };
                    if ui
                        .button(target.code())
                        .on_hover_text(tr(lang, "Switch to English", "Переключить на русский"))
                        .clicked()
                    {
                        self.prefs.lang = target;
                        self.monitor.ru = target.is_ru();
                        self.prefs.save();
                    }
                    let name = if self.page == Page::Paint && self.external_paint.solid {
                        tr(lang, "Сплошной цвет", "Solid color")
                    } else if self.page == Page::Paint && !self.project.layers.is_empty() {
                        match self.project.source {
                            Source::Selected => self.layer_name(self.project.selected),
                            Source::Flat => tr(lang, "Композиция слоёв", "Layer composition"),
                            Source::Mannequin => tr(lang, "Проекция на модель", "Body projection"),
                        }
                    } else if let Some(file) =
                        self.path.as_deref().and_then(|p| p.file_name()?.to_str())
                    {
                        file
                    } else if self.project.layers.is_empty() {
                        tr(lang, "Новый проект", "New project")
                    } else {
                        self.project.title.as_str()
                    };
                    if self.dirty {
                        ui.colored_label(WARN, "*").on_hover_text(tr(
                            lang,
                            "Есть несохранённые изменения",
                            "Unsaved changes",
                        ));
                    }
                    ui.add(egui::Label::new(RichText::new(name).color(MUTED)).truncate());
                });
            }
        });
    }

    fn status_line(&self, ui: &mut Ui) {
        let lang = self.prefs.lang;
        ui.horizontal(|ui| {
            let (color, label) = if self.import.is_some() {
                (WARN, tr(lang, "Импорт…", "Importing…"))
            } else if self.rendering {
                (WARN, tr(lang, "Обработка…", "Rendering…"))
            } else {
                (SUCCESS, tr(lang, "Готово", "Ready"))
            };
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(8.), Sense::hover());
            ui.painter().circle_filled(rect.center(), 3.5, color);
            ui.small(label);
            if !self.project.layers.is_empty() {
                ui.separator();
                ui.small(format!(
                    "{}: {}",
                    tr(lang, "Слоёв", "Layers"),
                    self.project.layers.len()
                ));
                if let Some(image) = self.rendered.as_ref().and_then(|r| r.high_res.as_deref()) {
                    ui.small(format!("{} × {} px", image.width(), image.height()));
                }
            }
            #[cfg(windows)]
            if ui.available_width() > 260.
                && (self.page == Page::Paint || self.external_paint.busy())
            {
                let (label, ok) = self.external_paint.topbar_status(lang);
                ui.separator();
                ui.add(
                    egui::Label::new(RichText::new(label).size(12.).color(if ok {
                        SUCCESS
                    } else {
                        WARN
                    }))
                    .truncate(),
                );
            }
        });
    }

    fn home(&mut self, ui: &mut Ui) {
        let lang = self.prefs.lang;
        let ctx = ui.ctx().clone();
        widgets::heading(
            ui,
            tr(lang, "БЫСТРЫЙ СТАРТ", "QUICK START"),
            tr(
                lang,
                "Что хотите создать?",
                "What would you like to create?",
            ),
            tr(
                lang,
                "Выберите шаблон или перетащите своё изображение в окно.",
                "Start with a design or drop your artwork into this window.",
            ),
        );
        if self.draft.is_some() {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(
                    WARN,
                    tr(
                        lang,
                        "Есть локальный черновик.",
                        "A local draft is available.",
                    ),
                );
                self.recover_button(ui);
            });
            ui.add_space(8.);
        }
        let cards = [
            (
                Icon::Tattoo,
                tr(lang, "Татуировка", "Tattoo"),
                tr(lang, "Выбрать эскиз", "Browse stencils"),
                ACCENT,
            ),
            (
                Icon::Pattern,
                tr(lang, "Камуфляж", "Camo"),
                tr(lang, "Открыть узоры", "Explore patterns"),
                Color32::from_rgb(174, 199, 147),
            ),
            (
                Icon::Picture,
                tr(lang, "Картинка", "Picture"),
                tr(lang, "Загрузить файл", "Import artwork"),
                Color32::from_rgb(144, 187, 223),
            ),
            (
                Icon::Text,
                tr(lang, "Клановый тег", "Clan tag"),
                tr(lang, "Набрать текст", "Create lettering"),
                Color32::from_rgb(204, 166, 224),
            ),
        ];
        let n = if ui.available_width() >= 740. {
            4
        } else if ui.available_width() >= 344. {
            2
        } else {
            1
        };
        for row in cards.chunks(n) {
            ui.columns(n, |cols| {
                for (col, &(icon, title, note, tint)) in cols.iter_mut().zip(row) {
                    if start_card(col, icon, title, note, tint, n == 4) {
                        match icon {
                            Icon::Tattoo => self.open_library(Category::Tattoos),
                            Icon::Pattern => self.open_library(Category::Camo),
                            Icon::Picture => self.choose_art(&ctx),
                            Icon::Text => self.open_text_editor(),
                            _ => unreachable!(),
                        }
                    }
                }
            });
        }
        ui.add_space(7.);
        ui.horizontal_wrapped(|ui| {
            if widgets::action(ui, tr(lang, "Импортировать", "Import image"))
                .on_hover_text("PNG · JPEG · BMP · WebP · SVG")
                .clicked()
            {
                self.choose_art(&ctx);
            }
            if ui
                .button(tr(lang, "Вставить из буфера", "Paste image"))
                .on_hover_text(self.controls.hint(Action::Paste))
                .clicked()
            {
                self.import_paste();
            }
            if ui
                .button(tr(lang, "Открыть проект", "Open project"))
                .on_hover_text(".wipeink · .wipeinkpack")
                .clicked()
            {
                self.choose_open(&ctx);
            }
            if !self.project.layers.is_empty()
                && ui
                    .button(tr(lang, "Вернуться в редактор", "Continue editing"))
                    .clicked()
            {
                self.page = Page::Designer;
            }
        });
        ui.add_space(16.);
        ui.horizontal_wrapped(|ui| {
            ui.heading(tr(lang, "Из библиотеки", "From the library"));
            if ui.link(tr(lang, "Все дизайны", "All designs")).clicked() {
                self.open_library(Category::All);
            }
        });
        for row in FEATURED.chunks(n) {
            ui.columns(n, |cols| {
                for (col, preset) in cols.iter_mut().zip(row) {
                    let title = tr(lang, preset.title.0, preset.title.1);
                    let size = vec2(
                        col.available_width(),
                        (col.available_width() * 0.54).clamp(100., 158.),
                    );
                    let clicked = self.preset_cover(col, preset, size);
                    if col.selectable_label(false, title).clicked() || clicked {
                        self.preview_preset(preset);
                    }
                }
            });
        }
        ui.add_space(12.);
        ui.heading(tr(lang, "Недавние проекты", "Recent projects"));
        self.recent_projects(ui, 3);
    }

    pub(super) fn recent_projects(&mut self, ui: &mut Ui, limit: usize) {
        let lang = self.prefs.lang;
        if self.local.prefs.recent.is_empty() {
            ui.colored_label(
                MUTED,
                tr(
                    lang,
                    "Здесь появятся сохранённые и открытые проекты.",
                    "Projects you save or open will appear here.",
                ),
            );
            return;
        }
        let mut open = None;
        let prefs = &self.local.prefs;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let columns = ((ui.available_width() / 245.) as usize).clamp(1, 3);
        for row in prefs.recent[..limit.min(prefs.recent.len())].chunks(columns) {
            ui.columns(columns, |cols| {
                for (col, path) in cols.iter_mut().zip(row) {
                    let label = path.file_stem().unwrap_or_default().to_string_lossy();
                    let info = prefs.recent_info.get(path);
                    let card = Frame::new()
                        .fill(SURFACE)
                        .corner_radius(8)
                        .inner_margin(10)
                        .show(col, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.horizontal(|ui| {
                                let (rect, _) =
                                    ui.allocate_exact_size(Vec2::splat(21.), Sense::hover());
                                draw_icon(ui.painter(), Icon::Projects, rect, ACCENT);
                                ui.vertical(|ui| {
                                    ui.add(
                                        egui::Label::new(RichText::new(label.as_ref()).strong())
                                            .truncate(),
                                    );
                                    if let Some(info) = info {
                                        let age = now.saturating_sub(info.last_used);
                                        let when = match age {
                                            0..60 => tr(lang, "Только что", "Just now").to_owned(),
                                            60..3600 => format!(
                                                "{} {}",
                                                age / 60,
                                                tr(lang, "мин назад", "min ago")
                                            ),
                                            3600..86400 => format!(
                                                "{} {}",
                                                age / 3600,
                                                tr(lang, "ч назад", "h ago")
                                            ),
                                            _ => format!(
                                                "{} {}",
                                                age / 86400,
                                                tr(lang, "дн. назад", "d ago")
                                            ),
                                        };
                                        ui.small(format!(
                                            "{}  ·  {}: {}",
                                            when,
                                            tr(lang, "Слоёв", "Layers"),
                                            info.layers
                                        ));
                                    } else {
                                        ui.small(tr(lang, "Проект WipeInk", "WipeInk project"));
                                    }
                                });
                            });
                        });
                    let response = col.interact(
                        card.response.rect,
                        card.response.id.with("recent"),
                        Sense::click(),
                    );
                    if response.hovered() || response.has_focus() {
                        col.painter().rect_stroke(
                            response.rect,
                            8,
                            Stroke::new(1., ACCENT),
                            StrokeKind::Inside,
                        );
                    }
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Button, true, label.as_ref())
                    });
                    if response
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_ui(|ui| {
                            ui.label(path.display().to_string());
                        })
                        .clicked()
                    {
                        open = Some(path.clone());
                    }
                }
            });
        }
        if let Some(path) = open {
            self.ask_replace(Replace::Open(path), ui.ctx());
        }
    }

    fn help(&mut self, ui: &mut Ui) {
        let lang = self.prefs.lang;
        widgets::heading(
            ui,
            "WIPEINK",
            tr(lang, "Помощь", "Help"),
            tr(
                lang,
                "Для создания и экспорта эскизов не нужно открывать игру.",
                "Create and export designs without opening a game.",
            ),
        );
        for (title, note, page) in [
            (
                tr(lang, "1. Выберите рисунок", "1. Choose artwork"),
                tr(
                    lang,
                    "Откройте готовый дизайн или перетащите PNG, JPEG, BMP, WebP или SVG в окно.",
                    "Use a built-in design or drop a PNG, JPEG, BMP, WebP or SVG into the window.",
                ),
                Page::Library,
            ),
            (
                tr(lang, "2. Настройте слои", "2. Adjust layers"),
                tr(
                    lang,
                    "Для совмещения рисунков выберите все слои. Видимые слои попадут в результат. Блокировка защищает от случайных правок.",
                    "Choose all layers to compose several images. Visible layers appear in the result. Lock a layer to prevent accidental edits.",
                ),
                Page::Designer,
            ),
            (
                tr(lang, "3. Сохраните работу", "3. Keep your work"),
                tr(
                    lang,
                    "Файл .wipeink сохранит слои. PNG и буфер обмена содержат плоский результат. Пакет .wipeinkpack включает исходные изображения, даже скрытые.",
                    "A .wipeink project keeps the layers. PNG and clipboard are flat. A .wipeinkpack includes source images, even hidden ones.",
                ),
                Page::Projects,
            ),
        ] {
            widgets::card(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.strong(title);
                ui.label(note);
                if ui.link(page.label(lang)).clicked() {
                    self.page = page;
                }
            });
        }
        ui.colored_label(WARN,tr(lang,"Нанесение управляет мышью Windows. Только для разрешённых целей. Автоматизация в Rust может привести к блокировке. Остановка: Esc или Ctrl+Shift+F10.","Paint controls the Windows mouse. Use only where authorized. Rust automation risks a ban. Stop with Esc or Ctrl+Shift+F10."));
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr(lang, "Что нового", "What's new")).clicked() {
                self.show_news();
            }
            ui.hyperlink_to(
                tr(lang, "Руководство", "User guide"),
                "https://github.com/bobberdolle1/WipeInk/blob/main/docs/USAGE.md",
            );
            ui.hyperlink_to(
                tr(lang, "Сообщить об ошибке", "Report a problem"),
                "https://github.com/bobberdolle1/WipeInk/issues/new/choose",
            );
            if ui
                .link(tr(lang, "Клавиши и диагностика", "Shortcuts & diagnostics"))
                .clicked()
            {
                self.page = Page::Settings;
            }
        });
    }
}

fn start_card(
    ui: &mut Ui,
    icon: Icon,
    title: &str,
    note: &str,
    tint: Color32,
    large: bool,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(
        vec2(ui.available_width(), if large { 142. } else { 106. }),
        Sense::click(),
    );
    let hover = ui
        .ctx()
        .animate_bool(response.id, response.hovered() || response.has_focus());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 11, SURFACE);
    p.rect_filled(rect, 11, tint.gamma_multiply(0.055 + hover * 0.075));
    p.rect_stroke(
        rect,
        11,
        Stroke::new(1., if hover > 0.15 { tint } else { LINE }),
        StrokeKind::Inside,
    );
    let pad = if large { 18. } else { 12. };
    draw_icon(
        &p,
        icon,
        Rect::from_min_size(
            rect.min + Vec2::splat(pad),
            Vec2::splat(if large { 34. } else { 25. }),
        ),
        tint,
    );
    draw_icon(
        &p,
        Icon::Arrow,
        Rect::from_min_size(
            rect.right_top() + vec2(-38. + hover * 3., pad),
            Vec2::splat(19.),
        ),
        tint,
    );
    let left = rect.left_bottom() + vec2(pad, -pad);
    p.text(
        left - vec2(0., 23.),
        Align2::LEFT_BOTTOM,
        title,
        FontId::proportional(if large { 20. } else { 16. }),
        INK,
    );
    p.text(
        left,
        Align2::LEFT_BOTTOM,
        note,
        FontId::proportional(13.5),
        MUTED,
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(note)
        .clicked()
}
