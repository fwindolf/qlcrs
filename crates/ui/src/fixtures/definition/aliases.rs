//! The page that swaps channels while another one is in a certain range.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;
use qlcrs_core::{ALIAS, Alias, Capability, FixtureDef};
use qlcrs_language::tr;

use super::draft::{Draft, edit};
use super::fields::{Picks, line, listed, menu, row, small};
use crate::icons::QlcIcon;
use crate::shared::parts::{empty, tool};
use crate::theme::colours;

pub struct AliasPage {
    draft: Entity<Draft>,
    /// Counts the capabilities that can swap channels.
    selected: usize,
    mode: Option<String>,
    channel: Option<String>,
    becomes: Option<String>,
    _heard: Subscription,
}

/// The capabilities that can swap channels, by channel and place in it.
fn places(def: &FixtureDef) -> Vec<(usize, usize)> {
    let channels = def.channels.iter().enumerate().flat_map(|(at, channel)| {
        let all = channel.capabilities.iter().enumerate();
        all.filter(|(_, it)| it.preset == ALIAS).map(move |(place, _)| (at, place))
    });
    channels.collect()
}

/// The modes that have the channel. In others nobody can bring it into a range.
fn modes_with(def: &FixtureDef, channel: usize) -> impl Iterator<Item = &str> {
    let modes = def.modes.iter().filter(move |mode| mode.channels.contains(&channel));
    modes.map(|mode| mode.name.as_str())
}

fn shared(names: Vec<String>) -> Vec<SharedString> {
    names.into_iter().map(SharedString::from).collect()
}

impl AliasPage {
    pub fn new(draft: Entity<Draft>, cx: &mut Context<Self>) -> Self {
        let _heard = cx.observe(&draft, |_, _, cx| cx.notify());
        Self { draft, selected: 0, mode: None, channel: None, becomes: None, _heard }
    }

    fn place(&self, cx: &App) -> Option<(usize, usize)> {
        places(self.draft.read(cx).def()).get(self.selected).copied()
    }

    fn modes(&self, cx: &App) -> Vec<String> {
        let Some((channel, _)) = self.place(cx) else { return Vec::new() };
        modes_with(self.draft.read(cx).def(), channel).map(str::to_owned).collect()
    }

    /// What can be swapped in the mode.
    fn channels(&self, cx: &App) -> Vec<String> {
        let channels = self.mode(cx).and_then(|mode| {
            self.draft.read(cx).def().mode_channels(&mode).map(|channels| {
                channels.into_iter().map(|channel| channel.name.clone()).collect::<Vec<_>>()
            })
        });
        channels.unwrap_or_default()
    }

    fn all_channels(&self, cx: &App) -> Vec<String> {
        self.draft.read(cx).def().channels.iter().map(|channel| channel.name.clone()).collect()
    }

    /// The choice, unless it is gone. The first mode is chosen to begin with, as in QLC+.
    fn mode(&self, cx: &App) -> Option<String> {
        let modes = self.modes(cx);
        self.mode.clone().filter(|mode| modes.contains(mode)).or_else(|| modes.first().cloned())
    }

    fn alias(&self, cx: &App) -> Option<Alias> {
        let channel = self.channel.clone().filter(|it| self.channels(cx).contains(it))?;
        let becomes = self.becomes.clone().filter(|it| self.all_channels(cx).contains(it))?;
        let mode = self.mode(cx)?;
        (channel != becomes).then_some(Alias { mode, channel, becomes })
    }

    fn change(&self, change: impl FnOnce(&mut Capability), cx: &mut App) {
        let Some((channel, place)) = self.place(cx) else { return };
        edit(&self.draft, cx, |def| {
            let channel = def.channels.get_mut(channel);
            if let Some(it) = channel.and_then(|it| it.capabilities.get_mut(place)) {
                change(it);
            }
        });
    }

    fn fields(&self, it: &Capability, cx: &mut Context<Self>) -> Div {
        let this = cx.entity();
        let field = |id: &'static str,
                     label: &'static str,
                     now: Option<String>,
                     all: fn(&Self, &App) -> Vec<String>,
                     set: fn(&mut Self, String)| {
            let (shown, chosen) = (this.clone(), this.clone());
            menu(
                id,
                label,
                now.map(SharedString::from),
                move |cx| shared(all(shown.read(cx), cx)),
                move |at, _, cx| {
                    chosen.update(cx, |this, cx| {
                        if let Some(name) = all(this, cx).into_iter().nth(at) {
                            set(this, name);
                            cx.notify();
                        }
                    });
                },
            )
        };
        let (channels, all) = (self.channels(cx), self.all_channels(cx));
        let channel = self.channel.clone().filter(|it| channels.contains(it));
        let becomes = self.becomes.clone().filter(|it| all.contains(it));
        let mode = field("alias-mode", tr!("Mode"), self.mode(cx), Self::modes, |this, name| {
            this.mode = Some(name);
        });
        let channel =
            field("alias-channel", tr!("Replace"), channel, Self::channels, |this, name| {
                this.channel = Some(name);
            });
        let becomes =
            field("alias-becomes", tr!("With"), becomes, Self::all_channels, |this, name| {
                this.becomes = Some(name);
            });
        let new = self.alias(cx);
        let can_add = new.as_ref().is_some_and(|new| !it.aliases.contains(new));
        let add =
            small("add-alias", tr!("Add"), can_add).on_click(cx.listener(|this, _, _, cx| {
                if let Some(alias) = this.alias(cx) {
                    this.change(|it| it.aliases.push(alias), cx);
                }
            }));
        let rows = it.aliases.iter().enumerate().map(|(at, alias)| {
            let Alias { mode, channel, becomes } = alias;
            let text = tr!("{mode}: {channel} becomes {becomes}", mode, channel, becomes);
            let remove = tool("remove-alias", QlcIcon::Remove, tr!("Remove"), true);
            let remove = remove.on_click(cx.listener(move |this, _, _, cx| {
                let remove = |it: &mut Capability| {
                    if at < it.aliases.len() {
                        it.aliases.remove(at);
                    }
                };
                this.change(remove, cx);
            }));
            let id = SharedString::from(format!("alias {text}"));
            h_flex()
                .id(id)
                .test_support()
                .px_2()
                .gap_2()
                .text_sm()
                .child(div().flex_1().min_w_0().truncate().child(text))
                .child(remove)
        });
        let rows: Vec<_> = rows.collect();
        let list = v_flex().id("alias-list").flex_1().min_h_0().overflow_y_scroll();
        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .gap_2()
            .child(line(tr!("Mode"), mode, cx))
            .child(line(tr!("Replace"), channel, cx))
            .child(line(tr!("With"), becomes, cx))
            .child(h_flex().justify_end().child(add))
            .child(list.border_1().border_color(colours(cx).line).rounded_md().children(rows))
    }
}

impl Picks for AliasPage {
    fn picked(&self) -> Option<usize> {
        Some(self.selected)
    }

    fn pick(&mut self, at: usize, _: &mut Window, cx: &mut Context<Self>) {
        self.selected = at;
        cx.notify();
    }
}

impl Render for AliasPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let def = self.draft.read(cx).def().clone();
        let all: Vec<_> = places(&def)
            .into_iter()
            .map(|(channel, place)| {
                let channel = &def.channels[channel];
                (&channel.name, &channel.capabilities[place])
            })
            .collect();
        if all.is_empty() {
            let about =
                tr!("Give a capability of a channel the preset Alias first. In its range, \
                         other channels can then be swapped.");
            return h_flex().size_full().child(empty(tr!("No aliases"), Some(about), cx));
        }
        let rows = all.iter().enumerate().map(|(at, (channel, it))| {
            let name = format!("{channel}: {} ({} - {})", it.name, it.min, it.max);
            let name = SharedString::from(name);
            row(("alias-range", at), name.clone(), self.selected == at, cx)
                .child(div().flex_1().min_w_0().truncate().child(name))
                .on_click(cx.listener(move |this, _, window, cx| this.pick(at, window, cx)))
        });
        let rows: Vec<_> = rows.collect();
        let list = listed("alias-ranges", tr!("Capabilities with aliases"), all.len(), cx);
        let list = list.w(rems(22.0)).h_full().overflow_y_scroll().children(rows);
        let fields = all.get(self.selected).map(|(_, it)| self.fields(it, cx));
        h_flex().size_full().items_start().gap_4().child(list).children(fields)
    }
}
