use super::*;

pub(super) struct Simulation {
    pub pixels: RgbaImage,
    pub texture: egui::TextureHandle,
}

impl Simulation {
    pub(super) fn build(
        ctx: &egui::Context,
        config: &Config,
        prepared: &external::Prepared,
        frame: &RgbaImage,
        opacity: u8,
    ) -> Self {
        let Canvas { first, last } = config.canvas;
        let [left, top] = std::array::from_fn(|i| (first[i] - config.geometry.origin[i]) as u32);
        let width = first[0].abs_diff(last[0]) + 1;
        let height = first[1].abs_diff(last[1]) + 1;
        let crop = image::imageops::crop_imm(frame, left, top, width, height).to_image();
        let pixels = external::surface::simulate(prepared, &crop, first, opacity, config.overlap);
        let size = ctx.input(|i| i.max_texture_side) as u32;
        let texture = if width.max(height) > size {
            let reduced = image::imageops::thumbnail(&pixels, size.min(width), size.min(height));
            widgets::upload(ctx, "simulated-surface", &reduced)
        } else {
            widgets::upload(ctx, "simulated-surface", &pixels)
        };
        Self { pixels, texture }
    }
}

pub(super) struct Placement {
    pub canvas: Canvas,
    pub mapping: Mapping,
    pub simulated: Option<RgbaImage>,
    pub overlap: f32,
    pub brush: Option<BrushRange>,
    pub opacity: u8,
}

impl Placement {
    /// A center sample alone misses continuous stripes between adjacent rows.
    /// Compare a pitch-wide square with the predicted surface, but preserve the
    /// original *ink* (not the blended RGB) for a separately reviewed touch-up.
    pub(super) fn compare(
        &self,
        ink: &RgbaImage,
        frame: &RgbaImage,
        origin: Point,
        tolerance: u8,
    ) -> vision::MissedPixels {
        let [w, h] = self.mapping.size();
        let pitch = self.mapping.pitch();
        let [left, top] = std::array::from_fn(|i| (self.canvas.first[i] - origin[i]) as u32);
        let mut touchup_target = RgbaImage::new(w, h);
        let mut missed_mask = Mask {
            bounds: PixelRect::new(0, 0, w, h),
            size: [w, h],
            marked: vec![false; w as usize * h as usize],
        };
        let mut target_pixels = 0;
        let mut missed_pixels = 0;
        for (x, y, want) in ink.enumerate_pixels() {
            if want[3] < 128 {
                continue;
            }
            target_pixels += 1;
            let center = self.mapping.screen([x, y]).unwrap();
            let [x0, y0] =
                std::array::from_fn(|i| (center[i] - self.canvas.first[i]) as u32 - pitch / 2);
            let mut differences = 0;
            for v in y0..y0 + pitch {
                for u in x0..x0 + pitch {
                    let predicted = self
                        .simulated
                        .as_ref()
                        .map_or(want, |im| im.get_pixel(u, v));
                    let actual = frame.get_pixel(left + u, top + v);
                    if (0..3).any(|i| actual[i].abs_diff(predicted[i]) > tolerance) {
                        differences += 1;
                    }
                }
            }
            if differences * 10 >= pitch * pitch {
                missed_pixels += 1;
                missed_mask.marked[(y * w + x) as usize] = true;
                touchup_target.put_pixel(x, y, *want);
            }
        }
        let matched_pixels = target_pixels - missed_pixels;
        vision::MissedPixels {
            missed_mask,
            touchup_target,
            target_pixels,
            matched_pixels,
            missed_pixels,
            coverage: matched_pixels as f32 / target_pixels.max(1) as f32,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching_centers_do_not_hide_wood_between_rows_or_change_touchup_ink() {
        let canvas = Canvas {
            first: [-20, 10],
            last: [-8, 22],
        };
        let mapping = Mapping::with_overlap(canvas, 4, 1.5).unwrap();
        let pigment = Rgba([0, 130, 0, 255]);
        let surface = Rgba([75, 124, 40, 255]);
        let reference = RgbaImage::from_pixel(13, 13, surface);
        let mut frame = reference.clone();
        let placement = Placement {
            canvas,
            mapping,
            simulated: Some(reference),
            overlap: 1.5,
            brush: None,
            opacity: 128,
        };
        let ink = RgbaImage::from_pixel(2, 2, pigment);
        assert_eq!(
            placement.compare(&ink, &frame, canvas.first, 12).coverage,
            1.0
        );
        for x in 0..13 {
            frame.put_pixel(x, 5, Rgba([155, 118, 80, 255]));
        }
        let result = placement.compare(&ink, &frame, canvas.first, 12);
        assert_eq!(result.missed_pixels, 2);
        assert_eq!(*result.touchup_target.get_pixel(0, 0), pigment);
        assert_eq!(result.touchup_target.get_pixel(0, 1)[3], 0);
    }
}
