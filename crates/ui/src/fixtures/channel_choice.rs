//! Channels with a tick, in the list of all channels.

use std::collections::BTreeSet;
use std::sync::Arc;

use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::*;
use qlcrs_core::Show;
use qlcrs_language::tr;

use super::channel_list::{ChannelList, Column, Pressed};
use super::options::{Channel, on_same_mode};
use crate::session::Session;
use crate::shared::dialog::ask_when;

/// In rems.
pub const WIDTH: f32 = 60.0;
const HEIGHT: f32 = 34.0;
const HEAD_AND_FOOT: f32 = 13.0;

pub struct ChannelChoice {
    session: Entity<Session>,
    /// [`Session::opened`] of the project with the channels.
    opened: u64,
    show: Arc<Show>,
    pub list: Entity<ChannelList>,
    chosen: BTreeSet<Channel>,
}

impl ChannelChoice {
    /// `title` stands above the ticks.
    pub fn new(
        session: Entity<Session>,
        title: &'static str,
        chosen: BTreeSet<Channel>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&session, |this, session, cx| {
            let session = session.read(cx);
            if this.opened == session.opened {
                this.show = session.now().show.clone();
            }
            cx.notify();
        })
        .detach();
        let this = cx.weak_entity();
        let cells = move |channel, name: &SharedString, cx: &App| {
            // The window may be closed by now.
            let Some(this) = this.upgrade() else { return Vec::new() };
            let is_in = this.read(cx).chosen.contains(&channel);
            let id = SharedString::from(format!("tick-channel-{}-{}", channel.0.0, channel.1));
            let tick = Checkbox::new(id).accessibility_label(name.clone()).checked(is_in);
            let tick = tick.on_change(move |&on, _, cx| {
                this.update(cx, |this, cx| this.tick(channel, on, cx));
            });
            vec![tick.into_any_element()]
        };
        let columns: Vec<Column> = vec![(title, 4.0)];
        let list = cx.new(|cx| ChannelList::new(&session, columns, cells, window, cx));
        list.update(cx, |list, cx| list.reveal(chosen.iter().copied(), cx));
        cx.subscribe(&list, |this, _, &Pressed(channel), cx| {
            let on = !this.chosen.contains(&channel);
            this.tick(channel, on, cx);
        })
        .detach();
        let now = session.read(cx);
        let (opened, show) = (now.opened, now.now().show.clone());
        Self { session, opened, show, list, chosen }
    }

    fn tick(&mut self, channel: Channel, on: bool, cx: &mut Context<Self>) {
        let channels = match self.list.read(cx).is_for_type() {
            true => on_same_mode(&self.show, channel),
            false => vec![channel],
        };
        for channel in channels {
            match on {
                true => self.chosen.insert(channel),
                false => self.chosen.remove(&channel),
            };
        }
        cx.notify();
    }

    /// How many have a tick.
    pub fn len(&self) -> usize {
        self.chosen.len()
    }

    /// Nothing once another project is open.
    pub fn chosen(&self, cx: &App) -> Vec<Channel> {
        if self.session.read(cx).opened != self.opened {
            return Vec::new();
        }
        // Others may have removed fixtures meanwhile.
        let is_there = |&(id, channel): &Channel| {
            let fixture = self.show.fixtures.get(&id);
            fixture.is_some_and(|it| usize::from(channel) < self.show.channel_count(it))
        };
        self.chosen.iter().copied().filter(is_there).collect()
    }
}

/// As high as the window allows.
pub fn height(window: &Window) -> Pixels {
    let rem = window.rem_size();
    let room = window.viewport_size().height - rems(HEAD_AND_FOOT).to_pixels(rem);
    room.min(rems(HEIGHT).to_pixels(rem))
}

impl Render for ChannelChoice {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().h(height(window)).child(self.list.clone())
    }
}

/// Asks for channels, with a tick at those already `chosen`. `then` gets at least one, by fixture.
pub fn pick_channels(
    session: Entity<Session>,
    title: &'static str,
    chosen: BTreeSet<Channel>,
    window: &mut Window,
    cx: &mut App,
    then: impl Fn(Vec<Channel>, &mut Window, &mut App) + 'static,
) {
    let choice = cx.new(|cx| ChannelChoice::new(session, tr!("Selected"), chosen, window, cx));
    let (asked, filled) = (choice.clone(), choice.clone());
    let ready = move |cx: &App| !filled.read(cx).chosen(cx).is_empty();
    let width = rems(WIDTH).to_pixels(window.rem_size());
    ask_when(title, choice.clone(), (tr!("OK"), ready), width, window, cx, move |window, cx| {
        let chosen = asked.read(cx).chosen(cx);
        let any = !chosen.is_empty();
        if any {
            then(chosen, window, cx);
        }
        any
    });
    choice.read(cx).list.clone().update(cx, |list, cx| list.focus(window, cx));
}
