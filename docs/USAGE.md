# Using WipeInk / Руководство пользователя

WipeInk is a native Windows tattoo design and live auto-painting studio for **Rust (Skin Deep)**, **MS Paint**, or any selected window.

## English

1. **Prepare your sketch (`🎨 Sketch`)**:
   - Drop a PNG, JPEG, WebP, BMP, or SVG, paste from the clipboard (Ctrl+V), or select a built-in stencil such as Serpent, Raven, Traditional Dagger, or Eclipse.
   - Click **`✂ Remove background`** if your image has an opaque border, or **`⬛ Black & Grey`** for high-contrast monochrome ink.
   - Fine-tune rotation, flip, brightness, contrast, crop, or manual alpha mask.
2. **Capture Rust & Auto-Calibrate (`🖌 Paint`)**:
   - Open the tattoo chair editor in **Rust** so the 3D character, `РАЗМЕР` slider, and `4×8` color grid are visible.
   - Select `RustClient` from the window list (selected automatically when open) and click **`📸 Capture Window & Vision`**.
   - WipeInk automatically detects the `32` color swatches, the horizontal `РАЗМЕР` brush slider, and the character silhouette.
   - To paint without artwork, select **Solid color** at the top of **Paint**, then click a captured swatch. The preview shows the selected color clipped to the body mask, if enabled.
3. **Place & Preview**:
   - Drag inside the box to move it. Drag a handle or edit the width and height in pixels to scale it. **Fit** preserves the entire image, **Fill** crops it to cover the box, and **Stretch** changes its proportions.
   - **Full Body → Orbit & Paint** zooms out, turns the model and paints each new visible silhouette. It adds diagonal views of the hands, legs and soles, and seeks a less clipped view when needed. This works best with camo or solid color: each view receives its own projection, not a continuous UV wrap. For one placement, select a zone or drag the box manually. **Lock silhouette** retains the mask for recaptures of the same view.
   - The quick camo bar includes original **MultiCam-style** and **EMR-style** patterns for the game.
   - Toggle **Rust colors** and **Dithering** to preview the detected palette before drawing.
4. **Paint & Verify**:
   - Choose Speed (`Turbo`, `Fast`, `Balanced`, `Safe`), Detail (`Fast`, `Balanced`, `High`, `Ultra`), **`Body mask`**, and **`Smart multi-brush`**.
   - Click **`▶ START (Ctrl+Shift+F9)`** or **`▶ ORBIT & PAINT`**. If Size readback does not match the requested value, WipeInk pauses before sending the next stroke.
   - Stop with **`Ctrl+Shift+F10`** or **`Esc`**. Single-view runs support **`🔍 Verify & Touch-up`**. Inspect and save multi-view results yourself in Rust.

---

## Русский

1. **Подготовка эскиза (`🎨 Эскиз`)**:
   - Перетащите PNG, JPEG, WebP, BMP или SVG, вставьте из буфера (Ctrl+V) или выберите трафарет: **Змей**, **Ворон**, **Олдскульный кинжал**, **Затмение** и другие.
   - Если вокруг рисунка есть однотонный фон, нажмите **`✂ Убрать фон`**, для чёрно-белой тату используйте **`⬛ Ч/Б тату`**.
   - Для надписей и тегов клана откройте **`Aa Текст / Тег клана`** прямо на вкладке эскиза.
2. **Захват Rust и авто-калибровка (`🖌 Нанесение`)**:
   - Откройте в Rust тату-редактор на персонаже или экран любой картины / деревянной / металлической / неоновой таблички.
   - Выберите `RustClient` (выбирается автоматически) и нажмите **`📸 Захватить окно и Vision`**.
   - WipeInk сам определит режим (**Тату-кресло 32 цвета** или **Картина/табличка 64 цвета**), найдёт ползунок **`РАЗМЕР`**, силуэт тела или прямоугольник холста.
   - Чтобы рисовать без картинки, выберите **Заливка цветом** вверху вкладки **Нанесение**, затем нажмите нужный цвет в захваченной палитре. Если маска включена, фон и просветы остаются нетронутыми.
3. **Размещение, поворот и муралы**:
   - Перетащите рамку по скриншоту. Меняйте размер за края или задайте ширину и высоту в пикселях. **Вписать** показывает весь рисунок, **Заполнить** покрывает рамку с обрезкой, **Растянуть** меняет пропорции рисунка.
   - **Фулл-бади → Обойти и нанести** отдаляет и поворачивает модель, заново находит силуэт на каждом ракурсе. Дополнительные диагональные проходы подбираются для кистей, ног и подошв. Лучше всего подходят камуфляж и заливка: рисунок проецируется на каждый вид отдельно, без сшивки по UV. Для одной тату выберите зону или задайте рамку вручную. **Фиксировать маску** сохраняет силуэт при повторном захвате того же ракурса.
   - В панели быстрого выбора есть авторские игровые узоры в стиле **MultiCam** и **ЕМР**.
   - Для ручного выбора ракурса: **Влево / Разворот / Вправо / Выровнять**.
   - Для составных панно выберите сетку **Мурал** (`2x1`, `2x2`, `3x2`, `3x3`) и рисуйте по очереди каждый тайл.
   - Включите **`👁 Цвета Rust`** и **`Дизеринг`**, чтобы проверить цвета перед нанесением.
4. **Нанесение, чекпоинт и докраска**:
   - Нажмите **`▶ СТАРТ (Ctrl+Shift+F9)`** или **`▶ ОБОЙТИ И НАНЕСТИ`**. Если ползунок **РАЗМЕР** не установился на нужное значение, прогон остановится на паузе до следующего штриха.
   - Для остановки нажмите **`Ctrl+Shift+F10`** или **`Esc`**. Чекпоинт и **`🔍 Проверить и докрасить`** доступны для одного ракурса. Круговой результат проверьте и сохраните вручную в Rust.
