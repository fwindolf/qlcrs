//! Draws a scanned room, and says where in the room the marked pixels are.
//!
//! `cargo run --release -p qlcrs-stage --example scan -- <scan.ply> <fit.json> <picture.ppm> <from> <at> [<pixel>...]`
//!
//! Places are as `x,y,z` in metres and pixels as `x,y`. The fit is `{"scale": 1, "rotation": [x, y, z, w],
//! "position": [x, y, z]}`, also inside of `splat`.

use std::error::Error;
use std::fs::File;
use std::time::Instant;

use qlcrs_core::RoomScan;
use qlcrs_stage::{Camera, Fit, Scan, Vector};

const SIZE: [usize; 2] = [1204, 900];

fn numbers<const MANY: usize>(text: &str) -> Result<[f32; MANY], Box<dyn Error>> {
    let all = text.split(',').map(str::parse).collect::<Result<Vec<f32>, _>>()?;
    all.try_into().map_err(|_| format!("{text}: needs {MANY} numbers").into())
}

fn main() -> Result<(), Box<dyn Error>> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [scan, fit, picture, from, at, pixels @ ..] = &arguments[..] else {
        return Err("needs <scan.ply> <fit.json> <picture.ppm> <from> <at> [<pixel>...]".into());
    };
    let fit: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(fit)?)?;
    let fit = fit.get("splat").unwrap_or(&fit);
    let list = |name: &str| fit[name].as_array().into_iter().flatten().filter_map(|it| it.as_f64());
    let turn: Vec<f32> = list("rotation").map(|it| it as f32).collect();
    let moved: Vec<f32> = list("position").map(|it| it as f32).collect();
    let fit = RoomScan {
        file: scan.clone(),
        scale: fit["scale"].as_f64().ok_or("no scale")? as f32,
        turn: turn.try_into().map_err(|_| "no rotation")?,
        at: moved.try_into().map_err(|_| "no position")?,
    };
    let fit = Fit::new(&fit).ok_or("no size or direction")?;
    let start = Instant::now();
    let scan = Scan::read(File::open(scan)?)?;
    println!("read in {:.0} ms", start.elapsed().as_secs_f32() * 1000.0);
    let camera = Camera::between(numbers::<3>(from)?.into(), numbers::<3>(at)?.into());
    let start = Instant::now();
    let seen = scan.draw(&fit, &camera, SIZE);
    println!("{} spots in {:.0} ms", scan.len(), start.elapsed().as_secs_f32() * 1000.0);
    let head = format!("P6 {} {} 255\n", SIZE[0], SIZE[1]);
    std::fs::write(picture, [head.as_bytes(), seen.colours.as_flattened()].concat())?;
    for pixel in pixels {
        let Vector { x, y, z } =
            seen.place(numbers(pixel)?).ok_or_else(|| format!("{pixel}: nothing is there"))?;
        println!("{pixel}: {x:.2},{y:.2},{z:.2}");
    }
    Ok(())
}
