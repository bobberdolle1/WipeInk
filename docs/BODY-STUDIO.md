# Body Studio

Body Studio previews artwork on original, fixed-pose **Front**, **Rear**, **Left**, and **Right** views of a stylized figure. These are separate placement views, not a game character, 3D unwrap, or a model of real skin.

## Place and adjust a design

1. Import artwork in [Editor](USAGE.md#english) (**Sketch** in 0.4.1) or use a built-in preset. Select an unlocked layer to edit.
2. Choose the mannequin composition as the output source. Choose a view and click a visible body region or select it from the list.
3. Adjust scale, rotation and X/Y offsets. Compare views and check details near edges and occlusions.
4. Save the editable project. Use PNG export for the current output only. To combine layers without clipping them to the figure, choose the flat composition instead.

## Which regions are visible?

| View | Regions |
| --- | --- |
| Front | Head, neck, chest, abdomen, hips, and both sets of limbs |
| Rear | Head, neck, upper back, lower back, hips, and both sets of limbs |
| Left | Head, neck, left flank, hips, and near-side limbs |
| Right | Head, neck, right flank, hips, and near-side limbs |

Limb regions are shoulder, upper arm, forearm, hand, thigh, calf, and foot. The preview clips ink to a region's visible mask. A pose or overlapping part can hide some of that area: rotating, moving, filling, or tiling a design will not reveal a hidden surface or transfer ink across an edge. Adjacent regions and different views may not align at a seam. The preview is useful for composition, not for estimating real anatomical fit, reconstructing a game mesh, or predicting a game tattoo's appearance.
