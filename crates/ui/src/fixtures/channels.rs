//! The window for how channels fade and mix, "Channel properties configuration" in QLC+.

use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::{Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::{Merge, Show};
use qlcrs_language::{text, tr, translate};

use super::channel_list::{ChannelList, Column};
use super::curve_editor::{Done, ask_for_curve};
use super::options::{Changes, Channel, on_same_type};
use crate::session::Session;
use crate::shared::dialog::ask;
use crate::theme::colours;

/// In rems.
const WIDTH: f32 = 60.0;
const HEIGHT: f32 = 30.0;
const HEAD_AND_FOOT: f32 = 13.0;
const COLUMNS: [Column; 3] =
    [(text!("Can fade"), 5.0), (text!("Behaviour"), 8.0), (text!("Modifier"), 10.0)];

struct ChannelProperties {
    session: Entity<Session>,
    show: Arc<Show>,
    /// [`Session::opened`] of the project that the changes are for.
    opened: u64,
    list: Entity<ChannelList>,
    changes: Changes,
}

impl ChannelProperties {
    fn new(session: Entity<Session>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&session, |this, session, cx| {
            let session = session.read(cx);
            if this.opened != session.opened {
                // The same numbers mean other fixtures now.
                this.opened = session.opened;
                this.changes = Changes::default();
            }
            this.show = session.now().show.clone();
        })
        .detach();
        let this = cx.weak_entity();
        let cells = move |channel, name: &SharedString, cx: &App| {
            // The window may be closed by now.
            this.upgrade().map_or(Vec::new(), |this| this.read(cx).cells(channel, name, &this, cx))
        };
        let list = cx.new(|cx| {
            ChannelList::new(
                &session,
                COLUMNS.map(|(name, width)| (translate(name), width)).into(),
                cells,
                window,
                cx,
            )
        });
        Self {
            opened: session.read(cx).opened,
            show: session.read(cx).now().show.clone(),
            session,
            list,
            changes: Changes::default(),
        }
    }

    /// The channels that a change of this one is for.
    fn scope(&self, channel: Channel, cx: &App) -> Vec<Channel> {
        match self.list.read(cx).is_for_type() {
            true => on_same_type(&self.show, channel),
            false => vec![channel],
        }
    }

    fn cells(
        &self,
        channel: Channel,
        name: &SharedString,
        this: &Entity<Self>,
        cx: &App,
    ) -> Vec<AnyElement> {
        let Some(merge) = self.changes.merge(&self.show, channel) else { return Vec::new() };
        let key = |what: &str| SharedString::from(format!("{what}-{}-{}", channel.0.0, channel.1));
        let fade = Checkbox::new(key("fade"))
            .accessibility_label(tr!("{name} can fade", name = name))
            .checked(self.changes.can_fade(&self.show, channel))
            .on_change({
                let this = this.clone();
                move |&on, _, cx| {
                    this.update(cx, |this, cx| {
                        let channels = this.scope(channel, cx);
                        this.changes.set_fade(&channels, on);
                        cx.notify();
                    });
                }
            });
        let choice = |text: &'static str, choice: Merge| {
            let on = merge == choice;
            let this = this.clone();
            let look = colours(cx);
            Button::new(key(text))
                .small()
                .ghost()
                .label(text)
                .accessibility_label(format!("{}: {text}", name))
                .toggled(on)
                .when(on, |it| it.bg(look.edit_soft).border_1().border_color(look.edit_ink))
                .on_click(move |_, _, cx| {
                    this.update(cx, |this, cx| {
                        let channels = this.scope(channel, cx);
                        this.changes.set_merge(&channels, choice);
                        cx.notify();
                    });
                })
        };
        let curve = self.changes.curve(&self.show, channel);
        let modifier = Button::new(key("curve"))
            .small()
            .w_full()
            .label(curve.as_ref().map_or("...".into(), |curve| curve.name.clone()))
            .accessibility_label(tr!("{name}: modifier", name = name))
            // The column is narrow.
            .when_some(curve.as_ref(), |button, curve| button.tooltip(curve.name.clone()))
            .on_click({
                let (this, session) = (this.downgrade(), self.session.clone());
                let name = format!("{}, {name}", self.show.fixtures[&channel.0].name);
                move |_, window, cx| {
                    let this = this.clone();
                    ask_for_curve(
                        session.clone(),
                        (name.clone(), curve.clone()),
                        window,
                        cx,
                        move |done, cx| {
                            // The window may be closed by now.
                            _ = this.update(cx, |this, cx| {
                                match done {
                                    Done::Saved(curve) => this.changes.update_curve(curve),
                                    Done::Chosen(curve) => {
                                        let channels = this.scope(channel, cx);
                                        this.changes.set_curve(&channels, curve);
                                    }
                                }
                                cx.notify();
                            });
                        },
                    );
                }
            });
        let merge =
            h_flex().gap_1().child(choice("HTP", Merge::Htp)).child(choice("LTP", Merge::Ltp));
        vec![fade.into_any_element(), merge.into_any_element(), modifier.into_any_element()]
    }
}

impl Render for ChannelProperties {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        // The dialog needs the rest for its title and buttons.
        let rem = window.rem_size();
        let room = window.viewport_size().height - rems(HEAD_AND_FOOT).to_pixels(rem);
        div().h(room.min(rems(HEIGHT).to_pixels(rem))).child(self.list.clone())
    }
}

pub fn ask_for_channels(session: Entity<Session>, window: &mut Window, cx: &mut App) {
    let form = cx.new(|cx| ChannelProperties::new(session, window, cx));
    let asked = form.clone();
    let title = tr!("Channel properties configuration");
    let width = rems(WIDTH).to_pixels(window.rem_size());
    ask(title, form.clone(), tr!("OK"), width, window, cx, move |_, cx| {
        let form = asked.read(cx);
        let session = form.session.clone();
        if session.read(cx).now().live.operating {
            let text = tr!("Channel properties cannot change in operate mode.");
            session.update(cx, |session, cx| session.tell(text, cx));
            return false;
        }
        // Others may have edited the show meanwhile.
        let commands = form.changes.commands(&session.read(cx).now().show);
        if !commands.is_empty() {
            session.update(cx, |session, cx| {
                session.edit(tr!("Change channel properties").into(), commands, cx);
            });
        }
        true
    });
    form.read(cx).list.clone().update(cx, |list, cx| list.focus(window, cx));
}
