# Contributing to WipeInk

WipeInk is a standalone, local tattoo design studio. Improvements to artwork import, body placement, previews, accessibility, local files, and release reliability are welcome. Read the [code of conduct](CODE_OF_CONDUCT.md) and [project decisions](docs/adr/0001-standalone-studio.md) first.

## Work on the studio

- Use the repository toolchain pin and the native build prerequisites for your platform. On Windows x64, install the Visual Studio Build Tools C++ workload with a Windows SDK for the MSVC linker.
- Keep patches focused. Put GUI-independent processing in `crates/core` and desktop UI in `crates/app`. Reuse existing file and rendering conventions; call out changes to saved project compatibility or operating-system support.
- Reproduce issues without a game running. Use original or redistributable artwork and synthetic scenes, and document fixture provenance. Do not submit game screenshots, recordings, extracted assets, screenshot-derived palettes or labels, or assets with unclear redistribution rights.
- Do not add code for global input, game window discovery, in-game automation, game memory or file access, client hooks, anti-cheat interaction, or export of game input scripts. Read [the research notes](docs/RESEARCH.md) for why these are out of scope.

## Test and open a pull request

Start with the tests for the changed component. From the repository root, `cargo fmt --all -- --check` checks formatting; `cargo test -p wipeink-core -- <test-filter>` runs matching core tests. For UI changes, include concise steps to reproduce in the native studio and describe exactly what you tried. Prefer regression tests that exercise observable behavior. Keep claims about platforms, performance, and synthetic vision limited to measured results; distinguish proposed checks from checks you ran.

For user-visible workflow, format, or policy changes, update the relevant [user guide](docs/USAGE.md) or architecture decision. Do not disclose vulnerabilities in public issues or pull requests; follow [SECURITY.md](SECURITY.md).
