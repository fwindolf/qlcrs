//! What is different between two versions of a thing, in few words or as colours.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use qlcrs_core::{
    Area, ButtonAction, ControllerLayout, Fixture, FixtureGroup, FixtureId, Function, FunctionId,
    FunctionKind, InputProfile, Part, Patch, Place, PlacedControl, RunOrder, Show, SliderDrives,
    StagePlan, Surface, Timing, Trigger, Universe, Values, Widget, WidgetId, WidgetKind, duration,
};
use qlcrs_language::{count, device_name, heard, tr};
use qlcrs_stage::{Fit, Vector, corner, is_height_unknown};

use super::item::{Coming, Item};
use crate::console::kind_name;
use crate::shared::function_tree::{kind_of, name_of};
use crate::shared::look::{Hint, Light, Look, hint_of_values};
use crate::shared::parts::{address_of, universe_name};
use crate::shared::trigger::names_of;

/// More values than this are only counted.
const MOST_VALUES: usize = 3;

/// The same for the steps of a chaser.
const MOST_NAMES: usize = 6;

/// One half of a comparison.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Side {
    pub hint: Hint,
    pub text: String,
    pub drawing: Option<Drawing>,
}

/// To look at a controller.
#[derive(Clone, Debug, PartialEq)]
pub struct Drawing {
    pub layout: Arc<ControllerLayout>,
    pub profile: Arc<InputProfile>,
    /// The channels of the controls that are not the same on the other side.
    pub changed: BTreeSet<u32>,
}

impl Side {
    fn text(text: impl Into<String>) -> Self {
        Self { text: text.into(), ..Self::default() }
    }

    pub fn has_colours(&self) -> bool {
        matches!(&self.hint, Hint::Colours(lights) if !lights.is_empty())
    }
}

/// What the names and colours are looked up in.
pub struct Lookup<'a> {
    pub show: &'a Show,
    pub looks: &'a BTreeMap<FixtureId, Look>,
    pub coming: Coming,
}

impl Lookup<'_> {
    fn function(&self, id: Option<FunctionId>, is_after: bool) -> String {
        let Some(id) = id else { return tr!("None").into() };
        let coming = self.coming.functions.get(&id).filter(|_| is_after).cloned();
        let known = || self.show.functions.get(&id).map(|function| name_of(id, function));
        coming.or_else(known).unwrap_or_else(|| id.0.to_string())
    }
}

pub fn looks_of(show: &Show) -> BTreeMap<FixtureId, Look> {
    show.fixtures.iter().map(|(&id, fixture)| (id, Look::new(show, fixture))).collect()
}

/// How the part is called, from the first of these versions that is there.
pub fn name_of_part(
    show: &Show,
    coming: &Coming,
    part: &Part,
    versions: [Option<&Item>; 2],
) -> String {
    let item = versions.into_iter().flatten().next();
    match (part, item) {
        (Part::Function(id), Some(Item::Function(function))) => name_of(*id, function),
        (_, Some(Item::Fixture(fixture))) => fixture.name.clone(),
        (_, Some(Item::Group(group))) => group.name.clone(),
        (Part::InSpare(_), Some(Item::Widget(widget))) => {
            tr!("{name} in the other console", name = caption_of(widget))
        }
        (_, Some(Item::Widget(widget))) => caption_of(widget),
        (Part::Universe(id), _) => universe_name(show, *id),
        (Part::Places(id), _) if let Some(name) = coming.fixture(show, *id) => {
            tr!("Place of {name}", name)
        }
        (Part::Layout(name), _) => tr!("Drawing of {name}", name),
        (Part::Surface(name), _) => tr!("Surface {name}", name),
        (part, _) => capital(&heard(&part.to_string())),
    }
}

pub fn capital(text: &str) -> String {
    let mut letters = text.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    first.chain(letters).collect()
}

/// A property with its two values. Without values it is only said that it is another one.
struct Difference {
    what: String,
    values: Option<[String; 2]>,
}

/// Collects what is different.
#[derive(Default)]
struct Differences(Vec<Difference>);

impl Differences {
    /// Returns whether it is told.
    fn add(&mut self, what: &str, before: impl ToString, after: impl ToString) -> bool {
        let values = [before.to_string(), after.to_string()];
        let is_different = values[0] != values[1];
        if is_different {
            self.0.push(Difference { what: what.into(), values: Some(values) });
        }
        is_different
    }

    /// What cannot be written in a few words.
    fn changed(&mut self, what: &str, is_different: bool) {
        if is_different {
            self.0.push(Difference { what: what.into(), values: None });
        }
    }

    /// Of something that has a number of entries.
    fn entries<T: PartialEq>(&mut self, what: &str, before: &[T], after: &[T]) {
        match before.len() == after.len() {
            true => self.changed(what, before != after),
            false => {
                let (few, many) =
                    if before.len() < after.len() { (before, after) } else { (after, before) };
                // Some came or went, but the others may be different, too.
                let mut many = many.iter();
                let count = after.len().to_string();
                let after = match few.iter().all(|entry| many.any(|other| other == entry)) {
                    true => count,
                    false => tr!("{count}, not the same", count),
                };
                self.add(what, before.len(), after);
            }
        }
    }

    /// The same for entries that are functions, by name while there are few.
    fn functions<T: PartialEq>(
        &mut self,
        lookup: &Lookup,
        what: &str,
        [before, after]: [&[T]; 2],
        function: impl Fn(&T) -> FunctionId,
    ) {
        let few = before.len().max(after.len()) <= MOST_NAMES;
        let names = |entries: &[T], is_after| {
            let names = entries.iter().map(|it| lookup.function(Some(function(it)), is_after));
            match entries.is_empty() {
                true => tr!("None").to_owned(),
                false => names.collect::<Vec<_>>().join(", "),
            }
        };
        if !few || !self.add(what, names(before, false), names(after, true)) {
            self.entries(what, before, after);
            return;
        }
        // The names do not tell that a step takes longer.
        let mut gone: Vec<&T> = before.iter().collect();
        let mut come: Vec<&T> = after.iter().collect();
        come.retain(|entry| match gone.iter().position(|it| it == entry) {
            Some(index) => {
                gone.remove(index);
                false
            }
            None => true,
        });
        let is_other =
            come.iter().any(|it| gone.iter().any(|other| function(it) == function(other)));
        self.changed(tr!("Settings of the steps"), is_other);
    }

    /// Nobody may accept what they are not told.
    fn rest(&mut self, is_different: bool) {
        if is_different {
            self.0.push(Difference { what: tr!("Other settings").into(), values: None });
        }
    }

    fn sides(self) -> [Side; 2] {
        let side = |index: usize| {
            let parts = self.0.iter().filter_map(|Difference { what, values }| match values {
                Some(values) => Some(tr!("{what}: {value}", what, value = values[index])),
                None if index == 1 => Some(tr!("{what}: changed", what)),
                None => None,
            });
            Side::text(parts.collect::<Vec<_>>().join(", "))
        };
        [side(0), side(1)]
    }
}

/// Both sides, as short as it can be. `before` is nothing if nobody knows that version.
pub fn compare(lookup: &Lookup, before: Option<Option<&Item>>, after: Option<&Item>) -> [Side; 2] {
    let mut sides = match (before, after) {
        (Some(Some(before)), Some(after)) => differences(lookup, before, after),
        (Some(None), Some(after)) => [Side::text(tr!("Not there")), summary(lookup, after)],
        (Some(Some(before)), None) => [summary(lookup, before), Side::text(tr!("Deleted"))],
        (None, Some(after)) => [Side::text(tr!("Not known")), summary(lookup, after)],
        (_, None) => [Side::text(tr!("Not known")), Side::text(tr!("Deleted"))],
    };
    if let Some(Item::Places(_)) = after.or(before.flatten()) {
        // A lamp that has no place is still in the show.
        let missing = || Side::text(tr!("Not on the stage"));
        if after.is_none() {
            sides[1] = missing();
        } else if before == Some(None) {
            sides[0] = missing();
        }
    }
    let changed = match (before.flatten(), after) {
        (Some(Item::Layout(before)), Some(Item::Layout(after))) => changed_controls(before, after),
        _ => BTreeSet::new(),
    };
    for (side, item) in sides.iter_mut().zip([before.flatten(), after]) {
        if let Some(Item::Layout(layout)) = item {
            let known = [&lookup.coming.profiles, &lookup.show.profiles];
            let profile = known.into_iter().find_map(|all| all.get(&layout.profile));
            side.drawing = profile.map(|profile| Drawing {
                layout: layout.clone(),
                profile: profile.clone(),
                changed: changed.clone(),
            });
        }
    }
    sides
}

fn differences(lookup: &Lookup, before: &Item, after: &Item) -> [Side; 2] {
    let mut all = Differences::default();
    match (before, after) {
        (Item::Function(before), Item::Function(after)) => {
            if let Some(sides) = colours(lookup, before, after) {
                return sides;
            }
            of_functions(lookup, before, after, &mut all);
        }
        (Item::Fixture(before), Item::Fixture(after)) => of_fixtures(before, after, &mut all),
        (Item::Widget(before), Item::Widget(after)) => {
            if let Some(sides) = backgrounds(before, after) {
                return sides;
            }
            of_widgets(lookup, before, after, &mut all);
        }
        (Item::Group(before), Item::Group(after)) => of_groups(before, after, &mut all),
        (Item::Universe(before), Item::Universe(after)) => of_universes(before, after, &mut all),
        (Item::Places(before), Item::Places(after)) => {
            of_places(&lookup.show.stage, before, after, &mut all);
        }
        (Item::Layout(before), Item::Layout(after)) => of_layouts(before, after, &mut all),
        (Item::Surface(before), Item::Surface(after)) => {
            of_surfaces(lookup.show, before, after, &mut all);
        }
        _ => all.rest(true),
    }
    all.sides()
}

/// If nothing but the colour of a scene is different.
fn colours(lookup: &Lookup, before: &Function, after: &Function) -> Option<[Side; 2]> {
    let (FunctionKind::Scene(old), FunctionKind::Scene(new)) = (&before.kind, &after.kind) else {
        return None;
    };
    let mut same = before.clone();
    if let FunctionKind::Scene(scene) = &mut same.kind {
        scene.values = new.values.clone();
    }
    let is_all = same == *after;
    let sides = [&old.values, &new.values]
        .map(|values| Side { hint: hint_of_values(lookup.looks, values), ..Side::default() });
    // Two colours that look the same would hide the change.
    (is_all && sides.iter().all(Side::has_colours) && sides[0] != sides[1]).then_some(sides)
}

/// `told` becomes what the differences tell of `before`, so that the rest can be compared.
fn of_functions(lookup: &Lookup, before: &Function, after: &Function, all: &mut Differences) {
    let mut told = before.clone();
    if all.add(tr!("Name"), &before.name, &after.name) {
        told.name.clone_from(&after.name);
    }
    if all.add(tr!("Folder"), &before.folder, &after.folder) {
        told.folder.clone_from(&after.folder);
    }
    let (old, new) = (before.speed, after.speed);
    let times = [
        (tr!("Fade in"), old.fade_in, new.fade_in, &mut told.speed.fade_in),
        (tr!("Fade out"), old.fade_out, new.fade_out, &mut told.speed.fade_out),
        (tr!("Duration"), old.duration, new.duration, &mut told.speed.duration),
    ];
    for (what, old, new, told) in times {
        let time = |function: &Function, time| duration::write_in(function.tempo, time);
        if all.add(what, time(before, old), time(after, new)) {
            *told = new;
        }
    }
    match (&mut told.kind, &after.kind) {
        (FunctionKind::Scene(old), FunctionKind::Scene(new)) => {
            if of_values(lookup, &old.values, &new.values, all) {
                old.values.clone_from(&new.values);
            }
            let rest =
                (&old.palettes, &old.channels_groups) != (&new.palettes, &new.channels_groups);
            all.changed(tr!("Palettes and groups"), rest);
            old.palettes.clone_from(&new.palettes);
            old.channels_groups.clone_from(&new.channels_groups);
            let rest = (&old.followers, &old.sets_colours) != (&new.followers, &new.sets_colours);
            all.changed(tr!("Central colors"), rest);
            old.followers.clone_from(&new.followers);
            old.sets_colours.clone_from(&new.sets_colours);
        }
        (FunctionKind::Chaser(old), FunctionKind::Chaser(new)) => {
            all.functions(lookup, tr!("Steps"), [&old.steps, &new.steps], |step| step.function);
            old.steps.clone_from(&new.steps);
            of_timing(&mut old.timing, &new.timing, all);
        }
        (FunctionKind::Sequence(old), FunctionKind::Sequence(new)) => {
            all.entries(tr!("Steps"), &old.steps, &new.steps);
            old.steps.clone_from(&new.steps);
            of_timing(&mut old.timing, &new.timing, all);
        }
        (FunctionKind::Collection(old), FunctionKind::Collection(new)) => {
            all.functions(lookup, tr!("Functions"), [old, new], |function| *function);
            old.clone_from(new);
        }
        (FunctionKind::Efx(old), FunctionKind::Efx(new)) => {
            all.entries(tr!("Fixtures"), &old.fixtures, &new.fixtures);
            old.fixtures.clone_from(&new.fixtures);
        }
        (FunctionKind::Matrix(old), FunctionKind::Matrix(new)) => {
            all.changed(tr!("Central colors"), old.followed != new.followed);
            old.followed.clone_from(&new.followed);
        }
        (old, new) => {
            let types = [&*old, new].map(|kind| kind_of(kind).label());
            if all.add(tr!("Type"), types[0], types[1]) {
                old.clone_from(new);
            }
        }
    }
    all.rest(told != *after);
}

fn of_timing(told: &mut Timing, after: &Timing, all: &mut Differences) {
    let order = |order| match order {
        RunOrder::Loop => tr!("Loop"),
        RunOrder::Once => tr!("Single Shot"),
        RunOrder::PingPong => tr!("Ping Pong"),
        RunOrder::Random => tr!("Random"),
    };
    all.add(tr!("Run Order"), order(told.order), order(after.order));
    let direction = |backward| if backward { tr!("Backward") } else { tr!("Forward") };
    all.add(tr!("Direction"), direction(told.backward), direction(after.backward));
    (told.order, told.backward) = (after.order, after.backward);
}

/// Channels of the same name that change in the same way are told once. Returns whether there are any.
fn of_values(lookup: &Lookup, before: &Values, after: &Values, all: &mut Differences) -> bool {
    let channels = |values: &Values| -> BTreeMap<(FixtureId, u16), u8> {
        let all = values.iter().flat_map(|(&fixture, values)| {
            values.iter().map(move |(&channel, &value)| ((fixture, channel), value))
        });
        all.collect()
    };
    let (before, after) = (channels(before), channels(after));
    let every: BTreeSet<_> = before.keys().chain(after.keys()).copied().collect();
    let changed = every.into_iter().filter(|channel| before.get(channel) != after.get(channel));
    let (mut told, mut count) = (BTreeSet::new(), 0);
    for (fixture, channel) in changed {
        count += 1;
        let place = &(fixture, channel);
        told.insert((
            channel_name(lookup.show, fixture, channel),
            before.get(place).copied(),
            after.get(place).copied(),
        ));
    }
    if told.len() > MOST_VALUES {
        let text = count!(count, "{count} channel", "{count} channels");
        all.changed(&text, true);
        return true;
    }
    let value =
        |value: Option<u8>| value.map_or_else(|| tr!("not set").into(), |it| it.to_string());
    for (name, before, after) in told {
        all.add(&name, value(before), value(after));
    }
    count > 0
}

fn channel_name(show: &Show, fixture: FixtureId, channel: u16) -> String {
    let channels = show.fixtures.get(&fixture).and_then(|fixture| show.channels(fixture));
    let def = channels.and_then(|channels| channels.get(usize::from(channel)).copied());
    match def {
        Some(def) => def.name.clone(),
        None => tr!("Channel {number}", number = channel + 1),
    }
}

fn of_fixtures(before: &Fixture, after: &Fixture, all: &mut Differences) {
    all.add(tr!("Name"), &before.name, &after.name);
    all.add(tr!("Address"), address_of(before), address_of(after));
    all.add(tr!("Type"), type_of(before), type_of(after));
    all.add(tr!("Mode"), &before.mode, &after.mode);
    let Fixture { name, def, mode, universe, address, .. } = after.clone();
    all.rest(Fixture { name, def, mode, universe, address, ..before.clone() } != *after);
}

fn of_groups(before: &FixtureGroup, after: &FixtureGroup, all: &mut Differences) {
    all.add(tr!("Name"), &before.name, &after.name);
    let size = |group: &FixtureGroup| format!("{} × {}", group.width, group.height);
    all.add(tr!("Size"), size(before), size(after));
    all.changed(tr!("Heads"), before.heads != after.heads);
}

fn type_of(fixture: &Fixture) -> String {
    fixture.def.0.replacen('/', " ", 1)
}

fn light(colour: u32) -> Light {
    let [_, rgb @ ..] = colour.to_be_bytes();
    rgb.map(|part| f32::from(part) / 255.0)
}

/// If nothing but the background of a widget is different.
fn backgrounds(before: &Widget, after: &Widget) -> Option<[Side; 2]> {
    let mut same = before.clone();
    same.style.background = after.style.background;
    let colours = (before.style.background?, after.style.background?);
    let is_all = same == *after;
    is_all.then(|| {
        [colours.0, colours.1]
            .map(|colour| Side { hint: Hint::Colours(vec![light(colour)]), ..Side::default() })
    })
}

fn of_widgets(lookup: &Lookup, before: &Widget, after: &Widget, all: &mut Differences) {
    let mut told = before.clone();
    all.add(tr!("Caption"), &before.caption, &after.caption);
    told.caption.clone_from(&after.caption);
    let frame = |widget: &Widget| {
        let around = widget.parent.and_then(|id| widget_of(lookup.show, id));
        around.map_or_else(|| tr!("None").into(), caption_of)
    };
    if all.add(tr!("Frame"), frame(before), frame(after)) {
        told.parent = after.parent;
    }
    all.add(tr!("Page"), before.page + 1, after.page + 1);
    told.page = after.page;
    let place = |area: Area| format!("{}, {}", area.x, area.y);
    let size = |area: Area| format!("{} × {}", area.width, area.height);
    all.add(tr!("Position"), place(before.area), place(after.area));
    all.add(tr!("Size"), size(before.area), size(after.area));
    told.area = after.area;
    let colour = |colour: Option<u32>| {
        colour.map_or_else(|| tr!("None").into(), |rgb| format!("#{:06X}", rgb & 0xff_ffff))
    };
    let (old, new) = (&before.style, &after.style);
    if all.add(tr!("Background"), colour(old.background), colour(new.background)) {
        told.style.background = new.background;
    }
    if all.add(tr!("Foreground"), colour(old.foreground), colour(new.foreground)) {
        told.style.foreground = new.foreground;
    }
    let functions = [(before, before.function() == after.function()), (after, true)]
        .map(|(widget, is_after)| lookup.function(widget.function(), is_after));
    // Two can have the same name.
    let has_other = all.add(tr!("Function"), &functions[0], &functions[1]);
    match (&mut told.kind, &after.kind) {
        (WidgetKind::Button(old), WidgetKind::Button(new)) => {
            of_actions(&mut old.action, &new.action, has_other, all);
            of_triggers(lookup.show, &mut old.trigger, &new.trigger, all);
        }
        (WidgetKind::Slider(old), WidgetKind::Slider(new)) => {
            let mode = |drives: &SliderDrives| match drives {
                SliderDrives::Level(_) => tr!("Level"),
                SliderDrives::Function { .. } => tr!("Playback"),
                SliderDrives::Submaster { .. } => tr!("Submaster"),
                SliderDrives::GrandMaster => tr!("Grand master"),
            };
            if all.add(tr!("Mode"), mode(&old.drives), mode(&new.drives)) {
                old.drives.clone_from(&new.drives);
            }
            match (&mut old.drives, &new.drives) {
                (SliderDrives::Level(old), SliderDrives::Level(new)) => {
                    all.entries(tr!("Channels"), &old.channels, &new.channels);
                    old.channels.clone_from(&new.channels);
                }
                (
                    SliderDrives::Function { function: old, .. },
                    SliderDrives::Function { function: new, .. },
                ) if has_other => *old = *new,
                _ => {}
            }
            of_triggers(lookup.show, &mut old.trigger, &new.trigger, all);
        }
        (WidgetKind::CueList(old), WidgetKind::CueList(new)) if has_other => {
            old.function = new.function;
        }
        _ => {}
    }
    all.rest(told != *after);
}

fn of_actions(
    told: &mut ButtonAction,
    after: &ButtonAction,
    has_other_function: bool,
    all: &mut Differences,
) {
    let action = |action: &ButtonAction| match action {
        ButtonAction::Toggle { .. } => tr!("Toggle"),
        ButtonAction::Flash { .. } => tr!("Flash"),
        ButtonAction::Blackout => tr!("Blackout"),
        ButtonAction::StopAll { .. } => tr!("Stop all functions"),
    };
    if all.add(tr!("Action"), action(told), action(after)) {
        *told = match after {
            ButtonAction::Toggle { .. } => ButtonAction::Toggle { function: None, level: None },
            ButtonAction::Flash { .. } => {
                ButtonAction::Flash { function: None, level: None, force: false, on_top: false }
            }
            ButtonAction::Blackout => ButtonAction::Blackout,
            ButtonAction::StopAll { .. } => ButtonAction::StopAll { fade_out: 0 },
        };
    }
    use ButtonAction::{Flash, Toggle};
    let (
        Toggle { function, level } | Flash { function, level, .. },
        Toggle { function: new, level: new_level } | Flash { function: new, level: new_level, .. },
    ) = (told, after)
    else {
        return;
    };
    // The function stays the same where only the action is another one.
    if has_other_function || function.is_none() {
        *function = *new;
    }
    let percent = |level: Option<u8>| format!("{} %", level.unwrap_or(100));
    if all.add(tr!("Level"), percent(*level), percent(*new_level)) {
        *level = *new_level;
    }
}

fn of_triggers(show: &Show, told: &mut Trigger, after: &Trigger, all: &mut Differences) {
    let key = |trigger: &Trigger| trigger.key.clone().unwrap_or_else(|| tr!("None").into());
    all.add(tr!("Key combination"), key(told), key(after));
    told.key.clone_from(&after.key);
    let input = |trigger: &Trigger| match trigger.control {
        Some(_) => {
            let (universe, control) = names_of(show, trigger.control);
            format!("{universe}, {control}")
        }
        None => tr!("None").into(),
    };
    all.add(tr!("Input"), input(told), input(after));
    if let (Some(old), Some(new)) = (told.control, after.control) {
        all.changed(tr!("Lights of the pad"), old.feedback != new.feedback);
    }
    told.control = after.control;
}

fn caption_of(widget: &Widget) -> String {
    match widget.caption.trim() {
        "" => capital(kind_name(&widget.kind)),
        caption => caption.replace('\n', " "),
    }
}

/// A copy in the console that is not in use has the same number.
pub fn widget_of(show: &Show, id: WidgetId) -> Option<&Widget> {
    show.widgets_of_both().find(|(_, known, _)| *known == id).map(|(_, _, widget)| widget)
}

/// Such as "Warm (Songs)".
pub fn name_in_frame(show: &Show, widget: &Widget) -> String {
    let frame = widget.parent.and_then(|id| widget_of(show, id));
    let frame = frame.map(|frame| frame.caption.trim()).filter(|caption| !caption.is_empty());
    let name = caption_of(widget);
    frame.map_or(name.clone(), |frame| format!("{name} ({})", frame.replace('\n', " ")))
}

fn of_universes(before: &Universe, after: &Universe, all: &mut Differences) {
    let mut told = before.clone();
    all.add(tr!("Name"), &before.name, &after.name);
    told.name.clone_from(&after.name);
    // Two connections can have the same name.
    if all.add(tr!("Output"), patches(&before.outputs), patches(&after.outputs)) {
        told.outputs.clone_from(&after.outputs);
    }
    if all.add(tr!("Input"), patches(&before.input), patches(&after.input)) {
        told.input.clone_from(&after.input);
    }
    if all.add(tr!("Feedback"), patches(&before.feedback), patches(&after.feedback)) {
        told.feedback.clone_from(&after.feedback);
    }
    let profile = |universe: &Universe| universe.profile.clone().unwrap_or(tr!("None").into());
    all.add(tr!("Profile"), profile(before), profile(after));
    told.profile.clone_from(&after.profile);
    all.rest(told != *after);
}

/// `parts` is how exact it is told, such as 1000 for thousandths.
fn length_text(plan: &StagePlan, metres: f32, parts: f32) -> String {
    let (unit, name) = if plan.is_in_feet { (0.3048, "ft") } else { (1.0, "m") };
    // To add 0 makes 0 of the -0 that a little less than it is rounded to.
    format!("{} {name}", (metres / unit * parts).round() / parts + 0.0)
}

/// A surface as it is on the stage.
struct Flat {
    corners: Vec<Vector>,
}

impl Flat {
    fn of(show: &Show, surface: &Surface) -> Option<Self> {
        let fit = Fit::new(show.scan.as_ref()?)?;
        let corners = surface.corners.iter().map(|it| fit.to_stage(Vector::from(*it)));
        Some(Self { corners: corners.collect() })
    }

    /// The two sides of a rectangle: the level one and the one that goes up, or on a floor the one
    /// to the right and the one to the audience.
    fn sides(&self) -> Option<[Vector; 2]> {
        let &[a, b, c, d] = &self.corners[..] else { return None };
        let [one, other] = [b - a, d - a];
        let is_rectangle = (c - b - other).length() < 0.05
            && one.dot(other).abs() < 0.03 * one.length() * other.length();
        let up = |side: Vector| 2.0 * side.unit().y.abs() - side.unit().x.abs();
        let sides = if up(one) <= up(other) { [one, other] } else { [other, one] };
        is_rectangle.then_some(sides)
    }

    /// Whether the size and the place tell all that is different.
    fn is_shaped_like(&self, other: &Self) -> bool {
        if let (Some(old), Some(new)) = (self.sides(), other.sides()) {
            // By less than about one degree.
            let is_along = |(a, b): (&Vector, &Vector)| a.unit().cross(b.unit()).length() < 0.02;
            return old.iter().zip(&new).all(is_along);
        }
        // From the first corner of each, as it can be moved.
        let count = self.corners.len();
        let from = |all: &[Vector], first: usize, step: usize| -> Vec<Vector> {
            (0..count).map(|it| all[(first + it * step) % count] - all[first]).collect()
        };
        let old = from(&self.corners, 0, 1);
        let is_same = |new: Vec<Vector>| old.iter().zip(new).all(|(a, b)| (*a - b).length() < 0.01);
        // The same corners can be told from another one on, and the other way round.
        count == other.corners.len()
            && (0..count).any(|first| {
                [1, count - 1].iter().any(|step| is_same(from(&other.corners, first, *step)))
            })
    }

    fn texts(&self, plan: &StagePlan) -> [(&'static str, String); 4] {
        let (unit, name) = if plan.is_in_feet { (0.3048, "ft") } else { (1.0, "m") };
        let length = |metres| length_text(plan, metres, 100.0);
        // The last one tells the unit for both.
        let number = |metres| length(metres).trim_end_matches(name).trim_end().to_string();
        let size = match self.sides() {
            Some([wide, high]) => format!("{} × {}", number(wide.length()), length(high.length())),
            None => {
                let next = self.corners.iter().cycle().skip(1);
                let sides = self.corners.iter().zip(next);
                let double = sides.fold(Vector::default(), |sum, (a, b)| sum + a.cross(*b));
                format!("{:.1} {name}²", double.length() / 2.0 / (unit * unit))
            }
        };
        let range = |side: fn(&Vector) -> f32| {
            let low = self.corners.iter().map(side).fold(f32::INFINITY, f32::min);
            let high = self.corners.iter().map(side).fold(f32::NEG_INFINITY, f32::max);
            match length(low) == length(high) {
                true => length(low),
                false => format!("{} – {}", number(low), length(high)),
            }
        };
        [
            (tr!("Size"), size),
            (tr!("From the left"), range(|it| it.x)),
            (tr!("From the back"), range(|it| it.z)),
            (tr!("Height"), range(|it| it.y)),
        ]
    }
}

fn of_surfaces(show: &Show, before: &Surface, after: &Surface, all: &mut Differences) {
    let [Some(old), Some(new)] = [before, after].map(|it| Flat::of(show, it)) else {
        return all.rest(before != after);
    };
    let [size, places @ ..] = old.texts(&show.stage);
    let [new_size, new_places @ ..] = new.texts(&show.stage);
    all.add(size.0, size.1, new_size.1);
    all.add(tr!("Corners"), old.corners.len(), new.corners.len());
    // Before the place, because the end of a long text is cut.
    all.changed(tr!("Shape"), !old.is_shaped_like(&new));
    for ((what, old), (_, new)) in places.into_iter().zip(new_places) {
        all.add(what, old, new);
    }
    all.rest(before != after && all.0.is_empty());
}

/// Where the fixture itself is, as the 3D view says it, and not a copy or a single head of it.
fn place_texts(plan: &StagePlan, places: &[Place]) -> Option<[(&'static str, String); 5]> {
    let place = places.iter().find(|place| place.is_own())?;
    let at = corner(plan, place, Vector::default());
    let length = |metres| length_text(plan, metres, 1000.0);
    let angle = |degrees: f32| format!("{}°", degrees.round() + 0.0);
    let is_unknown = is_height_unknown(plan, place);
    let height = if is_unknown { tr!("Not known").into() } else { length(at.y) };
    Some([
        (tr!("From the left"), length(at.x)),
        (tr!("From the back"), length(at.z)),
        (tr!("Height"), height),
        (tr!("Turned"), angle(place.rotation[1])),
        (tr!("Tilted"), angle(place.rotation[0])),
    ])
}

fn of_places(plan: &StagePlan, before: &[Place], after: &[Place], all: &mut Differences) {
    let texts = [before, after].map(|places| place_texts(plan, places));
    if let [Some(old), Some(new)] = texts {
        let is_moved_both_ways = old[0] != new[0] && old[1] != new[1];
        let mut told = old.into_iter().zip(new).collect::<Vec<_>>();
        if is_moved_both_ways {
            let rest = told.split_off(2);
            let [old, new] = [0, 1].map(|side| {
                let text = |it: &((_, String), (_, String))| {
                    if side == 0 { it.0.1.clone() } else { it.1.1.clone() }
                };
                format!("{}, {}", text(&told[0]), text(&told[1]))
            });
            all.add(tr!("From left, back"), old, new);
            told = rest;
        }
        for ((what, old), (_, new)) in told {
            all.add(what, old, new);
        }
    }
    // What is told above, or is too little to be seen, may be different.
    let rest = |places: &[Place]| -> Vec<Place> {
        let told = |place: &Place| {
            let mut place = place.clone();
            if place.is_own() {
                place.position = Default::default();
                (place.rotation[0], place.rotation[1]) = (0.0, 0.0);
            }
            place
        };
        places.iter().map(told).collect()
    };
    all.rest(rest(before) != rest(after) || all.0.is_empty());
}

fn size_of_layout(layout: &ControllerLayout) -> String {
    let [width, height] = layout.size;
    format!("{width} × {height} mm")
}

/// Those that look different or are somewhere else, no matter how the file groups them.
fn changed_controls(before: &ControllerLayout, after: &ControllerLayout) -> BTreeSet<u32> {
    fn of(layout: &ControllerLayout) -> BTreeMap<u32, impl PartialEq> {
        let looks = layout.placed().map(|place| {
            let PlacedControl { channel, entry, index, at, size, shape } = place;
            let paint = (&entry.colour, &entry.line, &entry.rim, &entry.lights);
            (channel, (at, size, shape, paint, entry.on.get(index), entry.below.get(index)))
        });
        looks.collect()
    }
    let (before, after) = (of(before), of(after));
    let all = before.keys().chain(after.keys()).copied();
    all.filter(|channel| before.get(channel) != after.get(channel)).collect()
}

fn of_layouts(before: &ControllerLayout, after: &ControllerLayout, all: &mut Differences) {
    all.add(tr!("Size"), size_of_layout(before), size_of_layout(after));
    if before.controls != after.controls {
        let count = |layout: &ControllerLayout| layout.placed().count();
        if !all.add(tr!("Controls"), count(before), count(after)) {
            let count = changed_controls(before, after).len();
            let what = count!(count, "{count} control", "{count} controls");
            all.changed(if count == 0 { tr!("Controls") } else { &what }, true);
        }
    }
    let rest = |layout: &ControllerLayout| {
        (layout.case.clone(), layout.text.clone(), layout.parts.clone())
    };
    all.changed(tr!("Case and print"), rest(before) != rest(after));
}

fn patches<'a>(patches: impl IntoIterator<Item = &'a Patch>) -> String {
    let names = patches.into_iter().map(|patch| {
        let device = patch.device.name.as_deref().map(device_name).unwrap_or_default();
        format!("{} {device}", patch.adapter).trim_end().to_owned()
    });
    let names: Vec<_> = names.collect();
    if names.is_empty() { tr!("None").into() } else { names.join(" + ") }
}

/// What something is that was not there before, or is no longer.
fn summary(lookup: &Lookup, item: &Item) -> Side {
    let text = match item {
        Item::Function(function) => {
            let kind = kind_of(&function.kind).label();
            let count = match &function.kind {
                FunctionKind::Scene(scene) => fixtures(scene.values.len()),
                FunctionKind::Efx(efx) => fixtures(efx.fixtures.len()),
                FunctionKind::Chaser(chaser) => steps(chaser.steps.len()),
                FunctionKind::Sequence(sequence) => steps(sequence.steps.len()),
                FunctionKind::Collection(all) => {
                    count!(all.len(), "{count} function", "{count} functions")
                }
                _ => return Side::text(kind),
            };
            let hint = match &function.kind {
                FunctionKind::Scene(scene) => hint_of_values(lookup.looks, &scene.values),
                _ => Hint::Mixed,
            };
            return Side { hint, ..Side::text(format!("{kind}, {count}")) };
        }
        Item::Fixture(fixture) => format!("{}, {}", type_of(fixture), address_of(fixture)),
        Item::Widget(widget) => {
            let kind = capital(kind_name(&widget.kind));
            match widget.function() {
                Some(id) => format!("{kind}, {}", lookup.function(Some(id), true)),
                None => kind,
            }
        }
        Item::Group(group) => {
            let heads = count!(group.heads.len(), "{count} head", "{count} heads");
            format!("{}, {heads}", tr!("Fixture group"))
        }
        Item::Universe(universe) if universe.outputs.is_empty() => tr!("No output").into(),
        Item::Universe(universe) => patches(&universe.outputs),
        Item::Places(places) => {
            let Some([left, back, rest @ ..]) = place_texts(&lookup.show.stage, places) else {
                return Side::text(tr!("In the show"));
            };
            let position = (tr!("From left, back"), format!("{}, {}", left.1, back.1));
            // A lamp that is not turned is the usual one.
            let rest = rest.into_iter().filter(|(_, value)| value != "0°");
            let texts = std::iter::once(position).chain(rest);
            let texts = texts.map(|(what, value)| tr!("{what}: {value}", what, value));
            texts.collect::<Vec<_>>().join(", ")
        }
        Item::Layout(layout) => {
            let controls = count!(layout.placed().count(), "{count} control", "{count} controls");
            format!("{}, {controls}", size_of_layout(layout))
        }
        Item::Surface(surface) => {
            let Some(flat) = Flat::of(lookup.show, surface) else {
                return Side::text(tr!("In the show"));
            };
            let [(_, size), places @ ..] = flat.texts(&lookup.show.stage);
            let places = places.map(|(what, value)| tr!("{what}: {value}", what, value));
            format!("{size}, {}", places.join(", "))
        }
        Item::Other => tr!("In the show").into(),
    };
    Side::text(text)
}

fn fixtures(count: usize) -> String {
    count!(count, "{count} fixture", "{count} fixtures")
}

fn steps(count: usize) -> String {
    count!(count, "{count} step", "{count} steps")
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Arc;

    use qlcrs_core::{
        Area, Button, ButtonAction, Chaser, ChaserStep, Command, Control, ControlGrid,
        ControllerLayout, DefKey, Feedback, Fixture, FixtureDef, FixtureId, Function, FunctionId,
        FunctionKind, GenericMode, InputProfile, Place, RoomScan, Scene, Show, Speed, Style,
        Surface, Trigger, Widget, WidgetKind,
    };
    use serde_json::json;

    use super::{Coming, Item, Lookup, compare, looks_of};

    const LAMP: FixtureId = FixtureId(1);

    /// A lamp with red, green and blue.
    fn show() -> Show {
        let mut rgb = Arc::new(FixtureDef::generic("Generic", "Generic RGB"));
        GenericMode::pixels("RGB", 1).add_to(&mut rgb);
        let mode = rgb.modes[0].name.clone();
        let fixture = Fixture {
            name: "Lamp".into(),
            def: DefKey::of(&rgb),
            mode,
            universe: 0,
            address: 9,
            merge: BTreeMap::new(),
            no_fade: Default::default(),
            modifiers: BTreeMap::new(),
        };
        let mut show = Show::default();
        show.apply(&[Command::PutDefinition(rgb), Command::PutFixture(LAMP, fixture)]).unwrap();
        show
    }

    fn scene(values: [u8; 3]) -> Function {
        let values = (0..).zip(values).collect();
        let scene = Scene { values: [(LAMP, values)].into(), ..Scene::default() };
        Function {
            name: "Warm".into(),
            folder: String::new(),
            hidden: false,
            speed: Default::default(),
            tempo: Default::default(),
            blend: Default::default(),
            kind: FunctionKind::Scene(scene),
        }
    }

    fn texts(before: Option<&Function>, after: Option<&Function>) -> [(bool, String); 2] {
        let show = show();
        let lookup = Lookup { show: &show, looks: &looks_of(&show), coming: Coming::default() };
        let item = |it: &Function| Item::Function(Box::new(it.clone()));
        let (before, after) = (before.map(item), after.map(item));
        compare(&lookup, Some(before.as_ref()), after.as_ref())
            .map(|side| (side.has_colours(), side.text))
    }

    #[test]
    fn another_colour_is_drawn() {
        let [before, after] = texts(Some(&scene([255, 0, 0])), Some(&scene([0, 0, 255])));
        assert_eq!([before, after], [(true, String::new()), (true, String::new())]);
    }

    #[test]
    fn what_no_colour_shows_is_written() {
        let other = Function { name: "Cold".into(), ..scene([255, 0, 9]) };
        let [before, after] = texts(Some(&scene([255, 0, 0])), Some(&other));
        assert_eq!(before, (false, "Name: Warm, Blue 1: 0".into()));
        assert_eq!(after, (false, "Name: Cold, Blue 1: 9".into()));
        // It looks the same.
        let [_, after] = texts(Some(&scene([255, 0, 0])), Some(&scene([255, 0, 9])));
        assert!(after.0 || after.1 == "Blue 1: 9", "{after:?}");
    }

    #[test]
    fn a_place_is_told_as_the_stage_shows_it() {
        let show = show();
        let lookup = Lookup { show: &show, looks: &looks_of(&show), coming: Coming::default() };
        let place = |position, rotation| {
            Item::Places(vec![Place { position, rotation, ..Place::default() }])
        };
        let sides = |after: &Item| {
            let before = place([1500.0, 2000.0, 0.0], [0.0; 3]);
            compare(&lookup, Some(Some(&before)), Some(after)).map(|side| side.text)
        };
        let moved = place([1500.0, 2000.0, 3250.0], [30.0, 0.0, 0.0]);
        let expected = ["Height: Not known, Tilted: 0°", "Height: 3.25 m, Tilted: 30°"];
        assert_eq!(sides(&moved), expected);
        let elsewhere = sides(&place([3000.0, 1250.0, 0.0], [0.0; 3]));
        assert_eq!(elsewhere, ["From left, back: 1.5 m, 2 m", "From left, back: 3 m, 1.25 m"]);
        let gone = compare(&lookup, Some(Some(&moved)), None).map(|side| side.text);
        let told = "From left, back: 1.5 m, 2 m, Height: 3.25 m, Tilted: 30°";
        assert_eq!(gone, [told, "Not on the stage"]);
        // Less than the text says is still a change.
        let bit = place([1500.01, 2000.0, 0.0], [0.0; 3]);
        assert_eq!(sides(&bit)[1], "Other settings: changed");
    }

    #[test]
    fn the_controls_that_differ_are_marked() {
        let mut show = show();
        let profile = InputProfile { model: "Pads".into(), ..InputProfile::default() };
        show.profiles.insert(profile.name(), profile.clone().into());
        let lookup = Lookup { show: &show, looks: &looks_of(&show), coming: Coming::default() };
        let pads = |first: u32, grid: [u32; 2], at: [f32; 2]| {
            let pads = json!({
                "first": first, "grid": grid, "at": at, "every": [20, 20],
                "shape": "round", "size": [8, 8],
            });
            serde_json::from_value::<ControlGrid>(pads).unwrap()
        };
        let layout = |controls: Vec<ControlGrid>| ControllerLayout {
            profile: profile.name(),
            size: [100.0, 50.0],
            case: Default::default(),
            text: Vec::new(),
            parts: Vec::new(),
            controls,
        };
        let sides = |after: &ControllerLayout| {
            let before = Item::Layout(layout(vec![pads(0, [2, 1], [10.0, 10.0])]).into());
            let after = Item::Layout(after.clone().into());
            compare(&lookup, Some(Some(&before)), Some(&after))
                .map(|side| (side.text, Vec::from_iter(side.drawing.unwrap().changed)))
        };
        let first = pads(0, [1, 1], [10.0, 10.0]);
        let moved = layout(vec![first.clone(), pads(1, [1, 1], [35.0, 10.0])]);
        let marked = vec![1];
        let told = "1 control: changed".to_owned();
        assert_eq!(sides(&moved), [(String::new(), marked.clone()), (told, marked)]);
        // The same pads, only written down one by one.
        let apart = layout(vec![first, pads(1, [1, 1], [30.0, 10.0])]);
        assert_eq!(sides(&apart)[1], ("Controls: changed".into(), Vec::new()));
        let mut wider = layout(vec![pads(0, [2, 1], [10.0, 10.0])]);
        wider.case.corner = 9.0;
        assert_eq!(sides(&wider)[1], ("Case and print: changed".into(), Vec::new()));
    }

    #[test]
    fn a_surface_is_told_as_it_is_on_the_stage() {
        let mut show = show();
        let turn = [0.0, 0.0, 0.0, 1.0];
        let scan = RoomScan { file: "room.ply".into(), scale: 2.0, turn, at: [1.0, 0.0, 0.0] };
        show.apply(&[Command::SetScan(Some(scan))]).unwrap();
        let lookup = Lookup { show: &show, looks: &looks_of(&show), coming: Coming::default() };
        let wall = |[width, height]: [f32; 2], [lean, right]: [f32; 2]| {
            let corner = |x: f32, y: f32| [right + x * width, y * height, lean * (y - 0.5)];
            let corners = [corner(0.0, 0.0), corner(1.0, 0.0), corner(1.0, 1.0), corner(0.0, 1.0)];
            Item::Surface(Surface { corners: corners.into() })
        };
        let old = wall([2.0, 1.0], [0.0, 0.0]);
        let told =
            |after: &Item| compare(&lookup, Some(Some(&old)), Some(after)).map(|side| side.text);
        let moved = told(&wall([2.0, 1.0], [0.0, 1.5]));
        assert_eq!(moved, ["From the left: 1 – 5 m", "From the left: 4 – 8 m"]);
        let leaning = told(&wall([2.0, 1.0], [0.5, 0.0]))[1].clone();
        assert!(leaning.contains("Shape: changed, From the back: -0.5 – 0.5 m"), "{leaning}");
        let higher = told(&wall([2.0, 2.0], [0.0, 0.0]))[1].clone();
        assert_eq!(higher, "Size: 4 × 4 m, Height: 0 – 4 m");
        // Longer and lower around the same middle, with about the same area.
        let narrow = wall([0.5, 4.0], [0.0, 0.75]);
        assert!(told(&narrow)[1].starts_with("Size: 1 × 8 m, From the left"));
        let surface = |corners: &[[f32; 3]]| Item::Surface(Surface { corners: corners.into() });
        let floor = [[0.0, 0.0, -1.0], [2.0, 0.0, -1.0], [2.0, 0.0, 1.0], [0.0, 0.0, 1.0]];
        let floor = told(&surface(&floor))[1].clone();
        assert!(floor.starts_with("Size: 4 × 4 m, Shape: changed, "), "{floor}");
        // The same corners in another order.
        let turned = [[2.0, 1.0, 0.0], [2.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        assert_eq!(told(&surface(&turned))[1], "Other settings: changed");
        // What is no rectangle has no sides to tell.
        let roof = [[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [1.0, 1.0, 0.0]];
        let other = [[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.5, 1.0, 0.0]];
        let other = surface(&other);
        let [_, side] = compare(&lookup, Some(Some(&surface(&roof))), Some(&other));
        assert_eq!(side.text, "Shape: changed");
        assert!(told(&other)[1].starts_with("Size: 4.0 m², Corners: 3, Shape: changed"));
        let [before, after] = compare(&lookup, Some(None), Some(&old)).map(|side| side.text);
        assert_eq!(before, "Not there");
        assert_eq!(after, "4 × 2 m, From the left: 1 – 5 m, From the back: 0 m, Height: 0 – 2 m");
    }

    #[test]
    fn what_comes_or_goes_is_summed_up() {
        let [before, after] = texts(None, Some(&scene([255, 0, 0])));
        assert_eq!(before.1, "Not there");
        assert_eq!(after, (true, "Scene, 1 fixture".into()));
        assert_eq!(texts(Some(&scene([255, 0, 0])), None)[1].1, "Deleted");
    }

    #[test]
    fn a_change_that_cannot_be_told_is_still_one() {
        let hidden = Function { hidden: true, ..scene([0; 3]) };
        assert_eq!(texts(Some(&scene([0; 3])), Some(&hidden))[1].1, "Other settings: changed");
        // Also beside one that can.
        let both = Function { name: "Cold".into(), ..hidden };
        let after = texts(Some(&scene([0; 3])), Some(&both))[1].1.clone();
        assert_eq!(after, "Name: Cold, Other settings: changed");
    }

    #[test]
    fn steps_are_named_while_there_are_few() {
        let chaser = |steps: &[u32], hold| {
            let step = |&id: &u32| ChaserStep {
                function: FunctionId(id),
                speed: Speed { duration: hold, ..Speed::default() },
                note: String::new(),
            };
            let steps = steps.iter().map(step).collect();
            let chaser = Chaser { steps, timing: Default::default() };
            Function { kind: FunctionKind::Chaser(chaser), ..scene([0; 3]) }
        };
        let many: Vec<_> = (1..=9).collect();
        let cases = [
            (chaser(&[1, 2, 3], 5), chaser(&[2], 5), ["Steps: 1, 2, 3", "Steps: 2"]),
            (chaser(&[1], 5), chaser(&[1], 6), ["", "Steps: changed"]),
            (
                chaser(&[1, 2], 5),
                chaser(&[1], 6),
                ["Steps: 1, 2", "Steps: 1, Settings of the steps: changed"],
            ),
            (chaser(&[1, 2, 1], 5), chaser(&[1, 1, 1], 5), ["Steps: 1, 2, 1", "Steps: 1, 1, 1"]),
            (chaser(&many, 5), chaser(&many[1..], 5), ["Steps: 9", "Steps: 8"]),
            (chaser(&many, 5), chaser(&many[1..], 6), ["Steps: 9", "Steps: 8, not the same"]),
        ];
        for (before, after, expected) in cases {
            assert_eq!(texts(Some(&before), Some(&after)).map(|it| it.1), expected);
        }
    }

    #[test]
    fn everything_that_changes_at_a_button_is_told() {
        let button = |action, channel, value| {
            let mut feedback = Feedback::default();
            feedback.on.value = value;
            let control = Some(Control { universe: 0, channel, feedback });
            let trigger = Trigger { control, key: None };
            Widget {
                parent: None,
                page: 0,
                layer: 0,
                caption: "Warm".into(),
                area: Area { x: channel as i32, y: 5, width: 50, height: 50 },
                style: Style::default(),
                kind: WidgetKind::Button(Button { action, trigger, icon: None }),
            }
        };
        let function = Some(FunctionId(25));
        let old = ButtonAction::Toggle { function: None, level: None };
        let flash = |on_top| ButtonAction::Flash { function, level: None, force: false, on_top };
        let show = show();
        let coming = [(FunctionId(25), "Amber".into())].into();
        let lookup = Lookup {
            show: &show,
            looks: &looks_of(&show),
            coming: Coming { functions: coming, ..Coming::default() },
        };
        let after = |before: Widget, after: Widget| {
            let items = [before, after].map(|widget| Item::Widget(Box::new(widget)));
            compare(&lookup, Some(Some(&items[0])), Some(&items[1]))[1].text.clone()
        };
        assert_eq!(
            after(button(old, 10, 3), button(flash(false), 39, 4)),
            "Position: 39, 5, Function: Amber, Action: Flash, \
             Input: 1: Universe 1, 40, Lights of the pad: changed"
        );
        let text = after(button(flash(false), 10, 3), button(flash(true), 10, 3));
        assert_eq!(text, "Other settings: changed");
    }
}
