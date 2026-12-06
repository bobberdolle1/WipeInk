<p align="center"><img src="assets/banner.svg" alt="WipeInk — Fast Computer-Vision Tattoo Auto-Painter for Rust"></p>

<h1 align="center">WipeInk v0.2.0</h1>

<p align="center">
  <strong>Fast Computer-Vision Tattoo Auto-Painter for Rust (Skin Deep) & Windows</strong><br>
  <em>Быстрый авто-татуировщик с компьютерным зрением для Rust (Skin Deep)</em>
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
  <a href="https://github.com/bobberdolle1/WipeInk/releases/latest"><strong>⬇ Download WipeInk.exe (Windows x64)</strong></a> ·
  <a href="#-english-guide">English Guide</a> ·
  <a href="#-русская-инструкция">Русская инструкция</a> ·
  <a href="docs/PROMO.md">Share / Promo Templates</a> ·
  <a href="#-build-from-source">Build</a>
</p>

---

**WipeInk** is a native Windows desktop app written in Rust (`eframe`/`egui` + Win32 `BitBlt`/`SendInput`) that turns any image, SVG, or clipboard screenshot into fast, accurate tattoos in **Rust (Skin Deep)** — not by slowly clicking dot-by-dot, but with **multi-brush coarse-to-fine run-length strokes**, **nearest-neighbor TSP routing**, **OKLab perceptual color matching + dithering**, and **live Computer Vision** tailored to Rust's tattoo chair UI.

> **Zero dependencies to install.** No Python, no Node.js, no external runtime — just download and run `WipeInk.exe`.

## ⚡ Why WipeInk vs. Dot-by-Dot Clickers

| Feature | Basic Clicker / Sign Bots | **WipeInk v0.2.0** |
| --- | --- | --- |
| Stroke Strategy | Slow 1×1 dot-by-dot clicking | **Multi-brush coarse fills + fine detail run-length strokes** |
| Cursor Path | Rigid row-by-row scan | **Nearest-neighbor TSP routing** with flipped endpoints |
| Rust Skin Deep Calibration | Manual coordinate guessing | **1-click CV (`BitBlt`)**: auto-detects `4×8` palette, `РАЗМЕР` slider & body |
| Color Switching at 30–40 FPS | Frequently misses Unity UI clicks | **Unity-safe `click_ui` dwell** (`25 ms` hover + `55 ms` hold + `40 ms` settle) |
| Background / Body Clipping | Paints empty background around body | **Silhouette Body Mask (`Маска тела`)** + 1-click **`✂ Убрать фон`** |
| Placement & Preview | Blind rectangle | **Live overlay on game screenshot** + **`🎯 Торс`**, **`🧍 Фулл-бади`**, **`2×2`/`3×3` patterns** |
| Post-Paint Touch-Up | Manual fixing | **CV coverage scan & 1-click missed-pixel touch-up** |

## ✨ Key Features / Главные фишки

- **1-Click Live CV Calibration (`BitBlt` + `PrintWindow`)**: Automatically attaches to `RustClient.exe` (or Paint / any window), captures the frame, detects the **4×8 (32-color) Rust swatch grid**, locates the **horizontal `РАЗМЕР` (Size) brush slider**, and isolates the character silhouette.
- **Fast Multi-Brush + TSP Stroke Routing**: Fills large regions with a thick brush first (`РАЗМЕР` slider auto-dragged) and refines edges with a thin brush, minimizing cursor travel with greedy nearest-neighbor TSP routing and `Turbo` / `Fast` / `Balanced` / `Safe` speed profiles.
- **Full-Body Mode & Pattern Tiling (`Фулл-бади режим`)**: One-click placement onto **`🎯 Торс / Torso`**, **`🧍 Фулл-бади / Full Body`**, **`👤 Лицо / Head`**, or **`💪 Плечо / Shoulder`**, optional **`2×2` / `3×3` pattern tiling**, plus automatic **Body Mask (`Маска тела`)** so ink clips to skin instead of painting empty background.
- **Live 32-Color Rust Preview & Overlay**: Drag and resize your tattoo directly over the captured Rust character screenshot, and toggle **`👁 Цвета Rust`** to see exact 32-color quantization + dithering before you draw.
- **Image Prep & Built-in Tattoo Presets**: Supports `PNG`, `JPEG`, `WebP`, `BMP`, static `SVG`, drag-and-drop, and `Ctrl+V` clipboard paste. Includes 1-click **Remove Background (`Убрать фон`)**, **Black & Grey (`Ч/Б тату`)**, **Stencil (`Трафарет`)**, and ready-to-ink presets: **Воровские звёзды**, **Купола**, **Паутина (Spiderweb)**, **Кинжал и роза (Dagger & Rose)**, **Last Light**, **Tide Mark**, **Wayfinder**.
- **Direct Hotkey Start & Post-Paint Touch-Up**: Press **`Ctrl+Shift+F9`** straight from inside Rust or click **`▶ СТАРТ`** (auto-focuses Rust). Emergency stop via **`Ctrl+Shift+F10`**, **`Esc`**, or moving your mouse (`>12 px`). Re-capture afterward with **`🔍 Verify & Touch-up`** to fill missed spots.

---

## 🇬🇧 English Guide

### Quick Start
1. Download **`WipeInk.exe`** (or **`WipeInk-portable-win-x64.zip`**) from the [Latest Release](https://github.com/bobberdolle1/WipeInk/releases/latest) and run it (portable, no installer needed; click *More info → Run anyway* if Windows SmartScreen prompts on an unsigned binary).
2. **Load a sketch (`🎨 Sketch`)**: Drop any PNG/JPG/WebP/SVG, paste with `Ctrl+V`, or pick a built-in preset. If your image has a solid white/black box around it, click **`✂ Remove background`**.
3. **Open `🖌 Paint` tab & Capture Rust**:
   - Sit your friend in the tattoo chair in **Rust** so the tattoo editor UI is visible.
   - Select `RustClient` in the window selector (auto-selected when running) and click **`📸 Capture Window & Vision`**.
   - WipeInk automatically detects the 32-color palette (`Palette: 32`) and the `РАЗМЕР` brush slider.
4. **Place on the character**:
   - Drag the tattoo rectangle directly over the captured character preview (or click **`🎯 Torso`**, **`🧍 Full Body`**, **`👤 Head`**, **`💪 Shoulder`**).
   - Enable **`Body mask`** so strokes clip cleanly to the body silhouette, and toggle **`👁 Rust colors`** + **`Dithering`** to preview the final ink look.
5. **Start Painting**:
   - Click **`▶ START (Ctrl+Shift+F9)`** (or focus Rust and press `Ctrl+Shift+F9`).
   - Do not touch the mouse while painting; move the mouse (`>12 px`) or press **`Ctrl+Shift+F10`** / **`Esc`** anytime to pause/stop immediately.
6. *(Optional)* Click **`🔍 Verify & Touch-up`** afterward to scan for missed spots and fill them automatically.

### Hotkeys
| Shortcut | Action |
| --- | --- |
| `Ctrl+Shift+F9` | Start / Resume painting (works directly inside Rust) |
| `Ctrl+Shift+F10` / `Esc` | Emergency stop |
| `Ctrl+Shift+F8` | Manual hover capture override |
| `Ctrl+I` / `Ctrl+V` | Import image / Paste from clipboard |
| `Ctrl+Z` / `Ctrl+Y` | Undo / Redo sketch edits |

---

## 🇷🇺 Русская инструкция

### Быстрый старт
1. Скачай **`WipeInk.exe`** (или архив **`WipeInk-portable-win-x64.zip`**) со страницы [последнего релиза](https://github.com/bobberdolle1/WipeInk/releases/latest) и запусти (установка не нужна; если SmartScreen предупредит о неподписанном файле — нажми *Подробнее → Выполнить в любом случае*).
2. **Подготовь эскиз (`🎨 Эскиз`)**: перетащи в окно PNG/JPG/WebP/SVG, вставьте из буфера через `Ctrl+V` или выбери готовый шаблон (**Воровские звёзды**, **Купола**, **Паутина**, **Кинжал и роза** и др.). Если вокруг картинки однотонный фон — нажми **`✂ Убрать фон`**.
3. **Открой вкладку `🖌 Нанесение` и захвати Rust**:
   - В игре открой тату-редактор на друге/персонаже.
   - WipeInk сам найдёт окно `RustClient` в списке — нажми **`📸 Захватить окно и Vision`**.
   - Программа сама найдёт все **32 цвета палитры**, полосу ползунка **`РАЗМЕР`** и силуэт тела.
4. **Выбери область на персонаже**:
   - Перетащи рамку с татуировкой прямо поверх скриншота персонажа или нажми быструю кнопку зоны: **`🎯 Торс`**, **`🧍 Фулл-бади`** (на всё тело с маской кожи), **`👤 Лицо`** или **`💪 Плечо`**. При желании включи **`Повтор (паттерн): 2×2 / 3×3`**.
   - Включи **`👁 Цвета Rust`** и **`Дизеринг`**, чтобы заранее увидеть, как тату будет выглядеть в 32 цветах игры.
5. **Запуск**:
   - Нажми **`▶ СТАРТ (Ctrl+Shift+F9)`** (программа сама переключит фокус на Rust) или нажми **`Ctrl+Shift+F9`** прямо находясь в игре.
   - Во время работы не трогай мышь; чтобы мгновенно остановить — нажми **`Ctrl+Shift+F10`**, **`Esc`** или просто сдвинь мышку в сторону (`>12 px`).
6. *(По желанию)* После завершения нажми **`🔍 Проверить и докрасить`**, чтобы CV нашёл и закрасил пропущенные пиксели.

### Горячие клавиши
| Клавиши | Действие |
| --- | --- |
| `Ctrl+Shift+F9` | Старт / продолжить рисование (работает прямо из Rust) |
| `Ctrl+Shift+F10` / `Esc` | Экстренная остановка |
| `Ctrl+Shift+F8` | Ручной захват точки под курсором (если нужно подправить) |
| `Ctrl+I` / `Ctrl+V` | Открыть картинку / вставить из буфера обмена |
| `Ctrl+Z` / `Ctrl+Y` | Отмена / повтор правок эскиза |

### Советы для идеального результата в Rust
- Если в игре низкий FPS (`25–40 FPS`), ставь скорость **`Быстро`** или **`Обычная`** — на них все клики по палитре и протяжки ложатся максимально ровно.
- Для портретов и градиентов включай **`Дизеринг`**; для чётких логотипов, звёзд и куполов лучше без дизеринга и с **`Умной кистью`** (`Smart multi-brush`).
- Перед **Фулл-бади** включай **`Маска тела`**, чтобы программа не красила пустой фон вокруг рук и ног.

---

## 🔧 Build from Source

Requires Windows x64 and Rust 1.95+ (MSVC or MinGW-w64 GNU + `rust-lld`).

```powershell
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo build --locked --release -p wipeink-app --bin WipeInk
```

For MinGW-w64 (`x86_64-pc-windows-gnu`) with `rust-lld`:
```powershell
$env:RUSTFLAGS = "-C linker=$env:USERPROFILE\.rustup\toolchains\stable-x86_64-pc-windows-gnu\lib\rustlib\x86_64-pc-windows-gnu\bin\rust-lld.exe -C linker-flavor=ld.lld"
cargo +stable-x86_64-pc-windows-gnu test --locked --workspace
cargo +stable-x86_64-pc-windows-gnu build --locked --release -p wipeink-app --bin WipeInk
```

---

## License

Released under the [MIT License](LICENSE). Interacts only through standard Windows window capture (`BitBlt`/`PrintWindow`) and pointer input (`SendInput`) without touching game memory or files.

<p align="center">
  <sub>#Rust #SkinDeep #RustGame #RustTattoo #AutoPainter #TattooBot #ComputerVision #RustTools #WipeInk</sub>
</p>
