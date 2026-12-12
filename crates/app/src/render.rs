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

fn render(project: &Project) -> Rendered {
    let started = std::time::Instant::now();
    let limit = match project.source {
        Source::Selected => art::MAX_PROCESS_SIDE,
        Source::Flat | Source::Mannequin => body::WIDTH.max(body::HEIGHT),
    };
    let process = |index: usize| {
        let layer = &project.layers[index];
        art::process(&project.assets[layer.asset].image, &layer.settings, limit)
    };
    let selected = project
        .layers
        .get(project.selected)
        .map(|layer| (layer.asset, Arc::new(process(project.selected))));
    let high_res = selected.as_ref().map(|(_, sketch)| {
        if project.source == Source::Selected {
            return Arc::clone(sketch);
        }
        let mannequin = project.source == Source::Mannequin;
        let processed: Vec<_> = project
            .layers
            .iter()
            .enumerate()
            .filter(|(_, layer)| !mannequin || layer.placement.region.visible_in(project.view))
            .map(|(index, layer)| {
                let image = if index == project.selected {
                    Cow::Borrowed(sketch.as_ref())
                } else {
                    Cow::Owned(process(index))
                };
                (image, &layer.placement)
            })
            .collect();
        let layers = processed
            .iter()
            .map(|(art, placement)| (art.as_ref(), *placement));
        Arc::new(if mannequin {
            body::compose(project.view, layers)
        } else {
            body::compose_flat(layers)
        })
    });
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
                settings: art::Adjustments::default(),
                placement: body::Placement {
                    region,
                    mode: body::Mode::Fill,
                    ..body::Placement::default()
                },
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
