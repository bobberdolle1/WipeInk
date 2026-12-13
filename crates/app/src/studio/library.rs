mod gallery;
mod store;

use std::path::Path;

use eframe::egui;
use wipeink_core::{art, body};

use super::{
    Page, Studio,
    i18n::{Lang, tr},
};
use store::Store;

type Text = (&'static str, &'static str);

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Category {
    #[default]
    All,
    Tattoos,
    Patterns,
    Camo,
    Logos,
    Lettering,
    Custom,
    Favorites,
    Recent,
}

impl Category {
    const ALL: [Self; 9] = [
        Self::All,
        Self::Tattoos,
        Self::Patterns,
        Self::Camo,
        Self::Logos,
        Self::Lettering,
        Self::Custom,
        Self::Favorites,
        Self::Recent,
    ];

    fn label(self, lang: Lang) -> &'static str {
        match self {
            Self::All => tr(lang, "Все", "All"),
            Self::Tattoos => tr(lang, "Татуировки", "Tattoos"),
            Self::Patterns => tr(lang, "Узоры", "Patterns"),
            Self::Camo => tr(lang, "Камуфляж", "Camo"),
            Self::Logos => tr(lang, "Логотипы", "Logos"),
            Self::Lettering => tr(lang, "Надписи", "Lettering"),
            Self::Custom => tr(lang, "Мои дизайны", "Custom"),
            Self::Favorites => tr(lang, "Избранное", "Favorites"),
            Self::Recent => tr(lang, "Недавно использованные", "Recently used"),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Preset {
    pub(super) title: Text,
    pub(super) description: Text,
    pub(super) bytes: &'static [u8],
    pub(super) camo_button: Option<Text>,
    pub(super) category: Category,
}

const fn design(
    category: Category,
    title: Text,
    description: Text,
    bytes: &'static [u8],
) -> Preset {
    Preset {
        category,
        title,
        description,
        bytes,
        camo_button: None,
    }
}

pub(super) const fn tattoo(title: Text, description: Text, bytes: &'static [u8]) -> Preset {
    design(Category::Tattoos, title, description, bytes)
}

pub(super) const fn camo(
    title: Text,
    description: Text,
    bytes: &'static [u8],
    button: Text,
) -> Preset {
    Preset {
        camo_button: Some(button),
        ..design(Category::Camo, title, description, bytes)
    }
}

pub(super) const FEATURED: &[Preset] = &[
    tattoo(
        ("Лунный мотылёк", "Luna Moth"),
        (
            "Нефритовые крылья под золотым месяцем.",
            "Jade wings beneath a golden crescent.",
        ),
        include_bytes!("../../../../examples/tattoo-luna-moth.svg"),
    ),
    tattoo(
        ("Карп кои", "Koi"),
        (
            "Пятнистый карп на фоне алого солнца.",
            "Spotted koi against a vermilion sun.",
        ),
        include_bytes!("../../../../examples/tattoo-koi.svg"),
    ),
    design(
        Category::Logos,
        ("Сигнал лисы", "Fox Signal"),
        (
            "Угловатая лисья маска в огненных тонах.",
            "A fox mask cut from fiery facets.",
        ),
        include_bytes!("../../../../examples/logo-fox-signal.svg"),
    ),
    camo(
        ("Камышовый камуфляж", "Reed Camo"),
        (
            "Диагональные листья сухого тростника.",
            "Slashes of dry reeds and olive leaves.",
        ),
        include_bytes!("../../../../examples/camo-reed.svg"),
        ("Камыш", "Reed"),
    ),
];

pub(super) const EXAMPLES: &[Preset] = &[
    FEATURED[0],
    FEATURED[1],
    FEATURED[2],
    FEATURED[3],
    design(
        Category::Patterns,
        ("Морские веера", "Sea Fans"),
        (
            "Бирюзовая чешуя с золотыми ромбами.",
            "Turquoise scales set with golden diamonds.",
        ),
        include_bytes!("../../../../examples/pattern-sea-fans.svg"),
    ),
    design(
        Category::Lettering,
        ("Восход · RISE", "Rise"),
        (
            "Спортивный шрифт с наклоном.",
            "Slanted varsity block lettering.",
        ),
        include_bytes!("../../../../examples/lettering-rise.svg"),
    ),
    tattoo(
        ("Ласточка", "Swallow"),
        (
            "Морская татуировка с красным нагрудником.",
            "A sailor’s swallow with a scarlet throat.",
        ),
        include_bytes!("../../../../examples/tattoo-swallow.svg"),
    ),
    design(
        Category::Logos,
        ("Две вершины", "Twin Summit"),
        (
            "Горный герб с отражением заката.",
            "Alpine crest with a reflected sunset.",
        ),
        include_bytes!("../../../../examples/logo-twin-summit.svg"),
    ),
    tattoo(
        ("Фонарь", "Lantern"),
        (
            "Тёплый свет красного подвесного фонаря.",
            "A pendant lantern with an amber flame.",
        ),
        include_bytes!("../../../../examples/tattoo-lantern.svg"),
    ),
    camo(
        ("Базальтовый камуфляж", "Basalt Camo"),
        (
            "Сланцевые осколки с медными прожилками.",
            "Slate fragments with copper seams.",
        ),
        include_bytes!("../../../../examples/camo-basalt.svg"),
        ("Базальт", "Basalt"),
    ),
    design(
        Category::Patterns,
        ("Мозаика", "Mosaic"),
        (
            "Восьмиконечные звёзды и терракотовая плитка.",
            "Eight-pointed stars and terracotta tiles.",
        ),
        include_bytes!("../../../../examples/pattern-mosaic.svg"),
    ),
    design(
        Category::Lettering,
        ("Мир", "Peace · МИР"),
        (
            "Кириллица в рамке со звёздами.",
            "Cyrillic lettering framed by two stars.",
        ),
        include_bytes!("../../../../examples/lettering-mir.svg"),
    ),
    design(
        Category::Logos,
        ("Сверхновая", "Nova"),
        (
            "Звезда на орбите фиолетовой планеты.",
            "A star in orbit around a violet planet.",
        ),
        include_bytes!("../../../../examples/logo-nova.svg"),
    ),
    design(
        Category::Patterns,
        ("Эхо", "Echo"),
        (
            "Психоделические волны в цветах заката.",
            "Psychedelic waves in sunset colors.",
        ),
        include_bytes!("../../../../examples/pattern-echo.svg"),
    ),
    design(
        Category::Lettering,
        ("Волна · WAVE", "Wave"),
        (
            "Розовый неон с бирюзовой волной.",
            "Pink neon type with a turquoise wave.",
        ),
        include_bytes!("../../../../examples/lettering-wave.svg"),
    ),
    design(
        Category::Logos,
        ("Глубина", "Whale Sound"),
        (
            "Китовый хвост над волнами.",
            "A whale tail rising above the waves.",
        ),
        include_bytes!("../../../../examples/logo-sound.svg"),
    ),
    design(
        Category::Patterns,
        ("Плетение", "Weave"),
        (
            "Переплетённые ленты из меди и бирюзы.",
            "Interlocking copper and turquoise ribbons.",
        ),
        include_bytes!("../../../../examples/pattern-weave.svg"),
    ),
    tattoo(
        ("Змей", "Serpent"),
        (
            "Силуэт змеи с крупными просветами.",
            "A coiled snake with bold negative space.",
        ),
        include_bytes!("../../../../examples/tattoo-serpent.svg"),
    ),
    tattoo(
        ("Ворон", "Raven"),
        ("Чёрный ворон в полёте.", "A black raven in flight."),
        include_bytes!("../../../../examples/tattoo-raven.svg"),
    ),
    tattoo(
        ("Олдскульный кинжал", "Traditional Dagger"),
        (
            "Крупный контур, сталь и бордовый акцент.",
            "Bold outlines, steel and a burgundy accent.",
        ),
        include_bytes!("../../../../examples/tattoo-trad-dagger.svg"),
    ),
    tattoo(
        ("Затмение", "Eclipse"),
        (
            "Солнечный диск с лучами и просветом.",
            "A sun disc with cutouts and radial rays.",
        ),
        include_bytes!("../../../../examples/tattoo-sunburst.svg"),
    ),
    camo(
        ("Камуфляж в стиле MultiCam", "MultiCam-style Camo"),
        (
            "Неровные песочные, оливковые и коричневые пятна.",
            "Organic tan, olive and brown patches.",
        ),
        include_bytes!("../../../../examples/camo-multicam.svg"),
        ("MultiCam", "MultiCam"),
    ),
    camo(
        ("Камуфляж в стиле ЕМР", "EMR-style Camo"),
        (
            "Приглушённая зелёная цифра.",
            "Muted green digital pixel clusters.",
        ),
        include_bytes!("../../../../examples/camo-emr.svg"),
        ("ЕМР", "EMR"),
    ),
    camo(
        ("Лесной камуфляж", "Forest Camo"),
        (
            "Зелёные и коричневые пятна.",
            "Green and brown woodland patches.",
        ),
        include_bytes!("../../../../examples/camo-forest.svg"),
        ("Лес", "Forest"),
    ),
    camo(
        ("Зимний камуфляж", "Winter Camo"),
        (
            "Снежно-серая осколочная графика.",
            "Angular snow-grey patches.",
        ),
        include_bytes!("../../../../examples/camo-snow.svg"),
        ("Зима", "Winter"),
    ),
    camo(
        ("Пустынный камуфляж", "Desert Camo"),
        ("Песочно-коричневый рисунок.", "Sand-and-brown patches."),
        include_bytes!("../../../../examples/camo-desert.svg"),
        ("Пустыня", "Desert"),
    ),
    camo(
        ("Ночной камуфляж", "Urban Camo"),
        ("Тёмно-графитовый рисунок.", "Dark charcoal pattern."),
        include_bytes!("../../../../examples/camo-urban.svg"),
        ("Город", "Urban"),
    ),
    tattoo(
        ("Last Light", "Last Light"),
        ("Горный хребет в тёплой палитре.", "Warm mountain crest."),
        include_bytes!("../../../../examples/last-light.svg"),
    ),
    tattoo(
        ("Tide Mark", "Tide Mark"),
        (
            "Тонкие линии с цветовым акцентом.",
            "Fine linework with a rust accent.",
        ),
        include_bytes!("../../../../examples/tide-mark.svg"),
    ),
    tattoo(
        ("Wayfinder", "Wayfinder"),
        (
            "Контрастный геометрический компас.",
            "High-contrast geometric compass.",
        ),
        include_bytes!("../../../../examples/wayfinder.svg"),
    ),
];

// Only the two display languages vary; saved references never use a translated label or grid offset.
#[derive(Clone, Copy)]
enum Design {
    Builtin(&'static Preset),
    Custom(usize),
}

pub(super) struct Library {
    store: Store,
    category: Category,
    query: String,
    results: Vec<Design>,
    refresh: bool,
    preview: Option<Design>,
    // None until opened; Some(None) after a failed decode so we never retry on every frame.
    large: Option<Option<egui::TextureHandle>>,
    dark_preview: bool,
    pending: Option<store::Job>,
}

impl Default for Library {
    fn default() -> Self {
        Self::new(Store::default())
    }
}

impl Library {
    fn new(store: Store) -> Self {
        Self {
            store,
            category: Category::All,
            query: String::new(),
            results: Vec::new(),
            refresh: true,
            preview: None,
            large: None,
            dark_preview: false,
            pending: None,
        }
    }

    fn select(&mut self, category: Category) {
        self.category = category;
        self.query.clear();
        self.refresh = true;
        self.preview = None;
        self.large = None;
    }

    fn results(&mut self) {
        self.results.clear();
        let category = self.category;
        let query = self.query.to_lowercase();
        let items = &self.store.items;
        let matches = |design: Design| {
            let group = design.category();
            if !matches!(
                category,
                Category::All | Category::Favorites | Category::Recent
            ) && group != category
            {
                return false;
            }
            if category == Category::Favorites && !items.favorites.contains(items.key(design)) {
                return false;
            }
            if query.trim().is_empty() {
                return true;
            }
            let mut searchable = format!("{} {}", group.label(Lang::Ru), group.label(Lang::En));
            match design {
                Design::Builtin(p) => {
                    for field in [p.title.0, p.title.1, p.description.0, p.description.1] {
                        searchable.push(' ');
                        searchable.push_str(field);
                    }
                    if let Some((ru, en)) = p.camo_button {
                        searchable.push(' ');
                        searchable.push_str(ru);
                        searchable.push(' ');
                        searchable.push_str(en);
                    }
                }
                Design::Custom(index) => {
                    searchable.push(' ');
                    searchable.push_str(&items.custom[index].title);
                }
            }
            let lower = searchable.to_lowercase();
            query.split_whitespace().all(|word| lower.contains(word))
        };
        if category == Category::Recent {
            for id in &items.recent {
                if let Some(design) = items.lookup(id)
                    && matches(design)
                {
                    self.results.push(design);
                }
            }
        } else {
            let local = (0..items.custom.len()).rev().map(Design::Custom);
            let builtin = EXAMPLES.iter().map(Design::Builtin);
            self.results
                .extend(local.chain(builtin).filter(|design| matches(*design)));
        }
        self.refresh = false;
    }
}

impl Design {
    fn category(self) -> Category {
        match self {
            Self::Builtin(p) => p.category,
            Self::Custom(_) => Category::Custom,
        }
    }
}

impl Studio {
    pub(super) fn open_library(&mut self, category: Category) {
        self.library.select(category);
        self.page = Page::Library;
    }

    pub(super) fn preview_preset(&mut self, preset: &Preset) {
        self.open_library(preset.category);
        self.library.preview = self.library.store.items.lookup(preset.title.1);
    }

    fn remember_design(&mut self, id: &str) {
        if let Err(error) = self.library.store.remember(id) {
            self.fail(format!(
                "{}: {error}",
                tr(
                    self.prefs.lang,
                    "Не удалось сохранить историю дизайнов",
                    "Could not save design history"
                )
            ));
        }
        self.library.refresh = true;
    }

    pub(super) fn record_library_use(&mut self, path: &Path) {
        if let Some(id) = self.library.store.pack_id(path) {
            self.remember_design(id);
        }
    }

    pub(super) fn apply_preset(&mut self, preset: &Preset, jump_to_paint: bool) {
        let lang = self.prefs.lang;
        let name = tr(lang, preset.title.0, preset.title.1);
        match art::decode(preset.bytes) {
            Ok(image) => {
                let before = self.project.layers.len();
                // Fit adds transparent bands to a square pattern on the portrait canvas.
                let mode = if preset.camo_button.is_some() {
                    body::Mode::Fill
                } else {
                    body::Mode::Fit
                };
                self.add_art(name.to_owned(), image, mode);
                if self.project.layers.len() == before {
                    return;
                }
                #[cfg(windows)]
                {
                    self.external_paint.solid = false;
                    if preset.camo_button.is_some() {
                        self.external_paint.configure_camo(lang);
                    }
                }
                if jump_to_paint {
                    self.page = Page::Paint;
                }
                self.remember_design(preset.title.1);
            }
            Err(error) => self.fail(format!(
                "{}: {error}",
                tr(
                    lang,
                    "Не удалось прочитать дизайн",
                    "Could not decode design"
                )
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn artwork_decodes_with_distinct_keys_visible_shapes_and_opaque_camo() {
        let mut keys = std::collections::HashSet::new();
        for p in EXAMPLES {
            let name = p.title.1;
            assert!(keys.insert(name), "ambiguous saved key: {name}");
            let image = art::decode(p.bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
            let first = *image.get_pixel(0, 0);
            assert!(
                image
                    .pixels()
                    .any(|pixel| pixel[3] > 128 && *pixel != first),
                "blank: {name}"
            );
            if p.camo_button.is_some() {
                assert!(image.pixels().all(|pixel| pixel[3] == 255), "gaps: {name}");
            }
        }
    }

    #[test]
    fn search_combines_languages_and_category_with_recent_order() {
        let tmp = tempfile::tempdir().unwrap();
        let mut library = Library::new(Store::load(tmp.path().into()).unwrap());
        library.select(Category::Recent);
        library.store.items.recent = vec!["Reed Camo".into(), "Koi".into(), "Basalt Camo".into()];
        library.query = "  КАМУФЛЯЖ Camo ".into();
        library.results();
        let keys = library
            .results
            .iter()
            .map(|design| library.store.items.key(*design))
            .collect::<Vec<_>>();
        assert_eq!(keys, ["Reed Camo", "Basalt Camo"]);
        library.select(Category::Tattoos);
        library.query = "КАМУФЛЯЖ".into();
        library.results();
        assert!(library.results.is_empty());
    }
}
