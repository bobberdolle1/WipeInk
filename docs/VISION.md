# Smart Vision

Smart Vision analyzes one or two local, static reference images. Its palette finder looks for regular rows, columns, or complete rectangular grids of nearly solid swatches. It does not capture your desktop, watch a game, look up an application's controls, or use an online inference service. The finder gives a heuristic confidence score; that score is not a calibrated probability or a compatibility check.

## Inspect a reference

1. Open **Smart Vision** and import an original synthetic scene or other non-game reference you have the right to use. A simple mock editor with flat swatches is ideal. Check the image dimensions before interpreting pixel coordinates.
2. Inspect the proposed grid. If it is wrong, manually pick the centers of the first and last swatches and set the row and column counts. Do not select the outer edges of the whole palette. Drag a rectangle to mark the viewport; click to place guide endpoints or landmarks when needed. These are annotations in the loaded image, not coordinates for external input.
3. Select a swatch to highlight similar colors and inspect the match. Apply the palette explicitly only after reviewing the sampled colors. Use corrected placement or manual colors if the auto result is incomplete or misleading.

## Compare two frames

Open and correct the reference, then open a comparison frame. Inspect differences in dimensions, annotations, viewport or grid geometry, and pixel or swatch colors. Comparisons are most useful on frames from the same authorized synthetic scene: changes in image scale, framing, viewport, or rendering can account for a large difference. The comparison is not automatic image registration; it does not align changed layouts or establish what caused a change.

## Limits and reporting

A complete and evenly spaced color grid is easier to detect than a sparse or irregular layout. Tiny cells, textured or shaded colors, lookalike controls, crop boundaries, and missing swatches can lead to ambiguous or incorrect suggestions. Use manual marks where needed, and do not assume marked endpoints will remain valid on a different image.

Tests use synthetic fixtures with known answers. They do not measure PC Rust accuracy or generalize to game screenshots. Do not submit game screenshots, recordings, or derivatives for bugs, calibration, samples, benchmarks, or evaluation. Share an original synthetic reproducer and describe the grid or region you expected to see. See [research and the data boundary](RESEARCH.md#policy-boundary).
