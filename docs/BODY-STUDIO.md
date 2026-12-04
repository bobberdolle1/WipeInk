# Body Studio

Body Studio previews artwork on original, fixed-pose **Front**, **Rear**, **Left**, and **Right** views of a stylized figure. These are separate placement views, not a game character, 3D unwrap, or a model of real skin.

## Place and adjust a design

1. Import an image in [Tattoo Designer](USAGE.md#start-a-design), or use an original preset. For a first placement, try artwork with a transparent background and clearly separated shapes.
2. Choose a direction in **Body Studio**. Arm the region picker and pick a visible region, then add a layer for that placement. Use the layer list to select the layer you want to change.
3. Set a placement mode. **Fit** contains the artwork in the region with an inset; use it for an emblem or other art you do not want cropped. **Fill** scales art to cover the region, which can crop the source. **Tile** repeats the image over the region. For color-only coverage, **Solid** fills the visible mask with one color and **Gradient** blends between two colors. Rotate or mirror the placement to change the gradient's direction.
4. Adjust size, rotation, horizontal mirroring, and offset while watching the preview. Offsets are relative to the selected region, so the same displacement feels different on a small hand and a broad chest. Settings apply to the selected placement, not to a corresponding region on another view.
5. Save the project. If you want coverage on another region or side, place it there separately and compare the views. Keep important details away from visible edges and occlusions.

## Which regions are visible?

| View | Regions |
| --- | --- |
| Front | Head, neck, chest, abdomen, hips, and both sets of limbs |
| Rear | Head, neck, upper back, lower back, hips, and both sets of limbs |
| Left | Head, neck, left flank, hips, and near-side limbs |
| Right | Head, neck, right flank, hips, and near-side limbs |

Limb regions are shoulder, upper arm, forearm, hand, thigh, calf, and foot. The preview clips ink to a region's visible mask. A pose or overlapping part can hide some of that area: rotating, moving, filling, or tiling a design will not reveal a hidden surface or transfer ink across an edge. Adjacent regions and different views may not align at a seam. The preview is useful for composition, not for estimating real anatomical fit, reconstructing a game mesh, or predicting a game tattoo's appearance.
