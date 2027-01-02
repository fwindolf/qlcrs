//! What many widgets have in common, and one value for all of them.

use std::collections::{BTreeMap, BTreeSet};

use crate::{ButtonAction, Command, Function, Show, Signal, Tempo, Widget, WidgetId, WidgetKind};

/// What a press of a button does with its function.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Press {
    Toggle,
    Flash,
}

/// A setting with its value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Setting {
    Press(Press),
    /// Of the function, in milliseconds. So it changes for everything else that starts the function, too.
    FadeIn(u32),
    FadeOut(u32),
    /// The light of the pad while the function does not run.
    PadOff(Signal),
    PadOn(Signal),
    Background(Option<u32>),
    Foreground(Option<u32>),
    Font(Option<String>),
}

/// The function that a button is for, if its times are in milliseconds.
fn timed<'a>(show: &'a Show, widget: &Widget) -> Option<&'a Function> {
    let WidgetKind::Button(_) = &widget.kind else { return None };
    let function = show.functions.get(&widget.function()?)?;
    (function.tempo == Tempo::Time).then_some(function)
}

impl Setting {
    /// All settings of the widget that it can share with others.
    pub fn all_of(show: &Show, widget: &Widget) -> Vec<Self> {
        let mut all = Vec::new();
        if let WidgetKind::Button(button) = &widget.kind {
            match button.action {
                ButtonAction::Toggle { .. } => all.push(Self::Press(Press::Toggle)),
                ButtonAction::Flash { .. } => all.push(Self::Press(Press::Flash)),
                ButtonAction::Blackout | ButtonAction::StopAll { .. } => {}
            }
            if let Some(function) = timed(show, widget) {
                let speed = function.speed;
                all.extend([Self::FadeIn(speed.fade_in), Self::FadeOut(speed.fade_out)]);
            }
            if let Some(control) = button.trigger.control {
                let feedback = control.feedback;
                all.extend([Self::PadOff(feedback.off), Self::PadOn(feedback.on)]);
            }
        }
        let style = &widget.style;
        all.extend([
            Self::Background(style.background),
            Self::Foreground(style.foreground),
            Self::Font(style.font.clone()),
        ]);
        all
    }

    fn is_same_kind(&self, other: &Self) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other)
    }

    /// The settings that each of these widgets has, with the values that are there now. Each value only once.
    pub fn shared(show: &Show, ids: &BTreeSet<WidgetId>) -> Vec<Vec<Self>> {
        let mut widgets = ids.iter().filter_map(|id| show.console.get(id));
        let Some(first) = widgets.next() else { return Vec::new() };
        let mut shared: Vec<_> =
            Self::all_of(show, first).into_iter().map(|setting| vec![setting]).collect();
        for widget in widgets {
            let all = Self::all_of(show, widget);
            shared.retain_mut(|values| {
                let Some(own) = all.iter().find(|own| own.is_same_kind(&values[0])) else {
                    return false;
                };
                if !values.contains(own) {
                    values.push(own.clone());
                }
                true
            });
        }
        shared
    }

    /// What is different after a change of a widget, to repeat it for others.
    pub fn changed(before: (&Show, &Widget), after: (&Show, &Widget)) -> Vec<Self> {
        let old = Self::all_of(before.0, before.1);
        Self::all_of(after.0, after.1)
            .into_iter()
            .filter(|setting| !old.contains(setting))
            .collect()
    }

    /// Gives all of these widgets these values. Widgets without such a setting stay as they are in that.
    pub fn set(show: &Show, ids: &BTreeSet<WidgetId>, settings: &[Self]) -> Vec<Command> {
        let (mut commands, mut functions) = (Vec::new(), BTreeMap::new());
        for (id, old) in ids.iter().filter_map(|id| Some((*id, show.console.get(id)?))) {
            let has = Self::all_of(show, old);
            let mut widget = old.clone();
            for setting in settings.iter().filter(|it| has.iter().any(|own| own.is_same_kind(it))) {
                if let Self::FadeIn(_) | Self::FadeOut(_) = setting {
                    let function = old.function();
                    let Some(id) = function.filter(|id| show.functions.contains_key(id)) else {
                        continue;
                    };
                    let function =
                        functions.entry(id).or_insert_with(|| show.functions[&id].clone());
                    function.speed = match setting {
                        Self::FadeIn(time) => function.speed.with_fade_in(*time),
                        Self::FadeOut(time) => crate::Speed { fade_out: *time, ..function.speed },
                        _ => function.speed,
                    };
                } else {
                    setting.put(&mut widget);
                }
            }
            if widget != *old {
                commands.push(Command::PutWidget(id, widget));
            }
        }
        let changed = functions.into_iter().filter(|(id, new)| show.functions[id] != *new);
        commands.extend(changed.map(|(id, function)| Command::PutFunction(id, function)));
        commands
    }

    /// Those of its function are left out.
    fn put(&self, widget: &mut Widget) {
        match self {
            Self::Background(colour) => widget.style.background = *colour,
            Self::Foreground(colour) => widget.style.foreground = *colour,
            Self::Font(font) => widget.style.font.clone_from(font),
            Self::Press(_) | Self::PadOff(_) | Self::PadOn(_) => {
                let WidgetKind::Button(button) = &mut widget.kind else { return };
                match (self, &mut button.trigger.control) {
                    (Self::PadOff(signal), Some(control)) => control.feedback.off = *signal,
                    (Self::PadOn(signal), Some(control)) => control.feedback.on = *signal,
                    (Self::Press(press), _) => button.action = press.of(button.action),
                    _ => {}
                }
            }
            Self::FadeIn(_) | Self::FadeOut(_) => {}
        }
    }
}

impl Press {
    /// The same action for the same function, with this press.
    fn of(self, action: ButtonAction) -> ButtonAction {
        match (self, action) {
            (Self::Flash, ButtonAction::Toggle { function, level }) => {
                ButtonAction::Flash { function, level, force: false, on_top: false }
            }
            (Self::Toggle, ButtonAction::Flash { function, level, .. }) => {
                ButtonAction::Toggle { function, level }
            }
            (_, action) => action,
        }
    }
}
