//! All fixtures with their address and their light at this moment.

use std::sync::Arc;

use gpui_kit::component::{ActiveTheme as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::*;
use qlcrs_core::{Fixture, Show};

use crate::look::{Light, Look};
use crate::parts::{count, empty, number, panel, title};
use crate::session::Session;
use crate::theme::{Colours, colours, sizes, tabular};

/// A bar with many heads shows the first ones only.
const LIGHTS: usize = 18;

pub struct Fixtures {
    session: Entity<Session>,
    /// What the rows were made from.
    show: Arc<Show>,
    /// By address.
    rows: Vec<Row>,
}

struct Row {
    fixture: Fixture,
    channels: usize,
    look: Look,
}

impl Fixtures {
    pub fn new(session: Entity<Session>, cx: &mut Context<Self>) -> Self {
        cx.observe(&session, |this, session, cx| {
            if !Arc::ptr_eq(&this.show, &session.read(cx).now().show) {
                this.list(cx);
            }
            cx.notify();
        })
        .detach();
        let mut this = Self { session, show: Arc::default(), rows: Vec::new() };
        this.list(cx);
        this
    }

    fn list(&mut self, cx: &mut Context<Self>) {
        self.show = self.session.read(cx).now().show.clone();
        let row = |fixture: &Fixture| Row {
            channels: self.show.channel_count(fixture),
            look: Look::new(&self.show, fixture),
            fixture: fixture.clone(),
        };
        self.rows = self.show.fixtures.values().map(row).collect();
        self.rows.sort_by_key(|row| (row.fixture.universe, row.fixture.address));
    }

    fn row(&self, index: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let Row { fixture, channels, look } = &self.rows[index];
        let def = self.show.definitions.get(&fixture.def);
        let model = match def {
            Some(def) => format!("{} {}", def.manufacturer, def.model),
            None => "Unknown fixture".into(),
        };
        let universe = match self.show.universes.get(&fixture.universe) {
            Some(universe) if !universe.name.is_empty() => universe.name.clone(),
            _ => format!("Universe {}", fixture.universe + 1),
        };
        let first = usize::from(fixture.address) + 1;
        let address = match channels {
            0 | 1 => format!("{}.{first:03}", fixture.universe + 1),
            _ => format!("{}.{first:03} to {:03}", fixture.universe + 1, first + channels - 1),
        };
        let lights = look.lights(&self.session.read(cx).mirror.frames);
        let more = lights.len().saturating_sub(LIGHTS);
        let small = |text: String| {
            div().truncate().text_xs().text_color(theme.muted_foreground).child(text)
        };
        h_flex()
            .id(index)
            .w_full()
            .h(sizes().row_lg)
            .px_4()
            .gap_4()
            .border_b_1()
            .border_color(theme.border)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().font_medium().child(fixture.name.clone()))
                    .child(small(format!("{model}, {}", fixture.mode))),
            )
            .child(
                h_flex()
                    .w(px(200.0))
                    .flex_wrap()
                    .gap_1()
                    .children(lights.into_iter().take(LIGHTS).map(|light| lamp(light, colours(cx))))
                    .children(
                        (more > 0).then(|| small(format!("+{more}")).font_features(tabular())),
                    ),
            )
            .child(
                v_flex()
                    .w(px(170.0))
                    .child(number(address))
                    .child(small(format!("{universe}, {}", count(*channels, "channel")))),
            )
    }
}

fn lamp([r, g, b]: Light, colours: &Colours) -> impl IntoElement {
    // Black on a light background would look like a light of its own, so off is the empty lamp.
    let dark = 1.0 - r.max(g).max(b);
    let Rgba { r: well_r, g: well_g, b: well_b, .. } = colours.well;
    let colour = Rgba { r: r + well_r * dark, g: g + well_g * dark, b: b + well_b * dark, a: 1.0 };
    div().size_4().rounded_full().border_1().border_color(colours.edge).bg(colour)
}

impl Render for Fixtures {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = v_flex().size_full().gap_4().child(title("Fixtures"));
        if self.rows.is_empty() {
            return content.child(empty("No fixtures", "This project has no fixtures.", cx));
        }
        content.child(
            panel(cx).flex_1().min_h_0().overflow_hidden().child(
                uniform_list(
                    "fixtures",
                    self.rows.len(),
                    cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                        range.map(|index| this.row(index, cx)).collect::<Vec<_>>()
                    }),
                )
                .size_full(),
            ),
        )
    }
}
