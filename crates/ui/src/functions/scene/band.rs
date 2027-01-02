//! The faders for what is selected, below the tiles or the table of the modern look.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::scroll::{Scrollbar, ScrollbarMode};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Sizable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_language::count;

use super::channels::{Aspect, Channel, Ticked};
use super::inspector::{MOST_ROWS, RowNow};
use super::tiles::shared_start;
use super::{Fader, Reach, SceneEditor, View};
use crate::shared::fader::channel_fader;
use crate::theme::{colours, sizes};

/// The second one has a button for the ranges beside the name.
const COLUMNS: [Rems; 2] = [rems(4.5), rems(6.0)];
/// What is changed most often comes first.
const ORDER: [Aspect; 9] = [
    Aspect::Dimmer,
    Aspect::Colour,
    Aspect::Position,
    Aspect::Beam,
    Aspect::Gobo,
    Aspect::Shutter,
    Aspect::Speed,
    Aspect::Effect,
    Aspect::Other,
];

impl SceneEditor {
    /// What only makes another channel finer is in the faders of all fixtures.
    fn in_kind(&self, aspect: Aspect, cx: &App) -> Vec<Channel> {
        let show = self.show(cx);
        let is_fine =
            |channel: &Channel| show.channel(channel.0, channel.1).is_some_and(|it| it.fine);
        self.rows_of(aspect, cx).into_iter().filter(|channel| !is_fine(channel)).collect()
    }

    /// The channels with a fader, from left to right.
    pub(super) fn in_band(&self, cx: &App) -> Vec<Channel> {
        let rows = |aspect| self.in_kind(aspect, cx).into_iter().take(MOST_ROWS);
        ORDER.into_iter().flat_map(rows).collect()
    }

    /// Scrolls to the kind of the channel.
    pub(super) fn show_in_band(&self, channel: Channel, cx: &App) {
        let shown = ORDER.into_iter().map(|aspect| self.in_kind(aspect, cx));
        let mut shown = shown.filter(|rows| !rows.is_empty());
        if let Some(index) = shown.position(|rows| rows.contains(&channel)) {
            self.band_scroll.scroll_to_item(index);
        }
    }

    pub(super) fn band(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let kinds: Vec<_> =
            ORDER.into_iter().filter_map(|aspect| self.kind(aspect, window, cx)).collect();
        let faders = h_flex()
            .id("band")
            .size_full()
            .items_stretch()
            .overflow_x_scroll()
            .track_scroll(&self.band_scroll)
            .px_2()
            .pt_3()
            // The bar says that there is more, and covers no fader.
            .pb_4()
            .children(kinds);
        div().relative().size_full().child(faders).child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .h_3()
                .child(Scrollbar::horizontal(&self.band_scroll).mode(ScrollbarMode::Always)),
        )
    }

    fn kind(
        &self,
        aspect: Aspect,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let rows = self.in_kind(aspect, cx);
        if rows.is_empty() {
            return None;
        }
        let (found, ticked) = self.ticks(aspect, cx);
        let more = rows.len().saturating_sub(MOST_ROWS);
        let more = (more > 0).then(|| {
            Button::new(("more-channels", aspect as usize))
                .ghost()
                .small()
                .label(count!(more, "{count} more channel", "{count} more channels"))
                .on_click(cx.listener(|this, _, _, cx| {
                    let first = this.scope(cx).first().copied();
                    this.show_view(View::Fixtures, first, cx);
                }))
        });
        // A mode of the fixture can give a channel another name, so all of them are as they are now.
        let rows = rows.into_iter().take(MOST_ROWS);
        let rows: Vec<_> = rows.filter_map(|it| Some((it, self.row_now(it, cx)?))).collect();
        // A fader has little room for what all names say.
        let names: Vec<_> = rows.iter().map(|(_, now)| now.def.name.as_str()).collect();
        let start = shared_start(&names);
        let faders: Vec<_> = rows
            .into_iter()
            .map(|(channel, now)| self.upright(channel, now, start, window, cx))
            .collect();
        let tick = Checkbox::new(("aspect", aspect as usize))
            .label(aspect.name())
            .checked(ticked == Ticked::All)
            .indeterminate(ticked == Ticked::Some)
            .on_change(cx.listener(move |this, on: &bool, _, cx| this.tick(&found, *on, cx)));
        Some(
            v_flex()
                .flex_shrink_0()
                .h_full()
                .px_3()
                .gap_2()
                .border_r_1()
                .border_color(colours(cx).line)
                .child(h_flex().px_1().gap_2().font_medium().child(tick).children(more))
                .child(h_flex().flex_1().min_h_0().items_stretch().children(faders))
                .into_any_element(),
        )
    }

    fn upright(
        &self,
        channel: Channel,
        now: RowNow,
        start: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let fader = Fader::Channel(channel);
        let (name, text) = (SharedString::from(now.def.name.clone()), now.text());
        let ranges =
            (now.def.capabilities.len() > 1).then(|| self.mark(channel, &now.def, window, cx));
        let track = channel_fader(
            fader.key("fader"),
            name.clone(),
            now.values.clone(),
            now.def.colour,
            &self.travel,
            cx,
        )
        .test_support()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                let reach = Reach::of(event.modifiers, cx);
                this.begin_drag(fader, event.position.y, reach, cx);
            }),
        )
        .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
            let key = &event.keystroke;
            if !key.modifiers.modified() && this.step(fader, &key.key, Reach::Selected, cx) {
                cx.stop_propagation();
            }
        }));
        let field = self.value_field(fader, &name, now.shown, now.on, cx);
        let full = text.clone();
        let text = match text == name {
            true => SharedString::from(name[start..].trim().to_owned()),
            false => text,
        };
        v_flex()
            .w(COLUMNS[usize::from(ranges.is_some())])
            .h_full()
            .flex_shrink_0()
            .items_center()
            .gap_2()
            .when(!now.on, |column| column.opacity(0.45))
            .child(div().w(rems(3.0)).child(field))
            .child(track)
            .child(
                h_flex()
                    .id(fader.key("label"))
                    .h(sizes(cx).control_sm)
                    .w_full()
                    .justify_center()
                    .gap_0p5()
                    .text_xs()
                    .text_color(colours(cx).ink_muted)
                    .children(ranges)
                    .child(div().min_w_0().truncate().child(text))
                    .tooltip(move |window, cx| Tooltip::new(full.clone()).build(window, cx)),
            )
            .into_any_element()
    }
}
