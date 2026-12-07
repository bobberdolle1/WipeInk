# Changelog

## 0.2.0 (Live Rust Skin Deep Computer-Vision Tattoo Auto-Painter)

- **Live Window Capture & Auto-CV (`BitBlt` / `PrintWindow`)**: One-click target capture (`RustClient`, `MS Paint`, or any window) with automatic detection of the 4x8 (32-swatch) Rust color palette, the continuous horizontal `РАЗМЕР` (Size) brush slider, and the character silhouette on the studio backdrop.
- **High-Speed Multi-Brush TSP Stroke Engine**: Removed slow per-step 512-window occlusion walks and 40 ms cursor stalls; added `Turbo` / `Fast` / `Balanced` / `Safe` speed profiles, automatic continuous brush-slider scaling for thick coarse fills + fine detail passes, and nearest-neighbor TSP stroke routing.
- **Reliable Unity UI Click Timing**: Added dedicated `click_ui` and slider dwell timing (`25 ms` hover settle, `55 ms` hold, `40 ms` post-release settle) so palette swatch switches and brush slider drags register reliably even at 25-38 FPS.
- **Streamlined Bilingual UI (`RU` / `EN`)**: Rebuilt into 3 focused tabs (`Эскиз / Sketch`, `Нанесение / Paint`, `Настройки / Settings`) with live semi-transparent tattoo overlay on the captured character, 1-click zone presets (`Торс`, `Фулл-бади`, `Лицо`, `Плечо`), `2x2`/`3x3` pattern tiling, live 32-color Rust quantized preview, direct `Ctrl+Shift+F9` hotkey start from inside Rust, and persistent JSON calibration.
- **Built-in Tattoos & Full-Body Camo Presets**: Added seamless full-body camo patterns (Forest, Winter, Desert, Urban Stealth) plus Воровские звёзды (8-pt Thief Stars), Купола (Church Domes), Паутина (Spiderweb), Кинжал и роза (Dagger & Rose), alongside Last Light, Tide Mark, and Wayfinder.
- **Post-Paint CV Verification & Touch-Up**: Re-captures the painted canvas, computes pixel coverage, and runs an automatic touch-up pass on missed pixels.

## 0.1.1 (initial pointer-painting prototype)

- Added independent pointer-painting prototype, monitor overlay, and calibration tests.

## 0.1.0 (initial studio foundation)

- Added core image decoding, perceptual OKLab quantization, dithering, stroke planning, and desktop UI.
