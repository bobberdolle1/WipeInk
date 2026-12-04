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
    pub target: RgbaImage,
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
        .nth(job.selected)
        .map(|image| (job.selected, project.layers[job.selected].asset, image));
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
        target,
        plan,
        elapsed: started.elapsed(),
    }
}
