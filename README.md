<p align="center"><img src="assets/banner.svg" alt="WipeInk - Tattoo Auto-Painter for Rust"></p>

<h1 align="center">WipeInk</h1>

<p align="center">
  Fast computer-vision tattoo auto-painter for Rust (Skin Deep) on Windows.<br>
  Быстрый авто-татуировщик с компьютерным зрением для Rust (Skin Deep).
</p>

<p align="center">
  <a href="https://github.com/bobberdolle1/WipeInk/releases/latest"><img src="https://img.shields.io/github/v/release/bobberdolle1/WipeInk?style=flat-square&color=e06c3a" alt="Release"></a>
  <a href="https://github.com/bobberdolle1/WipeInk/releases"><img src="https://img.shields.io/github/downloads/bobberdolle1/WipeInk/total?style=flat-square&color=2ea043" alt="Downloads"></a>
  <a href="https://github.com/bobberdolle1/WipeInk/stargazers"><img src="https://img.shields.io/github/stars/bobberdolle1/WipeInk?style=flat-square" alt="Stars"></a>
  <img src="https://img.shields.io/badge/platform-Windows%20x64-0078d4?style=flat-square" alt="Windows x64">
  <img src="https://img.shields.io/badge/UI-RU%20%2F%20EN-6e7681?style=flat-square" alt="RU / EN">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue?style=flat-square" alt="MIT License"></a>
</p>

<p align="center">
  <a href="https://github.com/bobberdolle1/WipeInk/releases/latest"><strong>Download WipeInk.exe (Windows x64)</strong></a> ·
  <a href="#english">English</a> ·
  <a href="#русский">Русский</a> ·
  <a href="docs/PROMO.md">Share Templates</a> ·
  <a href="#build-from-source">Build</a>
</p>

---

WipeInk is a standalone Windows app written in Rust (`eframe`/`egui` + Win32 `BitBlt`/`SendInput`) built for the **Rust (Skin Deep)** tattoo chair.

Instead of poking pixel-by-pixel like old sign clickers, WipeInk captures the tattoo screen in one click, finds the 4x8 palette and horizontal Size slider, fills solid areas with a thick brush first, then draws details with a thin brush along a shortest-path TSP route. No Python or external runtime needed, just run `WipeInk.exe`.

## How it compares

|  | Dot-by-dot macros / sign bots | WipeInk v0.2.0 |
| --- | --- | --- |
| Painting method | 1x1 pixel clicking | Multi-brush coarse fills + fine detail strokes |
| Cursor routing | Row-by-row scan | Nearest-neighbor TSP path + endpoint flipping |
| Calibration | Manual clicks / guesswork | 1-click `BitBlt` CV (4x8 palette + `РАЗМЕР` slider + body) |
| Color switching (30-40 FPS) | Often drops clicks | Dedicated UI click dwell (`25 ms` + `55 ms` + `40 ms`) |
| Edge / background control | Draws onto empty backdrop | Silhouette body mask + 1-click background removal |
| Placement & Camo | Blind coordinates | Live overlay on captured frame, Torso / Full Body / 2x2-3x3 patterns, seamless full-body camo |
| Missed pixels | Manual fix | Post-paint CV scan + 1-click touch-up |

---

## English

### Quick start
1. Grab **`WipeInk.exe`** (or **`WipeInk-portable-win-x64.zip`**) from the [latest release](https://github.com/bobberdolle1/WipeInk/releases/latest) and run it (if SmartScreen warns on an unsigned binary, click *More info -> Run anyway*).
2. **Load an image (`Sketch` tab)**: drop a `PNG`, `JPG`, `WebP`, `BMP`, or `SVG`, paste from clipboard (`Ctrl+V`), or pick a built-in preset (including **Forest / Winter / Desert / Urban Camo**, Thief Stars, Church Domes, Spiderweb, Dagger & Rose). Use **Remove background** if the image has a solid border, or **Black & Grey** / **Stencil** for monochrome work.
3. **Capture Rust (`Paint` tab)**:
   - Open the tattoo editor in **Rust** so the character, `РАЗМЕР` slider, and 4x8 swatches are visible.
   - `RustClient` is picked automatically in the window selector. Click **Capture Window & Vision**.
   - WipeInk locates the 32 color swatches, the `РАЗМЕР` brush slider, and the body silhouette.
4. **Place & preview**:
   - Drag/resize the box directly over the captured character, or click **Torso**, **Full Body** (enables body mask automatically), **Head**, or **Shoulder**. You can also apply 1-click **Full-body camo** (Forest, Winter, Desert, Urban) with **2x2** or **3x3** tiling.
   - Toggle **Rust colors** and **Dithering** to preview exact 32-color output before painting.
5. **Paint**:
   - Click **START (`Ctrl+Shift+F9`)** or press `Ctrl+Shift+F9` directly inside Rust.
   - Move your mouse (`>12 px`) or press **`Ctrl+Shift+F10` / `Esc`** to stop anytime.
   - Use **Verify & Touch-up** afterward to scan and fill any missed spots.

### Hotkeys
| Shortcut | Action |
| --- | --- |
| `Ctrl+Shift+F9` | Start / Resume (works inside Rust) |
| `Ctrl+Shift+F10` / `Esc` | Emergency stop |
| `Ctrl+Shift+F8` | Manual hover capture override |
| `Ctrl+I` / `Ctrl+V` | Open image / Paste clipboard |
| `Ctrl+Z` / `Ctrl+Y` | Undo / Redo edits |

---

## Русский

### Быстрый старт
1. Скачай **`WipeInk.exe`** (или **`WipeInk-portable-win-x64.zip`**) из [последнего релиза](https://github.com/bobberdolle1/WipeInk/releases/latest) и запусти (установка не нужна; на предупреждение SmartScreen нажми *Подробнее -> Выполнить в любом случае*).
2. **Подготовь эскиз (`Эскиз`)**: перетащи `PNG`, `JPG`, `WebP`, `BMP` или `SVG`, вставь через `Ctrl+V` или выбери готовый шаблон (**Лесной / Зимний / Пустынный / Ночной камуфляж**, Воровские звёзды, Купола, Паутина, Кинжал и роза и др.). Если есть сплошной фон по краям, нажми **Убрать фон**.
3. **Захвати окно Rust (`Нанесение`)**:
   - Открой в Rust тату-редактор на персонаже.
   - WipeInk сам выберет `RustClient` в списке окон. Нажми **Захватить окно и Vision**.
   - Программа сама найдёт **32 цвета палитры**, ползунок **`РАЗМЕР`** и силуэт тела.
4. **Поставь область на персонажа**:
   - Подвинь рамку прямо поверх скриншота персонажа или нажми **Торс**, **Фулл-бади** (на всё тело с маской), **Лицо**, **Плечо**. Есть 1-кликовые кнопки **Камуфляж (фулл-бади)** (Лес, Зима, Пустыня, Ночь) и повтор паттерном **2x2 / 3x3**.
   - Включи **Цвета Rust** и **Дизеринг**, чтобы заранее увидеть результат в 32 цветах игры.
5. **Запуск**:
   - Нажми **СТАРТ (`Ctrl+Shift+F9`)** или жми `Ctrl+Shift+F9` прямо в игре.
   - Во время работы не трогай мышь; остановка по **`Ctrl+Shift+F10`**, **`Esc`** или просто сдвинуть мышку (`>12 px`).
   - После прохода можно нажать **Проверить и докрасить**, чтобы закрыть пропуски.

### Горячие клавиши
| Клавиши | Действие |
| --- | --- |
| `Ctrl+Shift+F9` | Старт / продолжить (работает прямо из Rust) |
| `Ctrl+Shift+F10` / `Esc` | Экстренная остановка |
| `Ctrl+Shift+F8` | Ручной захват точки под курсором |
| `Ctrl+I` / `Ctrl+V` | Открыть картинку / вставить из буфера |
| `Ctrl+Z` / `Ctrl+Y` | Отмена / повтор правок |

### Небольшие советы для Rust
- При низком FPS (`25-40 FPS`) выбирай скорость **Быстро** или **Обычная**, чтобы все клики по цветам и протяжки ложились ровно.
- Для портретов и фото включай **Дизеринг**; для звёзд, куполов, камуфляжа и логотипов лучше без дизеринга и с **Умной кистью**.
- В режиме **Фулл-бади** держи включённой **Маску тела**, чтобы краска не уходила в фон вокруг рук и ног.

---

## Build from source

Windows x64, Rust 1.95+ (MSVC or MinGW-w64 GNU + `rust-lld`).

```powershell
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo build --locked --release -p wipeink-app --bin WipeInk
```

With MinGW-w64 (`x86_64-pc-windows-gnu`) + `rust-lld`:
```powershell
$env:RUSTFLAGS = "-C linker=$env:USERPROFILE\.rustup\toolchains\stable-x86_64-pc-windows-gnu\lib\rustlib\x86_64-pc-windows-gnu\bin\rust-lld.exe -C linker-flavor=ld.lld"
cargo +stable-x86_64-pc-windows-gnu test --locked --workspace
cargo +stable-x86_64-pc-windows-gnu build --locked --release -p wipeink-app --bin WipeInk
```

## License

[MIT](LICENSE). Uses standard Windows screen capture (`BitBlt`/`PrintWindow`) and pointer input (`SendInput`) without touching game memory or files.

<sub>#Rust #SkinDeep #RustGame #RustTattoo #AutoPainter #ComputerVision #WipeInk</sub>
