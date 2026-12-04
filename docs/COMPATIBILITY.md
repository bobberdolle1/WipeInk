# Compatibility

## Desktop studio

| Scope | Status |
| --- | --- |
| Windows x64 | Initial binary packaging target (`x86_64-pc-windows-msvc`). A target is not a claim that every Windows version, GPU, graphics driver, multi-monitor layout, or scaling configuration has been tested. |
| Windows on Arm, 32-bit Windows, Linux, macOS | No binary support or verification claimed here. A source build or an emulated run does not establish support. |
| Monitor | A separate WipeInk window; native window capabilities such as click-through and opacity depend on backend and OS. Use the main window if a control is unavailable, or when click-through prevents interacting with the Monitor. |
| Rust on PC, any branch and any server type | No integration or verified compatibility; WipeInk does not transfer strokes or import tattoos. |
| Rust on console | Not supported. |

### Running a release build

Download `WipeInk-portable-win-x64.zip` and `SHA256SUMS.txt` from the same trusted release. Run `Get-FileHash -LiteralPath .\WipeInk-portable-win-x64.zip -Algorithm SHA256` and compare the result with the ZIP entry in `SHA256SUMS.txt`. Extract the entire archive and launch `WipeInk.exe` from that directory. The package is unsigned; if Windows or your organization blocks it, do not disable protections to run it. No installer is needed. The archive is portable in the sense that it can be extracted and run; preferences, history, and recovery data may still live in your local user profile. Save and back up your projects independently of the executable.

Set `WIPEINK_DATA_DIR` to an absolute, writable directory before launching if preferences, history, and recovery drafts should stay off the system drive.

To package from source, see [CONTRIBUTING.md](../CONTRIBUTING.md) and the [distribution decision](adr/0003-windows-zip-distribution.md). Use x64 PowerShell on Windows with the MSVC build tools, Rust 1.98.0, and a clean release commit containing `Cargo.lock` and the approved `LICENSE`. From the repository root:

```powershell
.\scripts\package-win-x64.ps1 -Toolchain 1.98.0-x86_64-pc-windows-msvc
.\scripts\smoke-win-x64.ps1 -PackageDirectory dist
```

The package script writes to `dist/` by default. It records the source commit, target, toolchain, and executable digest in `BUILD-INFO.json`, alongside the license, third-party notices, and SPDX SBOM in the ZIP. `-BuildOnly` is for preparing the executable and its build receipt; `-SkipBuild` packages only an exact matching receipt and executable. The smoke script checks the hashes and launches the extracted app. Package metadata and a launch check do not replace testing the actual OS, graphics, and display configurations you intend to support.

## Artwork and file formats

- Raster import: still PNG, JPEG, BMP, and WebP files up to 32 MiB, 8,192 pixels per side, and 24,000,000 pixels total per image.
- SVG import: uncompressed UTF-8 SVG up to 1 MiB. Use plain shapes and paths with inline paint values or local gradients. Text, stylesheets, filters, images (including embedded images), reusable symbols, and external references are not supported. Convert text to paths, or export a transparent PNG if your art needs other features. Larger accepted SVGs are rasterized to at most 2,048 pixels on the longest side.
- PNG export: a flattened image for reference or art tools, not an in-game stencil.
- WipeInk projects (`.wipeink`) and Tattoo Packs (`.wipeinkpack`) embed the artwork and settings together. Use a WipeInk version that supports the saved format; keep the original file if you receive an unsupported-version error. These are not interchangeable with Rust save data or Steam stencils.
- Project and pack size limits include 160 MiB per file, 8,192 pixels per image side, 24,000,000 pixels per image, and 33,554,432 pixels across the document's images. Resize source art or split the composition if it exceeds the limits.

## PC Rust: what we can and cannot say

[Skin Deep](https://rust.facepunch.com/news/skin-deep#Tattoos) documents manual freehand painting and the game's own stencils. It also says saved tattoos cannot simply be erased, radiation fades them, and wipes remove them. If you choose to use any design as a visual reference, follow the game's and server's rules, check it on an unsaved session with the game's own controls, and save only when you are satisfied. WipeInk's body silhouette, regions, colors, and timings are not calibrated for Rust.

No archive launch or studio test verifies an in-game result, guarantees a game's behavior, or demonstrates anti-cheat compatibility or approval. See [evidence and policy](RESEARCH.md) for the distinction between an official announcement, a third-party publisher's claims, and authorization.
