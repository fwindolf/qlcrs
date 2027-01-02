//! What a controller shows for each state of a widget.

use gpui_kit::component::radio::Radio;
use gpui_kit::component::select::Select;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use qlcrs_core::{Feedback, InputProfile, InputProtocol, KeyLight, PadLights, Paint, Signal};
use qlcrs_language::{text, tr, translate};

use crate::shared::choice::{Choice, Choices, choices, show};
use crate::shared::dialog::ask;
use crate::shared::form::{LABEL, number};
use crate::shared::number_field::{Chosen, NumberField};
use crate::shared::parts::focus_ring;
use crate::theme::colours;

/// The states that a controller can show.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum States {
    /// Off, on, and running because something else started it.
    Button,
    /// Off and on, such as for a page or the reset of a slider.
    Other,
    /// The lowest and the highest value.
    Slider,
}

impl States {
    fn names(self) -> &'static [&'static str] {
        match self {
            Self::Button => &[text!("Off"), text!("On"), text!("Started elsewhere")],
            Self::Other => &[text!("Off"), text!("On")],
            Self::Slider => &[text!("Lower value"), text!("Upper value")],
        }
    }
}

/// The kinds of light that the profile of a controller knows, such as bright or blinking.
pub fn kinds_of_light(profile: Option<&InputProfile>) -> Vec<Choice<Option<u8>>> {
    let known = profile.filter(|profile| profile.protocol == InputProtocol::Midi);
    let known = known.map(|profile| &profile.variants).filter(|kinds| !kinds.is_empty());
    let Some(known) = known else { return Vec::new() };
    let kinds =
        known.iter().map(|(&kind, name)| Choice { value: Some(kind), title: name.clone().into() });
    let usual = Choice { value: None, title: tr!("From plugin settings").into() };
    [usual].into_iter().chain(kinds).collect()
}

/// One field for each state, to choose its kind of light.
pub struct LightFields {
    states: States,
    kinds: Vec<Choice<Option<u8>>>,
    fields: Vec<Entity<Choices<Option<u8>>>>,
    now: PadLights,
    _chosen: Vec<Subscription>,
}

/// Another light was chosen.
pub struct LightsChanged(pub PadLights);

impl EventEmitter<LightsChanged> for LightFields {}

impl LightFields {
    pub fn new(
        kinds: &[Choice<Option<u8>>],
        now: PadLights,
        states: States,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut fields = Vec::new();
        let mut chosen = Vec::new();
        for state in 0..states.names().len() {
            let (field, on_choice) =
                choices(kinds.to_vec(), window, cx, move |this: &mut Self, kind, _, cx| {
                    *light_mut(&mut this.now, state) = kind;
                    cx.emit(LightsChanged(this.now));
                });
            fields.push(field);
            chosen.push(on_choice);
        }
        let mut this = Self { states, kinds: kinds.to_vec(), fields, now, _chosen: chosen };
        this.show(now, window, cx);
        this
    }

    pub fn now(&self) -> PadLights {
        self.now
    }

    pub fn show(&mut self, now: PadLights, window: &mut Window, cx: &mut Context<Self>) {
        self.now = now;
        // The profile does not have to know the ones in a project.
        for kind in [now.off, now.on, now.elsewhere].into_iter().flatten() {
            if self.kinds.iter().all(|known| known.value != Some(kind)) {
                let title = tr!("MIDI channel {number}", number = u32::from(kind) + 1).into();
                self.kinds.push(Choice { value: Some(kind), title });
                for field in &self.fields {
                    let kinds = self.kinds.clone();
                    field.update(cx, |field, cx| field.set_items(kinds, window, cx));
                }
            }
        }
        for (state, field) in self.fields.iter().enumerate() {
            show(field, light_mut(&mut self.now, state), window, cx);
        }
    }

    fn field(&self, state: usize) -> impl IntoElement + use<> {
        let name = translate(self.states.names()[state]);
        let field = Select::new(&self.fields[state]).accessibility_label(name);
        div().id(("light", state)).test_support().flex_1().child(field)
    }
}

fn light_mut(lights: &mut PadLights, state: usize) -> &mut Option<u8> {
    match state {
        0 => &mut lights.off,
        1 => &mut lights.on,
        _ => &mut lights.elsewhere,
    }
}

impl Render for LightFields {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let line = |(state, name): (usize, &&'static str)| {
            let name = div().w(LABEL).text_color(colours(cx).ink_muted).child(translate(name));
            h_flex().gap_2().text_sm().child(name).child(self.field(state))
        };
        v_flex().gap_2().children(self.states.names().iter().enumerate().map(line))
    }
}

/// A light that a controller can show, to choose it.
pub fn light_square(
    value: u8,
    name: &str,
    colour: u32,
    is_chosen: bool,
    cx: &App,
) -> Stateful<Div> {
    let title = SharedString::from(format!("{value}: {name}"));
    div()
        .id(("light-colour", usize::from(value)))
        .role(Role::Button)
        .size_6()
        .rounded_sm()
        .map(|square| match is_chosen {
            true => square.border_3().border_color(colours(cx).edit_ink),
            false => square.border_1().border_color(colours(cx).edge),
        })
        .bg(rgb(colour))
        .tab_index(0)
        .cursor_pointer()
        .aria_label(title.clone())
        .focus_visible(|style| style.shadow(focus_ring(cx)))
        .tooltip(move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(title.clone()).build(window, cx)
        })
}

struct FeedbackForm {
    states: States,
    values: Vec<Entity<NumberField>>,
    /// Nothing if the controller has only one kind of light, or if they are chosen elsewhere.
    lights: Option<Entity<LightFields>>,
    known: KnownLights,
    /// The state that gets the next colour.
    state: usize,
}

impl FeedbackForm {
    fn value(&self, state: usize, cx: &App) -> u8 {
        self.values.get(state).map_or(0, |field| field.read(cx).value(cx) as u8)
    }

    fn put(&mut self, value: u8, window: &mut Window, cx: &mut Context<Self>) {
        let field = self.values[self.state].clone();
        field.update(cx, |field, cx| field.set(value.into(), window, cx));
        cx.notify();
    }
}

impl Render for FeedbackForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let line_colour = colours(cx).edge;
        let square = |colour: Option<u32>| {
            let square = div().size_5().rounded_sm().border_1().border_color(line_colour);
            match colour {
                Some(colour) => square.bg(rgb(colour)),
                None => square,
            }
        };
        let has_colours = !self.known.all.is_empty();
        let line = |(state, field): (usize, &Entity<NumberField>)| {
            let value = self.value(state, cx);
            let light = self.known.shown(value);
            let name = light.filter(|_| self.known.is_own).map(|light| light.name.clone());
            let chosen = Radio::new(("state", state))
                .checked(self.state == state)
                .aria_label(translate(self.states.names()[state]))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.state = state;
                    cx.notify();
                }));
            h_flex()
                .gap_2()
                .children(has_colours.then_some(chosen))
                .child(field.clone())
                .children(has_colours.then(|| square(light.map(|light| light.colour.0))))
                .children(name.map(|name| div().text_sm().child(name)))
        };
        let lines: Vec<_> = self.values.iter().enumerate().map(line).collect();
        let now = self.value(self.state, cx);
        // A palette has too many, and its colours tell them apart.
        let names_lights = self.known.is_own && self.known.all.len() <= 8;
        let known = self.known.all.iter().map(|light| {
            let (value, name) = (light.value, &light.name);
            let text = names_lights.then(|| div().text_sm().child(name.clone()));
            let square = light_square(value, name, light.colour.0, now == value, cx)
                .test_support()
                .on_click(cx.listener(move |this, _, window, cx| this.put(value, window, cx)));
            h_flex().gap_2().child(square).children(text)
        });
        v_flex()
            .gap_3()
            .children(lines)
            .children(has_colours.then(|| {
                let lights = h_flex().flex_wrap().children(known);
                if names_lights { lights.gap_4() } else { lights.gap_1() }
            }))
            .children(self.lights.clone().map(|lights| {
                v_flex().gap_2().child(div().text_sm().child(tr!("MIDI channel"))).child(lights)
            }))
    }
}

/// What a control can show.
#[derive(Debug, PartialEq)]
pub struct KnownLights {
    pub all: Vec<KeyLight>,
    /// They are all that it can show, whatever it gets.
    is_own: bool,
}

impl KnownLights {
    /// Its own lights, if it has some, or else all colours of its controller.
    pub fn new(profile: Option<&InputProfile>, own: Option<&[KeyLight]>) -> Self {
        let light = |value, name: &str, colour| KeyLight { value, name: name.into(), colour };
        let Some(own) = own else {
            let colours = profile.into_iter().flat_map(|profile| &profile.colours);
            let all = colours.map(|(value, (name, colour))| light(*value, name, Paint(*colour)));
            return Self { all: all.collect(), is_own: false };
        };
        let mut all = own.to_vec();
        // A layout only has what shines.
        if !all.is_empty() && all.iter().all(|light| light.value != 0) {
            all.push(light(0, tr!("Off"), Paint(0)));
        }
        Self { all, is_own: true }
    }

    pub fn shown(&self, value: u8) -> Option<&KeyLight> {
        match self.is_own {
            true => KeyLight::shown(&self.all, value),
            false => self.all.iter().find(|light| light.value == value),
        }
    }
}

/// Asks for the values that the controller gets, and for the kinds of light. Buttons have these in
/// their own window. With `lights`, the control can show nothing else.
pub fn ask_for_feedback(
    profile: Option<&InputProfile>,
    lights: Option<&[KeyLight]>,
    now: Feedback,
    states: States,
    window: &mut Window,
    cx: &mut App,
    then: impl Fn(Feedback, &mut App) + 'static,
) {
    let values = [now.off.value, now.on.value, now.elsewhere.value];
    let names = states.names().iter().zip(values);
    let fields =
        names.map(|(name, value)| number(translate(name), value.into(), 0..=255, window, cx));
    let values: Vec<_> = fields.collect();
    let kinds = if lights.is_some() { Vec::new() } else { kinds_of_light(profile) };
    let fields_of_lights = (states != States::Button && !kinds.is_empty())
        .then(|| cx.new(|cx| LightFields::new(&kinds, now.lights(), states, window, cx)));
    let known = KnownLights::new(profile, lights);
    let form = cx.new(|cx| {
        for field in &values {
            cx.subscribe(field, |_, _, _: &Chosen, cx| cx.notify()).detach();
        }
        FeedbackForm { states, values, lights: fields_of_lights, known, state: 0 }
    });
    let first = form.read(cx).values[0].clone();
    let shown = form.clone();
    ask(tr!("Custom feedback"), form, tr!("OK"), px(420.0), window, cx, move |_, cx| {
        let form = shown.read(cx);
        let signal = |state: usize, before: Signal| match form.values.get(state) {
            Some(field) => Signal { value: field.read(cx).value(cx) as u8, ..before },
            None => before,
        };
        let mut new = Feedback {
            off: signal(0, now.off),
            on: signal(1, now.on),
            elsewhere: signal(2, now.elsewhere),
        };
        if let Some(lights) = &form.lights {
            new.set_lights(lights.read(cx).now());
        }
        then(new, cx);
        true
    });
    first.update(cx, |first, cx| first.focus(window, cx));
}
