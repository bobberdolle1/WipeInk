//! Bounded artwork import, nondestructive adjustment recipes, and palette matching.

pub mod adaptive;

use std::collections::VecDeque;
use std::fs::File;
use std::io::{Cursor, Read};
use std::path::Path;
use std::sync::LazyLock;

use image::{
    DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits, Rgba, RgbaImage, imageops,
};
use rayon::prelude::*;
use resvg::{tiny_skia, usvg};
use serde::{Deserialize, Serialize};

pub const MAX_SOURCE_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_SOURCE_DIMENSION: u32 = 8192;
pub const MAX_SOURCE_PIXELS: u64 = 24_000_000;
pub const MAX_PROCESS_SIDE: u32 = 2048;
pub const MAX_MASK_STROKES: usize = 4096;
pub const MAX_PALETTE_COLORS: usize = 256;

const MAX_SVG_BYTES: usize = 1024 * 1024;
const MAX_SVG_NODES: u32 = 4096;
const MAX_SVG_DEPTH: u32 = 24;
const MAX_SVG_PATH_POINTS: usize = 60_000;
const MAX_SVG_PAINT_PIXELS: f32 = 72_000_000.0;
const MAX_PROFILE_BYTES: usize = 64 * 1024;
const PALETTE_PROFILE_VERSION: u32 = 1;
const CLEAR: Rgba<u8> = Rgba([0; 4]);

#[derive(Debug, thiserror::Error)]
pub enum ArtError {
    #[error("Could not read the artwork: {0}")]
    Io(#[from] std::io::Error),
    #[error("Could not decode the raster image: {0}")]
    Raster(#[from] image::ImageError),
    #[error("Unsupported artwork format. Choose PNG, JPEG, BMP, WebP, or a static SVG.")]
    Unsupported,
    #[error("Artwork exceeds import limits (32 MiB, 8192 pixels per side, 24 megapixels).")]
    SourceLimit,
    #[error("Invalid SVG: {0}")]
    Svg(String),
    #[error(
        "SVG uses unsupported content. Export plain SVG paths and gradients without scripts, external references, filters, or text."
    )]
    SvgContent,
    #[error("SVG is too large or complex. Simplify the geometry or export a PNG.")]
    SvgLimit,
    #[error("Invalid palette profile JSON: {0}")]
    ProfileJson(#[from] serde_json::Error),
    #[error("Unsupported palette profile version {0}.")]
    ProfileVersion(u32),
    #[error("A palette profile needs a nonblank name of up to 128 bytes and 1–256 colors.")]
    ProfileContents,
    #[error("Palette profile exceeds 64 KiB.")]
    ProfileLimit,
}

/// Loads an image by content, not filename. Reads at most one byte beyond the limit.
pub fn load(path: &Path) -> Result<RgbaImage, ArtError> {
    let file = File::open(path)?;
    let length = file.metadata()?.len();
    if length > MAX_SOURCE_BYTES as u64 {
        return Err(ArtError::SourceLimit);
    }
    let mut bytes = Vec::with_capacity(length as usize);
    file.take(MAX_SOURCE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    decode(&bytes)
}

/// Decodes the first still image from a supported input, honoring raster orientation metadata.
pub fn decode(bytes: &[u8]) -> Result<RgbaImage, ArtError> {
    if bytes.len() > MAX_SOURCE_BYTES {
        return Err(ArtError::SourceLimit);
    }
    let Ok(format) = image::guess_format(bytes) else {
        let prefix = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
        if prefix.iter().find(|byte| !byte.is_ascii_whitespace()) == Some(&b'<') {
            return decode_svg(prefix);
        }
        return Err(ArtError::Unsupported);
    };
    if !matches!(
        format,
        ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::Bmp | ImageFormat::WebP
    ) {
        return Err(ArtError::Unsupported);
    }

    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SOURCE_DIMENSION);
    limits.max_image_height = Some(MAX_SOURCE_DIMENSION);
    limits.max_alloc = Some(MAX_SOURCE_PIXELS * 8);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(|error| match error {
        image::ImageError::Limits(_) => ArtError::SourceLimit,
        error => ArtError::Raster(error),
    })?;
    let (width, height) = decoder.dimensions();
    if !source_dimensions_ok(width, height) || decoder.total_bytes() > MAX_SOURCE_PIXELS * 8 {
        return Err(ArtError::SourceLimit);
    }
    let orientation = decoder.orientation()?;
    let mut raster = DynamicImage::from_decoder(decoder)?;
    raster.apply_orientation(orientation);
    let srgb = image::metadata::Cicp::SRGB;
    if raster.color_space() != srgb {
        raster.convert_color_space(srgb, Default::default(), image::ColorType::Rgba8)?;
    }
    Ok(raster.into_rgba8())
}

fn source_dimensions_ok(width: u32, height: u32) -> bool {
    (1..=MAX_SOURCE_DIMENSION).contains(&width)
        && (1..=MAX_SOURCE_DIMENSION).contains(&height)
        && u64::from(width) * u64::from(height) <= MAX_SOURCE_PIXELS
}

fn decode_svg(bytes: &[u8]) -> Result<RgbaImage, ArtError> {
    if bytes.len() > MAX_SVG_BYTES {
        return Err(ArtError::SvgLimit);
    }
    let text = std::str::from_utf8(bytes).map_err(|error| ArtError::Svg(error.to_string()))?;
    if text.contains("<!DOCTYPE") {
        return Err(ArtError::SvgContent);
    }
    let xml = roxmltree::Document::parse_with_options(
        text,
        roxmltree::ParsingOptions {
            nodes_limit: MAX_SVG_NODES,
            ..Default::default()
        },
    )
    .map_err(|error| match error {
        roxmltree::Error::NodesLimitReached => ArtError::SvgLimit,
        _ => ArtError::Svg(error.to_string()),
    })?;
    validate_svg(&xml)?;

    let opts = usvg::Options {
        max_depth: MAX_SVG_DEPTH,
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        ..Default::default()
    };
    let tree =
        usvg::Tree::from_xmltree(&xml, &opts).map_err(|error| ArtError::Svg(error.to_string()))?;
    let size = tree.size();
    if !source_dimensions_ok(size.width().ceil() as u32, size.height().ceil() as u32) {
        return Err(ArtError::SvgLimit);
    }
    let scale = (MAX_PROCESS_SIDE as f32 / size.width().max(size.height())).min(1.0);
    let width = (size.width() * scale).ceil() as u32;
    let height = (size.height() * scale).ceil() as u32;
    let mut points = 0;
    let mut area = 0.0;
    svg_paint_budget(
        tree.root(),
        [size.width(), size.height()],
        scale,
        &mut points,
        &mut area,
    )?;
    let mut pixmap = tiny_skia::Pixmap::new(width, height).ok_or(ArtError::SvgLimit)?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    RgbaImage::from_raw(width, height, pixmap.take_demultiplied()).ok_or(ArtError::SvgLimit)
}

fn validate_svg(document: &roxmltree::Document<'_>) -> Result<(), ArtError> {
    const SVG_NS: &str = "http://www.w3.org/2000/svg";
    let root = document.root_element();
    if !root.has_tag_name((SVG_NS, "svg")) {
        return Err(ArtError::Unsupported);
    }
    for node in document.descendants() {
        if node.is_pi() {
            return Err(ArtError::SvgContent);
        }
        if !node.is_element() {
            continue;
        }
        if node.ancestors().take(MAX_SVG_DEPTH as usize + 1).count() > MAX_SVG_DEPTH as usize {
            return Err(ArtError::SvgLimit);
        }
        let name = node.tag_name().name();
        // No reusable or indirect drawing subtrees: they can multiply path/render cost.
        if node.tag_name().namespace() != Some(SVG_NS)
            || (node != root
                && !matches!(
                    name,
                    "g" | "defs"
                        | "path"
                        | "rect"
                        | "circle"
                        | "ellipse"
                        | "line"
                        | "polyline"
                        | "polygon"
                        | "linearGradient"
                        | "radialGradient"
                        | "stop"
                        | "title"
                        | "desc"
                        | "metadata"
                ))
        {
            return Err(ArtError::SvgContent);
        }
        for attribute in node.attributes() {
            if attribute.namespace().is_some() {
                return Err(ArtError::SvgContent);
            }
            let key = attribute.name();
            let value = attribute.value().trim();
            if key == "style" {
                for rule in value
                    .split(';')
                    .map(str::trim)
                    .filter(|rule| !rule.is_empty())
                {
                    let (property, value) = rule.split_once(':').ok_or(ArtError::SvgContent)?;
                    if !safe_presentation(property.trim(), value.trim()) {
                        return Err(ArtError::SvgContent);
                    }
                }
            } else if !safe_presentation(key, value)
                && !matches!(
                    key,
                    "id" | "version"
                        | "viewBox"
                        | "preserveAspectRatio"
                        | "width"
                        | "height"
                        | "transform"
                        | "d"
                        | "points"
                        | "x"
                        | "y"
                        | "x1"
                        | "x2"
                        | "y1"
                        | "y2"
                        | "rx"
                        | "ry"
                        | "r"
                        | "cx"
                        | "cy"
                        | "fx"
                        | "fy"
                        | "fr"
                        | "offset"
                        | "gradientUnits"
                        | "gradientTransform"
                        | "spreadMethod"
                )
            {
                return Err(ArtError::SvgContent);
            }
        }
    }
    Ok(())
}

fn safe_presentation(property: &str, value: &str) -> bool {
    if !matches!(
        property,
        "fill"
            | "stroke"
            | "fill-opacity"
            | "fill-rule"
            | "stroke-opacity"
            | "stroke-width"
            | "stroke-linecap"
            | "stroke-linejoin"
            | "stroke-miterlimit"
            | "opacity"
            | "color"
            | "stop-color"
            | "stop-opacity"
            | "visibility"
            | "display"
            | "shape-rendering"
            | "paint-order"
            | "color-interpolation"
    ) {
        return false;
    }
    if let Some(id) = value
        .strip_prefix("url(#")
        .and_then(|tail| tail.strip_suffix(')'))
    {
        return matches!(property, "fill" | "stroke")
            && !id.is_empty()
            && id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'));
    }
    // These are numeric values, colors, or simple keywords, not general CSS.
    !value.is_empty()
        && !value
            .split(|c: char| !c.is_ascii_alphabetic())
            .any(|token| token.eq_ignore_ascii_case("url"))
        && value.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || byte.is_ascii_whitespace()
                || matches!(
                    byte,
                    b'#' | b'(' | b')' | b'.' | b',' | b'+' | b'-' | b'%' | b'/'
                )
        })
        && !value.contains("/*")
}

fn svg_paint_budget(
    group: &usvg::Group,
    viewport: [f32; 2],
    scale: f32,
    points: &mut usize,
    area: &mut f32,
) -> Result<(), ArtError> {
    for node in group.children() {
        if let Some(bounds) = node.abs_layer_bounding_box() {
            let [left, top, right, bottom] =
                [bounds.left(), bounds.top(), bounds.right(), bounds.bottom()];
            // Bound off-screen coordinates as well, since stroking may happen before clipping.
            if [left, top, right, bottom]
                .iter()
                .any(|value| !value.is_finite() || value.abs() > 262_144.0)
            {
                return Err(ArtError::SvgLimit);
            }
            *area += ((right.min(viewport[0]) - left.max(0.0)) * scale)
                .max(0.0)
                .ceil()
                * ((bottom.min(viewport[1]) - top.max(0.0)) * scale)
                    .max(0.0)
                    .ceil();
            if *area > MAX_SVG_PAINT_PIXELS {
                return Err(ArtError::SvgLimit);
            }
        }
        match node {
            usvg::Node::Group(child) => svg_paint_budget(child, viewport, scale, points, area)?,
            usvg::Node::Path(path) => {
                let data = path.data().points();
                *points += data.len();
                if *points > MAX_SVG_PATH_POINTS
                    || data
                        .iter()
                        .any(|p| p.x.abs() > 262_144.0 || p.y.abs() > 262_144.0)
                {
                    return Err(ArtError::SvgLimit);
                }
            }
            _ => return Err(ArtError::SvgContent),
        }
    }
    Ok(())
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Palette {
    pub name: String,
    pub colors: Vec<[u8; 3]>,
}

impl Default for Palette {
    fn default() -> Self {
        Self {
            name: "Studio Ink".into(),
            // An original studio palette, not a claim about a game editor's colors.
            colors: vec![
                [16, 16, 19],
                [49, 48, 55],
                [87, 87, 98],
                [136, 136, 148],
                [185, 183, 197],
                [239, 234, 224],
                [53, 29, 25],
                [97, 49, 39],
                [154, 82, 59],
                [208, 142, 106],
                [113, 26, 33],
                [174, 40, 50],
                [224, 87, 79],
                [244, 154, 145],
                [156, 63, 24],
                [220, 107, 34],
                [207, 151, 42],
                [244, 208, 94],
                [55, 74, 34],
                [101, 125, 53],
                [40, 102, 61],
                [81, 160, 94],
                [25, 82, 89],
                [46, 147, 143],
                [118, 195, 190],
                [28, 57, 110],
                [47, 98, 167],
                [98, 157, 212],
                [61, 43, 107],
                [110, 75, 156],
                [163, 109, 189],
                [182, 63, 120],
            ],
        }
    }
}

#[derive(Serialize, Deserialize)]
struct PaletteProfile<T> {
    version: u32,
    palette: T,
}

impl Palette {
    pub fn to_profile_json(&self) -> Result<Vec<u8>, ArtError> {
        self.validate_profile()?;
        Ok(serde_json::to_vec_pretty(&PaletteProfile {
            version: PALETTE_PROFILE_VERSION,
            palette: self,
        })?)
    }

    pub fn from_profile_json(bytes: &[u8]) -> Result<Self, ArtError> {
        if bytes.len() > MAX_PROFILE_BYTES {
            return Err(ArtError::ProfileLimit);
        }
        let profile: PaletteProfile<Self> = serde_json::from_slice(bytes)?;
        if profile.version != PALETTE_PROFILE_VERSION {
            return Err(ArtError::ProfileVersion(profile.version));
        }
        profile.palette.validate_profile()?;
        Ok(profile.palette)
    }

    fn validate_profile(&self) -> Result<(), ArtError> {
        if self.name.trim().is_empty()
            || self.name.len() > 128
            || !(1..=MAX_PALETTE_COLORS).contains(&self.colors.len())
        {
            return Err(ArtError::ProfileContents);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Style {
    Blackwork,
    FineLine,
    Tribal,
    Dotwork,
    Traditional,
    PixelArt,
    Grayscale,
    #[default]
    FullColor,
    HighContrast,
    Custom,
}

impl Style {
    pub const ALL: [Self; 10] = [
        Self::Blackwork,
        Self::FineLine,
        Self::Tribal,
        Self::Dotwork,
        Self::Traditional,
        Self::PixelArt,
        Self::Grayscale,
        Self::FullColor,
        Self::HighContrast,
        Self::Custom,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Blackwork => "Blackwork",
            Self::FineLine => "Fine Line",
            Self::Tribal => "Tribal",
            Self::Dotwork => "Dotwork",
            Self::Traditional => "Traditional",
            Self::PixelArt => "Pixel Art",
            Self::Grayscale => "Grayscale",
            Self::FullColor => "Full Color",
            Self::HighContrast => "High Contrast",
            Self::Custom => "Custom",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Filter {
    #[default]
    None,
    Threshold,
    Edges,
    Posterize,
    Outline,
    Simplify,
}

impl Filter {
    pub const ALL: [Self; 6] = [
        Self::None,
        Self::Threshold,
        Self::Edges,
        Self::Posterize,
        Self::Outline,
        Self::Simplify,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Threshold => "Threshold",
            Self::Edges => "Edge Extraction",
            Self::Posterize => "Posterization",
            Self::Outline => "Outline Extraction",
            Self::Simplify => "Vector-style Simplification",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct MaskStroke {
    pub x: f32,
    pub y: f32,
    pub radius: f32,
    pub erase: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Adjustments {
    pub style: Style,
    pub filter: Filter,
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
    pub gamma: f32,
    pub sharpness: f32,
    pub threshold: f32,
    pub invert: bool,
    pub remove_background: bool,
    pub mirror: bool,
    pub rotation: u8,
    pub crop: [f32; 4],
    pub resize: f32,
    pub mask: Vec<MaskStroke>,
}

impl Default for Adjustments {
    fn default() -> Self {
        Self {
            style: Style::FullColor,
            filter: Filter::None,
            brightness: 0.0,
            contrast: 0.0,
            saturation: 0.0,
            gamma: 1.0,
            sharpness: 0.0,
            threshold: 0.5,
            invert: false,
            remove_background: false,
            mirror: false,
            rotation: 0,
            crop: [0.0, 0.0, 1.0, 1.0],
            resize: 1.0,
            mask: Vec::new(),
        }
    }
}

fn bounded(value: f32, min: f32, max: f32, fallback: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        fallback
    }
}

/// Applies crop, clockwise rotation, horizontal mirroring, color and style adjustments, then
/// brush masks. A brush radius is relative to the shorter side of the final artwork frame.
/// Nonempty sources produce nonempty output, with no upscaling.
pub fn process(source: &RgbaImage, settings: &Adjustments, max_side: u32) -> RgbaImage {
    if source.width() == 0 || source.height() == 0 {
        return RgbaImage::new(0, 0);
    }
    let mut img = transform(source, settings, max_side.clamp(1, MAX_PROCESS_SIDE));
    if settings.remove_background {
        remove_background(&mut img);
    }
    adjust_colors(&mut img, settings);
    let sharpness = bounded(settings.sharpness, 0.0, 1.0, 0.0);
    if sharpness > 0.0 {
        img = sharpen(&img, sharpness);
    }
    let threshold = bounded(settings.threshold, 0.0, 1.0, 0.5);
    let threshold_byte = byte(threshold * 255.0);
    match settings.style {
        Style::Blackwork => stencil(&mut img, threshold_byte),
        Style::FineLine => img = edges(&img, 12.0 + 80.0 * threshold),
        Style::Tribal => {
            img = soften(&img, false);
            stencil(&mut img, byte(22.0 + 220.0 * threshold));
        }
        Style::Dotwork => img = dots(&img, threshold),
        Style::Traditional => {
            let ink = edges(&img, 80.0 + 125.0 * threshold);
            map_colors(&mut img, |rgb| {
                let gray = luma(rgb) as f32;
                rgb.map(|channel| poster_channel(byte(gray + (channel as f32 - gray) * 1.3), 5))
            });
            for (p, edge) in img.pixels_mut().zip(ink.pixels()) {
                let light = 1.0 - edge[3] as f32 / 255.0;
                for channel in &mut p.0[..3] {
                    *channel = byte(*channel as f32 * light);
                }
            }
        }
        Style::PixelArt => {
            let dimensions = img.dimensions();
            let side = dimensions.0.max(dimensions.1);
            if side > 64 {
                let factor = 64.0 / side as f32;
                let mut pixels = area_resize(
                    &img,
                    [0, 0, dimensions.0, dimensions.1],
                    [
                        (dimensions.0 as f32 * factor).round().max(1.0) as u32,
                        (dimensions.1 as f32 * factor).round().max(1.0) as u32,
                    ],
                );
                posterize(&mut pixels, 5);
                img = imageops::resize(
                    &pixels,
                    dimensions.0,
                    dimensions.1,
                    imageops::FilterType::Nearest,
                );
            } else {
                posterize(&mut img, 5);
            }
        }
        Style::Grayscale => map_colors(&mut img, |rgb| [luma(rgb); 3]),
        Style::HighContrast => map_colors(&mut img, |rgb| {
            [byte((luma(rgb) as f32 - threshold * 255.0) * 2.4 + 127.5); 3]
        }),
        Style::FullColor | Style::Custom => {}
    }

    match settings.filter {
        Filter::None => {}
        Filter::Threshold => stencil(&mut img, threshold_byte),
        Filter::Edges => img = edges(&img, 15.0 + 170.0 * threshold),
        Filter::Posterize => posterize(&mut img, 4),
        Filter::Outline => img = outline(&img, threshold_byte),
        Filter::Simplify => {
            img = soften(&img, true);
            posterize(&mut img, 4);
        }
    }
    apply_mask(&mut img, &settings.mask);
    img
}

fn transform(source: &RgbaImage, settings: &Adjustments, max_side: u32) -> RgbaImage {
    fn bounds(lo: f32, hi: f32, dimension: u32) -> (u32, u32) {
        let lo = bounded(lo, 0.0, 1.0, 0.0);
        let hi = bounded(hi, 0.0, 1.0, 1.0);
        let start = ((lo.min(hi) * dimension as f32).floor() as u32).min(dimension - 1);
        let end = ((lo.max(hi) * dimension as f32).ceil() as u32).clamp(start + 1, dimension);
        (start, end - start)
    }
    let [left, top, right, bottom] = settings.crop;
    let (x, width) = bounds(left, right, source.width());
    let (y, height) = bounds(top, bottom, source.height());
    let scale = (max_side as f32 / width.max(height) as f32).min(1.0)
        * bounded(settings.resize, 0.05, 1.0, 1.0);
    let output = [
        (width as f32 * scale).round().max(1.0) as u32,
        (height as f32 * scale).round().max(1.0) as u32,
    ];
    let mut img = if output == [width, height] {
        imageops::crop_imm(source, x, y, width, height).to_image()
    } else {
        area_resize(source, [x, y, width, height], output)
    };
    match settings.rotation % 4 {
        1 => img = imageops::rotate90(&img),
        2 => imageops::rotate180_in_place(&mut img),
        3 => img = imageops::rotate270(&img),
        _ => {}
    }
    if settings.mirror {
        imageops::flip_horizontal_in_place(&mut img);
    }
    img
}

pub(crate) fn area_resize(
    source: &RgbaImage,
    [left, top, width, height]: [u32; 4],
    [w, h]: [u32; 2],
) -> RgbaImage {
    let mut output = RgbaImage::new(w, h);
    let sx = width as f32 / w as f32;
    let sy = height as f32 / h as f32;
    let row = |y: usize, row: &mut [u8]| {
        let from_y = y as f32 * sy;
        let to_y = (y + 1) as f32 * sy;
        for (x, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let from_x = x as f32 * sx;
            let to_x = (x + 1) as f32 * sx;
            let mut rgb = [0.0; 3];
            let mut alpha = 0.0;
            // Average premultiplied samples so hidden RGB cannot fringe the image.
            for iy in from_y as u32..(to_y.ceil() as u32).min(height) {
                let wy = ((iy + 1) as f32).min(to_y) - (iy as f32).max(from_y);
                for ix in from_x as u32..(to_x.ceil() as u32).min(width) {
                    let wx = ((ix + 1) as f32).min(to_x) - (ix as f32).max(from_x);
                    let p = source.get_pixel(left + ix, top + iy).0;
                    let weight = wx * wy * p[3] as f32;
                    alpha += weight;
                    for c in 0..3 {
                        rgb[c] += weight * p[c] as f32;
                    }
                }
            }
            pixel[3] = byte(alpha / (sx * sy));
            if pixel[3] != 0 {
                for c in 0..3 {
                    pixel[c] = byte(rgb[c] / alpha);
                }
            }
        }
    };
    let stride = w as usize * 4;
    if u64::from(width) * u64::from(height) >= 512 * 512 {
        output
            .par_chunks_mut(stride)
            .enumerate()
            .for_each(|(y, line)| row(y, line));
    } else {
        output
            .chunks_exact_mut(stride)
            .enumerate()
            .for_each(|(y, line)| row(y, line));
    }
    output
}

fn byte(value: f32) -> u8 {
    value.round().clamp(0.0, 255.0) as u8
}

pub(crate) fn luma([r, g, b]: [u8; 3]) -> u8 {
    ((54 * u32::from(r) + 183 * u32::from(g) + 19 * u32::from(b) + 128) >> 8) as u8
}

fn rgb(pixel: &Rgba<u8>) -> [u8; 3] {
    [pixel[0], pixel[1], pixel[2]]
}

pub(crate) fn map_colors(img: &mut RgbaImage, mut map: impl FnMut([u8; 3]) -> [u8; 3]) {
    for pixel in img.pixels_mut().filter(|pixel| pixel[3] != 0) {
        let colors = map(rgb(pixel));
        pixel.0[..3].copy_from_slice(&colors);
    }
}

fn adjust_colors(img: &mut RgbaImage, settings: &Adjustments) {
    let brightness = bounded(settings.brightness, -1.0, 1.0, 0.0);
    let contrast = bounded(settings.contrast, -1.0, 1.0, 0.0);
    let saturation = bounded(settings.saturation, -1.0, 1.0, 0.0);
    let gamma = bounded(settings.gamma, 0.1, 4.0, 1.0);
    if brightness == 0.0 && contrast == 0.0 && saturation == 0.0 && gamma == 1.0 && !settings.invert
    {
        return;
    }
    let gain = if contrast < 0.0 {
        1.0 + contrast
    } else {
        1.0 + contrast * 3.0
    };
    let lut: [u8; 256] = std::array::from_fn(|i| {
        let value = ((i as f32 / 255.0 - 0.5) * gain + 0.5 + brightness).clamp(0.0, 1.0);
        byte(value.powf(gamma.recip()) * 255.0)
    });
    map_colors(img, |rgb| {
        let mut rgb = rgb.map(|channel| lut[channel as usize]);
        if saturation != 0.0 {
            let gray = luma(rgb) as f32;
            rgb = rgb.map(|channel| byte(gray + (channel as f32 - gray) * (1.0 + saturation)));
        }
        if settings.invert {
            rgb.map(|channel| 255 - channel)
        } else {
            rgb
        }
    });
}

fn remove_background(img: &mut RgbaImage) {
    let width = img.width() as usize;
    let height = img.height() as usize;
    let perimeter = (0..width)
        .chain((0..height).map(|y| y * width + width - 1))
        .chain((0..width).map(|x| (height - 1) * width + x))
        .chain((0..height).map(|y| y * width));
    let data: &mut [u8] = img;
    let mut bins = [(0_u32, [0_u8; 3]); 4096];
    let mut opaque = 0;
    for index in perimeter.clone() {
        let p = &data[index * 4..][..4];
        if p[3] >= 128 {
            let key = (usize::from(p[0] >> 4) << 8)
                | (usize::from(p[1] >> 4) << 4)
                | usize::from(p[2] >> 4);
            bins[key].0 += 1;
            bins[key].1 = [p[0], p[1], p[2]];
            opaque += 1;
        }
    }
    let (count, background) = bins
        .into_iter()
        .max_by_key(|bin| bin.0)
        .expect("fixed histogram");
    if count == 0 || count * 5 < opaque {
        return;
    }
    let mut seen = vec![false; width * height];
    let mut queue = VecDeque::new();
    let mut visit = |index: usize, queue: &mut VecDeque<usize>| {
        if seen[index] {
            return;
        }
        seen[index] = true;
        let pixel = &mut data[index * 4..][..4];
        let distance = background
            .iter()
            .zip(pixel.iter())
            .map(|(&a, &b)| {
                let diff = i32::from(a) - i32::from(b);
                diff * diff
            })
            .sum::<i32>();
        if pixel[3] == 0 || distance <= 32 * 32 * 3 {
            pixel.fill(0);
            queue.push_back(index);
        } else if distance < 50 * 50 * 3 {
            let opacity = (distance as f32 / 3.0).sqrt();
            pixel[3] = byte(pixel[3] as f32 * ((opacity - 32.0) / 18.0));
        }
    };
    for index in perimeter {
        visit(index, &mut queue);
    }
    while let Some(index) = queue.pop_front() {
        if index % width != 0 {
            visit(index - 1, &mut queue);
        }
        if index % width + 1 != width {
            visit(index + 1, &mut queue);
        }
        if index >= width {
            visit(index - width, &mut queue);
        }
        if index + width < width * height {
            visit(index + width, &mut queue);
        }
    }
}

fn sharpen(img: &RgbaImage, strength: f32) -> RgbaImage {
    let (w, h) = img.dimensions();
    RgbaImage::from_fn(w, h, |x, y| {
        let p = *img.get_pixel(x, y);
        if p[3] == 0 {
            return p;
        }
        let n = [
            img.get_pixel(x.saturating_sub(1), y),
            img.get_pixel((x + 1).min(w - 1), y),
            img.get_pixel(x, y.saturating_sub(1)),
            img.get_pixel(x, (y + 1).min(h - 1)),
        ];
        let mut out = p;
        for c in 0..3 {
            let center = p[c] as f32;
            let detail = n
                .iter()
                .map(|q| (center - q[c] as f32) * q[3] as f32)
                .sum::<f32>();
            out[c] = byte(center + strength * detail / 510.0);
        }
        out
    })
}

fn stencil(img: &mut RgbaImage, cutoff: u8) {
    for pixel in img.pixels_mut() {
        *pixel = if luma(rgb(pixel)) <= cutoff {
            Rgba([0, 0, 0, pixel[3]])
        } else {
            CLEAR
        };
    }
}

fn poster_channel(value: u8, levels: u16) -> u8 {
    let steps = levels - 1;
    let bin = (u16::from(value) * steps + 127) / 255;
    ((bin * 255 + steps / 2) / steps) as u8
}

fn posterize(img: &mut RgbaImage, levels: u16) {
    map_colors(img, |rgb| {
        rgb.map(|channel| poster_channel(channel, levels))
    });
}

fn soften(img: &RgbaImage, edge_aware: bool) -> RgbaImage {
    let (w, h) = img.dimensions();
    RgbaImage::from_fn(w, h, |x, y| {
        let center = *img.get_pixel(x, y);
        if center[3] == 0 {
            return center;
        }
        let mut sum = [0_u32; 3];
        let mut weight = 0;
        for ny in y.saturating_sub(1)..=(y + 1).min(h - 1) {
            for nx in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                let p = img.get_pixel(nx, ny);
                if edge_aware && (0..3).any(|c| center[c].abs_diff(p[c]) > 48) {
                    continue;
                }
                let a = u32::from(p[3]);
                weight += a;
                for c in 0..3 {
                    sum[c] += u32::from(p[c]) * a;
                }
            }
        }
        Rgba([
            (sum[0] / weight) as u8,
            (sum[1] / weight) as u8,
            (sum[2] / weight) as u8,
            center[3],
        ])
    })
}

fn edges(img: &RgbaImage, cutoff: f32) -> RgbaImage {
    let (w, h) = img.dimensions();
    // The alpha plane detects pale artwork boundaries; the ink plane detects internal edges.
    let planes: Vec<_> = img
        .pixels()
        .map(|p| {
            [
                u16::from(p[3]),
                u16::from(255 - luma(rgb(p))) * u16::from(p[3]) / 255,
            ]
        })
        .collect();
    RgbaImage::from_fn(w, h, |x, y| {
        let alpha = img.get_pixel(x, y)[3];
        if alpha == 0 {
            return CLEAR;
        }
        let a = x.saturating_sub(1) as usize;
        let b = x as usize;
        let c = (x + 1).min(w - 1) as usize;
        let top = y.saturating_sub(1) as usize * w as usize;
        let mid = y as usize * w as usize;
        let bot = (y + 1).min(h - 1) as usize * w as usize;
        let magnitude = |plane| {
            let p = |i: usize| i32::from(planes[i][plane]);
            let dx =
                p(top + c) + 2 * p(mid + c) + p(bot + c) - p(top + a) - 2 * p(mid + a) - p(bot + a);
            let dy =
                p(bot + a) + 2 * p(bot + b) + p(bot + c) - p(top + a) - 2 * p(top + b) - p(top + c);
            (dx.abs() + dy.abs()) as f32
        };
        Rgba([
            0,
            0,
            0,
            byte((magnitude(0).max(magnitude(1)) - cutoff) * 0.6).min(alpha),
        ])
    })
}

fn outline(img: &RgbaImage, threshold: u8) -> RgbaImage {
    let (w, h) = img.dimensions();
    let has_matte = img.pixels().any(|p| p[3] < 128);
    let foreground = |x, y| {
        let pixel = img.get_pixel(x, y);
        pixel[3] != 0 && (has_matte || luma(rgb(pixel)) <= threshold)
    };
    RgbaImage::from_fn(w, h, |x, y| {
        if foreground(x, y)
            && (x == 0
                || x + 1 == w
                || y == 0
                || y + 1 == h
                || !foreground(x - 1, y)
                || !foreground(x + 1, y)
                || !foreground(x, y - 1)
                || !foreground(x, y + 1))
        {
            Rgba([0, 0, 0, img.get_pixel(x, y)[3]])
        } else {
            CLEAR
        }
    })
}

fn dots(img: &RgbaImage, threshold: f32) -> RgbaImage {
    let (w, h) = img.dimensions();
    let size = (w.max(h) / 100).clamp(3, 10);
    let mut result = RgbaImage::new(w, h);
    for y0 in (0..h).step_by(size as usize) {
        for x0 in (0..w).step_by(size as usize) {
            let x1 = (x0 + size).min(w);
            let y1 = (y0 + size).min(h);
            let mut darkness = 0_u32;
            let mut alpha = 0_u32;
            for y in y0..y1 {
                for x in x0..x1 {
                    let p = img.get_pixel(x, y);
                    alpha += u32::from(p[3]);
                    darkness += u32::from(255 - luma(rgb(p))) * u32::from(p[3]);
                }
            }
            if darkness == 0 {
                continue;
            }
            let tone =
                (darkness as f32 / (alpha as f32 * 255.0) * (0.25 + 1.5 * threshold)).min(1.0);
            let radius = tone.sqrt() * (x1 - x0).min(y1 - y0) as f32 * 0.59;
            let cx = (x0 + x1 - 1) as f32 * 0.5;
            let cy = (y0 + y1 - 1) as f32 * 0.5;
            for y in y0..y1 {
                for x in x0..x1 {
                    let d = (x as f32 - cx).hypot(y as f32 - cy);
                    let a = (radius + 0.5 - d).clamp(0.0, 1.0) * img.get_pixel(x, y)[3] as f32;
                    result.put_pixel(x, y, Rgba([0, 0, 0, byte(a)]));
                }
            }
        }
    }
    result
}

fn apply_mask(img: &mut RgbaImage, mask: &[MaskStroke]) {
    let mask = &mask[mask.len().saturating_sub(MAX_MASK_STROKES)..];
    if !mask.iter().any(|stroke| stroke.erase) {
        return;
    }
    let (w, h) = img.dimensions();
    let stride = (w + 1) as usize;
    // Newest strokes win. Per row, the successor array skips pixels already decided by a
    // later stroke (including restores), so repeated large strokes do not rescan the image.
    let mut next: Vec<u16> = (0..h).flat_map(|_| 0..=w).map(|x| x as u16).collect();
    let mut remaining = w as usize * h as usize;
    for stroke in mask.iter().rev() {
        let x = bounded(stroke.x, 0.0, 1.0, -1.0);
        let y = bounded(stroke.y, 0.0, 1.0, -1.0);
        if x < 0.0 || y < 0.0 || !stroke.radius.is_finite() || stroke.radius <= 0.0 {
            continue;
        }
        let x = (x * (w - 1) as f32).round();
        let y = (y * (h - 1) as f32).round();
        let radius = stroke.radius.min(1.0) * w.min(h) as f32;
        let r2 = radius * radius;
        let bottom = ((y + radius).floor() as usize).min(h as usize - 1);
        for row in (y - radius).ceil().max(0.0) as usize..=bottom {
            let half = (r2 - (row as f32 - y).powi(2)).max(0.0).sqrt();
            let start = (x - half).ceil().max(0.0) as usize;
            let stop = ((x + half).floor() as usize).min(w as usize - 1);
            let parent = &mut next[row * stride..][..stride];
            let mut column = successor(parent, start);
            while column <= stop {
                if stroke.erase {
                    img.put_pixel(column as u32, row as u32, CLEAR);
                }
                let after = successor(parent, column + 1);
                parent[column] = after as u16;
                column = after;
                remaining -= 1;
            }
        }
        if remaining == 0 {
            break;
        }
    }
}

fn successor(parent: &mut [u16], mut index: usize) -> usize {
    while parent[index] as usize != index {
        parent[index] = parent[parent[index] as usize];
        index = parent[index] as usize;
    }
    index
}

pub(crate) static LINEAR_SRGB: LazyLock<[f32; 256]> = LazyLock::new(|| {
    std::array::from_fn(|index| {
        let v = index as f32 / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    })
});

type Lab = [f32; 3];

// sRGB -> linear light -> OKLab as specified by Björn Ottosson. Distance is Euclidean in OKLab.
fn oklab(rgb: [u8; 3]) -> Lab {
    let [r, g, b] = rgb.map(|byte| LINEAR_SRGB[byte as usize]);
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

const NEUTRAL_CHROMA_LIMIT: f32 = 0.045;
const CHROMA_AXIS_WEIGHT: f32 = 2.6;
const NEUTRAL_PENALTY_WEIGHT: f32 = 6.0;

struct PaletteNode {
    lab: Lab,
    chroma: f32,
    index: usize,
}

#[derive(Default)]
struct PaletteSearch {
    nodes: Vec<PaletteNode>,
    adaptive: bool,
}

impl PaletteSearch {
    fn build(&mut self, labs: impl Iterator<Item = Lab>, adaptive: bool) {
        self.adaptive = adaptive;
        self.nodes.clear();
        self.nodes
            .extend(labs.enumerate().map(|(index, lab)| PaletteNode {
                lab,
                chroma: if adaptive { 0.0 } else { lab[1].hypot(lab[2]) },
                index,
            }));
        if adaptive {
            self.nodes
                .sort_unstable_by(|a, b| a.lab[0].total_cmp(&b.lab[0]));
        }
    }

    // Sorted lightness gives an exact lower bound on ink distance. Stop
    // searching each half once even a perfect hue match cannot win.
    fn closest_inks<'a, const PAIR: bool>(
        &'a self,
        target: Lab,
    ) -> (&'a PaletteNode, &'a PaletteNode) {
        let (left, right) = self
            .nodes
            .split_at(self.nodes.partition_point(|p| p.lab[0] < target[0]));
        let mut first = (f32::INFINITY, &self.nodes[0]);
        let mut second = first;
        let mut consider = |node: &'a PaletteNode| {
            let dl = node.lab[0] - target[0];
            if dl * dl > if PAIR { second.0 } else { first.0 } {
                return false;
            }
            let d = adaptive::distance_sq(node.lab, target);
            if (d, node.index) < (first.0, first.1.index) {
                second = first;
                first = (d, node);
            } else if PAIR && (d, node.index) < (second.0, second.1.index) {
                second = (d, node);
            }
            true
        };
        for node in left.iter().rev() {
            if !consider(node) {
                break;
            }
        }
        for node in right {
            if !consider(node) {
                break;
            }
        }
        (first.1, second.1)
    }

    fn nearest(&self, target: Lab, chroma_weight: f32) -> &PaletteNode {
        if self.adaptive {
            return self.closest_inks::<false>(target).0;
        }
        let chroma = target[1].hypot(target[2]);
        let weight_sq = chroma_weight * chroma_weight;
        let mut best = (f32::INFINITY, &self.nodes[0]);
        for node in &self.nodes {
            let dl = target[0] - node.lab[0];
            let da = target[1] - node.lab[1];
            let db = target[2] - node.lab[2];
            let mut distance = dl * dl + weight_sq * (da * da + db * db);
            if chroma < NEUTRAL_CHROMA_LIMIT {
                let excess = (node.chroma - chroma).max(0.0);
                distance += NEUTRAL_PENALTY_WEIGHT * excess * excess;
            }
            if distance < best.0 {
                best = (distance, node);
            }
        }
        best.1
    }
}

/// Palette quantization dithering strategy.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DitherMode {
    #[default]
    None,
    OrderedBayer,
    FloydSteinberg,
}

const BAYER_2X2: [[u8; 2]; 2] = [[0, 2], [3, 1]];

/// Maps visible RGB to the closest palette entry in OKLab, preserving source alpha. The first
/// entry wins a color tie. An empty palette leaves the artwork unchanged. Dithering diffuses only
/// color error (not alpha), on alternating scan directions to reduce directional artifacts.
pub fn quantize(img: &RgbaImage, palette: &Palette, dither: bool) -> RgbaImage {
    let mode = if dither {
        DitherMode::FloydSteinberg
    } else {
        DitherMode::None
    };
    quantize_with_mode(img, palette, mode)
}

/// Maps visible RGB to the closest palette entry in OKLab using the specified [`DitherMode`].
pub fn quantize_with_mode(img: &RgbaImage, palette: &Palette, mode: DitherMode) -> RgbaImage {
    let colors = &palette.colors[..palette.colors.len().min(MAX_PALETTE_COLORS)];
    let mut result = img.clone();
    quantize_inks(&mut result, colors, mode, false);
    result
}

pub(crate) fn quantize_inks(
    result: &mut RgbaImage,
    colors: &[[u8; 3]],
    mode: DitherMode,
    adaptive: bool,
) {
    if colors.is_empty() || result.is_empty() {
        return;
    }
    if colors.len() == 1 {
        map_colors(result, |_| colors[0]);
        return;
    }
    let mut search = PaletteSearch::default();
    let space = if adaptive { adaptive::ink_space } else { oklab };
    search.build(colors.iter().copied().map(space), adaptive);
    match mode {
        DitherMode::FloydSteinberg => diffuse(result, colors, &search, space),
        DitherMode::OrderedBayer => ordered_bayer(result, colors, &search),
        DitherMode::None => {
            let map = |data: &mut [u8]| {
                let mut cache = [0_u64; 4096];
                for pixel in data
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .filter(|pixel| pixel[3] != 0)
                {
                    let rgb = [pixel[0], pixel[1], pixel[2]];
                    let key = u32::from_be_bytes([0, rgb[0], rgb[1], rgb[2]]);
                    let slot = (key.wrapping_mul(0x9E37_79B9) >> 20) as usize;
                    let entry = cache[slot].wrapping_sub(1);
                    let index = if cache[slot] != 0 && entry >> 16 == u64::from(key) {
                        entry as u16 as usize
                    } else {
                        let index = search.nearest(space(rgb), CHROMA_AXIS_WEIGHT).index;
                        cache[slot] = ((u64::from(key) << 16) | index as u64) + 1;
                        index
                    };
                    pixel[..3].copy_from_slice(&colors[index]);
                }
            };
            if result.len() >= 512 * 512 * 4 {
                result.par_chunks_mut(128 * 1024).for_each(map);
            } else if adaptive {
                adaptive::join_dots(result, colors, &search);
            } else {
                map(result);
            }
        }
    }
}

fn ordered_bayer(img: &mut RgbaImage, colors: &[[u8; 3]], search: &PaletteSearch) {
    let width = img.width() as usize;
    let stride = width * 4;
    let map_row = |y: usize, row: &mut [u8], cache: &mut [u64; 4096]| {
        let bayer_row = BAYER_2X2[y & 1];
        for (x, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            if pixel[3] == 0 {
                continue;
            }
            let bayer = bayer_row[x & 1];
            let key = (u64::from(bayer) << 24)
                | (u64::from(pixel[0]) << 16)
                | (u64::from(pixel[1]) << 8)
                | u64::from(pixel[2]);
            let slot = ((key.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 52) & 4095) as usize;
            let entry = cache[slot].wrapping_sub(1);
            let index = if cache[slot] != 0 && (entry >> 16) == key {
                entry as u16 as usize
            } else {
                let index = if search.adaptive {
                    // Interpolate the actual two nearest inks. A constant RGB offset
                    // would add speckles even to exactly reproducible flat colors.
                    let target = adaptive::ink_space([pixel[0], pixel[1], pixel[2]]);
                    let (a, b) = search.closest_inks::<true>(target);
                    let projection: f32 = (0..3)
                        .map(|i| (target[i] - a.lab[i]) * (b.lab[i] - a.lab[i]))
                        .sum();
                    let threshold = (f32::from(bayer) + 0.5) * 0.25;
                    if projection > threshold * adaptive::distance_sq(a.lab, b.lab) {
                        b.index
                    } else {
                        a.index
                    }
                } else {
                    let offset = ((bayer as f32 / 4.0) - 0.375) * 32.0;
                    let rgb = [
                        byte(f32::from(pixel[0]) + offset),
                        byte(f32::from(pixel[1]) + offset),
                        byte(f32::from(pixel[2]) + offset),
                    ];
                    search.nearest(oklab(rgb), CHROMA_AXIS_WEIGHT).index
                };
                cache[slot] = ((key << 16) | index as u64) + 1;
                index
            };
            pixel[..3].copy_from_slice(&colors[index]);
        }
    };
    if img.len() >= 512 * 512 * 4 {
        img.par_chunks_mut(stride)
            .enumerate()
            .for_each_init(|| [0_u64; 4096], |cache, (y, row)| map_row(y, row, cache));
    } else {
        let mut cache = [0_u64; 4096];
        for (y, row) in img.chunks_exact_mut(stride).enumerate() {
            map_row(y, row, &mut cache);
        }
    }
}

fn diffuse(
    img: &mut RgbaImage,
    colors: &[[u8; 3]],
    search: &PaletteSearch,
    space: fn([u8; 3]) -> Lab,
) {
    // Two-ink halftones need the full error to represent intermediate tones.
    // On a color sign, favor lightness and diffuse only a fraction of the error:
    // otherwise missing hues build up into bright speckles across flat areas.
    let (gain, chroma_weight) = if colors.len() == 2 {
        (1.0, CHROMA_AXIS_WEIGHT)
    } else {
        (0.18, 1.8)
    };
    let width = img.width() as usize;
    let mut current = vec![[0.0; 3]; width + 2];
    let mut next = vec![[0.0; 3]; width + 2];
    for (row, pixels) in img.chunks_exact_mut(width * 4).enumerate() {
        let reverse = row % 2 != 0;
        for step in 0..width {
            let x = if reverse { width - 1 - step } else { step };
            let p = &mut pixels[x * 4..][..4];
            if p[3] == 0 {
                continue;
            }
            let i = x + 1;
            let ahead = if reverse { i - 1 } else { i + 1 };
            let behind = if reverse { i + 1 } else { i - 1 };
            let original = space([p[0], p[1], p[2]]);
            let target = [
                (original[0] + current[i][0]).clamp(0.0, 1.0),
                (original[1] + current[i][1]).clamp(-0.4, 0.4),
                (original[2] + current[i][2]).clamp(-0.4, 0.4),
            ];
            let node = search.nearest(target, chroma_weight);
            let scale = gain * f32::from(p[3]) / (255.0 * 16.0);
            for (c, value) in target.into_iter().enumerate() {
                let error = (value - node.lab[c]) * scale;
                current[ahead][c] += error * 7.0;
                next[behind][c] += error * 3.0;
                next[i][c] += error * 5.0;
                next[ahead][c] += error;
            }
            p[..3].copy_from_slice(&colors[node.index]);
        }
        std::mem::swap(&mut current, &mut next);
        next.fill([0.0; 3]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_and_oversized_sources_without_pixel_payload() {
        assert!(matches!(
            decode(b"not an image"),
            Err(ArtError::Unsupported)
        ));
        assert!(matches!(
            decode(b"\x89PNG\r\n\x1a\n"),
            Err(ArtError::Raster(_))
        ));
        // A 5000 × 5000 BMP (valid header, no pixels) exceeds the independent area limit.
        let mut bmp = [0; 54];
        bmp[..2].copy_from_slice(b"BM");
        bmp[2..6].copy_from_slice(&75_000_054_u32.to_le_bytes());
        bmp[10..14].copy_from_slice(&54_u32.to_le_bytes());
        bmp[14..18].copy_from_slice(&40_u32.to_le_bytes());
        bmp[18..22].copy_from_slice(&5000_u32.to_le_bytes());
        bmp[22..26].copy_from_slice(&5000_u32.to_le_bytes());
        bmp[26..28].copy_from_slice(&1_u16.to_le_bytes());
        bmp[28..30].copy_from_slice(&24_u16.to_le_bytes());
        assert!(matches!(decode(&bmp), Err(ArtError::SourceLimit)));
    }

    #[test]
    fn svg_draws_gradients_and_returns_straight_alpha() {
        let rendered = decode(
            br##"<?xml version="1.0"?>
            <svg xmlns="http://www.w3.org/2000/svg" width="8" height="4">
              <defs><linearGradient id="g"><stop offset="0" stop-color="#ff0000" />
                <stop offset="1" style="stop-color: blue" /></linearGradient></defs>
              <rect x="1" y="1" width="6" height="2" style="fill:url(#g);opacity:0.5" />
            </svg>"##,
        )
        .unwrap();
        assert_eq!(rendered.dimensions(), (8, 4));
        assert_eq!(*rendered.get_pixel(0, 0), CLEAR);
        let red = rendered.get_pixel(1, 1);
        let blue = rendered.get_pixel(6, 1);
        assert!((126..=129).contains(&red[3]));
        assert!(red[0] > 220 && blue[2] > 220);
    }

    #[test]
    fn svg_rejects_resource_references_active_and_expanding_content() {
        for fragment in [
            r#"<image href="file:///private.png"/>"#,
            r#"<image href="data:image/png;base64,AAAA"/>"#,
            r#"<script/>"#,
            r#"<rect style="fill: url(https://example.org/a.svg#g)"/>"#,
            r##"<use href="#shape"/>"##,
            r#"<rect onload="anything"/>"#,
            r#"<style>@import 'other.svg';</style>"#,
            r#"<?xml-stylesheet type="text/css" href="unknown.css"?>"#,
        ] {
            let svg = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="4">{fragment}</svg>"#
            );
            assert!(
                matches!(decode(svg.as_bytes()), Err(ArtError::SvgContent)),
                "{fragment}"
            );
        }
        let dtd = br#"<!DOCTYPE svg [<!ENTITY x SYSTEM 'private.txt'>]><svg xmlns="http://www.w3.org/2000/svg">&x;</svg>"#;
        assert!(matches!(decode(dtd), Err(ArtError::SvgContent)));
        let huge = br#"<svg xmlns="http://www.w3.org/2000/svg" width="8193" height="8"><rect width="8" height="8"/></svg>"#;
        assert!(matches!(decode(huge), Err(ArtError::SvgLimit)));
        let malformed = br#"<svg xmlns="http://www.w3.org/2000/svg"><rect/></not-svg>"#;
        assert!(matches!(decode(malformed), Err(ArtError::Svg(_))));
    }

    #[test]
    fn svg_rejects_excessive_overdraw_on_a_valid_viewport() {
        let shapes = r#"<rect width="2048" height="2048" opacity=".5"/>"#.repeat(20);
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="2048" height="2048">{shapes}</svg>"#
        );
        assert!(matches!(decode(svg.as_bytes()), Err(ArtError::SvgLimit)));
    }

    #[test]
    fn outline_preserves_only_the_inside_boundary_of_a_pale_matte() {
        let img = RgbaImage::from_fn(5, 5, |x, y| {
            if (1..=3).contains(&x) && (1..=3).contains(&y) {
                Rgba([255, 255, 255, 127])
            } else {
                CLEAR
            }
        });
        let recipe = Adjustments {
            filter: Filter::Outline,
            ..Adjustments::default()
        };
        let result = process(&img, &recipe, 5);
        assert_eq!(*result.get_pixel(2, 2), CLEAR);
        assert_eq!(*result.get_pixel(1, 2), Rgba([0, 0, 0, 127]));
        assert_eq!(*result.get_pixel(0, 2), CLEAR);
    }

    #[test]
    fn cropping_and_mirroring_apply_in_documented_order() {
        let img = RgbaImage::from_fn(4, 2, |x, y| Rgba([(x + y * 4) as u8, 1, 2, 255]));
        let recipe = Adjustments {
            crop: [0.5, 0.0, 1.0, 1.0],
            mirror: true,
            rotation: 1,
            ..Adjustments::default()
        };
        let transformed = process(&img, &recipe, 8);
        assert_eq!(transformed.dimensions(), (2, 2));
        assert_eq!(
            transformed.pixels().map(|p| p[0]).collect::<Vec<_>>(),
            [2, 6, 3, 7]
        );
    }

    #[test]
    fn scaling_does_not_bleed_hidden_colors_or_fabricate_alpha() {
        let img = RgbaImage::from_fn(2, 1, |x, _| {
            if x == 0 {
                Rgba([220, 0, 0, 255])
            } else {
                Rgba([0, 0, 255, 0])
            }
        });
        assert_eq!(
            *process(&img, &Adjustments::default(), 1).get_pixel(0, 0),
            Rgba([220, 0, 0, 128])
        );
    }

    #[test]
    fn masks_restore_only_existing_opacity_and_respect_stroke_order() {
        let source = RgbaImage::from_fn(5, 5, |x, _| {
            Rgba([90, 40, 10, if x == 2 { 127 } else { 0 }])
        });
        let mask = vec![
            MaskStroke {
                x: 0.5,
                y: 0.5,
                radius: 0.6,
                erase: true,
            },
            MaskStroke {
                x: 0.5,
                y: 0.5,
                radius: 0.3,
                erase: false,
            },
        ];
        let recipe = Adjustments {
            mask,
            ..Adjustments::default()
        };
        let result = process(&source, &recipe, 5);
        assert_eq!(result.get_pixel(2, 2)[3], 127);
        assert_eq!(result.get_pixel(3, 2)[3], 0);
        assert_eq!(result.get_pixel(2, 0)[3], 0);
    }

    #[test]
    fn background_removal_does_not_clear_enclosed_matching_colors() {
        let white = Rgba([255, 255, 255, 255]);
        let black = Rgba([0, 0, 0, 255]);
        let img = RgbaImage::from_fn(7, 7, |x, y| {
            if ((x == 1 || x == 5) && (1..=5).contains(&y))
                || ((y == 1 || y == 5) && (1..=5).contains(&x))
            {
                black
            } else {
                white
            }
        });
        let result = process(
            &img,
            &Adjustments {
                remove_background: true,
                ..Adjustments::default()
            },
            7,
        );
        assert_eq!(*result.get_pixel(0, 0), CLEAR);
        assert_eq!(*result.get_pixel(1, 1), black);
        assert_eq!(*result.get_pixel(3, 3), white);
    }

    #[test]
    fn oklab_matches_reference_vectors_and_perceptual_distance() {
        for (rgb, expected) in [
            ([255, 0, 0], [0.627_955, 0.224_863, 0.125_846]),
            ([0, 255, 0], [0.866_440, -0.233_888, 0.179_498]),
            ([0, 0, 255], [0.452_014, -0.032_457, -0.311_528]),
        ] {
            for (actual, expected) in oklab(rgb).into_iter().zip(expected) {
                assert!((actual - expected).abs() < 0.000_01);
            }
        }
        // Euclidean encoded RGB would send 112 gray to black; perceptual lightness selects white.
        let palette = Palette {
            name: "Ink".into(),
            colors: vec![[0; 3], [255; 3]],
        };
        let img = RgbaImage::from_pixel(1, 1, Rgba([112, 112, 112, 87]));
        assert_eq!(
            *quantize(&img, &palette, false).get_pixel(0, 0),
            Rgba([255, 255, 255, 87])
        );
    }

    #[test]
    fn dithering_distributes_tone_without_modifying_a_transparent_gap() {
        let palette = Palette {
            name: "Ink".into(),
            colors: vec![[0; 3], [255; 3]],
        };
        let img = RgbaImage::from_fn(24, 8, |x, _| {
            if x == 12 {
                Rgba([20, 40, 90, 0])
            } else {
                Rgba([112, 112, 112, 255])
            }
        });
        let result = quantize(&img, &palette, true);
        let black = result.pixels().filter(|p| p.0 == [0, 0, 0, 255]).count();
        assert!((55..=105).contains(&black), "black dots: {black}");
        assert!(result.enumerate_pixels().all(|(x, y, p)| {
            if x == 12 {
                p == img.get_pixel(x, y)
            } else {
                p[3] == 255 && (rgb(p) == [0; 3] || rgb(p) == [255; 3])
            }
        }));
    }

    #[test]
    fn color_diffusion_keeps_flat_shadows_clean_but_mixes_boundary_tones() {
        let palette = Palette {
            name: "Sign".into(),
            colors: vec![[0; 3], [115; 3], [191; 3], [255; 3], [255, 133, 51]],
        };
        let flat = RgbaImage::from_pixel(32, 24, Rgba([126, 126, 126, 255]));
        let result = quantize(&flat, &palette, true);
        assert!(result.pixels().all(|p| p.0 == [115, 115, 115, 255]));

        let mid = RgbaImage::from_pixel(32, 24, Rgba([152, 152, 152, 255]));
        let result = quantize(&mid, &palette, true);
        assert!(result.pixels().any(|p| rgb(p) == [115; 3]));
        assert!(result.pixels().any(|p| rgb(p) == [191; 3]));
    }

    #[test]
    fn palette_profiles_reject_unknown_versions_and_invalid_colors() {
        let palette = Palette {
            name: "Warm ink".into(),
            colors: vec![[27, 8, 4], [143, 50, 39]],
        };
        assert_eq!(
            Palette::from_profile_json(&palette.to_profile_json().unwrap()).unwrap(),
            palette
        );
        assert!(matches!(
            Palette::from_profile_json(
                br#"{"version":2,"palette":{"name":"Warm ink","colors":[[0,0,0]]}}"#
            ),
            Err(ArtError::ProfileVersion(2))
        ));
        assert!(matches!(
            Palette::from_profile_json(
                br#"{"version":1,"palette":{"name":"Warm ink","colors":[]}}"#
            ),
            Err(ArtError::ProfileContents)
        ));
    }

    #[test]
    fn ordered_bayer_dithering_is_deterministic_and_uses_valid_palette_colors() {
        let palette = Palette::default();
        let img = RgbaImage::from_fn(24, 16, |x, y| {
            if x == 12 {
                Rgba([10, 20, 30, 0])
            } else {
                Rgba([(x * 10) as u8, (y * 15) as u8, 112, 255])
            }
        });
        let first = quantize_with_mode(&img, &palette, DitherMode::OrderedBayer);
        let second = quantize_with_mode(&img, &palette, DitherMode::OrderedBayer);
        assert_eq!(first, second);
        assert!(first.enumerate_pixels().all(|(x, y, p)| {
            if x == 12 {
                p == img.get_pixel(x, y)
            } else {
                p[3] == 255 && palette.colors.contains(&rgb(p))
            }
        }));

        // Mid-gray near the perceptual midpoint produces a periodic 2x2 Bayer pattern.
        let bw = Palette {
            name: "BW".into(),
            colors: vec![[0; 3], [255; 3]],
        };
        let gray = RgbaImage::from_pixel(4, 4, Rgba([108, 108, 108, 255]));
        let dithered = quantize_with_mode(&gray, &bw, DitherMode::OrderedBayer);
        let has_black = dithered.pixels().any(|p| p.0 == [0, 0, 0, 255]);
        let has_white = dithered.pixels().any(|p| p.0 == [255, 255, 255, 255]);
        assert!(has_black && has_white);
    }
}
