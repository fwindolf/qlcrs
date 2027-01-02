//! How loud a sound is, as a picture.

use gpui_kit::*;
use qlcrs_core::Waveform;

/// Which channels of a sound are drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sides {
    Left,
    Right,
    Both,
}

/// One line for each pixel, from the middle up and down.
pub fn draw_wave(
    wave: &Waveform,
    sides: Sides,
    bounds: Bounds<Pixels>,
    ms: impl Fn(f32) -> u32,
    colour: Rgba,
    window: &mut Window,
) {
    let visible = window.content_mask().bounds.intersect(&bounds);
    let right = wave.right.as_ref().unwrap_or(&wave.left);
    let all: &[&Vec<u8>] = match sides {
        Sides::Left => &[&wave.left],
        Sides::Right => &[right],
        Sides::Both => &[&wave.left, right],
    };
    let height = bounds.size.height / all.len() as f32;
    let first = f32::from(visible.left() - bounds.left()).floor() as u32;
    let last = f32::from(visible.right() - bounds.left()).ceil().max(0.0) as u32;
    let step = wave.step_ms.max(1);
    for (row, levels) in all.iter().enumerate() {
        let middle = bounds.top() + height * (row as f32 + 0.5);
        for column in first..last {
            let from = (ms(column as f32) / step) as usize;
            let to = ((ms(column as f32 + 1.0) / step) as usize).max(from + 1).min(levels.len());
            let Some(level) = levels.get(from..to).and_then(|levels| levels.iter().max()) else {
                break;
            };
            let half = height * (f32::from(*level) / 510.0);
            let from = point(bounds.left() + px(column as f32), middle - half);
            window.paint_quad(fill(
                Bounds::new(from, size(px(1.0), (half * 2.0).max(px(1.0)))),
                colour,
            ));
        }
    }
}
