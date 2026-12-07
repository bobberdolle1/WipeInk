# Share Templates

Ready-to-paste posts written in plain language for Steam, Reddit (`r/playrust`), Discord, and Telegram.

---

## 1. Steam / Reddit (English)

**Title:** `Made a fast CV auto-painter for Rust Skin Deep tattoos AND signs/murals (not a 1px dot clicker)`

```text
Got tired of waiting forever for old sign clickers to poke pixel-by-pixel in the Skin Deep update (or dropping color clicks at 35 fps), so I built a standalone Windows tool in Rust.

Just pushed v0.3.0. What it does now:
- Auto-detects the Tattoo Chair (4x8, 32 colors) AND Wooden/Metal/Neon Signs (4x16, 64 colors) in one click, snapping the canvas box onto the sign or character silhouette automatically
- Multi-brush strokes + TSP routing (thick brush for big fills, thin brush for details, optional Bucket pre-fill) with body mask toggle so ink doesn't spill off the body
- Built-in Mural Grid (2x1 up to 3x3) to split large art across adjacent signs edge-to-edge
- Built-in Text & Clan Tag generator (outlined lettering right inside the app)
- Character rotation buttons (-90 / 180 / +90) for back/side tattoos + seamless Forest/Winter/Desert/Urban full-body camo presets
- Checkpoint/Resume if interrupted, accurate pre-start ETA, optional Timelapse GIF export, and post-paint touch-up scan

No Python or setup needed, single portable .exe:
https://github.com/bobberdolle1/WipeInk/releases/latest

Open source (MIT), if it helps a star on GitHub is appreciated:
https://github.com/bobberdolle1/WipeInk
```

---

## 2. Discord / Telegram / VK (Русский)

```text
Сделал авто-рисовалку под тату Skin Deep и картины/таблички в Rust, а не очередной кликер "по точечке".

Вышла версия v0.3.0:
- В 1 клик снимает окно Rust и сам понимает, что открыто: Тату-кресло (32 цвета) или Картина / Табличка / Неон (64 цвета)
- Находит ползунок РАЗМЕР и сам подгоняет рамку под табличку или силуэт персонажа (для табличек маска тела выключается сама)
- Красит толстой кистью крупные куски, а потом тонкой добивает детали по короткому TSP-маршруту
- Нарезка муралов (2x1, 2x2, 3x2, 3x3) стык в стык для нескольких табличек подряд
- Встроенный генератор надписей и клан-тегов (латиница + кириллица с обводкой) прямо в эскизе
- Поворот персонажа (-90 / 180 / +90 / Сброс) прямо из программы для спины и боков + бесшовный камуфляж (лес, зима, пустыня, ночь)
- Чекпоинт с продолжением если сбилось, точный ETA до старта и опциональная запись таймлапса в GIF

Один .exe без питона и установок, интерфейс RU/EN:
Скачать exe: https://github.com/bobberdolle1/WipeInk/releases/latest
Исходники (MIT, если зашло, закиньте звезду на гитхаб): https://github.com/bobberdolle1/WipeInk
```
