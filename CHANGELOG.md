# Changelog

## 0.8.0 (Tattoo Chair, Orbit & Sign Detail)

- **Tattoo Chair:** Black & Grey fits portraits and engravings to the available grey inks and uses bare skin for highlights. Color matching now accounts for changes in light across clean skin.
- **Zoom:** A new single-view capture requests a fresh brush measurement when auto-probing is on. The floating monitor no longer opens over the model automatically.
- **Orbit:** Auto T-pose checks that both arms are extended. WipeInk checks all 12 views before painting and skips visibly repainted areas where views overlap.
- **Window capture:** Rust status bars no longer show up as a Tattoo Chair palette after you leave the editor.
- **Multiple displays:** Brush measurements and saved painting progress now distinguish monitors even at the same DPI, resolution and brightness. Keep the entire Rust client area on one display in SDR as well as HDR.
- **Camo Studio:** Added Flecktarn, Izlom and Yellow Dubok presets. Use the suggested colors and scale or mix patterns and palettes with your own seed.
- **HDR signs:** When the color preview clips light shades to white, WipeInk reads the HEX digits and checks the color picker before painting.
- **Editor scaling:** Fixed missed Tattoo Chair swatches at small sizes and Size sliders on tall or ultrawide displays. A blurred edge should no longer extend the slider into the number field.
- **Small HEX paintings:** With dithering off, isolated pixels can join a neighboring stroke when both shades are a close match. Exact color matches stay unchanged.
- **Signs and paintings:** Square brush #4 fits complete cells up to the canvas edges without overlapping neighboring cells. Rebuild older square-brush plans before painting.
- **Start and resume:** Switch to the target within 10 seconds. WipeInk checks the editor between brush test marks and refuses to resume if the saved plan or position has changed.
- **Orbit:** Dark ink crossing the waist cut is less likely to be mistaken for empty background. The painting area stays inside the original crop.
- **Orbit seams:** Narrow stripes survive more side views. Hard strokes can meet an earlier pass between grid points without repainting it.
- **Small signs:** Square brush #4 checks the exact Size slider column. Thin colored lines and transparent cutouts survive more reductions. Rebuild any saved square-brush plan before resuming.

## 0.7.1 (Orbit T-Pose & Legs Stability Fix)

- **Orbit T-Pose Edge Hands:** Fixed `OrbitFrame::from_mask` rejecting full-body T-pose silhouettes when outstretched fingertips reach the left/right edges of 16:9 Tattoo Chair viewports; allowed T-pose arm aspect ratios up to `2:1`, automatically trimmed border margin columns before painting, and kept clipped torso rejection intact.
- **Orbit Legs Side Profile (Views 9-12):** Relaxed `Band::Legs` minimum silhouette width and area thresholds (`h / 16` width, `1/40` area) and `view_changed` sensitivity (`> 18` RGB diff, `>= 22/1280` samples) so rotated side-profile legs on low passes do not stop the run prematurely.

## 0.7.0 (Community Update)

- **Community Catalog in Library:** Added the **Community** tab in **Library** with a bundled starter pack of 8 SVG designs (signs, tattoos, sleeves, Arctic Slate camo, Wolfpack clan emblem), category filters (`All`, `Tattoos`, `Sleeves`, `Signs`, `Camo`, `Logos`, `Packs`), search support, and optional one-click **Refresh from GitHub** (`community/catalog.json`).
- **One-Click Install to Custom:** Installing any community design downloads or loads its validated asset (`.svg`, raster image, or `.wipeinkpack`) directly into your local **Custom** library without touching the active project until you open it.
- **Pack Sharing & Contribution Tools:** Added **Export pack** (`.wipeinkpack`) and **Copy JSON** (`community/catalog.json` entry snippet) actions directly on **Custom** cards and large previews, plus `community/README.md` with step-by-step Pull Request instructions.
- **Strict Network & Path Safety:** Catalog refreshes and downloads connect strictly to `raw.githubusercontent.com/bobberdolle1/WipeInk/main/community/` over TLS via WinHTTP with redirects/cookies/auth disabled, path traversal checks, and file-size bounds.

## 0.6.0 (Body Customization, Universal Rust Camo & Auto T-Pose)

- **Universal All-Biome Rust Camo:** Added `Rust Disruptive` pattern (`camo_rust_disruptive`) and `All-Biome Rust` palette matched directly to Rust's 32-swatch Tattoo Chair tones (`#222226`, `#1C492A`, `#6A6E70`, `#C08A4F`), plus a handcrafted `Rust All-Biome Camo` SVG preset and `All-Biome Ghost` full-body kit.
- **Camo Studio Skin Preview:** Added **Preview on Rust skin** in Camo Studio to simulate in-game `Core/Skin` linear-RGB tattoo blending live without altering exported `512x512` artwork.
- **60 Built-in Presets & 6 Kits:** Added 5 new SVGs (`Rust All-Biome Camo`, `Biomech Sleeve`, `Samurai Armor Sleeve`, `Chest Wings`, `Back Dragon`) and 2 new mannequin kits (`All-Biome Ghost`, `Bio-Mech Raider`).
- **Live Symmetry, Solo, Flatten & Full Sleeve:** Added **Live symmetry** to synchronize opposite partner layers during slider/gizmo edits, **Full sleeve** to wrap chest/shoulder art across upper arm and forearm, **Solo** layer visibility toggle, and undoable **Flatten visible** merging.
- **Orbit Auto T-Pose (`CyclePose`):** Automatically detects the Tattoo Chair `CyclePose` top-bar button (`pose_tool` at index 7) and switches the model into T-pose at Orbit start (`Auto T-pose in Orbit`) so arms never block the ribcage.

## 0.5.0 (Speed, Square Brush & Creative Studio Update)

- **Line Tool (`Shift+LMB`) & Square Brush #4:** Signs and paintings now use Rust's Square Brush (#4) and `Shift+LMB` straight-line spans, cutting stroke counts and paint times dramatically while guarding tool selection (`hard_brush` and `square_brush`) and native canvas texel pitch.
- **Tattoo Skin Accuracy & Orbit Stability:** Added linear-RGB Core/Skin ink blending (`srgb_to_linear` / `linear_to_srgb`), 0.95 Tattoo Chair probe opacity ratio, grazing-edge silhouette erosion, optional 2x2 Ordered Bayer dithering to avoid Rust PNG `CheckSize` limits, and CyclePose T-pose guidance.
- **Camo Studio:** Added an interactive procedural camouflage generator in Library with 6 patterns (`Woodland`, `Digital EMR`, `MultiCam`, `Splinter`, `Tiger Stripe`, `Hex Tech`), 6 biome presets plus custom 4-color pickers, scale/seed controls, live preview, and 512x512 export to Paint, Editor, or Custom Designs.
- **Sleeves & Tattoo Kits:** Expanded the built-in Library to 55 presets with a dedicated **Sleeves** category and 4 multi-layer mannequin **Kits** (`Cyber Raider`, `Nordic Warrior`, `Storm Yakuza`, `Tactical Camo Kit`).
- **Mirror Symmetry:** Added **Mirror pair** in Editor layer actions and body mannequin properties to duplicate a layer onto the opposite body region with mirrored artwork and negated X offset, plus a **Center** reset button.

## 0.4.2 (Experience Update)

- **Home:** Start a tattoo, camo design, image or clan tag. Open a recent project or recover a draft. The sidebar separates editing, the library, painting, projects, settings and help.
- **Library:** Browse original designs by category, search, preview, favorite and reuse designs. Import your own art or packs and save a composition as a local preset.
- **Editor:** Move and scale layers on the canvas, align to center, compare before and after, reorder by dragging and control names, opacity, visibility and locks. Use 0.4.2 or newer for files with these layer settings. Keep a backup when upgrading.
- **Shortcuts:** Toggle fullscreen with `F11`, copy the rendered result with `Ctrl+C` and customize editor shortcuts in Settings.
- **Preferences:** Optionally reopen the last project, reset studio preferences without deleting projects or the library, and review What's New. A manual update check contacts GitHub Releases without downloading or installing anything.
- **Windows:** Paint no longer defaults to an unrelated window when no matching target is found.
- **Paint:** Start selects the brush and colors automatically. The first run measures and undoes two test marks. Signs use hard brush #3. The Tattoo Chair uses a fixed brush and matches colors against the expected result on skin. Preview ink on the capture and check for missed areas. Rebuild plans made with different calibration or spacing.
- **Orbit:** Four native camera angles cover the upper body, hips and legs. Each pass uses a fresh silhouette. Inspect seams, hands and feet before saving. Only single-view runs support checkpoint recovery, including the fixed tattoo brush.
- **Interruption:** Painting checks editor visibility and tool selection. Review long plans before starting. The monitor reports the next planned color, not a measurement.

## 0.4.1 (Stability Update)

- **Single-view recovery:** Resume checks the saved plan, progress, artwork and target before continuing. Verification uses a preview reconstructed from the saved strokes instead of a blank image. Progress is written separately so updates no longer rewrite the entire plan.
- **Upgrade note:** Checkpoints from earlier versions cannot be resumed. Save the editable project separately and start a new run. Older projects and packs can still be opened. Use 0.4.1 or later to open files saved with the new layer settings.
- **Display:** The toolbar wraps at narrower widths, and interface zoom now goes up to 200%.
- **Layers and sharing:** Choose the selected sketch, a flat composition of all layers, or the composition clipped to the mannequin view for painting and PNG export. Export the editable composition as a Tattoo Pack (`.wipeinkpack`).
- **Timelapse GIF:** Frames are reduced before storage to limit memory use, with samples spread across views and space reserved for the final frame.
- **ETA:** The revised estimate covers the current view only, not a full orbit.
- **Diagnostics:** Review local troubleshooting information in Settings before sharing a bug report.
- **Downloads and checks:** The [download guide](README.md#downloads) distinguishes stable and pre-release features. Windows checks and dependency policy now run on pushes and pull requests.

## 0.4.0-rc.2 (Pre-release)

- Updated Serde and serde_json dependencies. Includes the 0.4.0 pre-release features.

## 0.4.0 (Pre-release: Automatic Full-Body Tattooing)

- **Full Body → Orbit & Paint** zooms out, turns the model through 20 views, and paints against a fresh body mask at each angle. Check hands and feet before saving: occluded skin and areas outside the editor viewport can still be missed.
- **Placement and preview** use the detected silhouette to place torso, face, and shoulder presets. Fit, Fill, and Stretch provide separate controls for framing artwork.
- **Solid color, camo, and stencils** add a single-color mode without an image, MultiCam-style and EMR-style patterns, and new tattoo designs.
- **Brush size** is checked against the active slider track rather than the numeric label. WipeInk stops before painting if it cannot verify the requested size.
- **Local testing**: the optional Self Tattoo plugin opens the native editor for admins on an IPv4 loopback server.

## 0.3.4 (Chroma-Accurate Dark Quantization, Hard Brush Auto-Select & True 1.00 Slider Floor)

- **Chroma-Faithful Dark & Neutral Matching (`art::quantize`)**: Fixed raw OKLab perceptual matching mapping near-black shadows (e.g. `[7, 10, 17]`) to saturated navy blue (`[20, 20, 52]`) and neutral greys to teal by adding chroma-axis weighting and a neutral-chroma guard so blacks stay true black and greys stay neutral grey.
- **Auto-Select Solid Hard Brush (`⚪` Slot #3)**: Added `detect_hard_brush_tool` + **`⚪ Твёрдая кисть (#3)` / `⚪ Solid hard brush (#3)`** (enabled by default) so WipeInk switches away from Rust's blurry default Soft Airbrush (#2), making portraits and small text sharp with full 1-pass opacity.
- **True `1.00` Slider Minimum Floor**: Reduced left-edge slider padding to `1.5 px` (`detect_brush_slider_above`) so `ratio = 0.0` reaches Rust's minimum brush size cleanly instead of stopping around `3.98`.

## 0.3.3 (Reliable Rust Brush Size Slider Detection & Drag Timing)

- **Full-Width `РАЗМЕР` Slider Detection**: Fixed `detect_brush_slider` stopping early at the white `"8.00"` numeric readout overlay (`1852` instead of `1897` on 1080p), recovering the full track span and cleaner endpoint padding (`3..6 px` inset).
- **Unity-Safe Slider Drag + Confirm Tap (`set_slider_ratio`)**: Replaced outer-border drag anchors (which could hit the numeric label or border collider) with interior track anchors (`28% / 72%`), bumped `SLIDER_MIN_PRESS_DWELL` / `SLIDER_MIN_RELEASE_DWELL` to `55 ms` + `60 ms` confirm tap so brush size changes register consistently even at `30-40 FPS`.

## 0.3.2 (WYSIWYG Preview Match & Optional Stretch Fill)

- **1:1 WYSIWYG Preview Overlay**: The live overlay inside the placement rectangle now uses the exact same centered contain-aspect geometry as the painter (`fit_artwork`), so wide boxes on square artwork no longer stretch the preview falsely before painting.
- **Optional `↔ Растянуть` (`↔ Stretch`) Toggle**: Added a toggle next to `🔒 Пропорции` when users explicitly want artwork stretched to fill an entire wide wooden sign edge-to-edge (both preview and painted strokes scale together).

## 0.3.1 (Sign Editor 1080p 64-Color Detection, Aspect Resize & Standalone Text Fix)

- **Fixed 1080p Sign Editor Palette Detection (`4x16`, 64 swatches)**: Added a dedicated right-sidebar ROI + horizontal-contrast band detector (`x >= 74%`, `y = 32%..93%`) so dark brown/olive upper rows (rows 0..6) of Rust's `4x16` palette are no longer dropped, avoiding the `★` quick-favorites strip and detecting all 64 swatches, the rectangular sign canvas, and top-left `↺ ✛ ↻` viewport controls reliably at `1920x1080`.
- **Fixed Box Resize & Auto Sign Fit**: Updated corner and edge resize handles (`apply_rect_drag`) so vertical and horizontal drags resize smoothly without stalling or breaking aspect ratio, auto-unlocked aspect ratio on `SignEditor` detection, disabled stale mannequin `600x800` shrinkage on signs, and added a 1-click **`🖼 По табличке` / `Fit Sign`** snap button.
- **Fixed Text Studio Sketch Creation**: **`✨ Сделать эскизом` / `Make Text Sketch`** now cleanly replaces the workspace as a standalone full-resolution text sketch (preserving `Ctrl+Z` undo) instead of stacking onto an existing mannequin layer, with a secondary **`➕ Добавить слоем`** button for multi-layer compositions.

## 0.3.0 (Sign/Art/Neon Auto-Detection, Murals, Text Studio, Rotation, Checkpoint & Timelapse)

- **Auto-Detected Sign / Art / Neon Studio (`4x16`, 64 colors)**: Automatically distinguishes Rust's Tattoo Chair (`4x8`, 32 colors) from Sign / Painting / Neon Editors (`4x16`, 64 tightly packed swatches), isolates the rectangular sign canvas, disables body silhouette masking for signs, and adds optional Bucket pre-fill when detected.
- **Mural Studio (`2x1`, `2x2`, `3x2`, `3x3`)**: Splits large artwork into seamless edge-to-edge tiles across adjacent signs with a visual tile grid selector and `Next tile` workflow.
- **Text & Clan Tag Generator (`Aa Text`)**: Built-in RU/EN text and clan tag layer generator in `Sketch` with system font rendering (`Segoe UI`, `Arial`, `Impact`, `Consolas`, `Tahoma`), bold toggle, alignment, outline stroke, and drop shadow.
- **Character Rotation & Alignment (`-90° / 180° / +90°`)**: Smooth calibrated Win32 viewport turntable drag plus top-left control reset button triggers right from `Paint` so back and side tattoos align cleanly.
- **Checkpoint / Resume Interrupted Runs**: Saves progress automatically to `%LOCALAPPDATA%\WipeInk\wipeink_checkpoint.json` every 25 strokes or on stop so interrupted jobs can resume from the exact stroke cursor.
- **Accurate Pre-Start ETA & Timelapse GIF**: Estimates draw duration from exact `SpeedPreset` timings and stroke counts, and optionally records painting progress into an animated `.gif` in `Pictures\WipeInk\`.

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
