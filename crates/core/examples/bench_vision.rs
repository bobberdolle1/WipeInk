//! Measure one synthetic swatch panel at 1080p, 1440p, and 4K. The optional
//! first argument writes the 1080p fixture as a PNG for manual UI verification.

use std::{path::PathBuf, time::Instant};

use image::{Rgba, RgbaImage};
use wipeink_core::vision::detect_grid;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dest = std::env::args_os().nth(1).map(PathBuf::from);
    let expected: Vec<_> = (0..32_u16)
        .map(|i| {
            [
                (29 + i * 31) as u8,
                (77 + i * 97) as u8,
                (109 + i * 47) as u8,
            ]
        })
        .collect();
    for (width, height) in [(1920, 1080), (2560, 1440), (3840, 2160)] {
        let scale = |x: u32| x * width / 1920;
        let mut frame = RgbaImage::from_pixel(width, height, Rgba([23, 24, 28, 255]));
        let mut paint = |x: u32, y: u32, w: u32, h: u32, color: [u8; 3]| {
            for i in scale(y)..scale(y + h) {
                for j in scale(x)..scale(x + w) {
                    frame.put_pixel(j, i, Rgba([color[0], color[1], color[2], 255]));
                }
            }
        };
        paint(53, 67, 1330, 920, [35, 40, 49]);
        paint(1430, 67, 435, 920, [44, 49, 50]);
        paint(445, 330, 540, 540, [74, 65, 58]);
        for (i, &color) in expected.iter().enumerate() {
            paint(
                1490 + (i % 4) as u32 * 83,
                207 + (i / 4) as u32 * 75,
                58,
                52,
                color,
            );
        }
        for i in 0..5 {
            paint(88 + i * 89, 107, 57, 32, [121, 127, 124]);
        }
        let start = Instant::now();
        let output = detect_grid(&frame).ok_or("Grid not found")?;
        let ms = start.elapsed().as_secs_f64() * 1_000.0;
        let swatches = output
            .grid
            .palette("Synthetic panel".into())
            .ok_or("Missing swatches")?;
        let matched = swatches
            .colors
            .iter()
            .zip(&expected)
            .filter(|(a, b)| a == b)
            .count();
        println!(
            "{}x{}: {}x{}, {matched}/{} exact RGB, score {:.1}%, ambiguous {}, {ms:.2} ms",
            width,
            height,
            output.grid.calibration.columns,
            output.grid.calibration.rows,
            expected.len(),
            100.0 * output.confidence,
            output.ambiguous
        );
        assert_eq!(swatches.colors, expected);
        if width == 1920
            && let Some(dest) = &dest
        {
            frame.save(dest)?;
        }
    }
    Ok(())
}
