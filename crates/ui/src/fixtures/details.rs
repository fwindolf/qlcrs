//! What is known about the selected fixtures.

use std::collections::BTreeSet;
use std::sync::Arc;

use gpui_kit::component::{StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::{Fixture, FixtureId, Show};
use qlcrs_language::{count, tr};

use crate::shared::channel_mark::{channel_kind, channel_mark};
use crate::shared::look::Light;
use crate::shared::parts::{number, universe_name};
use crate::theme::{Colours, colours, sizes};

/// A low window shows at least so many channels and scrolls.
const FEW: usize = 8;

/// The least width of a fact in rems. Two stand side by side wherever there is room.
const FACT: f32 = 11.0;

/// What several fixtures weigh and draw together.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Totals {
    pub fixtures: usize,
    pub channels: usize,
    pub weight_kg: f64,
    pub watts: u32,
    /// Their definition does not say it, so the sum is too low.
    pub without_weight: usize,
    pub without_watts: usize,
}

impl Totals {
    pub fn of(show: &Show, ids: impl IntoIterator<Item = FixtureId>) -> Self {
        let ids: BTreeSet<_> = ids.into_iter().collect();
        let mut totals = Self::default();
        for fixture in ids.iter().filter_map(|id| show.fixtures.get(id)) {
            let physical =
                show.definitions.get(&fixture.def).map(|def| def.physical(&fixture.mode));
            let (weight, watts) = physical.map_or((0.0, 0), |it| (it.weight_kg, it.watts));
            totals.fixtures += 1;
            totals.channels += show.channel_count(fixture);
            totals.weight_kg += weight;
            totals.watts += watts;
            totals.without_weight += usize::from(weight == 0.0);
            totals.without_watts += usize::from(watts == 0);
        }
        totals
    }

    /// Such as `12.5 kg, not known for 3 fixtures`.
    pub fn weight(&self) -> String {
        // Definitions have at most two digits after the point. The sum of them is less exact.
        let kilos = (self.weight_kg * 100.0).round() / 100.0;
        self.known(tr!("{kilos} kg", kilos), self.without_weight)
    }

    pub fn power(&self) -> String {
        self.known(format!("{} W", self.watts), self.without_watts)
    }

    fn known(&self, sum: String, without: usize) -> String {
        match without {
            0 => sum,
            all if all == self.fixtures => tr!("Not known").into(),
            some => tr!(
                "{sum}, not known for {fixtures}",
                sum,
                fixtures = count!(some, "{count} fixture", "{count} fixtures")
            ),
        }
    }
}

/// Such as `001 - 005`, counted from 1.
pub fn address_range(show: &Show, fixture: &Fixture) -> String {
    let first = usize::from(fixture.address) + 1;
    match show.channel_count(fixture) {
        0 | 1 => format!("{first:03}"),
        channels => format!("{first:03} - {:03}", first + channels - 1),
    }
}

pub fn lamp([r, g, b]: Light, colours: &Colours) -> Div {
    // Black on a light background would look like a light of its own, so off is the empty lamp.
    let dark = 1.0 - r.max(g).max(b);
    let Rgba { r: well_r, g: well_g, b: well_b, .. } = colours.well;
    let colour = Rgba { r: r + well_r * dark, g: g + well_g * dark, b: b + well_b * dark, a: 1.0 };
    div().size_4().flex_shrink_0().rounded_full().border_1().border_color(colours.edge).bg(colour)
}

pub(super) fn fact(name: &'static str, value: String, cx: &App) -> Div {
    h_flex()
        .flex_1()
        .flex_basis(relative(0.4))
        .min_w(rems(FACT))
        .items_start()
        .gap_2()
        .child(div().w_24().flex_shrink_0().text_color(colours(cx).ink_muted).child(name))
        .child(number(value).flex_1().min_w_0())
}

pub(super) fn facts() -> Div {
    h_flex().flex_shrink_0().flex_wrap().items_start().gap_x_4().gap_y_1()
}

pub(super) fn heading(name: String) -> Div {
    div().flex_shrink_0().pb_2().text_lg().font_semibold().truncate().child(name)
}

/// Several fixtures: a universe, the selected ones or all.
pub fn totals_view(name: String, totals: &Totals, cx: &App) -> impl IntoElement + use<> {
    v_flex().id("totals").test_support().p_5().gap_1().child(heading(name)).child(
        facts()
            .child(fact(tr!("Fixtures"), totals.fixtures.to_string(), cx))
            .child(fact(tr!("Channels"), totals.channels.to_string(), cx))
            .child(fact(tr!("Weight"), totals.weight(), cx))
            .child(fact(tr!("Power"), totals.power(), cx)),
    )
}

fn columns(line: Div, [channel, dmx, name, kind, value]: [AnyElement; 5]) -> Div {
    line.px_2()
        .gap_3()
        .child(div().w_16().flex_shrink_0().child(channel))
        .child(div().w_12().flex_shrink_0().child(dmx))
        .child(div().flex_1().min_w(rems(7.0)).child(name))
        .child(div().w_24().min_w_0().truncate().child(kind))
        .child(div().w_12().flex_shrink_0().text_right().child(value))
}

/// One fixture, with the values that are sent to it now.
pub fn fixture_view(
    show: &Arc<Show>,
    id: FixtureId,
    fixture: &Fixture,
    lights: Vec<Light>,
    frame: &[u8],
    cx: &App,
) -> impl IntoElement + use<> {
    let colours = colours(cx);
    let def = show.definitions.get(&fixture.def);
    let of_def = |get: fn(&qlcrs_core::FixtureDef) -> &String| {
        def.map_or_else(|| tr!("Not known").to_owned(), |def| get(def).clone())
    };
    let totals = Totals::of(show, [id]);
    let first = usize::from(fixture.address);
    let many = show.channel_count(fixture);
    let values: Vec<_> = (first..first + many).map(|at| frame.get(at).copied()).collect();
    let titles = [tr!("Channel"), "DMX", tr!("Name"), tr!("Type"), tr!("Value")]
        .map(|title| title.into_any_element());
    let channels_of = show.clone();
    let list = uniform_list(
        ("channels", id.0 as usize),
        many,
        move |range: std::ops::Range<usize>, _, cx: &mut App| {
            let fixture = channels_of.fixtures.get(&id);
            let channels = fixture.and_then(|fixture| channels_of.channels(fixture));
            let line = |at: usize| {
                let Some(&channel) = channels.as_ref().and_then(|all| all.get(at)) else {
                    return div().h(sizes(cx).row_sm);
                };
                let name = h_flex()
                    .gap_2()
                    .child(channel_mark(channel, cx))
                    .child(div().min_w_0().truncate().child(channel.name.clone()));
                columns(
                    h_flex().w_full().h(sizes(cx).row_sm),
                    [
                        number((at + 1).to_string()).into_any_element(),
                        number(format!("{:03}", first + at + 1)).into_any_element(),
                        name.into_any_element(),
                        channel_kind(channel).into_any_element(),
                        number(values[at].map_or(String::new(), |value| value.to_string()))
                            .into_any_element(),
                    ],
                )
            };
            range.map(line).collect::<Vec<_>>()
        },
    );
    v_flex()
        .id("fixture-details")
        .test_support()
        .size_full()
        .overflow_y_scroll()
        .p_5()
        .gap_1()
        .child(heading(fixture.name.clone()))
        .when(!lights.is_empty(), |view| {
            let lamps = lights.into_iter().map(|light| lamp(light, colours));
            view.child(h_flex().flex_shrink_0().pb_2().flex_wrap().gap_1().children(lamps))
        })
        .child(
            facts()
                .child(fact(tr!("Manufacturer"), of_def(|def| &def.manufacturer), cx))
                .child(fact(tr!("Model"), of_def(|def| &def.model), cx))
                .child(fact(tr!("Mode"), fixture.mode.clone(), cx))
                .child(fact(tr!("Universe"), universe_name(show, fixture.universe), cx))
                .child(fact(tr!("Address"), address_range(show, fixture), cx))
                .child(fact(tr!("Channels"), many.to_string(), cx))
                .child(fact(tr!("Weight"), totals.weight(), cx))
                .child(fact(tr!("Power"), totals.power(), cx)),
        )
        .child(
            columns(h_flex(), titles)
                .mt_3()
                .h(sizes(cx).row_sm)
                .flex_shrink_0()
                .border_b_1()
                .border_color(colours.line)
                .text_sm()
                .text_color(colours.ink_muted),
        )
        .child(list.flex_1().min_h(sizes(cx).row_sm * many.min(FEW) as f32))
}

#[cfg(test)]
mod tests {
    use super::Totals;

    #[test]
    fn totals_say_what_they_leave_out() {
        let totals = Totals {
            fixtures: 3,
            channels: 12,
            weight_kg: 0.1 + 0.2,
            watts: 0,
            without_weight: 2,
            without_watts: 3,
        };
        assert_eq!(totals.weight(), "0.3 kg, not known for 2 fixtures");
        assert_eq!(totals.power(), "Not known");
        assert_eq!(Totals { without_weight: 0, ..totals }.weight(), "0.3 kg");
    }
}
