use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use eframe::egui::{self, Color32, RichText, Ui, vec2};
use wipeink_core::{
    art, body,
    creative::{CamoBiome, CamoPattern, CamoSpec, generate_camo},
    external::surface::blend_skin_linear,
    project::{Asset, Layer, Project},
};

use super::{Lang, Page, Studio, tr};
use crate::widgets::{self, Icon, MUTED, icon_button};

struct CamoPreset {
    ru: &'static str,
    en: &'static str,
    pattern: CamoPattern,
    biome: CamoBiome,
    scale: f32,
}

impl CamoPreset {
    fn apply(&self, spec: &mut CamoSpec) {
        spec.pattern = self.pattern;
        spec.biome = self.biome;
        spec.colors = self.biome.default_colors();
        spec.scale = self.scale;
    }
}

const CAMO_PRESETS: [CamoPreset; 3] = [
    CamoPreset {
        ru: "Флектарн · бук",
        en: "Flecktarn · Beech",
        pattern: CamoPattern::Flecktarn,
        biome: CamoBiome::Beech,
        scale: 1.25,
    },
    CamoPreset {
        ru: "Излом · тайга",
        en: "Izlom · Taiga",
        pattern: CamoPattern::Izlom,
        biome: CamoBiome::Taiga,
        scale: 1.5,
    },
    CamoPreset {
        ru: "Жёлтый дубок",
        en: "Yellow Dubok",
        pattern: CamoPattern::Dubok,
        biome: CamoBiome::DryGrass,
        scale: 1.0,
    },
];

const EXPORT_SIDE: u32 = 512;
const PREVIEW_SIDE: u32 = 256;
const SKIN_PREVIEW_RGB: [u8; 3] = [196, 146, 118];

#[derive(Clone, Copy)]
enum CamoAction {
    Paint,
    Editor,
    Save,
}

#[derive(Default)]
pub(super) struct CamoStudio {
    pub(super) open: bool,
    spec: CamoSpec,
    preview_on_skin: bool,
    cached_spec: Option<CamoSpec>,
    cached_on_skin: bool,
    preview: Option<egui::TextureHandle>,
}

fn pattern_label(lang: Lang, pattern: CamoPattern) -> &'static str {
    tr(
        lang,
        match pattern {
            CamoPattern::RustDisruptive => "Универсал Rust",
            CamoPattern::Woodland => "Лесной (Woodland)",
            CamoPattern::DigitalEmr => "Цифра ЕМР",
            CamoPattern::MultiCam => "Мультикам",
            CamoPattern::Splinter => "Осколочный",
            CamoPattern::TigerStripe => "Тигровые полосы",
            CamoPattern::HexTech => "Гекса-тек",
            CamoPattern::Flecktarn => "Флектарн",
            CamoPattern::Izlom => "Излом",
            CamoPattern::Dubok => "Дубок",
        },
        pattern.label(),
    )
}

fn biome_label(lang: Lang, biome: CamoBiome) -> &'static str {
    tr(
        lang,
        match biome {
            CamoBiome::AllBiome => "Все биомы Rust",
            CamoBiome::Forest => "Лес",
            CamoBiome::Snow => "Снег",
            CamoBiome::Desert => "Пустыня",
            CamoBiome::Night => "Ночь",
            CamoBiome::Swamp => "Болото",
            CamoBiome::RustMetal => "Ржавый металл",
            CamoBiome::Beech => "Буковый лес",
            CamoBiome::Taiga => "Тайга",
            CamoBiome::DryGrass => "Сухая трава",
            CamoBiome::Custom => "Свой",
        },
        biome.label(),
    )
}

fn camo_title(lang: Lang, spec: &CamoSpec) -> String {
    format!(
        "{} {} · {} #{}",
        tr(lang, "Камуфляж", "Camo"),
        pattern_label(lang, spec.pattern),
        biome_label(lang, spec.biome),
        spec.seed,
    )
}

fn next_random_seed(current: u32) -> u32 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0_u32, |d| d.subsec_nanos());
    let mut x = current ^ nanos ^ 0x9E37_79B9;
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^= x >> 16;
    if x == current {
        current.wrapping_add(1)
    } else {
        x
    }
}

impl CamoStudio {
    fn preview_texture(&mut self, ctx: &egui::Context) -> &egui::TextureHandle {
        let preview_spec = CamoSpec {
            width: PREVIEW_SIDE,
            height: PREVIEW_SIDE,
            ..self.spec
        };
        if self.preview.is_none()
            || self.cached_spec.as_ref() != Some(&preview_spec)
            || self.cached_on_skin != self.preview_on_skin
        {
            let mut display_spec = preview_spec;
            if self.preview_on_skin {
                display_spec.colors = preview_spec
                    .colors
                    .map(|ink| blend_skin_linear(ink, SKIN_PREVIEW_RGB, 0.65));
            }
            let image = generate_camo(&display_spec);
            self.preview = Some(widgets::upload(ctx, "camo-studio-preview", &image));
            self.cached_spec = Some(preview_spec);
            self.cached_on_skin = self.preview_on_skin;
        }
        self.preview.as_ref().expect("preview texture uploaded")
    }
}

impl Studio {
    pub(super) fn show_camo_studio(&mut self, ui: &mut Ui) {
        if !self.library.camo.open {
            return;
        }
        let lang = self.prefs.lang;
        let busy = self.library.pending.is_some();
        let mut action = None;
        let mut close = false;

        widgets::card(ui, |ui| {
            ui.horizontal(|ui| {
                widgets::eyebrow(ui, tr(lang, "СТУДИЯ КАМУФЛЯЖА", "CAMO STUDIO"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = icon_button(ui, Icon::Close, tr(lang, "Закрыть", "Close")).clicked();
                });
            });

            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(tr(lang, "Наборы", "Presets")).strong());
                let spec = &mut self.library.camo.spec;
                for preset in &CAMO_PRESETS {
                    let selected = spec.pattern == preset.pattern
                        && spec.biome == preset.biome
                        && spec.scale == preset.scale;
                    if ui
                        .selectable_label(selected, tr(lang, preset.ru, preset.en))
                        .on_hover_text(tr(
                            lang,
                            "Применить рисунок, палитру и масштаб без смены зерна",
                            "Apply pattern, palette and scale without changing the seed",
                        ))
                        .clicked()
                    {
                        preset.apply(spec);
                    }
                }
            });
            ui.add_space(4.0);

            let wide = ui.available_width() >= 580.0;
            let ctx = ui.ctx().clone();
            let texture = self.library.camo.preview_texture(&ctx).clone();

            let draw_preview = |ui: &mut Ui| {
                let side = ui.available_width().clamp(120.0, 240.0);
                let (frame, _) = ui.allocate_exact_size(vec2(side, side), egui::Sense::hover());
                let painter = ui.painter_at(frame);
                painter.rect_filled(frame, 8, widgets::BASE);
                painter.image(
                    texture.id(),
                    frame.shrink(4.0),
                    egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            };

            let draw_controls = |ui: &mut Ui,
                                 studio: &mut CamoStudio,
                                 action: &mut Option<CamoAction>| {
                ui.label(RichText::new(tr(lang, "Рисунок", "Pattern")).strong());
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    for pattern in CamoPattern::ALL {
                        ui.selectable_value(
                            &mut studio.spec.pattern,
                            pattern,
                            pattern_label(lang, pattern),
                        );
                    }
                });

                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(tr(lang, "Биом", "Biome")).strong());
                    if studio.spec.biome == CamoBiome::Custom {
                        ui.small(RichText::new(biome_label(lang, CamoBiome::Custom)).color(MUTED));
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    for biome in CamoBiome::ALL {
                        if biome == CamoBiome::Custom {
                            continue;
                        }
                        if ui
                            .selectable_label(studio.spec.biome == biome, biome_label(lang, biome))
                            .clicked()
                        {
                            studio.spec.biome = biome;
                            studio.spec.colors = biome.default_colors();
                        }
                    }
                });

                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(tr(lang, "Палитра:", "Colors:"));
                    for color in &mut studio.spec.colors {
                        if ui.color_edit_button_srgb(color).changed() {
                            studio.spec.biome = CamoBiome::Custom;
                        }
                    }
                });

                ui.add(
                    egui::Slider::new(&mut studio.spec.scale, 0.5..=3.0)
                        .fixed_decimals(2)
                        .text(tr(lang, "Масштаб", "Scale")),
                );

                ui.horizontal_wrapped(|ui| {
                    ui.label(tr(lang, "Зерно (Seed):", "Seed:"));
                    ui.add(egui::DragValue::new(&mut studio.spec.seed).speed(1.0));
                    if ui.button(tr(lang, "Случайный", "Random")).clicked() {
                        studio.spec.seed = next_random_seed(studio.spec.seed);
                    }
                    ui.checkbox(
                        &mut studio.preview_on_skin,
                        tr(lang, "Превью на коже Rust", "Preview on Rust skin"),
                    )
                    .on_hover_text(tr(
                        lang,
                        "Показывает реальное наложение татуировки по шейдеру Rust Core/Skin. Экспорт остаётся чистым.",
                        "Simulates Rust Core/Skin linear tattoo blending in preview only. Export keeps pure ink colors.",
                    ));
                });

                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    if widgets::action(ui, tr(lang, "Нанести", "Apply & Paint"))
                        .on_hover_text(tr(
                            lang,
                            "Сгенерировать бесшовный камуфляж 512x512 и перейти к нанесению",
                            "Generate seamless 512x512 camo and open Paint",
                        ))
                        .clicked()
                    {
                        *action = Some(CamoAction::Paint);
                    }
                    if ui
                        .button(tr(lang, "В редактор", "Open in Editor"))
                        .on_hover_text(tr(
                            lang,
                            "Добавить как новый слой 512x512 в редакторе",
                            "Add as a 512x512 layer in the editor",
                        ))
                        .clicked()
                    {
                        *action = Some(CamoAction::Editor);
                    }
                    if ui
                        .add_enabled(
                            !busy,
                            egui::Button::new(tr(
                                lang,
                                "Сохранить в библиотеку",
                                "Save to Library",
                            )),
                        )
                        .on_hover_text(tr(
                            lang,
                            "Сохранить камуфляж в раздел «Мои дизайны»",
                            "Save generated camo into Custom designs",
                        ))
                        .clicked()
                    {
                        *action = Some(CamoAction::Save);
                    }
                });
            };

            if wide {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(248.0);
                        draw_preview(ui);
                    });
                    ui.add_space(8.0);
                    ui.vertical(|ui| draw_controls(ui, &mut self.library.camo, &mut action));
                });
            } else {
                draw_preview(ui);
                ui.add_space(6.0);
                draw_controls(ui, &mut self.library.camo, &mut action);
            }
        });

        if close {
            self.library.camo.open = false;
        }
        let Some(action) = action else {
            return;
        };

        let export_spec = CamoSpec {
            width: EXPORT_SIDE,
            height: EXPORT_SIDE,
            ..self.library.camo.spec
        };
        let image = generate_camo(&export_spec);
        let title = camo_title(lang, &export_spec);

        match action {
            CamoAction::Paint | CamoAction::Editor => {
                let before = self.project.layers.len();
                self.add_art(title, image, body::Mode::Fill);
                if self.project.layers.len() == before {
                    return;
                }
                if matches!(action, CamoAction::Paint) {
                    #[cfg(windows)]
                    {
                        self.external_paint.solid = false;
                        self.external_paint.configure_camo(lang);
                    }
                    self.page = Page::Paint;
                } else {
                    self.page = Page::Designer;
                }
            }
            CamoAction::Save => {
                let temp_project = Project {
                    title: title.clone(),
                    assets: vec![Asset {
                        name: title,
                        image: Arc::new(image),
                    }],
                    layers: vec![Layer {
                        settings: art::Adjustments {
                            style: art::Style::FullColor,
                            ..Default::default()
                        },
                        placement: body::Placement {
                            mode: body::Mode::Fill,
                            ..Default::default()
                        },
                        ..Layer::default()
                    }],
                    ..Project::default()
                };
                let saved_project = std::mem::replace(&mut self.project, temp_project);
                let saved_rendered = self.rendered.take();
                self.save_library_preset();
                self.project = saved_project;
                self.rendered = saved_rendered;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camo_presets_keep_seed_and_match_preview_to_export_on_rectangular_tiles() {
        for preset in &CAMO_PRESETS {
            let mut spec = CamoSpec {
                seed: u32::MAX,
                width: 63,
                height: 45,
                biome: CamoBiome::Custom,
                colors: [[0; 3]; 4],
                ..Default::default()
            };
            preset.apply(&mut spec);
            assert_eq!(spec.seed, u32::MAX);
            let preview = generate_camo(&spec);
            let export = generate_camo(&CamoSpec {
                width: 126,
                height: 90,
                ..spec
            });
            assert_eq!(preview.dimensions(), (63, 45));
            for (x, y, pixel) in preview.enumerate_pixels() {
                assert_eq!(pixel, export.get_pixel(2 * x, 2 * y), "{}", preset.en);
            }
            for ink in preset.biome.default_colors() {
                assert!(
                    preview.pixels().any(|pixel| pixel.0[..3] == ink),
                    "{} missing {ink:?}",
                    preset.en
                );
            }
        }
    }

    #[test]
    fn camo_studio_generates_opaque_512_output_and_custom_biome_transition() {
        let mut studio = CamoStudio::default();
        assert_eq!(studio.spec.biome, CamoBiome::Forest);
        studio.spec.colors[0] = [10, 20, 30];
        studio.spec.biome = CamoBiome::Custom;
        let img = generate_camo(&CamoSpec {
            width: EXPORT_SIDE,
            height: EXPORT_SIDE,
            ..studio.spec
        });
        assert_eq!(img.dimensions(), (512, 512));
        assert!(img.pixels().all(|p| p[3] == 255));
        assert!(camo_title(Lang::Ru, &studio.spec).contains("Камуфляж"));
        assert!(camo_title(Lang::En, &studio.spec).contains("Camo"));
    }
}
