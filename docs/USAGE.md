# Using WipeInk / Руководство пользователя

[Downloads and checksums / Загрузки и проверка SHA-256](../README.md#downloads) · [English](#english) · [Русский](#русский)

## English

**Version:** [Download v0.8.0 for Windows x64](https://github.com/bobberdolle1/WipeInk/releases/tag/v0.8.0).

### 0.8.0: Tattoo shading, Orbit and sign details

- Try **Black & Grey** for portraits or select **Flecktarn**, **Izlom** or **Yellow Dubok** in Camo Studio. Orbit checks all 12 views before painting. Inspect the seams before saving.
- **Rebuild older square-brush plans** before resuming. Brush #4 now fits the grid more precisely. Keep the editor window on one display and capture it again after changing monitors.

### 0.7.1: Orbit T-Pose & Legs Stability

- Fixed Full-Body Orbit stopping when T-pose fingertips reach viewport edges or when rotating to slim side-profile leg views (`Band::Legs`, views 9-12).

### 0.7.0: Community Catalog & Pack Sharing

- **Community Catalog:** Open **Library → Community** to browse starter designs or click **Refresh from GitHub** to fetch the latest community catalog from `community/catalog.json`. Filter by `Tattoos`, `Sleeves`, `Signs`, `Camo`, `Logos`, or `Packs`, and click **Install to Custom** to save any entry into your local **Custom** library.
- **Share Your Designs:** In **Library → Custom** (or any custom design preview), click **Export pack** to save a `.wipeinkpack` file and **Copy JSON** to copy a pre-formatted `community/catalog.json` entry snippet, then submit a Pull Request following `community/README.md`.

### Camo Studio presets

Open **Library → Camo Studio** and choose **Flecktarn · Beech**, **Izlom · Taiga** or **Yellow Dubok**. Each sets a pattern, four colors and a scale without changing the seed. Adjust them separately or roll a new seed. **Preview on Rust skin** changes only the preview, not the exported tile.

### 0.6.0: All-Biome Rust Camo, Live Symmetry & Auto T-Pose

- **Universal All-Biome Rust Camo:** Select **All-Biome Rust** in **Camo Studio** or **Rust All-Biome Camo** in **Library** for a multi-terrain camouflage matched directly to Rust's Charcoal, Pine Olive, Stone Grey, and Dry Sand swatches. Toggle **Preview on Rust skin** to inspect the `Core/Skin` linear tattoo look in advance.
- **Body Customization & Layers:** In **Editor**, enable **Live symmetry** so transforming one sleeve or chest piece mirrors its partner layer in real time. Use **Full sleeve** to populate Upper Arm and Forearm (both sides when symmetry is active), **Solo** to isolate the active layer, and **Flatten visible** (`Ctrl+Z` undoable) to merge visible unlocked layers.
- **Auto T-Pose in Orbit:** Keep **Auto T-pose in Orbit** enabled in **Advanced brush settings** (Tattoo Chair) so WipeInk automatically cycles the character into T-pose before multi-angle Orbit passes.

### 0.5.0: Line Tool, Square Brush #4, Camo Studio, Kits & Symmetry

- **Line Tool (`Shift+LMB`):** Enabled by default in **Advanced brush settings** (**Line Tool (Shift+LMB)**). Straight spans are drawn with a single `Shift+LMB` line stroke instead of stepped cursor drags, significantly speeding up signs and tattoos.
- **Square Brush #4 (Signs & Paintings):** Enabled by default for Sign/Art editors (**Square brush #4 (Signs)**). WipeInk selects Rust's Square Brush (#4) for aligned rectangular fills, validates tool anchors before painting, and aligns the grid pitch to optional **Native canvas preset** dimensions (such as `256x128`, `512x512`, or `1024x512`).
- **Dithering and skin:** Compare a single view without dithering first. Ordered 2×2 dithering adds a regular pattern. Orbit does not use dithering. The preview estimates ink over the captured skin, including repeated layers.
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

**How Paint works:** WipeInk does not read or inject into game memory; it uses standard Windows mouse and keyboard input on the open painting canvas. **Stop anytime with `Ctrl+Shift+F10` or `Esc`.**

- Check the target window, capture, palette, brush controls, mask and bounds before starting. [Detection can be wrong](VISION.md). **Fit** keeps the whole image, **Fill** crops it and **Stretch** changes its proportions. A mural splits the artwork into tiles for separate placements.
- `Ctrl+Shift+F8` captures a point under the cursor. `Ctrl+Shift+F9` starts or resumes painting. **Stop with `Ctrl+Shift+F10` or `Esc`** if focus or placement changes.
- **Start / Resume:** switch to the target window within 10 seconds. Auto-probing can focus it first. After an interruption check the editor and placement before resuming. If the saved position or plan changed, reopen it for review.
- **Signs and paintings:** square brush #4 uses complete, non-overlapping cells. Rebuild older square-brush plans. Hard brush #3 overlaps neighboring strokes. The Tattoo Chair uses a fixed brush.
- **SDR and HDR:** keep the entire Rust client area on one display in the foreground. Capture again after moving between displays, changing resolution, scaling, HDR or SDR content brightness. A different display requires its own calibration even at the same DPI. If Windows cannot provide an HDR frame, WipeInk stops rather than sampling washed-out colors.
- **Small HDR color fields:** if the HEX digits are too small or ambiguous, WipeInk cannot verify the selected shade. Increase the game window size or switch to the fixed color palette, then capture again. Enlarging WipeInk itself does not enlarge the game's controls.
- **Auto-probe brush** uses two test marks when available. If measurement or cleanup fails, painting is cancelled. Inspect the canvas before recapturing. Measurements are specific to the editor, window size, DPI and display color settings. **Advanced brush settings** also offers manual values and **Re-probe now**.
- **Tattoo zoom:** Frame the area first, then capture the window. Zoom enlarges the brush on screen as well as the model. For a single view, automatic probing repeats after a new capture even if the window size has not changed. The floating **Monitor** stays closed by default in the chair so it does not cover the model.
- **Simulate ink** shows a prediction, not a live result. A fixed brush can be wider than the grid spacing. With a faint Tattoo Chair probe, adjacent strokes overlap to avoid stripes. The preview accounts for their softer edges and the underlying skin. Artwork matching limits highlights to the brightness available on that skin; it cannot make ink lighter than the surface. Recalculate the plan after changing the lighting, placement, brush or mask. For signs, check the selected hard brush (#3) or square brush (#4).
- **Tattoo: Skin highlights** (off by default, under **Settings** in Paint) leaves pale, near-neutral or skin-colored highlights unpainted for a single Tattoo Chair view. With a soft overlapping brush, WipeInk leaves a little more room around isolated glints. Check **Simulate ink**: white areas show the skin color, and dark blues can still look purple on warm skin. Use a clean area. The choice is saved with calibration, not in the project or PNG. It does not apply to signs, solid fills, Orbit or touch-up. Turn it off to keep full coverage.
- **Black & Grey** (Paint > Settings) fits a portrait or engraving to the neutral inks in the captured palette. Skin supplies the brightest tone. Use one view with a measured brush and start with dithering off. This setting takes precedence over Skin highlights and does not change the PNG. For color tattoos, WipeInk samples the light on clean skin near each stroke. Recapture after moving the camera or changing the light.
- **Verify & Touch-up:** Pink cells resemble the original surface and are candidates for touch-up. Amber cells need manual review and are excluded. Check the camera and lighting before adding more ink.
- **Single view:** Checkpoints and **Verify & Touch-up** apply to one view. **0.4.1:** Keep the saved plan and its separate progress file together. Reopen the same artwork, restore the same view and recapture the target. Resume checks the artwork and target against the saved plan. The preview is rebuilt from the strokes; it does not restore the external canvas. Check the actual canvas yourself. If the checkpoint is incompatible, start a new run instead. **Older checkpoints cannot resume.**
- **Auto T-pose:** Orbit checks for outstretched arms before painting. If it cannot confirm the pose, select it with **CyclePose** and capture the chair again.
- **Orbit** visits all 12 views without paint first. Keep the camera and lighting unchanged. On the second circuit WipeInk skips areas that visibly changed in earlier passes. Faint ink and hidden surfaces can still leave seams.
- **Full Body → Orbit & Paint (0.4.2):** WipeInk resets the view and paints from four sides at three heights: upper body, hips and legs. It uses the editor's Num1, Num3, Ctrl+Num1 and Ctrl+Num3 commands. If the view does not change, check Num Lock. Each pass projects the design separately. Check seams, hands and feet before saving. ETA covers only the current pass. Orbit does not save a resumable checkpoint.
- Optional **Timelapse GIF** records the target area. Review recordings for private information. **0.4.1** reduces frames before storing them to limit memory use.

### Troubleshooting

In **Settings**, review local diagnostics before sharing. Include the release tag or source revision, Windows version, display scaling, output source and error text. Remove private details. Do not post game captures, raw checkpoint files or private paths. For vulnerabilities use [private reporting](../SECURITY.md).

## Русский

**Версия:** [Скачать v0.8.0 для Windows x64](https://github.com/bobberdolle1/WipeInk/releases/tag/v0.8.0).

### 0.8.0: Оттенки тату, Orbit и детали табличек

- Для портретов попробуйте **Black & Grey**. В студии камуфляжа появились **«Флектарн»**, **«Излом»** и **«Жёлтый дубок»**. Orbit проверяет все 12 ракурсов перед нанесением. Перед сохранением осмотрите стыки.
- **Создайте старые планы для квадратной кисти заново.** Кисть №4 теперь точнее попадает в размер ячейки. Держите окно редактора целиком на одном экране. После смены монитора повторите захват.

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
- **Дизеринг и кожа:** Сначала сравните один ракурс без дизеринга. Упорядоченный дизеринг 2×2 добавляет регулярный узор. В круговом режиме дизеринг отключён. Предпросмотр оценивает цвет на захваченной коже с учётом повторных слоёв.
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

**Как работает нанесение:** WipeInk не читает и не меняет память игры, а использует стандартный ввод мыши и клавиатуры Windows поверх открытого холста. **Остановка в любой момент: `Ctrl+Shift+F10` или `Esc`.**

- Проверьте выбранное окно, захваченный кадр, палитру, кисть, маску и границы рисунка. [Распознавание может ошибаться](VISION.md). **Вписать** сохраняет весь рисунок, **Заполнить** обрезает края, **Растянуть** меняет пропорции. Сетка мурала делит картинку на части для раздельного размещения.
- `Ctrl+Shift+F8` захватывает точку под курсором. `Ctrl+Shift+F9` запускает или продолжает нанесение. При смене фокуса или смещении рисунка **остановите работу: `Ctrl+Shift+F10` или `Esc`**.
- **Старт / Продолжить:** переключитесь в целевое окно в течение 10 секунд. Автозамер может сам вывести его на передний план. После остановки проверьте редактор и положение рисунка. Если сохранённый план или позиция изменились, откройте их заново и проверьте перед продолжением.
- **Картины и таблички:** квадратная кисть №4 укладывает полные ячейки без перекрытий. Пересчитайте старые планы для этой кисти. Твёрдая кисть №3 перекрывает соседние штрихи. В тату-кресле размер кисти фиксирован.
- **SDR и HDR:** держите окно целиком на одном мониторе на переднем плане. После изменения разрешения, масштаба, HDR или яркости SDR-содержимого захватите окно заново. На другом мониторе повторите калибровку даже при одинаковом DPI. Если Windows не отдаёт HDR-кадр, WipeInk остановится, а не будет подбирать краски по пересвеченному изображению.
- **Мелкие цифры HEX в HDR:** если цвет нельзя прочитать однозначно, увеличьте окно игры или переключитесь на фиксированную палитру и захватите окно заново. Увеличение окна WipeInk не меняет размер элементов игры.
- **Авто-замер кисти** использует две пробные точки, когда доступна отмена. Если замер или очистку не удалось подтвердить, нанесение отменяется. Проверьте холст и заново захватите окно. Замер привязан к редактору, размеру окна, DPI и настройкам цвета дисплея. В **Расширенных настройках кисти** можно задать значения вручную или нажать **Повторить замер сейчас**.
- **Зум в кресле:** сначала приблизьте нужный участок, потом захватите окно. На экране вместе с моделью увеличивается отпечаток кисти. Для одного ракурса после нового захвата авто-замер повторяется даже при прежнем размере окна. В кресле плавающий **Монитор** по умолчанию закрыт, чтобы не перекрывать модель.
- **Отпечатки** показывают прогноз, а не фактический результат. Фиксированная кисть может быть шире шага сетки. При слабом пробном отпечатке в тату-кресле WipeInk сохраняет перекрытие соседних штрихов, чтобы избежать полос. Это может увеличить время нанесения. Для картин проверьте выбор твёрдой кисти №3 или квадратной №4. При смене кисти, шага или маски пересчитайте план.
- **Тату: блики без чернил** («Нанесение» → «Параметры», по умолчанию выключено). Для одного ракурса в тату-кресле светлые нейтральные и близкие к коже участки остаются без чернил. Если мазки мягкой кисти перекрываются, WipeInk оставляет чуть больше места вокруг точечных бликов. Выберите чистый участок и проверьте **Отпечатки**: вместо белого видна кожа, а тёмно-синий на тёплой коже может выглядеть фиолетовым. Настройка сохраняется с калибровкой, не меняет проект и PNG, не применяется к картинам, сплошной заливке, обходу и докраске. Для сплошного покрытия отключите её.
- **Black & Grey** («Нанесение» > «Параметры») подбирает контраст портрета или гравюры под серые краски из палитры кресла. Самый светлый тон даёт кожа. Для начала выберите один ракурс, выполните замер кисти и выключите дизеринг. Этот режим заменяет «Блики без чернил» и не меняет PNG. На цветных тату WipeInk учитывает освещение чистой кожи рядом с каждым мазком. При смене ракурса или света заново захватите окно.
- **Проверить и докрасить:** розовые ячейки похожи на исходную поверхность и предлагаются к докраске. Жёлтые требуют ручной проверки и в докраску не попадают. Перед повторным слоем проверьте ракурс и освещение.
- **Один ракурс:** доступны чекпоинт и **Проверить и докрасить**. **0.4.1:** Храните план и отдельный файл прогресса вместе. Откройте тот же рисунок, верните исходный ракурс и заново захватите окно. Перед продолжением программа сверяет рисунок и цель с сохранённым планом. Предпросмотр восстанавливается по штрихам, но содержимое внешнего холста не восстанавливается. Проверьте его самостоятельно. При несовместимости начните заново. **Старые чекпоинты не поддерживаются.**
- **Авто Т-поза:** перед круговым нанесением WipeInk проверяет, что руки разведены в стороны. Если позу не удалось подтвердить, выберите её кнопкой **CyclePose** и заново захватите окно кресла.
- **Круговое нанесение** сначала проверяет все 12 ракурсов без краски. Не меняйте камеру и освещение. На втором круге WipeInk пропускает участки, которые заметно изменились за предыдущие проходы. При слабом отпечатке и на скрытых участках стыки всё ещё возможны.
- **Всё тело → Круговое нанесение (0.4.2):** WipeInk выравнивает вид и обходит модель с четырёх сторон на уровне торса, бёдер и ног. Ракурсы переключаются командами редактора Num1, Num3, Ctrl+Num1 и Ctrl+Num3. Если вид не меняется, проверьте Num Lock. Рисунок проецируется заново на каждом проходе. Перед сохранением проверьте стыки, кисти рук и ступни. Оценка времени относится только к текущему проходу. Возобновить обход с диска нельзя.
- **Таймлапс GIF** записывает область нанесения. Убедитесь, что в запись не попали личные данные. В **0.4.1** кадры уменьшаются до сохранения в памяти.

### Если возникла ошибка

В разделе **Настройки** просмотрите локальный диагностический отчёт. Для сообщения об ошибке укажите точную версию, версию Windows, масштаб экрана, источник рисунка и текст ошибки. Удалите личные данные. Не публикуйте игровые снимки, файлы чекпоинтов и приватные пути. Об уязвимостях сообщайте [непублично](../SECURITY.md).
