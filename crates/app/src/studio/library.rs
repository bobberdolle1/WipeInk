mod camo_studio;
mod community;
mod gallery;
mod store;

use std::path::Path;
use std::sync::Arc;

use eframe::egui;
use wipeink_core::{
    art, body,
    project::{self, Asset, Layer, Project, Source},
};

use super::{
    Page, Studio,
    i18n::{Lang, tr},
};
use camo_studio::CamoStudio;
use community::CommunityCatalog;
use store::Store;

type Text = (&'static str, &'static str);

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Category {
    #[default]
    All,
    Community,
    Tattoos,
    Sleeves,
    Kits,
    Patterns,
    Camo,
    Logos,
    Lettering,
    Custom,
    Favorites,
    Recent,
}

impl Category {
    const ALL: [Self; 12] = [
        Self::All,
        Self::Community,
        Self::Tattoos,
        Self::Sleeves,
        Self::Kits,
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
            Self::Community => tr(lang, "Сообщество", "Community"),
            Self::Tattoos => tr(lang, "Татуировки", "Tattoos"),
            Self::Sleeves => tr(lang, "Рукава", "Sleeves"),
            Self::Kits => tr(lang, "Комплекты", "Kits"),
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

pub(super) const fn sleeve(title: Text, description: Text, bytes: &'static [u8]) -> Preset {
    design(Category::Sleeves, title, description, bytes)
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
        ("Универсальный Rust (все биомы)", "Rust All-Biome Camo"),
        (
            "Сбалансированный камуфляж для леса, пустыни, снега и монументов в цветах Rust.",
            "Disruptive multi-terrain camo matched to Rust swatches for all biomes.",
        ),
        include_bytes!("../../../../examples/camo-rust-allbiome.svg"),
        ("Все биомы", "All-Biome"),
    ),
];

pub(super) const EXAMPLES: &[Preset] = &[
    FEATURED[0],
    FEATURED[1],
    FEATURED[2],
    FEATURED[3],
    camo(
        ("Камышовый камуфляж", "Reed Camo"),
        (
            "Диагональные листья сухого тростника.",
            "Slashes of dry reeds and olive leaves.",
        ),
        include_bytes!("../../../../examples/camo-reed.svg"),
        ("Камыш", "Reed"),
    ),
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
    sleeve(
        ("Чешуя дракона", "Dragon Scale Sleeve"),
        (
            "Алая и стальная чешуя дракона на весь рукав.",
            "Crimson and steel dragon scale full-sleeve wrap.",
        ),
        include_bytes!("../../../../examples/sleeve-dragon-scale.svg"),
    ),
    sleeve(
        ("Кибер-схема", "Cyber Circuit Sleeve"),
        (
            "Неоновые дорожки и бронепластины кибер-рукава.",
            "Cyan circuit traces across dark cyber armor plates.",
        ),
        include_bytes!("../../../../examples/sleeve-cyber-circuit.svg"),
    ),
    sleeve(
        ("Скандинавские руны", "Nordic Runes Sleeve"),
        (
            "Бронзовая вязь и рунический орнамент.",
            "Bronze knotwork and carved Nordic runes.",
        ),
        include_bytes!("../../../../examples/sleeve-nordic-runes.svg"),
    ),
    sleeve(
        ("Волны Они", "Oni Waves Sleeve"),
        (
            "Японские штормовые волны и лик демона.",
            "Stormy Japanese waves paired with an Oni motif.",
        ),
        include_bytes!("../../../../examples/sleeve-oni-waves.svg"),
    ),
    sleeve(
        ("Шипы и роза", "Barbed Rose Sleeve"),
        (
            "Алые розы в колючей проволоке.",
            "Crimson roses entangled in barbed wire.",
        ),
        include_bytes!("../../../../examples/sleeve-barbed-rose.svg"),
    ),
    sleeve(
        ("Трайбл-пламя", "Tribal Flame Sleeve"),
        (
            "Острые языки градиентного пламени.",
            "Sharp tribal flames in amber and crimson.",
        ),
        include_bytes!("../../../../examples/sleeve-tribal-flame.svg"),
    ),
    tattoo(
        ("Маска Они", "Oni Mask"),
        (
            "Алая маска демона с рогами и клыками.",
            "Crimson demon mask with horns and fangs.",
        ),
        include_bytes!("../../../../examples/tattoo-oni-mask.svg"),
    ),
    tattoo(
        ("Волчий герб", "Wolf Crest"),
        (
            "Симметричная голова волка в стальной палитре.",
            "Symmetrical wolf emblem in slate steel tones.",
        ),
        include_bytes!("../../../../examples/tattoo-wolf-crest.svg"),
    ),
    tattoo(
        ("Коронованный череп", "Crowned Skull"),
        (
            "Костяной череп под золотой короной.",
            "Bone skull beneath a spiked golden crown.",
        ),
        include_bytes!("../../../../examples/tattoo-skull-crown.svg"),
    ),
    tattoo(
        ("Феникс", "Phoenix"),
        (
            "Пылающая птица с расправленными крыльями.",
            "Blazing phoenix rising with spread wings.",
        ),
        include_bytes!("../../../../examples/tattoo-phoenix.svg"),
    ),
    tattoo(
        ("Якорь с канатом", "Anchor & Rope"),
        (
            "Стальной морской якорь, обвитый канатом.",
            "Steel naval anchor wrapped in heavy rope.",
        ),
        include_bytes!("../../../../examples/tattoo-anchor-rope.svg"),
    ),
    tattoo(
        ("Катана и луна", "Katana Moon"),
        (
            "Клинок катаны на фоне огненной луны.",
            "Katana blade crossing a glowing crimson moon.",
        ),
        include_bytes!("../../../../examples/tattoo-katana-moon.svg"),
    ),
    tattoo(
        ("Паутина", "Spider Web"),
        (
            "Графичная радиальная паутина.",
            "Crisp blackwork radial spider web.",
        ),
        include_bytes!("../../../../examples/tattoo-spider-web.svg"),
    ),
    tattoo(
        ("Роза ветров", "Compass Rose"),
        (
            "Золотая звезда навигатора.",
            "Golden nautical compass star.",
        ),
        include_bytes!("../../../../examples/tattoo-compass-rose.svg"),
    ),
    design(
        Category::Logos,
        ("Щит опасности", "Hazard Shield"),
        (
            "Жёлто-чёрный тактический щит тревоги.",
            "Yellow and black tactical hazard shield.",
        ),
        include_bytes!("../../../../examples/logo-hazard-shield.svg"),
    ),
    design(
        Category::Logos,
        ("Железный медведь", "Iron Bear"),
        (
            "Металлический профиль медведя.",
            "Brushed steel bear emblem.",
        ),
        include_bytes!("../../../../examples/logo-iron-bear.svg"),
    ),
    design(
        Category::Logos,
        ("Молния Вольт", "Volt Bolt"),
        (
            "Ярко-золотой разряд молнии.",
            "High-voltage golden lightning emblem.",
        ),
        include_bytes!("../../../../examples/logo-volt-bolt.svg"),
    ),
    design(
        Category::Logos,
        ("Спартанский шлем", "Spartan Helm"),
        (
            "Бронзовый шлем с гребнем.",
            "Bronze crested spartan helmet.",
        ),
        include_bytes!("../../../../examples/logo-spartan-helm.svg"),
    ),
    design(
        Category::Logos,
        ("Кобальтовая шестерня", "Cobalt Gear"),
        (
            "Индустриальная шестерня в синих тонах.",
            "Cobalt blue industrial gear crest.",
        ),
        include_bytes!("../../../../examples/logo-cobalt-gear.svg"),
    ),
    design(
        Category::Patterns,
        ("Гекса-броня", "Hex Armor"),
        (
            "Тёмные шестиугольные ячейки композитной брони.",
            "Dark hexagonal composite armor plates.",
        ),
        include_bytes!("../../../../examples/pattern-hex-armor.svg"),
    ),
    design(
        Category::Patterns,
        ("Сэйгайха", "Seigaiha Waves"),
        (
            "Традиционные японские концентрические волны.",
            "Traditional Japanese concentric wave pattern.",
        ),
        include_bytes!("../../../../examples/pattern-japanese-seigaiha.svg"),
    ),
    design(
        Category::Patterns,
        ("Опасные полосы", "Hazard Stripes"),
        (
            "Диагональная жёлто-чёрная предупреждающая разметка.",
            "Diagonal yellow and charcoal hazard stripes.",
        ),
        include_bytes!("../../../../examples/pattern-hazard-stripes.svg"),
    ),
    design(
        Category::Lettering,
        ("Рейд · RAID", "RAID"),
        (
            "Огненная надпись для рейдового отряда.",
            "Fiery stencil lettering for raid squads.",
        ),
        include_bytes!("../../../../examples/lettering-raid.svg"),
    ),
    design(
        Category::Lettering,
        ("Сейф · SAFE", "SAFE"),
        (
            "Изумрудная метка безопасной зоны.",
            "Emerald tag for safe zones and bases.",
        ),
        include_bytes!("../../../../examples/lettering-safe.svg"),
    ),
    design(
        Category::Lettering,
        ("ГГ · GG", "GG"),
        ("Неоновый градиентный тег.", "Neon cyan-to-magenta GG tag."),
        include_bytes!("../../../../examples/lettering-gg.svg"),
    ),
    sleeve(
        ("Биомеханика", "Biomech Sleeve"),
        (
            "Поршни, бронеплиты и оранжевый индикатор.",
            "Mechanical pistons, armor plates and amber cores.",
        ),
        include_bytes!("../../../../examples/sleeve-biomech.svg"),
    ),
    sleeve(
        ("Броня самурая", "Samurai Armor Sleeve"),
        (
            "Слоистые ламеллярные пластины в карминном и чёрном цвете.",
            "Layered crimson and obsidian samurai armor plates.",
        ),
        include_bytes!("../../../../examples/sleeve-samurai-armor.svg"),
    ),
    tattoo(
        ("Крылья на грудь", "Chest Wings"),
        (
            "Широкие симметричные крылья для груди и верха спины.",
            "Wide symmetrical spread wings for chest or upper back.",
        ),
        include_bytes!("../../../../examples/tattoo-chest-wings.svg"),
    ),
    tattoo(
        ("Дракон на спину", "Back Dragon"),
        (
            "Изогнутый дракон на фоне алого круга.",
            "Coiled dragon silhouette over a crimson sun.",
        ),
        include_bytes!("../../../../examples/tattoo-back-dragon.svg"),
    ),
];

#[derive(Clone, Copy)]
pub(super) struct KitLayer {
    pub(super) name: Text,
    pub(super) bytes: &'static [u8],
    pub(super) region: body::Region,
    pub(super) mode: body::Mode,
    pub(super) scale: f32,
    pub(super) offset: [f32; 2],
    pub(super) mirror: bool,
}

#[derive(Clone, Copy)]
pub(super) struct PresetKit {
    pub(super) id: &'static str,
    pub(super) title: Text,
    pub(super) description: Text,
    pub(super) layers: &'static [KitLayer],
}

pub(super) const KITS: &[PresetKit] = &[
    PresetKit {
        id: "cyber-raider",
        title: ("Кибер-рейдер", "Cyber Raider"),
        description: (
            "Щит на грудь, тег RAID на спину и парные кибер-рукава.",
            "Hazard shield chest, RAID back tag, and mirrored cyber sleeves.",
        ),
        layers: &[
            KitLayer {
                name: ("Щит опасности", "Hazard Shield"),
                bytes: include_bytes!("../../../../examples/logo-hazard-shield.svg"),
                region: body::Region::Chest,
                mode: body::Mode::Fit,
                scale: 0.9,
                offset: [0.0, 0.0],
                mirror: false,
            },
            KitLayer {
                name: ("Рейд · RAID", "RAID"),
                bytes: include_bytes!("../../../../examples/lettering-raid.svg"),
                region: body::Region::UpperBack,
                mode: body::Mode::Fit,
                scale: 1.0,
                offset: [0.0, -0.05],
                mirror: false,
            },
            KitLayer {
                name: ("Кибер-схема (Л)", "Cyber Circuit (L)"),
                bytes: include_bytes!("../../../../examples/sleeve-cyber-circuit.svg"),
                region: body::Region::LeftUpperArm,
                mode: body::Mode::Fit,
                scale: 1.0,
                offset: [0.0, 0.0],
                mirror: false,
            },
            KitLayer {
                name: ("Кибер-схема (П)", "Cyber Circuit (R)"),
                bytes: include_bytes!("../../../../examples/sleeve-cyber-circuit.svg"),
                region: body::Region::LeftUpperArm.mirrored(),
                mode: body::Mode::Fit,
                scale: 1.0,
                offset: [0.0, 0.0],
                mirror: true,
            },
        ],
    },
    PresetKit {
        id: "nordic-warrior",
        title: ("Северный воин", "Nordic Warrior"),
        description: (
            "Волчий герб, ворон на спине и скандинавские руны на обеих руках.",
            "Wolf crest chest, raven back piece, and mirrored rune sleeves.",
        ),
        layers: &[
            KitLayer {
                name: ("Волчий герб", "Wolf Crest"),
                bytes: include_bytes!("../../../../examples/tattoo-wolf-crest.svg"),
                region: body::Region::Chest,
                mode: body::Mode::Fit,
                scale: 0.95,
                offset: [0.0, 0.0],
                mirror: false,
            },
            KitLayer {
                name: ("Ворон", "Raven"),
                bytes: include_bytes!("../../../../examples/tattoo-raven.svg"),
                region: body::Region::UpperBack,
                mode: body::Mode::Fit,
                scale: 1.0,
                offset: [0.0, 0.0],
                mirror: false,
            },
            KitLayer {
                name: ("Скандинавские руны (Л)", "Nordic Runes (L)"),
                bytes: include_bytes!("../../../../examples/sleeve-nordic-runes.svg"),
                region: body::Region::LeftUpperArm,
                mode: body::Mode::Fit,
                scale: 1.0,
                offset: [0.0, 0.0],
                mirror: false,
            },
            KitLayer {
                name: ("Скандинавские руны (П)", "Nordic Runes (R)"),
                bytes: include_bytes!("../../../../examples/sleeve-nordic-runes.svg"),
                region: body::Region::LeftUpperArm.mirrored(),
                mode: body::Mode::Fit,
                scale: 1.0,
                offset: [0.0, 0.0],
                mirror: true,
            },
        ],
    },
    PresetKit {
        id: "storm-yakuza",
        title: ("Шторм Якудза", "Storm Yakuza"),
        description: (
            "Маска Они, карп кои на спину, катана и парные рукава с волнами.",
            "Oni mask chest, koi back, katana abdomen, and mirrored wave sleeves.",
        ),
        layers: &[
            KitLayer {
                name: ("Маска Они", "Oni Mask"),
                bytes: include_bytes!("../../../../examples/tattoo-oni-mask.svg"),
                region: body::Region::Chest,
                mode: body::Mode::Fit,
                scale: 0.9,
                offset: [0.0, 0.0],
                mirror: false,
            },
            KitLayer {
                name: ("Карп кои", "Koi"),
                bytes: include_bytes!("../../../../examples/tattoo-koi.svg"),
                region: body::Region::UpperBack,
                mode: body::Mode::Fit,
                scale: 1.0,
                offset: [0.0, 0.0],
                mirror: false,
            },
            KitLayer {
                name: ("Катана и луна", "Katana Moon"),
                bytes: include_bytes!("../../../../examples/tattoo-katana-moon.svg"),
                region: body::Region::Abdomen,
                mode: body::Mode::Fit,
                scale: 0.85,
                offset: [0.0, 0.0],
                mirror: false,
            },
            KitLayer {
                name: ("Волны Они (Л)", "Oni Waves (L)"),
                bytes: include_bytes!("../../../../examples/sleeve-oni-waves.svg"),
                region: body::Region::LeftForearm,
                mode: body::Mode::Fit,
                scale: 1.0,
                offset: [0.0, 0.0],
                mirror: false,
            },
            KitLayer {
                name: ("Волны Они (П)", "Oni Waves (R)"),
                bytes: include_bytes!("../../../../examples/sleeve-oni-waves.svg"),
                region: body::Region::LeftForearm.mirrored(),
                mode: body::Mode::Fit,
                scale: 1.0,
                offset: [0.0, 0.0],
                mirror: true,
            },
        ],
    },
    PresetKit {
        id: "tactical-camo",
        title: ("Тактический камуфляж", "Tactical Camo Kit"),
        description: (
            "Мультикам на торс и гекса-броня на оба предплечья.",
            "MultiCam torso wrap with mirrored hex armor sleeves.",
        ),
        layers: &[
            KitLayer {
                name: ("Камуфляж MultiCam (грудь)", "MultiCam (Chest)"),
                bytes: include_bytes!("../../../../examples/camo-multicam.svg"),
                region: body::Region::Chest,
                mode: body::Mode::Fill,
                scale: 1.0,
                offset: [0.0, 0.0],
                mirror: false,
            },
            KitLayer {
                name: ("Камуфляж MultiCam (спина)", "MultiCam (Back)"),
                bytes: include_bytes!("../../../../examples/camo-multicam.svg"),
                region: body::Region::UpperBack,
                mode: body::Mode::Fill,
                scale: 1.0,
                offset: [0.0, 0.0],
                mirror: false,
            },
            KitLayer {
                name: ("Гекса-броня (Л)", "Hex Armor (L)"),
                bytes: include_bytes!("../../../../examples/pattern-hex-armor.svg"),
                region: body::Region::LeftUpperArm,
                mode: body::Mode::Fill,
                scale: 1.0,
                offset: [0.0, 0.0],
                mirror: false,
            },
            KitLayer {
                name: ("Гекса-броня (П)", "Hex Armor (R)"),
                bytes: include_bytes!("../../../../examples/pattern-hex-armor.svg"),
                region: body::Region::LeftUpperArm.mirrored(),
                mode: body::Mode::Fill,
                scale: 1.0,
                offset: [0.0, 0.0],
                mirror: true,
            },
        ],
    },
    PresetKit {
        id: "all-biome-ghost",
        title: ("Универсал (все биомы)", "All-Biome Ghost"),
        description: (
            "Единый камуфляж в цветах Rust для леса, пустыни, снега и монументов.",
            "Unified Rust all-biome disruptive camo wrap across torso and arms.",
        ),
        layers: &[
            KitLayer {
                name: ("Универсал (грудь)", "All-Biome (Chest)"),
                bytes: include_bytes!("../../../../examples/camo-rust-allbiome.svg"),
                region: body::Region::Chest,
                mode: body::Mode::Fill,
                scale: 1.0,
                offset: [0.0, 0.0],
                mirror: false,
            },
            KitLayer {
                name: ("Универсал (спина)", "All-Biome (Back)"),
                bytes: include_bytes!("../../../../examples/camo-rust-allbiome.svg"),
                region: body::Region::UpperBack,
                mode: body::Mode::Fill,
                scale: 1.0,
                offset: [0.0, 0.0],
                mirror: false,
            },
            KitLayer {
                name: ("Универсал (Л рука)", "All-Biome (L Arm)"),
                bytes: include_bytes!("../../../../examples/camo-rust-allbiome.svg"),
                region: body::Region::LeftUpperArm,
                mode: body::Mode::Fill,
                scale: 1.0,
                offset: [0.0, 0.0],
                mirror: false,
            },
            KitLayer {
                name: ("Универсал (П рука)", "All-Biome (R Arm)"),
                bytes: include_bytes!("../../../../examples/camo-rust-allbiome.svg"),
                region: body::Region::LeftUpperArm.mirrored(),
                mode: body::Mode::Fill,
                scale: 1.0,
                offset: [0.0, 0.0],
                mirror: true,
            },
        ],
    },
    PresetKit {
        id: "biomech-raider",
        title: ("Биомеханика", "Bio-Mech Raider"),
        description: (
            "Крылья на грудь, дракон на спину и парные рукава биомеханики.",
            "Chest wings, back dragon centerpiece, and mirrored biomech sleeves.",
        ),
        layers: &[
            KitLayer {
                name: ("Крылья на грудь", "Chest Wings"),
                bytes: include_bytes!("../../../../examples/tattoo-chest-wings.svg"),
                region: body::Region::Chest,
                mode: body::Mode::Fit,
                scale: 1.05,
                offset: [0.0, 0.0],
                mirror: false,
            },
            KitLayer {
                name: ("Дракон на спину", "Back Dragon"),
                bytes: include_bytes!("../../../../examples/tattoo-back-dragon.svg"),
                region: body::Region::UpperBack,
                mode: body::Mode::Fit,
                scale: 1.0,
                offset: [0.0, 0.05],
                mirror: false,
            },
            KitLayer {
                name: ("Биомеханика (Л)", "Biomech (L)"),
                bytes: include_bytes!("../../../../examples/sleeve-biomech.svg"),
                region: body::Region::LeftUpperArm,
                mode: body::Mode::Fit,
                scale: 1.0,
                offset: [0.0, 0.0],
                mirror: false,
            },
            KitLayer {
                name: ("Биомеханика (П)", "Biomech (R)"),
                bytes: include_bytes!("../../../../examples/sleeve-biomech.svg"),
                region: body::Region::LeftUpperArm.mirrored(),
                mode: body::Mode::Fit,
                scale: 1.0,
                offset: [0.0, 0.0],
                mirror: true,
            },
        ],
    },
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
    camo: CamoStudio,
    community: CommunityCatalog,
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
            camo: CamoStudio::default(),
            community: CommunityCatalog::default(),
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

    pub(super) fn apply_kit(&mut self, kit: &PresetKit, jump_to_paint: bool) {
        let lang = self.prefs.lang;
        if self.project.layers.len() + kit.layers.len() > project::MAX_LAYERS {
            self.fail(tr(
                lang,
                "Достигнут лимит слоёв проекта. Удалите лишние слои.",
                "Project layer limit reached.",
            ));
            return;
        }
        let mut decoded_assets: Vec<(*const u8, usize, Text, Arc<image::RgbaImage>)> = Vec::new();
        let mut added_pixels: u64 = 0;
        let mut layer_specs = Vec::with_capacity(kit.layers.len());
        for layer in kit.layers {
            let ptr = layer.bytes.as_ptr();
            let asset_offset = if let Some((_, offset, _, _)) = decoded_assets
                .iter()
                .find(|(seen_ptr, _, _, _)| *seen_ptr == ptr)
            {
                *offset
            } else {
                let image = match art::decode(layer.bytes) {
                    Ok(image) => image,
                    Err(error) => {
                        self.fail(format!(
                            "{}: {error}",
                            tr(
                                lang,
                                "Не удалось прочитать дизайн",
                                "Could not decode design"
                            )
                        ));
                        return;
                    }
                };
                added_pixels += u64::from(image.width()) * u64::from(image.height());
                let offset = decoded_assets.len();
                decoded_assets.push((ptr, offset, layer.name, Arc::new(image)));
                offset
            };
            layer_specs.push((layer, asset_offset));
        }
        let current_pixels: u64 = self
            .project
            .assets
            .iter()
            .map(|asset| u64::from(asset.image.width()) * u64::from(asset.image.height()))
            .sum();
        if self.project.assets.len() + decoded_assets.len() > project::MAX_ASSETS
            || current_pixels + added_pixels > project::MAX_TOTAL_PIXELS
        {
            self.fail(tr(
                lang,
                "Достигнут лимит слоёв проекта. Удалите лишние слои.",
                "Project image budget reached.",
            ));
            return;
        }

        self.checkpoint();
        let base_asset = self.project.assets.len();
        if self.project.assets.is_empty() || self.project.title == Project::default().title {
            self.project.title = tr(lang, kit.title.0, kit.title.1).to_owned();
        }
        for (_, _, asset_name, image) in decoded_assets {
            self.project.assets.push(Asset {
                name: tr(lang, asset_name.0, asset_name.1).to_owned(),
                image,
            });
        }
        for (layer, asset_offset) in layer_specs {
            self.project.layers.push(Layer {
                asset: base_asset + asset_offset,
                name: tr(lang, layer.name.0, layer.name.1).to_owned(),
                settings: art::Adjustments {
                    style: art::Style::FullColor,
                    ..Default::default()
                },
                placement: body::Placement {
                    region: layer.region,
                    scale: layer.scale,
                    rotation: 0.0,
                    offset: layer.offset,
                    mirror: layer.mirror,
                    mode: layer.mode,
                },
                ..Layer::default()
            });
        }
        self.project.source = Source::Mannequin;
        self.prefs.source = Source::Mannequin;
        self.prefs.save();
        self.textures.layout = None;
        self.project.selected = self.project.layers.len() - 1;
        #[cfg(windows)]
        {
            self.external_paint.solid = false;
        }
        self.page = if jump_to_paint {
            Page::Paint
        } else {
            Page::Designer
        };
        self.changed();
        self.tell(format!(
            "{}: {}",
            tr(lang, "Комплект применён", "Kit applied"),
            tr(lang, kit.title.0, kit.title.1)
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn artwork_decodes_with_distinct_keys_visible_shapes_and_opaque_camo() {
        assert_eq!(EXAMPLES.len(), 60);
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

    #[test]
    fn kits_decode_layers_and_mirror_arm_regions() {
        assert_eq!(KITS.len(), 6);
        let mut ids = std::collections::HashSet::new();
        for kit in KITS {
            assert!(ids.insert(kit.id), "duplicate kit id: {}", kit.id);
            assert!(
                (3..=5).contains(&kit.layers.len()),
                "kit {} has {} layers",
                kit.id,
                kit.layers.len()
            );
            let mut has_left = false;
            let mut has_mirrored_right = false;
            for layer in kit.layers {
                let decoded =
                    art::decode(layer.bytes).unwrap_or_else(|e| panic!("{}: {e}", kit.id));
                assert!(decoded.width() >= 64 && decoded.height() >= 64);
                match layer.region {
                    body::Region::LeftUpperArm | body::Region::LeftForearm => {
                        has_left = true;
                        assert!(!layer.mirror);
                    }
                    body::Region::RightUpperArm | body::Region::RightForearm => {
                        has_mirrored_right = true;
                        assert!(layer.mirror);
                    }
                    _ => {}
                }
            }
            assert!(
                has_left && has_mirrored_right,
                "kit {} missing arm pair",
                kit.id
            );
        }
    }
}
