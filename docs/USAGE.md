# Using WipeInk / Руководство пользователя

[Downloads and checksums / Загрузки и проверка SHA-256](../README.md#downloads) · [English](#english) · [Русский](#русский)

## English

**Version:** [Download v0.7.1 for Windows x64](https://github.com/bobberdolle1/WipeInk/releases/tag/v0.7.1).

### 0.7.1: Orbit T-Pose & Legs Stability

- Fixed Full-Body Orbit stopping when T-pose fingertips reach viewport edges or when rotating to slim side-profile leg views (`Band::Legs`, views 9-12).

### 0.7.0: Community Catalog & Pack Sharing

- **Community Catalog:** Open **Library → Community** to browse starter designs or click **Refresh from GitHub** to fetch the latest community catalog from `community/catalog.json`. Filter by `Tattoos`, `Sleeves`, `Signs`, `Camo`, `Logos`, or `Packs`, and click **Install to Custom** to save any entry into your local **Custom** library.
- **Share Your Designs:** In **Library → Custom** (or any custom design preview), click **Export pack** to save a `.wipeinkpack` file and **Copy JSON** to copy a pre-formatted `community/catalog.json` entry snippet, then submit a Pull Request following `community/README.md`.

### 0.6.0: All-Biome Rust Camo, Live Symmetry & Auto T-Pose

- **Universal All-Biome Rust Camo:** Select **All-Biome Rust** in **Camo Studio** or **Rust All-Biome Camo** in **Library** for a multi-terrain camouflage matched directly to Rust's Charcoal, Pine Olive, Stone Grey, and Dry Sand swatches. Toggle **Preview on Rust skin** to inspect the `Core/Skin` linear tattoo look in advance.
- **Body Customization & Layers:** In **Editor**, enable **Live symmetry** so transforming one sleeve or chest piece mirrors its partner layer in real time. Use **Full sleeve** to populate Upper Arm and Forearm (both sides when symmetry is active), **Solo** to isolate the active layer, and **Flatten visible** (`Ctrl+Z` undoable) to merge visible unlocked layers.
- **Auto T-Pose in Orbit:** Keep **Auto T-pose in Orbit** enabled in **Advanced brush settings** (Tattoo Chair) so WipeInk automatically cycles the character into T-pose before multi-angle Orbit passes.

### 0.5.0: Line Tool, Square Brush #4, Camo Studio, Kits & Symmetry

- **Line Tool (`Shift+LMB`):** Enabled by default in **Advanced brush settings** (**Line Tool (Shift+LMB)**). Straight spans are drawn with a single `Shift+LMB` line stroke instead of stepped cursor drags, significantly speeding up signs and tattoos.
- **Square Brush #4 (Signs & Paintings):** Enabled by default for Sign/Art editors (**Square brush #4 (Signs)**). WipeInk selects Rust's Square Brush (#4) for aligned rectangular fills, validates tool anchors before painting, and aligns the grid pitch to optional **Native canvas preset** dimensions (such as `256x128`, `512x512`, or `1024x512`).
- **Ordered 2x2 Dithering & Skin Blending:** Enable **Ordered 2x2 dither (compact PNG)** in **Advanced brush settings** when painting Tattoo Chair Orbit runs to reduce PNG save size (`CheckSize` limit) compared to Floyd-Steinberg dithering. Tattoo skin simulation uses linear-RGB Core/Skin blending and a 0.95 close-up probe floor. Switch the character to T-pose (`CyclePose`) during Orbit runs so arms do not block the ribcage.
- **Camo Studio:** Open **Camo Studio** from the **Library** toolbar or **Camo** category. Choose from 6 procedural patterns (`Woodland`, `Digital EMR`, `MultiCam`, `Splinter`, `Tiger Stripe`, `Hex Tech`), 6 biome presets (`Forest`, `Snow`, `Desert`, `Night`, `Swamp`, `Rust Metal`) or 4 custom color pickers, adjust **Scale** (`0.50` to `3.00`) and **Seed**, then click **Apply & Paint**, **Open in Editor**, or **Save to Library** (renders seamless `512x512` PNG).
- **Sleeves & Tattoo Kits:** **Library** now includes 55 built-in presets, a **Sleeves** category for arm wraps, and a **Kits** category with 4 full-mannequin multi-layer kits (`Cyber Raider`, `Nordic Warrior`, `Storm Yakuza`, `Tactical Camo Kit`) that apply directly to the Editor or Paint in one click.
- **Mirror Symmetry:** In **Editor** (Mannequin composition mode), click **Mirror pair** in the layer list or **Body placement** panel to duplicate the active layer onto its mirrored body region (for example `LeftUpperArm` to `RightUpperArm`) with horizontal flip and negated X offset. Use **Center** to reset X/Y offsets to zero.

### 0.4.2: Home, Library and Editor

- **Home** opens tattoo and camo collections, image import and clan lettering. Drop a file on the window, or reopen a recent project. **Settings → Reopen the last project at startup** is optional. A recovery draft takes priority; opening a file explicitly takes precedence over both.
- **Library** supports category filters, search, favorites, recently used designs and large previews. Import an image or `.wipeinkpack`, or save your current design as a local preset. Save your project before replacing it with a pack.
- **Editor** replaces **Sketch**. Choose all layers for a flat composition. Move and scale with the mouse, use center snapping and guides, and compare the original with the processed result. Drag layers to reorder them. Rename, hide or lock layers and adjust their opacity. Hiding a layer does not remove its data from the project or pack.
- `F11` switches the editor to fullscreen and back. `Ctrl+C` copies the rendered result, not an editable project. Change shortcuts in **Settings**. **Projects** contains PNG and pack export, recovery, palette and session history.
- **Settings** lets you reset interface settings, shortcuts and calibration without deleting your designs. The optional update check contacts GitHub only when requested. It does not install software. **Help** reopens What's New.

### Design and share

1. In **Sketch**, import a PNG, JPEG, BMP, WebP or [restricted SVG](COMPATIBILITY.md#artwork-and-file-formats), paste an image (`Ctrl+V`) or pick a built-in stencil or camo pattern. Create a text sketch or add text as a layer to keep the existing art.
2. Select the layer to edit. Adjust crop, rotation, contrast and transparency. `Ctrl+Z` and `Ctrl+Y` undo and redo edits.
3. **0.4.1:** Choose what to paint or export as PNG. Use the **selected layer** for a single sketch, **all layers** for a flat design such as a logo with lettering, or the [mannequin composition](BODY-STUDIO.md) to clip layers to the current body view. The layer being edited is not necessarily the whole output.
4. Save the editable `.wipeink` project (`Ctrl+S`). PNG is a flat image. **0.4.1:** Export a `.wipeinkpack` Tattoo Pack to share the editable composition. It can contain original artwork beyond what the PNG shows. Reopen it with **Open project** and check its contents and redistribution rights before sharing.

### Paint and recovery

**Paint controls the Windows mouse.** [Facepunch ToS §3.1(v)](https://facepunch.com/legal/tos) prohibits automation software that interacts with or affects Facepunch Services. Using it with Rust risks suspension or a ban. No approval or anti-cheat safety is claimed. Use only a target you are authorized to automate.

- Check the target window, capture, palette, brush controls, mask and bounds before starting. [Detection can be wrong](VISION.md). **Fit** keeps the whole image, **Fill** crops it and **Stretch** changes its proportions. A mural splits the artwork into tiles for separate placements.
- `Ctrl+Shift+F8` captures a point under the cursor. `Ctrl+Shift+F9` starts or resumes painting. **Stop with `Ctrl+Shift+F10` or `Esc`** if focus or placement changes.
- **0.4.2:** After capture, press **Start**. WipeInk selects the brush and colors, including hard brush #3 for signs. The Tattoo Chair uses a fixed brush. The preview estimates ink on the captured surface.
- **Auto-probe brush & Advanced settings** are optional. By default, WipeInk automatically probes two dots on the first **Start** for each editor/window, measures diameters and opacity, undoes both dots cleanly, and saves the calibration across restarts. Toggle **Auto-probe brush on start**, trigger **Re-probe now**, or enter manual min/max/opacity values in the collapsed **Advanced brush settings** section.
- **Simulate ink** shows estimated strokes on the capture, not a live result. The preview opacity control only fades the overlay. Signs require hard brush #3. Orbit uses four level views without dithering. If the editor, brush, palette or view cannot be verified, inspect the target before resuming. Old plans with different spacing require a new run.
- **Single view:** Checkpoints and **Verify & Touch-up** apply to one view. **0.4.1:** Keep the saved plan and its separate progress file together. Reopen the same artwork, restore the same view and recapture the target. Resume checks the artwork and target against the saved plan. The preview is rebuilt from the strokes; it does not restore the external canvas. Check the actual canvas yourself. If the checkpoint is incompatible, start a new run instead. **Older checkpoints cannot resume.**
- **Full Body → Orbit & Paint (0.4.2):** WipeInk resets the view and paints from four sides at three heights: upper body, hips and legs. It uses the editor's Num1, Num3, Ctrl+Num1 and Ctrl+Num3 commands. If the view does not change, check Num Lock. Each pass projects the design separately. Check seams, hands and feet before saving. ETA covers only the current pass. Orbit does not save a resumable checkpoint.
- Optional **Timelapse GIF** records the target area. Review recordings for private information. **0.4.1** reduces frames before storing them to limit memory use.

### Troubleshooting

In **Settings**, review local diagnostics before sharing. Include the release tag or source revision, Windows version, display scaling, output source and error text. Remove private details. Do not post game captures, raw checkpoint files or private paths. For vulnerabilities use [private reporting](../SECURITY.md).

## Русский

**Версия:** [Скачать v0.7.1 для Windows x64](https://github.com/bobberdolle1/WipeInk/releases/tag/v0.7.1).

### 0.7.1: Стабильность Orbit в Т-позе и на ногах

- Исправлена остановка кругового нанесения (Orbit), когда кончики пальцев в Т-позе касались краёв экрана 16:9 и при повороте на узкие боковые ракурсы ног (`Band::Legs`, ракурсы 9-12).

### 0.7.0: Каталог сообщества и обмен наборами

- **Каталог сообщества:** Откройте **Библиотека → Сообщество**, чтобы просмотреть стартовую подборку дизайнов или нажать **Обновить с GitHub** и загрузить свежий `community/catalog.json`. Фильтруйте работы по категориям и нажимайте **Установить в «Мои»** для сохранения дизайна в локальную коллекцию.
- **Публикация своих дизайнов:** На карточке или превью дизайна в **Мои дизайны** доступны кнопки **Экспорт пака** (сохранение `.wipeinkpack`) и **Копировать JSON** (готовый фрагмент для `community/catalog.json`), а инструкция по оформлению Pull Request находится в `community/README.md`.

### 0.6.0: Единый камуфляж Rust, синхронная симметрия и авто Т-поза

- **Универсальный камуфляж для всех биомов:** В **Студии камуфляжа** выберите биом **Все биомы Rust** и рисунок **Универсал Rust** (или пресет/комплект `Универсал (все биомы)` в **Библиотеке**), подобранный точно под слоты палитры Rust (уголь, хвоя, камень, сухая трава). Флажок **Превью на коже Rust** показывает итоговый вид татуировки по шейдеру `Core/Skin`, не меняя экспорт.
- **Кастомизация тела и работа со слоями:** Включите **Синхронная симметрия** в **Редакторе**, чтобы парные слои двигались, масштабировались и поворачивались зеркально в реальном времени. Кнопка **Весь рукав** накладывает рисунок сразу на плечо и предплечье (и на вторую руку при включённой симметрии). Кнопка **Только этот** изолирует выбранный слой, а **Объединить видимые** сливает видимые слои в один (отменяется по `Ctrl+Z`).
- **Авто Т-поза в Orbit:** Опция **Авто Т-поза в Orbit** в **Расширенных настройках кисти** автоматически переводит персонажа в Т-позу кнопкой позы перед круговым нанесением.

### 0.5.0: Линии, квадратная кисть №4, Студия камуфляжа, комплекты и симметрия

- **Линии `Shift+ЛКМ`:** Включено по умолчанию в разделе **Расширенные настройки кисти** (**Линии Shift+ЛКМ**). Прямые отрезки рисуются одним штрихом `Shift+ЛКМ` вместо пошагового ведения курсора, что заметно ускоряет нанесение табличек и татуировок.
- **Квадратная кисть №4 (таблички и картины):** Включено по умолчанию для редактора картин (**Квадратная кисть №4 (таблички)**). WipeInk выбирает квадратную кисть №4 в Rust, проверяет индикатор инструмента перед стартом и при необходимости ограничивает шаг сетки через **Пресет текстуры холста** (`Auto`, `256x128`, `512x512`, `1024x512` и др.).
- **Упорядоченный дизеринг 2x2 и кожа:** Включите **Упорядоченный дизеринг 2x2** в **Расширенных настройках кисти** для кругового нанесения в тату-кресле, чтобы итоговый PNG не превышал лимит сохранения Rust (`CheckSize`). Расчёт цвета на коже использует линейное RGB-смешивание и верхнюю границу замера `0.95`. Для обхода тела переключите модель в T-позу (`CyclePose`), чтобы руки не перекрывали рёбра.
- **Студия камуфляжа:** Откройте **Студия камуфляжа** в панели **Библиотека** или в категории **Камуфляж**. Доступны 6 алгоритмов (`Woodland`, `Digital EMR`, `MultiCam`, `Splinter`, `Tiger Stripe`, `Hex Tech`), 6 биомов (`Forest`, `Snow`, `Desert`, `Night`, `Swamp`, `Rust Metal`) или 4 произвольных цвета, настройки **Масштаб** (`0.50..3.00`) и **Зерно (Seed)**. Кнопки **Нанести**, **В редактор** и **Сохранить в библиотеку** генерируют бесшовный `512x512` камуфляж.
- **Рукава и комплекты:** В **Библиотеке** теперь 55 встроенных пресетов, отдельная категория **Рукава** и категория **Комплекты** с 4 многослойными наборами для манекена (`Кибер-рейдер`, `Северный воин`, `Шторм Якудза`, `Тактический камуфляж`), которые применяются в редактор или на нанесение в один клик.
- **Зеркальная симметрия:** В **Редакторе** (режим манекена) кнопка **Зеркальная копия** в списке слоёв или блоке **Размещение на теле** создаёт парный слой на противоположной части тела (например, с левого плеча на правое) с отражением рисунка и инверсией смещения по X. Кнопка **По центру** сбрасывает смещение в `0`.

### 0.4.2: главная, библиотека и редактор

- На **главной** выберите татуировку, камуфляж, картинку или клановый тег. Можно перетащить файл в окно либо открыть недавний проект. В **Настройках** включите открытие последнего проекта при запуске. Если есть черновик, сначала появится кнопка восстановления. Явно указанный при запуске файл важнее обеих настроек.
- В **Библиотеке** доступны категории, поиск, избранное, недавно использованные дизайны и крупный просмотр. Импортируйте рисунок или `.wipeinkpack` либо сохраните свою композицию как локальный пресет. Перед заменой проекта пакетом сохраните свою работу.
- **Редактор** заменяет вкладку **Эскиз**. Чтобы совместить несколько рисунков, выберите все слои. Перемещайте и масштабируйте их мышью, включайте направляющие и привязку к центру, сравнивайте исходник с результатом обработки. Перетаскивайте слои в списке, меняйте имена и прозрачность, скрывайте и блокируйте слои. Скрытый слой остаётся в проекте и пакете.
- `F11` переключает полноэкранный режим редактора. `Ctrl+C` копирует готовое изображение без отдельных слоёв. Сочетания меняются в **Настройках**. В разделе **Проекты** находятся экспорт PNG и пакетов, восстановление, палитра и история нанесений.
- В **Настройках** можно сбросить параметры интерфейса, сочетания клавиш и калибровку, не удаляя рисунки. Проверка обновлений обращается к GitHub только по нажатию кнопки и ничего не устанавливает. Экран «Что нового» можно открыть повторно в разделе **Помощь**.

### Эскиз и обмен

1. Во вкладке **Эскиз** откройте PNG, JPEG, BMP, WebP или [SVG с ограничениями](COMPATIBILITY.md#artwork-and-file-formats), вставьте изображение (`Ctrl+V`) или выберите трафарет либо камуфляж. Надпись можно сделать отдельным эскизом или добавить слоем поверх рисунка.
2. Выберите слой для правки. Настройте обрезку, поворот, контраст и прозрачность. `Ctrl+Z` отменяет действие, `Ctrl+Y` повторяет его.
3. **0.4.1:** Выберите источник для нанесения и экспорта PNG. **Выбранный слой** подходит для одного рисунка. **Все слои** дают плоскую композицию, например логотип с надписью. [Манекен](BODY-STUDIO.md) обрезает слои по контурам участков тела на текущем виде.
4. Сохраните редактируемый проект `.wipeink` (`Ctrl+S`). В PNG слои объединены. **0.4.1:** Для обмена редактируемой композицией экспортируйте пакет `.wipeinkpack`. В него могут входить исходники, которых не видно в PNG. Перед отправкой откройте пакет как проект, проверьте содержимое и права на распространение материалов.

### Нанесение и восстановление

**Программа управляет мышью Windows.** [Правила Facepunch, §3.1(v)](https://facepunch.com/legal/tos) запрещают автоматизацию, которая взаимодействует с сервисами Facepunch или влияет на них. Использование с Rust грозит блокировкой. Одобрение Facepunch и безопасность для античита не подтверждены. Работайте только с теми приложениями, где автоматизация разрешена.

- Проверьте выбранное окно, захваченный кадр, палитру, кисть, маску и границы рисунка. [Распознавание может ошибаться](VISION.md). **Вписать** сохраняет весь рисунок, **Заполнить** обрезает края, **Растянуть** меняет пропорции. Сетка мурала делит картинку на части для раздельного размещения.
- `Ctrl+Shift+F8` захватывает точку под курсором. `Ctrl+Shift+F9` запускает или продолжает нанесение. При смене фокуса или смещении рисунка **остановите работу: `Ctrl+Shift+F10` или `Esc`**.
- **0.4.2:** после захвата нажмите **Старт**. WipeInk сама выбирает цвета и кисть. Для картин и табличек используется твёрдая кисть №3, для тату-кресла кисть фиксированного размера. Предпросмотр показывает примерное покрытие.
- **Авто-замер кисти и расширенные настройки** необязательны. По умолчанию при первом нажатии **Старт** для окна/редактора WipeInk сама ставит 2 пробные точки, измеряет диаметр и укрывистость, отменяет их через Undo, сохраняет замер между запусками и сразу начинает нанесение. В свёрнутом разделе **Расширенные настройки кисти** можно отключить **Авто-замер кисти при старте**, нажать **Повторить замер сейчас** или задать min/max/укрывистость вручную.
- **Отпечатки** показывают прогноз на захваченном кадре. «Видимость эскиза» меняет только прозрачность предпросмотра. Для картин обязательна твёрдая кисть №3. Обход использует четыре ракурса без наклона и дизеринга. При потере редактора, кисти, палитры или ракурса проверьте окно перед продолжением. Старые планы с другим шагом сетки нужно пересчитать.
- **Один ракурс:** доступны чекпоинт и **Проверить и докрасить**. **0.4.1:** Храните план и отдельный файл прогресса вместе. Откройте тот же рисунок, верните исходный ракурс и заново захватите окно. Перед продолжением программа сверяет рисунок и цель с сохранённым планом. Предпросмотр восстанавливается по штрихам, но содержимое внешнего холста не восстанавливается. Проверьте его самостоятельно. При несовместимости начните заново. **Старые чекпоинты не поддерживаются.**
- **Всё тело → Круговое нанесение (0.4.2):** WipeInk выравнивает вид и обходит модель с четырёх сторон на уровне торса, бёдер и ног. Ракурсы переключаются командами редактора Num1, Num3, Ctrl+Num1 и Ctrl+Num3. Если вид не меняется, проверьте Num Lock. Рисунок проецируется заново на каждом проходе. Перед сохранением проверьте стыки, кисти рук и ступни. Оценка времени относится только к текущему проходу. Возобновить обход с диска нельзя.
- **Таймлапс GIF** записывает область нанесения. Убедитесь, что в запись не попали личные данные. В **0.4.1** кадры уменьшаются до сохранения в памяти.

### Если возникла ошибка

В разделе **Настройки** просмотрите локальный диагностический отчёт. Для сообщения об ошибке укажите точную версию, версию Windows, масштаб экрана, источник рисунка и текст ошибки. Удалите личные данные. Не публикуйте игровые снимки, файлы чекпоинтов и приватные пути. Об уязвимостях сообщайте [непублично](../SECURITY.md).
