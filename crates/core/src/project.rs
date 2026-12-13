//! Portable projects and single-composition Tattoo Packs. Both use a v1 manifest
//! followed by its source assets; previews and plans are regenerated from those inputs.

use std::borrow::Cow;
use std::fs::File;
use std::io::{self, BufRead, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::Arc;

use image::RgbaImage;
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;
use thiserror::Error;

use crate::art::{Adjustments, Palette};
use crate::body::{Placement, View};
use crate::plan::{MAX_BRUSH_RADIUS, Quality};

const VERSION: u32 = 1;
const PROJECT_MAGIC: [u8; 8] = *b"WIPEINK\0";
const PACK_MAGIC: [u8; 8] = *b"WIPPACK\0";
const PNG_SIGNATURE: [u8; 8] = *b"\x89PNG\r\n\x1a\n";
const PNG_CHUNK_BYTES: usize = 64 * 1024;
const MAX_PNG_DATA_CHUNKS: usize = 4096;

pub const MAX_FILE_BYTES: u64 = 160 * 1024 * 1024;
pub const MAX_MANIFEST_BYTES: u32 = 4 * 1024 * 1024;
pub const MAX_PNG_BYTES: u32 = 96 * 1024 * 1024;
pub const MAX_IMAGE_SIDE: u32 = 8192;
pub const MAX_IMAGE_PIXELS: u64 = 24_000_000;
pub const MAX_TOTAL_PIXELS: u64 = 32 * 1024 * 1024;
pub const MAX_ASSETS: usize = 128;
pub const MAX_LAYERS: usize = 256;
pub const MAX_MASK_STROKES_PER_LAYER: usize = 4096;
pub const MAX_MASK_STROKES: usize = 32_768;
pub const MAX_PALETTE_COLORS: usize = 256;
pub const MAX_NAME_BYTES: usize = 512;

/// Artwork used for painting, planning and image export.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum Source {
    #[default]
    Selected,
    Flat,
    Mannequin,
}

#[derive(Clone, Debug)]
pub struct Project {
    pub title: String,
    pub assets: Vec<Asset>,
    pub layers: Vec<Layer>,
    pub selected: usize,
    pub source: Source,
    pub view: View,
    pub palette: Palette,
    pub quality: Quality,
    pub custom_radius: u8,
    pub dither: bool,
}

impl Default for Project {
    fn default() -> Self {
        Self {
            title: "Untitled design".to_owned(),
            assets: Vec::new(),
            layers: Vec::new(),
            selected: 0,
            source: Source::default(),
            view: View::default(),
            palette: Palette::default(),
            quality: Quality::default(),
            custom_radius: 3,
            dither: false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Asset {
    pub name: String,
    pub image: Arc<RgbaImage>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Layer {
    pub asset: usize,
    pub settings: Adjustments,
    pub placement: Placement,
    /// An empty override follows the original asset name.
    #[serde(default)]
    pub name: String,
    #[serde(default = "visible")]
    pub visible: bool,
    #[serde(default = "opaque")]
    pub opacity: f32,
    #[serde(default)]
    pub locked: bool,
}

fn visible() -> bool {
    true
}

fn opaque() -> f32 {
    1.0
}

impl Default for Layer {
    fn default() -> Self {
        Self {
            asset: 0,
            settings: Adjustments::default(),
            placement: Placement::default(),
            name: String::new(),
            visible: visible(),
            opacity: opaque(),
            locked: false,
        }
    }
}

#[derive(Debug, Error)]
pub enum ProjectError {
    #[error("project file I/O failed: {0}")]
    Io(#[source] io::Error),
    #[error("the project file ended before its contents were complete")]
    Truncated,
    #[error("not a WipeInk project or Tattoo Pack")]
    Signature,
    #[error("this file is a WipeInk {actual}, not a {expected}")]
    WrongKind {
        expected: &'static str,
        actual: &'static str,
    },
    #[error("file format version {0} is unsupported (this app reads version {VERSION})")]
    UnsupportedVersion(u32),
    #[error("invalid project: {0}")]
    Invalid(&'static str),
    #[error("project exceeds its limits: {0}")]
    Limit(&'static str),
    #[error("project data does not fit in available memory")]
    Memory(#[from] std::collections::TryReserveError),
    #[error("invalid project metadata: {0}")]
    Metadata(#[from] serde_json::Error),
    #[error("cannot decode embedded image: {0}")]
    Decode(#[source] png::DecodingError),
    #[error("cannot encode embedded image: {0}")]
    Encode(#[from] png::EncodingError),
}

impl From<io::Error> for ProjectError {
    fn from(error: io::Error) -> Self {
        if error.kind() == io::ErrorKind::UnexpectedEof {
            Self::Truncated
        } else {
            Self::Io(error)
        }
    }
}

impl From<png::DecodingError> for ProjectError {
    fn from(error: png::DecodingError) -> Self {
        match error {
            png::DecodingError::IoError(error) => Self::from(error),
            png::DecodingError::LimitsExceeded => {
                Self::Limit("PNG decoder exceeded its allocation budget")
            }
            error => Self::Decode(error),
        }
    }
}

/// Loads a project, regardless of its filename extension.
pub fn load(path: &Path) -> Result<Project, ProjectError> {
    read_file(path, PROJECT_MAGIC)
}

/// Atomically replaces a project after its new contents have been written and synced.
pub fn save(path: &Path, project: &Project) -> Result<(), ProjectError> {
    write_file(path, project, PROJECT_MAGIC)
}

/// Loads a Tattoo Pack containing one complete composition.
pub fn pack_load(path: &Path) -> Result<Project, ProjectError> {
    read_file(path, PACK_MAGIC)
}

/// Exports one complete composition as a Tattoo Pack without external file references.
pub fn pack_save(path: &Path, project: &Project) -> Result<(), ProjectError> {
    write_file(path, project, PACK_MAGIC)
}

// v1: magic[8], le_u32 version, le_u32 manifest length, manifest UTF-8 JSON, then
// (le_u32 compressed length, PNG bytes) in asset list order and nothing else.
// This is the first shipped format; version dispatch is before any JSON parsing.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Manifest<'a> {
    title: Cow<'a, str>,
    assets: Vec<Cow<'a, str>>,
    layers: Cow<'a, [Layer]>,
    #[serde(default)]
    selected: usize,
    #[serde(default)]
    source: Source,
    view: View,
    palette: Cow<'a, Palette>,
    quality: Quality,
    custom_radius: u8,
    dither: bool,
}

impl<'a> From<&'a Project> for Manifest<'a> {
    fn from(project: &'a Project) -> Self {
        Self {
            title: Cow::Borrowed(&project.title),
            assets: project
                .assets
                .iter()
                .map(|asset| Cow::Borrowed(asset.name.as_str()))
                .collect(),
            layers: Cow::Borrowed(&project.layers),
            selected: project.selected,
            source: project.source,
            view: project.view,
            palette: Cow::Borrowed(&project.palette),
            quality: project.quality,
            custom_radius: project.custom_radius,
            dither: project.dither,
        }
    }
}

impl Manifest<'_> {
    fn validate(&self) -> Result<(), ProjectError> {
        if self.assets.len() > MAX_ASSETS {
            return Err(ProjectError::Limit("more than 128 assets"));
        }
        if self.layers.len() > MAX_LAYERS {
            return Err(ProjectError::Limit("more than 256 layers"));
        }
        if self.selected > self.layers.len().saturating_sub(1) {
            return Err(ProjectError::Invalid("selected layer does not exist"));
        }
        if self.title.len() > MAX_NAME_BYTES
            || self.palette.name.len() > MAX_NAME_BYTES
            || self.assets.iter().any(|name| name.len() > MAX_NAME_BYTES)
            || self
                .layers
                .iter()
                .any(|layer| layer.name.len() > MAX_NAME_BYTES)
        {
            return Err(ProjectError::Limit("names must be at most 512 UTF-8 bytes"));
        }
        if self.palette.colors.len() > MAX_PALETTE_COLORS {
            return Err(ProjectError::Limit("more than 256 palette colors"));
        }
        if self.custom_radius > MAX_BRUSH_RADIUS {
            return Err(ProjectError::Invalid("custom brush radius exceeds 32"));
        }
        let mut strokes = 0;
        for layer in self.layers.iter() {
            if layer.asset >= self.assets.len() {
                return Err(ProjectError::Invalid("a layer refers to a missing asset"));
            }
            if !(0.0..=1.0).contains(&layer.opacity) {
                return Err(ProjectError::Invalid("invalid layer opacity"));
            }
            let placement = &layer.placement;
            if !placement.scale.is_finite()
                || placement.scale <= 0.0
                || !placement.rotation.is_finite()
                || !placement.offset.into_iter().all(f32::is_finite)
            {
                return Err(ProjectError::Invalid("invalid layer placement"));
            }
            let settings = &layer.settings;
            if !(-1.0..=1.0).contains(&settings.brightness)
                || !(-1.0..=1.0).contains(&settings.contrast)
                || !(-1.0..=1.0).contains(&settings.saturation)
                || !(0.1..=4.0).contains(&settings.gamma)
                || !(0.0..=1.0).contains(&settings.sharpness)
                || !(0.0..=1.0).contains(&settings.threshold)
                || !(0.05..=1.0).contains(&settings.resize)
                || settings.rotation > 3
                || !settings.crop.iter().all(|n| (0.0..=1.0).contains(n))
                || settings.crop[0] >= settings.crop[2]
                || settings.crop[1] >= settings.crop[3]
            {
                return Err(ProjectError::Invalid("invalid image adjustments or crop"));
            }
            if settings.mask.len() > MAX_MASK_STROKES_PER_LAYER {
                return Err(ProjectError::Limit(
                    "more than 4,096 mask strokes in a layer",
                ));
            }
            strokes += settings.mask.len();
            if strokes > MAX_MASK_STROKES {
                return Err(ProjectError::Limit(
                    "more than 32,768 mask strokes in total",
                ));
            }
            if settings.mask.iter().any(|stroke| {
                !(0.0..=1.0).contains(&stroke.x)
                    || !(0.0..=1.0).contains(&stroke.y)
                    || !(0.0..=1.0).contains(&stroke.radius)
                    || stroke.radius == 0.0
            }) {
                return Err(ProjectError::Invalid(
                    "invalid mask stroke coordinates or radius",
                ));
            }
        }
        Ok(())
    }
}

fn read_file(path: &Path, magic: [u8; 8]) -> Result<Project, ProjectError> {
    let file = File::open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(ProjectError::Invalid("not a regular file"));
    }
    let length = metadata.len();
    if length > MAX_FILE_BYTES {
        return Err(ProjectError::Limit("file size exceeds 160 MiB"));
    }
    let mut input = BufReader::new(file);
    let mut found = [0; 8];
    input.read_exact(&mut found)?;
    if found != magic {
        return Err(match found {
            PACK_MAGIC => ProjectError::WrongKind {
                expected: "project",
                actual: "Tattoo Pack",
            },
            PROJECT_MAGIC => ProjectError::WrongKind {
                expected: "Tattoo Pack",
                actual: "project",
            },
            _ => ProjectError::Signature,
        });
    }
    let version = read_u32(&mut input)?;
    if version != VERSION {
        return Err(ProjectError::UnsupportedVersion(version));
    }
    let manifest = {
        let (_, size) = record(
            &mut input,
            length,
            MAX_MANIFEST_BYTES,
            "metadata exceeds 4 MiB",
        )?;
        let mut json = zeroed(size as usize)?;
        input.read_exact(&mut json)?;
        serde_json::from_slice::<Manifest<'_>>(&json)?
    };
    manifest.validate()?;
    let mut assets = Vec::with_capacity(manifest.assets.len());
    let mut total_pixels = 0;
    for name in manifest.assets {
        let (start, size) = record(&mut input, length, MAX_PNG_BYTES, "a PNG exceeds 96 MiB")?;
        let image = read_png(&mut input, start, size, &mut total_pixels)?;
        assets.push(Asset {
            name: name.into_owned(),
            image: Arc::new(image),
        });
    }
    if !input.fill_buf()?.is_empty() {
        return Err(ProjectError::Invalid(
            "unexpected data after the last asset",
        ));
    }
    Ok(Project {
        title: manifest.title.into_owned(),
        assets,
        layers: manifest.layers.into_owned(),
        selected: manifest.selected,
        source: manifest.source,
        view: manifest.view,
        palette: manifest.palette.into_owned(),
        quality: manifest.quality,
        custom_radius: manifest.custom_radius,
        dither: manifest.dither,
    })
}

fn read_u32(input: &mut impl Read) -> Result<u32, ProjectError> {
    let mut bytes = [0; 4];
    input.read_exact(&mut bytes)?;
    Ok(u32::from_le_bytes(bytes))
}

fn record(
    input: &mut (impl Read + Seek),
    file_len: u64,
    ceiling: u32,
    limit: &'static str,
) -> Result<(u64, u64), ProjectError> {
    let size = read_u32(input)?;
    if size > ceiling {
        return Err(ProjectError::Limit(limit));
    }
    let start = input.stream_position()?;
    if start + u64::from(size) > file_len {
        return Err(ProjectError::Truncated);
    }
    Ok((start, u64::from(size)))
}

fn validate_dimensions(width: u32, height: u32, total: &mut u64) -> Result<usize, ProjectError> {
    if width == 0 || height == 0 {
        return Err(ProjectError::Invalid("embedded images cannot be empty"));
    }
    let pixels = u64::from(width) * u64::from(height);
    if width > MAX_IMAGE_SIDE || height > MAX_IMAGE_SIDE || pixels > MAX_IMAGE_PIXELS {
        return Err(ProjectError::Limit(
            "each image must fit within 8,192 pixels per side and 24,000,000 pixels total",
        ));
    }
    if *total + pixels > MAX_TOTAL_PIXELS {
        return Err(ProjectError::Limit(
            "all images together exceed 33,554,432 pixels",
        ));
    }
    *total += pixels;
    Ok((pixels * 4) as usize)
}

fn zeroed(size: usize) -> Result<Vec<u8>, ProjectError> {
    let mut data = Vec::new();
    data.try_reserve_exact(size)?;
    data.resize(size, 0);
    Ok(data)
}

fn read_png(
    input: &mut (impl BufRead + Seek),
    start: u64,
    size: u64,
    total_pixels: &mut u64,
) -> Result<RgbaImage, ProjectError> {
    let mut section = Section {
        input,
        start,
        position: 0,
        size,
    };
    // Native RGBA PNGs cannot contain compressed profiles, text, animations, or
    // private/unknown chunks. Check structure and pixel budgets before inflating.
    let mut header = [0; 29];
    section.read_exact(&mut header)?;
    if header[..8] != PNG_SIGNATURE
        || header[8..16] != *b"\0\0\0\x0dIHDR"
        || header[24..] != [8, 6, 0, 0, 0]
    {
        return Err(ProjectError::Invalid("expected a static RGBA8 PNG"));
    }
    let width = u32::from_be_bytes(header[16..20].try_into().unwrap());
    let height = u32::from_be_bytes(header[20..24].try_into().unwrap());
    let output_size = validate_dimensions(width, height, total_pixels)?;
    section.seek_relative_checked(4)?; // IHDR CRC, verified below by the decoder.
    let mut data_chunks = 0;
    loop {
        let mut chunk = [0; 8];
        section.read_exact(&mut chunk)?;
        let size = u32::from_be_bytes(chunk[..4].try_into().unwrap());
        match &chunk[4..] {
            b"IDAT" => {
                data_chunks += 1;
                if data_chunks > MAX_PNG_DATA_CHUNKS {
                    return Err(ProjectError::Limit("too many PNG data chunks"));
                }
                section.seek_relative_checked(u64::from(size) + 4)?;
            }
            b"IEND" if size == 0 && data_chunks > 0 => {
                match (section.size - section.position).cmp(&4) {
                    std::cmp::Ordering::Less => return Err(ProjectError::Truncated),
                    std::cmp::Ordering::Greater => {
                        return Err(ProjectError::Invalid("unexpected data at the end of a PNG"));
                    }
                    std::cmp::Ordering::Equal => break,
                }
            }
            _ => return Err(ProjectError::Invalid("unexpected chunk in embedded PNG")),
        }
    }
    section.rewind()?;
    let mut decoder = png::Decoder::new_with_limits(&mut section, png::Limits { bytes: 16 << 20 });
    decoder.ignore_checksums(false);
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    let info = decoder.read_header_info()?;
    if info.size() != (width, height)
        || info.color_type != png::ColorType::Rgba
        || info.bit_depth != png::BitDepth::Eight
        || info.interlaced
    {
        return Err(ProjectError::Invalid(
            "embedded image changed while reading",
        ));
    }
    let mut decoder = decoder.read_info()?;
    let mut output = zeroed(output_size)?;
    decoder.next_frame(&mut output)?;
    decoder.finish()?;
    drop(decoder);
    if section.position != section.size {
        return Err(ProjectError::Invalid("unexpected data at the end of a PNG"));
    }
    RgbaImage::from_raw(width, height, output)
        .ok_or(ProjectError::Invalid("invalid decoded image dimensions"))
}

// An embedded codec can neither read nor seek beyond its declared record.
struct Section<'a, R> {
    input: &'a mut R,
    start: u64,
    position: u64,
    size: u64,
}

impl<R: Seek> Section<'_, R> {
    fn seek_relative_checked(&mut self, distance: u64) -> Result<(), ProjectError> {
        let next = self.position + distance;
        if next > self.size {
            return Err(ProjectError::Truncated);
        }
        self.input.seek_relative(distance as i64)?;
        self.position = next;
        Ok(())
    }
}

impl<R: Read> Read for Section<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let limit = buf.len().min((self.size - self.position) as usize);
        let count = self.input.read(&mut buf[..limit])?;
        self.position += count as u64;
        Ok(count)
    }
}

impl<R: BufRead> BufRead for Section<'_, R> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        let limit = (self.size - self.position) as usize;
        let buf = self.input.fill_buf()?;
        Ok(&buf[..buf.len().min(limit)])
    }

    fn consume(&mut self, amount: usize) {
        let amount = amount.min((self.size - self.position) as usize);
        self.input.consume(amount);
        self.position += amount as u64;
    }
}

impl<R: Seek> Seek for Section<'_, R> {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        let pos = match from {
            SeekFrom::Start(pos) => Some(pos),
            SeekFrom::Current(delta) => self.position.checked_add_signed(delta),
            SeekFrom::End(delta) => self.size.checked_add_signed(delta),
        };
        let pos = pos.filter(|&pos| pos <= self.size).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "seek outside PNG record")
        })?;
        self.input.seek(SeekFrom::Start(self.start + pos))?;
        self.position = pos;
        Ok(pos)
    }
}

fn write_file(path: &Path, project: &Project, magic: [u8; 8]) -> Result<(), ProjectError> {
    if project.assets.len() > MAX_ASSETS {
        return Err(ProjectError::Limit("more than 128 assets"));
    }
    let manifest = Manifest::from(project);
    manifest.validate()?;
    let mut pixels = 0;
    for asset in &project.assets {
        validate_dimensions(asset.image.width(), asset.image.height(), &mut pixels)?;
    }
    let parent = path
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut temp = NamedTempFile::with_prefix_in(".wipeink-", parent)?;
    {
        let mut output = BufWriter::with_capacity(PNG_CHUNK_BYTES, temp.as_file_mut());
        output.write_all(&magic)?;
        output.write_all(&VERSION.to_le_bytes())?;
        write_record(
            &mut output,
            MAX_MANIFEST_BYTES,
            "metadata exceeds 4 MiB",
            |output| {
                serde_json::to_writer(output, &manifest)?;
                Ok(())
            },
        )?;
        for asset in &project.assets {
            write_record(
                &mut output,
                MAX_PNG_BYTES,
                "a PNG exceeds 96 MiB",
                |output| write_png(output, &asset.image),
            )?;
        }
        output.flush()?;
    }
    temp.as_file().sync_all()?;
    // Same-directory persist replaces the destination atomically, including on
    // Windows; do not remove the destination first or write to it in place.
    temp.persist(path).map_err(|error| error.error)?;
    Ok(())
}

fn write_png(output: &mut impl Write, image: &RgbaImage) -> Result<(), ProjectError> {
    let mut encoder = png::Encoder::new(output, image.width(), image.height());
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header()?;
    let mut stream = writer.stream_writer_with_size(PNG_CHUNK_BYTES)?;
    let pixel_bytes = image.width() as usize * image.height() as usize * 4;
    stream.write_all(&image.as_raw()[..pixel_bytes])?;
    stream.finish()?;
    writer.finish()?;
    Ok(())
}

fn write_record<W: Write + Seek>(
    output: &mut W,
    ceiling: u32,
    limit: &'static str,
    write: impl FnOnce(&mut LimitedWriter<'_, W>) -> Result<(), ProjectError>,
) -> Result<(), ProjectError> {
    let header = output.stream_position()?;
    let start = header + 4;
    let capacity = MAX_FILE_BYTES
        .checked_sub(start)
        .ok_or(ProjectError::Limit("file size exceeds 160 MiB"))?;
    output.write_all(&[0; 4])?;
    let allowed = capacity.min(u64::from(ceiling));
    let mut writer = LimitedWriter {
        output,
        remaining: allowed,
        exceeded: false,
    };
    let result = write(&mut writer);
    if writer.exceeded {
        return Err(ProjectError::Limit(if capacity < u64::from(ceiling) {
            "file size exceeds 160 MiB"
        } else {
            limit
        }));
    }
    result?;
    let written = (allowed - writer.remaining) as u32;
    output.seek(SeekFrom::Start(header))?;
    output.write_all(&written.to_le_bytes())?;
    output.seek(SeekFrom::Start(start + u64::from(written)))?;
    Ok(())
}

struct LimitedWriter<'a, W> {
    output: &'a mut W,
    remaining: u64,
    exceeded: bool,
}

impl<W: Write> Write for LimitedWriter<'_, W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.len() as u64 > self.remaining {
            self.exceeded = true;
            return Err(io::Error::other("encoded content exceeds its limit"));
        }
        let count = self.output.write(buf)?;
        self.remaining -= count as u64;
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.output.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::art::MaskStroke;
    use crate::body::{Mode, Region};
    use std::fs;

    fn example() -> Project {
        let image = RgbaImage::from_raw(2, 1, vec![192, 17, 33, 0, 62, 33, 95, 190]).unwrap();
        Project {
            title: "Ink • 雨".to_owned(),
            assets: vec![Asset {
                name: "../illustration.png".to_owned(),
                image: Arc::new(image),
            }],
            layers: vec![
                Layer {
                    asset: 0,
                    settings: Adjustments {
                        contrast: -0.5,
                        gamma: 2.0,
                        crop: [0.0, 0.1, 0.9, 1.0],
                        rotation: 3,
                        mask: vec![MaskStroke {
                            x: 0.5,
                            y: 0.75,
                            radius: 0.2,
                            erase: true,
                        }],
                        ..Adjustments::default()
                    },
                    placement: Placement {
                        region: Region::Chest,
                        mode: Mode::Tile,
                        mirror: true,
                        scale: 0.6,
                        rotation: -42.0,
                        offset: [0.1, -0.25],
                    },
                    name: "Надпись".into(),
                    visible: false,
                    opacity: 0.35,
                    locked: true,
                },
                Layer::default(),
            ],
            selected: 1,
            source: Source::Flat,
            view: View::Left,
            palette: Palette {
                name: "Contrast".to_owned(),
                colors: vec![[38, 19, 51], [210, 80, 14]],
            },
            quality: Quality::Custom,
            custom_radius: 0,
            dither: true,
        }
    }

    #[test]
    fn project_and_pack_preserve_source_pixels_settings_and_order() {
        let dir = tempfile::tempdir().unwrap();
        let mut design = example();
        design.assets.push(Asset {
            name: "accent".to_owned(),
            image: Arc::new(RgbaImage::from_pixel(1, 2, image::Rgba([1, 203, 47, 255]))),
        });
        design.layers[1].asset = 1;
        let project_path = dir.path().join("design.wipeink");
        let pack_path = dir.path().join("share.wipeinkpack");
        save(&project_path, &design).unwrap();
        pack_save(&pack_path, &design).unwrap();
        assert!(matches!(
            load(&pack_path),
            Err(ProjectError::WrongKind { .. })
        ));
        assert!(matches!(
            pack_load(&project_path),
            Err(ProjectError::WrongKind { .. })
        ));
        for reopened in [load(&project_path).unwrap(), pack_load(&pack_path).unwrap()] {
            assert_eq!(reopened.title, design.title);
            assert_eq!(reopened.assets.len(), design.assets.len());
            for (saved, original) in reopened.assets.iter().zip(&design.assets) {
                assert_eq!(saved.name, original.name);
                assert_eq!(saved.image, original.image);
            }
            assert_eq!(reopened.layers, design.layers);
            assert_eq!(reopened.selected, design.selected);
            assert_eq!(reopened.source, design.source);
            assert_eq!(reopened.view, design.view);
            assert_eq!(reopened.palette, design.palette);
            assert_eq!(reopened.quality, design.quality);
            assert_eq!(reopened.custom_radius, design.custom_radius);
            assert_eq!(reopened.dither, design.dither);
        }
    }

    #[test]
    fn legacy_manifest_defaults_to_first_sketch_and_rejects_missing_selection() {
        let design = example();
        let mut metadata = serde_json::to_value(Manifest::from(&design)).unwrap();
        let fields = metadata.as_object_mut().unwrap();
        fields.remove("source");
        fields.remove("selected");
        let layer = fields.get_mut("layers").unwrap()[0]
            .as_object_mut()
            .unwrap();
        for field in ["name", "visible", "locked", "opacity"] {
            layer.remove(field);
        }
        let mut legacy: Manifest<'_> = serde_json::from_value(metadata).unwrap();
        legacy.validate().unwrap();
        assert_eq!(
            legacy.layers[0],
            Layer {
                placement: design.layers[0].placement.clone(),
                settings: design.layers[0].settings.clone(),
                ..Layer::default()
            }
        );
        assert_eq!(legacy.source, Source::Selected);
        assert_eq!(legacy.selected, 0);
        legacy.selected = legacy.layers.len();
        assert!(matches!(legacy.validate(), Err(ProjectError::Invalid(_))));
    }

    #[test]
    fn layer_limits_apply_even_to_hidden_layers() {
        let mut design = example();
        for invalid in [f32::NAN, -0.1, 1.2] {
            design.layers[0].opacity = invalid;
            assert!(matches!(
                Manifest::from(&design).validate(),
                Err(ProjectError::Invalid(_))
            ));
        }
        design.layers[0].opacity = 0.0;
        design.layers[0].name = "я".repeat(MAX_NAME_BYTES / 2);
        Manifest::from(&design).validate().unwrap();
        design.layers[0].name.push('!');
        assert!(matches!(
            Manifest::from(&design).validate(),
            Err(ProjectError::Limit(_))
        ));
    }

    #[test]
    fn overwrite_does_not_destroy_a_valid_project_when_new_data_is_invalid() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("overwrite.wipeink");
        let mut design = example();
        save(&path, &design).unwrap();
        let previous = fs::read(&path).unwrap();
        let old_index = design.layers[1].asset;
        design.layers[1].asset = 10;
        assert!(matches!(
            save(&path, &design),
            Err(ProjectError::Invalid(_))
        ));
        assert_eq!(fs::read(&path).unwrap(), previous);
        design.layers[1].asset = old_index;
        design.title = "Replacement".to_owned();
        save(&path, &design).unwrap();
        assert_eq!(load(&path).unwrap().title, "Replacement");
    }

    #[test]
    fn validates_version_lengths_references_and_end_of_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("invalid.wipeink");
        save(&path, &example()).unwrap();
        let valid = fs::read(&path).unwrap();
        let png_length_offset = 16 + u32::from_le_bytes(valid[12..16].try_into().unwrap()) as usize;

        let mut data = valid.clone();
        data[8..12].copy_from_slice(&2_u32.to_le_bytes());
        fs::write(&path, &data).unwrap();
        assert!(matches!(
            load(&path),
            Err(ProjectError::UnsupportedVersion(2))
        ));

        data.copy_from_slice(&valid);
        data[12..16].copy_from_slice(&(MAX_MANIFEST_BYTES + 1).to_le_bytes());
        fs::write(&path, &data).unwrap();
        assert!(matches!(load(&path), Err(ProjectError::Limit(_))));

        data.copy_from_slice(&valid);
        data[16] = b'[';
        fs::write(&path, &data).unwrap();
        assert!(matches!(load(&path), Err(ProjectError::Metadata(_))));

        data.copy_from_slice(&valid);
        let asset_index = data
            .windows(9)
            .position(|bytes| bytes == b"\"asset\":0")
            .unwrap()
            + 8;
        data[asset_index] = b'9';
        fs::write(&path, &data).unwrap();
        assert!(matches!(load(&path), Err(ProjectError::Invalid(_))));

        data.copy_from_slice(&valid);
        data[png_length_offset..png_length_offset + 4]
            .copy_from_slice(&(MAX_PNG_BYTES + 1).to_le_bytes());
        fs::write(&path, &data).unwrap();
        assert!(matches!(load(&path), Err(ProjectError::Limit(_))));

        for length in [2, 12, 17, valid.len() - 1] {
            fs::write(&path, &valid[..length]).unwrap();
            assert!(matches!(load(&path), Err(ProjectError::Truncated)));
        }
        data = valid;
        data.push(0);
        fs::write(&path, &data).unwrap();
        assert!(matches!(load(&path), Err(ProjectError::Invalid(_))));
    }

    #[test]
    fn rejects_oversized_animated_or_corrupted_embedded_images() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("unsafe-image.wipeink");
        save(&path, &example()).unwrap();
        let valid = fs::read(&path).unwrap();
        let png = 20 + u32::from_le_bytes(valid[12..16].try_into().unwrap()) as usize;

        let mut data = valid.clone();
        data[png + 16..png + 20].copy_from_slice(&(MAX_IMAGE_SIDE + 1).to_be_bytes());
        fs::write(&path, &data).unwrap();
        assert!(matches!(load(&path), Err(ProjectError::Limit(_))));

        data[png + 16..png + 20].copy_from_slice(&MAX_IMAGE_SIDE.to_be_bytes());
        data[png + 20..png + 24].copy_from_slice(&MAX_IMAGE_SIDE.to_be_bytes());
        fs::write(&path, &data).unwrap();
        assert!(matches!(load(&path), Err(ProjectError::Limit(_))));

        data.copy_from_slice(&valid);
        data[png + 37..png + 41].copy_from_slice(b"acTL");
        fs::write(&path, &data).unwrap();
        assert!(matches!(load(&path), Err(ProjectError::Invalid(_))));

        data.copy_from_slice(&valid);
        *data.last_mut().unwrap() ^= 1;
        fs::write(&path, &data).unwrap();
        assert!(matches!(load(&path), Err(ProjectError::Decode(_))));

        data.copy_from_slice(&valid);
        data.pop();
        let length = data.len() - png;
        data[png - 4..png].copy_from_slice(&(length as u32).to_le_bytes());
        fs::write(&path, &data).unwrap();
        assert!(matches!(load(&path), Err(ProjectError::Truncated)));
    }
}
