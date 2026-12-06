# Using WipeInk / Руководство пользователя

WipeInk is a native Windows tattoo design and live auto-painting studio for **Rust (Skin Deep)**, **MS Paint**, or any selected window.

## English

1. **Prepare your sketch (`🎨 Sketch`)**:
   - Drag & drop a `PNG`, `JPEG`, `WebP`, `BMP`, or `SVG` file, paste from clipboard (`Ctrl+V`), or select a built-in preset (including Thief Stars, Church Domes, Spiderweb, Dagger & Rose, Last Light, Tide Mark, Wayfinder).
   - Click **`✂ Remove background`** if your image has an opaque border, or **`⬛ Black & Grey`** for high-contrast monochrome ink.
   - Fine-tune rotation, flip, brightness, contrast, crop, or manual alpha mask.
2. **Capture Rust & Auto-Calibrate (`🖌 Paint`)**:
   - Open the tattoo chair editor in **Rust** so the 3D character, `РАЗМЕР` slider, and `4×8` color grid are visible.
   - Select `RustClient` from the window list (selected automatically when open) and click **`📸 Capture Window & Vision`**.
   - WipeInk automatically detects the `32` color swatches, the horizontal `РАЗМЕР` brush slider, and the character silhouette.
3. **Place & Preview**:
   - Drag the tattoo rectangle directly over the captured character preview, or use 1-click zone presets: **`🎯 Torso`**, **`🧍 Full Body`** (covers full character silhouette and enables body mask), **`👤 Head`**, **`💪 Shoulder`**.
   - Toggle **`👁 Rust colors`** and **`Dithering`** to preview exact 32-color quantization before drawing.
4. **Paint & Verify**:
   - Choose Speed (`Turbo`, `Fast`, `Balanced`, `Safe`), Detail (`Fast`, `Balanced`, `High`, `Ultra`), **`Body mask`**, and **`Smart multi-brush`**.
   - Click **`▶ START (Ctrl+Shift+F9)`** (or focus Rust and press `Ctrl+Shift+F9`).
   - Stop anytime with **`Ctrl+Shift+F10`**, **`Esc`**, or moving the mouse (`>12 px`).
   - Afterward, click **`🔍 Verify & Touch-up`** to check coverage and fill missed areas.

---

## Русский

1. **Подготовка эскиза (`🎨 Эскиз`)**:
   - Перетащите картинку (`PNG`, `JPEG`, `WebP`, `BMP`, `SVG`), вставьте из буфера (`Ctrl+V`) или выберите готовый шаблон (**Воровские звёзды**, **Купола**, **Паутина**, **Кинжал и роза** и др.).
   - Если вокруг рисунка есть однотонный фон — нажмите **`✂ Убрать фон`**, для чёрно-белой тату — **`⬛ Ч/Б тату`**.
2. **Захват Rust и авто-калибровка (`🖌 Нанесение`)**:
   - Откройте в Rust тату-редактор на персонаже.
   - Выберите `RustClient` (выбирается автоматически) и нажмите **`📸 Захватить окно и Vision`**.
   - WipeInk сам определит **32 цвета палитры**, ползунок **`РАЗМЕР`** и силуэт тела.
3. **Размещение на персонаже**:
   - Перетащите рамку прямо по скриншоту или нажмите **`🎯 Торс`**, **`🧍 Фулл-бади`** (на всё тело с маской), **`👤 Лицо`** или **`💪 Плечо`**.
   - Включите **`👁 Цвета Rust`** и **`Дизеринг`**, чтобы заранее увидеть финальный результат в цветах игры.
4. **Нанесение и докраска**:
   - Нажмите **`▶ СТАРТ (Ctrl+Shift+F9)`**.
   - Для мгновенной остановки нажмите **`Ctrl+Shift+F10`**, **`Esc`** или просто сдвиньте мышку в сторону (`>12 px`).
   - После прохода нажмите **`🔍 Проверить и докрасить`**, чтобы найти и закрыть пропуски.
