# Using WipeInk

WipeInk is a standalone tattoo design studio. Work with artwork, a stylized body preview, and a local paint simulator. You do not need a game running. Nothing in the studio can apply a tattoo to another application.

## Start a design

1. Open **Tattoo Designer**. Choose **Import** for a local PNG, JPEG, BMP, WebP, or SVG, drag an art file into the app, or use **Clipboard image** for pixels already copied. Use artwork you have permission to use. A transparent PNG makes a good first test. You can also start with original artwork from **Preset Library**.
2. Compare the source and processed previews. Set how the image maps to ink and how much detail to keep. Preserve transparency if you want unpainted areas; reduce tiny or isolated details if the result is hard to follow. A chosen palette describes the studio's preview, not any game's colors.
3. Go to **Body Studio** for placement. Select a view and body region, add the design as a layer, and adjust it while inspecting the visible region mask. Use separate layers for separate placements. See [Body Studio](BODY-STUDIO.md) for what wraps, clips, and stays local to a region.
4. Open **Paint Planner** to compare the target with the simulated result. Use **Previous** and **Next** to step through the manual guide, or **Start simulator** to see a sequence run on WipeInk's own canvas. **Pause**, **Resume**, or **Stop** to control the simulation. Position and timing are for the studio, not desktop coordinates or an estimate of in-game painting time.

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
| `Esc` | Stop the simulator |

See [compatibility](COMPATIBILITY.md) for release and platform limits and [research](RESEARCH.md) for the separation between WipeInk and PC Rust.
