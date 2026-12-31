//! All fixtures with their address and their light at this moment.

use std::collections::BTreeMap;
use std::sync::Arc;

use gpui_kit::component::{ActiveTheme as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::*;
use qlcrs_core::{Fixture, Show};

use crate::session::Session;
use crate::shared::look::{Light, Look};
use crate::shared::parts::{count, empty, number, panel, title, universe_name};
use crate::theme::{Colours, colours, sizes, tabular};

/// A bar with many heads shows the first ones only.
const LIGHTS: usize = 18;

pub struct Fixtures {
    session: Entity<Session>,
    /// What the rows were made from.
    show: Arc<Show>,
    /// Each universe, followed by its fixtures by address.
    rows: Vec<Row>,
}

enum Row {
    Universe { name: String, fixtures: usize },
    Fixture(FixtureRow),
}

struct FixtureRow {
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
        let mut universes: BTreeMap<u16, Vec<_>> = BTreeMap::new();
        for fixture in self.show.fixtures.values() {
            universes.entry(fixture.universe).or_default().push(FixtureRow {
                channels: self.show.channel_count(fixture),
                look: Look::new(&self.show, fixture),
                fixture: fixture.clone(),
            });
        }
        self.rows.clear();
        for (universe, mut fixtures) in universes {
            fixtures.sort_by_key(|row| row.fixture.address);
            let name = universe_name(&self.show, universe);
            self.rows.push(Row::Universe { name, fixtures: fixtures.len() });
            self.rows.extend(fixtures.into_iter().map(Row::Fixture));
        }
    }

    fn row(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        match &self.rows[index] {
            Row::Universe { name, fixtures } => {
                let colours = colours(cx);
                h_flex()
                    .w_full()
                    .h(sizes().row_lg)
                    .px_4()
                    .pb_2()
                    .gap_2()
                    .items_end()
                    .border_b_1()
                    .border_color(colours.line)
                    .child(div().truncate().font_semibold().child(name.clone()))
                    .child(
                        div()
                            .text_sm()
                            .text_color(colours.ink_muted)
                            .child(count(*fixtures, "fixture")),
                    )
                    .into_any_element()
            }
            Row::Fixture(row) => self.fixture(index, row, cx).into_any_element(),
        }
    }

    fn fixture(
        &self,
        index: usize,
        FixtureRow { fixture, channels, look }: &FixtureRow,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let def = self.show.definitions.get(&fixture.def);
        let model = match def {
            Some(def) => format!("{} {}", def.manufacturer, def.model),
            None => "Unknown fixture".into(),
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
            .id(("fixture", index))
            .test_support()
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
                    .child(small(count(*channels, "channel"))),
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
        let content = v_flex().size_full().p_4().gap_4().child(title("Fixtures"));
        if self.rows.is_empty() {
            return content.child(empty("No fixtures", None, cx));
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
