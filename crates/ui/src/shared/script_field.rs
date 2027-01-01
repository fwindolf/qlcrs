//! A field for one of the settings of a pattern that is a script.

use gpui_kit::component::input::{Input, InputEvent, InputState, NumberInput};
use gpui_kit::component::select::Select;
use gpui_kit::*;
use qlcrs_script::{Property, PropertyKind};

use super::choice::{Choice, Choices, choices, show};

/// QLC+ has them for numbers with decimals.
const LEAST: f64 = -1_000_000.0;
const MOST: f64 = 1_000_000.0;

pub struct ScriptField {
    pub property: Property,
    field: Field,
    _changed: Subscription,
}

enum Field {
    List(Entity<Choices<SharedString>>),
    Number(Entity<InputState>),
    Text(Entity<InputState>),
}

impl ScriptField {
    /// `changed` hears of every change, and whether the user is done with it.
    pub fn new<V: 'static>(
        property: &Property,
        window: &mut Window,
        cx: &mut Context<V>,
        changed: impl Fn(&mut V, bool, &mut Context<V>) + 'static,
    ) -> Self {
        let (field, _changed) = match &property.kind {
            PropertyKind::List(values) => {
                let choice = |value: &String| Choice {
                    value: SharedString::from(value.clone()),
                    title: value.clone().into(),
                };
                let all = values.iter().map(choice).collect();
                let (field, changed) =
                    choices(all, window, cx, move |this: &mut V, _, _, cx| changed(this, true, cx));
                (Field::List(field), changed)
            }
            kind => {
                let (least, most) = match kind {
                    PropertyKind::Range(least, most) => (f64::from(*least), f64::from(*most)),
                    _ => (LEAST, MOST),
                };
                let is_text = *kind == PropertyKind::Text;
                let input = cx.new(|cx| {
                    let input = InputState::new(window, cx);
                    if is_text { input } else { input.min(least).max(most).step(1.0) }
                });
                let changed = cx.subscribe(&input, move |this, _, event, cx| match event {
                    InputEvent::Change => changed(this, false, cx),
                    InputEvent::PressEnter { .. } | InputEvent::Blur => changed(this, true, cx),
                    _ => {}
                });
                (if is_text { Field::Text(input) } else { Field::Number(input) }, changed)
            }
        };
        let this = Self { property: property.clone(), field, _changed };
        this.fill(window, cx);
        this
    }

    /// Shows another value, unless it is the same that it got last.
    pub fn show(&mut self, value: &str, window: &mut Window, cx: &mut App) {
        if self.property.value != value {
            value.clone_into(&mut self.property.value);
            self.fill(window, cx);
        }
    }

    fn fill(&self, window: &mut Window, cx: &mut App) {
        let value = &self.property.value;
        match &self.field {
            Field::List(field) => show(field, &value.clone().into(), window, cx),
            Field::Number(input) | Field::Text(input) => {
                if input.read(cx).value() != *value {
                    let value = value.clone();
                    input.update(cx, |input, cx| input.set_value(value, window, cx));
                }
            }
        }
    }

    /// As the project writes it. `None` if the text is no number.
    pub fn value(&self, cx: &App) -> Option<String> {
        match (&self.field, &self.property.kind) {
            (Field::List(field), _) => field.read(cx).selected_value().map(ToString::to_string),
            (Field::Number(input), PropertyKind::Range(least, most)) => {
                let number: i32 = input.read(cx).value().trim().parse().ok()?;
                Some(number.clamp(*least, *most).to_string())
            }
            (Field::Number(input), _) => {
                let number: f64 = input.read(cx).value().trim().parse().ok()?;
                Some(((number * 1000.0).round() / 1000.0).to_string())
            }
            (Field::Text(input), _) => Some(input.read(cx).value().to_string()),
        }
    }

    pub fn element(&self) -> AnyElement {
        let name = SharedString::from(self.property.label.clone());
        match &self.field {
            Field::List(field) => Select::new(field).accessibility_label(name).into_any_element(),
            Field::Number(input) => {
                NumberInput::new(input).accessibility_label(name).into_any_element()
            }
            Field::Text(input) => Input::new(input).aria_label(name).into_any_element(),
        }
    }
}
