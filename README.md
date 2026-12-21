<p align="center"><img src="assets/banner.svg" alt="WipeInk Tattoo Studio"></p>

<p align="center">
  <a href="https://github.com/bobberdolle1/WipeInk/releases/tag/v0.8.0"><img src="https://img.shields.io/github/v/release/bobberdolle1/WipeInk?color=f58b56&label=Release&style=flat-square" alt="Latest release"></a>
  <a href="https://github.com/bobberdolle1/WipeInk/releases"><img src="https://img.shields.io/github/downloads/bobberdolle1/WipeInk/total?color=3d4048&label=Downloads&style=flat-square" alt="Total downloads"></a>
  <img src="https://img.shields.io/badge/Platform-Windows%20x64-3d4048?style=flat-square" alt="Windows x64">
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-3d4048?style=flat-square" alt="MIT License"></a>
  <img src="https://img.shields.io/badge/Free%20%26%20Open%20Source-100%25-3fa36c?style=flat-square" alt="Free and Open Source">
</p>

# WipeInk

**[Download for Windows / Скачать для Windows](https://github.com/bobberdolle1/WipeInk/releases/download/v0.8.0/WipeInk-portable-win-x64.zip)** (x64, portable ZIP, 6.8 MB) · [Website / Сайт](https://bobberdolle1.github.io/WipeInk/) · [Check SHA-256 / Проверить файл](https://bobberdolle1.github.io/WipeInk/#verify)

Free open-source RU/EN studio on Windows x64 for Rust tattoos, wooden and metal signs, murals, full-body camo, and clan logos. Edit layered compositions locally, browse starter and community designs, generate custom camo textures, or run computer-vision mouse painting in Rust's Tattoo Chair and Sign editors.

Бесплатная открытая студия (RU/EN) для Windows x64: татуировки, деревянные и металлические таблички, муралы, камуфляж на всё тело и клановые логотипы для Rust. Можно собирать проекты из слоёв локально, брать готовые дизайны из каталога, генерировать свой камуфляж или наносить рисунок в редакторе Rust через компьютерное зрение.

[Как сделать тату в Раст из своего PNG](https://bobberdolle1.github.io/WipeInk/tattoo/) · [Как вписать картинку в табличку](https://bobberdolle1.github.io/WipeInk/signs/) · [Гравюра Хокусая на шести холстах](https://bobberdolle1.github.io/WipeInk/#wave)

<p align="center">
  <a href="#downloads">Downloads / Скачать</a> ·
  <a href="https://github.com/bobberdolle1/WipeInk/releases/download/v0.7.1/WipeInk-0.7.1-demo.mp4">Video Demo / Видео (31s)</a> ·
  <a href="#screenshots">Screenshots / Скриншоты</a> ·
  <a href="#community-catalog">Community / Каталог</a> ·
  <a href="#english">English</a> ·
  <a href="#русский">Русский</a> ·
  <a href="docs/USAGE.md">Guide / Руководство</a> ·
  <a href="CHANGELOG.md">Changelog</a> ·
  <a href="#build-from-source">Build</a>
</p>

<p align="center">
  <img src="assets/showcase-070.gif" alt="WipeInk 0.7.0 walkthrough: Community Catalog, Camo Studio, Mannequin Kits and Custom Packs">
</p>

## Highlights / Возможности

- **Tattoos, Signs & Murals / Тату, таблички и муралы:** Multi-brush TSP stroke routing, adaptive `Shift+LMB` Line Tool, Square Brush #4 for signs/paintings, ordered 2x2 Bayer dithering, and automatic Tattoo Chair T-pose switching during 4-angle Orbit passes.
- **Camo Studio / Студия камуфляжа:** Generate patterns from Rust's 32-swatch palette, including Flecktarn, Izlom and Yellow Dubok. Preview ink on skin or export a seamless 512×512 tile. / Выберите узор из палитры Rust, в том числе «Флектарн», «Излом» и «Жёлтый дубок». Примерьте его на коже или экспортируйте бесшовную текстуру 512×512.
- **60 Built-in Presets & 6 Kits / 60 пресетов и 6 комплектов:** Ready-to-use chest pieces, back dragons, sleeves, full-body armor kits (`All-Biome Ghost`, `Bio-Mech Raider`, `Cyber Raider`, `Nordic Warrior`, `Storm Yakuza`, `Tactical Camo Kit`), plus **Live Symmetry**, **Full sleeve** auto-wrap, **Solo**, and **Flatten visible**.
- **Community Catalog & Pack Sharing / Каталог сообщества (v0.7.0):** Browse starter vectors, refresh `community/catalog.json` from GitHub, install any entry directly into **Custom** in one click, or export `.wipeinkpack` files and catalog JSON snippets to share with other players.

## Screenshots

| Community Catalog (`v0.7.0`) | Camo Studio & All-Biome Rust (`v0.6.0+`) |
| --- | --- |
| ![WipeInk 0.7.0 Community Catalog](assets/community-070.png) | ![WipeInk Camo Studio All-Biome Rust preview](assets/camo-studio-070.png) |
| **Mannequin Kits & Design Library** | **Editor Live Symmetry & Layer Controls** |
| ![WipeInk 0.7.0 Design Library and Kits](assets/library-kits-070.png) | ![WipeInk Editor Live Symmetry](assets/symmetry-050.png) |

Video demo and in-game captures: [Video Demo (31s, 1080p60)](https://github.com/bobberdolle1/WipeInk/releases/download/v0.7.1/WipeInk-0.7.1-demo.mp4) · [Sign Paint](assets/sign-050.png) · [Tattoo Paint](assets/tattoo-050.png) · [v0.4.2 Demo](https://github.com/bobberdolle1/WipeInk/releases/download/v0.4.2/WipeInk-0.4.2-demo.mp4)

## Community Catalog

Want to add your own sign, tattoo, sleeve, camo pattern, or `.wipeinkpack` to **Library → Community**?
- **No Git required:** [Submit a Community Design](https://github.com/bobberdolle1/WipeInk/issues/new?template=submit_community_design.yml) via GitHub Issues (use **Export pack** + **Copy JSON** in **Library → Custom** and attach your file).
- **Via Pull Request:** Follow the step-by-step instructions in [community/README.md](community/README.md).

## Downloads

| Windows x64 | Features / Возможности |
| --- | --- |
| **[v0.8.0: Latest / Актуальная](https://github.com/bobberdolle1/WipeInk/releases/tag/v0.8.0)** | Black & Grey tattoos, 12-view Orbit checks, finer sign details and three new camo presets. / Тату в Black & Grey, проверка 12 ракурсов Orbit, более точная прорисовка табличек и три новых пресета камуфляжа. |
| [v0.7.1: Previous / Предыдущая](https://github.com/bobberdolle1/WipeInk/releases/tag/v0.7.1) | Fixed Orbit stopping when T-pose hands reach viewport edges and on slim leg side views (`Band::Legs`, views 9-12). / Исправлена остановка Orbit при касании краёв экрана кистями в Т-позе и на узких боковых ракурсах ног. |
| [v0.7.0](https://github.com/bobberdolle1/WipeInk/releases/tag/v0.7.0) | Community Catalog (8 starter designs, live GitHub refresh, category filters, one-click install to Custom) and `.wipeinkpack` / `catalog.json` sharing tools. / Каталог сообщества (8 стартовых дизайнов, обновление с GitHub, фильтры, установка в «Мои дизайны» в один клик) и экспорт `.wipeinkpack` / `catalog.json`. |
| [v0.6.0](https://github.com/bobberdolle1/WipeInk/releases/tag/v0.6.0) | Universal All-Biome Rust Camo, Camo Studio skin preview, 60 presets, 6 Kits, Live Symmetry, Full Sleeve, Solo/Flatten, and Orbit Auto T-Pose. / Единый камуфляж Rust для всех биомов, превью на коже в Camo Studio, 60 пресетов, 6 комплектов, синхронная симметрия, весь рукав, Solo/слияние и авто Т-поза в Orbit. |
| [v0.5.0](https://github.com/bobberdolle1/WipeInk/releases/tag/v0.5.0) | Camo Studio, 55 presets, Sleeves & Tattoo Kits, Mirror Symmetry, Square Brush #4, adaptive Line Tool (`Shift+LMB`), and linear `Core/Skin` tattoo model. / Студия камуфляжа, 55 пресетов, рукава и комплекты, зеркальная симметрия, квадратная кисть №4, адаптивный Line Tool (`Shift+ЛКМ`) и линейный шейдер `Core/Skin`. |
| [v0.4.2](https://github.com/bobberdolle1/WipeInk/releases/tag/v0.4.2) | Design library, canvas editing, automatic brush setup and camera controls. / Библиотека эскизов, редактирование на холсте, автоматическая настройка кисти и управление камерой. |
| [v0.4.1](https://github.com/bobberdolle1/WipeInk/releases/tag/v0.4.1) | Checked recovery, layer selection and editable packs. / Проверка чекпоинтов, выбор слоёв и редактируемые пакеты. |

[All releases / Все версии](https://github.com/bobberdolle1/WipeInk/releases)

**Before running / Перед запуском**

In **Assets**, download `WipeInk-portable-win-x64.zip` (includes notices) or `WipeInk.exe`, plus `SHA256SUMS.txt` **from the same release**. In the download folder, run the PowerShell command for your file.

В разделе **Assets** скачайте `WipeInk-portable-win-x64.zip` (с лицензиями) или `WipeInk.exe` и файл `SHA256SUMS.txt` **из того же релиза**. В папке загрузки выполните в PowerShell команду для своего файла.

```powershell
Get-FileHash -Algorithm SHA256 -LiteralPath .\WipeInk-portable-win-x64.zip
# or / или
Get-FileHash -Algorithm SHA256 -LiteralPath .\WipeInk.exe
```

Compare the output with `SHA256SUMS.txt` to verify file integrity. For the portable ZIP, extract the archive to a folder before opening `WipeInk.exe`.

Сверьте результат с `SHA256SUMS.txt` для проверки целостности файла. Для portable-версии сначала распакуйте ZIP-архив в папку, затем запускайте `WipeInk.exe`.

## English

1. Pick a stencil, camo pattern, kit or community design in **Library**, import an image (`Ctrl+I`), or paste (`Ctrl+V`).
2. Arrange layers, mirror sleeves, or tweak contrast and palette in **Editor**, then save a `.wipeink` project (`Ctrl+S`), `.wipeinkpack`, or PNG.
3. Switch to **Paint** (see [Paint Guide](docs/USAGE.md#english)). Start probes the active brush once, matches the 4x8 palette automatically, and routes strokes by brush size. Full Body Orbit switches into T-pose (when enabled) and paints all four sides across three heights. **Stop anytime with `Ctrl+Shift+F10` or `Esc`.**

## Русский

1. Выберите эскиз, камуфляж, комплект или работу из каталога сообщества в **Библиотеке**, откройте картинку (`Ctrl+I`) или вставьте из буфера (`Ctrl+V`).
2. Настройте слои, зеркальные рукава или цвета в **Редакторе**, затем сохраните проект `.wipeink` (`Ctrl+S`), пак `.wipeinkpack` или PNG.
3. Перейдите в **Нанесение** (подробнее в [руководстве](docs/USAGE.md#русский)). При первом запуске программа сама замеряет кисть, находит палитру 4x8 и распределяет штрихи по размеру кисти. В режиме «Всё тело» (Orbit) перед стартом автоматически включается Т-поза, а модель прокрашивается с четырёх сторон. **Остановка в любой момент: `Ctrl+Shift+F10` или `Esc`.**

## Build from source

Windows x64. The workspace declares Rust 1.95 as its minimum; Windows CI and packaging use Rust 1.98.0 MSVC. Install the Visual Studio Build Tools C++ workload and a Windows SDK.

```powershell
cargo +1.98.0-x86_64-pc-windows-msvc build --locked --release -p wipeink-app --bin WipeInk
```

The v0.6.0 - v0.7.1 downloads use MinGW-w64 and `rust-lld` instead of MSVC. To build this target, put MinGW-w64 on `PATH` and use a separate PowerShell session:

```powershell
$env:RUSTFLAGS = "-C linker=$env:USERPROFILE\.rustup\toolchains\stable-x86_64-pc-windows-gnu\lib\rustlib\x86_64-pc-windows-gnu\bin\rust-lld.exe -C linker-flavor=ld.lld"
cargo +stable-x86_64-pc-windows-gnu build --locked --release -p wipeink-app --bin WipeInk
```

Output: `target\release\WipeInk.exe`. This local build is not a published release. See [checks](docs/VERIFICATION.md), [platform and file compatibility](docs/COMPATIBILITY.md), [contributing](CONTRIBUTING.md) and [security reporting](SECURITY.md).

## License

[MIT](LICENSE). Third-party works retain their own terms. WipeInk is an independent open-source project not affiliated with Facepunch Studios; it does not read or modify game memory/files and works only through standard Windows mouse and keyboard input on the open painting canvas. Use at your own discretion.
