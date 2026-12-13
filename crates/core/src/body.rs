//! Fixed-pose study mannequin with independent, curved charts for visible anatomy.
//!
//! Each view owns its silhouette and depth order. A chart measures height along
//! the canvas and uses a curved cross-section across the part, not game UVs or
//! a 3D unwrap. Ink stops at region seams and occluders; it does not wrap to a
//! neighboring part or carry across views.

use std::array;
use std::sync::LazyLock;

use image::{GrayImage, Luma, Rgba, RgbaImage};
use serde::{Deserialize, Serialize};

pub const WIDTH: u32 = 360;
pub const HEIGHT: u32 = 480;

const PIXEL_COUNT: usize = WIDTH as usize * HEIGHT as usize;
const SAFE_MARGIN: i32 = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum View {
    #[default]
    Front,
    Rear,
    /// Looking at the mannequin's left side.
    Left,
    /// Looking at the mannequin's right side.
    Right,
}

impl View {
    pub const ALL: [Self; 4] = [Self::Front, Self::Rear, Self::Left, Self::Right];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Front => "Front",
            Self::Rear => "Rear",
            Self::Left => "Left",
            Self::Right => "Right",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum Region {
    Head,
    Neck,
    #[default]
    Chest,
    Abdomen,
    UpperBack,
    LowerBack,
    LeftFlank,
    RightFlank,
    Hips,
    LeftShoulder,
    RightShoulder,
    LeftUpperArm,
    RightUpperArm,
    LeftForearm,
    RightForearm,
    LeftHand,
    RightHand,
    LeftThigh,
    RightThigh,
    LeftCalf,
    RightCalf,
    LeftFoot,
    RightFoot,
}

const REGION_COUNT: usize = Region::ALL.len();

impl Region {
    pub const ALL: [Self; 23] = [
        Self::Head,
        Self::Neck,
        Self::Chest,
        Self::Abdomen,
        Self::UpperBack,
        Self::LowerBack,
        Self::LeftFlank,
        Self::RightFlank,
        Self::Hips,
        Self::LeftShoulder,
        Self::RightShoulder,
        Self::LeftUpperArm,
        Self::RightUpperArm,
        Self::LeftForearm,
        Self::RightForearm,
        Self::LeftHand,
        Self::RightHand,
        Self::LeftThigh,
        Self::RightThigh,
        Self::LeftCalf,
        Self::RightCalf,
        Self::LeftFoot,
        Self::RightFoot,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Head => "Head",
            Self::Neck => "Neck",
            Self::Chest => "Chest",
            Self::Abdomen => "Abdomen",
            Self::UpperBack => "Upper Back",
            Self::LowerBack => "Lower Back",
            Self::LeftFlank => "Left Flank",
            Self::RightFlank => "Right Flank",
            Self::Hips => "Hips",
            Self::LeftShoulder => "Left Shoulder",
            Self::RightShoulder => "Right Shoulder",
            Self::LeftUpperArm => "Left Upper Arm",
            Self::RightUpperArm => "Right Upper Arm",
            Self::LeftForearm => "Left Forearm",
            Self::RightForearm => "Right Forearm",
            Self::LeftHand => "Left Hand",
            Self::RightHand => "Right Hand",
            Self::LeftThigh => "Left Thigh",
            Self::RightThigh => "Right Thigh",
            Self::LeftCalf => "Left Calf",
            Self::RightCalf => "Right Calf",
            Self::LeftFoot => "Left Foot",
            Self::RightFoot => "Right Foot",
        }
    }

    pub fn visible_in(self, view: View) -> bool {
        pieces(view)
            .iter()
            .any(|piece| piece.bands.iter().any(|&(_, region)| region == self))
    }

    /// Returns the anatomically mirrored region across the left-right midline.
    pub const fn mirrored(self) -> Self {
        match self {
            Self::Head => Self::Head,
            Self::Neck => Self::Neck,
            Self::Chest => Self::Chest,
            Self::Abdomen => Self::Abdomen,
            Self::UpperBack => Self::UpperBack,
            Self::LowerBack => Self::LowerBack,
            Self::Hips => Self::Hips,
            Self::LeftFlank => Self::RightFlank,
            Self::RightFlank => Self::LeftFlank,
            Self::LeftShoulder => Self::RightShoulder,
            Self::RightShoulder => Self::LeftShoulder,
            Self::LeftUpperArm => Self::RightUpperArm,
            Self::RightUpperArm => Self::LeftUpperArm,
            Self::LeftForearm => Self::RightForearm,
            Self::RightForearm => Self::LeftForearm,
            Self::LeftHand => Self::RightHand,
            Self::RightHand => Self::LeftHand,
            Self::LeftThigh => Self::RightThigh,
            Self::RightThigh => Self::LeftThigh,
            Self::LeftCalf => Self::RightCalf,
            Self::RightCalf => Self::LeftCalf,
            Self::LeftFoot => Self::RightFoot,
            Self::RightFoot => Self::LeftFoot,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    /// Contain the art in an inset visible area, clipping edits to that inset.
    #[default]
    Fit,
    /// Cover the visible chart at unit scale and zero offset, clipping to its mask.
    Fill,
    /// Repeat edge-to-edge within the visible mask.
    Tile,
    /// Paint the visible mask with the image's first pixel, ignoring placement transforms.
    Solid,
    /// Span the visible chart with the first and last image pixels as color stops.
    Gradient,
}

impl Mode {
    pub const ALL: [Self; 5] = [
        Self::Fit,
        Self::Fill,
        Self::Tile,
        Self::Solid,
        Self::Gradient,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Fit => "Fit",
            Self::Fill => "Fill",
            Self::Tile => "Tile",
            Self::Solid => "Solid",
            Self::Gradient => "Gradient",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Placement {
    pub region: Region,
    /// Multiplier on the size selected by the mode. Nonpositive sizes draw no ink.
    pub scale: f32,
    /// Clockwise rotation in degrees.
    pub rotation: f32,
    /// Translation as fractions of the visible chart width and height, right/down.
    pub offset: [f32; 2],
    /// Flip the image horizontally before rotation.
    pub mirror: bool,
    pub mode: Mode,
}

impl Default for Placement {
    fn default() -> Self {
        Self {
            region: Region::default(),
            scale: 1.0,
            rotation: 0.0,
            offset: [0.0, 0.0],
            mirror: false,
            mode: Mode::default(),
        }
    }
}

/// The uninked mannequin and drawing backdrop.
pub fn canvas(view: View) -> RgbaImage {
    map(view).canvas.clone()
}

/// The visible region owning the most coverage at this canvas pixel, if any.
pub fn region_at(view: View, x: u32, y: u32) -> Option<Region> {
    if x >= WIDTH || y >= HEIGHT {
        return None;
    }
    map(view).picks[(y * WIDTH + x) as usize]
}

/// Paintable coverage of one region after silhouette clipping and occlusion.
/// A hidden region has zero coverage. Values are 0 (unpaintable) to 255.
pub fn region_mask(view: View, region: Region) -> GrayImage {
    let map = map(view);
    let mut mask = GrayImage::new(WIDTH, HEIGHT);
    for pixel in &map.pixels {
        if let Some(sample) = pixel
            .samples(&map.samples)
            .iter()
            .find(|sample| sample.region == region)
        {
            let coverage = (255 * u16::from(sample.coverage) + 2) / 4;
            mask.put_pixel(
                pixel.index % WIDTH,
                pixel.index / WIDTH,
                Luma([coverage as u8]),
            );
        }
    }
    mask
}

/// Stack every layer on a single rectangular chart. Offsets, scale, rotation,
/// mirror and fitting use the same coordinates as a region, without a body mask.
pub fn compose_flat<'a>(
    layers: impl IntoIterator<Item = (&'a RgbaImage, &'a Placement)>,
) -> RgbaImage {
    let stack: Vec<_> = layers
        .into_iter()
        .filter_map(|(art, placement)| ProjectedLayer::new(art, placement, FLAT))
        .collect();
    if stack.is_empty() {
        return RgbaImage::new(WIDTH, HEIGHT);
    }
    RgbaImage::from_fn(WIDTH, HEIGHT, |x, y| {
        straight_rgba(sample_stack(&stack, x as f32 + 0.5, y as f32 + 0.5, true))
    })
}

/// Rasterize the ink alone (transparent elsewhere), stacking back to front in
/// iterator order. Hidden placements do not project through an occluder.
pub fn compose<'a>(
    view: View,
    layers: impl IntoIterator<Item = (&'a RgbaImage, &'a Placement)>,
) -> RgbaImage {
    let mut image = RgbaImage::new(WIDTH, HEIGHT);
    let mut layers = layers.into_iter().peekable();
    if layers.peek().is_none() {
        return image;
    }
    let map = map(view);
    let mut stacks: [Vec<ProjectedLayer<'_>>; REGION_COUNT] = array::from_fn(|_| Vec::new());
    for (art, placement) in layers {
        let region = placement.region as usize;
        if let Some(layer) = ProjectedLayer::new(art, placement, map.charts[region]) {
            stacks[region].push(layer);
        }
    }
    if stacks.iter().all(Vec::is_empty) {
        return image;
    }

    for pixel in &map.pixels {
        let mut ink = [0.0; 4];
        for sample in pixel.samples(&map.samples) {
            let covered = sample_stack(
                &stacks[sample.region as usize],
                sample.x,
                sample.y,
                sample.safe,
            );
            // Subpixel ownership is exclusive, so adjacent regions contribute
            // additively to this pixel rather than blending over each other.
            let coverage = f32::from(sample.coverage) * 0.25;
            for channel in 0..4 {
                ink[channel] += covered[channel] * coverage;
            }
        }
        image.put_pixel(pixel.index % WIDTH, pixel.index / WIDTH, straight_rgba(ink));
    }
    image
}

fn sample_stack(stack: &[ProjectedLayer<'_>], x: f32, y: f32, safe: bool) -> [f32; 4] {
    let mut ink = [0.0; 4];
    for layer in stack {
        let top = layer.sample(x, y, safe);
        if top[3] == 0.0 {
            continue;
        }
        let keep = 1.0 - top[3];
        for channel in 0..4 {
            ink[channel] = top[channel] + ink[channel] * keep;
        }
    }
    ink
}

fn straight_rgba(ink: [f32; 4]) -> Rgba<u8> {
    let alpha = byte(ink[3] * 255.0);
    if alpha == 0 {
        return Rgba([0; 4]);
    }
    let straight = 255.0 / ink[3];
    Rgba([
        byte(ink[0] * straight),
        byte(ink[1] * straight),
        byte(ink[2] * straight),
        alpha,
    ])
}

// Each contour is a set of (height, center, half width) knots. Body parts are
// named bands of a contour so adjacent bands share the same physical seam.
// Pieces are ordered from nearest to farthest in each pose.
type Knot = (f32, f32, f32);
type Band = (f32, Region);

#[derive(Clone, Copy)]
struct Piece {
    knots: &'static [Knot],
    bands: &'static [Band],
    flip: bool,
}

impl Piece {
    const fn new(knots: &'static [Knot], bands: &'static [Band]) -> Self {
        Self {
            knots,
            bands,
            flip: false,
        }
    }

    const fn flipped(mut self) -> Self {
        self.flip = true;
        self
    }

    fn span(self, y: f32) -> Option<Span> {
        if y < self.knots[0].0 || y >= self.knots.last()?.0 {
            return None;
        }
        let next = self.knots.partition_point(|knot| knot.0 <= y);
        let (y0, x0, r0) = self.knots[next - 1];
        let (y1, x1, r1) = self.knots[next];
        let step = y1 - y0;
        let t = (y - y0) / step;
        let t2 = t * t;
        let rising = t2 * (3.0 - 2.0 * t);
        let m0 = t * (1.0 - t) * (1.0 - t) * step;
        let m1 = t2 * (t - 1.0) * step;
        let center = x0
            + (x1 - x0) * rising
            + tangent(self.knots, next - 1, |k| k.1) * m0
            + tangent(self.knots, next, |k| k.1) * m1;
        let radius = r0
            + (r1 - r0) * rising
            + tangent(self.knots, next - 1, |k| k.2) * m0
            + tangent(self.knots, next, |k| k.2) * m1;
        let region = self.bands.iter().find(|&&(end, _)| y < end)?.1;
        Some(Span {
            center: if self.flip {
                WIDTH as f32 - center
            } else {
                center
            },
            radius,
            region,
        })
    }
}

// A monotone Hermite tangent keeps the contour smooth between knots without
// overshooting widths or adding bumps where the slope changes sign.
fn tangent(knots: &[Knot], i: usize, value: impl Fn(Knot) -> f32) -> f32 {
    let here = knots[i];
    let slope = |a: Knot, b: Knot| (value(b) - value(a)) / (b.0 - a.0);
    match (
        i.checked_sub(1).map(|p| knots[p]),
        knots.get(i + 1).copied(),
    ) {
        (Some(a), Some(b)) => {
            let left = slope(a, here);
            let right = slope(here, b);
            if left * right > 0.0 {
                2.0 * left * right / (left + right)
            } else {
                0.0
            }
        }
        (Some(a), None) => slope(a, here),
        (None, Some(b)) => slope(here, b),
        (None, None) => 0.0,
    }
}

const FRONT_HEAD: &[Knot] = &[
    (18.0, 180.0, 0.0),
    (23.0, 180.0, 13.0),
    (34.0, 180.0, 21.0),
    (49.0, 180.0, 23.0),
    (62.0, 180.0, 21.5),
    (72.0, 180.0, 18.0),
    (82.0, 180.0, 14.0),
    (90.0, 180.0, 6.0),
    (92.0, 180.0, 0.0),
];
const REAR_HEAD: &[Knot] = &[
    (18.0, 180.0, 0.0),
    (23.0, 180.0, 13.0),
    (34.0, 180.0, 21.5),
    (49.0, 180.0, 23.5),
    (63.0, 180.0, 22.0),
    (74.0, 180.0, 18.5),
    (83.0, 180.0, 12.5),
    (90.0, 180.0, 5.0),
    (92.0, 180.0, 0.0),
];
const PROFILE_HEAD: &[Knot] = &[
    (18.0, 181.0, 0.0),
    (24.0, 182.0, 14.0),
    (34.0, 182.0, 21.0),
    (47.0, 182.0, 22.5),
    (55.0, 181.0, 22.5),
    (62.0, 177.0, 24.5),
    (65.0, 180.0, 20.5),
    (73.0, 179.0, 18.0),
    (83.0, 177.0, 13.0),
    (90.0, 176.0, 6.0),
    (92.0, 176.0, 0.0),
];
const FRONTAL_NECK: &[Knot] = &[
    (77.0, 180.0, 12.0),
    (91.0, 180.0, 12.0),
    (99.0, 180.0, 14.0),
    (108.0, 180.0, 23.0),
    (115.0, 180.0, 25.0),
];
const PROFILE_NECK: &[Knot] = &[
    (76.0, 183.0, 11.0),
    (89.0, 183.0, 12.0),
    (101.0, 184.0, 14.0),
    (113.0, 183.0, 21.0),
    (117.0, 182.0, 21.0),
];
const FRONT_TORSO: &[Knot] = &[
    (104.0, 180.0, 20.0),
    (113.0, 180.0, 42.0),
    (128.0, 180.0, 47.0),
    (147.0, 180.0, 44.0),
    (169.0, 180.0, 38.0),
    (190.0, 180.0, 34.0),
    (211.0, 180.0, 35.0),
    (233.0, 180.0, 40.0),
    (247.0, 180.0, 39.0),
    (259.0, 180.0, 31.0),
    (267.0, 180.0, 0.0),
];
const REAR_TORSO: &[Knot] = &[
    (103.0, 180.0, 20.0),
    (113.0, 180.0, 43.0),
    (132.0, 180.0, 48.0),
    (150.0, 180.0, 44.0),
    (175.0, 180.0, 38.0),
    (195.0, 180.0, 34.0),
    (219.0, 180.0, 37.0),
    (238.0, 180.0, 41.0),
    (251.0, 180.0, 39.0),
    (261.0, 180.0, 29.0),
    (267.0, 180.0, 0.0),
];
const PROFILE_TORSO: &[Knot] = &[
    (105.0, 183.0, 17.0),
    (119.0, 181.0, 25.0),
    (136.0, 176.0, 30.0),
    (157.0, 175.0, 28.5),
    (180.0, 178.0, 24.0),
    (204.0, 181.0, 24.0),
    (225.0, 183.0, 28.0),
    (245.0, 183.0, 29.0),
    (258.0, 181.0, 25.0),
    (267.0, 180.0, 12.0),
    (271.0, 180.0, 0.0),
];
const FRONTAL_ARM: &[Knot] = &[
    (110.0, 222.0, 0.0),
    (118.0, 226.0, 10.0),
    (129.0, 229.0, 14.0),
    (147.0, 233.0, 12.0),
    (169.0, 237.0, 11.0),
    (191.0, 240.0, 9.5),
    (207.0, 242.0, 9.0),
    (221.0, 245.0, 10.0),
    (246.0, 249.0, 8.0),
    (269.0, 251.0, 6.0),
    (282.0, 254.0, 8.0),
    (295.0, 255.0, 6.0),
    (305.0, 255.0, 0.0),
];
const PROFILE_ARM: &[Knot] = &[
    (110.0, 193.0, 0.0),
    (118.0, 195.0, 10.0),
    (131.0, 197.0, 13.0),
    (147.0, 198.0, 11.5),
    (167.0, 198.0, 10.5),
    (186.0, 197.0, 9.5),
    (207.0, 193.0, 9.0),
    (223.0, 189.0, 9.0),
    (246.0, 183.0, 7.0),
    (269.0, 178.0, 5.5),
    (282.0, 176.0, 7.0),
    (295.0, 172.0, 5.5),
    (305.0, 170.0, 0.0),
];
const FRONTAL_LEG: &[Knot] = &[
    (236.0, 201.0, 16.0),
    (256.0, 201.0, 18.5),
    (278.0, 201.5, 17.0),
    (302.0, 203.0, 14.5),
    (326.0, 205.0, 12.0),
    (343.0, 206.0, 11.0),
    (364.0, 207.0, 13.5),
    (384.0, 207.5, 12.0),
    (409.0, 208.0, 8.5),
    (433.0, 209.0, 6.5),
    (445.0, 209.0, 7.0),
    (456.0, 212.0, 10.5),
    (462.0, 213.0, 11.5),
    (466.0, 212.0, 7.0),
    (468.0, 211.0, 0.0),
];
const PROFILE_LEG: &[Knot] = &[
    (241.0, 183.0, 23.0),
    (257.0, 182.0, 24.0),
    (278.0, 182.0, 18.0),
    (301.0, 179.0, 15.0),
    (325.0, 176.0, 12.0),
    (343.0, 176.0, 11.5),
    (366.0, 182.0, 13.5),
    (386.0, 183.0, 11.5),
    (410.0, 182.0, 8.0),
    (433.0, 181.0, 6.5),
    (447.0, 178.0, 9.0),
    (455.0, 170.0, 17.0),
    (462.0, 169.0, 17.0),
    (466.0, 169.0, 11.0),
    (468.0, 169.0, 0.0),
];

const HEAD: &[Band] = &[(92.0, Region::Head)];
const NECK: &[Band] = &[(117.0, Region::Neck)];
const FRONT_BANDS: &[Band] = &[
    (168.0, Region::Chest),
    (217.0, Region::Abdomen),
    (267.0, Region::Hips),
];
const REAR_BANDS: &[Band] = &[
    (171.0, Region::UpperBack),
    (217.0, Region::LowerBack),
    (267.0, Region::Hips),
];
const LEFT_FLANK: &[Band] = &[(217.0, Region::LeftFlank), (271.0, Region::Hips)];
const RIGHT_FLANK: &[Band] = &[(217.0, Region::RightFlank), (271.0, Region::Hips)];
const LEFT_ARM: &[Band] = &[
    (147.0, Region::LeftShoulder),
    (207.0, Region::LeftUpperArm),
    (269.0, Region::LeftForearm),
    (305.0, Region::LeftHand),
];
const RIGHT_ARM: &[Band] = &[
    (147.0, Region::RightShoulder),
    (207.0, Region::RightUpperArm),
    (269.0, Region::RightForearm),
    (305.0, Region::RightHand),
];
const LEFT_LEG: &[Band] = &[
    (343.0, Region::LeftThigh),
    (444.0, Region::LeftCalf),
    (468.0, Region::LeftFoot),
];
const RIGHT_LEG: &[Band] = &[
    (343.0, Region::RightThigh),
    (444.0, Region::RightCalf),
    (468.0, Region::RightFoot),
];

const MAX_PIECES: usize = 7;
const FRONT: &[Piece] = &[
    Piece::new(FRONT_HEAD, HEAD),
    Piece::new(FRONTAL_ARM, LEFT_ARM),
    Piece::new(FRONTAL_ARM, RIGHT_ARM).flipped(),
    Piece::new(FRONT_TORSO, FRONT_BANDS),
    Piece::new(FRONTAL_NECK, NECK),
    Piece::new(FRONTAL_LEG, LEFT_LEG),
    Piece::new(FRONTAL_LEG, RIGHT_LEG).flipped(),
];
const REAR: &[Piece] = &[
    Piece::new(REAR_HEAD, HEAD),
    Piece::new(FRONTAL_ARM, RIGHT_ARM),
    Piece::new(FRONTAL_ARM, LEFT_ARM).flipped(),
    Piece::new(REAR_TORSO, REAR_BANDS),
    Piece::new(FRONTAL_NECK, NECK),
    Piece::new(FRONTAL_LEG, RIGHT_LEG),
    Piece::new(FRONTAL_LEG, LEFT_LEG).flipped(),
];
const LEFT: &[Piece] = &[
    Piece::new(PROFILE_HEAD, HEAD),
    Piece::new(PROFILE_ARM, LEFT_ARM),
    Piece::new(PROFILE_TORSO, LEFT_FLANK),
    Piece::new(PROFILE_NECK, NECK),
    Piece::new(PROFILE_LEG, LEFT_LEG),
];
const RIGHT: &[Piece] = &[
    Piece::new(PROFILE_HEAD, HEAD).flipped(),
    Piece::new(PROFILE_ARM, RIGHT_ARM).flipped(),
    Piece::new(PROFILE_TORSO, RIGHT_FLANK).flipped(),
    Piece::new(PROFILE_NECK, NECK).flipped(),
    Piece::new(PROFILE_LEG, RIGHT_LEG).flipped(),
];

fn pieces(view: View) -> &'static [Piece] {
    match view {
        View::Front => FRONT,
        View::Rear => REAR,
        View::Left => LEFT,
        View::Right => RIGHT,
    }
}

#[derive(Clone, Copy)]
struct Span {
    center: f32,
    radius: f32,
    region: Region,
}

impl Span {
    fn coordinate(self, x: f32) -> Option<f32> {
        let normalized = (x - self.center) / self.radius;
        (normalized.abs() <= 1.0).then_some(normalized)
    }

    fn chart_x(self, normalized: f32) -> f32 {
        // Sample an arc instead of stretching ink linearly to a silhouette edge.
        // A 60° half-angle avoids the singularity of an edge-on cylinder.
        self.radius * (normalized * 0.866_025_4).asin() / std::f32::consts::FRAC_PI_3
    }
}

#[derive(Clone, Copy)]
struct Rect {
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
}

impl Rect {
    const EMPTY: Self = Self {
        left: f32::INFINITY,
        right: f32::NEG_INFINITY,
        top: f32::INFINITY,
        bottom: f32::NEG_INFINITY,
    };

    fn include(&mut self, x: f32, y: f32) {
        self.left = self.left.min(x);
        self.right = self.right.max(x);
        self.top = self.top.min(y);
        self.bottom = self.bottom.max(y);
    }

    fn size(self) -> [f32; 2] {
        [self.right - self.left, self.bottom - self.top]
    }

    fn center(self) -> [f32; 2] {
        [
            (self.left + self.right) * 0.5,
            (self.top + self.bottom) * 0.5,
        ]
    }
}

#[derive(Clone, Copy)]
struct Chart {
    full: Rect,
    fit: Rect,
}

const CANVAS: Rect = Rect {
    left: 0.0,
    top: 0.0,
    right: WIDTH as f32,
    bottom: HEIGHT as f32,
};
const FLAT: Chart = Chart {
    full: CANVAS,
    fit: CANVAS,
};

impl Chart {
    fn bounds(self, mode: Mode) -> Rect {
        if mode == Mode::Fit {
            self.fit
        } else {
            self.full
        }
    }
}

fn image_scale(mode: Mode, [width, height]: [f32; 2], [w, h]: [f32; 2], c: f32, s: f32) -> f32 {
    match mode {
        Mode::Fit => (width / (c * w + s * h)).min(height / (s * w + c * h)),
        Mode::Fill => ((c * width + s * height) / w).max((s * width + c * height) / h),
        Mode::Tile => 0.5 * (width / w).min(height / h),
        Mode::Solid | Mode::Gradient => unreachable!(),
    }
}

/// Canvas-space transform gizmo. For curved anatomy the frame is a local flat
/// approximation at the middle of the chart; the raster still follows the surface.
pub struct LayerFrame {
    pub origin: [f32; 2],
    pub extent: [f32; 2],
    /// Unrotated size at the current scale (one repeat for tiled artwork).
    pub size: [f32; 2],
}

pub fn layer_frame(view: Option<View>, placement: &Placement, art: [f32; 2]) -> Option<LayerFrame> {
    let chart = view.map_or(FLAT, |view| map(view).charts[placement.region as usize]);
    let rect = chart.bounds(placement.mode);
    let [width, height] = rect.size();
    if width <= 0.0 || height <= 0.0 || placement.mode == Mode::Solid {
        return None;
    }
    let mut origin = rect.center();
    if let Some(view) = view {
        let span = pieces(view)
            .iter()
            .filter_map(|piece| piece.span(origin[1]))
            .find(|span| span.region == placement.region)?;
        origin[0] += span.center;
    }
    let (sin, cos) = placement.rotation.rem_euclid(360.0).to_radians().sin_cos();
    let (s, c) = (sin.abs(), cos.abs());
    let size = if placement.mode == Mode::Gradient {
        [(c * width + s * height) * placement.scale, height]
    } else {
        let scale = placement.scale * image_scale(placement.mode, rect.size(), art, c, s);
        art.map(|dimension| dimension * scale)
    };
    Some(LayerFrame {
        origin,
        extent: chart.full.size(),
        size,
    })
}

#[derive(Clone, Copy)]
struct SurfaceSample {
    region: Region,
    x: f32,
    y: f32,
    coverage: u8,
    safe: bool,
}

struct SurfacePixel {
    index: u32,
    first: u32,
    count: u8,
}

impl SurfacePixel {
    fn samples<'a>(&self, samples: &'a [SurfaceSample]) -> &'a [SurfaceSample] {
        &samples[self.first as usize..self.first as usize + usize::from(self.count)]
    }
}

struct ViewMap {
    canvas: RgbaImage,
    picks: Vec<Option<Region>>,
    pixels: Vec<SurfacePixel>,
    samples: Vec<SurfaceSample>,
    charts: [Chart; REGION_COUNT],
}

fn map(view: View) -> &'static ViewMap {
    static MAPS: [LazyLock<ViewMap>; View::ALL.len()] = [
        LazyLock::new(|| build_map(View::Front)),
        LazyLock::new(|| build_map(View::Rear)),
        LazyLock::new(|| build_map(View::Left)),
        LazyLock::new(|| build_map(View::Right)),
    ];
    &MAPS[view as usize]
}

fn build_map(view: View) -> ViewMap {
    let mut canvas = RgbaImage::new(WIDTH, HEIGHT);
    let mut pixels = Vec::new();
    let mut samples: Vec<SurfaceSample> = Vec::new();
    let mut picks = vec![None; PIXEL_COUNT];
    let mut charts = [Chart {
        full: Rect::EMPTY,
        fit: Rect::EMPTY,
    }; REGION_COUNT];
    let pieces = pieces(view);

    // Two-by-two coverage sampling keeps silhouettes and depth boundaries crisp
    // without forcing every art layer to allocate a supersampled image.
    for y in 0..HEIGHT {
        let ys = [y as f32 + 0.25, y as f32 + 0.75];
        let rows: [[Option<Span>; MAX_PIECES]; 2] =
            ys.map(|sy| array::from_fn(|i| pieces.get(i).and_then(|piece| piece.span(sy))));
        let mut min_x = WIDTH as f32;
        let mut max_x: f32 = 0.0;
        for span in rows.iter().flatten().flatten() {
            min_x = min_x.min(span.center - span.radius);
            max_x = max_x.max(span.center + span.radius);
        }
        let min_x = min_x.floor() as u32;
        let max_x = max_x.ceil() as u32;

        for x in 0..WIDTH {
            let background = backdrop(x, y);
            if !(min_x..max_x).contains(&x) {
                canvas.put_pixel(x, y, background);
                continue;
            }
            let mut color = [0.0; 3];
            let first = samples.len();
            for (row, sy) in rows.iter().zip(ys) {
                for sx in [x as f32 + 0.25, x as f32 + 0.75] {
                    let hit = row
                        .iter()
                        .flatten()
                        .find_map(|&span| span.coordinate(sx).map(|u| (span, u)));
                    let rgb = if let Some((span, u)) = hit {
                        let chart_x = span.chart_x(u);
                        charts[span.region as usize].full.include(chart_x, sy);
                        if let Some(sample) = samples[first..]
                            .iter_mut()
                            .find(|sample| sample.region == span.region)
                        {
                            sample.x += chart_x;
                            sample.y += sy;
                            sample.coverage += 1;
                        } else {
                            samples.push(SurfaceSample {
                                region: span.region,
                                x: chart_x,
                                y: sy,
                                coverage: 1,
                                safe: false,
                            });
                        }
                        mannequin_color(view, span.region, u, sy)
                    } else {
                        [
                            background[0] as f32,
                            background[1] as f32,
                            background[2] as f32,
                        ]
                    };
                    for channel in 0..3 {
                        color[channel] += rgb[channel] * 0.25;
                    }
                }
            }
            canvas.put_pixel(
                x,
                y,
                Rgba([byte(color[0]), byte(color[1]), byte(color[2]), 255]),
            );
            let mut pick = None;
            let mut best = 0;
            for sample in &mut samples[first..] {
                if sample.coverage > best {
                    best = sample.coverage;
                    pick = Some(sample.region);
                }
                let divisor = f32::from(sample.coverage);
                sample.x /= divisor;
                sample.y /= divisor;
            }
            if pick.is_some() {
                let index = y * WIDTH + x;
                picks[index as usize] = pick;
                pixels.push(SurfacePixel {
                    index,
                    first: first as u32,
                    count: (samples.len() - first) as u8,
                });
            }
        }
    }

    compute_safe_rects(&picks, &pixels, &mut samples, &mut charts);
    ViewMap {
        canvas,
        picks,
        pixels,
        samples,
        charts,
    }
}

#[derive(Clone, Copy)]
struct Horizontal {
    left: f32,
    right: f32,
}

impl Horizontal {
    const EMPTY: Self = Self {
        left: f32::INFINITY,
        right: f32::NEG_INFINITY,
    };

    fn width(self) -> f32 {
        self.right - self.left
    }
}

fn compute_safe_rects(
    picks: &[Option<Region>],
    pixels: &[SurfacePixel],
    samples: &mut [SurfaceSample],
    charts: &mut [Chart; REGION_COUNT],
) {
    let mut rows = vec![[Horizontal::EMPTY; REGION_COUNT]; HEIGHT as usize];
    let mut runs = [Horizontal::EMPTY; REGION_COUNT];
    let mut previous = [None; REGION_COUNT];
    for pixel in pixels {
        if pixel.count != 1 {
            continue;
        }
        let sample = &mut samples[pixel.first as usize];
        let x = (pixel.index % WIDTH) as i32;
        let y = (pixel.index / WIDTH) as i32;
        if sample.coverage != 4 || !inside_margin(picks, sample.region, x, y) {
            continue;
        }
        sample.safe = true;
        let region = sample.region as usize;
        let run = &mut runs[region];
        if previous[region] == Some((x - 1, y)) {
            run.right = sample.x;
        } else {
            *run = Horizontal {
                left: sample.x,
                right: sample.x,
            };
        }
        previous[region] = Some((x, y));
        let best = &mut rows[y as usize][region];
        if run.width() > best.width() {
            *best = *run;
        }
    }
    // Pick a contained rectangle in chart space, not in the preview image.
    // Intersect safe runs across rows so a taper or occluding arm cannot put
    // the default fitted image on otherwise empty parts of the chart.
    for (region, chart) in charts.iter_mut().enumerate() {
        let mut best_area = 0.0;
        for (top, row) in rows.iter().enumerate() {
            let mut span = row[region];
            if span.width() <= 0.0 {
                continue;
            }
            for (bottom, row) in rows.iter().enumerate().skip(top + 1) {
                span.left = span.left.max(row[region].left);
                span.right = span.right.min(row[region].right);
                let width = span.width();
                if width <= 0.0 {
                    break;
                }
                let area = width * (bottom - top) as f32;
                if area > best_area {
                    best_area = area;
                    chart.fit = Rect {
                        left: span.left,
                        right: span.right,
                        top: top as f32 + 0.5,
                        bottom: bottom as f32 + 0.5,
                    };
                }
            }
        }
    }
}

fn inside_margin(picks: &[Option<Region>], region: Region, x: i32, y: i32) -> bool {
    if x < SAFE_MARGIN
        || y < SAFE_MARGIN
        || x >= WIDTH as i32 - SAFE_MARGIN
        || y >= HEIGHT as i32 - SAFE_MARGIN
    {
        return false;
    }
    for dy in -SAFE_MARGIN..=SAFE_MARGIN {
        for dx in -SAFE_MARGIN..=SAFE_MARGIN {
            if dx * dx + dy * dy <= SAFE_MARGIN * SAFE_MARGIN
                && picks[(y + dy) as usize * WIDTH as usize + (x + dx) as usize] != Some(region)
            {
                return false;
            }
        }
    }
    true
}

fn byte(value: f32) -> u8 {
    value.round() as u8
}

fn backdrop(x: u32, y: u32) -> Rgba<u8> {
    let dx = x.abs_diff(WIDTH / 2);
    let glow = (1.0 - dx as f32 / (WIDTH as f32 * 0.5)) * (1.0 - y as f32 / HEIGHT as f32);
    let axis = dx == 0 && y % 8 < 3;
    let tick = (58..=66).contains(&dx) && y.is_multiple_of(40);
    let ground = dx < 55 && y == 469;
    let shade = byte(glow * 12.0) + if axis || tick || ground { 7 } else { 0 };
    Rgba([27 + shade, 32 + shade, 41 + shade, 255])
}

fn mannequin_color(view: View, region: Region, u: f32, y: f32) -> [f32; 3] {
    let facing = (1.0 - u * u).max(0.0).sqrt();
    let light = 0.72 + 0.28 * facing - 0.10 * u;
    let accent = match region {
        Region::Head => 5.0,
        Region::Neck => -8.0,
        Region::Chest => 3.0 - 6.0 * (1.0 - 5.0 * u.abs()).max(0.0),
        Region::UpperBack | Region::LowerBack => -9.0 * (1.0 - 6.0 * u.abs()).max(0.0),
        Region::LeftFlank | Region::RightFlank => -6.0,
        Region::LeftShoulder | Region::RightShoulder => 3.0,
        Region::Hips => -3.0,
        _ => 0.0,
    };
    let gradient = 8.0 - 18.0 * y / HEIGHT as f32;
    let rear = if view == View::Rear { -5.0 } else { 0.0 };
    let adjustment = accent + gradient + rear;
    [
        195.0 * light + adjustment,
        183.0 * light + adjustment,
        170.0 * light + adjustment,
    ]
}

enum ProjectedLayer<'a> {
    Image(ProjectedImage<'a>),
    Solid([f32; 4]),
    Gradient {
        first: [f32; 4],
        delta: [f32; 4],
        center: [f32; 2],
        axis: [f32; 2],
    },
}

struct ProjectedImage<'a> {
    art: &'a RgbaImage,
    mode: Mode,
    center: [f32; 2],
    art_center: [f32; 2],
    // Rows of the inverse rotation, scale and mirror transform.
    u: [f32; 2],
    v: [f32; 2],
}

impl<'a> ProjectedLayer<'a> {
    fn new(art: &'a RgbaImage, placement: &Placement, chart: Chart) -> Option<Self> {
        if art.width() == 0 || art.height() == 0 {
            return None;
        }
        let rect = chart.bounds(placement.mode);
        let [width, height] = rect.size();
        if width <= 0.0 || height <= 0.0 {
            return None;
        }
        if placement.mode == Mode::Solid {
            return Some(Self::Solid(premultiplied(art.get_pixel(0, 0))));
        }
        if !placement.scale.is_finite() || placement.scale <= 0.0 || !placement.rotation.is_finite()
        {
            return None;
        }
        let (sin, cos) = placement.rotation.rem_euclid(360.0).to_radians().sin_cos();
        let (s, c) = (sin.abs(), cos.abs());
        let [cx, cy] = rect.center();
        let [full_w, full_h] = chart.full.size();
        let center = [
            cx + full_w * placement.offset[0],
            cy + full_h * placement.offset[1],
        ];
        if !center.iter().all(|v| v.is_finite()) {
            return None;
        }
        let mirror = if placement.mirror { -1.0 } else { 1.0 };
        if placement.mode == Mode::Gradient {
            let slope = mirror / ((c * width + s * height) * placement.scale);
            if !slope.is_finite() {
                return None;
            }
            let first = premultiplied(art.get_pixel(0, 0));
            let last = premultiplied(art.get_pixel(art.width() - 1, art.height() - 1));
            return Some(Self::Gradient {
                first,
                delta: array::from_fn(|i| last[i] - first[i]),
                center,
                axis: [cos * slope, sin * slope],
            });
        }
        let [w, h] = [art.width() as f32, art.height() as f32];
        let size = placement.scale * image_scale(placement.mode, rect.size(), [w, h], c, s);
        let inverse = size.recip();
        if inverse <= 0.0 || !inverse.is_finite() {
            return None;
        }
        let mirror = mirror * inverse;
        Some(Self::Image(ProjectedImage {
            art,
            mode: placement.mode,
            center,
            art_center: [w * 0.5, h * 0.5],
            u: [cos * mirror, sin * mirror],
            v: [-sin * inverse, cos * inverse],
        }))
    }

    fn sample(&self, x: f32, y: f32, safe: bool) -> [f32; 4] {
        match self {
            Self::Image(image) if image.mode != Mode::Fit || safe => image.sample(x, y),
            Self::Image(_) => [0.0; 4],
            Self::Solid(color) => *color,
            Self::Gradient {
                first,
                delta,
                center,
                axis,
            } => {
                let position =
                    (0.5 + (x - center[0]) * axis[0] + (y - center[1]) * axis[1]).clamp(0.0, 1.0);
                array::from_fn(|i| first[i] + delta[i] * position)
            }
        }
    }
}

impl ProjectedImage<'_> {
    fn sample(&self, x: f32, y: f32) -> [f32; 4] {
        let dx = x - self.center[0];
        let dy = y - self.center[1];
        let x = self.art_center[0] + self.u[0] * dx + self.u[1] * dy;
        let y = self.art_center[1] + self.v[0] * dx + self.v[1] * dy;
        let tile = self.mode == Mode::Tile;
        let Some((x0, x1, fx)) = texel_pair(x, self.art.width(), tile) else {
            return [0.0; 4];
        };
        let Some((y0, y1, fy)) = texel_pair(y, self.art.height(), tile) else {
            return [0.0; 4];
        };
        if x0 == x1 && y0 == y1 {
            return premultiplied(self.art.get_pixel(x0, y0));
        }
        let mut out = [0.0; 4];
        // Filter premultiplied pixels to avoid fringes from transparent texels.
        for (u, v, weight) in [
            (x0, y0, (1.0 - fx) * (1.0 - fy)),
            (x1, y0, fx * (1.0 - fy)),
            (x0, y1, (1.0 - fx) * fy),
            (x1, y1, fx * fy),
        ] {
            let pixel = self.art.get_pixel(u, v);
            let alpha = f32::from(pixel[3]) * (weight / 255.0);
            for channel in 0..3 {
                out[channel] += f32::from(pixel[channel]) * (alpha / 255.0);
            }
            out[3] += alpha;
        }
        out
    }
}

fn premultiplied(pixel: &Rgba<u8>) -> [f32; 4] {
    let alpha = f32::from(pixel[3]) / 255.0;
    let strength = alpha / 255.0;
    [
        f32::from(pixel[0]) * strength,
        f32::from(pixel[1]) * strength,
        f32::from(pixel[2]) * strength,
        alpha,
    ]
}

fn texel_pair(value: f32, len: u32, tile: bool) -> Option<(u32, u32, f32)> {
    let len_f = len as f32;
    let coordinate = if tile && value.is_finite() {
        value.rem_euclid(len_f)
    } else if (0.0..=len_f).contains(&value) {
        value
    } else {
        return None;
    } - 0.5;
    let start = coordinate.floor();
    let lower = start as i64;
    let len = i64::from(len);
    let index = |i: i64| {
        if tile {
            i.rem_euclid(len) as u32
        } else {
            i.clamp(0, len - 1) as u32
        }
    };
    Some((index(lower), index(lower + 1), coordinate - start))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(color: [u8; 4]) -> RgbaImage {
        RgbaImage::from_pixel(1, 1, Rgba(color))
    }

    #[test]
    fn rotated_fit_handles_match_ink_after_translation() {
        let placement = Placement {
            rotation: 90.0,
            scale: 0.5,
            offset: [0.25, 0.0],
            ..Placement::default()
        };
        let frame = layer_frame(None, &placement, [2.0, 1.0]).unwrap();
        let image = RgbaImage::from_pixel(2, 1, Rgba([0, 0, 0, 255]));
        let canvas = compose_flat([(&image, &placement)]);
        let center = frame.origin[0] + placement.offset[0] * frame.extent[0];
        let right = (center + frame.size[1] / 2.0).round() as u32;
        assert_eq!(canvas[(right - 1, 240)][3], 255);
        assert_eq!(canvas[(right, 240)][3], 0);
    }

    #[test]
    fn flat_chart_blends_in_order_and_uses_canvas_relative_offsets() {
        let base = solid([0, 0, 255, 255]);
        let accent = solid([255, 0, 0, 128]);
        let background = Placement {
            mode: Mode::Fill,
            ..Placement::default()
        };
        let foreground = Placement {
            region: Region::UpperBack,
            scale: 0.25,
            offset: [-0.4, -0.45],
            ..Placement::default()
        };
        let ink = compose_flat([(&base, &background), (&accent, &foreground)]);
        assert_eq!(ink[(0, 0)].0, [128, 0, 127, 255]);
        assert_eq!(ink[(WIDTH / 2, HEIGHT / 2)], base[(0, 0)]);
        let reversed = compose_flat([(&accent, &foreground), (&base, &background)]);
        assert_eq!(reversed[(0, 0)], base[(0, 0)]);
    }

    #[test]
    fn different_views_show_the_correct_anatomical_surfaces() {
        assert_eq!(region_at(View::Front, 180, 139), Some(Region::Chest));
        assert_eq!(region_at(View::Rear, 180, 139), Some(Region::UpperBack));
        assert_eq!(region_at(View::Front, 238, 175), Some(Region::LeftUpperArm));
        assert_eq!(region_at(View::Rear, 238, 175), Some(Region::RightUpperArm));
        assert_eq!(region_at(View::Left, 158, 165), Some(Region::LeftFlank));
        assert_eq!(region_at(View::Left, 195, 165), Some(Region::LeftUpperArm));
        assert_eq!(region_at(View::Right, 201, 165), Some(Region::RightFlank));
        assert_eq!(
            region_at(View::Right, 164, 165),
            Some(Region::RightUpperArm)
        );
        assert_eq!(region_at(View::Front, 180, 421), None);
        assert_eq!(region_at(View::Front, WIDTH, 0), None);

        let art = solid([255, 255, 255, 255]);
        for view in View::ALL {
            for region in Region::ALL {
                let placement = Placement {
                    region,
                    ..Placement::default()
                };
                let ink = compose(view, [(&art, &placement)]);
                assert_eq!(
                    ink.pixels().any(|p| p[3] == 255),
                    region.visible_in(view),
                    "{} / {}",
                    view.label(),
                    region.label(),
                );
            }
        }
    }

    #[test]
    fn fills_respect_occlusion_and_fit_retains_the_seam_margin() {
        let art = solid([220, 30, 80, 255]);
        let flank = Placement {
            region: Region::LeftFlank,
            mode: Mode::Fill,
            ..Placement::default()
        };
        let ink = compose(View::Left, [(&art, &flank)]);
        assert_eq!(ink.get_pixel(158, 165)[3], 255);
        assert_eq!(ink.get_pixel(195, 165)[3], 0);
        assert_eq!(ink.get_pixel(150, 195)[3], 0);

        let fill = Placement {
            mode: Mode::Fill,
            rotation: 37.0,
            ..Placement::default()
        };
        let fitted = Placement {
            scale: 10.0,
            ..Placement::default()
        };
        let full_ink = compose(View::Front, [(&art, &fill)]);
        let fitted_ink = compose(View::Front, [(&art, &fitted)]);
        assert_eq!(full_ink.get_pixel(180, 140)[3], 255);
        assert_eq!(full_ink.get_pixel(180, 166)[3], 255);
        assert_eq!(full_ink.get_pixel(180, 171)[3], 0);
        assert_eq!(fitted_ink.get_pixel(180, 140)[3], 255);
        assert_eq!(fitted_ink.get_pixel(180, 166)[3], 0);
    }

    fn split_art() -> RgbaImage {
        RgbaImage::from_fn(24, 12, |x, _| {
            if x < 12 {
                Rgba([255, 0, 0, 255])
            } else {
                Rgba([0, 0, 255, 255])
            }
        })
    }

    fn color_center(ink: &RgbaImage, channel: usize) -> [f32; 2] {
        let (mut center, mut mass) = ([0.0, 0.0], 0.0);
        for (x, y, pixel) in ink.enumerate_pixels() {
            let weight = f32::from(pixel[channel]) * f32::from(pixel[3]);
            center[0] += x as f32 * weight;
            center[1] += y as f32 * weight;
            mass += weight;
        }
        assert!(mass > 0.0);
        [center[0] / mass, center[1] / mass]
    }

    #[test]
    fn placement_transforms_move_the_projected_art() {
        let art = split_art();
        let original = Placement::default();
        let plain = compose(View::Front, [(&art, &original)]);
        let red = color_center(&plain, 0);
        let blue = color_center(&plain, 2);
        assert!(red[0] + 10.0 < blue[0]);

        let mirrored = Placement {
            mirror: true,
            ..original.clone()
        };
        let ink = compose(View::Front, [(&art, &mirrored)]);
        assert!(color_center(&ink, 2)[0] + 10.0 < color_center(&ink, 0)[0]);

        let rotated = Placement {
            rotation: 90.0,
            ..original.clone()
        };
        let ink = compose(View::Front, [(&art, &rotated)]);
        assert!(color_center(&ink, 0)[1] + 10.0 < color_center(&ink, 2)[1]);

        let shifted = Placement {
            offset: [0.12, -0.1],
            scale: 0.5,
            ..original
        };
        let ink = compose(View::Front, [(&art, &shifted)]);
        let shifted_red = color_center(&ink, 0);
        let shifted_blue = color_center(&ink, 2);
        assert!(shifted_red[0] > red[0] && shifted_blue[0] > blue[0]);
        assert!(shifted_red[1] + 3.0 < red[1]);
        assert!(shifted_blue[0] - shifted_red[0] < blue[0] - red[0]);
    }

    #[test]
    fn tiles_repeat_and_layers_composite_in_order() {
        let art = split_art();
        let tile = Placement {
            mode: Mode::Tile,
            ..Placement::default()
        };
        let tiled = compose(View::Front, [(&art, &tile)]);
        let changes = (149..211)
            .map(|x| tiled.get_pixel(x, 140))
            .filter(|pixel| pixel[3] == 255 && pixel[0] != pixel[2])
            .map(|pixel| pixel[0] > pixel[2])
            .fold((0, None), |(n, prev), red| {
                (n + usize::from(prev.is_some_and(|c| c != red)), Some(red))
            });
        assert!(changes.0 >= 3);

        let fill = Placement {
            mode: Mode::Fill,
            ..Placement::default()
        };
        let red = solid([255, 0, 0, 255]);
        let green = solid([0, 255, 0, 128]);
        let ink = compose(View::Front, [(&red, &fill), (&green, &fill)]);
        assert_eq!(ink.get_pixel(180, 140).0, [127, 128, 0, 255]);
        let ink = compose(View::Front, [(&green, &fill), (&red, &fill)]);
        assert_eq!(ink.get_pixel(180, 140).0, [255, 0, 0, 255]);
    }

    #[test]
    fn paint_mask_and_procedural_fills_agree_at_edges_and_occluders() {
        let mask = region_mask(View::Left, Region::LeftFlank);
        assert_eq!(mask.get_pixel(158, 165)[0], 255);
        assert_eq!(mask.get_pixel(195, 165)[0], 0);
        assert!(mask.pixels().any(|pixel| (1..255).contains(&pixel[0])));

        let art = split_art();
        let solid = Placement {
            region: Region::LeftFlank,
            mode: Mode::Solid,
            offset: [1.0, 1.0],
            ..Placement::default()
        };
        let paint = compose(View::Left, [(&art, &solid)]);
        assert_eq!(paint.get_pixel(158, 165).0, [255, 0, 0, 255]);
        assert!(
            paint
                .pixels()
                .zip(mask.pixels())
                .all(|(rgba, coverage)| rgba[3] == coverage[0])
        );

        let gradient = Placement {
            mode: Mode::Gradient,
            ..Placement::default()
        };
        let paint = compose(View::Front, [(&art, &gradient)]);
        let left = paint.get_pixel(150, 140);
        let middle = paint.get_pixel(179, 140);
        let right = paint.get_pixel(209, 140);
        assert!(left[0] > middle[0] && middle[0] > right[0]);
        assert!(left[2] < middle[2] && middle[2] < right[2]);
        assert_eq!(paint.get_pixel(180, 171)[3], 0);

        let mirrored = Placement {
            mirror: true,
            ..gradient
        };
        let paint = compose(View::Front, [(&art, &mirrored)]);
        assert!(paint.get_pixel(150, 140)[2] > paint.get_pixel(209, 140)[2]);
    }

    #[test]
    fn region_mirrored_is_involution_and_swaps_left_right_pairs() {
        for region in Region::ALL {
            assert_eq!(region.mirrored().mirrored(), region);
        }
        for (left, right) in [
            (Region::LeftFlank, Region::RightFlank),
            (Region::LeftShoulder, Region::RightShoulder),
            (Region::LeftUpperArm, Region::RightUpperArm),
            (Region::LeftForearm, Region::RightForearm),
            (Region::LeftHand, Region::RightHand),
            (Region::LeftThigh, Region::RightThigh),
            (Region::LeftCalf, Region::RightCalf),
            (Region::LeftFoot, Region::RightFoot),
        ] {
            assert_eq!(left.mirrored(), right);
            assert_eq!(right.mirrored(), left);
        }
        for midline in [
            Region::Head,
            Region::Neck,
            Region::Chest,
            Region::Abdomen,
            Region::UpperBack,
            Region::LowerBack,
            Region::Hips,
        ] {
            assert_eq!(midline.mirrored(), midline);
        }
    }
}
