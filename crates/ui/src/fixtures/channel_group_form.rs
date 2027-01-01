//! The window that adds or changes a group of channels, such as all reds.

use std::collections::BTreeSet;

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;
use qlcrs_core::{
    ChannelsGroup, ChannelsGroupId, Command, Control, Feedback, GroupInput, Show, Trigger,
};
use qlcrs_language::{count, tr};

use super::channel_choice::{ChannelChoice, WIDTH, height};
use crate::session::Session;
use crate::settings::{change, settings};
use crate::shared::dialog::ask_when;
use crate::shared::feedback::States;
use crate::shared::parts::form_line;
use crate::shared::trigger::TriggerField;
use crate::theme::colours;

struct Form {
    session: Entity<Session>,
    name: Entity<InputState>,
    channels: Entity<ChannelChoice>,
    input: Entity<TriggerField>,
}

impl Form {
    fn new(
        session: Entity<Session>,
        before: &ChannelsGroup,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let channels = before.channels.iter().copied().collect();
        let channels =
            cx.new(|cx| ChannelChoice::new(session.clone(), tr!("Group"), channels, window, cx));
        cx.observe(&channels, |_, _, cx| cx.notify()).detach();
        let list = channels.read(cx).list.clone();
        let for_type = settings(cx).groups_same_type;
        list.update(cx, |list, cx| list.set_for_type(for_type, cx));
        cx.observe(&list, |_, list, cx| {
            let for_type = list.read(cx).is_for_type();
            if settings(cx).groups_same_type != for_type {
                change(cx, |settings| settings.groups_same_type = for_type);
            }
        })
        .detach();
        let name = cx.new(|cx| InputState::new(window, cx).default_value(before.name.clone()));
        cx.observe(&name, |_, _, cx| cx.notify()).detach();
        let control = before.input.map(|GroupInput { universe, channel }| Control {
            universe,
            channel,
            feedback: Feedback::default(),
        });
        let input = cx.new(|cx| {
            let (id, trigger) = ("group-input", Trigger { control, key: None });
            let session = session.clone();
            let mut field =
                TriggerField::new(session, id, tr!("External input"), trigger, States::Slider, cx);
            field.hide_key();
            field.hide_feedback();
            field
        });
        Self { name, channels, input, session }
    }

    /// What the window shows. Nothing without a channel.
    fn group(&self, cx: &App) -> Option<ChannelsGroup> {
        let channels = self.channels.read(cx).chosen(cx);
        let control = self.input.read(cx).trigger().control;
        let input =
            control.map(|Control { universe, channel, .. }| GroupInput { universe, channel });
        let is_ready = !channels.is_empty() && !self.session.read(cx).now().live.operating;
        let name = self.name.read(cx).value().trim().to_owned();
        is_ready.then(|| ChannelsGroup { name, channels, input, ..ChannelsGroup::default() })
    }
}

/// The group as it is `now`, with only what the user changed since `before`. Others may have
/// changed the rest meanwhile.
fn merge(now: &ChannelsGroup, before: &ChannelsGroup, wanted: ChannelsGroup) -> ChannelsGroup {
    let set = |group: &ChannelsGroup| BTreeSet::from_iter(group.channels.iter().copied());
    let (old, new) = (set(before), set(&wanted));
    let mut group = now.clone();
    if old != new {
        let mut channels = set(now);
        channels.retain(|channel| new.contains(channel) || !old.contains(channel));
        channels.extend(new.difference(&old));
        group.channels = channels.into_iter().collect();
    }
    if wanted.name != before.name {
        group.name = wanted.name;
    }
    if wanted.input != before.input {
        group.input = wanted.input;
    }
    group
}

impl Render for Form {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let name = div().id("channel-group-name").test_support();
        let name = name.child(Input::new(&self.name).aria_label(tr!("Name")));
        let chosen = div().text_sm().text_color(colours(cx).ink_muted);
        let beside = v_flex()
            .w(rems(19.0))
            .flex_shrink_0()
            .gap_4()
            .child(form_line(tr!("Name"), name, cx))
            .child(chosen.child(count!(
                self.channels.read(cx).len(),
                "{count} channel",
                "{count} channels"
            )))
            .child(self.input.clone());
        h_flex()
            .h(height(window))
            .items_start()
            .gap_4()
            .child(div().flex_1().min_w_0().h_full().child(self.channels.clone()))
            .child(beside)
    }
}

/// Adds a group, or changes the one with this number. `added` gets the number of a new one.
pub fn ask_for_channel_group(
    session: Entity<Session>,
    change: Option<ChannelsGroupId>,
    window: &mut Window,
    cx: &mut App,
    added: impl Fn(ChannelsGroupId, &mut App) + 'static,
) {
    let find = |show: &Show, id| {
        let group = show.channels_groups.iter().find(|(known, _)| *known == id);
        group.map(|(_, group)| group.clone())
    };
    let show = session.read(cx).now().show.clone();
    let new = || ChannelsGroup { name: tr!("New Group").into(), ..ChannelsGroup::default() };
    let before = change.and_then(|id| find(&show, id)).unwrap_or_else(new);
    let form = cx.new(|cx| Form::new(session, &before, window, cx));
    let (asked, filled) = (form.clone(), form.clone());
    let ready = move |cx: &App| filled.read(cx).group(cx).is_some();
    let width = rems(WIDTH).to_pixels(window.rem_size());
    let title =
        if change.is_some() { tr!("Channel group properties") } else { tr!("Add channel group") };
    ask_when(title, form.clone(), (tr!("OK"), ready), width, window, cx, move |_, cx| {
        let form = asked.read(cx);
        let Some(wanted) = form.group(cx) else { return false };
        let session = form.session.clone();
        // Another edit may still be on its way.
        let show = session.read(cx).ahead();
        let Some(id) = change else {
            let id = show.next_channels_group_id();
            let label = tr!("Add {name}", name = wanted.name);
            let command = Command::PutChannelsGroup(id, wanted);
            session.update(cx, |session, cx| session.edit(label, vec![command], cx));
            added(id, cx);
            return true;
        };
        let Some(now) = find(&show, id) else {
            let text =
                tr!("{name} was deleted meanwhile, so it was not changed.", name = before.name);
            session.update(cx, |session, cx| session.tell(text, cx));
            return true;
        };
        let group = merge(&now, &before, wanted);
        if group != now {
            let label = tr!("Change {name}", name = group.name);
            let command = Command::PutChannelsGroup(id, group);
            session.update(cx, |session, cx| session.edit(label, vec![command], cx));
        }
        true
    });
    form.read(cx).name.clone().update(cx, |name, cx| {
        name.focus(window, cx);
        name.select_all(window, cx);
    });
}

#[cfg(test)]
mod tests {
    use qlcrs_core::{ChannelsGroup, FixtureId, GroupInput};

    use super::merge;

    #[test]
    fn what_others_changed_meanwhile_stays() {
        let group = |name: &str, channels: &[u16]| ChannelsGroup {
            name: name.into(),
            channels: channels.iter().map(|&channel| (FixtureId(0), channel)).collect(),
            ..ChannelsGroup::default()
        };
        let before = group("Reds", &[5, 1]);
        let input = Some(GroupInput { universe: 1, channel: 7 });
        let now = ChannelsGroup { level: 99, input, ..group("Warm", &[5, 1, 3]) };
        assert_eq!(merge(&now, &before, before.clone()), now);
        let wanted = merge(&now, &before, group("Front", &[1, 2]));
        assert_eq!(wanted, ChannelsGroup { level: 99, input, ..group("Front", &[1, 2, 3]) });
    }
}
