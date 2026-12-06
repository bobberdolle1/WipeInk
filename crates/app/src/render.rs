use std::{
    sync::{Arc, Condvar, Mutex, mpsc},
    thread::{self, JoinHandle},
};

use eframe::egui;
use image::RgbaImage;
use wipeink_core::{art, body, plan, project::Project};

pub(crate) struct Rendered {
    pub selected: Option<(usize, usize, RgbaImage)>,
    pub body_ink: RgbaImage,
    pub high_res: Option<RgbaImage>,
    pub plan: Result<Arc<plan::Plan>, String>,
    pub elapsed: std::time::Duration,
}

struct Job {
    generation: u64,
    project: Project,
    selected: usize,
    body_target: bool,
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
                let output = render(job);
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

    pub(crate) fn submit(
        &self,
        generation: u64,
        project: &Project,
        selected: usize,
        body_target: bool,
    ) {
        let (gate, ready) = &*self.queue;
        gate.lock().unwrap().pending = Some(Job {
            generation,
            project: project.clone(),
            selected,
            body_target,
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

fn render(job: Job) -> Rendered {
    let started = std::time::Instant::now();
    let project = &job.project;
    let selected_idx = job.selected.min(project.layers.len().saturating_sub(1));
    let processed: Vec<_> = project
        .layers
        .iter()
        .map(|layer| art::process(&project.assets[layer.asset].image, &layer.settings, 480))
        .collect();
    let body_ink = body::compose(
        project.view,
        processed
            .iter()
            .zip(project.layers.iter().map(|layer| &layer.placement)),
    );
    let selected = processed
        .into_iter()
        .nth(selected_idx)
        .map(|image| (selected_idx, project.layers[selected_idx].asset, image));
    let high_res = if job.body_target {
        (body_ink.width() > 0 && body_ink.height() > 0).then(|| body_ink.clone())
    } else {
        project.layers.get(selected_idx).map(|layer| {
            art::process(
                &project.assets[layer.asset].image,
                &layer.settings,
                art::MAX_PROCESS_SIDE,
            )
        })
    };
    let source = if job.body_target {
        Some(&body_ink)
    } else {
        selected.as_ref().map(|(_, _, image)| image)
    };
    let target = source.map_or_else(RgbaImage::default, |image| {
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
        body_ink,
        high_res,
        plan,
        elapsed: started.elapsed(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wipeink_core::project::{Asset, Layer};

    #[test]
    fn render_uses_full_res_designer_artwork_when_body_target_is_false() {
        let mut project = Project::default();
        let img = RgbaImage::from_pixel(1024, 1024, image::Rgba([220, 80, 40, 255]));
        project.assets.push(Asset {
            name: "BigArt".into(),
            image: Arc::new(img),
        });
        project.layers.push(Layer {
            asset: 0,
            settings: art::Adjustments::default(),
            placement: body::Placement::default(),
        });

        let full_res = render(Job {
            generation: 1,
            project: project.clone(),
            selected: 0,
            body_target: false,
        });
        let hr = full_res.high_res.expect("high_res must exist");
        assert_eq!(hr.dimensions(), (1024, 1024));

        let mannequin = render(Job {
            generation: 2,
            project,
            selected: 0,
            body_target: true,
        });
        let mhr = mannequin.high_res.expect("mannequin high_res");
        assert_eq!(mhr.dimensions(), (body::WIDTH, body::HEIGHT));
    }
}
