# Using WipeInk

WipeInk designs tattoo artwork and tests automatic mouse painting inside its own Windows practice editor. It cannot apply tattoos to Rust.

## Start a design

1. Open **Tattoo Designer**. Choose **Import** for a local PNG, JPEG, BMP, WebP, or SVG, drag an art file into the app, or use **Clipboard image** for pixels already copied. Use artwork you have permission to use. A transparent PNG makes a good first test. You can also start with original artwork from **Preset Library**.
2. Compare the source and processed previews. Set how the image maps to ink and how much detail to keep. Preserve transparency if you want unpainted areas; reduce tiny or isolated details if the result is hard to follow. A chosen palette describes the studio's preview, not any game's colors.
3. Go to **Body Studio** for placement. Select a view and body region, add the design as a layer, and adjust it while inspecting the visible region mask. Use separate layers for separate placements. See [Body Studio](BODY-STUDIO.md) for what wraps, clips, and stays local to a region.
4. Open **Paint Planner** to see a palette target. Choose **Rehearse in software** for a fast local rendering, or follow the Windows pointer-painting steps below.

## Paint in the Windows practice editor

1. In **Paint Planner**, choose **Flat artwork** or **Current body view**, then **Open native practice editor**. This creates a separate WipeInk window; it does not select an existing desktop or game window.
2. Select **Verify editor alignment** to use the practice editor's known control geometry. To review it manually, use **Manual calibration**, then click the requested canvas corner or swatch center in the practice editor. Capture all four points and verify them, or select **Use editor defaults** to discard manual points.
3. Use **Start pointer painting**, then watch the strokes in the native window or expand **Live practice canvas** in Paint Planner. Starting clears the practice canvas. WipeInk sends mouse messages only to this owned window, even if it is behind the studio; it does not move the system cursor. This brush treats pixels below 50% alpha as unpainted.
4. Select **Pause painting**, **Resume painting**, or **Emergency stop**. `Esc` in either studio or editor stops a run; a stopped run cannot resume. After interruptions, restore and verify the editor before resuming. Changes to the design or palette require a new plan.
5. On completion, review the check against the planned canvas. Use **Show paint monitor** for elapsed time, progress, and estimated time remaining. Local timing is not used to predict Rust performance.

## Save, export, and share

- **Save** or **Save As** keeps an editable local project; **Open** loads it again. A project includes the artwork and composition rather than relying on the original art files to remain at their paths.
- **Export PNG** gives you a flat image, not an editable project or a game stencil. Check the exported image's transparency and colors in its intended destination.
- To share the editable design as a **Tattoo Pack**, use the tools in **Preset Library**. A pack contains its source artwork, so redistribute it only if you have the right to share everything embedded. Treat received packs as files from another person, not as official WipeInk presets.
- **Home** shows recent projects and allows recovery when an autosave is available. Recovery is not a replacement for saving a named project and backing it up. **Session History** records local simulator sessions; it does not track game activity.

## Optional tools

- **Smart Vision** inspects a locally imported, non-game reference image and can suggest a palette, mark guidance, or compare two frames. It does not watch your screen or recognize game controls. See [Smart Vision](VISION.md).
- In **Settings**, open the **Monitor** for a separate, movable, always-on-top guidance window. Compact and expanded layouts show the current guidance; during simulation the window can show progress, elapsed time, estimated time remaining, and color or region. Use the controls there or in the main window. On Windows, click-through can be disabled again from the main window to interact with the Monitor. Closing the Monitor hides it; stop the simulation explicitly if you want to end it. The Monitor does not send input elsewhere.
- **Diagnostics** is for inspecting the studio's state when troubleshooting. Reproduce a problem on original or synthetic art. Remove sensitive file paths or other personal information before sharing details.

## Shortcuts

| Shortcut | Action in WipeInk |
| --- | --- |
| `Ctrl+O` | Open project |
| `Ctrl+I` | Import artwork |
| `Ctrl+S` / `Ctrl+Shift+S` | Save / Save As |
| `Ctrl+Z` / `Ctrl+Y` | Undo / Redo |
| `Esc` | Emergency stop while painting in WipeInk; stop software rehearsal |

See [compatibility](COMPATIBILITY.md) for release and platform limits and [research](RESEARCH.md) for the separation between WipeInk and PC Rust.
