# Using WipeInk / Руководство пользователя

[Downloads and checksums / Загрузки и проверка SHA-256](../README.md#downloads) · [English](#english) · [Русский](#русский)

## English

**Version:** This guide covers [v0.4.1](https://github.com/bobberdolle1/WipeInk/releases/tag/v0.4.1), including automatic orbit and Solid color from the 0.4.0 pre-releases.

### Design and share

1. In **Sketch**, import a PNG, JPEG, BMP, WebP or [restricted SVG](COMPATIBILITY.md#artwork-and-file-formats), paste an image (`Ctrl+V`) or pick a built-in stencil or camo pattern. Create a text sketch or add text as a layer to keep the existing art.
2. Select the layer to edit. Adjust crop, rotation, contrast and transparency. `Ctrl+Z` and `Ctrl+Y` undo and redo edits.
3. **0.4.1:** Choose what to paint or export as PNG. Use the **selected layer** for a single sketch, **all layers** for a flat design such as a logo with lettering, or the [mannequin composition](BODY-STUDIO.md) to clip layers to the current body view. The layer being edited is not necessarily the whole output.
4. Save the editable `.wipeink` project (`Ctrl+S`). PNG is a flat image. **0.4.1:** Export a `.wipeinkpack` Tattoo Pack to share the editable composition. It can contain original artwork beyond what the PNG shows. Reopen it with **Open project** and check its contents and redistribution rights before sharing.

### Paint and recovery

**Paint controls the Windows mouse.** [Facepunch ToS §3.1(v)](https://facepunch.com/legal/tos) prohibits automation software that interacts with or affects Facepunch Services. Using it with Rust risks suspension or a ban. No approval or anti-cheat safety is claimed. Use only a target you are authorized to automate.

- Check the target window, capture, palette, brush controls, mask and bounds before starting. [Detection can be wrong](VISION.md). **Fit** keeps the whole image, **Fill** crops it and **Stretch** changes its proportions. A mural splits the artwork into tiles for separate placements.
- `Ctrl+Shift+F8` captures a point under the cursor. `Ctrl+Shift+F9` starts or resumes painting. **Stop with `Ctrl+Shift+F10` or `Esc`** if focus or placement changes.
- **Single view:** Checkpoints and **Verify & Touch-up** apply to one view. **0.4.1:** Keep the saved plan and its separate progress file together. Reopen the same artwork, restore the same view and recapture the target. Resume checks the artwork and target against the saved plan. The preview is rebuilt from the strokes; it does not restore the external canvas. Check the actual canvas yourself. If the checkpoint is incompatible, start a new run instead. **Older checkpoints cannot resume.**
- **Orbit & Paint** (0.4.0 pre-releases and later) projects the design separately on each view. Hidden areas can be missed; it is not a continuous wrap. **0.4.1:** ETA estimates the **current view only**. Timing depends on the target and system load.
- Optional **Timelapse GIF** records the target area. Review recordings for private information. **0.4.1** reduces frames before storing them to limit memory use.

### Troubleshooting

In **Settings → Shortcuts & Diagnostics**, review local diagnostics before sharing. Include the release tag or source revision, Windows version, display scaling, output source and error text. Remove private details. Do not post game captures, raw checkpoint files or private paths. For vulnerabilities use [private reporting](../SECURITY.md).

## Русский

**Версия:** руководство для [v0.4.1](https://github.com/bobberdolle1/WipeInk/releases/tag/v0.4.1). В неё также вошли автоматический обход и заливка цветом из предварительных версий 0.4.0.

### Эскиз и обмен

1. Во вкладке **Эскиз** откройте PNG, JPEG, BMP, WebP или [SVG с ограничениями](COMPATIBILITY.md#artwork-and-file-formats), вставьте изображение (`Ctrl+V`) или выберите трафарет либо камуфляж. Надпись можно сделать отдельным эскизом или добавить слоем поверх рисунка.
2. Выберите слой для правки. Настройте обрезку, поворот, контраст и прозрачность. `Ctrl+Z` отменяет действие, `Ctrl+Y` повторяет его.
3. **0.4.1:** Выберите источник для нанесения и экспорта PNG. **Выбранный слой** подходит для одного рисунка, **все слои** — для плоской композиции, например логотипа с надписью, а [манекен](BODY-STUDIO.md) обрезает слои по контурам участков тела на текущем виде. При редактировании одного слоя в результат могут входить и другие.
4. Сохраните редактируемый проект `.wipeink` (`Ctrl+S`). В PNG слои объединены. **0.4.1:** Для обмена редактируемой композицией экспортируйте пакет `.wipeinkpack`. В него могут входить исходники, которых не видно в PNG. Перед отправкой откройте пакет как проект, проверьте содержимое и права на распространение материалов.

### Нанесение и восстановление

**Программа управляет мышью Windows.** [Правила Facepunch, §3.1(v)](https://facepunch.com/legal/tos) запрещают автоматизацию, которая взаимодействует с сервисами Facepunch или влияет на них. Использование с Rust грозит блокировкой. Одобрение Facepunch и безопасность для античита не подтверждены. Работайте только с теми приложениями, где автоматизация разрешена.

- Проверьте выбранное окно, захваченный кадр, палитру, кисть, маску и границы рисунка. [Распознавание может ошибаться](VISION.md). **Вписать** сохраняет весь рисунок, **Заполнить** обрезает края, **Растянуть** меняет пропорции. Сетка мурала делит картинку на части для раздельного размещения.
- `Ctrl+Shift+F8` захватывает точку под курсором. `Ctrl+Shift+F9` запускает или продолжает нанесение. При смене фокуса или смещении рисунка **остановите работу: `Ctrl+Shift+F10` или `Esc`**.
- **Один ракурс:** доступны чекпоинт и **Проверить и докрасить**. **0.4.1:** Храните план и отдельный файл прогресса вместе. Откройте тот же рисунок, верните исходный ракурс и заново захватите окно. Перед продолжением программа сверяет рисунок и цель с сохранённым планом. Предпросмотр восстанавливается по штрихам, но содержимое внешнего холста не восстанавливается. Проверьте его самостоятельно. При несовместимости начните заново. **Старые чекпоинты не поддерживаются.**
- **Обойти и нанести** (с предварительных версий 0.4.0) проецирует рисунок отдельно на каждый вид. Скрытые участки могут остаться незакрашенными, а края не всегда совпадают. **0.4.1:** время оценивается **только для текущего ракурса** и зависит от нагрузки на систему и работы целевого приложения.
- **Таймлапс GIF** записывает область нанесения. Убедитесь, что в запись не попали личные данные. В **0.4.1** кадры уменьшаются до сохранения в памяти.

### Если возникла ошибка

В разделе **Настройки → Горячие клавиши и диагностика** просмотрите локальный отчёт. Для сообщения об ошибке укажите точную версию, версию Windows, масштаб экрана, источник рисунка и текст ошибки. Удалите личные данные. Не публикуйте игровые снимки, файлы чекпоинтов и приватные пути. Об уязвимостях сообщайте [непублично](../SECURITY.md).
