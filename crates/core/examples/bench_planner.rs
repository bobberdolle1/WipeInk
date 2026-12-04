//! Run with `cargo run --release -p wipeink-core --example bench_planner -- [scale] [portrait]`.
//! Scale defaults to 1 (small procedural samples). An optional local photograph
//! replaces the procedural portrait; no benchmark input is downloaded.

use std::error::Error;
use std::sync::Arc;
use std::time::{Duration, Instant};

use image::{ImageReader, Rgba, RgbaImage};
use wipeink_core::plan::{Quality, Simulator, SimulatorState, compare_canvases, plan};

type Ink = Rgba<u8>;
const CLEAR: Ink = Rgba([0; 4]);
const BLACK: Ink = Rgba([29, 24, 21, 255]);
const RUST: Ink = Rgba([170, 61, 43, 255]);
const GOLD: Ink = Rgba([223, 148, 67, 255]);
const CREAM: Ink = Rgba([232, 198, 149, 255]);
const TEAL: Ink = Rgba([50, 121, 112, 255]);

struct Sample {
    name: &'static str,
    width: u32,
    height: u32,
    ink: fn(f64, f64) -> Ink,
}

const SAMPLES: [Sample; 8] = [
    Sample {
        name: "black logo",
        width: 111,
        height: 95,
        ink: logo,
    },
    Sample {
        name: "detailed line art",
        width: 137,
        height: 123,
        ink: line_art,
    },
    Sample {
        name: "procedural portrait",
        width: 109,
        height: 145,
        ink: portrait,
    },
    Sample {
        name: "multicolor illustration",
        width: 139,
        height: 125,
        ink: illustration,
    },
    Sample {
        name: "full sleeve",
        width: 77,
        height: 211,
        ink: sleeve,
    },
    Sample {
        name: "full back",
        width: 227,
        height: 187,
        ink: back,
    },
    Sample {
        name: "full-body solid fill",
        width: 213,
        height: 285,
        ink: full_body,
    },
    Sample {
        name: "complex multiregion",
        width: 221,
        height: 267,
        ink: multiregion,
    },
];

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1);
    let scale = args
        .next()
        .map_or(Ok(1), |arg| arg.to_string_lossy().parse::<u32>())?;
    if !(1..=4).contains(&scale) {
        return Err("Scale must be an integer between 1 and 4.".into());
    }
    let photo = args.next();
    if args.next().is_some() {
        return Err("Usage: bench_planner [scale 1..4] [local portrait path]".into());
    }
    println!("Balanced planner vs one write per visible pixel; scale={scale}, one run per sample.");
    println!(
        "Timing excludes input generation, adds real local raster execution, and uses no sleeps."
    );
    println!(
        "{:<24} {:>9} {:>15} {:>20} {:>20} {:>17}",
        "Sample",
        "Size",
        "Strokes p/base",
        "Plan p/base (ms)",
        "Paint p/base (ms)",
        "Error p/base (%)"
    );
    for (i, sample) in SAMPLES.into_iter().enumerate() {
        let width = sample.width * scale;
        let height = sample.height * scale;
        if i == 2
            && let Some(path) = &photo
        {
            let mut image = ImageReader::open(path)?
                .with_guessed_format()?
                .decode()?
                .thumbnail(width, height)
                .into_rgba8();
            // Fixed benchmark palette: four channel levels, up to 64 colors.
            for pixel in image.pixels_mut() {
                for channel in &mut pixel.0[..3] {
                    *channel = ((*channel as u16 + 42) / 85 * 85) as u8;
                }
            }
            report("local portrait", &image)?;
        } else {
            let image = RgbaImage::from_fn(width, height, |x, y| {
                (sample.ink)(
                    2.0 * (f64::from(x) + 0.5) / f64::from(width) - 1.0,
                    2.0 * (f64::from(y) + 0.5) / f64::from(height) - 1.0,
                )
            });
            report(sample.name, &image)?;
        }
    }
    Ok(())
}

fn report(name: &str, target: &RgbaImage) -> Result<(), Box<dyn Error>> {
    let baseline_started = Instant::now();
    let baseline: Vec<_> = target
        .enumerate_pixels()
        .filter(|(_, _, rgba)| rgba[3] != 0)
        .map(|(x, y, rgba)| (x, y, *rgba))
        .collect();
    let baseline_plan = baseline_started.elapsed();
    let baseline_started = Instant::now();
    let mut baseline_preview = RgbaImage::new(target.width(), target.height());
    for &(x, y, rgba) in &baseline {
        baseline_preview.put_pixel(x, y, rgba);
    }
    let baseline_paint = baseline_started.elapsed();
    let baseline_error = compare_canvases(target, &baseline_preview).unwrap().error;

    let plan = Arc::new(plan(target, Quality::Balanced, 0)?);
    let painter_started = Instant::now();
    let mut simulator = Simulator::new(Arc::clone(&plan));
    simulator.start();
    while simulator.state() == SimulatorState::Running {
        simulator.advance(Duration::from_millis(4));
    }
    let paint = painter_started.elapsed();
    let actual_error = compare_canvases(target, simulator.canvas()).unwrap().error;
    if simulator.comparison().error != 0.0 {
        return Err(format!("The simulator did not reproduce the preview for {name}.").into());
    }
    println!(
        "{name:<24} {:>4}x{:<4} {:>6}/{:<8} {:>9.3}/{:<10.3} {:>9.3}/{:<10.3} {:>7.3}/{:<7.3}",
        target.width(),
        target.height(),
        plan.strokes.len(),
        baseline.len(),
        ms(plan.metrics.planning_time),
        ms(baseline_plan),
        ms(paint),
        ms(baseline_paint),
        actual_error * 100.0,
        baseline_error * 100.0,
    );
    Ok(())
}

fn ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1_000.0
}

fn oval(x: f64, y: f64, width: f64, height: f64) -> f64 {
    (x / width).powi(2) + (y / height).powi(2)
}

fn logo(x: f64, y: f64) -> Ink {
    let rim = oval(x, y, 0.78, 0.78);
    let cut = x + 0.52 * y;
    if rim < 1.0 && !(0.58..0.82).contains(&rim) && cut.abs() > 0.11 {
        BLACK
    } else {
        CLEAR
    }
}

fn line_art(x: f64, y: f64) -> Ink {
    let theta = y.atan2(x);
    let r = x.hypot(y);
    let ribs = 0.33 + 0.08 * (theta * 11.0 + r * 9.0).cos();
    let petals = 0.65 + 0.14 * (theta * 7.0).sin();
    if (r - ribs).abs() < 0.009 || (r - petals).abs() < 0.011 || (r - 0.23).abs() < 0.009 {
        BLACK
    } else {
        CLEAR
    }
}

fn portrait(x: f64, y: f64) -> Ink {
    let head = oval(x, y + 0.18, 0.58, 0.68);
    let brow = oval(x.abs() - 0.23, y + 0.27, 0.15, 0.063);
    let mouth = oval(x, y - 0.18 + 0.13 * x.abs(), 0.21, 0.039);
    if head > 1.0 {
        if oval(x, y - 1.09, 0.88, 0.74) < 1.0 {
            TEAL
        } else {
            CLEAR
        }
    } else if brow < 1.0 || mouth < 1.0 || y < -0.62 + 0.20 * (x * 4.0).sin() {
        BLACK
    } else if x + 0.16 * (y * 9.0).cos() > 0.31 {
        RUST
    } else if oval(x + 0.12, y + 0.05, 0.34, 0.44) < 1.0 {
        CREAM
    } else {
        GOLD
    }
}

fn illustration(x: f64, y: f64) -> Ink {
    let theta = y.atan2(x);
    let fur = 0.67 + 0.12 * (theta * 5.0).cos();
    let r = x.hypot(y);
    if r > fur {
        CLEAR
    } else if r > fur - 0.055 || oval(x.abs() - 0.24, y + 0.17, 0.13, 0.105) < 1.0 {
        BLACK
    } else if oval(x, y - 0.19, 0.49, 0.33) < 1.0 {
        CREAM
    } else if theta.sin() < -0.4 {
        GOLD
    } else {
        RUST
    }
}

fn sleeve(x: f64, y: f64) -> Ink {
    if x.abs() > 0.80 - 0.26 * y || y.abs() > 0.95 {
        CLEAR
    } else if (16.0 * x + 21.0 * y + 3.0 * (9.0 * y).sin()).cos() > 0.3 {
        BLACK
    } else if (7.0 * x - 25.0 * y).cos() > 0.65 {
        RUST
    } else {
        CLEAR
    }
}

fn back(x: f64, y: f64) -> Ink {
    let x = x.abs();
    let contour = oval(x - 0.38, y + x * 0.39, 0.49, 0.71);
    if contour > 1.0 || (contour > 0.63 && (10.0 * x + 23.0 * y).cos() > 0.4) {
        CLEAR
    } else if x < 0.16 || contour > 0.82 {
        BLACK
    } else if (11.0 * x - 3.0 * y).cos() > 0.2 {
        RUST
    } else {
        TEAL
    }
}

fn full_body(x: f64, y: f64) -> Ink {
    let x = x.abs();
    let torso = oval(x, y + 0.22, 0.34, 0.44) < 1.0;
    let arm = oval(x - 0.40, y + 0.14 + 0.45 * (0.50 - x), 0.14, 0.48) < 1.0;
    let leg = oval(x - 0.18, y - 0.49, 0.135, 0.44) < 1.0;
    let head = oval(x, y + 0.72, 0.15, 0.20) < 1.0;
    if torso || arm || leg || head {
        BLACK
    } else {
        CLEAR
    }
}

fn multiregion(x: f64, y: f64) -> Ink {
    if full_body(x, y) == CLEAR || x.abs() < 0.024 || y.abs() < 0.025 {
        return CLEAR;
    }
    let phase = 37.0 * (x + 0.5 * (7.0 * y).cos()) + 61.0 * y;
    let ridges = (phase.sin() + (43.0 * x - 50.0 * y).cos()) * 0.5;
    if ridges > 0.5 {
        GOLD
    } else if ridges > 0.0 {
        BLACK
    } else if x > 0.0 && y > 0.0 {
        TEAL
    } else {
        RUST
    }
}
