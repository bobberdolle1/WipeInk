//! Creative generators for WipeInk: Mural tile splitting, RGBA text/clan-tag rendering, and seamless camo.

use std::f32::consts::TAU;
use std::fmt::Write as _;
use std::sync::{Arc, LazyLock};

use image::{Rgba, RgbaImage, imageops};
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

/// Procedural camouflage pattern styles supported by [`generate_camo`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CamoPattern {
    #[default]
    Woodland,
    DigitalEmr,
    MultiCam,
    Splinter,
    TigerStripe,
    HexTech,
    RustDisruptive,
    Flecktarn,
    Izlom,
    Dubok,
}

impl CamoPattern {
    pub const ALL: [Self; 10] = [
        Self::RustDisruptive,
        Self::Woodland,
        Self::DigitalEmr,
        Self::MultiCam,
        Self::Splinter,
        Self::TigerStripe,
        Self::HexTech,
        Self::Flecktarn,
        Self::Izlom,
        Self::Dubok,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Woodland => "Woodland",
            Self::DigitalEmr => "Digital EMR",
            Self::MultiCam => "MultiCam",
            Self::Splinter => "Splinter",
            Self::TigerStripe => "Tiger Stripe",
            Self::HexTech => "Hex Tech",
            Self::RustDisruptive => "Rust Disruptive",
            Self::Flecktarn => "Flecktarn",
            Self::Izlom => "Izlom",
            Self::Dubok => "Dubok",
        }
    }
}

/// Biome preset palettes for [`CamoSpec`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CamoBiome {
    #[default]
    Forest,
    Snow,
    Desert,
    Night,
    Swamp,
    RustMetal,
    AllBiome,
    Custom,
    Beech,
    Taiga,
    DryGrass,
}

impl CamoBiome {
    pub const ALL: [Self; 11] = [
        Self::AllBiome,
        Self::Forest,
        Self::Snow,
        Self::Desert,
        Self::Night,
        Self::Swamp,
        Self::RustMetal,
        Self::Beech,
        Self::Taiga,
        Self::DryGrass,
        Self::Custom,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Forest => "Forest",
            Self::Snow => "Snow",
            Self::Desert => "Desert",
            Self::Night => "Night",
            Self::Swamp => "Swamp",
            Self::RustMetal => "Rust Metal",
            Self::AllBiome => "All-Biome Rust",
            Self::Beech => "Beech",
            Self::Taiga => "Taiga",
            Self::DryGrass => "Dry Grass",
            Self::Custom => "Custom",
        }
    }

    /// Returns 4 sRGB colors tuned to realistic Rust Tattoo/Sign palette hues.
    pub fn default_colors(self) -> [[u8; 3]; 4] {
        match self {
            Self::Forest => [[28, 34, 24], [48, 76, 40], [88, 114, 58], [156, 146, 108]],
            Self::Snow => [
                [52, 60, 72],
                [116, 128, 140],
                [182, 194, 206],
                [234, 238, 242],
            ],
            Self::Desert => [
                [74, 52, 36],
                [136, 98, 66],
                [192, 158, 112],
                [228, 204, 166],
            ],
            Self::Night => [[16, 18, 24], [36, 42, 56], [64, 76, 98], [108, 122, 144]],
            Self::Swamp => [[34, 32, 22], [62, 72, 38], [94, 104, 54], [142, 134, 88]],
            Self::RustMetal => [[36, 30, 28], [118, 46, 28], [174, 82, 38], [134, 136, 140]],
            // Matched directly to real Rust 32-swatch Tattoo Chair tones:
            // Charcoal shadow, Deep pine olive, Universal stone grey, Dry sand tan.
            Self::AllBiome => [[34, 34, 38], [28, 73, 42], [106, 110, 112], [192, 138, 79]],
            Self::Beech => [[31, 34, 28], [116, 62, 40], [70, 92, 55], [153, 159, 99]],
            Self::Taiga => [[35, 34, 29], [53, 78, 53], [128, 118, 76], [196, 183, 123]],
            Self::DryGrass => [
                [66, 47, 31],
                [100, 104, 52],
                [185, 151, 64],
                [222, 203, 134],
            ],
            Self::Custom => [[24, 24, 28], [76, 78, 84], [142, 144, 150], [214, 212, 206]],
        }
    }
}

/// Parameters for generating a deterministic, seamless tileable camouflage image.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CamoSpec {
    pub pattern: CamoPattern,
    pub biome: CamoBiome,
    pub colors: [[u8; 3]; 4],
    pub scale: f32,
    pub seed: u32,
    pub width: u32,
    pub height: u32,
}

impl Default for CamoSpec {
    fn default() -> Self {
        let biome = CamoBiome::default();
        Self {
            pattern: CamoPattern::default(),
            biome,
            colors: biome.default_colors(),
            scale: 1.0,
            seed: 1,
            width: 512,
            height: 512,
        }
    }
}

/// Generates a deterministic, seamless tileable, 100% opaque `RgbaImage` from [`CamoSpec`].
pub fn generate_camo(spec: &CamoSpec) -> RgbaImage {
    let width = spec.width.min(MAX_PROCESS_SIDE);
    let height = spec.height.min(MAX_PROCESS_SIDE);
    if width == 0 || height == 0 {
        return RgbaImage::new(0, 0);
    }
    let scale = if spec.scale.is_finite() {
        spec.scale.clamp(0.25, 8.0)
    } else {
        1.0
    };
    let aspect = height as f32 / width as f32;
    let base_x = (4.0 * scale).round().max(2.0) as i32;
    let base_y = (4.0 * scale * aspect).round().max(2.0) as i32;

    RgbaImage::from_fn(width, height, |x, y| {
        let u = x as f32 / width as f32;
        let v = y as f32 / height as f32;
        let idx = match spec.pattern {
            CamoPattern::Woodland => camo_woodland(u, v, base_x, base_y, spec.seed),
            CamoPattern::DigitalEmr => camo_digital_emr(u, v, base_x, base_y, spec.seed),
            CamoPattern::MultiCam => camo_multicam(u, v, base_x, base_y, spec.seed),
            CamoPattern::Splinter => camo_splinter(u, v, base_x, base_y, spec.seed),
            CamoPattern::TigerStripe => camo_tiger_stripe(u, v, base_x, base_y, spec.seed),
            CamoPattern::HexTech => camo_hex_tech(u, v, base_x, base_y, spec.seed),
            CamoPattern::RustDisruptive => camo_rust_disruptive(u, v, base_x, base_y, spec.seed),
            CamoPattern::Flecktarn => camo_flecktarn(u, v, base_x, base_y, spec.seed),
            CamoPattern::Izlom => camo_izlom(u, v, base_x, base_y, spec.seed),
            CamoPattern::Dubok => camo_dubok(u, v, base_x, base_y, spec.seed),
        };
        let [r, g, b] = spec.colors[idx.min(3)];
        Rgba([r, g, b, 255])
    })
}

fn hash_u32(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^= x >> 16;
    x
}

fn hash_2d(ix: i32, iy: i32, seed: u32) -> u32 {
    let x = (ix as u32).wrapping_mul(0x9E37_79B1);
    let y = (iy as u32).wrapping_mul(0x85EB_CA77);
    hash_u32(x ^ y ^ seed.wrapping_mul(0xC2B2_AE3D))
}

fn hash_unit(ix: i32, iy: i32, seed: u32) -> f32 {
    (hash_2d(ix, iy, seed) >> 8) as f32 * (1.0 / 16_777_216.0)
}

fn periodic_axis(t: f32, period: i32) -> (i32, i32, f32) {
    let pos = t.rem_euclid(1.0) * period as f32;
    let cell = pos.floor() as i32;
    let start = cell.rem_euclid(period);
    (start, (start + 1) % period, pos - cell as f32)
}

fn periodic_value_noise(u: f32, v: f32, px: i32, py: i32, seed: u32) -> f32 {
    let (ix0, ix1, tx) = periodic_axis(u, px);
    let (iy0, iy1, ty) = periodic_axis(v, py);
    let sx = tx * tx * (3.0 - 2.0 * tx);
    let sy = ty * ty * (3.0 - 2.0 * ty);

    let v00 = hash_unit(ix0, iy0, seed);
    let v10 = hash_unit(ix1, iy0, seed);
    let v01 = hash_unit(ix0, iy1, seed);
    let v11 = hash_unit(ix1, iy1, seed);

    let nx0 = v00 + (v10 - v00) * sx;
    let nx1 = v01 + (v11 - v01) * sx;
    nx0 + (nx1 - nx0) * sy
}

fn periodic_fbm(u: f32, v: f32, px: i32, py: i32, octaves: u32, seed: u32) -> f32 {
    let mut sum = 0.0_f32;
    let mut amp = 1.0_f32;
    let mut norm = 0.0_f32;
    for octave in 0..octaves {
        let factor = 1_i32 << octave;
        sum += amp
            * periodic_value_noise(
                u,
                v,
                px * factor,
                py * factor,
                seed.wrapping_add(octave.wrapping_mul(0x9E37_79B9)),
            );
        norm += amp;
        amp *= 0.5;
    }
    sum / norm
}

fn quantize_band(val: f32, t0: f32, t1: f32, t2: f32) -> usize {
    if val < t0 {
        0
    } else if val < t1 {
        1
    } else if val < t2 {
        2
    } else {
        3
    }
}

fn camo_woodland(u: f32, v: f32, px: i32, py: i32, seed: u32) -> usize {
    let wx = (periodic_fbm(u, v, px, py, 3, seed ^ 0x1111_2222) - 0.5) * 0.22;
    let wy = (periodic_fbm(u, v, px, py, 3, seed ^ 0x3333_4444) - 0.5) * 0.22;
    let raw = periodic_fbm(u + wx, v + wy, px, py, 3, seed ^ 0x5555_6666);
    let val = ((raw - 0.5) * 2.4 + 0.5).clamp(0.0, 1.0);
    quantize_band(val, 0.28, 0.50, 0.72)
}

fn camo_digital_emr(u: f32, v: f32, px: i32, py: i32, seed: u32) -> usize {
    let gx = (px * 6).max(16);
    let gy = (py * 6).max(16);
    let cx = ((u * gx as f32).floor() as i32).rem_euclid(gx);
    let cy = ((v * gy as f32).floor() as i32).rem_euclid(gy);
    let qu = cx as f32 / gx as f32;
    let qv = cy as f32 / gy as f32;
    let macro_val = (periodic_fbm(qu, qv, px, py, 3, seed ^ 0x2468_1357) - 0.5) * 2.2 + 0.5;
    let micro = (hash_unit(cx, cy, seed ^ 0x1357_2468) - 0.5) * 0.30;
    let val = (macro_val + micro).clamp(0.0, 1.0);
    quantize_band(val, 0.27, 0.50, 0.73)
}

fn camo_multicam(u: f32, v: f32, px: i32, py: i32, seed: u32) -> usize {
    let wx = (periodic_fbm(u, v, px, py, 2, seed ^ 0x1020_3040) - 0.5) * 0.14;
    let wy = (periodic_fbm(u, v, px, py, 2, seed ^ 0x4030_2010) - 0.5) * 0.14;
    let base = ((periodic_fbm(u + wx, v + wy, px, py, 3, seed ^ 0x6677_8899) - 0.5) * 2.4 + 0.5)
        .clamp(0.0, 1.0);
    let dark_spot = periodic_value_noise(u, v, px * 4, py * 4, seed ^ 0x7777_1111);
    if dark_spot > 0.74 {
        return 0;
    }
    let light_spot = periodic_value_noise(u + 0.17, v + 0.31, px * 4, py * 4, seed ^ 0x8888_2222);
    if light_spot > 0.75 {
        return 3;
    }
    quantize_band(base, 0.24, 0.52, 0.76)
}

fn camo_splinter(u: f32, v: f32, px: i32, py: i32, seed: u32) -> usize {
    let nx = px.max(3);
    let ny = py.max(3);
    let fx = u.rem_euclid(1.0) * nx as f32;
    let fy = v.rem_euclid(1.0) * ny as f32;
    let bx = fx.floor() as i32;
    let by = fy.floor() as i32;

    let mut best_dist = f32::INFINITY;
    let mut best_cell = (0_i32, 0_i32);
    for dy in -1..=1 {
        for dx in -1..=1 {
            let cx = bx + dx;
            let cy = by + dy;
            let wx = cx.rem_euclid(nx);
            let wy = cy.rem_euclid(ny);
            let jx = 0.15 + 0.70 * hash_unit(wx, wy, seed ^ 0x9191_0001);
            let jy = 0.15 + 0.70 * hash_unit(wx, wy, seed ^ 0x9191_0002);
            let px_c = cx as f32 + jx;
            let py_c = cy as f32 + jy;
            // Rotated L1/Chebyshev blend creates crisp straight-edged angular shards.
            let rx = fx - px_c;
            let ry = fy - py_c;
            let dist = (rx * 0.866 + ry * 0.5).abs() + (ry * 0.866 - rx * 0.5).abs();
            if dist < best_dist {
                best_dist = dist;
                best_cell = (wx, wy);
            }
        }
    }
    (hash_2d(best_cell.0, best_cell.1, seed ^ 0x9999_AAAA) % 4) as usize
}

fn camo_tiger_stripe(u: f32, v: f32, px: i32, py: i32, seed: u32) -> usize {
    let sx = (px / 2).max(2);
    let sy = (py * 2).max(4);
    let warp = (periodic_fbm(u, v, sx * 2, sy, 3, seed ^ 0xAAAA_1111) - 0.5) * 0.50;
    let wave = (TAU * (v * sy as f32 + u * 2.0 + warp * 3.5)).sin() * 0.28;
    let base = (periodic_fbm(u, v, sx, sy, 2, seed ^ 0xBBBB_2222) - 0.5) * 2.0 + 0.5;
    let val = (base + wave).clamp(0.0, 1.0);
    quantize_band(val, 0.28, 0.52, 0.75)
}

fn camo_hex_tech(u: f32, v: f32, px: i32, py: i32, seed: u32) -> usize {
    let cols = (px * 2).max(4);
    // Even row count guarantees row 0 and row `rows` share the half-cell parity across the seam.
    let rows = ((py * 2).max(4) + 1) & !1;
    let fx = u.rem_euclid(1.0) * cols as f32;
    let fy = v.rem_euclid(1.0) * rows as f32;
    let bx = fx.floor() as i32;
    let by = fy.floor() as i32;

    let mut d1 = f32::INFINITY;
    let mut d2 = f32::INFINITY;
    let mut best_cell = (0_i32, 0_i32);
    for dy in -2..=2 {
        for dx in -2..=2 {
            let cx = bx + dx;
            let cy = by + dy;
            let parity = if cy.rem_euclid(2) != 0 { 0.5 } else { 0.0 };
            let px_c = cx as f32 + parity;
            let py_c = cy as f32;
            let hx = fx - px_c;
            let hy = (fy - py_c) * 0.866_025_4;
            let dist = hx.hypot(hy);
            if dist < d1 {
                d2 = d1;
                d1 = dist;
                best_cell = (cx.rem_euclid(cols), cy.rem_euclid(rows));
            } else if dist < d2 {
                d2 = dist;
            }
        }
    }
    if d2 - d1 < 0.09 {
        return 0;
    }
    let cell_u = best_cell.0 as f32 / cols as f32;
    let cell_v = best_cell.1 as f32 / rows as f32;
    let macro_val = periodic_fbm(
        cell_u,
        cell_v,
        (cols / 2).max(2),
        (rows / 2).max(2),
        2,
        seed ^ 0xCCCC_3333,
    );
    let jitter = (hash_unit(best_cell.0, best_cell.1, seed ^ 0xDDDD_4444) - 0.5) * 0.35;
    let val = ((macro_val - 0.5) * 2.2 + 0.5 + jitter).clamp(0.0, 1.0);
    1 + quantize_band(val, 0.33, 0.67, 2.0).min(2)
}

// Each grid vertex carries a round print. Jitter plus radius stays below one
// cell, so only the four corners can cover this point, even across a tile edge.
fn fleck_sample(u: f32, v: f32, px: i32, py: i32, seed: u32) -> Option<(f32, f32)> {
    let (x0, x1, tx) = periodic_axis(u, px);
    let (y0, y1, ty) = periodic_axis(v, py);
    for (y, dy) in [(y0, ty), (y1, ty - 1.0)] {
        for (x, dx) in [(x0, tx), (x1, tx - 1.0)] {
            let hash = hash_2d(x, y, seed);
            let jx = ((hash & 255) as f32 - 127.5) * (0.84 / 255.0);
            let jy = (((hash >> 8) & 255) as f32 - 127.5) * (0.84 / 255.0);
            let radius = 0.18 + ((hash >> 16) & 255) as f32 * (0.38 / 255.0);
            if (dx - jx).powi(2) + (dy - jy).powi(2) < radius * radius {
                // Pick up a nearby patch's ink, constant over the entire print.
                return Some((
                    (x as f32 - 3.0 * jx) / px as f32,
                    (y as f32 - 3.0 * jy) / py as f32,
                ));
            }
        }
    }
    None
}

fn camo_flecktarn(u: f32, v: f32, px: i32, py: i32, seed: u32) -> usize {
    let (u, v) = fleck_sample(u, v, px * 8, py * 8, seed ^ 0x4F35_2781)
        .or_else(|| fleck_sample(u, v, px * 4, py * 4, seed ^ 0x2BB6_408F))
        .unwrap_or((u, v));
    let spots = periodic_fbm(u, v, px * 2, py * 2, 2, seed ^ 0xE462_1317);
    if spots < 0.34 {
        0
    } else if spots > 0.64 {
        1
    } else if periodic_value_noise(u, v, px, py, seed ^ 0xBA54_70F3) < 0.57 {
        2
    } else {
        3
    }
}

// Linear interpolation on triangles keeps the cut edges straight at every scale.
fn triangle_noise(u: f32, v: f32, px: i32, py: i32, seed: u32) -> f32 {
    let (x0, x1, tx) = periodic_axis(u, px);
    let (y0, y1, ty) = periodic_axis(v, py);
    let b = hash_unit(x1, y0, seed);
    let c = hash_unit(x0, y1, seed);
    if tx + ty <= 1.0 {
        let a = hash_unit(x0, y0, seed);
        a + tx * (b - a) + ty * (c - a)
    } else {
        let d = hash_unit(x1, y1, seed);
        d + (1.0 - tx) * (c - d) + (1.0 - ty) * (b - d)
    }
}

fn camo_izlom(u: f32, v: f32, px: i32, py: i32, seed: u32) -> usize {
    let ground = triangle_noise(u, v, px, py * 2, seed ^ 0xA938_4751);
    let shards = triangle_noise(-u, v, px * 3, py * 5, seed ^ 0x826D_B713);
    let chips = triangle_noise(u, v, px * 8, py * 10, seed ^ 0xBB71_34AC);
    let cut = shards + (chips - 0.5) * 0.55;
    if cut < 0.29 {
        0
    } else if cut > 0.75 || chips > 0.86 {
        3
    } else if ground + (chips - 0.5) * 0.28 < 0.5 {
        1
    } else {
        2
    }
}

fn camo_dubok(u: f32, v: f32, px: i32, py: i32, seed: u32) -> usize {
    // Scallop two overlapping, elongated leaf masks in local cell units.
    let lobes = periodic_value_noise(u, v, px * 5, py * 4, seed ^ 0x293A_B4E9);
    let bend = periodic_value_noise(u, v, px * 3, py * 4, seed ^ 0x6293_E027);
    let x = u + (bend - 0.5) * 0.56 / px as f32;
    let y = v + (lobes - 0.5) * 0.42 / py as f32;
    let leaf = periodic_fbm(x, y, px, py * 2, 2, seed ^ 0xD5ED_3721);
    if leaf < 0.38 {
        1
    } else {
        let bark = periodic_fbm(x, y, px * 2, py, 2, seed ^ 0xA252_9D87);
        if bark > 0.66 {
            0
        } else if bark < 0.36 {
            3
        } else {
            2
        }
    }
}

/// Dual-scale multi-terrain disruptive camo breaking human silhouettes across
/// Forest, Desert, Snow, and Monuments using organic macro patches and micro streaks.
fn camo_rust_disruptive(u: f32, v: f32, px: i32, py: i32, seed: u32) -> usize {
    let wx = (periodic_fbm(u, v, px, py, 3, seed ^ 0x4242_1111) - 0.5) * 0.24;
    let wy = (periodic_fbm(u, v, px, py, 3, seed ^ 0x2424_2222) - 0.5) * 0.24;
    let macro_field = ((periodic_fbm(u + wx, v + wy, px, py, 3, seed ^ 0x5151_3333) - 0.5) * 2.5
        + 0.5)
        .clamp(0.0, 1.0);

    // Anisotropic oblique streak field breaks shoulder/arm outlines in motion.
    let diag = (u * 2.0 + v).rem_euclid(1.0);
    let streak = (periodic_fbm(
        diag,
        v,
        (px * 2).max(4),
        (py * 3).max(6),
        2,
        seed ^ 0x6262_4444,
    ) - 0.5)
        * 2.2
        + 0.5;
    let micro = periodic_value_noise(u, v, px * 5, py * 5, seed ^ 0x7373_5555);

    if streak < 0.21 || micro > 0.87 {
        0 // Charcoal shadow breakup
    } else if macro_field > 0.67 {
        3 // Dry sand / grass tan
    } else if macro_field < 0.38 {
        1 // Deep pine olive
    } else if streak > 0.78 && micro > 0.48 {
        3 // Light micro highlight
    } else {
        2 // Universal rock / stone grey midtone
    }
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

    #[test]
    fn camo_generator_is_deterministic_opaque_seed_sensitive_and_multi_color() {
        use std::collections::HashSet;

        for pattern in CamoPattern::ALL {
            let spec = CamoSpec {
                pattern,
                biome: CamoBiome::Forest,
                colors: CamoBiome::Forest.default_colors(),
                scale: 1.0,
                seed: 42,
                width: 96,
                height: 96,
            };
            let first = generate_camo(&spec);
            let second = generate_camo(&spec);
            assert_eq!(first.dimensions(), (96, 96));
            assert_eq!(first, second, "{pattern:?} must be deterministic");
            assert!(
                first.pixels().all(|p| p[3] == 255),
                "{pattern:?} must be 100% opaque"
            );

            let distinct: HashSet<[u8; 3]> = first.pixels().map(|p| [p[0], p[1], p[2]]).collect();
            assert!(
                distinct.len() >= 3,
                "{pattern:?} expected >= 3 palette colors, got {}",
                distinct.len()
            );
            assert!(distinct.iter().all(|c| spec.colors.contains(c)));

            let reseeded = generate_camo(&CamoSpec { seed: 99, ..spec });
            assert_ne!(first, reseeded, "{pattern:?} should respond to seed");
        }
    }

    #[test]
    fn camo_generator_tiles_seamlessly_across_boundaries() {
        for px in [3, 4, 8] {
            for py in [3, 4, 8] {
                for step in 0..16 {
                    let t = step as f32 / 16.0;
                    assert!(
                        (periodic_fbm(0.0, t, px, py, 3, 7) - periodic_fbm(1.0, t, px, py, 3, 7))
                            .abs()
                            < 1e-6
                    );
                    assert!(
                        (periodic_fbm(t, 0.0, px, py, 3, 7) - periodic_fbm(t, 1.0, px, py, 3, 7))
                            .abs()
                            < 1e-6
                    );
                }
            }
        }

        for pattern in CamoPattern::ALL {
            let spec = CamoSpec {
                pattern,
                biome: CamoBiome::RustMetal,
                colors: CamoBiome::RustMetal.default_colors(),
                scale: 1.0,
                seed: 7,
                width: 128,
                height: 128,
            };
            let tile = generate_camo(&spec);
            let h_seam_diffs = (0..128)
                .filter(|&y| tile.get_pixel(0, y) != tile.get_pixel(127, y))
                .count();
            let v_seam_diffs = (0..128)
                .filter(|&x| tile.get_pixel(x, 0) != tile.get_pixel(x, 127))
                .count();
            // Seam diffs must stay comparable to interior transitions (no full-edge hard cut).
            let max_interior_h = (0..127)
                .map(|x| {
                    (0..128)
                        .filter(|&y| tile.get_pixel(x, y) != tile.get_pixel(x + 1, y))
                        .count()
                })
                .max()
                .unwrap_or(0);
            let max_interior_v = (0..127)
                .map(|y| {
                    (0..128)
                        .filter(|&x| tile.get_pixel(x, y) != tile.get_pixel(x, y + 1))
                        .count()
                })
                .max()
                .unwrap_or(0);
            assert!(
                h_seam_diffs <= max_interior_h + 12 && h_seam_diffs < 100,
                "{pattern:?} horizontal seam discontinuity too high: {h_seam_diffs}/128 (max interior {max_interior_h})"
            );
            assert!(
                v_seam_diffs <= max_interior_v + 12 && v_seam_diffs < 100,
                "{pattern:?} vertical seam discontinuity too high: {v_seam_diffs}/128 (max interior {max_interior_v})"
            );
        }
    }

    #[test]
    fn camo_all_biome_uses_exact_rust_swatches_and_distributes_colors() {
        use std::collections::HashSet;

        let spec = CamoSpec {
            pattern: CamoPattern::RustDisruptive,
            biome: CamoBiome::AllBiome,
            colors: CamoBiome::AllBiome.default_colors(),
            scale: 1.0,
            seed: 1337,
            width: 128,
            height: 128,
        };
        assert_eq!(
            spec.colors,
            [[34, 34, 38], [28, 73, 42], [106, 110, 112], [192, 138, 79]]
        );
        let img = generate_camo(&spec);
        let colors: HashSet<[u8; 3]> = img.pixels().map(|p| [p[0], p[1], p[2]]).collect();
        assert_eq!(colors.len(), 4);
        assert!(spec.colors.iter().all(|c| colors.contains(c)));
    }
}
