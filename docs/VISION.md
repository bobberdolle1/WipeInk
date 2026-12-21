# Window capture and vision

The Windows **Paint** tab can capture a selected window, analyze its pixels and send mouse input. This is separate from editing local artwork in **Editor** (**Sketch** in 0.4.1). It is not a supported game import API. See [automation risks](RESEARCH.md#policy-boundary) before using any external input feature.

## What the preview means

The detector looks for visual patterns such as a 4-column palette with 8 or 16 rows, a brush-size slider, a body silhouette or a rectangular canvas. It samples colors and estimates geometry. It cannot establish that the target application will accept a stroke or that the selected window still shows the same content.

Check the selected window, preview bounds, palette and mask. Small swatches, reflections, low contrast, cropped controls, overlays, scaling or layout changes can give ambiguous or incorrect results. A silhouette covers only visible areas. It is not a 3D surface or a promise of coverage in other views.

In 0.4.1, a restored single-view plan reconstructs its reference preview from saved strokes. Verification compares against that reference; it does not recover the target's previous pixels. A similarity score is not proof that every stroke landed correctly.

Start can measure brush diameter and opacity with two test marks. If the marks or their removal cannot be confirmed, painting is cancelled. Inspect the canvas and capture it again. A fixed brush can be wider than the spacing between strokes. The preview estimates each layer on the captured surface; it cannot measure how the target editor blends overlapping strokes.

With a fixed Tattoo Chair brush measured for the current window size and DPI, WipeInk can shorten or split strokes where adjacent passes already cover the same area with the same ink. With a 5 px brush on a 2 px grid, passes inside solid bands can be spaced 5 px apart without moving the outline. The stroke count can change. Check narrow lines, corners and crossings in the preview: they may still darken unevenly. In Orbit, measured brush footprints are aligned to the visible mask and the cuts between views. This does not register different camera angles to a common body surface.

Orbit first visits each view without painting. It keeps color samples from the visible model in memory and compares each view with its own starting point on the painting circuit. A visible change can indicate that another angle already covered the area. A tattoo that was there at the start is not protected by this comparison. Keep the lighting and pose unchanged; faint ink can go undetected and moving shadows can leave gaps.

For detected editors, verification compares cell areas with both the original capture and the predicted result. Pink marks likely gaps; amber marks color or view differences for manual review. Only the pink cells are offered for a separate touch-up, using the original ink. A shifted camera, lighting change or low-contrast surface can still fool this comparison. Inspect the result before adding another coat.

## Evidence and reporting

Use [original synthetic fixtures](adr/0002-synthetic-vision-evidence.md) with known geometry and colors. Describe the expected and observed regions, dimensions, scaling and version. Do not submit game screenshots, recordings, player data or derivatives. Results on synthetic inputs do not establish accuracy on any game build or desktop layout.
