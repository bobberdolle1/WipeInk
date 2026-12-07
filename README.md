<p align="center"><img src="assets/banner.svg" alt="WipeInk - Tattoo Auto-Painter for Rust"></p>

<h1 align="center">WipeInk</h1>

<p align="center">
  Computer-vision auto-painter for Rust on Windows: Skin Deep tattoos, wooden/metal/neon signs, multi-sign murals, and clan lettering.<br>
  Авто-татуировщик и авто-рисовальщик для Rust с компьютерным зрением: тату Skin Deep, картины, таблички, неон, муралы и надписи.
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

WipeInk is a standalone Windows app written in Rust (`eframe`/`egui` + Win32 `BitBlt`/`SendInput`) built for **Rust** (Skin Deep tattoos + Sign/Painting/Neon editors).

Instead of poking pixel-by-pixel like old sign clickers, WipeInk captures the game window in one click, detects whether you are in the **Tattoo Chair (`4x8`, 32 colors)** or **Sign / Painting Editor (`4x16`, 64 colors)**, snaps onto the sign canvas or character silhouette, fills solid regions with a thick brush (or Bucket pre-fill), and draws fine details along a shortest-path TSP route. No Python or extra runtime needed, just run `WipeInk.exe`.

## How it compares

|  | Dot-by-dot macros / sign bots | WipeInk v0.3.0 |
| --- | --- | --- |
| Supported modes | Signs only (blind coords) | Auto-detects **Tattoo Chair (`4x8`, 32 colors)** and **Signs / Paintings / Neon (`4x16`, 64 colors)** |
| Painting method | 1x1 pixel clicking | Multi-brush coarse fills, fine TSP detail passes, optional Bucket pre-fill |
| Calibration | Manual clicks / guesswork | 1-click `BitBlt` CV (32/64 palette + `РАЗМЕР` slider + body silhouette or sign rectangle) |
| Big murals & text | External Photoshop editing | Built-in **Mural Grid (`2x1`..`3x3`)** splitter and **Text & Clan Tag Studio** (`RU`/`EN`) |
| Character angles | Manual guessing | One-click **`-90°` / `180°` / `+90°`** character rotation + viewport reset |
| Reliability | Restart from scratch on crash/lag | Automatic **Checkpoint & Resume** + accurate pre-start **ETA** |
| Recording | External screen recorder | Optional in-app **Timelapse GIF** exporter |
| Color switching (30-40 FPS) | Often drops clicks | Dedicated UI click dwell (`25 ms` + `55 ms` + `40 ms`) |

---

## English

### Quick start
1. Grab **`WipeInk.exe`** (or **`WipeInk-portable-win-x64.zip`**) from the [latest release](https://github.com/bobberdolle1/WipeInk/releases/latest) and run it (if SmartScreen warns on an unsigned binary, click *More info -> Run anyway*).
2. **Load or create artwork (`Sketch` tab)**: drop a `PNG`, `JPG`, `WebP`, `BMP`, or `SVG`, paste from clipboard (`Ctrl+V`), pick a built-in preset (including **Forest / Winter / Desert / Urban Camo**, Thief Stars, Church Domes, Spiderweb, Dagger & Rose), or generate outlined clan text / lettering directly in **Text & Clan Tag**. Use **Remove background** if the image has a solid border.
3. **Capture Rust (`Paint` tab)**:
   - Open the **Tattoo Chair** or any **Sign / Painting / Neon** canvas in **Rust**.
   - `RustClient` is picked automatically. Click **Capture Window & Vision**.
   - WipeInk auto-detects Tattoo Chair (`4x8`, 32 colors) vs Sign Editor (`4x16`, 64 colors), finds the `РАЗМЕР` slider, and snaps to the wooden/metal sign rectangle (disabling body mask automatically for signs) or the character silhouette.
4. **Place, rotate, or split murals**:
   - Drag/resize the box directly on the preview, or click **Torso**, **Full Body**, **Head**, **Shoulder**, or **Full-body camo** (`2x2`/`3x3`).
   - Use **`-90°` / `180°` / `+90°` / Reset** controls to turn the character for back or side tattoos.
   - For multi-sign walls, pick **Mural Grid (`2x1`, `2x2`, `3x2`, `3x3`)** and step tile by tile across adjacent signs.
   - Check live quantized colors (**32/64 Rust colors**), **Dithering**, **Bucket pre-fill** (when available), and pre-start **ETA**.
5. **Paint, resume & record**:
   - Click **START (`Ctrl+Shift+F9`)** or press `Ctrl+Shift+F9` inside Rust, optionally enable **Record Timelapse GIF**.
   - Move your mouse (`>12 px`) or press **`Ctrl+Shift+F10` / `Esc`** to stop anytime; interrupted runs save a checkpoint so you can **Resume** from the exact stroke percent.
   - Use **Verify & Touch-up** afterward to scan and fill missed pixels.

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
2. **Подготовь эскиз (`Эскиз`)**: перетащи `PNG`, `JPG`, `WebP`, `BMP` или `SVG`, вставь через `Ctrl+V`, выбери готовый шаблон (**Лесной / Зимний / Пустынный / Ночной камуфляж**, Воровские звёзды, Купола, Паутина, Кинжал и роза и др.) или сгенерируй надпись/клан-тег через **Текст / Тег клана**. Если есть сплошной фон по краям, нажми **Убрать фон**.
3. **Захвати окно Rust (`Нанесение`)**:
   - Открой в Rust **тату-редактор** или любую **картину / деревянную / металлическую / неоновую табличку**.
   - WipeInk сам выберет `RustClient`, определит тип редактора (**Тату-кресло 32 цвета** или **Картина/табличка 64 цвета**), найдёт ползунок **`РАЗМЕР`**, подгонит рамку прямо под прямоугольник холста (отключив маску тела для табличек) или силуэт персонажа.
4. **Размести, поверни или нарежь мурал**:
   - Подвинь рамку по скриншоту или нажми **Торс**, **Фулл-бади**, **Лицо**, **Плечо** или **Камуфляж (фулл-бади)** (`2x2`/`3x3`).
   - Для тату на спине или боках поворачивай модель прямо из WipeInk кнопками **`-90°` / `180°` / `+90°` / Сброс**.
   - Для больших панно на несколько табличек выбери сетку **Мурал (`2x1`, `2x2`, `3x2`, `3x3`)** и рисуй тайл за тайлом.
   - Перед стартом виден точный **ETA** в секундах/минутах и точный превью в 32/64 цветах игры.
5. **Запуск, продолжение и таймлапс**:
   - Нажми **СТАРТ (`Ctrl+Shift+F9`)** или жми `Ctrl+Shift+F9` прямо в игре (при желании включи **Таймлапс GIF**).
   - Остановка по **`Ctrl+Shift+F10`**, **`Esc`** или сдвигу мышки (`>12 px`). Незаконченный прогон сохраняется в чекпоинт, чтобы потом нажать **Продолжить** с нужного процента.
   - После прохода нажми **Проверить и докрасить**, чтобы закрыть пропуски.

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
