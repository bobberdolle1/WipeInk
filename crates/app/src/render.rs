use std::{
    borrow::Cow,
    sync::{Arc, Condvar, Mutex, mpsc},
    thread::{self, JoinHandle},
};

use eframe::egui;
use image::RgbaImage;
use wipeink_core::{
    art, body, plan,
    project::{Project, Source},
};

pub(crate) struct Rendered {
    /// Selected asset and adjusted sketch, independent of the output source.
    pub selected: Option<(usize, Arc<RgbaImage>)>,
    /// Unquantized output shared by painting, PNG export and the plan below.
    pub high_res: Option<Arc<RgbaImage>>,
    pub plan: Result<Arc<plan::Plan>, String>,
    pub elapsed: std::time::Duration,
}

struct Job {
    generation: u64,
    project: Project,
}

#[derive(Default)]
struct Control {
    pending: Option<Job>,
    stop: bool,
}

pub(crate) struct Worker {
    queue: Arc<(Mutex<Control>, Condvar)>,
    rx: mpsc::Receiver<(u64, Rendered)>,
    thread: Option<JoinHandle<()>>,
}

impl Worker {
    pub(crate) fn new(ctx: egui::Context) -> Self {
        let queue = Arc::new((Mutex::new(Control::default()), Condvar::new()));
        let (tx, rx) = mpsc::channel();
        let shared = Arc::clone(&queue);
        let thread = thread::spawn(move || {
            let (gate, ready) = &*shared;
            loop {
                let mut control = ready
                    .wait_while(gate.lock().unwrap(), |state| {
                        state.pending.is_none() && !state.stop
                    })
                    .unwrap();
                if control.stop {
                    break;
                }
                let job = control.pending.take().unwrap();
                drop(control);
                let generation = job.generation;
                let output = render(&job.project);
                if tx.send((generation, output)).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
        Self {
            queue,
            rx,
            thread: Some(thread),
        }
    }

    pub(crate) fn submit(&self, generation: u64, project: &Project) {
        let (gate, ready) = &*self.queue;
        gate.lock().unwrap().pending = Some(Job {
            generation,
            project: project.clone(),
        });
        ready.notify_one();
    }

    pub(crate) fn take_latest(&self, generation: u64) -> Option<Rendered> {
        self.rx
            .try_iter()
            .filter_map(|(id, result)| (id == generation).then_some(result))
            .last()
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let (gate, ready) = &*self.queue;
        gate.lock().unwrap().stop = true;
        ready.notify_one();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn process_layer(project: &Project, index: usize) -> RgbaImage {
    let layer = &project.layers[index];
    let limit = match project.source {
        Source::Selected => art::MAX_PROCESS_SIDE,
        Source::Flat | Source::Mannequin => body::WIDTH.max(body::HEIGHT),
    };
    let mut image = art::process(&project.assets[layer.asset].image, &layer.settings, limit);
    if layer.opacity < 1.0 {
        for pixel in image.pixels_mut() {
            pixel[3] = (f32::from(pixel[3]) * layer.opacity).round() as u8;
        }
    }
    image
}

fn selected_sketch(project: &Project) -> Option<(usize, Arc<RgbaImage>)> {
    let layer = project.layers.get(project.selected)?;
    (layer.visible && layer.opacity > 0.0).then(|| {
        (
            layer.asset,
            Arc::new(process_layer(project, project.selected)),
        )
    })
}

fn composition(project: &Project, selected: Option<&RgbaImage>) -> Option<Arc<RgbaImage>> {
    if project.layers.is_empty() {
        return None;
    }
    let mannequin = project.source == Source::Mannequin;
    let processed: Vec<_> = project
        .layers
        .iter()
        .enumerate()
        .filter(|(_, layer)| {
            layer.visible
                && layer.opacity > 0.0
                && (!mannequin || layer.placement.region.visible_in(project.view))
        })
        .map(|(index, layer)| {
            let image = match selected {
                Some(sketch) if index == project.selected => Cow::Borrowed(sketch),
                _ => Cow::Owned(process_layer(project, index)),
            };
            (image, &layer.placement)
        })
        .collect();
    let layers = processed
        .iter()
        .map(|(art, placement)| (art.as_ref(), *placement));
    Some(Arc::new(if mannequin {
        body::compose(project.view, layers)
    } else {
        body::compose_flat(layers)
    }))
}

/// Unquantized output for library previews, without preparing a paint plan.
pub(crate) fn preview(project: &Project) -> Option<Arc<RgbaImage>> {
    match project.source {
        Source::Selected => selected_sketch(project).map(|(_, image)| image),
        Source::Flat | Source::Mannequin => composition(project, None),
    }
}

fn render(project: &Project) -> Rendered {
    let started = std::time::Instant::now();
    let selected = selected_sketch(project);
    let sketch = selected.as_ref().map(|(_, sketch)| sketch);
    let high_res = match project.source {
        Source::Selected => sketch.cloned(),
        Source::Flat | Source::Mannequin => composition(project, sketch.map(Arc::as_ref)),
    };
    let target = high_res
        .as_deref()
        .map_or_else(RgbaImage::default, |image| {
            art::quantize(image, &project.palette, project.dither)
        });
    let plan = if target.pixels().any(|pixel| pixel[3] != 0) {
        plan::plan(&target, project.quality, project.custom_radius)
            .map(Arc::new)
            .map_err(|error| error.to_string())
    } else {
        Err("This target contains no visible ink. Choose a visible region, or restore some artwork.".into())
    };
    Rendered {
        selected,
        high_res,
        plan,
        elapsed: started.elapsed(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wipeink_core::project::{self, Asset, Layer};

    fn layers() -> Project {
        let mut project = Project {
            selected: 1,
            quality: plan::Quality::HighQuality,
            ..Project::default()
        };
        for (color, region) in [
            ([240, 16, 16, 255], body::Region::Chest),
            ([0, 40, 255, 255], body::Region::UpperBack),
        ] {
            let asset = project.assets.len();
            project.assets.push(Asset {
                name: region.label().into(),
                image: Arc::new(RgbaImage::from_pixel(600, 32, image::Rgba(color))),
            });
            project.layers.push(Layer {
                asset,
                placement: body::Placement {
                    region,
                    mode: body::Mode::Fill,
                    ..body::Placement::default()
                },
                ..Layer::default()
            });
        }
        project
    }

    fn assert_plan_matches(output: &Rendered, project: &Project) {
        let image = output.high_res.as_deref().unwrap();
        let target = art::quantize(image, &project.palette, project.dither);
        assert_eq!(output.plan.as_ref().unwrap().preview(), &target);
    }

    #[test]
    fn selected_sketch_plans_the_full_resolution_adjusted_layer() {
        let mut project = layers();
        project.layers[1].settings.rotation = 1;
        let output = render(&project);
        let image = output.high_res.as_deref().unwrap();
        assert_eq!(image.dimensions(), (32, 600));
        assert_eq!(image[(0, 0)], project.assets[1].image[(0, 0)]);
        assert_plan_matches(&output, &project);
    }

    #[test]
    fn flat_pack_reopens_with_both_layers_and_selected_sketch_for_editing() {
        let mut project = layers();
        project.source = Source::Flat;
        project.layers[1].placement.offset = [0.0, 0.5];
        let dir = tempfile::tempdir().unwrap();
        let pack = dir.path().join("layers.wipeinkpack");
        project::pack_save(&pack, &project).unwrap();
        let reopened = project::pack_load(&pack).unwrap();
        let output = render(&reopened);
        let image = output.high_res.as_deref().unwrap();
        assert_eq!(image[(0, 0)], project.assets[0].image[(0, 0)]);
        assert_eq!(
            image[(0, body::HEIGHT - 1)],
            project.assets[1].image[(0, 0)]
        );
        let (_, sketch) = output.selected.as_ref().unwrap();
        assert_eq!(sketch[(0, 0)], project.assets[1].image[(0, 0)]);
        assert_plan_matches(&output, &reopened);
    }

    #[test]
    fn hidden_selection_never_leaks_into_output_or_suppresses_other_layers() {
        let mut project = layers();
        project.layers[1].visible = false;
        let output = render(&project);
        assert!(output.high_res.is_none());
        assert!(output.plan.is_err());
        project.layers[0].locked = true;
        project.layers[0].opacity = 0.5;
        for source in [Source::Flat, Source::Mannequin] {
            project.source = source;
            let output = render(&project);
            let ink = output.high_res.as_deref().unwrap();
            assert_eq!(ink[(180, 139)].0, [240, 16, 16, 128]);
            assert_eq!(preview(&project).as_deref(), Some(ink));
            assert_plan_matches(&output, &project);
        }
    }

    #[test]
    fn opacity_multiplies_existing_alpha_before_compositing() {
        let mut project = layers();
        Arc::make_mut(&mut project.assets[1].image)
            .pixels_mut()
            .for_each(|pixel| pixel[3] = 128);
        project.layers[1].opacity = 0.5;
        let selected = preview(&project).unwrap();
        assert_eq!(selected[(0, 0)][3], 64);
        project.source = Source::Flat;
        let flat = preview(&project).unwrap();
        assert_eq!(flat[(180, 240)].0, [180, 22, 76, 255]);
        project.layers[1].opacity = 0.0;
        assert_eq!(preview(&project).unwrap()[(180, 240)].0, [240, 16, 16, 255]);
    }

    #[test]
    fn mannequin_uses_visible_ink_only_and_never_paints_the_backdrop() {
        let mut project = layers();
        project.source = Source::Mannequin;
        for (view, visible) in [(body::View::Front, 0), (body::View::Rear, 1)] {
            project.view = view;
            let output = render(&project);
            let image = output.high_res.as_deref().unwrap();
            assert_eq!(image.dimensions(), (body::WIDTH, body::HEIGHT));
            assert_eq!(image[(0, 0)][3], 0);
            assert_eq!(image[(180, 139)], project.assets[visible].image[(0, 0)]);
            assert_plan_matches(&output, &project);
        }
    }
}
