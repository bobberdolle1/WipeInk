#![allow(dead_code, unused_imports)]

use image::RgbaImage;

#[cfg(windows)]
#[allow(unsafe_code)]
mod native;
#[cfg(windows)]
pub(crate) use native::Practice;

pub(crate) type Point = [i32; 2];
type Color = [u8; 4];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CalibrationStep {
    CanvasFirst,
    CanvasLast,
    PaletteFirst,
    PaletteLast,
}

impl CalibrationStep {
    const ALL: [Self; 4] = [
        Self::CanvasFirst,
        Self::CanvasLast,
        Self::PaletteFirst,
        Self::PaletteLast,
    ];

    const fn index(self) -> usize {
        match self {
            Self::CanvasFirst => 0,
            Self::CanvasLast => 1,
            Self::PaletteFirst => 2,
            Self::PaletteLast => 3,
        }
    }

    fn instruction(self) -> &'static str {
        match self {
            Self::CanvasFirst => "Click the center of the marked TOP-LEFT canvas pixel.",
            Self::CanvasLast => "Click the center of the marked BOTTOM-RIGHT canvas pixel.",
            Self::PaletteFirst => "Click the center of the marked FIRST palette swatch.",
            Self::PaletteLast => "Click the center of the marked LAST palette swatch.",
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct CalibrationStatus {
    pub(crate) armed: Option<CalibrationStep>,
    pub(crate) captured: [Option<Point>; 4],
    pub(crate) valid: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Snapshot {
    pub(crate) visible: bool,
    pub(crate) stop_requested: bool,
    pub(crate) calibration: CalibrationStatus,
    pub(crate) revision: u64,
    pub(crate) stroke_count: u64,
}

const MAX_DIM: u32 = 480;
const PALETTE_COLUMNS: usize = 16;
const MAX_COLORS: usize = PALETTE_COLUMNS * 16;
const PAPER: [u8; 3] = [246, 239, 226];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Area {
    origin: Point,
    size: Point,
}

impl Area {
    const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            origin: [x, y],
            size: [width, height],
        }
    }

    fn contains(self, point: Point) -> bool {
        (0..2).all(|axis| {
            (self.origin[axis]..self.origin[axis] + self.size[axis]).contains(&point[axis])
        })
    }

    fn intersects(self, other: Self) -> bool {
        (0..2).all(|axis| {
            self.origin[axis] < other.origin[axis] + other.size[axis]
                && other.origin[axis] < self.origin[axis] + self.size[axis]
        })
    }

    fn center(self) -> Point {
        std::array::from_fn(|axis| self.origin[axis] + self.size[axis] / 2)
    }

    fn outset(self, margin: i32) -> Self {
        Self::new(
            self.origin[0] - margin,
            self.origin[1] - margin,
            self.size[0] + 2 * margin,
            self.size[1] + 2 * margin,
        )
    }
}

#[derive(Clone, Copy)]
struct Grid {
    origin: Point,
    cols: usize,
    pitch: Point,
    cell: Point,
}

impl Grid {
    fn pos(self, index: usize) -> Point {
        [(index % self.cols) as i32, (index / self.cols) as i32]
    }

    fn button(self, index: usize) -> Area {
        let [col, row] = self.pos(index);
        Area::new(
            self.origin[0] + col * self.pitch[0],
            self.origin[1] + row * self.pitch[1],
            self.cell[0],
            self.cell[1],
        )
    }

    fn hit(self, point: Point, count: usize) -> Option<usize> {
        let [x, y] = std::array::from_fn(|axis| point[axis] - self.origin[axis]);
        if x < 0 || y < 0 {
            return None;
        }
        let col = (x / self.pitch[0]) as usize;
        let index = (y / self.pitch[1]) as usize * self.cols + col;
        (col < self.cols && index < count && self.button(index).contains(point)).then_some(index)
    }
}

const PALETTE: Grid = Grid {
    origin: [514, 68],
    cols: PALETTE_COLUMNS,
    pitch: [14, 14],
    cell: [12, 12],
};
const RADII: Grid = Grid {
    origin: [514, 344],
    cols: 11,
    pitch: [21, 22],
    cell: [19, 20],
};
const RADIUS_COUNT: usize = wipeink_core::plan::MAX_BRUSH_RADIUS as usize + 1;
const CLIENT: Area = Area::new(0, 0, 758, 542);

#[derive(Clone, Copy)]
struct Layout {
    dim: [u32; 2],
    canvas: Area,
    scale: i32,
    colors: usize,
}

impl Layout {
    fn new(dim: [u32; 2], colors: usize) -> Result<Self, String> {
        if dim.iter().any(|&axis| axis == 0 || axis > MAX_DIM) {
            return Err(format!(
                "Practice canvas sides must be between 1 and {MAX_DIM} pixels."
            ));
        }
        if !(1..=MAX_COLORS).contains(&colors) {
            return Err(format!(
                "Practice supports up to {MAX_COLORS} distinct RGBA swatches."
            ));
        }
        let scale = (MAX_DIM / dim[0].max(dim[1])) as i32;
        let [w, h] = dim.map(|axis| axis as i32 * scale);
        Ok(Self {
            dim,
            canvas: Area::new(
                16 + (MAX_DIM as i32 - w) / 2,
                46 + (MAX_DIM as i32 - h) / 2,
                w,
                h,
            ),
            scale,
            colors,
        })
    }

    fn pixel(self, pos: [u32; 2]) -> Area {
        Area::new(
            self.canvas.origin[0] + pos[0] as i32 * self.scale,
            self.canvas.origin[1] + pos[1] as i32 * self.scale,
            self.scale,
            self.scale,
        )
    }

    fn hit_canvas(self, point: Point) -> Option<[u32; 2]> {
        self.canvas.contains(point).then(|| {
            std::array::from_fn(|axis| {
                ((point[axis] - self.canvas.origin[axis]) / self.scale) as u32
            })
        })
    }

    fn target(self, step: CalibrationStep) -> Area {
        match step {
            CalibrationStep::CanvasFirst => self.pixel([0, 0]),
            CalibrationStep::CanvasLast => self.pixel(self.dim.map(|axis| axis - 1)),
            CalibrationStep::PaletteFirst => PALETTE.button(0),
            CalibrationStep::PaletteLast => PALETTE.button(self.colors - 1),
        }
    }

    fn fits(self, client: Area) -> bool {
        [
            self.canvas,
            PALETTE.button(0),
            PALETTE.button(self.colors - 1),
            RADII.button(RADIUS_COUNT - 1),
            CLIENT,
        ]
        .into_iter()
        .all(|area| {
            client.contains(area.origin)
                && client.contains(std::array::from_fn(|i| area.origin[i] + area.size[i] - 1))
        })
    }
}

/// Private client coordinates derived only from this window's layout and its own calibration clicks.
#[derive(Clone, Copy)]
struct Geometry {
    layout: Layout,
    points: [Point; 4],
}

impl Geometry {
    fn verify(layout: Layout, client: Area, captured: [Option<Point>; 4]) -> Result<Self, String> {
        if !layout.fits(client) {
            return Err(
                "The practice editor client area does not fit its canvas and controls.".into(),
            );
        }
        let mut points = CalibrationStep::ALL.map(|step| layout.target(step).center());
        if captured.iter().any(Option::is_some) {
            for step in CalibrationStep::ALL {
                let point = captured[step.index()]
                    .ok_or("Capture all four marked practice points before confirming.")?;
                if !layout.target(step).contains(point) {
                    return Err(
                        "A calibration point no longer lands inside its marked practice control."
                            .into(),
                    );
                }
                points[step.index()] = point;
            }
        }
        Ok(Self { layout, points })
    }

    fn pixel(self, pos: [u32; 2]) -> Option<Point> {
        if (0..2).any(|axis| pos[axis] >= self.layout.dim[axis]) {
            return None;
        }
        let first = self.points[CalibrationStep::CanvasFirst.index()];
        let last = self.points[CalibrationStep::CanvasLast.index()];
        Some(std::array::from_fn(|axis| {
            lerp(
                first[axis],
                last[axis],
                pos[axis] as i32,
                self.layout.dim[axis] as i32 - 1,
            )
        }))
    }

    fn swatch(self, index: usize) -> Point {
        let first = CalibrationStep::PaletteFirst;
        let last = CalibrationStep::PaletteLast;
        let first_center = self.layout.target(first).center();
        let last_center = self.layout.target(last).center();
        let center = PALETTE.button(index).center();
        let pos = PALETTE.pos(index);
        let max = PALETTE.pos(self.layout.colors - 1);
        std::array::from_fn(|axis| {
            let a = self.points[first.index()][axis] - first_center[axis];
            let b = self.points[last.index()][axis] - last_center[axis];
            center[axis] + lerp(a, b, pos[axis].min(max[axis]), max[axis])
        })
    }
}

fn lerp(first: i32, last: i32, pos: i32, max: i32) -> i32 {
    if max == 0 {
        first
    } else {
        first + (last - first) * pos / max
    }
}

fn over_paper([r, g, b, a]: Color) -> [u8; 3] {
    let alpha = u32::from(a);
    std::array::from_fn(|i| {
        ((u32::from([r, g, b][i]) * alpha + u32::from(PAPER[i]) * (255 - alpha) + 127) / 255) as u8
    })
}

fn bgr([r, g, b]: [u8; 3]) -> [u8; 4] {
    [b, g, r, 0]
}

struct Raster {
    image: RgbaImage,
    dib: Vec<[u8; 4]>,
}

impl Raster {
    fn new([width, height]: [u32; 2]) -> Self {
        Self {
            image: RgbaImage::new(width, height),
            dib: vec![bgr(PAPER); (width * height) as usize],
        }
    }

    fn clear(&mut self) {
        let rgba: &mut [u8] = self.image.as_mut();
        rgba.fill(0);
        self.dib.fill(bgr(PAPER));
    }

    /// Sweep the discrete brush between successive mouse coordinates. Axis sweeps are one span per row.
    fn paint(&mut self, from: [u32; 2], to: [u32; 2], radius: u8, color: Color) -> bool {
        let [mut x, mut y] = from.map(|value| value as i32);
        let [end_x, end_y] = to.map(|value| value as i32);
        let stamp = Stamp {
            radius: i32::from(radius),
            rgba: color,
            dib: bgr(over_paper(color)),
        };
        if x == end_x || y == end_y {
            return self.axis(
                [x.min(end_x), y.min(end_y)],
                [x.max(end_x), y.max(end_y)],
                stamp,
            );
        }
        let dx = (end_x - x).abs();
        let dy = -(end_y - y).abs();
        let sx = (end_x - x).signum();
        let sy = (end_y - y).signum();
        let mut error = dx + dy;
        let mut changed = false;
        loop {
            changed |= self.axis([x, y], [x, y], stamp);
            if [x, y] == [end_x, end_y] {
                return changed;
            }
            let twice = 2 * error;
            if twice >= dy {
                error += dy;
                x += sx;
            }
            if twice <= dx {
                error += dx;
                y += sy;
            }
        }
    }

    fn axis(&mut self, [left, top]: Point, [right, bottom]: Point, stamp: Stamp) -> bool {
        let (width, height) = self.image.dimensions();
        let radius = stamp.radius;
        let bytes: &mut [u8] = self.image.as_mut();
        let rgba = bytes.as_chunks_mut::<4>().0;
        let mut changed = false;
        for y in (top - radius).max(0)..(bottom + radius + 1).min(height as i32) {
            let dy = (top - y).max(y - bottom).max(0);
            let span = ((radius * radius - dy * dy) as u32).isqrt() as i32;
            let row = y as usize * width as usize;
            let start = row + (left - span).max(0) as usize;
            let end = row + (right + span + 1).min(width as i32) as usize;
            for (pixel, dib) in rgba[start..end].iter_mut().zip(&mut self.dib[start..end]) {
                if *pixel != stamp.rgba {
                    *pixel = stamp.rgba;
                    *dib = stamp.dib;
                    changed = true;
                }
            }
        }
        changed
    }
}

#[derive(Clone, Copy)]
struct Stamp {
    radius: i32,
    rgba: Color,
    dib: [u8; 4],
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manual_corner_offsets_cannot_change_native_hit_targets() {
        let layout = Layout::new([7, 9], 241).unwrap();
        let points = CalibrationStep::ALL.map(|step| {
            let target = layout.target(step);
            Some(
                if matches!(
                    step,
                    CalibrationStep::CanvasFirst | CalibrationStep::PaletteFirst
                ) {
                    target.origin
                } else {
                    std::array::from_fn(|i| target.origin[i] + target.size[i] - 1)
                },
            )
        });
        let geometry = Geometry::verify(layout, CLIENT, points).unwrap();
        for y in 0..layout.dim[1] {
            for x in 0..layout.dim[0] {
                assert_eq!(
                    layout.hit_canvas(geometry.pixel([x, y]).unwrap()),
                    Some([x, y])
                );
            }
        }
        for index in 0..layout.colors {
            assert_eq!(
                PALETTE.hit(geometry.swatch(index), layout.colors),
                Some(index)
            );
        }
        assert_eq!(geometry.pixel(layout.dim), None);
        assert!(Geometry::verify(layout, CLIENT.outset(-1), [None; 4]).is_err());
    }

    #[test]
    fn native_brush_clips_disk_spans_and_preserves_rgba() {
        let mut raster = Raster::new([7, 5]);
        let color = [52, 200, 247, 128];
        assert!(raster.paint([0, 0], [3, 0], 2, color));
        assert!(!raster.paint([3, 0], [0, 0], 2, color));
        let actual: Vec<_> = raster
            .image
            .rows()
            .map(|pixels| pixels.map(|p| p[3]).collect::<Vec<_>>())
            .collect();
        assert_eq!(
            actual,
            [
                [128, 128, 128, 128, 128, 128, 0],
                [128, 128, 128, 128, 128, 0, 0],
                [128, 128, 128, 128, 0, 0, 0],
                [0; 7],
                [0; 7],
            ]
        );
        assert_eq!(raster.image.get_pixel(4, 1).0, color);
        assert_eq!(raster.dib[7 + 4], bgr(over_paper(color)));
        assert_eq!(raster.dib[7 + 5], bgr(PAPER));
    }

    #[test]
    fn manual_diagonal_interpolates_instead_of_filling_its_box() {
        let mut raster = Raster::new([6, 6]);
        raster.paint([4, 1], [1, 4], 0, [0, 0, 0, 255]);
        let points: Vec<_> = raster
            .image
            .enumerate_pixels()
            .filter_map(|(x, y, p)| (p[3] != 0).then_some((x, y)))
            .collect();
        assert_eq!(points, [(4, 1), (3, 2), (2, 3), (1, 4)]);
    }
}
