//! All patterns as small pictures to choose from, in the modern look.

use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::h_flex;
use gpui_kit::*;
use qlcrs_core::{Pattern, PatternRef, PatternSource as _, Pixels as Picture};

use super::MatrixEditor;
use crate::functions::inspector::tile;
use crate::shared::choice::Choice;
use crate::shared::patterns::{self, entry};
use crate::theme::{on_dark, sizes};

const WIDTH: u32 = 16;
const HEIGHT: u32 = 6;
/// Patterns change step by step, and some only show what they are after many.
const MOST_STEPS: i32 = 60;
/// White on black, so that nobody takes them for the colours of the matrix.
const COLOURS: [u32; 5] = [0xffff_ffff, 0xff60_6060, 0xffa0_a0a0, 0xff40_4040, 0xff80_8080];
const IN_A_ROW: usize = 6;

/// By the name of the script. Kept while the program runs, because every matrix has the same.
#[derive(Default)]
struct Pictures(BTreeMap<String, Arc<Picture>>);

impl Global for Pictures {}

fn draw(mut pattern: Box<dyn Pattern>) -> Option<Picture> {
    let used = pattern.colour_count().min(COLOURS.len());
    pattern.set_colours(&COLOURS[..used]);
    let steps = pattern.step_count(WIDTH, HEIGHT).clamp(1, MOST_STEPS);
    let pictures =
        (0..steps).map_while(|step| pattern.draw(WIDTH, HEIGHT, COLOURS[0] & 0xff_ffff, step));
    // All dark or all lit says the least.
    pictures.min_by_key(|picture| {
        let lit = picture.iter().flatten().filter(|&&pixel| pixel & 0xff_ffff != 0).count();
        lit.abs_diff((WIDTH * HEIGHT / 2) as usize)
    })
}

impl MatrixEditor {
    /// Draws the patterns that have no picture yet, one after the other.
    pub(super) fn draw_gallery(&mut self, cx: &mut Context<Self>) {
        if !self.has_inspector || self.drawing.is_some() || self.library.is_none() {
            return;
        }
        let (session, drawing) = (self.session.clone(), self.patterns.clone());
        let known = cx.default_global::<Pictures>();
        let missing = patterns::all(&self.show, self.library.as_ref()).into_iter();
        let missing: Vec<_> = missing
            .filter_map(|choice| match choice.value {
                PatternRef::Script(name) if !known.0.contains_key(&name) => Some(name),
                _ => None,
            })
            .collect();
        self.drawing = Some(cx.spawn(async move |this, cx| {
            for name in missing {
                let Some(script) = patterns::script(&session, &name, cx).await else { continue };
                let mut source = drawing.clone();
                let picture = cx.background_spawn(async move { draw(source.script(&script)?) });
                // One that fails keeps an empty tile with its name.
                let picture = Arc::new(picture.await.unwrap_or_default());
                let kept = this.update(cx, |_, cx| {
                    cx.default_global::<Pictures>().0.insert(name, picture);
                    cx.notify();
                });
                // The editor may be closed by now.
                if kept.is_err() {
                    return;
                }
            }
            // Patterns can appear later.
            _ = this.update(cx, |this, _| this.drawing = None);
        }));
    }

    /// Scrolls to the pattern that the matrix has.
    pub(super) fn reveal_pattern(&self) {
        let Some(matrix) = self.matrix() else { return };
        let (all, now) = (patterns::all(&self.show, self.library.as_ref()), entry(&matrix.pattern));
        if let Some(at) = all.iter().position(|choice| choice.value == now) {
            self.gallery_scroll.scroll_to_item(at / IN_A_ROW, ScrollStrategy::Nearest);
        }
    }

    pub(super) fn gallery(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let all = Rc::new(patterns::all(&self.show, self.library.as_ref()));
        let rows = all.len().div_ceil(IN_A_ROW);
        let this = cx.entity();
        uniform_list("patterns", rows, move |rows, _, cx| {
            let row = |row: usize, cx: &mut App| {
                let start = row * IN_A_ROW;
                let tiles = (start..start + IN_A_ROW).map(|at| match all.get(at) {
                    Some(choice) => this.update(cx, |this, cx| this.pattern_tile(at, choice, cx)),
                    // The last row has the same widths.
                    None => div().flex_1().px_1().into_any_element(),
                });
                let tiles: Vec<_> = tiles.collect();
                h_flex().w_full().h(sizes(cx).tile + rems(1.25)).gap_1().children(tiles)
            };
            rows.map(|at| row(at, cx)).collect::<Vec<_>>()
        })
        .track_scroll(&self.gallery_scroll)
        .size_full()
    }

    fn pattern_tile(
        &self,
        at: usize,
        choice: &Choice<PatternRef>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_chosen = self.matrix().is_some_and(|matrix| entry(&matrix.pattern) == choice.value);
        let picture = match &choice.value {
            PatternRef::Script(name) => cx.default_global::<Pictures>().0.get(name).cloned(),
            other => Some(Arc::new(of_built_in(other))),
        };
        // White lamps could not be told from a light ground.
        let (ground, off) = (on_dark(cx).ground, on_dark(cx).raised);
        let paint = move |area: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
            window.paint_quad(fill(area, ground));
            let cell = (area.size.width / WIDTH as f32).min(area.size.height / HEIGHT as f32);
            let all = size(cell * WIDTH as f32, cell * HEIGHT as f32);
            let start = Bounds::centered_at(area.center(), all).origin;
            for (x, y) in (0..HEIGHT).flat_map(|y| (0..WIDTH).map(move |x| (x, y))) {
                let pixel = picture.as_ref().and_then(|it| it.get(y as usize)?.get(x as usize));
                let pixel = pixel.map_or(0, |pixel| pixel & 0xff_ffff);
                let colour = if pixel == 0 { off } else { rgb(pixel) };
                let place = start + point(cell * x as f32, cell * y as f32);
                let lamp = Bounds::new(place, size(cell * 0.85, cell * 0.85));
                window.paint_quad(fill(lamp, colour));
            }
        };
        let picture = canvas(|_, _, _| (), paint).w_full().h(rems(2.25));
        let pattern = choice.value.clone();
        tile(("pattern-of", at), choice.title.clone(), is_chosen, picture, cx)
            // The longest names differ only at their ends.
            .h(sizes(cx).tile + rems(1.0))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.use_pattern(pattern.clone(), window, cx);
            }))
            .into_any_element()
    }
}

/// What has no script: full, some letters, a hill below a sun, and bars.
fn of_built_in(pattern: &PatternRef) -> Picture {
    let rows: [&str; HEIGHT as usize] = match pattern {
        PatternRef::Text(_) => [
            "................",
            "...###...###....",
            "..#...#..#..#...",
            "..#####..###....",
            "..#...#..#..#...",
            "..#...#..###....",
        ],
        PatternRef::Picture(_) => [
            "................",
            "..##......#.....",
            "..##.....###....",
            "....#...#####...",
            "...###.#######..",
            "..############..",
        ],
        PatternRef::Sound => [
            "...#............",
            "...#..#.........",
            ".#.#..#..#......",
            ".###.##..#.#....",
            ".######.##.##.#.",
            ".##############.",
        ],
        _ => ["################"; HEIGHT as usize],
    };
    let light = |pixel| if pixel == '#' { 0xff_ffff } else { 0 };
    rows.map(|row| row.chars().map(light).collect()).to_vec()
}
