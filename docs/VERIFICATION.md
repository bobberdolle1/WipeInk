# Candidate verification

This is a checklist, not a record of passing checks. Record the revision, commands, platform and actual results for each candidate. See the [0.4.2 release notes](https://github.com/bobberdolle1/WipeInk/releases/tag/v0.4.2) for the published build. [Historical measurements](BENCHMARKS.md) are not current performance or compatibility evidence.

## Automated checks

[Checks](../.github/workflows/checks.yml) and [Dependency policy](../.github/workflows/dependency-policy.yml) run on pushes and pull requests. Both also support manual runs and calls from the release workflow. The Windows job uses Rust 1.98.0 MSVC; the policy job uses cargo-deny 0.22.3 on Ubuntu with the Windows target specified in [deny.toml](../deny.toml).

```powershell
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo deny --locked check advisories licenses bans sources
```

These commands do not cover ignored interactive tests or establish native startup on a user's machine.

## Focused review

Use an isolated writable `WIPEINK_DATA_DIR`, original art and synthetic scenes. Do not collect player captures or require a running game.

| Area | Check |
| --- | --- |
| Single-view recovery | Stop and restore a nonempty multicolor plan. Compare the restored preview against the original. Verify missing strokes do not appear as complete coverage. Reject old, corrupt or mismatched plan/progress pairs and changed artwork or targets. |
| Layers and files | Combine a logo with lettering. Compare each output source with the PNG and plan. Reopen a project and exported pack without the original files. Verify a selected-layer export does not silently flatten the editable composition. |
| Timelapse | Use portrait and landscape inputs. Check retained frame dimensions, coverage across views, final frame and visible write failures. Record peak memory separately if measured. |
| ETA and diagnostics | Compare estimates at different speeds and confirm the label limits them to the current view. Inspect what is copied or saved locally before sharing it. |
| Windows desktop | Record OS, GPU, monitor layout and scaling. Check that controls remain reachable at high DPI. Distinguish each tested configuration from untested Windows 10/11 and multi-monitor setups. |

## Distribution

The [Windows candidate workflow](../.github/workflows/release-win-x64.yml) is manual. It calls both checks, then builds, packages, smoke-tests and uploads candidate artifacts to Actions. It does not tag or publish a GitHub release. See [packaging prerequisites and commands](COMPATIBILITY.md#running-a-release-build).

Verify the EXE and ZIP digests, extracted binary, build receipt, notices, SBOM, native startup and clean exit for the exact candidate. A matching checksum is not a signature. A launch or synthetic test does not demonstrate game compatibility, permission or anti-cheat safety. See [policy and evidence](RESEARCH.md#policy-boundary).
