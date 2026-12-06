# WipeInk Promo & Community Posts (Copy-Paste Ready)

Ready-to-post announcements for **Steam Community**, **Reddit (`r/playrust`)**, **Discord**, and **Telegram**.

---

## 1. Steam Community Discussion / Guide (English — BBCode)

**Title:** `[Tool / Open Source] WipeInk v0.2.0 — Fast CV Tattoo Auto-Painter for Skin Deep (Multi-Brush + Body Mask)`

```bbcode
[h1]WipeInk v0.2.0 — Fast Computer-Vision Tattoo Auto-Painter for Rust (Skin Deep)[/h1]

Tired of slow dot-by-dot sign clickers that take forever or miss colors in the new Skin Deep tattoo chair?
[b]WipeInk[/b] is a free, open-source native Windows app written in Rust (zero Python/Node required) built specifically for Rust's tattoo editor.

[b]Download (Windows x64 portable .exe):[/b]
[url=https://github.com/bobberdolle1/WipeInk/releases/latest]https://github.com/bobberdolle1/WipeInk/releases/latest[/url]

[h2]What makes it way faster & cleaner[/h2]
[list]
[*][b]1-Click Computer Vision Calibration:[/b] Captures the Rust window and auto-detects the 4×8 (32-color) palette, the horizontal Size slider, and the character silhouette.
[*][b]Multi-Brush Coarse-to-Fine Strokes + TSP Routing:[/b] Automatically drags the Size slider to fill big solid regions with a thick brush first, then draws crisp details with a thin brush — no slow 1px dot-by-dot clicking.
[*][b]Body Mask & Full-Body Mode:[/b] Clips strokes to the character's skin silhouette so tattoos don't spill onto the empty background, with 1-click [b]Torso / Full Body / Head / Shoulder[/b] placement and [b]2×2 / 3×3[/b] pattern tiling.
[*][b]Live 32-Color Preview + Dithering:[/b] Drag & resize your art straight onto the captured Rust character and preview exact OKLab 32-color quantization before starting.
[*][b]Post-Paint Verification:[/b] Re-captures after painting and fills any missed pixels in 1 click.
[*][b]Built-in Presets + Bilingual UI (EN / RU):[/b] Includes Thief Stars, Church Domes, Spiderweb, Dagger & Rose, plus PNG/JPG/WebP/SVG import, clipboard paste, and 1-click background removal.
[/list]

[h2]Hotkeys[/h2]
[list]
[*][b]Ctrl+Shift+F9[/b] — Start / Resume directly from inside Rust
[*][b]Ctrl+Shift+F10 / Esc[/b] — Emergency stop (moving the mouse >12px also auto-pauses)
[/list]

Source code (MIT): [url=https://github.com/bobberdolle1/WipeInk]https://github.com/bobberdolle1/WipeInk[/url]
```

---

## 2. Steam Community / VK / Telegram (Русский — BBCode)

**Заголовок:** `[Софт / Open Source] WipeInk v0.2.0 — Быстрый авто-татуировщик с CV для Rust (Skin Deep)`

```bbcode
[h1]WipeInk v0.2.0 — Авто-татуировщик с компьютерным зрением для Rust (Skin Deep)[/h1]

Обычные кликеры под таблички тыкают «по точечке» вечность и не попадают в интерфейс тату-кресла.
[b]WipeInk[/b] — бесплатная открытая программа на Rust (один .exe без Python и установок), сделанная специально под новый тату-редактор.

[b]Скачать готовый .exe (Windows x64):[/b]
[url=https://github.com/bobberdolle1/WipeInk/releases/latest]https://github.com/bobberdolle1/WipeInk/releases/latest[/url]

[h2]Главные фишки[/h2]
[list]
[*][b]Авто-калибровка в 1 клик (Vision):[/b] сама находит окно Rust, все 32 цвета палитры 4×8, ползунок размера кисти и силуэт персонажа.
[*][b]Быстрые протяжки + Умная кисть:[/b] сначала заливает крупные зоны толстой кистью (сама двигает ползунок РАЗМЕР), затем дорисовывает детали тонкой по кратчайшему TSP-маршруту.
[*][b]Фулл-бади режим и Маска тела:[/b] татуировка не улетает в пустоту вокруг рук и тела; быстрые кнопки [b]Торс / Фулл-бади / Лицо / Плечо[/b] + заливка паттерном [b]2×2 / 3×3[/b].
[*][b]Живое наложение и предпросмотр в 32 цветах Rust:[/b] двигаешь эскиз прямо поверх скриншота персонажа, сразу видно результат с дизерингом.
[*][b]Готовые эскизы и подготовка:[/b] Воровские звёзды, Купола, Паутина, Кинжал и роза + 1-кликовое удаление фона, Ч/Б тату и Трафарет.
[*][b]Докраска пропусков:[/b] после набивки сканирует результат и докрашивает пропущенные места.
[/list]

[h2]Управление[/h2]
[list]
[*][b]Ctrl+Shift+F9[/b] — Старт / Пауза (работает прямо в игре)
[*][b]Ctrl+Shift+F10 / Esc[/b] — Стоп (или просто сдвинь мышку >12 px)
[/list]

Исходники (MIT): [url=https://github.com/bobberdolle1/WipeInk]https://github.com/bobberdolle1/WipeInk[/url]
```

---

## 3. Reddit (`r/playrust`) Showcase Post

**Title:** `I built WipeInk — an open-source Rust (Skin Deep) tattoo auto-painter with live CV, multi-brush strokes, and body-mask clipping`

```markdown
With the **Skin Deep** tattoo update out, old sign-painting clickers either draw painfully slow dot-by-dot or miss the 4×8 swatch UI / brush slider.

So I built **WipeInk** (`v0.2.0`), a lightweight standalone Windows app in Rust (`MIT`, single portable `.exe`):

- **1-Click Live CV**: Captures `RustClient`, auto-detects the 32-color `4×8` grid, the horizontal Size slider, and the character silhouette.
- **Fast Multi-Brush TSP Strokes**: Automatically drags the Size slider for thick coarse fills first, then refines details with a thin brush via nearest-neighbor TSP routing.
- **Live Overlay + Body Mask**: Drag/resize your image directly over the captured character (with 1-click **Torso**, **Full Body**, **Head**, **Shoulder**, and **2×2 / 3×3 Pattern Tiling**), preview exact 32-color Rust quantization + dithering, and clip strokes to the body mask.
- **Post-Paint Touch-Up**: Re-captures and fills any missed spots automatically.
- **Instant Safety Stop**: `Ctrl+Shift+F10`, `Esc`, or moving your mouse pauses immediately.

Download `.exe` / Source: https://github.com/bobberdolle1/WipeInk/releases/latest
```

---

## 4. Discord / Telegram Short Pitch (RU)

```markdown
🔥 **WipeInk v0.2.0 — нормальный авто-татуировщик для Rust (Skin Deep)**

Не кликер «по точечке», а быстрый софт на Rust с компьютерным зрением:
• Сам находит окно Rust, **32 цвета** и **ползунок размера кисти** в 1 клик
• Заливает крупные куски **толстой кистью**, мелочи — тонкой по кратчайшему маршруту (в разы быстрее макросов)
• **Фулл-бади режим** + **Маска тела** (краска не вылезает за пределы персонажа) + паттерны **2×2 / 3×3**
• Живое наложение прямо на скриншот персонажа + предпросмотр в реальных 32 цветах игры
• Готовые эскизы (**Воровские звёзды**, **Купола**, **Паутина**, **Кинжал и роза**), удаление фона, трафарет, Ч/Б, докраска пропусков
• Один портативный `.exe` (MIT, открытый код), интерфейс на **RU / EN**

⬇ Скачать `.exe`: https://github.com/bobberdolle1/WipeInk/releases/latest
#Rust #SkinDeep #WipeInk #RustTattoo
```
