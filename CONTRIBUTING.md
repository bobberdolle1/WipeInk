# Contributing to WipeInk

WipeInk combines a local artwork editor with Windows window capture and pointer automation. Improvements to editing, previews, accessibility, local files and reliability are welcome. Read the [code of conduct](CODE_OF_CONDUCT.md) and [policy notes](docs/RESEARCH.md#policy-boundary) first. The [MIT license](LICENSE) covers WipeInk, not permission to automate a third-party service.

## Work on the studio

- To match Windows CI, install Rust 1.98.0 (`x86_64-pc-windows-msvc`), rustfmt, Clippy, and the Visual Studio Build Tools C++ workload with a Windows SDK. See [building from source](README.md#build-from-source).
- Keep patches focused. Put GUI-independent processing in `crates/core` and desktop UI in `crates/app`. Reuse existing file and rendering conventions; call out changes to saved project compatibility or operating-system support.
- Reproduce issues without a game running. Use original or redistributable artwork and synthetic scenes, and document fixture provenance. Do not submit game screenshots, recordings, extracted assets, screenshot-derived palettes or labels, or assets with unclear redistribution rights.
- Keep changes to capture and input focused on correctness, interruption and recovery. Do not expand automation or add game memory or file access, hooks, anti-cheat interaction, bypasses or script export. Do not request live game tests or claim authorization or anti-cheat safety.

## Test and open a pull request

Start with tests for the changed component, for example `cargo test --locked -p wipeink-core -- <test-filter>`. For UI changes, include concise reproduction steps and describe exactly what you tried. Prefer regression tests that exercise observable behavior. Keep claims about platforms, performance and vision limited to measured results. [Checks and dependency policy](docs/VERIFICATION.md) run on pushes and pull requests; packaging is separate and manual.

For user-visible workflow, format, or policy changes, update the relevant [user guide](docs/USAGE.md) or architecture decision. Do not disclose vulnerabilities in public issues or pull requests; follow [SECURITY.md](SECURITY.md).
