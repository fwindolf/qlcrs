//! Draws the body of a fixture, so that whoever writes a look file can lay it beside a photo.
//!
//! `cargo run --release -p qlcrs-stage --example lamp -- <file.look.json> <turn> <tilt> <picture.ppm> [<heads>]`
//!
//! The fixture stands with its light forwards, as in its file. The camera goes `turn` degrees around it, and the head
//! is tilted by `tilt`. Every second head is lit.

use std::error::Error;
use std::sync::Arc;

use qlcrs_core::{FixtureLook, StagePlan};
use qlcrs_stage::{Body, Camera, Model, Scene, Vector, draw};

const SIZE: [usize; 2] = [900, 900];

fn main() -> Result<(), Box<dyn Error>> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [file, turn, tilt, picture, rest @ ..] = &arguments[..] else {
        return Err("needs <file.look.json> <turn> <tilt> <picture.ppm> [<heads>]".into());
    };
    let look: FixtureLook = serde_json::from_str(&std::fs::read_to_string(file)?)?;
    look.check()?;
    let heads = rest.first().map_or(Ok(1), |heads| heads.parse())?;
    let model = Model::new(&look, heads);
    let lights: Arc<[_]> =
        (0..heads).map(|head| if head % 2 == 0 { [0.9, 0.05, 0.02] } else { [0.0; 3] }).collect();
    let [x, y, z] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(Vector::from);
    let (sin, cos) = tilt.parse::<f32>()?.to_radians().sin_cos();
    let tilted = [x, y * cos + z * sin, z * cos + y * -sin];
    let floor = Vector::new(2.5, 1.0, 2.5);
    let pivot = floor + y * model.axis.unwrap_or(0.3);
    let body = |solid: &Arc<_>, at, axes| Body {
        solid: Arc::clone(solid),
        at,
        axes,
        lights: lights.clone(),
    };
    let mut bodies: Vec<_> =
        model.heads.iter().map(|(at, solid)| body(solid, pivot + *at, tilted)).collect();
    bodies.push(body(&model.base, floor, [x, y, z]));
    bodies.push(body(&model.arms, pivot, [x, y, z]));
    let corners = || bodies.iter().flat_map(Body::corners);
    let middle =
        corners().fold(Vector::default(), |sum, it| sum + it) * (1.0 / corners().count() as f32);
    let far = corners().map(|it| (it - middle).length()).fold(0.0, f32::max);
    let camera = Camera {
        at: middle,
        turn: turn.parse::<f32>()?.to_radians(),
        lift: 0.05,
        distance: far * 3.2,
    };
    let scene = Scene {
        plan: StagePlan::default(),
        bodies,
        beams: Vec::new(),
        room: 1.0,
        haze: 0.0,
        has_grid: false,
        ..Scene::default()
    };
    let mut bytes = format!("P6 {} {} 255\n", SIZE[0], SIZE[1]).into_bytes();
    for pixel in draw(&scene, None, &camera, SIZE).chunks(4) {
        bytes.extend([pixel[2], pixel[1], pixel[0]]);
    }
    std::fs::write(picture, bytes)?;
    Ok(())
}
