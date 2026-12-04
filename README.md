<p align="center"><img src="assets/banner.svg" alt="WipeInk — Your body. Your canvas."></p>

# WipeInk

**Private release candidate.** Source, binaries, and original artwork are for authorized review only. See [LICENSE](LICENSE).

A native Windows tattoo design studio for planning artwork intended for Rust. Import an image, refine it with a local palette, position it on a multi-view mannequin, and rehearse the strokes in an independent simulator. No game connection, account, telemetry, or cloud processing.

![WipeInk Body Studio running on Windows with original Last Light artwork](docs/media/body-studio.png)

[Tattoo Designer](docs/media/designer.png) · [Paint Planner](docs/media/paint-planner.png) · [Smart Vision](docs/media/smart-vision.png) · [Native monitor](docs/media/session-monitor.png)

## Quick start

1. Open `WipeInk.exe`, or build and run `cargo run --locked -p wipeink-app --bin WipeInk`.
2. Import an image or open **Preset Library** to try original sample artwork.
3. Edit in **Tattoo Designer**, then place and layer it in **Body Studio**.
4. Open **Paint Planner** to see palette loss, compare the simulated result, start an independent rehearsal, or step through the manual guide.
5. Save an editable `.wipeink` project; export a transparent PNG or share a `.wipeinkpack` from the library.

Portable builds are unsigned; Windows SmartScreen may show a warning. Verify downloaded artifacts against `SHA256SUMS.txt` before opening them. See [Compatibility](docs/COMPATIBILITY.md) for what has actually been exercised.

## Features and boundaries

| Workspace | What it does |
| --- | --- |
| Designer | PNG, JPEG, WebP, BMP, and restricted static SVG; clipboard, drag/drop, crop, transform, alpha mask, filters, styles, undo/redo |
| Body Studio | Original front, rear, left, and right projected charts with region masks, ordered layers, and composition templates |
| Smart Vision | Local screenshot analysis, editable grid calibration, palette sampling, annotations, and change inspection; no game-specific ML |
| Paint Planner | Perceptual palette matching, brush-aware stroke plans, manual guide, and sandboxed simulator with native session monitor |
| Projects | Embedded sources, versioned settings and palettes, portable packs, local recovery, recent projects, and session history |

**A preview is not a game import.** WipeInk does not read or modify the game, generate keyboard or mouse input, bypass moderation, or save game tattoos. Standalone brush shapes and mannequin geometry are not measured Rust behavior. No Facepunch or Easy Anti-Cheat authorization has been granted. WipeInk is an independent project with no affiliation with either.

## Documentation

- [Usage and keyboard shortcuts](docs/USAGE.md) · [Body Studio](docs/BODY-STUDIO.md) · [Smart Vision](docs/VISION.md)
- [Research and authorization boundary](docs/RESEARCH.md) · [Compatibility](docs/COMPATIBILITY.md) · [Roadmap](docs/ROADMAP.md)
- [Verification matrix](docs/VERIFICATION.md) · [Measured performance and synthetic vision accuracy](docs/BENCHMARKS.md)
- [Architecture decisions](docs/adr) · [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md)

The `wipeink-core` crate owns image processing, body charts, stroke planning, simulation, vision, and project formats. `wipeink-app` owns the native desktop UI, independent monitor window, rendering worker, and local UI state. Canvas and music tooling are not included.

## Build and verification

Use Rust 1.98 and Windows x64 MSVC tools. The desktop uses native `eframe`/Glow; rendering-independent operations run on the CPU. `scripts/package-win-x64.ps1` builds a static-CRT candidate from a clean source commit and records the artifact hash. See the [distribution ADR](docs/adr/0003-windows-zip-distribution.md).

```powershell
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked -p wipeink-core --lib
```
