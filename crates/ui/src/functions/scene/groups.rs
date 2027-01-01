//! The groups of channels that have a fader in a scene.

use std::time::Duration;

use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::{StyledExt as _, h_flex, v_flex};
use gpui_kit::*;
use qlcrs_core::{ChannelsGroup, ChannelsGroupId, GroupInput, Show};
use qlcrs_language::tr;

use super::channels::{self, Channel};
use super::{Fader, Groups, SceneEditor};
use crate::icons::QlcIcon;
use crate::session::ControlUsed;
use crate::shared::channel_mark::channel_mark;
use crate::shared::parts::{divider, tool, toolbar};
use crate::theme::{colours, sizes};

/// How long the fader of a controller rests before its value is taken.
pub const REST: Duration = Duration::from_millis(250);

/// In rems. Names of groups are longer than those of channels.
pub const COLUMN: f32 = 7.0;

fn find(show: &Show, id: ChannelsGroupId) -> Option<&ChannelsGroup> {
    show.channels_groups.iter().find(|(known, _)| *known == id).map(|(_, group)| group)
}

pub fn channels_of(show: &Show, id: ChannelsGroupId) -> Vec<Channel> {
    let channels = find(show, id).into_iter().flat_map(|group| group.channels.iter().copied());
    channels.filter(|(fixture, _)| show.fixtures.contains_key(fixture)).collect()
}

impl SceneEditor {
    /// Lets the scene control the channels of these groups, or leaves them to other functions.
    /// Fixtures that are not in the scene yet are added, as in QLC+.
    fn tick_groups(&mut self, ids: &[ChannelsGroupId], on: bool, cx: &mut Context<Self>) {
        self.end_control(cx);
        if !on {
            let show = self.show(cx).clone();
            ids.iter().for_each(|&id| self.remember(&channels_of(&show, id), cx));
        }
        let last = self.last.clone();
        let what = if on { tr!("Tick channels groups") } else { tr!("Untick channels groups") };
        let change = |show: &Show, values: &mut _, groups: &mut Groups| {
            for &id in ids {
                let is_in = groups.iter().any(|(known, _)| *known == id);
                let channels = channels_of(show, id);
                match on {
                    true if !is_in => {
                        groups.push((id, 0));
                        channels::tick(values, &channels, |channel| last.get(channel).copied());
                    }
                    false if is_in => {
                        groups.retain(|(known, _)| *known != id);
                        channels::set(values, &channels, None);
                    }
                    _ => {}
                }
            }
        };
        self.change_groups(what, cx, change);
    }

    /// All groups of the show, with those ticked that the scene has. Nothing if there are none.
    pub(super) fn group_list(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let all = self.show(cx).channels_groups.clone();
        if all.is_empty() {
            return None;
        }
        let ticked = self.groups(cx);
        let is_ticked = |id| ticked.iter().any(|(known, _)| *known == id);
        let rows: Vec<_> = all
            .iter()
            .map(|&(id, ref group)| {
                let tick = Checkbox::new(("scene-group", id.0 as usize))
                    .checked(is_ticked(id))
                    .label(group.name.clone())
                    .on_change(cx.listener(move |this, on: &bool, _, cx| {
                        this.tick_groups(&[id], *on, cx);
                    }));
                h_flex().flex_shrink_0().h(sizes(cx).row_sm).px_3().child(tick)
            })
            .collect();
        let tick_all = |on: bool| {
            move |this: &mut Self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>| {
                let ids: Vec<_> = this.show(cx).channels_groups.iter().map(|(id, _)| *id).collect();
                this.tick_groups(&ids, on, cx);
            }
        };
        let tools = toolbar(cx)
            .child(div().px_2().text_sm().font_medium().child(tr!("Channels Groups")))
            .child(divider(cx))
            .child(
                tool(
                    "tick-groups",
                    QlcIcon::Check,
                    tr!("Select all groups"),
                    ticked.len() < all.len(),
                )
                .on_click(cx.listener(tick_all(true))),
            )
            .child(
                tool(
                    "untick-groups",
                    QlcIcon::Uncheck,
                    tr!("Deselect all groups"),
                    !ticked.is_empty(),
                )
                .on_click(cx.listener(tick_all(false))),
            );
        Some(
            v_flex()
                .flex_1()
                .h_full()
                .border_l_1()
                .border_color(colours(cx).line)
                .child(tools)
                .child(
                    v_flex()
                        .id("scene-groups")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .children(rows),
                ),
        )
    }

    /// Moves the groups that this fader of a controller is for. Not during a show, as in QLC+.
    pub(super) fn take_control(&mut self, used: &ControlUsed, cx: &mut Context<Self>) {
        // The pointer holds on to what it moves.
        if self.operating || !self.is_shown || self.drag.is_some() {
            return;
        }
        let input = Some(GroupInput { universe: used.universe, channel: used.channel });
        let groups = self.show(cx).channels_groups.iter();
        let mut ids: Vec<_> =
            groups.filter(|(_, group)| group.input == input).map(|(id, _)| *id).collect();
        if ids.is_empty() {
            return;
        }
        let with_fader = self.group_ids(cx);
        ids.retain(|id| with_fader.contains(id));
        if ids.is_empty() {
            return;
        }
        self.controlled.retain(|(id, _)| !ids.contains(id));
        self.controlled.extend(ids.into_iter().map(|id| (id, used.value)));
        self.put_on_stage(cx);
        // One edit for the whole way, and not one for each of its values.
        self.resting = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(REST).await;
            // The editor may be closed by now.
            _ = this.update(cx, |this, cx| this.end_control(cx));
        }));
        cx.notify();
    }

    /// Takes what a controller has moved, before anything else changes the scene.
    pub(super) fn end_control(&mut self, cx: &mut Context<Self>) {
        self.resting = None;
        let moved: Vec<_> = std::mem::take(&mut self.controlled)
            .into_iter()
            .map(|(id, value)| (id, self.moved_by(Fader::Group(id), cx), value))
            .collect();
        if moved.is_empty() {
            return;
        }
        self.change_groups(tr!("Change values"), cx, |_, values, groups| {
            for (moved, channels, value) in moved {
                channels::set(values, &channels, Some(value));
                groups.iter_mut().filter(|(id, _)| *id == moved).for_each(|group| group.1 = value);
            }
        });
        cx.notify();
    }

    /// The groups with a fader: those that the scene has, if they move anything in it.
    pub(super) fn group_ids(&self, cx: &App) -> Vec<ChannelsGroupId> {
        let ids = self.groups(cx).into_iter().map(|(id, _)| id);
        ids.filter(|id| !self.moved_by(Fader::Group(*id), cx).is_empty()).collect()
    }

    pub(super) fn group_faders(
        &self,
        ids: &[ChannelsGroupId],
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let show = self.show(cx).clone();
        let faders = ids.iter().filter_map(|&id| {
            let group = find(&show, id)?;
            let &(fixture, channel) = group.channels.first()?;
            let known = show.fixtures.get(&fixture).and_then(|fixture| show.channels(fixture));
            let mark = match known.as_ref().and_then(|known| known.get(usize::from(channel))) {
                Some(def) => channel_mark(def, cx).into_any_element(),
                None => Empty.into_any_element(),
            };
            Some(self.column(Fader::Group(id), &group.name, mark, cx).into_any_element())
        });
        let faders = h_flex()
            .id("group-faders")
            .size_full()
            .items_stretch()
            .overflow_x_scroll()
            .track_scroll(&self.groups_scroll)
            .children(faders.collect::<Vec<_>>());
        self.across(faders.into_any_element(), &self.groups_scroll)
    }
}
