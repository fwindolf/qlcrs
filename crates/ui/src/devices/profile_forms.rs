//! The small windows of the editor of input profiles.

use std::collections::BTreeSet;
use std::rc::Rc;

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::select::Select;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;
use qlcrs_core::ControlKind;
use qlcrs_language::tr;

use super::profile_draft::{MESSAGE_NAMES, Message, Midi, note_name};
use crate::shared::choice::{Choices, choices, named, show};
use crate::shared::colour_dialog::pick_colour;
use crate::shared::dialog::ask_when;
use crate::shared::form::number;
use crate::shared::number_field::{Chosen, NumberField};
use crate::shared::parts::focus_ring;
use crate::theme::{colours, sizes};

pub const LABEL: Rems = rems(10.0);
const WIDTH: f32 = 30.0;

pub fn line(label: &'static str, field: impl IntoElement, cx: &App) -> Div {
    let label = div().w(LABEL).flex_shrink_0().text_sm().child(label);
    let label = label.text_color(colours(cx).ink_muted);
    h_flex().gap_2().child(label).child(div().flex_1().min_w_0().child(field))
}

/// What was entered about one channel, or about several.
pub struct ChannelEntry {
    /// Nothing for several channels.
    pub channel: Option<u32>,
    /// Empty if several channels have different ones.
    pub name: String,
    /// Nothing if several channels have different ones.
    pub kind: Option<ControlKind>,
}

struct MidiFields {
    channel: Entity<NumberField>,
    message: Entity<Choices<Message>>,
    parameter: Entity<NumberField>,
    chosen: Message,
}

struct ChannelForm {
    number: Option<Entity<NumberField>>,
    /// The number that all fields agree on.
    agreed: u32,
    name: Entity<InputState>,
    kinds: Entity<Choices<ControlKind>>,
    kind: Option<ControlKind>,
    midi: Option<MidiFields>,
    /// The channels that the profile has besides this one.
    taken: BTreeSet<u32>,
    _hears: Vec<Subscription>,
}

impl ChannelForm {
    fn new(
        now: ChannelEntry,
        is_midi: bool,
        taken: BTreeSet<u32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(if now.channel.is_none() { tr!("Mixed") } else { "" })
                .default_value(now.name)
        });
        let (kinds, hears_kind) =
            choices(named(&ControlKind::ALL), window, cx, |this: &mut Self, kind, _, cx| {
                this.kind = Some(kind);
                cx.notify();
            });
        if let Some(kind) = now.kind {
            show(&kinds, &kind, window, cx);
        }
        let mut hears = vec![hears_kind];
        let agreed = now.channel.unwrap_or(0);
        let mut field = |label, value, range, window: &mut Window, cx: &mut Context<Self>| {
            let field = number(label, value, range, window, cx);
            hears.push(cx.subscribe_in(&field, window, |this, _, _: &Chosen, window, cx| {
                this.agree(window, cx);
            }));
            field
        };
        let number =
            now.channel.map(|channel| field(tr!("Number"), channel + 1, 1..=65535, window, cx));
        let midi = now.channel.filter(|_| is_midi).map(|channel| {
            let midi = Midi::of(channel);
            let midi =
                midi.unwrap_or(Midi { channel: 0, message: Message::ControlChange, parameter: 0 });
            (
                field(tr!("MIDI channel"), midi.channel + 1, 1..=16, window, cx),
                field(tr!("Parameter"), midi.parameter, 0..=127, window, cx),
                midi.message,
            )
        });
        let midi = midi.map(|(channel, parameter, chosen)| {
            let (message, hears_message) = choices(
                named(&MESSAGE_NAMES),
                window,
                cx,
                |this: &mut Self, message, window, cx| {
                    // What is typed in the other fields counts first.
                    this.agree(window, cx);
                    if let Some(midi) = &mut this.midi {
                        midi.chosen = message;
                    }
                    this.agreed = this.midi_number(cx).unwrap_or(this.agreed);
                    this.show_number(window, cx);
                },
            );
            hears.push(hears_message);
            show(&message, &chosen, window, cx);
            MidiFields { channel, message, parameter, chosen }
        });
        let mut this =
            Self { number, agreed, name, kinds, kind: now.kind, midi, taken, _hears: hears };
        this.show_number(window, cx);
        this
    }

    fn midi_number(&self, cx: &App) -> Option<u32> {
        let midi = self.midi.as_ref()?;
        let (channel, parameter) = (midi.channel.read(cx), midi.parameter.read(cx));
        let channel = channel.value(cx).saturating_sub(1);
        let midi = Midi { channel, message: midi.chosen, parameter: parameter.value(cx) };
        Some(midi.number())
    }

    /// The channel, also while a field is being typed in.
    fn channel(&self, cx: &App) -> u32 {
        let typed = self.number.as_ref().map(|number| number.read(cx).value(cx).saturating_sub(1));
        match typed.filter(|typed| *typed != self.agreed) {
            Some(typed) => typed,
            // A number that is no message of MIDI stays until one is chosen.
            None if Midi::of(self.agreed).is_none() => self.agreed,
            None => self.midi_number(cx).unwrap_or(self.agreed),
        }
    }

    fn agree(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.agreed = self.channel(cx);
        self.show_number(window, cx);
    }

    fn show_number(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let agreed = self.agreed;
        if let Some(number) = &self.number {
            number.update(cx, |number, cx| number.set(agreed + 1, window, cx));
        }
        if let (Some(fields), Some(midi)) = (&mut self.midi, Midi::of(agreed)) {
            fields.chosen = midi.message;
            fields.channel.update(cx, |field, cx| field.set(midi.channel + 1, window, cx));
            fields.parameter.update(cx, |field, cx| {
                field.set(midi.parameter, window, cx);
                field.disable(!midi.message.has_parameter(), window, cx);
            });
            show(&fields.message, &midi.message, window, cx);
        }
        cx.notify();
    }

    fn is_taken(&self, cx: &App) -> bool {
        self.number.is_some() && self.taken.contains(&self.channel(cx))
    }

    fn entry(&self, cx: &App) -> ChannelEntry {
        ChannelEntry {
            channel: self.number.is_some().then(|| self.channel(cx)),
            name: self.name.read(cx).value().trim().to_owned(),
            kind: self.kind,
        }
    }
}

impl Render for ChannelForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let name = div().id("channel-name").test_support();
        let name = name.child(Input::new(&self.name).aria_label(tr!("Name")));
        let kinds = div().id("channel-kind").test_support();
        let kinds = kinds.child(
            Select::new(&self.kinds).placeholder(tr!("Mixed")).accessibility_label(tr!("Type")),
        );
        let midi = self.midi.as_ref().map(|midi| {
            let message = div().id("midi-message").test_support();
            let message =
                message.child(Select::new(&midi.message).accessibility_label(tr!("Message")));
            let note = midi.chosen.has_note().then(|| note_name(midi.parameter.read(cx).value(cx)));
            v_flex()
                .gap_2()
                .pt_2()
                .child(midi.channel.clone())
                .child(line(tr!("Message"), message, cx))
                .child(midi.parameter.clone())
                .children(note.map(|note| line(tr!("Note"), note, cx)))
        });
        let taken = self.is_taken(cx).then(|| {
            let text = tr!("Channel {number} exists already.", number = self.channel(cx) + 1);
            let text = div().id("channel-taken").test_support().text_sm().child(text);
            text.text_color(colours(cx).danger_ink)
        });
        v_flex()
            .gap_2()
            .child(line(tr!("Name"), name, cx))
            .children(self.number.clone())
            .child(line(tr!("Type"), kinds, cx))
            .children(midi)
            .child(div().h_5().children(taken))
    }
}

/// Asks about the channel `now`, which must be none of `taken`. Without a number it is about several.
pub fn ask_for_channel(
    title: impl Into<SharedString>,
    now: ChannelEntry,
    (is_midi, taken): (bool, BTreeSet<u32>),
    window: &mut Window,
    cx: &mut App,
    then: impl Fn(ChannelEntry, &mut Window, &mut App) + 'static,
) {
    let form = cx.new(|cx| ChannelForm::new(now, is_midi, taken, window, cx));
    let (asked, filled) = (form.clone(), form.clone());
    let ready = move |cx: &App| !filled.read(cx).is_taken(cx);
    let width = rems(WIDTH).to_pixels(window.rem_size());
    ask_when(title, form.clone(), (tr!("OK"), ready), width, window, cx, move |window, cx| {
        let form = asked.read(cx);
        if form.is_taken(cx) {
            return false;
        }
        then(form.entry(cx), window, cx);
        true
    });
    focus_all(&form.read(cx).name.clone(), window, cx);
}

fn focus_all(field: &Entity<InputState>, window: &mut Window, cx: &mut App) {
    field.update(cx, |field, cx| {
        field.focus(window, cx);
        field.select_all(window, cx);
    });
}

/// A value with its name, and its colour if it has one.
pub struct Entry {
    pub value: u32,
    pub label: String,
    pub colour: Option<u32>,
}

struct EntryForm {
    value: Entity<NumberField>,
    label: Entity<InputState>,
    colour: Option<u32>,
}

impl Render for EntryForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let label = div().id("entry-label").test_support();
        let label = label.child(Input::new(&self.label).aria_label(tr!("Label")));
        let colour = self.colour.map(|colour| {
            let swatch = div()
                .id("entry-colour")
                .test_support()
                .role(Role::Button)
                .aria_label(tr!("Color #{colour}", colour = format!("{colour:06x}")))
                .tab_index(0)
                .focus_visible(|swatch| swatch.shadow(focus_ring(cx)))
                .w_16()
                .h(sizes(cx).control_sm)
                .rounded(sizes(cx).radius_sm)
                .border_1()
                .border_color(colours(cx).edge)
                .bg(rgb(colour))
                .cursor_pointer()
                .on_click(cx.listener(move |_, _, window, cx| {
                    let this = cx.weak_entity();
                    pick_colour(tr!("Color"), colour, window, cx, move |colour, cx| {
                        // The window may be closed by now.
                        _ = this.update(cx, |this, cx| {
                            this.colour = Some(colour);
                            cx.notify();
                        });
                    });
                }));
            line(tr!("Color"), swatch, cx)
        });
        v_flex()
            .gap_2()
            .child(self.value.clone())
            .child(line(tr!("Label"), label, cx))
            .children(colour)
    }
}

/// Asks for a value of a table. One that the table has already gets the new name.
pub fn ask_for_entry(
    title: &'static str,
    (value_name, range): (&'static str, std::ops::RangeInclusive<u32>),
    now: Entry,
    window: &mut Window,
    cx: &mut App,
    then: impl Fn(Entry, &mut App) + 'static,
) {
    let form = cx.new(|cx| EntryForm {
        value: number(value_name, now.value, range, window, cx),
        label: cx.new(|cx| InputState::new(window, cx).default_value(now.label)),
        colour: now.colour,
    });
    let (asked, then) = (form.clone(), Rc::new(then));
    let width = rems(WIDTH).to_pixels(window.rem_size());
    let ready = |_: &App| true;
    ask_when(title, form.clone(), (tr!("OK"), ready), width, window, cx, move |_, cx| {
        let form = asked.read(cx);
        let entry = Entry {
            value: form.value.read(cx).value(cx),
            label: form.label.read(cx).value().trim().to_owned(),
            colour: form.colour,
        };
        then(entry, cx);
        true
    });
    form.read(cx).value.clone().update(cx, |value, cx| value.focus(window, cx));
}
