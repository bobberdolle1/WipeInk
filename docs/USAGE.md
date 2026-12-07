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
   - Если вокруг рисунка есть однотонный фон, нажмите **`✂ Убрать фон`**, для чёрно-белой тату используйте **`⬛ Ч/Б тату`**.
   - Для надписей и тегов клана откройте **`Aa Текст / Тег клана`** прямо на вкладке эскиза.
2. **Захват Rust и авто-калибровка (`🖌 Нанесение`)**:
   - Откройте в Rust тату-редактор на персонаже или экран любой картины / деревянной / металлической / неоновой таблички.
   - Выберите `RustClient` (выбирается автоматически) и нажмите **`📸 Захватить окно и Vision`**.
   - WipeInk сам определит режим (**Тату-кресло 32 цвета** или **Картина/табличка 64 цвета**), найдёт ползунок **`РАЗМЕР`**, силуэт тела или прямоугольник холста.
3. **Размещение, поворот и муралы**:
   - Перетащите рамку прямо по скриншоту или нажмите **`🎯 Торс`**, **`🧍 Фулл-бади`**, **`👤 Лицо`** или **`💪 Плечо`**.
   - Для спины и боков используйте панель поворота персонажа (**`-90°`**, **`180°`**, **`+90°`**, **`Сброс`**).
   - Для составных панно выберите сетку **Мурал** (`2x1`, `2x2`, `3x2`, `3x3`) и рисуйте по очереди каждый тайл.
   - Включите **`👁 Цвета Rust`** и **`Дизеринг`**, чтобы заранее увидеть финальный результат и точный **ETA**.
4. **Нанесение, чекпоинт и докраска**:
   - Нажмите **`▶ СТАРТ (Ctrl+Shift+F9)`** (при желании отметьте запись **Таймлапс GIF**).
   - Для мгновенной остановки нажмите **`Ctrl+Shift+F10`**, **`Esc`** или просто сдвиньте мышку в сторону (`>12 px`). Если прогон прерван, нажмите **`▶ Продолжить`** с сохранённого чекпоинта.
   - После прохода нажмите **`🔍 Проверить и докрасить`**, чтобы найти и закрыть пропуски.
