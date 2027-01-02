//! The window that makes and changes an input profile.

use std::collections::BTreeSet;
use std::ops::Range;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::select::Select;
use gpui_kit::component::tab::TabBar;
use gpui_kit::component::{Icon, Sizable as _, StyledExt as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_api::{Answer, Request};
use qlcrs_core::{
    Command, ControlKind, ControllerLayout, InputProfile, InputProtocol, ProfileControl, Show,
};
use qlcrs_language::{text, tr, translate};

use super::profile_draft::{Detection, moves, set_kind};
use super::profile_forms::{ChannelEntry, Entry, LABEL, ask_for_channel, ask_for_entry, line};
use crate::icons::QlcIcon;
use crate::session::{ControlUsed, Session};
use crate::shared::choice::{Choice, Choices, choices, named, show};
use crate::shared::dialog::{ask_and_keep, choose};
use crate::shared::number_field::{Chosen, NumberField};
use crate::shared::parts::{number, switch, tool};
use crate::theme::{colours, sizes};

/// In rems.
const WIDTH: f32 = 46.0;
const HEIGHT: f32 = 44.0;
const HEAD_AND_FOOT: f32 = 12.0;

/// How long the control that was used last is marked, as in QLC+.
const USED: Duration = Duration::from_millis(250);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    General,
    Mapping,
    Colours,
    Variants,
}

const TABS: [(Tab, &str); 4] = [
    (Tab::General, text!("General")),
    (Tab::Mapping, text!("Input Mapping")),
    (Tab::Colours, text!("Colors")),
    (Tab::Variants, text!("MIDI Channels")),
];

/// The fields for what the selected channels do.
struct Behaviour {
    relative: Entity<Choices<bool>>,
    /// Of a fader, and of an encoder. Both have their own limits.
    sensitivity: Entity<NumberField>,
    step: Entity<NumberField>,
    off: Entity<NumberField>,
    on: Entity<NumberField>,
    /// Made again with the table of the MIDI channels.
    variant: (Entity<Choices<Option<u8>>>, Subscription),
}

struct ProfileEditor {
    session: Entity<Session>,
    draft: InputProfile,
    /// What the window began with.
    original: InputProfile,
    /// The name that the profile had.
    before: Option<String>,
    /// The names of all profiles.
    names: Vec<String>,
    manufacturer: Entity<InputState>,
    model: Entity<InputState>,
    protocols: Entity<Choices<InputProtocol>>,
    tab: Tab,
    /// The selected channels, and the one that the behaviour is shown of.
    selected: BTreeSet<u32>,
    lead: Option<u32>,
    list: FocusHandle,
    scroll: UniformListScrollHandle,
    behaviour: Behaviour,
    /// The selected rows of the two tables.
    colour: Option<u8>,
    variant: Option<u8>,
    detection: Option<Detection>,
    used: Option<(u32, Task<()>)>,
    is_saving: bool,
    _hears: Vec<Subscription>,
}

fn variants(profile: &InputProfile) -> Vec<Choice<Option<u8>>> {
    let usual = Choice { value: None, title: tr!("From plugin settings").into() };
    let others = profile.variants.iter().map(|(&value, name)| Choice {
        value: Some(value),
        title: match name.is_empty() {
            true => format!("{}", u32::from(value) + 1).into(),
            false => name.clone().into(),
        },
    });
    [usual].into_iter().chain(others).collect()
}

fn variant_field(
    profile: &InputProfile,
    window: &mut Window,
    cx: &mut Context<ProfileEditor>,
) -> (Entity<Choices<Option<u8>>>, Subscription) {
    choices(variants(profile), window, cx, |this, variant, _, cx| {
        this.change_buttons(cx, |control| control.variant = variant);
    })
}

impl ProfileEditor {
    fn new(
        session: Entity<Session>,
        before: Option<Arc<InputProfile>>,
        names: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = before.as_ref().map(|profile| profile.name());
        let draft = match before {
            Some(profile) => (*profile).clone(),
            None => InputProfile { note_off: true, ..InputProfile::default() },
        };
        let mut hears = Vec::new();
        let mut text = |text: &str, cx: &mut Context<Self>| {
            let field = cx.new(|cx| InputState::new(window, cx).default_value(text.to_owned()));
            hears.push(cx.observe(&field, |_, _, cx| cx.notify()));
            field
        };
        let (manufacturer, model) = (text(&draft.manufacturer, cx), text(&draft.model, cx));
        let (protocols, hears_protocol) =
            choices(named(&InputProtocol::ALL), window, cx, |this: &mut Self, protocol, _, cx| {
                this.draft.protocol = protocol;
                cx.notify();
            });
        show(&protocols, &draft.protocol, window, cx);
        hears.push(hears_protocol);
        let (relative, hears_relative) = choices(
            named(&[(false, text!("Absolute")), (true, text!("Relative"))]),
            window,
            cx,
            |this: &mut Self, relative, window, cx| {
                this.change(cx, |control| {
                    if moves(control.kind) {
                        control.relative = relative;
                    }
                });
                this.show_lead(window, cx);
            },
        );
        hears.push(hears_relative);
        let mut field = |id, label, range, cx: &mut Context<Self>| {
            let field = cx.new(|cx| {
                NumberField::new(
                    id,
                    label,
                    *std::ops::RangeInclusive::start(&range),
                    range,
                    window,
                    cx,
                )
                .aligned_to(LABEL)
            });
            hears.push(cx.subscribe_in(&field, window, |this, _, _: &Chosen, window, cx| {
                this.take_numbers(cx);
                this.show_lead(window, cx);
            }));
            field
        };
        let behaviour = Behaviour {
            relative,
            sensitivity: field("sensitivity", tr!("Sensitivity"), 10..=100, cx),
            step: field("encoder-sensitivity", tr!("Sensitivity"), 1..=20, cx),
            off: field("lower-value", tr!("Lower value"), 0..=255, cx),
            on: field("upper-value", tr!("Upper value"), 0..=255, cx),
            variant: variant_field(&draft, window, cx),
        };
        hears.push(cx.subscribe(&session, |this, _, used: &ControlUsed, cx| {
            this.hear(used, cx);
        }));
        let mut this = Self {
            session,
            tab: if name.is_some() { Tab::Mapping } else { Tab::General },
            before: name,
            names,
            manufacturer,
            model,
            protocols,
            selected: BTreeSet::new(),
            lead: None,
            list: cx.focus_handle(),
            scroll: UniformListScrollHandle::new(),
            behaviour,
            colour: None,
            variant: None,
            detection: None,
            used: None,
            is_saving: false,
            _hears: hears,
            original: draft.clone(),
            draft,
        };
        if let Some(&first) = this.draft.controls.keys().next() {
            this.select([first].into(), Some(first), window, cx);
        }
        this
    }

    fn hear(&mut self, used: &ControlUsed, cx: &mut Context<Self>) {
        let channel = used.channel;
        if let Some(detection) = &mut self.detection {
            detection.hear(&mut self.draft, (channel, used.value), used.name.as_deref());
        }
        let Some(row) = self.draft.controls.keys().position(|known| *known == channel) else {
            return;
        };
        self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
        let ends = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(USED).await;
            // The window may be closed by now.
            _ = this.update(cx, |this, cx| {
                this.used = None;
                cx.notify();
            });
        });
        self.used = Some((channel, ends));
        cx.notify();
    }

    fn change(&mut self, cx: &mut Context<Self>, change: impl Fn(&mut ProfileControl)) {
        for channel in &self.selected {
            if let Some(control) = self.draft.controls.get_mut(channel) {
                change(control);
            }
        }
        cx.notify();
    }

    fn change_buttons(&mut self, cx: &mut Context<Self>, change: impl Fn(&mut ProfileControl)) {
        self.change(cx, |control| {
            if control.kind == ControlKind::Button {
                change(control);
            }
        });
    }

    /// What all selected channels have for which there is a value. Nothing if they differ.
    fn common<T: PartialEq>(&self, value: impl Fn(&ProfileControl) -> Option<T>) -> Option<T> {
        let selected = self.selected.iter().filter_map(|channel| self.draft.controls.get(channel));
        let mut values = selected.filter_map(value);
        let first = values.next()?;
        values.all(|other| other == first).then_some(first)
    }

    /// The names of the numbers that the selected channels do not share.
    fn mixed(&self) -> Vec<&'static str> {
        let button = |value: fn(&ProfileControl) -> u8| {
            self.common(|control| (control.kind == ControlKind::Button).then(|| value(control)))
        };
        let Some(lead) = self.lead() else { return Vec::new() };
        let is_button = lead.kind == ControlKind::Button;
        let sensitivity = self.common(|control| {
            let counts = match lead.kind {
                ControlKind::Encoder => control.kind == ControlKind::Encoder,
                _ => moves(control.kind) && control.relative,
            };
            counts.then_some(control.sensitivity)
        });
        let has_sensitivity = lead.relative || lead.kind == ControlKind::Encoder;
        let extra = self
            .common(|control| (control.kind == ControlKind::Button).then_some(control.extra_press));
        [
            (tr!("Type"), self.common(|control| Some(control.kind)).is_none()),
            (tr!("Sensitivity"), has_sensitivity && sensitivity.is_none()),
            (tr!("Extra Press/Release"), is_button && extra.is_none()),
            (tr!("Lower value"), is_button && button(|it| it.off).is_none()),
            (tr!("Upper value"), is_button && button(|it| it.on).is_none()),
        ]
        .into_iter()
        .filter_map(|(name, is_mixed)| is_mixed.then_some(name))
        .collect()
    }

    fn lead(&self) -> Option<&ProfileControl> {
        self.draft.controls.get(&self.lead?)
    }

    /// Takes what is typed in the fields of the behaviour, if it is something else than before.
    fn take_numbers(&mut self, cx: &mut Context<Self>) {
        let Some(lead) = self.lead().cloned() else { return };
        let value = |field: &Entity<NumberField>, cx: &App| field.read(cx).value(cx);
        match lead.kind {
            ControlKind::Button => {
                let off = value(&self.behaviour.off, cx) as u8;
                let on = value(&self.behaviour.on, cx) as u8;
                if off != lead.off {
                    self.change_buttons(cx, |control| control.off = off);
                }
                if on != lead.on {
                    self.change_buttons(cx, |control| control.on = on);
                }
            }
            ControlKind::Encoder => {
                let step = value(&self.behaviour.step, cx) as i32;
                if step != lead.sensitivity.abs() {
                    self.change(cx, |control| {
                        if control.kind == ControlKind::Encoder {
                            control.sensitivity = step;
                        }
                    });
                }
            }
            _ if lead.relative => {
                let sensitivity = value(&self.behaviour.sensitivity, cx) as i32;
                if sensitivity != lead.sensitivity.abs() {
                    self.change(cx, |control| {
                        if control.relative && moves(control.kind) {
                            control.sensitivity = sensitivity;
                        }
                    });
                }
            }
            _ => {}
        }
    }

    /// Fills the fields of the behaviour.
    fn show_lead(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        let Some(lead) = self.lead().cloned() else { return };
        let behaviour = &self.behaviour;
        // An encoder that counts backwards in its file does the same as one that does not.
        let sensitivity = lead.sensitivity.unsigned_abs();
        for (field, value) in [
            (&behaviour.sensitivity, sensitivity),
            (&behaviour.step, sensitivity),
            (&behaviour.off, lead.off.into()),
            (&behaviour.on, lead.on.into()),
        ] {
            field.update(cx, |field, cx| field.set(value, window, cx));
        }
        behaviour.sensitivity.update(cx, |field, cx| field.disable(!lead.relative, window, cx));
        let relative = self.common(|control| moves(control.kind).then_some(control.relative));
        show_or_mixed(&behaviour.relative, relative, window, cx);
        let is_button = |control: &ProfileControl| control.kind == ControlKind::Button;
        let variant = self.common(|control| is_button(control).then_some(control.variant));
        show_or_mixed(&behaviour.variant.0, variant, window, cx);
    }

    fn select(
        &mut self,
        channels: BTreeSet<u32>,
        lead: Option<u32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.take_numbers(cx);
        (self.selected, self.lead) = (channels, lead);
        self.show_lead(window, cx);
    }

    fn click(
        &mut self,
        channel: u32,
        keys: Modifiers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut selected = self.selected.clone();
        let lead = match self.lead.filter(|_| keys.shift) {
            // The first one stays, so that the next click can make it more or less.
            Some(lead) => {
                let all = self.draft.controls.range(lead.min(channel)..=lead.max(channel));
                selected = all.map(|(&channel, _)| channel).collect();
                Some(lead)
            }
            None if keys.secondary(cx) => {
                if !selected.remove(&channel) {
                    selected.insert(channel);
                }
                let last = selected.last().copied();
                selected.contains(&channel).then_some(channel).or(last)
            }
            None => {
                selected = [channel].into();
                Some(channel)
            }
        };
        self.select(selected, lead, window, cx);
    }

    /// The keys in the list. Gives whether it was one of them.
    fn press(&mut self, key: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let channels: Vec<_> = self.draft.controls.keys().copied().collect();
        if key.modifiers.secondary(cx) && key.key == "a" {
            let lead = self.lead.or(channels.first().copied());
            self.select(channels.into_iter().collect(), lead, window, cx);
            return true;
        }
        let extends = key.modifiers.shift;
        if (Modifiers { shift: false, ..key.modifiers }).modified() {
            return false;
        }
        // The end that moves is the one that is not the lead.
        let ends = (self.selected.first().copied(), self.selected.last().copied());
        let end = if ends.0 == self.lead { ends.1 } else { ends.0 };
        let now = if extends { end } else { self.lead };
        if let Some(to) = step(&key.key, now, &channels) {
            match self.lead.filter(|_| extends) {
                Some(_) => self.click(to, key.modifiers, window, cx),
                None => self.select([to].into(), Some(to), window, cx),
            }
            self.show_channel(to);
            return true;
        }
        match key.key.as_str() {
            "delete" | "backspace" => {
                self.remove(window, cx);
                true
            }
            "enter" if !self.selected.is_empty() => {
                self.edit(window, cx);
                true
            }
            _ => false,
        }
    }

    /// The list takes the keys again, as soon as the window that asked is gone.
    fn return_to_list(&self, window: &mut Window, cx: &mut App) {
        let list = self.list.clone();
        window.defer(cx, move |window, cx| {
            window.defer(cx, move |window, cx| list.focus(window, cx))
        });
    }

    fn show_channel(&self, channel: u32) {
        if let Some(row) = self.draft.controls.keys().position(|known| *known == channel) {
            self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
        }
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.take_numbers(cx);
        let this = cx.weak_entity();
        let now =
            ChannelEntry { channel: Some(0), name: String::new(), kind: Some(ControlKind::Button) };
        let rest = (self.draft.protocol == InputProtocol::Midi, self.taken(None));
        ask_for_channel(tr!("Add channel"), now, rest, window, cx, move |entry, window, cx| {
            // The window may be closed by now.
            _ = this.update(cx, |this, cx| {
                let Some(channel) = entry.channel else { return };
                let mut control = ProfileControl { name: entry.name, ..ProfileControl::default() };
                set_kind(&mut control, entry.kind.unwrap_or_default());
                // It may have been detected meanwhile.
                this.draft.controls.insert(channel, control);
                this.select([channel].into(), Some(channel), window, cx);
                this.show_channel(channel);
                this.return_to_list(window, cx);
            });
        });
    }

    fn taken(&self, besides: Option<u32>) -> BTreeSet<u32> {
        let channels = self.draft.controls.keys().copied();
        channels.filter(|channel| Some(*channel) != besides).collect()
    }

    fn edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.take_numbers(cx);
        let this = cx.weak_entity();
        let only = self.selected.first().copied().filter(|_| self.selected.len() == 1);
        let only = only.and_then(|channel| Some((channel, self.draft.controls.get(&channel)?)));
        let (title, now) = match only {
            Some((channel, control)) => (
                tr!("Edit channel").to_owned(),
                ChannelEntry {
                    channel: Some(channel),
                    name: control.name.clone(),
                    kind: Some(control.kind),
                },
            ),
            None if self.selected.is_empty() => return,
            None => {
                let name = self.common(|control| Some(control.name.clone())).unwrap_or_default();
                let kind = self.common(|control| Some(control.kind));
                let title = tr!("Edit {count} channels", count = self.selected.len());
                (title, ChannelEntry { channel: None, name, kind })
            }
        };
        let before = now.channel;
        let rest = (self.draft.protocol == InputProtocol::Midi, self.taken(before));
        ask_for_channel(title, now, rest, window, cx, move |entry, window, cx| {
            _ = this.update(cx, |this, cx| {
                // As in QLC+, a name that is empty changes nothing.
                this.change(cx, |control| {
                    if !entry.name.is_empty() {
                        control.name.clone_from(&entry.name);
                    }
                    if let Some(kind) = entry.kind {
                        set_kind(control, kind);
                    }
                });
                if let (Some(from), Some(to)) = (before, entry.channel)
                    && from != to
                    && let Some(control) = this.draft.controls.remove(&from)
                {
                    this.draft.controls.insert(to, control);
                    (this.selected, this.lead) = ([to].into(), Some(to));
                    this.show_channel(to);
                }
                this.show_lead(window, cx);
                this.return_to_list(window, cx);
            });
        });
    }

    fn remove(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let gone = self.selected.clone();
        if gone.len() < 2 {
            self.remove_channels(&gone, window, cx);
            return;
        }
        let question = tr!("Delete all {count} selected channels?", count = gone.len());
        let answer = choose(question, None, (&[text!("Delete"), text!("Cancel")], 1), window, cx);
        cx.spawn_in(window, async move |this, cx| {
            if answer.await == Ok(0) {
                _ = this.update_in(cx, |this, window, cx| {
                    this.remove_channels(&gone, window, cx);
                });
            }
        })
        .detach();
    }

    fn remove_channels(
        &mut self,
        gone: &BTreeSet<u32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(&last) = gone.last() else { return };
        self.draft.controls.retain(|channel, _| !gone.contains(channel));
        let after = self.draft.controls.range(last..).next();
        let next = after.or_else(|| self.draft.controls.range(..last).next_back());
        let next = next.map(|(&channel, _)| channel);
        // What is typed was for a channel that is gone.
        (self.selected, self.lead) = (next.into_iter().collect(), next);
        self.show_lead(window, cx);
    }

    fn detect(&mut self, cx: &mut Context<Self>) {
        self.detection = match self.detection {
            Some(_) => None,
            None => Some(Detection::default()),
        };
        cx.notify();
    }

    fn add_colour(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let now = Entry { value: 0, label: String::new(), colour: Some(0xff_ffff) };
        ask_for_entry(
            tr!("Add color"),
            (tr!("Value"), 0..=255),
            now,
            window,
            cx,
            move |entry, cx| {
                _ = this.update(cx, |this, cx| {
                    let value = entry.value as u8;
                    this.draft.colours.insert(value, (entry.label, entry.colour.unwrap_or(0)));
                    this.colour = Some(value);
                    cx.notify();
                });
            },
        );
    }

    fn add_variant(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let now = Entry { value: 1, label: String::new(), colour: None };
        let (title, window_handle) = (tr!("Add MIDI channel"), window.window_handle());
        ask_for_entry(title, (tr!("MIDI channel"), 1..=16), now, window, cx, move |entry, cx| {
            let this = this.clone();
            // The window is busy with the one that asks.
            cx.defer(move |cx| {
                _ = window_handle.update(cx, |_, window, cx| {
                    _ = this.update(cx, |this, cx| {
                        let value = entry.value.saturating_sub(1) as u8;
                        this.draft.variants.insert(value, entry.label);
                        this.variant = Some(value);
                        this.list_variants(window, cx);
                    });
                });
            });
        });
    }

    fn remove_colour(&mut self, cx: &mut Context<Self>) {
        self.draft.colours.retain(|value, _| Some(*value) != self.colour);
        self.colour = None;
        cx.notify();
    }

    fn remove_variant(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.draft.variants.retain(|value, _| Some(*value) != self.variant);
        self.variant = None;
        self.list_variants(window, cx);
    }

    fn list_variants(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.behaviour.variant = variant_field(&self.draft, window, cx);
        self.show_lead(window, cx);
    }

    fn typed(&self, cx: &App) -> (String, String) {
        let text = |field: &Entity<InputState>| {
            field.read(cx).value().split_whitespace().collect::<Vec<_>>().join(" ")
        };
        (text(&self.manufacturer), text(&self.model))
    }

    /// The name that "OK" would take from another profile.
    fn replaces(&self, cx: &App) -> Option<String> {
        let (manufacturer, model) = self.typed(cx);
        let name = format!("{manufacturer} {model}");
        (self.before.as_ref() != Some(&name) && self.names.contains(&name)).then_some(name)
    }

    /// Whether the window can close without "OK". Otherwise it asks, because no undo brings back what
    /// was entered.
    fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.detection.take().is_some() {
            cx.notify();
            return false;
        }
        self.take_numbers(cx);
        let mut now = self.draft.clone();
        (now.manufacturer, now.model) = self.typed(cx);
        if now == self.original {
            return true;
        }
        let question = tr!("Discard the changes to this input profile?");
        let answer =
            choose(question, None, (&[text!("Discard"), text!("Keep editing")], 1), window, cx);
        cx.spawn_in(window, async move |this, cx| {
            if answer.await == Ok(0) {
                // It may be saved by now.
                _ = this.update_in(cx, |_, window, cx| {
                    window.defer(cx, |window, cx| window.close_dialog(cx));
                });
            }
        })
        .detach();
        false
    }

    fn is_ready(&self, cx: &App) -> bool {
        let (manufacturer, model) = self.typed(cx);
        !manufacturer.is_empty() && !model.is_empty() && !self.is_saving
    }

    /// Saves, and then closes the window. It stays open if that fails, so that nothing is lost.
    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_ready(cx) {
            return;
        }
        self.take_numbers(cx);
        self.detection = None;
        (self.draft.manufacturer, self.draft.model) = self.typed(cx);
        let profile = Arc::new(self.draft.clone());
        self.is_saving = true;
        let request = Request::SaveProfile(profile.clone());
        let answer = self.session.update(cx, |session, cx| session.question(request, cx));
        cx.spawn_in(window, async move |this, cx| {
            // Without an answer, the user was told why.
            let is_saved = matches!(answer.await, Ok(Answer::Done));
            _ = this.update_in(cx, |this, window, cx| {
                this.is_saving = false;
                if is_saved {
                    this.put_into_show(&profile, cx);
                    cx.emit(ProfileSaved(profile.name()));
                    window.defer(cx, |window, cx| window.close_dialog(cx));
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// As in QLC+, the universes that have this profile follow it at once.
    fn put_into_show(&self, profile: &Arc<InputProfile>, cx: &mut Context<Self>) {
        self.session.update(cx, |session, cx| {
            let commands = follow(&session.ahead(), self.before.as_deref(), profile);
            if !commands.is_empty() {
                session.edit(
                    tr!("Change input profile {name}", name = profile.name()),
                    commands,
                    cx,
                );
            }
        });
    }
}

/// A profile of the library is another one now.
pub struct ProfileSaved(pub String);

impl EventEmitter<ProfileSaved> for ProfileEditor {}

/// Puts a changed profile in the place of the one that was called `before`.
fn follow(show: &Show, before: Option<&str>, profile: &Arc<InputProfile>) -> Vec<Command> {
    let name = profile.name();
    let uses = |name: &str| {
        let universes = show.universes.iter();
        let uses = universes.filter(|(_, universe)| universe.profile.as_deref() == Some(name));
        uses.map(|(&id, _)| id).collect::<Vec<_>>()
    };
    let renamed = before.filter(|before| *before != name);
    let moved = renamed.map(&uses).unwrap_or_default();
    let is_known = show.profiles.get(&name).is_some_and(|known| known == profile);
    let mut commands = Vec::new();
    let is_in_show = show.profiles.contains_key(&name) || !moved.is_empty();
    if !is_known && is_in_show {
        commands.push(Command::PutProfile(profile.clone()));
    }
    for id in &moved {
        commands
            .extend(show.change_universe(*id, |universe| universe.profile = Some(name.clone())));
    }
    if let Some(before) = renamed.filter(|before| show.profiles.contains_key(*before)) {
        // Only the name is another one.
        let is_free = is_in_show && !show.layouts.contains_key(&name);
        if let Some(layout) = show.layouts.get(before).filter(|_| is_free) {
            let layout = ControllerLayout { profile: name.clone(), ..(**layout).clone() };
            if layout.check(profile).is_ok() {
                commands.push(Command::PutLayout(layout.into()));
            }
        }
        commands.push(Command::RemoveProfile(before.to_owned()));
    }
    commands
}

/// Where a key goes in a list, from what is selected now.
fn step<T: Copy + PartialEq>(key: &str, now: Option<T>, all: &[T]) -> Option<T> {
    let last = all.len().checked_sub(1)?;
    let at = all.iter().position(|it| Some(*it) == now);
    let to = match key {
        "up" => at.map_or(last, |row| row.saturating_sub(1)),
        "down" => at.map_or(0, |row| (row + 1).min(last)),
        "home" => 0,
        "end" => last,
        _ => return None,
    };
    Some(all[to])
}

fn show_or_mixed<T: Clone + PartialEq + 'static>(
    field: &Entity<Choices<T>>,
    value: Option<T>,
    window: &mut Window,
    cx: &mut App,
) {
    match value {
        Some(value) => show(field, &value, window, cx),
        None => field.update(cx, |field, cx| field.set_selected_index(None, window, cx)),
    }
}

fn titles(columns: impl IntoIterator<Item = Div>, cx: &App) -> Div {
    h_flex()
        .h(sizes(cx).row_sm)
        .flex_shrink_0()
        .px_2()
        .gap_2()
        .border_b_1()
        .border_color(colours(cx).line)
        .text_sm()
        .text_color(colours(cx).ink_muted)
        .children(columns)
}

fn row(id: impl Into<ElementId>, name: String, on: bool, cx: &App) -> Stateful<Div> {
    let look = colours(cx);
    h_flex()
        .id(id)
        .role(Role::ListBoxOption)
        .aria_label(name)
        .aria_selected(on)
        .w_full()
        .h(sizes(cx).row_sm)
        .flex_shrink_0()
        .px_2()
        .gap_2()
        .text_sm()
        .map(|row| match on {
            true => row.bg(look.edit_soft),
            false => row.hover(|row| row.bg(look.hover)),
        })
}

fn frame(id: &'static str, name: &'static str, cx: &App) -> Stateful<Div> {
    v_flex()
        .id(id)
        .tab_index(0)
        .role(Role::ListBox)
        .aria_label(name)
        .flex_1()
        .min_h_0()
        .min_w_0()
        .border_1()
        .border_color(colours(cx).line)
        .rounded(sizes(cx).radius_sm)
        .focus_visible(|list| list.border_color(colours(cx).edit_ink))
}

/// The first column of each list.
fn first_column() -> Div {
    div().w_20().flex_shrink_0()
}

fn last_column() -> Div {
    div().w_40().flex_shrink_0()
}

pub fn kind_icon(kind: ControlKind) -> Option<QlcIcon> {
    Some(match kind {
        ControlKind::Slider => QlcIcon::Slider,
        ControlKind::Knob | ControlKind::Encoder => QlcIcon::Knob,
        ControlKind::Button => QlcIcon::Button,
        ControlKind::NextPage => QlcIcon::Right,
        ControlKind::PreviousPage => QlcIcon::Left,
        ControlKind::PageSet => QlcIcon::Effect,
        ControlKind::Other => return None,
    })
}

impl ProfileEditor {
    fn general(&self, cx: &mut Context<Self>) -> Div {
        let text = |id: &'static str, label: &'static str, field: &Entity<InputState>| {
            div().id(id).test_support().child(Input::new(field).aria_label(label))
        };
        let protocols = div().id("profile-type").test_support();
        let protocols =
            protocols.child(Select::new(&self.protocols).accessibility_label(tr!("Type")));
        let midi = (self.draft.protocol == InputProtocol::Midi).then(|| {
            let note_off = Checkbox::new("note-off")
                .label(tr!("When MIDI notes are used, send a Note Off when value is 0"))
                .checked(self.draft.note_off)
                .on_change(cx.listener(|this, &on: &bool, _, cx| {
                    this.draft.note_off = on;
                    cx.notify();
                }));
            let title = div().text_sm().font_semibold().child(tr!("MIDI Global Settings"));
            v_flex().pt_2().gap_2().child(title).child(note_off)
        });
        v_flex()
            .gap_2()
            .child(line(
                tr!("Manufacturer"),
                text("manufacturer", tr!("Manufacturer"), &self.manufacturer),
                cx,
            ))
            .child(line(tr!("Model"), text("model", tr!("Model"), &self.model), cx))
            .child(line(tr!("Type"), protocols, cx))
            .children(midi)
    }

    fn channel_row(&self, row_number: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (&channel, control) = self.draft.controls.iter().nth(row_number)?;
        let on = self.selected.contains(&channel);
        let is_used = self.used.as_ref().is_some_and(|(used, _)| *used == channel);
        let number_text = format!("{:04}", u64::from(channel) + 1);
        let name = format!("{number_text} {}", control.name);
        let number_cell =
            first_column().flex().items_center().gap_1().child(number(number_text)).children(
                is_used.then(|| {
                    div()
                        .id(("used", channel as usize))
                        .test_support()
                        .child(QlcIcon::Input.image().size_4())
                }),
            );
        let kind = last_column().flex().items_center().gap_1();
        let kind = kind
            .children(kind_icon(control.kind).map(|icon| icon.image().size_4()))
            .child(control.kind.name());
        let row = row(("profile-channel", channel as usize), name, on, cx)
            .child(number_cell)
            .child(div().flex_1().min_w_0().truncate().child(control.name.clone()))
            .child(kind)
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                this.list.focus(window, cx);
                if event.click_count() == 2 {
                    this.edit(window, cx);
                } else {
                    this.click(channel, event.modifiers(), window, cx);
                }
            }));
        Some(row.test_support().into_any_element())
    }

    fn mapping(&self, cx: &mut Context<Self>) -> Div {
        let is_any = !self.selected.is_empty();
        let detects = self.detection.is_some();
        let tools = v_flex()
            .flex_shrink_0()
            .gap_1()
            .child(
                tool("add-channel", QlcIcon::Add, tr!("Add a new channel description"), true)
                    .on_click(cx.listener(|this, _, window, cx| this.add(window, cx))),
            )
            .child(
                tool(
                    "remove-channel",
                    QlcIcon::Remove,
                    tr!("Remove the selected channels"),
                    is_any,
                )
                .on_click(cx.listener(|this, _, window, cx| this.remove(window, cx))),
            )
            .child(
                tool("edit-channel", QlcIcon::Edit, tr!("Edit the selected channel"), is_any)
                    .on_click(cx.listener(|this, _, window, cx| this.edit(window, cx))),
            )
            .child({
                let name = tr!("Automatically add channels to the list when you use the controls");
                switch("detect", QlcIcon::Wizard, name, true, detects, cx)
                    .on_click(cx.listener(|this, _, _, cx| this.detect(cx)))
            });
        let count = self.draft.controls.len();
        let rows = uniform_list(
            "profile-channels",
            count,
            cx.processor(|this, range: Range<usize>, _, cx| {
                range.filter_map(|row| this.channel_row(row, cx)).collect::<Vec<_>>()
            }),
        );
        let columns = [
            first_column().child(tr!("Channel")),
            div().flex_1().child(tr!("Name")),
            last_column().child(tr!("Type")),
        ];
        let list = frame("profile-channel-list", tr!("Channels"), cx)
            .track_focus(&self.list)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if this.press(&event.keystroke, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .when(detects, |list| list.border_dashed().border_color(colours(cx).edit_ink))
            .child(titles(columns, cx))
            .children((count == 0 && !detects).then(|| {
                let text =
                    tr!("No channels. Turn on the wizard and use the controls, or add them here.");
                div().p_2().text_sm().text_color(colours(cx).ink_muted).child(text)
            }))
            .child(rows.flex_1().min_h_0().track_scroll(&self.scroll));
        let beside = h_flex().flex_1().min_h_0().items_stretch().gap_2().child(list).child(tools);
        v_flex().size_full().gap_2().child(beside).child(self.behaviour_view(cx))
    }

    fn behaviour_view(&self, cx: &mut Context<Self>) -> Div {
        // As high as the fields of a button, so that the list keeps its size.
        let has_variants = !self.draft.variants.is_empty();
        let view = v_flex().h(rems(if has_variants { 8.5 } else { 6.0 })).flex_shrink_0().gap_2();
        let Some(lead) = self.lead() else { return view };
        let fields = &self.behaviour;
        let half = || div().flex_1().min_w_0();
        let select = |id: &'static str, label: &'static str, select: AnyElement| {
            line(label, div().id(id).test_support().child(select), cx)
        };
        let (count, mixed) = (self.selected.len(), self.mixed());
        let mut text = match count {
            1 => tr!("Behaviour").to_owned(),
            _ => tr!("Behaviour of {count} channels", count),
        };
        if !mixed.is_empty() {
            text = tr!("{text}. Mixed: {fields}", text, fields = mixed.join(", "));
        }
        let title = div().id("behaviour").test_support().min_w_0().truncate().text_sm();
        let title = title.font_semibold().child(text);
        match lead.kind {
            ControlKind::Slider | ControlKind::Knob => {
                let movement = Select::new(&fields.relative)
                    .placeholder(tr!("Mixed"))
                    .accessibility_label(tr!("Movement"));
                let movement = select("movement", tr!("Movement"), movement.into_any_element());
                view.child(title).child(
                    h_flex()
                        .gap_4()
                        .child(half().child(movement))
                        .child(half().child(fields.sensitivity.clone())),
                )
            }
            ControlKind::Encoder => view
                .child(title)
                .child(h_flex().gap_4().child(half().child(fields.step.clone())).child(half())),
            ControlKind::Button => {
                let extra = Checkbox::new("extra-press")
                    .label(tr!("Generate an extra Press/Release when toggled"))
                    .checked(lead.extra_press)
                    .on_change(cx.listener(|this, &on: &bool, _, cx| {
                        this.change_buttons(cx, |control| control.extra_press = on);
                    }));
                let variant = has_variants.then(|| {
                    let field = Select::new(&fields.variant.0)
                        .placeholder(tr!("Mixed"))
                        .accessibility_label(tr!("MIDI channel"));
                    select("button-midi-channel", tr!("MIDI channel"), field.into_any_element())
                });
                view.child(h_flex().gap_4().justify_between().child(title).child(extra))
                    .child(div().text_sm().child(tr!("Custom feedback")))
                    .child(
                        h_flex()
                            .gap_4()
                            .child(half().child(fields.off.clone()))
                            .child(half().child(fields.on.clone())),
                    )
                    .children(variant)
            }
            _ => view,
        }
    }

    fn colours_view(&self, cx: &mut Context<Self>) -> Div {
        let tools = v_flex()
            .flex_shrink_0()
            .gap_1()
            .child(
                tool("add-colour", QlcIcon::Add, tr!("Add a new color"), true)
                    .on_click(cx.listener(|this, _, window, cx| this.add_colour(window, cx))),
            )
            .child(
                tool(
                    "remove-colour",
                    QlcIcon::Remove,
                    tr!("Remove the selected color"),
                    self.colour.is_some(),
                )
                .on_click(cx.listener(|this, _, _, cx| this.remove_colour(cx))),
            );
        let rows = self.draft.colours.iter().map(|(&value, (label, colour))| {
            let swatch = div().h_4().flex_1().border_1().border_color(colours(cx).edge);
            let id = ("profile-colour", usize::from(value));
            row(id, format!("{value} {label}"), self.colour == Some(value), cx)
                .child(first_column().child(number(value.to_string())))
                .child(div().flex_1().min_w_0().truncate().child(label.clone()))
                .child(last_column().flex().child(swatch.bg(rgb(*colour))))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.colour = Some(value);
                    cx.notify();
                }))
                .test_support()
        });
        let rows: Vec<_> = rows.collect();
        let columns = [
            first_column().child(tr!("Value")),
            div().flex_1().child(tr!("Label")),
            last_column().child(tr!("Color")),
        ];
        let list = frame("profile-colours", tr!("Colors"), cx)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                let values: Vec<_> = this.draft.colours.keys().copied().collect();
                if let Some(value) = step(&event.keystroke.key, this.colour, &values) {
                    this.colour = Some(value);
                } else if matches!(&*event.keystroke.key, "delete" | "backspace") {
                    this.remove_colour(cx);
                } else {
                    return;
                }
                cx.stop_propagation();
                cx.notify();
            }))
            .child(titles(columns, cx));
        let rows = v_flex().id("colour-rows").flex_1().min_h_0().overflow_y_scroll().children(rows);
        h_flex().size_full().items_stretch().gap_2().child(list.child(rows)).child(tools)
    }

    fn variants_view(&self, cx: &mut Context<Self>) -> Div {
        let tools = v_flex()
            .flex_shrink_0()
            .gap_1()
            .child(
                tool("add-midi-channel", QlcIcon::Add, tr!("Add a new MIDI channel"), true)
                    .on_click(cx.listener(|this, _, window, cx| this.add_variant(window, cx))),
            )
            .child(
                tool(
                    "remove-midi-channel",
                    QlcIcon::Remove,
                    tr!("Remove the selected MIDI channel"),
                    self.variant.is_some(),
                )
                .on_click(cx.listener(|this, _, window, cx| this.remove_variant(window, cx))),
            );
        let rows = self.draft.variants.iter().map(|(&value, label)| {
            let shown = (u32::from(value) + 1).to_string();
            let id = ("profile-midi-channel", usize::from(value));
            row(id, format!("{shown} {label}"), self.variant == Some(value), cx)
                .child(first_column().child(number(shown)))
                .child(div().flex_1().min_w_0().truncate().child(label.clone()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.variant = Some(value);
                    cx.notify();
                }))
                .test_support()
        });
        let rows: Vec<_> = rows.collect();
        let columns = [first_column().child(tr!("Channel")), div().flex_1().child(tr!("Name"))];
        let list = frame("profile-midi-channels", tr!("MIDI channels"), cx)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let values: Vec<_> = this.draft.variants.keys().copied().collect();
                if let Some(value) = step(&event.keystroke.key, this.variant, &values) {
                    this.variant = Some(value);
                } else if matches!(&*event.keystroke.key, "delete" | "backspace") {
                    this.remove_variant(window, cx);
                } else {
                    return;
                }
                cx.stop_propagation();
                cx.notify();
            }))
            .child(titles(columns, cx));
        let rows =
            v_flex().id("variant-rows").flex_1().min_h_0().overflow_y_scroll().children(rows);
        h_flex().size_full().items_stretch().gap_2().child(list.child(rows)).child(tools)
    }
}

impl Render for ProfileEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rem = window.rem_size();
        let room = window.viewport_size().height - rems(HEAD_AND_FOOT).to_pixels(rem);
        let tabs = TabBar::new("profile-tabs")
            .segmented()
            .selected_index(self.tab as usize)
            .children(TABS.map(|(_, name)| translate(name)))
            .on_click(cx.listener(|this, &tab: &usize, window, cx| {
                this.take_numbers(cx);
                this.show_lead(window, cx);
                this.tab = TABS[tab.min(TABS.len() - 1)].0;
                cx.notify();
            }));
        let content = match self.tab {
            Tab::General => self.general(cx),
            Tab::Mapping => self.mapping(cx),
            Tab::Colours => self.colours_view(cx),
            Tab::Variants => self.variants_view(cx),
        };
        let show = &self.session.read(cx).now().show;
        let hears = show.universes.values().any(|universe| universe.input.is_some());
        let (is_problem, note) = match self.replaces(cx) {
            Some(name) => (true, tr!("{name} exists already. OK replaces it.", name)),
            None if self.detection.is_none() || self.tab != Tab::Mapping => (false, String::new()),
            None if !hears => {
                let text = tr!("No universe has an input. Choose one in “Mapping” first.");
                (true, text.into())
            }
            None => {
                let text = tr!(
                    "Use every control once. Knobs are added as sliders, so change their type."
                );
                (false, text.into())
            }
        };
        let sign = Icon::new(IconName::TriangleAlert).small().text_color(colours(cx).danger_ink);
        let note = (!note.is_empty()).then(|| {
            h_flex()
                .id("profile-note")
                .test_support()
                .gap_1()
                .children(is_problem.then_some(sign))
                .child(div().min_w_0().truncate().child(note))
        });
        v_flex()
            .h(room.min(rems(HEIGHT).to_pixels(rem)))
            .gap_3()
            .child(h_flex().flex_shrink_0().child(tabs))
            .child(div().flex_1().min_h_0().child(content))
            .child(div().h_5().flex_shrink_0().text_sm().children(note))
    }
}

/// Changes the profile `before`, or makes a new one. `saved` gets its name.
pub fn edit_profile(
    session: Entity<Session>,
    before: Option<Arc<InputProfile>>,
    names: Vec<String>,
    window: &mut Window,
    cx: &mut App,
    saved: impl Fn(&str, &mut App) + 'static,
) {
    let is_new = before.is_none();
    let editor = cx.new(|cx| ProfileEditor::new(session, before, names, window, cx));
    cx.subscribe(&editor, move |_, ProfileSaved(name), cx| saved(name, cx)).detach();
    let (asked, filled) = (editor.clone(), editor.clone());
    let ready = move |cx: &App| filled.read(cx).is_ready(cx);
    let width = rems(WIDTH).to_pixels(window.rem_size());
    let title = match &editor.read(cx).before {
        Some(name) => tr!("Input Profile Editor: {name}", name),
        None => tr!("Input Profile Editor").into(),
    };
    let left = editor.clone();
    let take = move |window: &mut Window, cx: &mut App| {
        asked.update(cx, |editor, cx| editor.save(window, cx));
        // It closes when the profile is saved.
        false
    };
    let leave = move |window: &mut Window, cx: &mut App| {
        left.update(cx, |editor, cx| editor.leave(window, cx))
    };
    ask_and_keep(title, editor.clone(), (tr!("OK"), ready), width, window, cx, (take, leave));
    let editor = editor.read(cx);
    if is_new {
        editor.manufacturer.clone().update(cx, |field, cx| field.focus(window, cx));
    } else {
        editor.list.clone().focus(window, cx);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use qlcrs_core::{
        Command, ControlGrid, ControlShape, ControllerCase, ControllerLayout, InputProfile,
        ProfileControl, Show, Universe,
    };

    use super::follow;

    #[test]
    fn universes_follow_a_profile_with_another_name() {
        let profile = |model: &str, note_off| {
            let manufacturer = "Maker".into();
            Arc::new(InputProfile {
                manufacturer,
                model: model.into(),
                note_off,
                controls: [(1, ProfileControl::default())].into(),
                ..InputProfile::default()
            })
        };
        let mut show = Show::default();
        let old = profile("Pads", true);
        show.profiles.insert(old.name(), old.clone());
        let universe = Universe { profile: Some(old.name()), ..Universe::default() };
        show.universes.insert(0, universe.clone());

        let pad = ControlGrid {
            first: 1,
            grid: [1, 1],
            next: [1, 0],
            at: [10.0; 2],
            every: [0.0; 2],
            shape: ControlShape::Round,
            size: [5.0; 2],
            colour: None,
            line: None,
            rim: None,
            on: Vec::new(),
            below: Vec::new(),
            lights: None,
        };
        let layout = ControllerLayout {
            profile: old.name(),
            size: [20.0; 2],
            case: ControllerCase::default(),
            text: Vec::new(),
            parts: Vec::new(),
            controls: vec![pad],
        };
        show.layouts.insert(old.name(), layout.clone().into());

        assert_eq!(follow(&show, Some("Maker Pads"), &old), []);
        let changed = profile("Pads", false);
        let put = |profile: &Arc<InputProfile>| Command::PutProfile(profile.clone());
        assert_eq!(follow(&show, Some("Maker Pads"), &changed), [put(&changed)]);
        // A new one that the show does not use stays out of it.
        assert_eq!(follow(&show, None, &profile("Keys", true)), []);
        let keys = profile("Keys", true);
        let moved = Universe { profile: Some(keys.name()), ..universe };
        let expected = [
            put(&keys),
            Command::PutUniverse(0, moved),
            Command::PutLayout(ControllerLayout { profile: keys.name(), ..layout }.into()),
            Command::RemoveProfile("Maker Pads".into()),
        ];
        assert_eq!(follow(&show, Some("Maker Pads"), &keys), expected);
    }
}
