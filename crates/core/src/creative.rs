//! Creative generators for WipeInk: Mural tile splitting and RGBA text/clan-tag rendering.

use std::fmt::Write as _;
use std::sync::{Arc, LazyLock};

use image::{RgbaImage, imageops};
use resvg::{tiny_skia, usvg};
use serde::{Deserialize, Serialize};

use crate::art::{ArtError, MAX_PROCESS_SIDE};
use crate::vision::PixelRect;

const MAX_SVG_BYTES: usize = 512 * 1024;
const MAX_FONT_SIZE_PX: f32 = 512.0;
const MIN_FONT_SIZE_PX: f32 = 8.0;
const MAX_OUTLINE_PX: f32 = 64.0;
const MAX_PADDING_PX: u32 = 256;

static SYSTEM_FONTDB: LazyLock<Arc<usvg::fontdb::Database>> = LazyLock::new(|| {
    let mut db = usvg::fontdb::Database::new();
    db.load_system_fonts();
    let preferred = [
        "Segoe UI",
        "Arial",
        "Tahoma",
        "Verdana",
        "DejaVu Sans",
        "Liberation Sans",
        "Noto Sans",
    ];
    let chosen = preferred
        .iter()
        .copied()
        .find(|name| {
            db.faces().any(|face| {
                face.families
                    .iter()
                    .any(|(family, _)| family.eq_ignore_ascii_case(name))
            })
        })
        .map(str::to_owned)
        .or_else(|| {
            db.faces()
                .next()
                .and_then(|face| face.families.first().map(|(family, _)| family.clone()))
        });
    if let Some(family) = chosen {
        db.set_sans_serif_family(family);
    }
    Arc::new(db)
});

/// Computes exact, seamless row-major pixel rectangles for a `cols x rows` mural grid.
/// Adjacent tiles share exact edges with zero gaps or overlaps.
pub fn mural_tile_preview_rects(width: u32, height: u32, cols: u8, rows: u8) -> Vec<PixelRect> {
    if width == 0 || height == 0 || cols == 0 || rows == 0 {
        return Vec::new();
    }
    let mut rects = Vec::with_capacity(usize::from(cols) * usize::from(rows));
    for row in 0..rows {
        let y0 = (u64::from(row) * u64::from(height) / u64::from(rows)) as u32;
        let y1 = (u64::from(row + 1) * u64::from(height) / u64::from(rows)) as u32;
        for col in 0..cols {
            let x0 = (u64::from(col) * u64::from(width) / u64::from(cols)) as u32;
            let x1 = (u64::from(col + 1) * u64::from(width) / u64::from(cols)) as u32;
            rects.push(PixelRect::new(x0, y0, x1, y1));
        }
    }
    rects
}

/// Slices a single tile `(tile_col, tile_row)` from `image` across a `cols x rows` mural grid.
/// Edges partition `[0..width)` and `[0..height)` seamlessly without overlap or missing pixels.
pub fn split_mural_tile(
    image: &RgbaImage,
    cols: u8,
    rows: u8,
    tile_col: u8,
    tile_row: u8,
) -> RgbaImage {
    let (width, height) = image.dimensions();
    if cols == 0 || rows == 0 || tile_col >= cols || tile_row >= rows || width == 0 || height == 0 {
        return RgbaImage::new(0, 0);
    }
    let x0 = (u64::from(tile_col) * u64::from(width) / u64::from(cols)) as u32;
    let x1 = (u64::from(tile_col + 1) * u64::from(width) / u64::from(cols)) as u32;
    let y0 = (u64::from(tile_row) * u64::from(height) / u64::from(rows)) as u32;
    let y1 = (u64::from(tile_row + 1) * u64::from(height) / u64::from(rows)) as u32;
    if x1 <= x0 || y1 <= y0 {
        return RgbaImage::new(0, 0);
    }
    imageops::crop_imm(image, x0, y0, x1 - x0, y1 - y0).to_image()
}

/// Horizontal text alignment for [`TextRenderSpec`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextAlign {
    Left,
    #[default]
    Center,
    Right,
}

/// Specification for rendering stylized RGBA text / clan tags onto a transparent background.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextRenderSpec {
    pub text: String,
    pub font_family: String,
    pub font_size_px: f32,
    pub fill_rgba: [u8; 4],
    pub outline_rgba: [u8; 4],
    pub outline_width: f32,
    pub shadow: bool,
    pub bold: bool,
    pub align: TextAlign,
    pub padding_px: u32,
}

impl Default for TextRenderSpec {
    fn default() -> Self {
        Self {
            text: String::new(),
            font_family: "Arial".to_owned(),
            font_size_px: 72.0,
            fill_rgba: [255, 255, 255, 255],
            outline_rgba: [0, 0, 0, 255],
            outline_width: 4.0,
            shadow: true,
            bold: true,
            align: TextAlign::Center,
            padding_px: 12,
        }
    }
}

/// Renders multiline Latin/Cyrillic text into a tightly cropped transparent `RgbaImage`
/// with optional stroke outline (`paint-order="stroke fill"`), drop shadow, and padding.
pub fn render_text_art(spec: &TextRenderSpec) -> Result<RgbaImage, ArtError> {
    let lines: Vec<String> = spec
        .text
        .split('\n')
        .map(|line| sanitize_xml_line(line.trim_end_matches('\r')))
        .collect();
    if lines.iter().all(|line| line.trim().is_empty()) {
        return Ok(RgbaImage::new(0, 0));
    }

    let font_size = if spec.font_size_px.is_finite() {
        spec.font_size_px.clamp(MIN_FONT_SIZE_PX, MAX_FONT_SIZE_PX)
    } else {
        72.0
    };
    let outline_width = if spec.outline_width.is_finite() {
        spec.outline_width.clamp(0.0, MAX_OUTLINE_PX)
    } else {
        0.0
    };
    let padding = spec.padding_px.min(MAX_PADDING_PX);
    let line_height = font_size * 1.24;
    let anchor_x = match spec.align {
        TextAlign::Left => 0.0_f32,
        TextAlign::Center => 1000.0,
        TextAlign::Right => 2000.0,
    };
    let text_anchor = match spec.align {
        TextAlign::Left => "start",
        TextAlign::Center => "middle",
        TextAlign::Right => "end",
    };
    let font_weight = if spec.bold { "700" } else { "400" };
    let clean_family = sanitize_xml_line(spec.font_family.trim());
    let family_attr = if clean_family.is_empty() {
        "sans-serif".to_owned()
    } else {
        format!("{clean_family}, sans-serif")
    };

    let mut tspans = String::new();
    for (idx, line) in lines.iter().enumerate() {
        let dy = if idx == 0 { 0.0 } else { line_height };
        // Preserve blank intermediate lines using a zero-width space if empty.
        let escaped = if line.is_empty() {
            "&#x200B;".to_owned()
        } else {
            xml_escape(line)
        };
        let _ = write!(
            tspans,
            "<tspan x=\"{anchor_x:.2}\" dy=\"{dy:.2}\">{escaped}</tspan>"
        );
    }

    let mut svg = String::with_capacity(512 + tspans.len() * 2);
    let _ = write!(
        svg,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"2400\" height=\"2400\">"
    );
    if spec.shadow {
        let shadow_dx = (font_size * 0.06).clamp(1.5, 12.0);
        let shadow_dy = (font_size * 0.07).clamp(1.5, 14.0);
        let shadow_stroke = if outline_width > 0.0 && spec.outline_rgba[3] > 0 {
            format!(
                " stroke=\"rgb(0,0,0)\" stroke-opacity=\"0.55\" stroke-width=\"{outline_width:.2}\" stroke-linejoin=\"round\" stroke-linecap=\"round\""
            )
        } else {
            String::new()
        };
        let _ = write!(
            svg,
            "<text x=\"{anchor_x:.2}\" y=\"{font_size:.2}\" transform=\"translate({shadow_dx:.2},{shadow_dy:.2})\" font-family=\"{}\" font-size=\"{font_size:.2}\" font-weight=\"{font_weight}\" text-anchor=\"{text_anchor}\" paint-order=\"stroke fill\" fill=\"rgb(0,0,0)\" fill-opacity=\"0.55\"{shadow_stroke}>{tspans}</text>",
            xml_escape(&family_attr)
        );
    }

    let [fr, fg, fb, fa] = spec.fill_rgba;
    let fill_opacity = f32::from(fa) / 255.0;
    let stroke_attr = if outline_width > 0.0 && spec.outline_rgba[3] > 0 {
        let [sr, sg, sb, sa] = spec.outline_rgba;
        let stroke_opacity = f32::from(sa) / 255.0;
        format!(
            " stroke=\"rgb({sr},{sg},{sb})\" stroke-opacity=\"{stroke_opacity:.4}\" stroke-width=\"{outline_width:.2}\" stroke-linejoin=\"round\" stroke-linecap=\"round\""
        )
    } else {
        String::new()
    };
    let _ = write!(
        svg,
        "<text x=\"{anchor_x:.2}\" y=\"{font_size:.2}\" font-family=\"{}\" font-size=\"{font_size:.2}\" font-weight=\"{font_weight}\" text-anchor=\"{text_anchor}\" paint-order=\"stroke fill\" fill=\"rgb({fr},{fg},{fb})\" fill-opacity=\"{fill_opacity:.4}\"{stroke_attr}>{tspans}</text></svg>",
        xml_escape(&family_attr)
    );

    if svg.len() > MAX_SVG_BYTES {
        return Err(ArtError::SvgLimit);
    }

    let opts = usvg::Options {
        fontdb: Arc::clone(&SYSTEM_FONTDB),
        font_size,
        ..Default::default()
    };
    let tree =
        usvg::Tree::from_str(&svg, &opts).map_err(|error| ArtError::Svg(error.to_string()))?;
    let Some(bbox) = tree.root().abs_layer_bounding_box() else {
        return Ok(RgbaImage::new(0, 0));
    };

    let margin = outline_width * 0.5 + 4.0;
    let left = bbox.left() - margin;
    let top = bbox.top() - margin;
    let raw_w = (bbox.width() + margin * 2.0).ceil().max(1.0);
    let raw_h = (bbox.height() + margin * 2.0).ceil().max(1.0);
    let max_render_side =
        (MAX_PROCESS_SIDE.saturating_sub(padding.saturating_mul(2))).max(64) as f32;
    let scale = (max_render_side / raw_w.max(raw_h)).min(1.0);
    let render_w = (raw_w * scale).ceil().max(1.0) as u32;
    let render_h = (raw_h * scale).ceil().max(1.0) as u32;

    let mut pixmap = tiny_skia::Pixmap::new(render_w, render_h).ok_or(ArtError::SvgLimit)?;
    let transform = tiny_skia::Transform::from_scale(scale, scale).pre_translate(-left, -top);
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    let raw = RgbaImage::from_raw(render_w, render_h, pixmap.take_demultiplied())
        .ok_or(ArtError::SvgLimit)?;

    Ok(tight_crop_with_padding(&raw, padding))
}

fn tight_crop_with_padding(image: &RgbaImage, padding: u32) -> RgbaImage {
    let (w, h) = image.dimensions();
    let mut min_x = w;
    let mut min_y = h;
    let mut max_x = 0_u32;
    let mut max_y = 0_u32;
    let mut found = false;
    for (x, y, px) in image.enumerate_pixels() {
        if px[3] != 0 {
            found = true;
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }
    }
    if !found {
        return RgbaImage::new(0, 0);
    }
    let crop_w = max_x - min_x + 1;
    let crop_h = max_y - min_y + 1;
    let out_w = (crop_w + padding.saturating_mul(2)).min(MAX_PROCESS_SIDE);
    let out_h = (crop_h + padding.saturating_mul(2)).min(MAX_PROCESS_SIDE);
    let mut out = RgbaImage::new(out_w, out_h);
    let dst_x = padding.min(out_w.saturating_sub(crop_w));
    let dst_y = padding.min(out_h.saturating_sub(crop_h));
    let copy_w = crop_w.min(out_w.saturating_sub(dst_x));
    let copy_h = crop_h.min(out_h.saturating_sub(dst_y));
    for dy in 0..copy_h {
        for dx in 0..copy_w {
            let px = *image.get_pixel(min_x + dx, min_y + dy);
            out.put_pixel(dst_x + dx, dst_y + dy, px);
        }
    }
    out
}

fn sanitize_xml_line(input: &str) -> String {
    input
        .chars()
        .map(|c| if c == '\t' { ' ' } else { c })
        .filter(|&c| !c.is_control())
        .collect()
}

fn xml_escape(input: &str) -> String {
    let mut escaped = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&apos;"),
            other => escaped.push(other),
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn split_mural_tile_stitches_seamlessly_without_gaps_or_overlap() {
        for (w, h, cols, rows) in [(100_u32, 80_u32, 2_u8, 2_u8), (103, 77, 3, 2)] {
            let source = RgbaImage::from_fn(w, h, |x, y| {
                Rgba([
                    ((x * 7 + y * 3) % 256) as u8,
                    ((x * 13 + y * 5) % 256) as u8,
                    ((x + y * 11) % 256) as u8,
                    255,
                ])
            });
            let rects = mural_tile_preview_rects(w, h, cols, rows);
            assert_eq!(rects.len(), usize::from(cols) * usize::from(rows));

            let mut stitched = RgbaImage::new(w, h);
            for row in 0..rows {
                for col in 0..cols {
                    let rect = rects[usize::from(row) * usize::from(cols) + usize::from(col)];
                    let tile = split_mural_tile(&source, cols, rows, col, row);
                    assert_eq!(tile.dimensions(), (rect.width(), rect.height()));
                    imageops::replace(
                        &mut stitched,
                        &tile,
                        i64::from(rect.left),
                        i64::from(rect.top),
                    );
                }
            }
            assert_eq!(stitched, source);
        }
    }

    #[test]
    fn render_text_art_supports_latin_cyrillic_and_transparent_padding() {
        for text in ["[CLAN] RAID", "ТАТУ ЗАБИВ\nWIPEINK"] {
            let spec = TextRenderSpec {
                text: text.to_owned(),
                font_family: "NonExistentFontXYZ".to_owned(),
                font_size_px: 56.0,
                fill_rgba: [240, 210, 60, 255],
                outline_rgba: [15, 15, 15, 255],
                outline_width: 4.0,
                shadow: true,
                bold: true,
                align: TextAlign::Center,
                padding_px: 8,
            };
            let img = render_text_art(&spec).expect("text art should render");
            assert!(img.width() > 30 && img.height() > 30);
            // Outer corners are transparent padding; interior has opaque glyphs.
            assert_eq!(img.get_pixel(0, 0)[3], 0);
            assert_eq!(img.get_pixel(img.width() - 1, img.height() - 1)[3], 0);
            assert!(img.pixels().any(|p| p[3] >= 200));
        }

        let empty = render_text_art(&TextRenderSpec::default()).unwrap();
        assert_eq!(empty.dimensions(), (0, 0));
    }
}
