//! Draws the faders of channels and of channel groups.

use std::rc::Rc;

use gpui_kit::component::button::Button;
use gpui_kit::component::scroll::{ScrollableElement as _, ScrollbarHandle};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{StyledExt as _, h_flex, h_virtual_list, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::{Colour, DmxChannel, FixtureId, UNIVERSE_SIZE};
use qlcrs_language::tr;

use super::{Desk, Fader, Field, OFF, PER_PAGE, framed};
use crate::icons::QlcIcon;
use crate::shared::channel_mark::channel_mark;
use crate::shared::fader::{channel_fader, percent, value_button};
use crate::shared::parts::{empty, number};
use crate::theme::{colours, sizes};

// In rems, so that everything grows with the text.
const COLUMN: f32 = 2.625;
/// All channels of a page fit into 1280 pixels, in both looks.
const NARROW_COLUMN: f32 = 2.3125;
/// At least as wide as the line of one pixel between two channels.
const BETWEEN: f32 = 0.0625;
const STRIP_PADDING: f32 = 0.5;
const STRIP_GAP: f32 = 0.5;
/// For a name over a single channel.
const NARROWEST_STRIP: f32 = 6.0;

fn strip_width(channels: usize) -> f32 {
    (channels as f32 * (COLUMN + BETWEEN) + 2.0 * STRIP_PADDING).max(NARROWEST_STRIP) + STRIP_GAP
}

/// Grey while it has nothing to do.
fn reset_button(fader: Fader, is_held: bool, what: &'static str, title: &str, cx: &App) -> Button {
    framed(fader.key("reset"), QlcIcon::Close, sizes(cx).sign, what, is_held, cx)
        .w_full()
        .h(sizes(cx).control)
        .accessibility_label(tr!("{what} {name}", what, name = title))
}

/// Leaves room for the scrollbar below.
fn with_scrollbar(list: impl IntoElement, scroll: &(impl ScrollbarHandle + Clone)) -> Div {
    div().size_full().relative().p_2().pb_4().child(list).horizontal_scrollbar(scroll)
}

impl Desk {
    /// The fields of the channels in sight, in their order.
    pub(super) fn shown_channels(&self) -> Vec<Field> {
        let channels: Vec<u16> = match self.by_fixture {
            true => self.patched.channels.keys().copied().collect(),
            false => self.channels_of_page().collect(),
        };
        let field = |channel| Field::Value(Fader::Channel(DmxChannel::new(self.universe, channel)));
        channels.into_iter().map(field).collect()
    }

    fn channels_of_page(&self) -> impl Iterator<Item = u16> + use<> {
        let first = self.page * PER_PAGE;
        (first..(first + PER_PAGE).min(UNIVERSE_SIZE as u32)).map(|channel| channel as u16)
    }

    pub(super) fn page_of_channels(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let columns = self.channels_of_page().map(|channel| {
            let column = self.channel(channel, channel + 1, cx);
            column.min_w(rems(NARROW_COLUMN)).flex_1().into_any_element()
        });
        let columns = columns.collect::<Vec<_>>();
        let columns = h_flex()
            .id("desk-channels")
            .size_full()
            .gap_px()
            .items_stretch()
            .overflow_x_scroll()
            .track_scroll(&self.channels)
            .children(columns);
        with_scrollbar(columns, &self.channels)
    }

    pub(super) fn by_fixture(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let show = self.show(cx).clone();
        if self.patched.fixtures.is_empty() {
            return empty(tr!("No fixtures in this universe"), None, cx)
                .size_full()
                .into_any_element();
        }
        let fixtures = Rc::new(self.patched.fixtures.clone());
        let rem = window.rem_size();
        let widths = fixtures.iter().map(|id| {
            let channels = show.fixtures.get(id).map_or(0, |fixture| show.channel_count(fixture));
            size(rems(strip_width(channels)).to_pixels(rem), px(0.0))
        });
        let widths = Rc::new(widths.collect::<Vec<_>>());
        let list = h_virtual_list(cx.entity(), "desk-strips", widths, move |this, range, _, cx| {
            let strips = fixtures[range].iter();
            strips.filter_map(|&id| this.strip(id, cx)).collect::<Vec<_>>()
        });
        let list = list.track_scroll(&self.strips).size_full();
        with_scrollbar(list, &self.strips).into_any_element()
    }

    fn strip(&self, id: FixtureId, cx: &mut Context<Self>) -> Option<Div> {
        let show = self.show(cx).clone();
        let fixture = show.fixtures.get(&id)?;
        let count = show.channel_count(fixture) as u16;
        let columns = (0..count).map(|channel| {
            // They are counted from the first of the fixture, as in QLC+.
            let address = fixture.address.saturating_add(channel);
            self.channel(address, channel + 1, cx).w(rems(COLUMN)).into_any_element()
        });
        let columns = columns.collect::<Vec<_>>();
        let name = SharedString::from(fixture.name.clone());
        let title = name.clone();
        let strip = v_flex()
            .h_full()
            .flex_1()
            .min_w_0()
            .p(rems(STRIP_PADDING))
            .gap_1()
            .border_1()
            .border_color(colours(cx).line)
            .rounded(sizes(cx).radius_sm)
            .child(
                div()
                    .id(("desk-strip", id.0 as usize))
                    .text_sm()
                    .font_medium()
                    .truncate()
                    .child(name)
                    .tooltip(move |window, cx| Tooltip::new(title.clone()).build(window, cx)),
            )
            .child(h_flex().flex_1().min_h_0().gap_px().items_stretch().children(columns));
        Some(h_flex().size_full().items_stretch().pr(rems(STRIP_GAP)).child(strip))
    }

    /// The fader of a channel of the universe, with its `place` below.
    fn channel(&self, channel: u16, place: u16, cx: &mut Context<Self>) -> Stateful<Div> {
        let colours = colours(cx);
        let dmx = DmxChannel::new(self.universe, channel);
        let fader = Fader::Channel(dmx);
        let show = self.show(cx).clone();
        let known = self.patched.channels.get(&channel).and_then(|&(id, own)| {
            let fixture = show.fixtures.get(&id)?;
            Some((id, &fixture.name, show.channel(id, own)?))
        });
        let about = match &known {
            Some((_, fixture, def)) => format!("{fixture}, {}", def.name),
            None => tr!("No fixture").into(),
        };
        let title = SharedString::from(format!("{}: {about}", channel + 1));
        let mark = match known {
            Some((_, _, def)) => channel_mark(def, cx),
            None => div().size_5().flex_shrink_0().into_any_element(),
        };
        // By the id, as in QLC+, so that a fixture has the same colour on every page.
        let ground = known.map(|(id, ..)| match id.0 % 2 {
            0 => colours.fixture_even,
            _ => colours.fixture_odd,
        });
        let is_held = self.is_held(fader, cx);
        let reset = reset_button(fader, is_held, tr!("Reset channel"), &title, cx)
            .on_click(cx.listener(move |this, _, _, cx| this.reset(dmx, cx)));
        self.column(fader, title, None, Some(mark), cx)
            .id(fader.key("column"))
            .when_some(ground, |column, ground| column.bg(ground))
            .when(is_held, |column| column.bg(colours.held))
            .child(number(place.to_string()).text_xs())
            .child(reset)
    }

    fn colour_of(&self, dmx: DmxChannel, cx: &App) -> Option<Colour> {
        let (id, own) = self.patched.channels.get(&((dmx.0 % UNIVERSE_SIZE as u32) as u16))?;
        self.show(cx).channel(*id, *own)?.colour
    }

    /// A fader with its value above, and `top` above that. What else belongs to it goes below.
    pub(super) fn column(
        &self,
        fader: Fader,
        title: SharedString,
        shown: Option<SharedString>,
        top: Option<AnyElement>,
        cx: &mut Context<Self>,
    ) -> Div {
        let value = self.value_of(fader, cx);
        let shown = shown.unwrap_or_else(|| value.to_string().into());
        let field = Field::Value(fader);
        let is_on = value > 0;
        let value_field = match self.is_typing(field) {
            true => self.typed_field(title.clone(), cx).into_any_element(),
            false => value_button(fader.key("value"), &title, shown, is_on, cx)
                .test_support()
                .bg(colours(cx).raised)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.begin_typing(field, window, cx);
                }))
                .into_any_element(),
        };
        let colour = match fader {
            Fader::Channel(dmx) => self.colour_of(dmx, cx),
            _ => None,
        };
        let travel = &self.travels[usize::from(!matches!(fader, Fader::Channel(_)))];
        let track =
            channel_fader(fader.key("fader"), title.clone(), value..=value, colour, travel, cx)
                .test_support()
                .tooltip(move |window, cx| Tooltip::new(title.clone()).build(window, cx))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        this.hold(fader, event.position.y, cx);
                    }),
                )
                .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                    let key = &event.keystroke;
                    if !key.modifiers.modified() && this.step(fader, &key.key, cx) {
                        cx.stop_propagation();
                    }
                }));
        v_flex()
            .h_full()
            .min_w(rems(COLUMN))
            .flex_shrink_0()
            .px_px()
            .py_1()
            .gap_1()
            .items_center()
            .rounded(sizes(cx).radius_sm)
            .children(top)
            .child(
                v_flex()
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .gap_1()
                    .when(!self.works(fader, cx), |fader| fader.opacity(OFF))
                    .child(value_field)
                    .child(track),
            )
    }

    pub(super) fn groups(&self, cx: &mut Context<Self>) -> AnyElement {
        let show = self.show(cx).clone();
        if show.channels_groups.is_empty() {
            let how = tr!("They are made on the page Fixtures.");
            return empty(tr!("No channel groups"), Some(how), cx).into_any_element();
        }
        let groups = show.channels_groups.iter().map(|(id, group)| {
            let fader = Fader::Group(*id);
            let name = SharedString::from(group.name.clone());
            let shown = percent(self.value_of(fader, cx)).into();
            let is_held = self.is_held(fader, cx);
            let id = *id;
            let reset =
                reset_button(fader, is_held, tr!("Reset all channels of the group"), &name, cx)
                    .on_click(cx.listener(move |this, _, _, cx| this.reset_group(id, cx)));
            // What names of groups differ in is often at their end.
            let title = div()
                .w_full()
                .h(rems(2.5))
                .text_xs()
                .text_center()
                .line_clamp(2)
                .child(name.clone());
            self.column(fader, name, Some(shown), None, cx)
                .w(rems(6.5))
                .border_1()
                .border_color(colours(cx).line)
                .when(is_held, |column| column.bg(colours(cx).held))
                .child(title)
                .child(reset)
                .into_any_element()
        });
        let groups = groups.collect::<Vec<_>>();
        h_flex()
            .id("desk-groups")
            .flex_1()
            .min_h_0()
            .gap_2()
            .items_stretch()
            .overflow_x_scroll()
            .children(groups)
            .into_any_element()
    }
}
