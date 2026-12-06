# Candidate verification

## Scope

| Area | Evidence | Limits |
| --- | --- | --- |
| Artwork | Local static/raster import, color and alpha controls, visual Designer preview; bounds, malformed images, restricted SVG, mask ordering, and OKLab checks | Large continuous editing workloads were not stress-profiled. SVG intentionally supports a limited subset. |
| Body Studio | Original four-view chart, layered placement and masks; visual Windows screenshot and transform/occlusion tests | A fixed-pose mannequin, not a game mesh or a seamless body texture. |
| Vision | Windows screenshot workflow exercised with an original synthetic grid; tests cover ambiguity, manual calibration, changes, and distractors | No live capture, semantic pose model, or game-image evaluation. |
| Planner | Native complete rehearsal, monitored in a separate window; simulator checks replay, brush footprint, latency, cancel/resume, and undo/redo | No game automation or measured Rust brush parameters. |
| Windows pointer painting | Interactive Win32 integration test verifies alignment, palette and radius selection, actual mouse handlers, pause/resume, and pixel-for-pixel equality with the planned output. | Tested on WipeInk's owned practice editor, not in Rust. |
| Project and packs | Native Save As, project reopen, Tattoo Pack export and reopen; embedded PNGs, atomic overwrite, and corruption tests | A single composition per pack and one latest recovery draft; format v1 only. |
| Distribution | Windows x64, static CRT, PE imports checked, ZIP SHA-256 and exact source receipt, fresh extraction and isolated profile smoke on Windows 11 | Unsigned. No second OS, clean VM, multiple displays, or physical 1440p/4K desktop setup was verified. |

## Local checks

```powershell
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked -p wipeink-core --lib
cargo test --locked -p wipeink-app --bin WipeInk practice
cargo test --locked -p wipeink-app --bin WipeInk native_mouse_execution -- --ignored
cargo deny --locked check advisories licenses bans sources
./scripts/package-win-x64.ps1 -BuildOnly
./scripts/package-win-x64.ps1 -SkipBuild
./scripts/smoke-win-x64.ps1 -PackageDirectory dist
```

Thirty-five core cases cover artwork, body charts, stroke planning and replay, project/pack validation, and synthetic vision. The Windows dependency policy passes with duplicate transitive-version warnings. The application-specific UI smoke drives WipeInk's own native controls; it never runs the game or uses game captures. See [measurements](BENCHMARKS.md) for the benchmark commands, hardware, sample sizes, and results.

## Review gates

Verify Windows 10 and Windows 11 compatibility across single and multi-monitor high-DPI setups before tagging stable releases.
