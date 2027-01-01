use std::collections::BTreeMap;
use std::path::Path;

use qlcrs_core::{
    Area, AudioTriggers, BandScale, BarDrives, Border, Button, ButtonAction, ClickAndGo, Clock,
    ClockKind, Colour, ConsoleSize, Control, CueList, Elsewhere, Frame, Level, MatrixPart,
    MatrixSetting, MatrixWidget, PadAxis, PadRange, PatternRef, PlayButtons, PresetAction, Primary,
    SideFader, Signal, SkipWhenStopped, Slider, SliderDrives, SpeedDial, Style, Trigger, Widget,
    WidgetId, WidgetKind, XyPad,
};

use super::element::{Element, Part};
use super::merge::merge;
use super::{Writer, relocate};
use crate::console::is_known_matrix_control;
use crate::console::{DIAL_FACTORS, DIAL_PARTS, REPEATS, VOLUME_BAR};

const NONE: u32 = u32::MAX;
/// QLC+ has the numbers below for the other controls of speed dials and XY pads.
const FIRST_PRESET: u32 = 16;
/// The same for the controls of matrix widgets.
const FIRST_MATRIX_CONTROL: u32 = 30;

/// What a frame of the original file contains, in its order.
enum Inside {
    Known(WidgetId),
    /// A widget that QLCrs does not support yet.
    Other(Element),
}

/// The widgets of the original file, each without the widgets inside.
#[derive(Default)]
struct Originals {
    widgets: BTreeMap<WidgetId, Element>,
    inside: BTreeMap<Option<WidgetId>, Vec<Inside>>,
    /// How many other elements come before the widgets.
    places: BTreeMap<Option<WidgetId>, usize>,
}

impl Originals {
    /// Takes the widgets out of `parent`.
    fn take(&mut self, parent: &mut Element, frame: Option<WidgetId>) {
        let mut own = Vec::new();
        for mut child in std::mem::take(&mut parent.children) {
            let is_widget = child.part.is_some() || child.child("WindowState").is_some();
            if is_widget {
                self.places.entry(frame).or_insert(own.len());
            }
            if let Some(Part::Widget(id)) = child.part {
                self.take(&mut child, Some(id));
                self.widgets.insert(id, child);
                self.inside.entry(frame).or_default().push(Inside::Known(id));
            } else if is_widget {
                let other = Inside::Other(child);
                self.inside.entry(frame).or_default().push(other);
            } else {
                own.push(child);
            }
        }
        parent.children = own;
    }
}

/// Puts the widgets of the show into the `VirtualConsole` of the file.
pub(super) fn write(mut console: Element, before: &Writer, after: &Writer) -> Element {
    // QLC+ 5 has a frame for each page of the console.
    let has_pages = after.is_qlc5();
    let mut originals = Originals::default();
    originals.take(&mut console, None);
    let mut inside = BTreeMap::<Option<WidgetId>, Vec<(u32, WidgetId)>>::new();
    for (&id, widget) in &after.show.console {
        inside.entry(widget.parent).or_default().push((widget.layer, id));
    }
    inside.values_mut().for_each(|widgets| widgets.sort_unstable());

    let is_original =
        |id: &WidgetId| before.show.console.get(id).is_some_and(|w| w.parent.is_none());
    let top: Vec<WidgetId> = inside.get(&None).into_iter().flatten().map(|(_, id)| *id).collect();
    let is_page = |id: &WidgetId| {
        let widget = &after.show.console[id];
        let is_plain = widget.frame().is_some_and(|frame| frame.solo.is_none());
        is_plain && (has_pages || is_original(id) || widget.area == Area::default())
    };
    let home = top.iter().copied().find(is_page);

    let mut assembly = Assembly { before, after, originals, inside };
    let mut widgets = assembly.inside_of(None);
    // QLC+ 4 has one frame around everything and does not read what is next to it.
    let stays = |id: &WidgetId| Some(*id) == home || is_original(id) || has_pages && is_page(id);
    let mut strays = Vec::new();
    for id in top.iter().filter(|id| !stays(id)) {
        let at = widgets.iter().position(|(known, _)| known == &Some(*id));
        strays.extend(at.map(|at| widgets.remove(at).1));
    }
    for stray in strays.iter_mut().filter(|stray| stray.child("WindowState").is_none()) {
        // Without a place it would not be a widget.
        stray.children.push(area(Area::default()));
    }
    if home.is_none() && !strays.is_empty() {
        let frame = Element::new("Frame").with("Caption", "");
        widgets.insert(0, (None, frame));
    }
    let at = widgets.iter().position(|(id, _)| *id == home).unwrap_or(0);
    if let Some((_, home)) = widgets.get_mut(at) {
        home.children.extend(strays);
    }
    // QLC+ writes the widgets first and the properties last.
    let place = assembly.originals.places.get(&None).copied().unwrap_or(0);
    console.children.splice(place..place, widgets.into_iter().map(|(_, element)| element));
    let master = after.show.grand_master;
    if !after.is_qlc5() && master != before.show.grand_master {
        let element = console
            .child_or_new("Properties", &["Frame", "SoloFrame", "Properties"])
            .child_or_new("GrandMaster", &["Size", "GrandMaster"]);
        element.set("Visible", u8::from(!master.hidden));
        element.set("ChannelMode", if master.all_channels { "All" } else { "Intensity" });
        element.set("ValueMode", if master.limits { "Limit" } else { "Reduce" });
        element.set("SliderMode", if master.inverted { "Inverted" } else { "Normal" });
        element.children.retain(|child| child.name != "Input");
        element.children.extend(master.control.map(|(universe, channel)| {
            Element::new("Input").with("Universe", universe).with("Channel", channel)
        }));
    }
    let mut size = after.show.console_size;
    if has_pages {
        // Only files from before QLC+ 5 have one, which counts for the first page.
        let known = console.child("Properties").and_then(|properties| properties.child("Size"));
        let Some(page) = top.first().filter(|_| known.is_some()) else { return console };
        let Area { width, height, .. } = after.show.console[page].area;
        size = ConsoleSize { width, height };
    } else if size == before.show.console_size {
        return console;
    }
    let element = console
        .child_or_new("Properties", &["Frame", "SoloFrame", "Properties"])
        .child_or_new("Size", &["Size", "GrandMaster"]);
    element.set("Width", size.width);
    element.set("Height", size.height);
    console
}

/// Names the widgets that are not the same in both.
pub(super) fn differences(wanted: &Writer, found: &Writer, folder: Option<&Path>) -> Vec<String> {
    let name = |element: &Element| {
        let caption = element.attribute("Caption").unwrap_or_default();
        format!("{} {caption}", element.name.to_lowercase())
    };
    let mut names = Vec::new();
    for (&id, widget) in &wanted.show.console {
        let mut element = wanted.widget(id, widget);
        if let Some(folder) = folder {
            relocate(&mut element, folder);
        }
        let is_same = found.show.console.get(&id).is_some_and(|other| {
            let is_in_place = widget.parent.is_none() || widget.parent == other.parent;
            // Neither version knows all that a solo frame can do with others.
            let elsewhere =
                |widget: &Widget| widget.frame().and_then(|frame| Some(frame.solo?.elsewhere));
            is_in_place
                && found.widget(id, other) == element
                && elsewhere(other) == elsewhere(widget)
        });
        // QLCrs does not write all that this version has for these.
        let is_partly = matches!(
            widget.kind,
            WidgetKind::SpeedDial(_) | WidgetKind::CueList(_) | WidgetKind::XyPad(_)
        ) && wanted.is_qlc5()
            && wanted.original.console.get(&id).is_some_and(|original| original != widget);
        if !is_same || is_partly {
            names.push(name(&element));
        }
    }
    if !wanted.is_qlc5() && wanted.show.console_size != found.show.console_size {
        names.push("size of the console".into());
    }
    // Only its pages have one there.
    if wanted.is_qlc5() && wanted.show.console_size != wanted.original.console_size {
        names.push("size of the console".into());
    }
    if wanted.show.grand_master != found.show.grand_master {
        names.push("grand master".into());
    }
    for (&id, widget) in &found.show.console {
        // QLC+ 4 needs a frame around everything.
        let is_around = widget.parent.is_none() && widget.frame().is_some();
        if !is_around && !wanted.show.console.contains_key(&id) {
            names.push(format!("{}, which was not in the show", name(&found.widget(id, widget))));
        }
    }
    names
}

struct Assembly<'a> {
    before: &'a Writer<'a>,
    after: &'a Writer<'a>,
    originals: Originals,
    /// By layer.
    inside: BTreeMap<Option<WidgetId>, Vec<(u32, WidgetId)>>,
}

impl Assembly<'_> {
    /// Everything in a frame. What has no ID is not in the show.
    fn inside_of(&mut self, frame: Option<WidgetId>) -> Vec<(Option<WidgetId>, Element)> {
        let widgets = self.inside.remove(&frame).unwrap_or_default();
        let mut others = BTreeMap::<Option<WidgetId>, Vec<Element>>::new();
        let mut last = None;
        for inside in self.originals.inside.remove(&frame).unwrap_or_default() {
            match inside {
                Inside::Known(id) if widgets.iter().any(|(_, known)| *known == id) => {
                    last = Some(id);
                }
                Inside::Known(_) => {}
                Inside::Other(element) => others.entry(last).or_default().push(element),
            }
        }
        let mut all = Vec::new();
        let mut add_others = |all: &mut Vec<_>, after| {
            all.extend(others.remove(&after).into_iter().flatten().map(|other| (None, other)));
        };
        add_others(&mut all, None);
        for (_, id) in widgets {
            all.push((Some(id), self.widget(id)));
            add_others(&mut all, Some(id));
        }
        all
    }

    fn widget(&mut self, id: WidgetId) -> Element {
        let widget = &self.after.show.console[&id];
        let mut after = self.after.widget(id, widget);
        let mut element =
            match (self.originals.widgets.remove(&id), self.before.show.console.get(&id)) {
                (Some(mut original), Some(old)) if original.name == after.name => {
                    let mut before = self.before.widget(id, old);
                    let left = own_controls(&mut original, &old.kind, &widget.kind);
                    // The chaser that was made of the cues of an old file is written like the others.
                    let has_cues = matches!(old.kind, WidgetKind::CueList(_))
                        && original.child("Function").is_some();
                    let cues: &[&str] = if has_cues { &["Function", "Chaser"] } else { &[] };
                    for name in cues.iter().chain(replaced(&old.kind, &widget.kind)) {
                        // What the original says here was not in use, so it must not come back.
                        for element in [&mut original, &mut before] {
                            element.children.retain(|child| child.name != *name);
                        }
                    }
                    merge(&mut original, &before, &after);
                    original.children.extend(left);
                    original
                }
                _ => std::mem::take(&mut after),
            };
        // Without its number it could get another one, and with it the state of another widget.
        if self.before.show.console != self.after.show.console {
            element.set("ID", id.0);
        }
        let end = element.children.len();
        let place = self.originals.places.get(&Some(id)).map_or(end, |place| end.min(*place));
        let inside = self.inside_of(Some(id));
        element.children.splice(place..place, inside.into_iter().map(|(_, inside)| inside));
        element
    }
}

/// Takes the buttons of a matrix widget out that QLCrs cannot read, so that they survive an edit of the others.
/// They come last, because the others get new numbers.
fn own_controls(original: &mut Element, before: &WidgetKind, after: &WidgetKind) -> Vec<Element> {
    let (WidgetKind::Matrix(before), WidgetKind::Matrix(after)) = (before, after) else {
        return Vec::new();
    };
    if before == after {
        return Vec::new();
    }
    let controls = original.children.extract_if(.., |child| child.name == "Control");
    let controls = controls.filter(|control| {
        let text = |name| control.child(name).map_or("", |child| child.text.trim());
        !is_known_matrix_control(text("Type"), text("Resource"))
    });
    let first = FIRST_MATRIX_CONTROL + after.controls.len() as u32;
    (first..).zip(controls).map(|(id, control)| control.with("ID", id)).collect()
}

/// The elements that mean something else after the edit.
fn replaced(before: &WidgetKind, after: &WidgetKind) -> &'static [&'static str] {
    match (before, after) {
        (WidgetKind::Slider(before), WidgetKind::Slider(after))
            if std::mem::discriminant(&before.drives) != std::mem::discriminant(&after.drives) =>
        {
            &["SliderMode", "Level", "Playback", "Reset", "Adjust", "Flash"]
        }
        // Old files of QLC+ 5 have "Playback" like QLC+ 4, and newer ones "Adjust" and "Flash".
        (WidgetKind::Slider(before), WidgetKind::Slider(after))
            if before.drives != after.drives
                && matches!(after.drives, SliderDrives::Function { .. }) =>
        {
            &["SliderMode", "Playback", "Adjust", "Flash"]
        }
        (WidgetKind::Button(before), WidgetKind::Button(after))
            if std::mem::discriminant(&before.action) != std::mem::discriminant(&after.action) =>
        {
            &["Function", "Action", "Intensity"]
        }
        // Old files have other elements for the same.
        (WidgetKind::SpeedDial(before), WidgetKind::SpeedDial(after)) if before != after => {
            &["Visibility", "Function", "Preset", "Infinite", "InfiniteKey"]
        }
        (WidgetKind::CueList(before), WidgetKind::CueList(after)) if before != after => {
            &["Key", "Next"]
        }
        (WidgetKind::Clock(before), WidgetKind::Clock(after)) if before != after => &["Schedule"],
        // QLC+ 5 has another element for all of them.
        (WidgetKind::AudioTriggers(before), WidgetKind::AudioTriggers(after))
            if before != after =>
        {
            &["VolumeBar", "SpectrumBar", "Bar", "Input", "Key", "Volume"]
        }
        (WidgetKind::Matrix(before), WidgetKind::Matrix(after)) if before != after => {
            &["Visibility", "Control"]
        }
        (WidgetKind::XyPad(before), WidgetKind::XyPad(after)) if before != after => {
            &["Position", "Window", "Fixture", "Preset"]
        }
        _ => &[],
    }
}

impl Writer<'_> {
    /// Without the widgets inside.
    fn widget(&self, id: WidgetId, widget: &Widget) -> Element {
        let name = match &widget.kind {
            WidgetKind::Frame(Frame { solo: None, .. }) => "Frame",
            WidgetKind::Frame(_) => "SoloFrame",
            WidgetKind::Button(_) => "Button",
            WidgetKind::Slider(_) => "Slider",
            WidgetKind::SpeedDial(_) => "SpeedDial",
            WidgetKind::CueList(_) => "CueList",
            WidgetKind::XyPad(_) => "XYPad",
            WidgetKind::Clock(_) => "Clock",
            WidgetKind::AudioTriggers(_) => "AudioTriggers",
            WidgetKind::Matrix(_) => "Matrix",
            WidgetKind::Label => "Label",
        };
        let mut element = Element::new(name).with("Caption", &widget.caption).with("ID", id.0);
        if widget.page != 0 {
            element.set("Page", widget.page);
        }
        match &widget.kind {
            WidgetKind::Frame(frame) => {
                element.children.push(style(&widget.style));
                if widget.parent.is_some() || widget.area != Area::default() {
                    element.children.push(area(widget.area));
                    self.frame(&mut element, widget, frame);
                }
            }
            WidgetKind::Label => {
                element.children.extend([area(widget.area), style(&widget.style)]);
            }
            WidgetKind::Button(button) => {
                element.set("Icon", button.icon.as_deref().unwrap_or_default());
                element.children.extend([area(widget.area), style(&widget.style)]);
                self.button(&mut element, widget, button);
            }
            WidgetKind::Slider(slider) => {
                element.set("WidgetStyle", if slider.knob { "Knob" } else { "Slider" });
                element.set("InvertedAppearance", slider.inverted);
                if slider.catch {
                    element.set("CatchValues", "true");
                }
                element.children.extend([area(widget.area), style(&widget.style)]);
                self.slider(&mut element, widget, slider);
            }
            WidgetKind::SpeedDial(dial) => {
                element.children.extend([area(widget.area), style(&widget.style)]);
                self.speed_dial(&mut element, widget, dial);
            }
            WidgetKind::Clock(clock) => {
                self.clock(&mut element, widget, clock);
            }
            WidgetKind::AudioTriggers(triggers) => {
                element.set("BarsNumber", triggers.bands);
                element.children.extend([area(widget.area), style(&widget.style)]);
                self.audio_triggers(&mut element, widget, triggers);
            }
            WidgetKind::Matrix(matrix) => {
                element.children.extend([area(widget.area), style(&widget.style)]);
                self.matrix_widget(&mut element, widget, matrix);
            }
            WidgetKind::XyPad(pad) => {
                element.set("InvertedAppearance", u8::from(pad.inverted));
                element.children.extend([area(widget.area), style(&widget.style)]);
                self.xy_pad(&mut element, widget, pad);
            }
            WidgetKind::CueList(list) => {
                element.children.extend([area(widget.area), style(&widget.style)]);
                self.cue_list(&mut element, widget, list);
            }
        }
        element
    }

    fn button(&self, element: &mut Element, widget: &Widget, button: &Button) {
        let function = widget.function().map_or(NONE, |id| self.ids.function(id));
        element.children.push(Element::new("Function").with("ID", function));
        let action = Element::new("Action");
        let mut level = None;
        element.children.push(match button.action {
            ButtonAction::Toggle { level: own, .. } => {
                level = own;
                action.containing("Toggle")
            }
            ButtonAction::Flash { level: own, force, on_top, .. } => {
                level = own;
                let action = action.with("Override", u8::from(on_top));
                action.with("ForceLTP", u8::from(force)).containing("Flash")
            }
            ButtonAction::Blackout => action.containing("Blackout"),
            ButtonAction::StopAll { fade_out: 0 } => action.containing("StopAll"),
            ButtonAction::StopAll { fade_out } => {
                action.with("FadeOut", fade_out).containing("StopAll")
            }
        });
        if let Some(key) = &button.trigger.key {
            element.field("Key", key);
        }
        let adjust = if level.is_some() { "True" } else { "False" };
        let intensity = Element::new("Intensity").with("Adjust", adjust);
        element.children.push(intensity.containing(level.unwrap_or(100)));
        element.children.extend(input(widget, &button.trigger));
    }

    fn slider(&self, element: &mut Element, widget: &Widget, slider: &Slider) {
        element.children.extend(input(widget, &slider.trigger));
        if let Some(key) = &slider.trigger.key {
            element.field("Key", key);
        }
        let display = if slider.percent { "Percentage" } else { "Exact" };
        let mode = Element::new("SliderMode").with("ValueDisplayStyle", display);
        let level = |low, high, value| {
            Element::new("Level").with("LowLimit", low).with("HighLimit", high).with("Value", value)
        };
        let mut playback = Element::new("Playback");
        match &slider.drives {
            SliderDrives::Level(settings) => {
                let mode = mode.with("ClickAndGoType", self.click_and_go(settings));
                let mode = mode.with("Monitor", settings.follows.is_some());
                element.children.push(mode.containing("Level"));
                if let Some(reset) = &settings.follows {
                    element.children.push(trigger("Reset", widget, reset));
                }
                let mut level = level(settings.low, settings.high, settings.value);
                for (fixture, channel) in &settings.channels {
                    let fixture =
                        Element::new("Channel").with("Fixture", self.ids.fixture(*fixture));
                    level.children.push(fixture.containing(channel));
                }
                element.children.push(level);
                playback.field("Function", NONE);
            }
            SliderDrives::Function { function, flash } if self.is_qlc5() => {
                let mode = mode.with("ClickAndGoType", "None").containing("Adjust");
                element.children.extend([mode, level(0, 255, 0)]);
                element.children.extend(function.map(|id| {
                    let adjust = Element::new("Adjust").with("Attribute", 0);
                    adjust.with("Function", self.ids.function(id))
                }));
                let flash = flash.as_ref().map(|flash| trigger("Flash", widget, flash));
                element.children.extend(flash);
                return;
            }
            SliderDrives::GrandMaster => {
                let mode = mode.with("ClickAndGoType", "None").containing("GrandMaster");
                element.children.extend([mode, level(0, 255, 255)]);
                return;
            }
            SliderDrives::Function { function, flash } => {
                let mode = mode.with("ClickAndGoType", "None").containing("Playback");
                element.children.extend([mode, level(0, 255, 0)]);
                playback.field("Function", function.map_or(NONE, |id| self.ids.function(id)));
                playback
                    .children
                    .extend(flash.as_ref().map(|flash| trigger("Flash", widget, flash)));
            }
            SliderDrives::Submaster { value } => {
                let mode = mode.with("ClickAndGoType", "None").containing("Submaster");
                element.children.extend([mode, level(0, 255, *value)]);
                playback.field("Function", NONE);
            }
        }
        element.children.push(playback);
    }

    fn speed_dial(&self, element: &mut Element, widget: &Widget, dial: &SpeedDial) {
        let seen = DIAL_PARTS.iter().filter(|(_, part)| dial.parts.contains(part));
        let mut seen = seen.fold(0, |seen, (bit, _)| seen | bit);
        if self.is_qlc5() {
            seen = seen & 0x7f | seen >> 16 << 7;
        }
        element.field("Visibility", seen);
        let fader = Element::new("AbsoluteValue").with("Minimum", dial.range.0);
        let mut fader = fader.with("Maximum", dial.range.1);
        fader.children.extend(input(widget, &dial.fader));
        element.children.push(fader);
        if dial.resets_factor {
            element.field("ResetFactorOnDialChange", "True");
        }
        element.field("Time", dial.time);
        for (name, key, trigger) in [
            ("Tap", "Key", &dial.tap),
            ("Mult", "MultKey", &dial.double),
            ("Div", "DivKey", &dial.halve),
            ("MultDivReset", "MultDivResetKey", &dial.reset),
            ("Apply", "ApplyKey", &dial.apply),
        ] {
            if let Some(input) = input(widget, trigger) {
                element.children.push(Element { children: vec![input], ..Element::new(name) });
            }
            if let Some(text) = &trigger.key {
                element.field(key, text);
            }
        }
        // The first one is for times that are left alone.
        let factor = |factor: Option<u32>| match factor {
            None => 0,
            Some(factor) => DIAL_FACTORS
                .iter()
                .skip(1)
                .position(|known| *known == factor)
                .map_or(6, |at| at + 1),
        };
        for entry in &dial.functions {
            let function = Element::new("Function").with("FadeIn", factor(entry.fade_in));
            let function = function.with("FadeOut", factor(entry.fade_out));
            let function = function.with("Duration", factor(entry.duration));
            element.children.push(function.containing(self.ids.function(entry.function)));
        }
        for (preset, id) in dial.presets.iter().zip(FIRST_PRESET..) {
            let mut own = Element::new("Preset").with("ID", id);
            own.field("Name", &preset.name);
            // Endless is -2.
            own.field("Value", preset.time.cast_signed());
            own.children.extend(input(widget, &preset.trigger));
            if let Some(key) = &preset.trigger.key {
                own.field("Key", key);
            }
            element.children.push(own);
        }
    }

    fn matrix_widget(&self, element: &mut Element, widget: &Widget, matrix: &MatrixWidget) {
        let function = matrix.function.map_or(NONE, |id| self.ids.function(id));
        let function = Element::new("Function").with("ID", function);
        element.children.push(function.with("InstantApply", "true"));
        let bits = MatrixPart::all().enumerate();
        let bits = bits.filter(|(_, part)| matrix.parts.contains(part)).map(|(bit, _)| 1 << bit);
        element.field("Visibility", bits.sum::<u32>());
        element.children.extend(input(widget, &matrix.fader));
        for (id, control) in (FIRST_MATRIX_CONTROL..).zip(&matrix.controls) {
            let mut own = Element::new("Control").with("ID", id);
            match &control.sets {
                MatrixSetting::Colour(index, Some(colour)) => {
                    own.field("Type", format!("Color{}", index + 1));
                    own.field("Color", format!("#{colour:06x}"));
                }
                MatrixSetting::Colour(index, None) => {
                    own.field("Type", format!("ResetColor{}", index + 1));
                    own.field("Resource", "");
                }
                MatrixSetting::Knob(index, part) => {
                    own.field("Type", format!("Color{}Knob", index + 1));
                    let colour = match part {
                        Primary::Red => "#ff0000",
                        Primary::Green => "#00ff00",
                        Primary::Blue => "#0000ff",
                    };
                    own.field("Color", colour);
                }
                MatrixSetting::Pattern(pattern, properties) => {
                    let (kind, resource) = match pattern {
                        PatternRef::Plain => ("Animation", "Plain Color"),
                        PatternRef::Script(name) => ("Animation", name.as_str()),
                        PatternRef::Sound => ("Animation", "Audio Spectrum"),
                        // Always runs from right to left in the font of the system.
                        PatternRef::Text(text) => ("Text", text.text.as_str()),
                        // QLC+ has no place for the file.
                        PatternRef::Picture(_) => ("Animation", "Image"),
                    };
                    own.field("Type", kind);
                    own.field("Resource", resource);
                    for (name, value) in properties {
                        let property = Element::new("Property").with("Name", name);
                        own.children.push(property.containing(value));
                    }
                }
            }
            own.children.extend(input(widget, &control.trigger));
            if let Some(key) = &control.trigger.key {
                own.field("Key", key);
            }
            element.children.push(own);
        }
    }

    fn xy_pad(&self, element: &mut Element, widget: &Widget, pad: &XyPad) {
        for head in &pad.heads {
            let fixture = Element::new("Fixture").with("ID", self.ids.fixture(head.fixture));
            let mut fixture = fixture.with("Head", head.head);
            for (id, PadAxis { low, high, reverse }) in [("X", head.x), ("Y", head.y)] {
                let axis = Element::new("Axis").with("ID", id).with("LowLimit", low);
                let axis = axis.with("HighLimit", high);
                fixture.children.push(axis.with("Reverse", if reverse { "True" } else { "False" }));
            }
            element.children.push(fixture);
        }
        if pad.range != PadRange::default() {
            let PadRange { x, y } = pad.range;
            let window = Element::new("Window").with("hMin", x.0).with("hMax", x.1);
            element.children.push(window.with("vMin", y.0).with("vMax", y.1));
        }
        for (name, source, position) in
            [("Pan", &pad.pan, pad.position.x), ("Tilt", &pad.tilt, pad.position.y)]
        {
            let part = trigger(name, widget, source);
            // QLC+ 4 cannot read fractions here.
            element.children.push(if self.is_qlc5() {
                part.with("Position", position as f32)
            } else {
                part.with("Position", position as u32)
            });
        }
        for (name, source) in [
            ("PanFine", &pad.pan_fine),
            ("TiltFine", &pad.tilt_fine),
            ("Width", &pad.width),
            ("Height", &pad.height),
        ] {
            if *source != Trigger::default() {
                element.children.push(trigger(name, widget, source));
            }
        }
        for (preset, id) in pad.presets.iter().zip(FIRST_PRESET..) {
            let mut own = Element::new("Preset").with("ID", id);
            own.field(
                "Type",
                match preset.action {
                    PresetAction::Position(_) => "Position",
                    PresetAction::Effect(_) => "EFX",
                    PresetAction::Scene(_) => "Scene",
                    PresetAction::Heads(_) => "FixtureGroup",
                },
            );
            // QLC+ 4 drops presets without a name.
            own.field("Name", if preset.name.is_empty() { "Preset" } else { &preset.name });
            match &preset.action {
                PresetAction::Position(point) => {
                    own.field("X", point.x as f32);
                    own.field("Y", point.y as f32);
                }
                PresetAction::Effect(function) | PresetAction::Scene(function) => {
                    own.field("FuncID", function.map_or(NONE, |id| self.ids.function(id)));
                }
                PresetAction::Heads(heads) => {
                    for (fixture, head) in heads {
                        let fixture =
                            Element::new("Fixture").with("ID", self.ids.fixture(*fixture));
                        own.children.push(fixture.with("Head", head));
                    }
                }
            }
            own.children.extend(input(widget, &preset.trigger));
            if let Some(key) = &preset.trigger.key {
                own.field("Key", key);
            }
            element.children.push(own);
        }
    }

    fn clock(&self, element: &mut Element, widget: &Widget, clock: &Clock) {
        let time = |time: u32| format!("{:02}:{:02}:{:02}", time / 3600, time / 60 % 60, time % 60);
        // QLC+ 4 ignores what it does not know.
        let can_start = self.is_qlc5() || clock.kind == ClockKind::TimeOfDay;
        if self.is_qlc5() || clock.enabled != can_start {
            element.set("Enable", if clock.enabled { "True" } else { "False" });
        }
        element.set(
            "Type",
            match clock.kind {
                ClockKind::TimeOfDay => "Clock",
                ClockKind::Stopwatch => "Stopwatch",
                ClockKind::Countdown(_) => "Countdown",
            },
        );
        if let ClockKind::Countdown(from) = clock.kind {
            // QLC+ 5 only knows times of a day there, and reads the others as well without it.
            if self.is_qlc5() && from < 24 * 3600 {
                element.set("Time", time(from));
            } else {
                element.set("Hours", from / 3600);
                element.set("Minutes", from / 60 % 60);
                element.set("Seconds", from % 60);
            }
        }
        element.children.extend([area(widget.area), style(&widget.style)]);
        for entry in &clock.entries {
            let schedule =
                Element::new("Schedule").with("Function", self.ids.function(entry.function));
            let start = if self.is_qlc5() { "StartTime" } else { "Time" };
            let mut schedule = schedule.with(start, time(entry.start));
            if let Some(stop) = entry.stop {
                schedule.set("StopTime", time(stop));
            }
            let days = entry.days.iter().enumerate();
            let days = days.fold(0, |flags, (day, is_on)| flags | u32::from(*is_on) << day);
            let flags = days | if entry.repeats { REPEATS } else { 0 };
            if flags != 0 {
                schedule.set("WeekFlags", flags);
            }
            element.children.push(schedule);
        }
        for (name, source) in [("PlayPause", &clock.play), ("Reset", &clock.reset)] {
            if clock.kind != ClockKind::TimeOfDay || *source != Trigger::default() {
                element.children.push(trigger(name, widget, source));
            }
        }
    }

    fn audio_triggers(&self, element: &mut Element, widget: &Widget, triggers: &AudioTriggers) {
        // Neither version knows the scale of the other one, and both ignore this.
        let native = if self.is_qlc5() { BandScale::Decibels } else { BandScale::Linear };
        if triggers.scale != native {
            element.set(
                "Scale",
                match triggers.scale {
                    BandScale::Linear => "Linear",
                    BandScale::Decibels => "Decibels",
                },
            );
        }
        if let Some(key) = &triggers.toggle.key {
            element.field("Key", key);
        }
        let toggle = input(widget, &triggers.toggle);
        if self.is_qlc5() {
            element.children.extend(toggle.map(|toggle| toggle.with("ID", 0)));
            let volume = input(widget, &triggers.volume);
            element.children.extend(volume.map(|volume| volume.with("ID", 1)));
        } else {
            element.children.extend(toggle);
            // QLC+ 4 has none, and would take the input for the one above.
            if triggers.volume != Trigger::default() {
                element.children.push(trigger("Volume", widget, &triggers.volume));
            }
        }
        for (&number, bar) in &triggers.bars {
            let (name, index) = match number.checked_sub(1) {
                _ if self.is_qlc5() => ("Bar", number.into()),
                None => ("VolumeBar", VOLUME_BAR),
                Some(band) => ("SpectrumBar", band.into()),
            };
            let kind = match bar.drives {
                BarDrives::Channels(_) => 1,
                BarDrives::Function(_) => 2,
                BarDrives::Widget(_) => 3,
            };
            let mut own = Element::new(name);
            if !self.is_qlc5() || !bar.name.is_empty() {
                own.set("Name", &bar.name);
            }
            own.set("Type", kind);
            own.set("MinThreshold", bar.low);
            own.set("MaxThreshold", bar.high);
            own.set("Divisor", bar.divisor);
            own.set("Index", index);
            match &bar.drives {
                BarDrives::Channels(channels) if !channels.is_empty() => {
                    let channels = channels.iter().map(|(fixture, channel)| {
                        format!("{},{channel}", self.ids.fixture(*fixture))
                    });
                    own.field("DMXChannels", Vec::from_iter(channels).join(","));
                }
                BarDrives::Function(Some(function)) => {
                    own.set("FunctionID", self.ids.function(*function));
                }
                BarDrives::Widget(Some(widget)) => own.set("WidgetID", widget.0),
                _ => {}
            }
            element.children.push(own);
        }
    }

    fn cue_list(&self, element: &mut Element, widget: &Widget, list: &CueList) {
        element.field("Chaser", list.function.map_or(NONE, |id| self.ids.function(id)));
        if list.buttons == PlayButtons::PlayStop {
            element.field("PlaybackLayout", 1);
        }
        let skip = match list.skip {
            SkipWhenStopped::PlayFirst => 0,
            SkipWhenStopped::PlayNext => 1,
            SkipWhenStopped::Select => 2,
            SkipWhenStopped::Nothing => 3,
        };
        element.field("NextPrevBehavior", skip);
        for (name, source) in [
            ("Next", &list.next),
            ("Previous", &list.previous),
            ("Playback", &list.play),
            ("Stop", &list.stop),
        ] {
            element.children.push(trigger(name, widget, source));
        }
        match list.side_fader {
            SideFader::None => {}
            SideFader::Crossfade => element.field("SlidersMode", "Crossfade"),
            SideFader::Steps => element.field("SlidersMode", "Steps"),
        }
        if list.fader != Trigger::default() {
            element.children.push(trigger("CrossLeft", widget, &list.fader));
        }
    }

    fn click_and_go(&self, level: &Level) -> &'static str {
        match level.colour {
            ClickAndGo::Nothing => "None",
            ClickAndGo::Rgb => "RGB",
            ClickAndGo::Cmy => "CMY",
            ClickAndGo::Preset => "Preset",
            ClickAndGo::Single => {
                let colour = level.channels.iter().find_map(|(fixture, channel)| {
                    let channels = self.show.channels(self.show.fixtures.get(fixture)?)?;
                    channels.get(usize::from(*channel))?.colour
                });
                match colour {
                    Some(Colour::Red) => "Red",
                    Some(Colour::Green) => "Green",
                    Some(Colour::Blue) => "Blue",
                    Some(Colour::Cyan) => "Cyan",
                    Some(Colour::Magenta) => "Magenta",
                    Some(Colour::Yellow) => "Yellow",
                    Some(Colour::Amber) => "Amber",
                    Some(Colour::Uv) => "UV",
                    Some(Colour::Lime) => "Lime",
                    Some(Colour::Indigo) => "Indigo",
                    Some(Colour::White) | None => "White",
                }
            }
        }
    }

    fn frame(&self, element: &mut Element, widget: &Widget, frame: &Frame) {
        let flag = |on| if on { "True" } else { "False" };
        element.field("AllowChildren", flag(frame.allows_widgets));
        element.field("AllowResize", flag(frame.allows_resizing));
        element.field("ShowHeader", flag(frame.show_header));
        element.field("ShowEnableButton", flag(frame.show_enable_button));
        if let Some(solo) = frame.solo {
            element.field("Mixing", flag(solo.mixing));
            if self.is_qlc5() {
                element.field("ExcludeMonitored", flag(solo.elsewhere != Elsewhere::Stops));
            }
        }
        element.field("Collapsed", flag(frame.collapsed));
        element.field("Disabled", flag(!frame.enabled));
        let optional = |name, source: &Trigger| {
            (*source != Trigger::default()).then(|| trigger(name, widget, source))
        };
        element.children.extend(optional("Enable", &frame.enable));
        let Some(pages) = &frame.pages else { return };
        let multipage = Element::new("Multipage").with("PagesNum", pages.pages.len());
        element.children.push(multipage.with("CurrentPage", pages.first));
        element.children.extend(optional("Next", &pages.next));
        element.children.extend(optional("Previous", &pages.previous));
        for (number, page) in pages.pages.iter().enumerate() {
            let mut shortcut = trigger("Shortcut", widget, &page.open);
            shortcut.set("Page", number);
            shortcut.set("Name", &page.name);
            element.children.push(shortcut);
        }
        element.field("PagesLoop", flag(pages.wrap));
    }
}

fn area(Area { x, y, width, height }: Area) -> Element {
    let state = Element::new("WindowState").with("Visible", "True").with("X", x).with("Y", y);
    state.with("Width", width).with("Height", height)
}

fn style(style: &Style) -> Element {
    // The first byte is the opacity.
    let colour = |colour: Option<u32>| {
        colour.map_or("Default".to_owned(), |colour| (0xff00_0000 | colour).to_string())
    };
    let mut element = Element::new("Appearance");
    element.field(
        "FrameStyle",
        match style.border {
            Border::None => "None",
            Border::Sunken => "Sunken",
            Border::Raised => "Raised",
        },
    );
    element.field("ForegroundColor", colour(style.foreground));
    element.field("BackgroundColor", colour(style.background));
    element.field("BackgroundImage", style.picture.as_deref().unwrap_or("None"));
    element.field("Font", style.font.as_deref().unwrap_or("Default"));
    element
}

fn trigger(name: &str, widget: &Widget, trigger: &Trigger) -> Element {
    let mut element = Element::new(name);
    if let Some(key) = &trigger.key {
        element.field("Key", key);
    }
    element.children.extend(input(widget, trigger));
    element
}

fn input(widget: &Widget, trigger: &Trigger) -> Option<Element> {
    let Control { universe, channel, feedback } = trigger.control?;
    // QLC+ only reacts if the upper half is the page of the widget.
    let channel = u32::from(widget.page) << 16 | channel;
    let mut element = Element::new("Input").with("Universe", universe).with("Channel", channel);
    let signals = [
        ("Lower", feedback.off, 0),
        ("Upper", feedback.on, u8::MAX),
        ("Monitor", feedback.elsewhere, u8::MAX),
    ];
    for (name, Signal { value, .. }, default) in signals {
        if value != default {
            element.set(&format!("{name}Value"), value);
        }
    }
    for (name, Signal { variant, .. }, _) in signals {
        if let Some(variant) = variant {
            element.set(&format!("{name}Params"), variant);
        }
    }
    Some(element)
}
