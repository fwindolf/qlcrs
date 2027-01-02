//! What the selected widgets have in common beyond their look, beside the console in the modern look. One change is
//! for all of them.

use std::collections::BTreeSet;
use std::sync::{Arc, Weak};

use gpui_kit::component::button::Button;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::*;
use qlcrs_core::{
    Control, KeyLight, Likeness, Paint, Setting, Show, WidgetId, WidgetKind, duration,
};
use qlcrs_language::{count, text, tr, translate};

use super::Console;
use super::tools::Do;
use crate::functions::form::label;
use crate::session::Status;
use crate::shared::feedback::{all_lights, light_square};
use crate::shared::keys::is_escape;
use crate::shared::trigger::profile_of;
use crate::shared::typed_field::TypedField;
use crate::theme::colours;

const FADES: [(&str, &str); 2] = [("fade-in", text!("Fade in")), ("fade-out", text!("Fade out"))];
const LIGHTS: [(&str, &str); 2] = [("pad-off", text!("Off")), ("pad-on", text!("On"))];
/// Of a field for a time.
const FIELD: Rems = rems(8.0);
/// Sixteen lights in a row, as the tables of the makers have them.
const LIGHTS_WIDTH: Rems = rems(28.0);

/// What the search for things that are alike depends on.
struct Searched {
    /// Only its place, so that nothing is kept longer than the session needs it.
    show: Weak<Show>,
    ids: Vec<WidgetId>,
    is_connected: bool,
}

pub(super) struct Many {
    /// What `found`, `swaps` and `others` were found for. That takes too long for every picture.
    searched: Option<Searched>,
    /// Also what is on pages that are not open.
    found: Vec<(Likeness, BTreeSet<WidgetId>)>,
    alike: Vec<(Likeness, BTreeSet<WidgetId>)>,
    swaps: Vec<(&'static str, &'static str, Do)>,
    /// How many widgets that are not selected start the same functions.
    others: usize,
    shared: Vec<Vec<Setting>>,
    fades: [TypedField; 2],
    /// Which of [`LIGHTS`] the user chooses now.
    open: Option<usize>,
}

fn fade_in(setting: &Setting) -> Option<u32> {
    if let Setting::FadeIn(time) = setting { Some(*time) } else { None }
}

fn fade_out(setting: &Setting) -> Option<u32> {
    if let Setting::FadeOut(time) = setting { Some(*time) } else { None }
}

/// The values that are there now, or nothing if not all of them have such a setting.
fn now_of<T>(shared: &[Vec<Setting>], of: impl Fn(&Setting) -> Option<T>) -> Option<Vec<T>> {
    shared.iter().find_map(|values| values.iter().map(&of).collect())
}

/// What the controllers of all these buttons can show, if that is the same.
fn palette(show: &Show, ids: &[WidgetId]) -> Option<Palette> {
    let lights = |id| {
        let WidgetKind::Button(button) = &show.console.get(id)?.kind else { return None };
        let Control { universe, channel, .. } = button.trigger.control?;
        let own = show.key_lights(universe, channel);
        let mut lights = all_lights(profile_of(show, universe), own);
        // A layout only has what shines.
        if own.is_some_and(|own| !own.is_empty() && own.iter().all(|light| light.value != 0)) {
            let (name, colour) = (tr!("Off").into(), Paint(0));
            lights.push(KeyLight { value: 0, name, colour });
        }
        Some(Palette { lights, is_own: own.is_some() })
    };
    let mut all = ids.iter().map(lights);
    let first = all.next()??;
    let is_same = all.all(|other| other.as_ref() == Some(&first));
    (is_same && !first.lights.is_empty()).then_some(first)
}

#[derive(PartialEq)]
struct Palette {
    lights: Vec<KeyLight>,
    /// They are all that the control can show, whatever it gets.
    is_own: bool,
}

impl Palette {
    fn shown(&self, value: u8) -> Option<&KeyLight> {
        match self.is_own {
            true => KeyLight::shown(&self.lights, value),
            false => self.lights.iter().find(|light| light.value == value),
        }
    }
}

impl Many {
    pub fn new(window: &mut Window, cx: &mut Context<Console>) -> (Self, Vec<Subscription>) {
        let fades = [(); 2].map(|()| cx.new(|cx| InputState::new(window, cx)));
        let taken = fades.each_ref().map(|field| {
            cx.subscribe_in(field, window, |this, _, event, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    this.keep_typed(cx);
                }
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.leave_fields(window, cx);
                }
            })
        });
        let fades = fades.map(TypedField::new);
        // The field does not pass it on, and it would deselect the widgets.
        let this = cx.weak_entity();
        let escape = cx.intercept_keystrokes(move |event, window, cx| {
            let is_ours = is_escape(&event.keystroke)
                && this.update(cx, |this, cx| this.forget_typed(window, cx)).unwrap_or(false);
            if is_ours {
                cx.stop_propagation();
            }
        });
        let this = Self {
            searched: None,
            found: Vec::new(),
            alike: Vec::new(),
            swaps: Vec::new(),
            others: 0,
            shared: Vec::new(),
            fades,
            open: None,
        };
        let taken = taken.into_iter().chain([escape]).collect();
        (this, taken)
    }
}

impl Console {
    /// Called whenever something changed.
    pub(super) fn follow_many(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.has_inspector || !self.is_designing() {
            return;
        }
        let ids: BTreeSet<_> = self.editing.selected.iter().copied().collect();
        let session = self.session.read(cx);
        let searched = Searched {
            show: Arc::downgrade(&session.now().show),
            ids: self.editing.selected.clone(),
            is_connected: session.status == Status::Connected,
        };
        let is_known = self.many.searched.as_ref().is_some_and(|known| {
            Weak::ptr_eq(&known.show, &searched.show)
                && (&known.ids, known.is_connected) == (&searched.ids, searched.is_connected)
        });
        self.many.shared = Setting::shared(&session.ahead(), &ids);
        if !is_known {
            let show = session.now().show.clone();
            let functions: BTreeSet<_> =
                ids.iter().filter_map(|id| show.console.get(id)?.function()).collect();
            let others = show.console.iter().filter(|(id, widget)| {
                !ids.contains(id) && widget.function().is_some_and(|it| functions.contains(&it))
            });
            self.many.others = others.count();
            self.many.found = self.like_last(cx);
            let swaps = [
                ("swap-places", text!("Swap places…"), Do::SwapPlaces),
                ("swap-fixtures", text!("Swap fixtures…"), Do::SwapLamps),
            ];
            self.many.swaps =
                swaps.into_iter().filter(|(_, _, what)| self.can(*what, cx)).collect();
            self.many.searched = Some(searched);
        }
        // Another page can be open by now. What is selected already would change nothing.
        let mut alike = self.only_seen(self.many.found.clone(), cx);
        alike.retain(|(_, all)| *all != ids);
        self.many.alike = alike;
        let times = [now_of(&self.many.shared, fade_in), now_of(&self.many.shared, fade_out)];
        for (field, times) in self.many.fades.iter_mut().zip(times) {
            let (text, hint) = match times.as_deref() {
                Some([time]) => (duration::write(*time), ""),
                _ => (String::new(), tr!("Mixed")),
            };
            field.show(text, window, cx);
            field.input.update(cx, |input, cx| input.set_placeholder(hint, window, cx));
        }
    }

    /// The times that were typed for these widgets.
    pub(super) fn take_fades(&mut self, ids: &[WidgetId], cx: &mut Context<Self>) {
        let typed = self.many.fades.each_mut().map(|field| field.take(cx));
        if typed.iter().all(Option::is_none) {
            return;
        }
        // A text that is no time goes away again.
        cx.notify();
        if !self.is_designing() || ids.is_empty() {
            return;
        }
        let [fade_in, fade_out] = typed.map(|text| duration::read(&text?));
        let fades = [fade_in.map(Setting::FadeIn), fade_out.map(Setting::FadeOut)];
        for ((_, name), setting) in FADES.into_iter().zip(fades) {
            let Some(setting) = setting else { continue };
            let show = self.session.read(cx).ahead();
            let all = ids.iter().copied().collect();
            let commands = Setting::set(&show, &all, &[setting]);
            let names = super::editing::names(&show, ids);
            self.edit(format!("{}: {names}", translate(name)), commands, cx);
        }
    }

    /// Gives the keys back to the console if a field beside it has them. What was typed there stays.
    pub(super) fn leave_fields(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let mut fields = [&self.caption].into_iter().chain(&self.many.fades);
        let is_inside =
            fields.any(|field| field.input.read(cx).focus_handle(cx).is_focused(window));
        if is_inside {
            self.focus.focus(window, cx);
        }
        is_inside
    }

    /// Puts back what stands in the fields beside the console. Gives `false` if the user is not in one of them.
    fn forget_typed(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.leave_fields(window, cx) {
            return false;
        }
        self.drop_typed(window, cx);
        cx.notify();
        true
    }

    /// What was typed for widgets of another show is for nobody.
    pub(super) fn drop_typed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for field in [&mut self.caption].into_iter().chain(&mut self.many.fades) {
            field.forget(window, cx);
        }
    }

    /// Selects everything that is alike in something.
    pub(super) fn alike_row(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let entry = |(likeness, ids): &(Likeness, BTreeSet<WidgetId>)| {
            let (likeness, count) = (*likeness, ids.len());
            let (id, name) = match likeness {
                Likeness::Lamps => ("same-fixtures", tr!("Same fixtures ({count})", count)),
                Likeness::LampType => ("same-type", tr!("Same type of fixture ({count})", count)),
                Likeness::Colour => ("same-colour", tr!("Same colour ({count})", count)),
            };
            Button::new(id).outline().small().label(name).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.act(Do::SelectLike(likeness), window, cx);
                },
            ))
        };
        let all: Vec<_> = self.many.alike.iter().map(entry).collect();
        (!all.is_empty()).then(|| {
            let all = h_flex().flex_wrap().gap_1().children(all);
            v_flex().gap_2().child(label(tr!("Select"), cx)).child(all)
        })
    }

    /// Puts one half in the place of the other.
    pub(super) fn swap_row(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let button = |&(id, name, what): &(&'static str, &'static str, Do)| {
            let button = Button::new(id).outline().label(translate(name));
            button.on_click(cx.listener(move |this, _, window, cx| {
                this.act(what, window, cx);
            }))
        };
        let all: Vec<_> = self.many.swaps.iter().map(button).collect();
        (!all.is_empty()).then(|| h_flex().flex_wrap().gap_1().children(all))
    }

    /// The times of the functions behind the selected buttons.
    pub(super) fn fade_rows(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        now_of(&self.many.shared, fade_in)?;
        let rows = FADES.into_iter().zip(&self.many.fades).map(|((id, name), field)| {
            let name = translate(name);
            let input = Input::new(&field.input).aria_label(name);
            h_flex()
                .justify_between()
                .child(label(name, cx))
                .child(div().id(id).test_support().w(FIELD).flex_shrink_0().child(input))
        });
        let others = self.many.others;
        let others = (others > 0).then(|| {
            let text = count!(
                others,
                "Another widget starts the same function",
                "{count} other widgets start the same functions"
            );
            div()
                .id("others")
                .test_support()
                .text_xs()
                .text_color(colours(cx).ink_muted)
                .child(text)
        });
        Some(v_flex().gap_2().children(rows.collect::<Vec<_>>()).children(others))
    }

    /// What the pads of the selected buttons show.
    pub(super) fn light_rows(
        &self,
        show: &Show,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let palette = palette(show, &self.editing.selected)?;
        let shared = &self.many.shared;
        let off = |setting: &Setting| match setting {
            Setting::PadOff(signal) => Some(signal.value),
            _ => None,
        };
        let on = |setting: &Setting| match setting {
            Setting::PadOn(signal) => Some(signal.value),
            _ => None,
        };
        let now = [now_of(shared, off)?, now_of(shared, on)?];
        let rows = LIGHTS.into_iter().zip(now).enumerate().map(|(state, ((id, name), mut now))| {
            // Two can differ only in how bright they are.
            now.dedup();
            let value = if let [value] = now[..] { Some(value) } else { None };
            let (shown, colour): (SharedString, _) = match value {
                None => (tr!("Mixed").into(), None),
                Some(value) => match palette.shown(value) {
                    Some(light) => (light.name.clone().into(), Some(light.colour.0)),
                    None => (value.to_string().into(), None),
                },
            };
            let square = div().size_4().rounded_sm().border_1().border_color(colours(cx).edge);
            let trigger = Button::new(id)
                .outline()
                .accessibility_label(format!("{}: {shown}", translate(name)))
                .children(colour.map(|colour| square.bg(rgb(colour))))
                .child(div().max_w(FIELD).truncate().child(shown));
            let (console, set) = (cx.entity(), cx.weak_entity());
            let choices = Popover::new(("lights-of", state))
                .anchor(Anchor::TopRight)
                .p_2()
                .trigger(trigger)
                .open(self.many.open == Some(state))
                .on_open_change(move |&open, _, cx| {
                    _ = set.update(cx, |this, cx| {
                        this.many.open = open.then_some(state);
                        cx.notify();
                    });
                })
                .content(move |_, _, cx| {
                    console.update(cx, |this, cx| this.lights(state, value, cx))
                });
            h_flex().gap_2().child(label(translate(name), cx)).child(div().flex_1()).child(choices)
        });
        let rows: Vec<_> = rows.collect();
        Some(v_flex().gap_2().child(label(tr!("Pad lights"), cx)).children(rows))
    }

    fn lights(&self, state: usize, now: Option<u8>, cx: &mut Context<Self>) -> Div {
        let show = self.session.read(cx).ahead();
        let known = palette(&show, &self.editing.selected).map(|palette| palette.lights);
        let lights = known.into_iter().flatten().map(|KeyLight { value, name, colour }| {
            light_square(value, &name, colour.0, now == Some(value), cx).test_support().on_click(
                cx.listener(move |this, _, _, cx| {
                    this.many.open = None;
                    this.set_light(state, value, cx);
                }),
            )
        });
        h_flex().w(LIGHTS_WIDTH).flex_wrap().gap_1().children(lights.collect::<Vec<_>>())
    }

    /// Each pad keeps how it shines, such as half bright or blinking.
    fn set_light(&mut self, state: usize, value: u8, cx: &mut Context<Self>) {
        let ids = self.editing.selected.clone();
        let set = |widget: &mut qlcrs_core::Widget| {
            if let WidgetKind::Button(button) = &mut widget.kind
                && let Some(control) = &mut button.trigger.control
            {
                let feedback = &mut control.feedback;
                let signal = if state == 0 { &mut feedback.off } else { &mut feedback.on };
                signal.value = value;
            }
        };
        self.change_all(tr!("Pad lights"), &ids, set, cx);
    }
}

#[cfg(test)]
mod tests {
    use qlcrs_core::{
        Area, Button, ButtonAction, Control, ControlGrid, ControlShape, ControllerCase,
        ControllerLayout, Feedback, InputProfile, KeyLight, Paint, Show, Style, Trigger, Universe,
        Widget, WidgetId, WidgetKind,
    };

    use super::palette;

    fn pad(channel: u32) -> Widget {
        let control = Control { universe: 0, channel, feedback: Feedback::default() };
        Widget {
            parent: None,
            page: 0,
            layer: 0,
            caption: String::new(),
            area: Area { x: 0, y: 0, width: 50, height: 50 },
            style: Style::default(),
            kind: WidgetKind::Button(Button {
                action: ButtonAction::Toggle { function: None, level: None },
                trigger: Trigger { key: None, control: Some(control) },
                icon: None,
            }),
        }
    }

    #[test]
    fn only_lights_that_all_pads_have_are_offered() {
        let profile = InputProfile {
            model: "Pads".into(),
            colours: [(5, ("Red".into(), 0xff_0000)), (21, ("Green".into(), 0x00_ff00))].into(),
            ..InputProfile::default()
        };
        // The last two can only be green.
        let green = KeyLight { value: 1, name: "Green".into(), colour: Paint(0x00_ff00) };
        let layout = ControllerLayout {
            profile: profile.name(),
            size: [50.0; 2],
            case: ControllerCase::default(),
            text: Vec::new(),
            parts: Vec::new(),
            controls: vec![ControlGrid {
                first: 2,
                grid: [2, 1],
                next: [1, 0],
                at: [10.0; 2],
                every: [10.0; 2],
                shape: ControlShape::Round,
                size: [5.0; 2],
                colour: None,
                line: None,
                rim: None,
                on: Vec::new(),
                below: Vec::new(),
                lights: Some(vec![green]),
            }],
        };
        let mut show = Show::default();
        let universe = Universe { profile: Some(profile.name()), ..Universe::default() };
        show.universes.insert(0, universe);
        show.layouts.insert(profile.name(), layout.into());
        show.profiles.insert(profile.name(), profile.into());
        show.console.extend((0..4).map(|channel| (WidgetId(channel), pad(channel))));

        let offered = |ids: [u32; 2]| {
            let palette = palette(&show, &ids.map(WidgetId))?;
            Some(palette.lights.iter().map(|light| light.value).collect::<Vec<_>>())
        };
        assert_eq!(offered([0, 1]), Some(vec![5, 21]));
        assert_eq!(offered([2, 3]), Some(vec![1, 0]));
        assert_eq!(offered([1, 2]), None);
    }
}
