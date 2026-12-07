# Share Templates

Ready-to-paste posts written in plain language for Steam, Reddit (`r/playrust`), Discord, and Telegram.

---

## 1. Steam / Reddit (English)

**Title:** `Made a fast auto-painter for the Skin Deep tattoo chair (not a 1px dot clicker)`

```text
Got tired of waiting forever for old sign clickers to poke tattoos dot-by-dot in the new Skin Deep update (or straight up missing color clicks at 35 fps), so I made a small standalone Windows tool in Rust.

Instead of clicking pixel-by-pixel, it captures the Rust tattoo screen in one click, auto-detects the 4x8 palette + Size slider, and drags the Size slider to fill big areas with a thick brush first before doing fine details. Also has a body mask toggle so ink stays on your character instead of spilling into the background, plus a quick touch-up scan for missed spots.

You can drop any PNG/JPG/SVG or clipboard screenshot, drag/resize it directly over the character preview (Torso, Full Body, Head, Shoulder, or 2x2/3x3 patterns + seamless Forest/Winter/Desert/Urban full-body camo), and hit Start (Ctrl+Shift+F9, Esc or moving the mouse stops it immediately).

No Python or setup needed, single portable .exe:
https://github.com/bobberdolle1/WipeInk/releases/latest

Open source (MIT), if it works well for you a star on GitHub helps a lot:
https://github.com/bobberdolle1/WipeInk
```

---

## 2. Discord / Telegram / VK (Русский)

```text
Сделал нормальную рисовалку под новый тату-редактор в Rust (Skin Deep), а не очередной кликер «по точечке».

Что умеет:
- В 1 клик снимает окно Rust, сам находит 32 цвета, ползунок размера кисти и силуэт персонажа
- Заливает крупные куски толстой кистью (сам двигает ползунок РАЗМЕР), потом тонкой добивает детали по короткому маршруту
- Маска тела (краска не летит в пустоту вокруг рук), зоны Торс / Фулл-бади / Лицо / Плечо и паттерны 2x2 / 3x3
- Встроенный бесшовный камуфляж (лес, зима, пустыня, ночь) для фулл-бади набивки + готовые эскизы (воровские звёзды, купола, паутина, кинжал и роза)
- Двигаешь эскиз прямо поверх скриншота перса и сразу видишь превью в реальных 32 цветах игры
- Один .exe без питона и установок, интерфейс RU/EN

Скачать exe: https://github.com/bobberdolle1/WipeInk/releases/latest
Исходники (MIT, если зашло, закиньте звезду на гитхаб): https://github.com/bobberdolle1/WipeInk
```
