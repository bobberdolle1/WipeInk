use super::*;

pub(super) struct Simulation {
    pub surface: Surface,
    pub texture: egui::TextureHandle,
}

pub(super) struct Surface {
    before: RgbaImage,
    predicted: RgbaImage,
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
        Self {
            surface: Surface {
                before: crop,
                predicted: pixels,
            },
            texture,
        }
    }
}

pub(super) struct Placement {
    pub canvas: Canvas,
    pub mapping: Mapping,
    pub shape: BrushShape,
    pub surface: Option<Surface>,
    pub overlap: f32,
    pub brush: Option<BrushRange>,
    pub opacity: u8,
}

pub(super) struct Comparison {
    pub overlay: RgbaImage,
    pub touchup: Option<RgbaImage>,
    pub target_pixels: usize,
    pub matched_pixels: usize,
    pub gaps: usize,
}

fn differs(a: &Rgba<u8>, b: &Rgba<u8>, tolerance: u8) -> bool {
    (0..3).any(|i| a[i].abs_diff(b[i]) > tolerance)
}

impl Surface {
    // Check an evenly spaced sample of untouched background. Changes there
    // suggest a different view or light, not a whole drawing to repeat.
    fn background_changed(&self, frame: &RgbaImage, left: u32, top: u32, tolerance: u8) -> bool {
        let (w, h) = self.before.dimensions();
        let mut samples = 0;
        let mut changed = 0;
        let mut painted = 0;
        for y in (0..h).step_by(h.div_ceil(32) as usize) {
            for x in (0..w).step_by(w.div_ceil(32) as usize) {
                let before = self.before.get_pixel(x, y);
                if !differs(before, self.predicted.get_pixel(x, y), 0) {
                    samples += 1;
                    changed += u32::from(differs(
                        before,
                        frame.get_pixel(left + x, top + y),
                        tolerance,
                    ));
                } else {
                    painted += 1;
                }
            }
        }
        // A small mark translated on a flat surface changes little of the
        // canvas, but exposes an equivalent amount of ink outside its footprint.
        samples >= 8 && (changed * 4 >= samples || (painted > 0 && changed * 2 >= painted))
    }
}

impl Placement {
    pub(super) fn resume_surface(
        &mut self,
        prepared: &external::Prepared,
        cursor: usize,
        previous: Option<&Self>,
    ) {
        if let Some(surface) = &mut self.surface {
            // When continuing in the same window without recapture, the base
            // image still predates the first stroke, not the saved cursor.
            if previous
                .and_then(|p| p.surface.as_ref())
                .is_some_and(|p| p.before == surface.before)
            {
                return;
            }
            surface.predicted = external::surface::simulate_from(
                prepared,
                &surface.before,
                self.canvas.first,
                self.opacity,
                self.overlap,
                cursor,
            );
        }
    }

    /// Check the whole cell, including gaps between rows. A different color
    /// alone doesn't prove a missed stamp: another coat can darken it further.
    pub(super) fn compare(
        &self,
        ink: &RgbaImage,
        frame: &RgbaImage,
        origin: Point,
        tolerance: u8,
    ) -> Comparison {
        let [w, h] = self.mapping.size();
        let pitch = self.mapping.pitch();
        let [left, top] = std::array::from_fn(|i| (self.canvas.first[i] - origin[i]) as u32);
        let shifted = self
            .surface
            .as_ref()
            .is_some_and(|s| s.background_changed(frame, left, top, tolerance));
        let mut result = Comparison {
            overlay: RgbaImage::new(w, h),
            touchup: None,
            target_pixels: 0,
            matched_pixels: 0,
            gaps: 0,
        };
        for (x, y, want) in ink.enumerate_pixels() {
            if want[3] < 128 {
                continue;
            }
            result.target_pixels += 1;
            let center = self.mapping.screen([x, y]).unwrap();
            let [x0, y0] =
                std::array::from_fn(|i| (center[i] - self.canvas.first[i]) as u32 - pitch / 2);
            let mut differences = 0;
            let mut bare = 0;
            for v in y0..y0 + pitch {
                for u in x0..x0 + pitch {
                    let predicted = self
                        .surface
                        .as_ref()
                        .map_or(want, |s| s.predicted.get_pixel(u, v));
                    let actual = frame.get_pixel(left + u, top + v);
                    if differs(actual, predicted, tolerance) {
                        differences += 1;
                        if let Some(surface) = &self.surface {
                            let before = surface.before.get_pixel(u, v);
                            if differs(predicted, before, tolerance)
                                && !differs(actual, before, tolerance / 2)
                            {
                                bare += 1;
                            }
                        }
                    }
                }
            }
            let color = if differences * 10 < pitch * pitch {
                result.matched_pixels += 1;
                [95, 210, 145, 160]
            } else if !shifted && (self.surface.is_none() || bare * 10 >= differences * 9) {
                result.gaps += 1;
                result
                    .touchup
                    .get_or_insert_with(|| RgbaImage::new(w, h))
                    .put_pixel(x, y, *want);
                [255, 72, 148, 235]
            } else {
                [255, 190, 62, 210]
            };
            result.overlay.put_pixel(x, y, Rgba(color));
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tattoo_verification_rejects_recoloring_and_moved_background_but_recovers_missing_ink() {
        let canvas = Canvas {
            first: [-2200, 20],
            last: [-2185, 35],
        };
        let ink = Rgba([46, 160, 66, 255]);
        let swatches = [Swatch {
            point: [8, 24],
            color: [46, 160, 66],
        }];
        let mut opts = external::PrepareOptions::new(canvas, 2, &swatches, Mode::Artwork, 0);
        opts.skin_tint = 166;
        opts.substrate = Some(([166, 110, 87], 153));
        opts.fixed_diameter = Some(4);
        let mut design = RgbaImage::new(6, 6);
        design.put_pixel(2, 2, Rgba([79, 74, 38, 255]));
        let plan = external::prepare_with_options(Some(&design), &opts).unwrap();
        let before = RgbaImage::from_pixel(16, 16, Rgba([166, 110, 87, 255]));
        let predicted = external::surface::simulate(&plan, &before, canvas.first, 153, 1.0);
        let placement = Placement {
            canvas,
            mapping: plan.mapping,
            shape: plan.plan.brush_shape,
            overlap: 1.0,
            brush: None,
            opacity: 153,
            surface: Some(Surface {
                before: before.clone(),
                predicted,
            }),
        };
        let verify =
            |frame: &RgbaImage| placement.compare(plan.plan.preview(), frame, canvas.first, 12);
        let mut actual = before.clone();
        for y in 4..8 {
            for x in 4..8 {
                if (5..7).contains(&x) || (5..7).contains(&y) {
                    actual.put_pixel(x, y, Rgba([79, 74, 38, 255]));
                }
            }
        }
        let ok = verify(&actual);
        assert_eq!((ok.target_pixels, ok.matched_pixels), (1, 1));
        assert!(ok.touchup.is_none());
        let lost = verify(&before);
        assert_eq!(lost.gaps, 1);
        assert_eq!(*lost.touchup.unwrap().get_pixel(2, 2), ink);

        for frame in [
            RgbaImage::from_pixel(16, 16, Rgba([62, 30, 20, 255])),
            RgbaImage::from_fn(16, 16, |x, y| *actual.get_pixel((x + 8) % 16, y)),
            RgbaImage::from_fn(16, 16, |x, y| {
                if y < 9 && x < 9 {
                    *before.get_pixel(x, y)
                } else {
                    Rgba([55; 4])
                }
            }),
            RgbaImage::from_fn(16, 16, |x, y| {
                if (5..7).contains(&x) && (5..7).contains(&y) {
                    Rgba([120, 45, 50, 255])
                } else {
                    *actual.get_pixel(x, y)
                }
            }),
        ] {
            let changed = verify(&frame);
            assert_eq!(changed.matched_pixels, 0);
            assert!(changed.touchup.is_none());
            assert_ne!(
                changed.overlay.get_pixel(2, 2),
                lost.overlay.get_pixel(2, 2)
            );
        }
    }

    #[test]
    fn verification_leaves_skin_highlights_open_but_recovers_a_missing_light_pigment() {
        for (d, span) in [(4, 34), (5, 36)] {
            let canvas = Canvas {
                first: [0; 2],
                last: [span; 2],
            };
            let swatches = [
                Swatch {
                    point: [48, 4],
                    color: [15; 3],
                },
                Swatch {
                    point: [48, 8],
                    color: [210; 3],
                },
            ];
            let mut opts =
                external::PrepareOptions::new(canvas, 2, &swatches, Mode::SkinHighlights, 0);
            let skin = Rgba([190, 142, 110, 255]);
            opts.substrate = Some(([190, 142, 110], 31));
            opts.skin_tint = 166;
            opts.fixed_diameter = Some(d);
            opts.layer_stroke_limit = Some(500);
            let image = RgbaImage::from_fn(16, 16, |x, _| {
                Rgba(match x {
                    0..=4 => [20, 12, 8, 255],
                    5..=10 => [245, 220, 210, 255],
                    _ => [151, 110, 90, 255],
                })
            });
            let mut prepared = external::prepare_with_options(Some(&image), &opts).unwrap();
            let target = prepared.take_verification_ink();
            let side = span as u32 + 1;
            let before = RgbaImage::from_pixel(side, side, skin);
            let predicted = external::surface::simulate(&prepared, &before, canvas.first, 31, 1.0);
            let [x, y] = prepared.mapping.screen([7, 7]).unwrap();
            assert_eq!(*predicted.get_pixel(x as u32, y as u32), skin);
            let mut frame = predicted.clone();
            let placement = Placement {
                canvas,
                mapping: prepared.mapping,
                shape: prepared.plan.brush_shape,
                surface: Some(Surface { before, predicted }),
                overlap: 1.0,
                brush: None,
                opacity: 31,
            };
            let [x, y] = placement.mapping.screen([13, 7]).unwrap();
            for v in y - 1..=y {
                for u in x - 1..=x {
                    frame.put_pixel(u as u32, v as u32, skin);
                }
            }
            let check = placement.compare(&target, &frame, canvas.first, 12);
            assert_eq!(
                (check.target_pixels, check.matched_pixels, check.gaps),
                (160, 159, 1)
            );
            let repair = check.touchup.unwrap();
            assert_eq!(repair.get_pixel(7, 7)[3], 0);
            assert_eq!(repair.get_pixel(13, 7).0[..3], swatches[1].color);
            opts.mode = Mode::TouchUp { opacity: 31 };
            opts.substrate = None;
            let pass = external::prepare_with_options(Some(&repair), &opts).unwrap();
            assert_eq!(pass.plan.preview(), &repair);
        }
    }

    #[test]
    fn a_gap_between_retained_chair_runs_still_recovers_the_original_ink() {
        for (d, span) in [(4, 34), (5, 36)] {
            let canvas = Canvas {
                first: [-88, 100],
                last: [-88 + span, 100 + span],
            };
            let swatches = [Swatch {
                point: [4, 22],
                color: [46, 160, 66],
            }];
            let mut opts = external::PrepareOptions::new(canvas, 2, &swatches, Mode::Artwork, 0);
            opts.skin_tint = 166;
            opts.fixed_diameter = Some(d);
            opts.layer_stroke_limit = Some(500);
            let ink = Rgba([46, 160, 66, 255]);
            let image = RgbaImage::from_pixel(16, 16, ink);
            let mut prepared = external::prepare_with_options(Some(&image), &opts).unwrap();
            let (x, y, _) = prepared
                .plan
                .preview()
                .enumerate_pixels()
                .find(|(_, _, p)| p[3] == 0)
                .unwrap();
            let target = prepared.take_verification_ink();
            let skin = Rgba([166, 110, 87, 255]);
            let side = span as u32 + 1;
            let before = RgbaImage::from_pixel(side, side, skin);
            let predicted = external::surface::simulate(&prepared, &before, canvas.first, 153, 1.0);
            let mut frame = predicted.clone();
            let placement = Placement {
                canvas,
                mapping: prepared.mapping,
                shape: prepared.plan.brush_shape,
                surface: Some(Surface { before, predicted }),
                overlap: 1.0,
                brush: None,
                opacity: 153,
            };
            let complete = placement.compare(&target, &frame, canvas.first, 12);
            assert_eq!(complete.matched_pixels, 256);
            assert!(complete.touchup.is_none());
            let [cx, cy] = placement.mapping.screen([x, y]).unwrap();
            for v in -1..=0 {
                for u in -1..=0 {
                    frame.put_pixel(
                        (cx + u - canvas.first[0]) as u32,
                        (cy + v - canvas.first[1]) as u32,
                        skin,
                    );
                }
            }
            let result = placement.compare(&target, &frame, canvas.first, 12);
            assert_eq!((result.gaps, result.matched_pixels), (1, 255));
            assert_eq!(*result.touchup.unwrap().get_pixel(x, y), ink);
        }
    }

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
            shape: BrushShape::Disk,
            surface: Some(Surface {
                before: RgbaImage::from_pixel(13, 13, Rgba([155, 118, 80, 255])),
                predicted: reference,
            }),
            overlap: 1.5,
            brush: None,
            opacity: 128,
        };
        let ink = RgbaImage::from_pixel(2, 2, pigment);
        assert_eq!(
            placement
                .compare(&ink, &frame, canvas.first, 12)
                .matched_pixels,
            4
        );
        for x in 0..13 {
            frame.put_pixel(x, 5, Rgba([155, 118, 80, 255]));
        }
        let result = placement.compare(&ink, &frame, canvas.first, 12);
        assert_eq!(result.gaps, 2);
        let touchup = result.touchup.unwrap();
        assert_eq!(*touchup.get_pixel(0, 0), pigment);
        assert_eq!(touchup.get_pixel(0, 1)[3], 0);
    }
}
