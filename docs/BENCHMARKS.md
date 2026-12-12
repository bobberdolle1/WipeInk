# Historical candidate measurements

These observations predate the current 0.4.1 work. The original revision was not recorded here. They are not current performance figures, release verification or a measurement of GIF memory use.

Host: Windows 11 Pro x64, Ryzen 5 7500F (6 cores / 12 threads), 31.6 GiB reported physical memory, GeForce RTX 3080, one 1920 × 1080 display at 96 DPI. Native release executable built with Rust 1.98.0. These measurements do not represent other Windows versions, cold boot runs, or Rust (the game).

Two local launches observed a responsive window in **274–318 ms** and **79.9–82.7 MiB** working set on the first Home view. These are process observations and point-in-time working sets, not median cold-disk or peak memory results. Idle CPU, GPU overhead, and sustained worst-case responsiveness were not profiled.

## Independent simulator and planner

```powershell
$env:RUSTFLAGS = '-C target-feature=+crt-static'
cargo run --locked --release --target x86_64-pc-windows-msvc -p wipeink-core --example bench_planner -- 1
```

Balanced quality, eight procedural inputs, one Release run per input, same host. The baseline uses one write per visible pixel and zero error; it is not an external input driver. Planning and local raster replay are timed separately without UI cadence or injected latency. Fewer strokes do not imply faster CPU replay or faster in-game painting.

| Fixture | Canvas | Balanced strokes | Per-pixel baseline | Plan ms | Replay ms | Balanced pixel error |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Black logo | 111 × 95 | 482 | 3,130 | 0.263 | 0.064 | 0.990% |
| Detailed line art | 137 × 123 | 276 | 626 | 0.188 | 0.058 | 0.958% |
| Procedural portrait | 109 × 145 | 672 | 8,065 | 0.275 | 0.095 | 0.992% |
| Multicolor illustration | 139 × 125 | 714 | 6,227 | 0.275 | 0.090 | 0.996% |
| Full sleeve | 77 × 211 | 2,231 | 7,020 | 0.333 | 0.108 | 0.997% |
| Full back | 227 × 187 | 1,620 | 18,961 | 0.538 | 0.211 | 0.997% |
| Full-body solid fill | 213 × 285 | 578 | 19,053 | 0.764 | 0.307 | 0.997% |
| Complex multiregion | 221 × 267 | 5,154 | 16,934 | 1.106 | 0.321 | 0.998% |

## Offline screenshot detector

```powershell
cargo run --locked --release --target x86_64-pc-windows-msvc -p wipeink-core --example bench_vision
```

One original, procedurally drawn panel with 32 known flat RGB cells in a four-column by eight-row grid and unrelated gray controls. Rectangles were scaled geometrically for each input; the detector operated on an in-memory RGBA image. This times `vision::detect_grid` in release mode, excluding file I/O and decoding.

| Synthetic input | Correct row-major RGB cells | Heuristic score | Detection time |
| --- | ---: | ---: | ---: |
| 1920 × 1080 | 32/32 | 100% | 3.75 ms |
| 2560 × 1440 | 32/32 | 100% | 3.67 ms |
| 3840 × 2160 | 32/32 | 100% | 4.13 ms |

This is one layout at three sizes, not an accuracy estimate on arbitrary screenshots. None of the frames used game content. Automated tests also exercise competing grids, manual center calibration, missing samples, scaling, geometry changes, and color highlighting. No neural model or game-derived segmentation, detection, or validation was run.
