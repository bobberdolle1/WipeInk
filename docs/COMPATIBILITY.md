# Compatibility

## Desktop studio

| Scope | Status |
| --- | --- |
| Windows x64 | The 0.4.2 release uses `x86_64-pc-windows-gnu`. The packaging scripts below target `x86_64-pc-windows-msvc`. Neither target implies testing on every Windows version, GPU, graphics driver, multi-monitor layout or scaling configuration. |
| Windows on Arm, 32-bit Windows, Linux, macOS | No binary support or verification claimed here. A source build or an emulated run does not establish support. |
| Monitor | A separate WipeInk window; native window capabilities such as click-through and opacity depend on backend and OS. Use the main window if a control is unavailable, or when click-through prevents interacting with the Monitor. |
| Windows Paint mode | Captures a selected window and sends mouse actions via Windows. Incorrect detection, a focus change or moved window can misdirect input. Stop with `Ctrl+Shift+F10` or `Esc`. |
| Rust on PC | Tattoo and sign editor detection targets specific visual layouts. This is external automation, not an official tattoo import API or verified compatibility with any patch or server. See [policy risks](RESEARCH.md#policy-boundary). |
| Rust on console | Not supported. |

### Running a release build

Choose a [release channel and verify the checksum](../README.md#downloads) before extracting the entire ZIP. The portable package needs no installer, but it can write to your user profile. If Windows or your organization blocks the file, do not disable protections. Save and back up projects separately from the executable.

By default, preferences, history, recovery drafts, library presets and checkpoints live under `%LOCALAPPDATA%\WipeInk`. To use another location, set `WIPEINK_DATA_DIR` to an absolute writable directory before launch. Exported files and recordings can live outside that directory.

To package from source, see [CONTRIBUTING.md](../CONTRIBUTING.md) and the [distribution decision](adr/0003-windows-zip-distribution.md). Use x64 PowerShell on Windows with the MSVC build tools, Rust 1.98.0 including `rust-docs`, and a clean commit containing `Cargo.lock` and `LICENSE`. From the repository root:

```powershell
.\scripts\package-win-x64.ps1 -Toolchain 1.98.0-x86_64-pc-windows-msvc
.\scripts\smoke-win-x64.ps1 -PackageDirectory dist
```

The package script writes to `dist/` by default. It records the source commit, target, toolchain, and executable digest in `BUILD-INFO.json`, alongside the license, third-party notices, and SPDX SBOM in the ZIP. `-BuildOnly` is for preparing the executable and its build receipt; `-SkipBuild` packages only an exact matching receipt and executable. The smoke script checks the hashes and launches the extracted app. Package metadata and a launch check do not replace testing the actual OS, graphics, and display configurations you intend to support.

## Artwork and file formats

- Raster import: still PNG, JPEG, BMP, and WebP files up to 32 MiB, 8,192 pixels per side, and 24,000,000 pixels total per image.
- SVG import: uncompressed UTF-8 SVG up to 1 MiB. Use plain shapes and paths with inline paint values or local gradients. Text, stylesheets, filters, images (including embedded images), reusable symbols, and external references are not supported. Convert text to paths, or export a transparent PNG if your art needs other features. Larger accepted SVGs are rasterized to at most 2,048 pixels on the longest side.
- PNG export and (in 0.4.2) clipboard copy: a flat image for reference or art tools, not an in-game stencil. The output source selects one layer, the flat composition or the mannequin layout. A pack includes the editable composition, not just this PNG.
- **Layer properties (0.4.2):** Older projects open with visible, unlocked layers at full opacity. Use 0.4.2 or later for files saved with names, visibility, locks and opacity. Keep originals if you also work in older versions.
- WipeInk projects (`.wipeink`) and Tattoo Packs (`.wipeinkpack`) embed the artwork and settings together. Use a WipeInk version that supports the saved format; keep the original file if you receive an unsupported-version error. These are not interchangeable with Rust save data or Steam stencils.
- Project and pack size limits include 160 MiB per file, 8,192 pixels per image side, 24,000,000 pixels per image, and 33,554,432 pixels across the document's images. Resize source art or split the composition if it exceeds the limits.
- **Checkpoint upgrade (0.4.1):** Older checkpoints lack the required identity checks and cannot resume. Keep a project or pack, not a checkpoint, for future editing. A new single-view checkpoint needs its matching progress file. Neither file restores the target window's contents.

## PC Rust: what we can and cannot say

[Skin Deep](https://rust.facepunch.com/news/skin-deep#Tattoos) describes manual freehand painting and the game's own stencils. It says saved tattoos cannot simply be erased, radiation fades them, and wipes remove them. WipeInk's estimates of the silhouette, controls and palette can be wrong. [Facepunch ToS §3.1(v)](https://facepunch.com/legal/tos) prohibits automation software that interacts with or affects Facepunch Services. Using Paint with Rust may lead to suspension or a ban. Do not automate Rust without authorization.

No archive launch or studio test verifies an in-game result, guarantees a game's behavior, or demonstrates anti-cheat compatibility or approval. See [evidence and policy](RESEARCH.md) for the distinction between an official announcement, a third-party publisher's claims, and authorization.
