# Research and evidence

## Rust tattoos: what Facepunch says

Facepunch introduced tattoos for PC Rust in [Skin Deep, 3 December 2026](https://rust.facepunch.com/news/skin-deep#Tattoos). One player sits in a tattoo chair and another applies freehand paint or an available stencil; Premium includes additional stencil packs. Erasing and undo/redo are available within the session, but saved strokes cannot simply be erased. Radiation fades ink; a restoration brush can revive fading ink. A wipe removes tattoos. Facepunch also describes tattoo censoring and ongoing work on moderation. Check the [official changelists](https://rust.facepunch.com/changes) for later changes.

The images in Skin Deep are illustrative references, not a PC game screenshot dataset, measurement standard, color chart, or repeatable compatibility fixture. We did not use them to calibrate WipeInk or to train, develop, or evaluate vision. The sources reviewed do not establish an exact game palette, paintable geometry, transferable brush coordinates, or a supported tattoo import workflow. WipeInk ships none of those as game data.

## Policy boundary

The [Facepunch Terms of Service, updated 2 December 2026](https://facepunch.com/legal/tos), apply to Rust on PC (§1.2). Two rules matter here:

- **§3.1(v)** covers creating, using, making available, and distributing automation and other software that interacts with or affects Facepunch Services. Ordinary OS input is still external interaction. The absence of hooks, memory access, or anti-cheat bypass does not establish permission. A private or community server is not an exception stated in this rule.
- **§3.1(xi)** requires prior written permission to use Facepunch Property or its audiovisual output, recordings, or derived data to train, develop, or evaluate an AI or machine-learning model, tool, or technology, or to create or distribute a dataset for those purposes. Labeling material as a benchmark, accepting it from players, or using it only for evaluation does not remove that requirement. This project also excludes game imagery from its deterministic vision development, calibration, fixtures, and evaluation.

The [Facepunch Modding Guidelines](https://facepunch.com/legal/modding) cover standalone as well as integrated tools (§1), require unofficial presentation (§5(a)), refer back to the ToS for prohibited conduct (§5(d)), exclude distribution of underlying game property (§5(f)), and leave permission at Facepunch's discretion (§5(h)). Their conflict rule says the ToS and Privacy Policy prevail (§5(i)). The guidelines are not blanket permission for a game-input feature. The [Fan Content and Broadcast Guidelines](https://facepunch.com/legal/ugc) are separate, not authorization for automation or datasets.

## Rustangelo is not a permission precedent

On [Steam, Rustangelo](https://store.steampowered.com/app/527440/Rustangelo/) is listed as developed and published by JaviteSoft. Its publisher calls it an automatic sign painter, claims that it works on any Rust server and was approved by the game developers, and says it is not affiliated with Facepunch. The Steam listing is primary evidence of **the publisher's claims**, not of the scope, terms, or current status of any written permission.

Facepunch's [Community Update 99, 16 August 2016](https://rust.facepunch.com/news/community-update-99#RustTools), mentions Rustangelo as a community tool and expressly raises the possibility that an anti-hack change could block it. The post does not grant WipeInk permission, establish current written approval for Rustangelo, or show tattoo compatibility. It describes sign painting over a decade before Skin Deep. Neither source supports a claim of endorsement, transferability, or anti-cheat safety for WipeInk.

The Steam documentation lists file/URL import, crop and rotate, dithered palette matching, color batching, and support for multiple sign and frame sizes. It also documents a Windows and windowed/borderless requirement, a one-hour free painting limit, and possible discrepancies between older screenshots and the current editor. These are useful comparisons for import and preview; they do not justify adding a game input backend.

Initial discovery across Steam, GitHub, and Reddit did not identify a verified dedicated Rust tattoo design studio. The [Facepunch Steam Workshop skin guide](https://github.com/Facepunch/RustWorkshop/wiki/Creating-a-skin) is for item skins, not tattoos. Search indexing and recent releases make this a provisional finding, not a priority or exclusivity claim.

## Local prototype: observations, not validation

A separate Windows prototype reviewed for background used a manually marked rectangular region of interest and a manually located 4-column × 8-row palette grid. Its source comment claimed the palette RGBs were sampled at swatch centers from a screenshot; provenance, color fidelity, and applicability across builds are unverified. It fit artwork into a grid, quantized cells, and consolidated adjacent same-color cells into horizontal row runs grouped by color. It then sent global pointer input. Its own notes explicitly disclaimed confirmed Rust compatibility and Facepunch permission. No game test was inferred from source inspection. No prototype code, palette values, screenshots, or interaction sequence is reproduced here. Geometric fit and run grouping are offline planning concepts, not evidence that the game supports any such plan.

## Evidence available to WipeInk

Use original or appropriately licensed artwork for examples and synthetic body/editor scenes for testing. A synthetic benchmark measures behavior on its stated inputs, not accuracy on PC Rust, real anatomy, or future layouts. No PC game screenshot dataset was used or supplied. Do not recruit players to fill that gap. See [vision](VISION.md), [compatibility](COMPATIBILITY.md), and the [draft permission request](release/FACEPUNCH-PERMISSION-REQUEST.md).

## Name review

An initial indexed web query, `site:github.com "WipeInk"`, did not surface an exact repository-name hit in the results reviewed. That is a limited name discovery step, not an exhaustive GitHub search, evidence of availability, or trademark clearance. Before broad publication or registration, review exact and confusingly similar names, unregistered use, relevant goods and services, and territories; sources for a fuller search include the [USPTO](https://tmsearch.uspto.gov/), [UK Intellectual Property Office](https://trademarks.ipo.gov.uk/ipo-tmtext), and [WIPO Global Brand Database](https://www.wipo.int/en/web/global-brand-database). Do not use Facepunch or Rust logos, in-game artwork, or language implying affiliation.

## Technology and dependency licenses

The Windows candidate uses [eframe 0.38](https://crates.io/crates/eframe/0.38.0) with Glow for native monitor transparency and to avoid a separate DXC runtime, [image 0.25.10](https://crates.io/crates/image/0.25.10), and [resvg 0.50](https://crates.io/crates/resvg/0.50.0) with external-image, system-font, and compressed-SVG features disabled. These projects publish MIT / Apache-2.0 choices; actual Windows transitive terms are checked from the lockfile and included in each portable package. The WipeInk code and original assets themselves are private and not licensed under MIT.
