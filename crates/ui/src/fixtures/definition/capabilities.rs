//! The list of what a channel does at which value, and the fields for the one that is selected.

use std::ops::Range;
use std::path::Path;

use gpui_kit::component::button::Button;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::select::Select;
use gpui_kit::component::{Disableable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::*;
use qlcrs_core::{Capability, ChannelDef, Needs, Shows, capability_presets};

use super::draft::{Draft, edit, type_in};
use super::fields::{Picks, input, line, listed, put, row, small, start, text};
use super::wizard::ask_for_row;
use crate::session::Session;
use crate::shared::choice::{Choice, ManyChoices, many_choices, show};
use crate::shared::colour_dialog::pick_colour;
use crate::shared::dialog::tell;
use crate::shared::file::{for_project, pick_file};
use crate::shared::parts::number;
use crate::theme::{colours, sizes};

/// How wide the values of a range are.
const VALUE: Rems = rems(4.5);

pub struct CapabilityList {
    session: Entity<Session>,
    draft: Entity<Draft>,
    channel: Option<usize>,
    selected: Option<usize>,
    scroll: UniformListScrollHandle,
    min: Entity<InputState>,
    max: Entity<InputState>,
    name: Entity<InputState>,
    /// The ID of the preset, or nothing for one of the user's own.
    preset: Entity<ManyChoices<&'static str>>,
    first: Entity<InputState>,
    second: Entity<InputState>,
    _heard: Vec<Subscription>,
}

/// One of two values of a capability.
#[derive(Clone, Copy)]
enum Which {
    First,
    Second,
}

fn presets() -> Vec<Choice<&'static str>> {
    let custom = Choice { value: "", title: "Custom".into() };
    let known = capability_presets().map(|it| Choice { value: it.id, title: it.id.into() });
    std::iter::once(custom).chain(known).collect()
}

/// A value as it is typed. Files have no others.
fn read_value(typed: &str) -> Option<f32> {
    typed.trim().replace(',', ".").parse().ok().filter(|value: &f32| value.is_finite())
}

fn has_clash(channel: &ChannelDef, at: usize) -> bool {
    let Some(it) = channel.capabilities.get(at) else { return false };
    let others = channel.capabilities.iter().enumerate().filter(|(other, _)| *other != at);
    it.min > it.max
        || others.into_iter().any(|(_, other)| other.min <= it.max && it.min <= other.max)
}

fn swatch(colour: u32, cx: &App) -> Div {
    let square = div().size_4().flex_shrink_0().rounded(sizes().radius_sm);
    square.border_1().border_color(colours(cx).edge).bg(rgb(colour))
}

impl CapabilityList {
    pub fn new(
        session: Entity<Session>,
        draft: Entity<Draft>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut heard = Vec::new();
        let mut value = |id, set: fn(&mut Capability, u8), cx: &mut Context<Self>| {
            let (field, typed) = text("", window, cx, move |this: &mut Self, typed, cx| {
                if let Ok(value) = typed.trim().parse::<u32>() {
                    this.type_in(id, |it| set(it, value.min(255) as u8), cx);
                }
            });
            let left = cx.subscribe_in(&field, window, |this, _, event, window, cx| {
                // What was taken, if that is not what was typed.
                if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    this.show(window, cx);
                }
            });
            heard.extend([typed, left]);
            field
        };
        let min = value("min", |it, value| it.min = value, cx);
        let max = value("max", |it, value| it.max = value, cx);
        let (name, on_name) = text("", window, cx, |this: &mut Self, name, cx| {
            this.type_in("range-name", |it| it.name = name, cx);
        });
        let (preset, on_preset) =
            many_choices(presets(), window, cx, |this: &mut Self, id: &'static str, window, cx| {
                this.change(|it| it.set_preset(id), cx);
                this.show(window, cx);
            });
        let mut part = |which, cx: &mut Context<Self>| {
            let (field, typed) = text("", window, cx, move |this: &mut Self, typed, cx| {
                if let Some(value) = read_value(&typed) {
                    this.set_value(which, value, cx);
                }
            });
            heard.push(typed);
            field
        };
        let (first, second) = (part(Which::First, cx), part(Which::Second, cx));
        heard.extend([on_name, on_preset, cx.observe(&draft, |_, _, cx| cx.notify())]);
        Self {
            session,
            draft,
            channel: None,
            selected: None,
            scroll: UniformListScrollHandle::new(),
            min,
            max,
            name,
            preset,
            first,
            second,
            _heard: heard,
        }
    }

    /// Another channel is selected, or this one has changed as a whole.
    pub fn follow(&mut self, channel: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let is_same = self.channel == channel;
        self.channel = channel;
        let many = self.channel(cx).map_or(0, |channel| channel.capabilities.len());
        self.selected = match self.selected {
            Some(at) if is_same && at < many => Some(at),
            _ => (many > 0).then_some(0),
        };
        if !is_same {
            self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        }
        self.show(window, cx);
    }

    fn channel<'a>(&self, cx: &'a App) -> Option<&'a ChannelDef> {
        self.draft.read(cx).def().channels.get(self.channel?)
    }

    fn capability<'a>(&self, cx: &'a App) -> Option<&'a Capability> {
        self.channel(cx)?.capabilities.get(self.selected?)
    }

    /// Changes the channel, and gives what comes out of that.
    fn change_channel<T>(
        &self,
        change: impl FnOnce(&mut ChannelDef) -> T,
        cx: &mut App,
    ) -> Option<T> {
        let (at, mut result) = (self.channel?, None);
        edit(&self.draft, cx, |def| def.change_channel(at, |it| result = Some(change(it))));
        result
    }

    fn change(&self, change: impl FnOnce(&mut Capability), cx: &mut App) {
        let Some(at) = self.selected else { return };
        self.change_channel(|channel| channel.capabilities.get_mut(at).map(change), cx);
    }

    fn type_in(&self, field: &'static str, change: impl FnOnce(&mut Capability), cx: &mut App) {
        let (Some(channel), Some(at)) = (self.channel, self.selected) else { return };
        type_in(&self.draft, (field, Some(channel), Some(at)), cx, |def| {
            def.change_channel(channel, |it| it.capabilities.get_mut(at).map_or((), change));
        });
    }

    fn set_value(&self, which: Which, value: f32, cx: &mut App) {
        let field = match which {
            Which::First => "first-value",
            Which::Second => "second-value",
        };
        self.type_in(
            field,
            |it| match (&mut it.shows, which) {
                (Some(Shows::Value(first, _)), Which::First) => *first = value,
                (Some(Shows::Value(_, second @ Some(_))), Which::Second) => *second = Some(value),
                _ => {}
            },
            cx,
        );
    }

    /// Fills the fields for the selected capability.
    fn show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let it = self.capability(cx).cloned().unwrap_or_default();
        put(&self.min, &it.min.to_string(), window, cx);
        put(&self.max, &it.max.to_string(), window, cx);
        put(&self.name, &it.name, window, cx);
        let preset = capability_presets().find(|preset| preset.id == it.preset);
        show(&self.preset, &preset.map_or("", |preset| preset.id), window, cx);
        if let Some(Shows::Value(first, second)) = it.shows {
            put(&self.first, &first.to_string(), window, cx);
            put(&self.second, &second.unwrap_or(first).to_string(), window, cx);
        }
        cx.notify();
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.change_channel(ChannelDef::add_capability, cx).flatten();
        if let Some(at) = at {
            self.pick(at, window, cx);
            start(&self.max, window, cx);
        }
    }

    fn remove(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(at) = self.selected else { return };
        self.change_channel(
            |channel| (at < channel.capabilities.len()).then(|| channel.capabilities.remove(at)),
            cx,
        );
        let last = self.channel(cx).and_then(|it| it.capabilities.len().checked_sub(1));
        self.selected = last.map(|last| at.min(last));
        self.show(window, cx);
    }

    fn add_row(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let start = self.channel(cx).and_then(|it| it.capabilities.iter().map(|it| it.max).max());
        let start = start.map_or(0, |last| last.saturating_add(1));
        ask_for_row(start, window, cx, move |new, window, cx| {
            // The window behind may be closed by now.
            _ = this.update(cx, |this, cx| {
                let many = new.len();
                let left = this.change_channel(|channel| channel.take_capabilities(new), cx);
                this.show(window, cx);
                if let Some(left) = left.filter(|left| *left > 0) {
                    let text = format!("{left} of {many} overlap with others and were left out.");
                    window.defer(cx, |window, cx| {
                        tell("Some capabilities are missing", vec![text], window, cx);
                    });
                }
            });
        });
    }

    fn pick_part(&mut self, which: Which, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Shows::Colour(first, second)) =
            self.capability(cx).and_then(|it| it.shows.clone())
        else {
            return self.ask_for_colour(which, 0xff_ff_ff, window, cx);
        };
        let now = match which {
            Which::First => first,
            Which::Second => second.unwrap_or(first),
        };
        self.ask_for_colour(which, now, window, cx);
    }

    fn ask_for_colour(
        &mut self,
        which: Which,
        now: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let this = cx.weak_entity();
        pick_colour("Colour", now, window, cx, move |colour, cx| {
            _ = this.update(cx, |this, cx| {
                let change = |it: &mut Capability| {
                    it.shows = Some(match (&it.shows, which) {
                        (Some(Shows::Colour(_, second)), Which::First) => {
                            Shows::Colour(colour, *second)
                        }
                        (Some(Shows::Colour(first, _)), Which::Second) => {
                            Shows::Colour(*first, Some(colour))
                        }
                        _ => Shows::Colour(colour, None),
                    });
                };
                this.change(change, cx);
            });
        });
    }

    fn pick_picture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        pick_file("Open gobo file", window, cx, |this, path, _, cx| {
            // QLC+ looks for its own pictures on every computer, so their folder stays out of the file.
            let resources = this.session.read(cx).launch.resources.clone();
            let folders = ["Gobos", "gobos"].map(|name| resources.as_ref().map(|it| it.join(name)));
            let own = folders.iter().flatten().find(|folder| path.starts_with(folder));
            let path = for_project(&path, own.map(|folder| folder.as_path()));
            this.change(|it| it.shows = Some(Shows::Picture(path)), cx);
        });
    }

    fn rows(
        &mut self,
        range: Range<usize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let Some(channel) = self.channel(cx).cloned() else { return Vec::new() };
        // The preset alone says what it does.
        let can_change = channel.preset.is_empty();
        let all = channel.all_capabilities();
        let shown = all.get(range.clone()).unwrap_or_default();
        let rows = range.zip(shown).map(|(at, it)| {
            let on = can_change && self.selected == Some(at);
            self.row(at, it, on, can_change, has_clash(&channel, at), cx)
        });
        rows.collect()
    }

    fn row(
        &self,
        at: usize,
        it: &Capability,
        on: bool,
        can_change: bool,
        clashes: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ink = if clashes { colours(cx).danger_ink } else { colours(cx).ink };
        let value = || div().w(VALUE).flex_shrink_0();
        let name = SharedString::from(format!("{} to {}: {}", it.min, it.max, it.name));
        let line = row(("capability", at), name, on, cx).h(sizes().row).text_color(ink);
        let line = match on {
            true => {
                let field = |id: &'static str, label: &'static str, field: &Entity<InputState>| {
                    div().id(id).test_support().child(Input::new(field).aria_label(label))
                };
                line.child(value().child(field("capability-min", "Min", &self.min)))
                    .child(value().child(field("capability-max", "Max", &self.max)))
                    .child(field("capability-name", "Description", &self.name).flex_1().min_w_0())
            }
            false => line
                .child(value().px_3().child(number(it.min.to_string())))
                .child(value().px_3().child(number(it.max.to_string())))
                .child(div().flex_1().min_w_0().px_3().truncate().child(it.name.clone())),
        };
        let marks = match it.shows {
            Some(Shows::Colour(first, second)) => vec![Some(first), second],
            _ => Vec::new(),
        };
        let picture = match &it.shows {
            Some(Shows::Picture(path)) => Some(self.picture(path, cx)),
            _ => None,
        };
        let line = line
            .children(picture)
            .children(marks.into_iter().flatten().map(|colour| swatch(colour, cx)));
        if on || !can_change {
            return line.into_any_element();
        }
        let pick = cx.listener(move |this, _, window, cx| {
            this.pick(at, window, cx);
            start(&this.name, window, cx);
        });
        line.on_click(pick).into_any_element()
    }

    /// QLC+ leaves its own folder out of the path. Its name is not the same on every system.
    fn picture(&self, path: &str, cx: &App) -> Div {
        let resources = self.session.read(cx).launch.resources.clone().unwrap_or_default();
        let other = resources.join("gobos").join(path);
        let size = sizes().row_sm - rems(0.25);
        let picture = img(resources.join("Gobos").join(path)).size_full();
        let picture =
            picture.with_fallback(move || img(other.clone()).size_full().into_any_element());
        div().size(size).flex_shrink_0().child(picture)
    }

    /// What the preset of the selected capability needs besides the values.
    fn details(&self, it: &Capability, cx: &mut Context<Self>) -> Div {
        let preset = Select::new(&self.preset)
            .id("capability-preset")
            .accessibility_label("Capability preset")
            .search_placeholder("Search presets");
        let needs = it.needs();
        let (first, second) = match it.shows {
            Some(Shows::Colour(first, second)) => (Some(first), second),
            _ => (None, None),
        };
        let colour = |id: &'static str,
                      name: &'static str,
                      now: Option<u32>,
                      which,
                      cx: &mut Context<Self>| {
            let button = Button::new(id).label(name).outline();
            let button = button.children(now.map(|now| swatch(now, cx)));
            // The second one is beside the first one.
            let button = button.disabled(matches!(which, Which::Second) && first.is_none());
            button.on_click(cx.listener(move |this, _, window, cx| {
                this.pick_part(which, window, cx);
            }))
        };
        let value = |id, label, field| input(id, label, field).w(rems(6.0));
        let parts = h_flex().gap_2();
        let parts = match needs {
            Needs::Nothing => parts,
            Needs::Colour => parts.child(colour("first-colour", "Colour", first, Which::First, cx)),
            Needs::Colours => parts
                .child(colour("first-colour", "Colour 1", first, Which::First, cx))
                .child(colour("second-colour", "Colour 2", second, Which::Second, cx)),
            Needs::Value(unit) => {
                parts.child(value("first-value", "Value", &self.first)).child(unit)
            }
            Needs::Values(unit) => parts
                .child(value("first-value", "From", &self.first))
                .child("to")
                .child(value("second-value", "To", &self.second))
                .child(unit),
            Needs::Picture => {
                let path = match &it.shows {
                    Some(Shows::Picture(path)) => Path::new(path).file_name(),
                    _ => None,
                };
                let name = path.map(|name| name.to_string_lossy().into_owned());
                let open = Button::new("gobo-picture").outline().label("Picture…");
                let open = open.on_click(cx.listener(|this, _, window, cx| {
                    this.pick_picture(window, cx);
                }));
                parts.child(open).children(name)
            }
        };
        let preset = div().flex_1().min_w_0().child(preset);
        let parts = (!matches!(needs, Needs::Nothing)).then_some(parts);
        line("Capability preset", h_flex().gap_2().child(preset).children(parts), cx)
    }
}

impl Picks for CapabilityList {
    fn picked(&self) -> Option<usize> {
        self.selected
    }

    fn pick(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.selected = Some(at);
        self.scroll.scroll_to_item(at, ScrollStrategy::Nearest);
        self.show(window, cx);
    }
}

impl Render for CapabilityList {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(channel) = self.channel(cx).cloned() else { return v_flex() };
        let can_change = channel.preset.is_empty();
        let many = channel.all_capabilities().len();
        let is_full = channel.capabilities.iter().any(|it| it.max == u8::MAX);
        let clashes = (0..channel.capabilities.len()).any(|at| has_clash(&channel, at));
        let add = small("add-capability", "Add", can_change && !is_full)
            .on_click(cx.listener(|this, _, window, cx| this.add(window, cx)));
        let add = if can_change && is_full { add.tooltip("A capability ends at 255") } else { add };
        let head = h_flex()
            .gap_2()
            .child(div().flex_1().text_sm().font_semibold().child("Capabilities"))
            .child(add)
            .child(
                small("remove-capability", "Remove", can_change && self.selected.is_some())
                    .on_click(cx.listener(|this, _, window, cx| this.remove(window, cx))),
            )
            .child(
                small("capability-wizard", "Wizard…", can_change)
                    .on_click(cx.listener(|this, _, window, cx| this.add_row(window, cx))),
            );
        let rows = uniform_list("capability-rows", many, cx.processor(Self::rows));
        let title = || div().text_sm().text_color(colours(cx).ink_muted);
        let titles = h_flex()
            .px_2()
            .gap_2()
            .child(title().w(VALUE).px_3().child("Min"))
            .child(title().w(VALUE).px_3().child("Max"))
            .child(title().flex_1().px_3().child("Description"));
        let list = listed("capabilities", "Capabilities", many, cx)
            .flex_1()
            .min_h_0()
            .child(titles)
            .child(rows.track_scroll(&self.scroll).flex_1().min_h_0());
        let note = clashes.then(|| {
            let text = "Capabilities overlap. QLC+ leaves out the second one.";
            let note = div().id("capabilities-overlap").test_support().text_sm();
            note.text_color(colours(cx).danger_ink).child(text)
        });
        let selected = self.capability(cx).cloned().filter(|_| can_change);
        let details = selected.map(|it| self.details(&it, cx));
        // In a small window, the page scrolls instead.
        v_flex()
            .flex_1()
            .min_h(rems(16.0))
            .gap_2()
            .child(head)
            .child(list)
            .children(note)
            .children(details)
    }
}

#[cfg(test)]
mod tests {
    use qlcrs_core::{Capability, ChannelDef};

    use super::{has_clash, read_value};

    #[test]
    fn both_capabilities_for_a_value_are_marked() {
        let range = |min, max| Capability { min, max, ..Capability::default() };
        let capabilities = vec![range(0, 10), range(10, 20), range(21, 30), range(40, 31)];
        let channel = ChannelDef { capabilities, ..ChannelDef::default() };
        let marked: Vec<_> = (0..4).map(|at| has_clash(&channel, at)).collect();
        assert_eq!(marked, [true, true, false, true]);
    }

    #[test]
    fn a_value_can_have_a_comma() {
        assert_eq!(read_value("2,5"), Some(2.5));
        assert_eq!(read_value("inf"), None);
        assert_eq!(read_value(""), None);
    }
}
