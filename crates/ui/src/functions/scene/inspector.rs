//! What the selected fixtures do in the scene, beside the table of the modern look.

use std::cell::Cell;
use std::collections::BTreeSet;
use std::ops::RangeInclusive;
use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Sizable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::ChannelDef;
use qlcrs_language::{count, tr};

use super::channels::{self, Aspect, Channel, Ticked};
use super::table::said;
use super::{Drag, Fader, Reach, SceneEditor, View};
use crate::icons::QlcIcon;
use crate::shared::channel_mark::channel_mark;
use crate::shared::fader::flat_fader;
use crate::shared::parts::focus_ring;
use crate::theme::{colours, sizes};

/// The order of the table.
const SECTIONS: [(Aspect, QlcIcon); 9] = [
    (Aspect::Colour, QlcIcon::Colour),
    (Aspect::Dimmer, QlcIcon::Intensity),
    (Aspect::Position, QlcIcon::XyPad),
    (Aspect::Gobo, QlcIcon::Gobo),
    (Aspect::Beam, QlcIcon::Beam),
    (Aspect::Shutter, QlcIcon::Shutter),
    (Aspect::Speed, QlcIcon::Speed),
    (Aspect::Effect, QlcIcon::Effect),
    (Aspect::Other, QlcIcon::Maintenance),
];
/// A bar can have the same channels for each of its many heads.
pub(super) const MOST_ROWS: usize = 12;

/// What a channel and those that change together with it do in the scene.
pub(super) struct RowNow {
    pub def: ChannelDef,
    /// The scene sets at least one of them.
    pub on: bool,
    is_same: bool,
    value: u8,
    pub shown: SharedString,
    /// From the lowest to the highest.
    pub values: RangeInclusive<u8>,
}

impl RowNow {
    /// The range that it is in, or else its name.
    pub fn text(&self) -> SharedString {
        match self.def.capabilities.len() > 1 && self.is_same && self.on {
            true => said(&self.def, self.value).into(),
            false => self.def.name.clone().into(),
        }
    }
}

impl SceneEditor {
    /// One channel for all that change together.
    pub(super) fn rows_of(&self, aspect: Aspect, cx: &App) -> Vec<Channel> {
        let (show, scope) = (self.show(cx), self.scope(cx));
        let mut covered = BTreeSet::new();
        let mut rows = Vec::new();
        for channel in channels::of_aspect(show, aspect, scope.iter().copied()) {
            if covered.contains(&channel) {
                continue;
            }
            covered.insert(channel);
            covered.extend(channels::on_each(show, channel, scope.iter().copied()));
            rows.push(channel);
        }
        rows
    }

    /// The channels with a row, from top to bottom.
    pub(super) fn inspected(&self, cx: &App) -> Vec<Channel> {
        if self.is_wide {
            return self.in_band(cx);
        }
        let rows = SECTIONS.iter().flat_map(|(aspect, _)| {
            let rows = self.rows_of(*aspect, cx);
            let is_open = self.is_open(*aspect, self.ticks(*aspect, cx).1);
            rows.into_iter().take(if is_open { MOST_ROWS } else { 0 })
        });
        rows.collect()
    }

    fn is_open(&self, aspect: Aspect, ticked: Ticked) -> bool {
        ticked != Ticked::None || self.unfolded.contains(&aspect)
    }

    pub(super) fn ticks(&self, aspect: Aspect, cx: &App) -> (Vec<Channel>, Ticked) {
        let found = channels::of_aspect(self.show(cx), aspect, self.scope(cx));
        let ticked = self.values(cx).map_or(Ticked::None, |all| channels::ticked(all, &found));
        (found, ticked)
    }

    /// The page around shows what is beside the table, or no longer does.
    pub fn leave_inspector(&mut self, is_elsewhere: bool, cx: &mut Context<Self>) {
        self.has_inspector_elsewhere = is_elsewhere;
        cx.notify();
    }

    pub fn has_inspector_elsewhere(&self) -> bool {
        self.has_inspector_elsewhere
    }

    /// For [`Self::leave_inspector`]. The faders need nothing beside them.
    pub fn inspector_parts(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if !self.is_overview(cx) {
            return Vec::new();
        }
        let sections: Vec<_> = SECTIONS
            .into_iter()
            .filter_map(|(aspect, icon)| self.section(aspect, icon, window, cx))
            .collect();
        let groups = self.group_list(cx).map(|groups| div().h(rems(11.0)).child(groups));
        let head = self.inspector_head(cx).into_any_element();
        let groups = groups.map(IntoElement::into_any_element);
        [head].into_iter().chain(sections).chain(groups).collect()
    }

    fn inspector_head(&self, cx: &mut Context<Self>) -> Div {
        let title = match self.selected.is_empty() {
            true => tr!("All fixtures").to_owned(),
            false => self.name_of_all(&self.scope(cx), cx),
        };
        h_flex()
            .px_3()
            .py_2()
            .gap_1()
            .child(div().flex_1().min_w_0().truncate().font_semibold().child(title))
            .children(self.fixture_tools(cx))
    }

    pub(super) fn inspector(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let head = self.inspector_head(cx);
        let sections: Vec<_> = match self.is_wide {
            true => self.pads(cx),
            false => SECTIONS
                .into_iter()
                .filter_map(|(aspect, icon)| self.section(aspect, icon, window, cx))
                .collect(),
        };
        v_flex()
            .size_full()
            .child(head)
            .child(
                v_flex().id("inspector").flex_1().min_h_0().overflow_y_scroll().children(sections),
            )
            .children(self.group_list(cx).map(|groups| {
                let edge = colours(cx).line;
                div().h(rems(11.0)).flex_shrink_0().border_t_1().border_color(edge).child(groups)
            }))
    }

    /// The faders below have everything else.
    fn pads(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let colour = self.colour_pad(cx).map(IntoElement::into_any_element);
        let position = self.position_pad(cx).map(IntoElement::into_any_element);
        let central = self.central_button(cx).map(IntoElement::into_any_element);
        let pads = [(Aspect::Colour, colour, central), (Aspect::Position, position, None)];
        let line = colours(cx).line;
        pads.into_iter()
            .filter(|(_, pad, more)| pad.is_some() || more.is_some())
            .map(|(aspect, pad, more)| {
                let name = div().font_medium().child(aspect.name());
                let part = v_flex().p_3().gap_2().border_t_1().border_color(line);
                part.child(name).children(pad).children(more).into_any_element()
            })
            .collect()
    }

    /// Nothing for what none of the fixtures can do.
    fn section(
        &self,
        aspect: Aspect,
        icon: QlcIcon,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (found, ticked) = self.ticks(aspect, cx);
        if found.is_empty() {
            return None;
        }
        let look = colours(cx);
        let is_set = ticked != Ticked::None;
        let is_open = self.is_open(aspect, ticked);
        let some = (ticked == Ticked::Some)
            .then(|| div().text_sm().text_color(look.ink_muted).child(tr!("Only some")));
        let head = h_flex()
            .gap_2()
            .child(
                // What is set stays open.
                h_flex()
                    .id(("section", aspect as usize))
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .rounded(sizes(cx).radius_sm)
                    .child(icon.image())
                    .child(div().min_w_0().truncate().font_medium().child(aspect.name()))
                    .when(!is_set, |name| {
                        name.role(Role::Button)
                            .aria_label(aspect.name())
                            .aria_expanded(is_open)
                            .tab_index(0)
                            .text_color(look.ink_muted)
                            .cursor_pointer()
                            .hover(|name| name.text_color(look.ink))
                            .focus_visible(|style| style.shadow(focus_ring(cx)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if !this.unfolded.remove(&aspect) {
                                    this.unfolded.insert(aspect);
                                }
                                cx.notify();
                            }))
                    }),
            )
            .children(some)
            .child(
                Switch::new(("aspect", aspect as usize))
                    .small()
                    .checked(ticked == Ticked::All)
                    .accessibility_label(aspect.name())
                    .on_change(cx.listener(move |this, on: &bool, _, cx| {
                        this.tick(&found, *on, cx);
                    })),
            );
        let pad = is_open.then(|| match aspect {
            Aspect::Colour => self.colour_pad(cx).map(IntoElement::into_any_element),
            Aspect::Position => self.position_pad(cx).map(IntoElement::into_any_element),
            _ => None,
        });
        let rows = if is_open { self.rows_of(aspect, cx) } else { Vec::new() };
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
        let rows: Vec<_> = rows
            .into_iter()
            .take(MOST_ROWS)
            .filter_map(|channel| self.channel_row(channel, window, cx))
            .collect();
        let section = v_flex().px_3().py_2().gap_2().border_t_1().border_color(look.line);
        let central = (is_open && aspect == Aspect::Colour).then(|| self.central_button(cx));
        let section = section.child(head).children(pad.flatten()).children(central.flatten());
        let section = section.children(rows).children(more);
        Some(section.into_any_element())
    }

    pub(super) fn row_now(&self, channel: Channel, cx: &App) -> Option<RowNow> {
        let show = self.show(cx);
        let fixture = show.fixtures.get(&channel.0)?;
        let now = |at| self.value_of(Fader::Channel((channel.0, at)), cx);
        let def = (*show.channels_now(fixture, now)?.get(usize::from(channel.1))?).clone();
        let fader = Fader::Channel(channel);
        let together = self.together(channel, cx);
        let value = self.value_of(fader, cx);
        let ticked = self.values(cx).map_or(Ticked::None, |all| channels::ticked(all, &together));
        let is_held = self.held_value(fader, cx).is_some();
        let on = ticked != Ticked::None || is_held;
        let is_same = ticked != Ticked::Some
            && together.iter().all(|it| self.value_of(Fader::Channel(*it), cx) == value);
        let shown = match is_same || is_held {
            true => value.to_string().into(),
            // There is no room for a word.
            false => SharedString::from("–"),
        };
        let all = together.iter().map(|it| self.value_of(Fader::Channel(*it), cx));
        let values = match all.clone().min().zip(all.max()) {
            Some((low, high)) if !is_held => low..=high,
            _ => value..=value,
        };
        Some(RowNow { def, on, is_same, value, shown, values })
    }

    fn channel_row(
        &self,
        channel: Channel,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let fader = Fader::Channel(channel);
        let now = self.row_now(channel, cx)?;
        let text = now.text();
        let RowNow { def, on, shown, values, .. } = now;
        let mark = match def.colour {
            // The kit's own button around it would hide the colour.
            Some(_) => channel_mark(&def, cx),
            None => self.mark(channel, &def, window, cx),
        };
        let title = SharedString::from(def.name.clone());
        let place = Rc::new(Cell::new(Bounds::default()));
        let under = place.clone();
        let track =
            flat_fader(fader.key("fader"), title.clone(), values, &self.flat_travel, place, cx)
                .test_support()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        let under: Bounds<Pixels> = under.get();
                        let part =
                            (event.position.x - under.left()) / under.size.width.max(px(1.0));
                        this.begin_flat(fader, event.position.x, part, cx);
                    }),
                )
                .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                    let key = match &event.keystroke.key[..] {
                        "right" => "up",
                        "left" => "down",
                        other => other,
                    };
                    if !event.keystroke.modifiers.modified()
                        && this.step(fader, key, Reach::Selected, cx)
                    {
                        cx.stop_propagation();
                    }
                }));
        Some(
            h_flex()
                .gap_2()
                .when(!on, |row| row.opacity(0.45))
                .child(h_flex().w(rems(2.25)).flex_shrink_0().justify_center().child(mark))
                .child(div().w(rems(5.5)).flex_shrink_0().text_sm().truncate().child(text))
                .child(track)
                .child(
                    div()
                        .w(rems(2.75))
                        .flex_shrink_0()
                        .child(self.value_field(fader, &title, shown, on, cx)),
                )
                .into_any_element(),
        )
    }

    /// The handle jumps to the pointer and follows it from there.
    fn begin_flat(&mut self, fader: Fader, x: Pixels, part: f32, cx: &mut Context<Self>) {
        self.end_control(cx);
        let start = f32::from(self.value_of(fader, cx));
        self.drag = Some(Drag {
            fader,
            channels: self.moved_by(fader, cx),
            reach: Reach::Selected,
            picks: None,
            is_flat: true,
            from: -x,
            start,
            value: part.clamp(0.0, 1.0) * 255.0,
        });
        self.put_on_stage(cx);
        cx.notify();
    }
}
