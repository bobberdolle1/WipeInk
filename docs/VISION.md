# Window capture and vision

The Windows **Paint** tab can capture a selected window, analyze its pixels and send mouse input. This is separate from editing local artwork in **Editor** (**Sketch** in 0.4.1). It is not a supported game import API. See [automation risks](RESEARCH.md#policy-boundary) before using any external input feature.

## What the preview means

The detector looks for visual patterns such as a 4-column palette with 8 or 16 rows, a brush-size slider, a body silhouette or a rectangular canvas. It samples colors and estimates geometry. It cannot establish that the target application will accept a stroke or that the selected window still shows the same content.

Check the selected window, preview bounds, palette and mask. Small swatches, reflections, low contrast, cropped controls, overlays, scaling or layout changes can give ambiguous or incorrect results. A silhouette covers only visible areas. It is not a 3D surface or a promise of coverage in other views.

In 0.4.1, a restored single-view plan reconstructs its reference preview from saved strokes. Verification compares against that reference; it does not recover the target's previous pixels. A similarity score is not proof that every stroke landed correctly.

In 0.4.2, Start can measure brush diameter and opacity automatically. WipeInk places two test marks and undoes them. If measurement fails, it can use the editor defaults. The Tattoo Chair uses a fixed brush size. The preview estimates ink on the captured surface, but lighting and repeated layers can change the result. Verification checks cell areas rather than just centers. A mismatch can indicate either a gap or a color difference. Review the marked cells before starting a separate touch-up.

## Evidence and reporting

Use [original synthetic fixtures](adr/0002-synthetic-vision-evidence.md) with known geometry and colors. Describe the expected and observed regions, dimensions, scaling and version. Do not submit game screenshots, recordings, player data or derivatives. Results on synthetic inputs do not establish accuracy on any game build or desktop layout.
