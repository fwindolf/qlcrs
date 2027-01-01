use std::collections::{BTreeMap, BTreeSet};

use qlcrs_core::{
    Area, AudioBar, AudioTriggers, BandScale, BarDrives, Blend, Border, Button, ButtonAction,
    Chaser, ChaserStep, ClickAndGo, Clock, ClockEntry, ClockKind, ConsoleSize, Control, CueList,
    DialFunction, DialPart, DialPreset, Elsewhere, FOREVER, Feedback, FixtureId, Frame, Function,
    FunctionId, FunctionKind, GrandMaster, Level, MATRIX_COLOURS, MOST_BANDS, MatrixControl,
    MatrixPart, MatrixSetting, MatrixText, MatrixWidget, PadAxis, PadHead, PadPoint, PadPreset,
    PadRange, Page, Pages, PatternRef, PlayButtons, PresetAction, Primary, Show, SideFader, Signal,
    SkipWhenStopped, Slider, SliderDrives, Solo, Speed, SpeedDial, SpeedSource, Style, Tempo,
    Timing, Trigger, Widget, WidgetId, WidgetKind, XyPad,
};
use roxmltree::Node;

use crate::library::Library;
use crate::project::{Import, Skipped};
use crate::write::Part;
use crate::xml::{child, child_text, elements, number, text};

/// QLC+ 4 has one frame around everything, and QLC+ 5 has one for each page of the console.
pub(crate) fn read_console(
    import: &mut Import,
    library: &Library,
    node: Node,
    skip: &mut impl FnMut(String),
) {
    let ids = node.descendants().filter(is_widget).filter_map(id_of).collect();
    let root = node.document().root_element();
    let version = child(root, "Creator").and_then(|node| child_text(node, "Version"));
    let major = version.and_then(|version| version.trim().split('.').next()?.parse().ok());
    let is_qlc5 = major.is_some_and(|major: u32| major >= 5);
    let mut reader = Reader { ids, next: 0, import, library, skip, is_qlc5 };
    for node in elements(node) {
        match node.tag_name().name() {
            "Properties" => {
                if let Some(size) = child(node, "Size") {
                    let side =
                        |name| size.attribute(name).and_then(|side| side.trim().parse().ok());
                    if let (Some(width), Some(height)) = (side("Width"), side("Height")) {
                        let show = &mut reader.import.show;
                        if !is_qlc5 {
                            show.console_size = ConsoleSize { width, height };
                        } else if let Some(page) = first_page(show) {
                            (page.area.width, page.area.height) = (width, height);
                        }
                    }
                }
                if let Some(master) = child(node, "GrandMaster") {
                    reader.import.show.grand_master = read_grand_master(master);
                }
            }
            _ => reader.read_widget(node, None),
        }
    }
}

struct Reader<'a, F> {
    import: &'a mut Import,
    library: &'a Library,
    skip: &'a mut F,
    /// All IDs in the file.
    ids: BTreeSet<u32>,
    /// Where to look for a free ID.
    next: u32,
    /// QLC+ 5 uses other numbers in some places.
    is_qlc5: bool,
}

/// QLC+ 5 takes the size of the console from older files for its first page.
fn first_page(show: &mut Show) -> Option<&mut Widget> {
    let pages = show.console.values_mut().filter(|widget| widget.parent.is_none());
    pages.min_by_key(|page| page.layer)
}

fn is_widget(node: &Node) -> bool {
    child(*node, "WindowState").is_some()
}

fn id_of(node: Node) -> Option<u32> {
    // The highest number stands for none in QLC+.
    node.attribute("ID")?.trim().parse().ok().filter(|&id| id != u32::MAX)
}

fn is_true(node: Node, name: &str) -> bool {
    child_text(node, name) == Some("True")
}

impl<F: FnMut(String)> Reader<'_, F> {
    fn read_widget(&mut self, node: Node, parent: Option<WidgetId>) {
        let kind = match node.tag_name().name() {
            "Frame" | "SoloFrame" => WidgetKind::Frame(read_frame(node, self.is_qlc5)),
            "Button" => WidgetKind::Button(self.read_button(node)),
            "Slider" => WidgetKind::Slider(self.read_slider(node)),
            "SpeedDial" => WidgetKind::SpeedDial(self.read_speed_dial(node)),
            "CueList" => WidgetKind::CueList(self.read_cue_list(node)),
            "XYPad" => WidgetKind::XyPad(self.read_xy_pad(node)),
            "Clock" => WidgetKind::Clock(self.read_clock(node)),
            "AudioTriggers" => WidgetKind::AudioTriggers(self.read_audio_triggers(node)),
            "Matrix" => WidgetKind::Matrix(self.read_matrix(node)),
            "Label" => WidgetKind::Label,
            name => return (self.skip)(format!("VirtualConsole/{name}")),
        };
        let is_taken = |id: &u32| self.import.show.console.contains_key(&WidgetId(*id));
        let id = WidgetId(id_of(node).filter(|id| !is_taken(id)).unwrap_or_else(|| self.free_id()));
        for name in ["PIN", "Detached"] {
            if child(node, name).is_some() {
                (self.skip)(format!("VirtualConsole/{}/{name}", node.tag_name().name()));
            }
        }
        let widget = Widget {
            parent,
            page: node.attribute("Page").map_or(0, number) as u16,
            // QLC+ draws them in the order of the file.
            layer: self.import.show.console.len() as u32,
            caption: node.attribute("Caption").unwrap_or_default().into(),
            area: read_area(node),
            style: read_style(node, &kind),
            kind,
        };
        let is_frame = widget.frame().is_some();
        self.import.show.console.insert(id, widget);
        self.import.parts.insert(node.id(), Part::Widget(id));
        if is_frame {
            for node in elements(node).filter(is_widget) {
                self.read_widget(node, Some(id));
            }
        }
    }

    fn free_id(&mut self) -> u32 {
        // A file has far fewer widgets than there are numbers.
        while !self.ids.insert(self.next) {
            self.next += 1;
        }
        self.next
    }

    fn function(&mut self, widget: Node, id: &str) -> Option<FunctionId> {
        let id = id.trim().parse().ok().filter(|&id| id != u32::MAX)?;
        let id = FunctionId(id);
        if !self.import.show.functions.contains_key(&id) {
            let widget = name_of(widget);
            self.import.skipped.push(Skipped::WidgetFunction { widget, id });
            return None;
        }
        Some(id)
    }

    fn read_button(&mut self, node: Node) -> Button {
        let function = child(node, "Function").and_then(|node| node.attribute("ID"));
        let function = function.and_then(|id| self.function(node, id));
        let level = child(node, "Intensity")
            .filter(|node| node.attribute("Adjust") == Some("True"))
            .map(|node| number(text(node)).min(100) as u8);
        let action = child(node, "Action");
        let is_set = |name| action.and_then(|node| node.attribute(name)).map(number) == Some(1);
        Button {
            action: match action.map(text) {
                Some("Flash") => ButtonAction::Flash {
                    function,
                    level,
                    force: is_set("ForceLTP"),
                    on_top: is_set("Override"),
                },
                Some("Blackout") => ButtonAction::Blackout,
                Some("StopAll") => {
                    let fade_out = action.and_then(|node| node.attribute("FadeOut"));
                    ButtonAction::StopAll { fade_out: fade_out.map_or(0, number) }
                }
                _ => ButtonAction::Toggle { function, level },
            },
            trigger: read_trigger(node),
            icon: node.attribute("Icon").filter(|icon| !icon.is_empty()).map(Into::into),
        }
    }

    fn read_speed_dial(&mut self, node: Node) -> SpeedDial {
        // Old files have the same factors for all functions.
        let types = node.attribute("SpeedTypes").map_or(4, number);
        let factor = |entry: Node, name: &str, type_: u32| {
            let default = if types & type_ != 0 { 6 } else { 0 };
            let index = entry.attribute(name).map_or(default, number) as usize;
            // The first one is for times that are left alone.
            (index > 0).then(|| DIAL_FACTORS.get(index).copied().unwrap_or(0))
        };
        let mut functions = Vec::new();
        for entry in elements(node).filter(|node| node.tag_name().name() == "Function") {
            if let Some(function) = self.function(node, text(entry)) {
                functions.push(DialFunction {
                    function,
                    fade_in: factor(entry, "FadeIn", 1),
                    fade_out: factor(entry, "FadeOut", 2),
                    duration: factor(entry, "Duration", 4),
                });
            }
        }
        if child_text(node, "ControlBPM") == Some("True") {
            (self.skip)("VirtualConsole/SpeedDial/ControlBPM".into());
        }
        let mut presets: Vec<_> = elements(node)
            .filter(|node| node.tag_name().name() == "Preset")
            .map(|node| {
                let time = child_text(node, "Value").map(|value| value.trim().parse().unwrap_or(0));
                let preset = DialPreset {
                    name: child_text(node, "Name").unwrap_or_default().into(),
                    time: dial_time(time.unwrap_or(1000)),
                    trigger: read_trigger(node),
                };
                (node.attribute("ID").map_or(0, number), preset)
            })
            .collect();
        presets.sort_by_key(|(id, _)| *id);
        let mut presets: Vec<_> = presets.into_iter().map(|(_, preset)| preset).collect();
        let seen = child_text(node, "Visibility").map(number);
        // Old files have a checkbox instead of a preset.
        let checkbox = child(node, "Infinite");
        let checkbox_key = child_text(node, "InfiniteKey");
        if presets.is_empty()
            && (checkbox.is_some()
                || checkbox_key.is_some()
                || seen.is_some_and(|seen| !self.is_qlc5 && seen & 0x80 != 0))
        {
            let control = checkbox.map(read_trigger).unwrap_or_default().control;
            let trigger = Trigger { control, key: checkbox_key.map(Into::into) };
            presets.push(DialPreset { name: "∞".into(), time: FOREVER, trigger });
        }
        let mut seen = seen.unwrap_or(0xff);
        if self.is_qlc5 {
            if seen & 1 << 9 != 0 {
                (self.skip)("VirtualConsole/SpeedDial/Beats".into());
            }
            if seen & 1 << 10 != 0 {
                (self.skip)("VirtualConsole/SpeedDial/XPad".into());
            }
            if (6..14).any(|id| read_part(node, id) != Trigger::default()) {
                (self.skip)("VirtualConsole/SpeedDial/Factor".into());
            }
            // The factor and the button for sending the time have other places there.
            seen = seen & 0x7f | (seen >> 7 & 3) << 16;
        }
        let parts = DIAL_PARTS.iter().filter(|(bit, _)| seen & bit != 0).map(|(_, part)| *part);
        let fader = child(node, "AbsoluteValue");
        let limit = |name| fader.and_then(|node| node.attribute(name)).map(number);
        // QLC+ 5 has them all in one list, by number.
        let trigger = |name, id| {
            let part = read_part(node, id);
            let control = child(node, name).map(read_trigger).unwrap_or_default().control;
            let key = if name == "Tap" { "Key".to_owned() } else { format!("{name}Key") };
            let key = child_text(node, &key).filter(|key| !key.is_empty()).map(Into::into);
            Trigger { control: control.or(part.control), key: key.or(part.key) }
        };
        SpeedDial {
            time: child_text(node, "Time").and_then(|time| time.trim().parse().ok()).unwrap_or(0),
            functions,
            presets,
            range: limit("Minimum").zip(limit("Maximum")).unwrap_or((0, 10_000)),
            fader: fader.map(read_trigger).unwrap_or_default(),
            tap: trigger("Tap", 1),
            double: trigger("Mult", 2),
            halve: trigger("Div", 3),
            reset: trigger("MultDivReset", 4),
            apply: trigger("Apply", 5),
            resets_factor: is_true(node, "ResetFactorOnDialChange"),
            parts: parts.collect(),
        }
    }

    fn read_clock(&mut self, node: Node) -> Clock {
        let part = |name| node.attribute(name).map_or(0, number);
        let kind = match node.attribute("Type") {
            Some("Stopwatch") => ClockKind::Stopwatch,
            Some("Countdown") => {
                let time = node.attribute("Time").and_then(read_time);
                ClockKind::Countdown(time.unwrap_or_else(|| {
                    let minutes = part("Hours").saturating_mul(60).saturating_add(part("Minutes"));
                    minutes.saturating_mul(60).saturating_add(part("Seconds"))
                }))
            }
            _ => ClockKind::TimeOfDay,
        };
        let mut entries = Vec::new();
        for entry in elements(node).filter(|node| node.tag_name().name() == "Schedule") {
            let function = entry.attribute("Function").and_then(|id| self.function(node, id));
            let Some(function) = function else { continue };
            let time = |name| entry.attribute(name).and_then(read_time);
            let flags = entry.attribute("WeekFlags").map_or(0, number);
            entries.push(ClockEntry {
                function,
                start: time("Time").or(time("StartTime")).unwrap_or(0),
                // Like in QLC+, midnight is no end.
                stop: time("StopTime").filter(|stop| *stop > 0),
                days: std::array::from_fn(|day| flags & 1 << day != 0),
                repeats: flags & REPEATS != 0,
            });
        }
        // Only the clocks of QLC+ 5 start functions at the end of a countdown.
        let can_start = self.is_qlc5 || kind == ClockKind::TimeOfDay;
        Clock {
            kind,
            enabled: node.attribute("Enable").map_or(can_start, |enabled| enabled != "False"),
            entries,
            play: child(node, "PlayPause").map(read_trigger).unwrap_or_default(),
            reset: child(node, "Reset").map(read_trigger).unwrap_or_default(),
        }
    }

    fn read_audio_triggers(&mut self, node: Node) -> AudioTriggers {
        let bands = node.attribute("BarsNumber").map_or(16, number).min(MOST_BANDS.into()) as u8;
        let mut bars = BTreeMap::new();
        let mut lost = 0;
        for bar in elements(node) {
            let index = bar.attribute("Index").map_or(0, number);
            // QLC+ 5 counts the volume too.
            let index = match bar.tag_name().name() {
                "VolumeBar" => 0,
                "SpectrumBar" => index.saturating_add(1),
                "Bar" if index == VOLUME_BAR => 0,
                "Bar" => index,
                _ => continue,
            };
            let Some(index) = u8::try_from(index).ok().filter(|index| *index <= bands) else {
                continue;
            };
            let id = |name| bar.attribute(name).and_then(|id| id.trim().parse::<u32>().ok());
            let drives = match bar.attribute("Type").map(str::trim) {
                Some("1") => {
                    let channels = child_text(bar, "DMXChannels").unwrap_or_default();
                    let numbers = Vec::from_iter(channels.split(',').map(|id| id.trim().parse()));
                    let show = &self.import.show;
                    let all = numbers.chunks(2).filter(|pair| pair.len() == 2).map(|pair| {
                        let (fixture, channel) =
                            (FixtureId(pair[0].clone().ok()?), pair[1].clone().ok()?);
                        let count = show.channel_count(show.fixtures.get(&fixture)?);
                        let channel = u16::try_from(channel).ok()?;
                        (usize::from(channel) < count).then_some((fixture, channel))
                    });
                    let all = Vec::from_iter(all);
                    lost += all.iter().filter(|channel| channel.is_none()).count();
                    BarDrives::Channels(all.into_iter().flatten().collect())
                }
                Some("2") => {
                    let function = bar.attribute("FunctionID");
                    BarDrives::Function(function.and_then(|id| self.function(node, id)))
                }
                Some("3") => {
                    let is_there = |id: &u32| self.ids.contains(id);
                    BarDrives::Widget(id("WidgetID").filter(is_there).map(WidgetId))
                }
                _ => continue,
            };
            let part = |name| bar.attribute(name).map_or(0, number);
            bars.insert(
                index,
                AudioBar {
                    name: bar.attribute("Name").unwrap_or_default().into(),
                    low: part("MinThreshold").min(255) as u8,
                    high: part("MaxThreshold").min(255) as u8,
                    divisor: part("Divisor").clamp(1, u16::MAX.into()) as u16,
                    drives,
                },
            );
        }
        if lost > 0 {
            let widget = name_of(node);
            self.import.skipped.push(Skipped::WidgetChannels { widget, count: lost });
        }
        let scale = match node.attribute("Scale") {
            Some("Linear") => BandScale::Linear,
            Some("Decibels") => BandScale::Decibels,
            _ if self.is_qlc5 => BandScale::Decibels,
            _ => BandScale::Linear,
        };
        let is_numbered = elements(node)
            .any(|node| node.tag_name().name() == "Input" && node.attribute("ID").is_some());
        let (own, toggle) = (read_trigger(node), read_part(node, 0));
        AudioTriggers {
            bands,
            scale,
            toggle: if is_numbered {
                Trigger { key: toggle.key.or(own.key), ..toggle }
            } else {
                own
            },
            volume: child(node, "Volume").map_or_else(|| read_part(node, 1), read_trigger),
            bars,
        }
    }

    fn read_cue_list(&mut self, node: Node) -> CueList {
        let function = child_text(node, "Chaser").and_then(|id| self.function(node, id));
        let has_steps = |id: &FunctionId| {
            let kind = &self.import.show.functions[id].kind;
            matches!(kind, FunctionKind::Chaser(_) | FunctionKind::Sequence(_))
        };
        // QLC+ 5 has them all in one list, by number.
        let trigger = |name, id| {
            let (own, part) =
                (child(node, name).map(read_trigger).unwrap_or_default(), read_part(node, id));
            Trigger { control: own.control.or(part.control), key: own.key.or(part.key) }
        };
        let mut list = CueList {
            function: function.filter(has_steps),
            buttons: match child_text(node, "PlaybackLayout").map(number) {
                Some(1) => PlayButtons::PlayStop,
                _ => PlayButtons::PlayPause,
            },
            skip: match child_text(node, "NextPrevBehavior").map(number) {
                Some(1) => SkipWhenStopped::PlayNext,
                Some(2) => SkipWhenStopped::Select,
                Some(3) => SkipWhenStopped::Nothing,
                _ => SkipWhenStopped::PlayFirst,
            },
            side_fader: match child_text(node, "SlidersMode") {
                Some("Crossfade") => SideFader::Crossfade,
                Some("Steps") => SideFader::Steps,
                _ => SideFader::None,
            },
            next: trigger("Next", 0),
            previous: trigger("Previous", 1),
            play: trigger("Playback", 2),
            stop: trigger("Stop", 3),
            fader: trigger("CrossLeft", 4),
        };
        // Old files have a key for the next cue, and the functions of the cues instead of a chaser.
        if let Some(key) = child_text(node, "Key").filter(|key| !key.is_empty()) {
            list.next.key.get_or_insert_with(|| key.into());
        }
        let steps = elements(node).filter(|node| node.tag_name().name() == "Function");
        let steps: Vec<_> = steps.filter_map(|step| self.function(node, text(step))).collect();
        if !steps.is_empty() {
            list.function = Some(self.add_chaser(node, steps));
        }
        list
    }

    /// Each step lasts until somebody goes on. QLC+ means to do the same, but its steps have no
    /// duration at all.
    fn add_chaser(&mut self, widget: Node, functions: Vec<FunctionId>) -> FunctionId {
        let steps = functions
            .into_iter()
            .map(|function| ChaserStep { function, speed: Speed::default(), note: String::new() })
            .collect();
        let timing = Timing { duration: SpeedSource::Common, ..Timing::default() };
        let all = &mut self.import.show.functions;
        let id = FunctionId(all.last_key_value().map_or(0, |(id, _)| id.0.saturating_add(1)));
        all.insert(
            id,
            Function {
                name: widget.attribute("Caption").unwrap_or_default().into(),
                folder: String::new(),
                hidden: false,
                speed: Speed { duration: FOREVER, ..Speed::default() },
                tempo: Tempo::Time,
                blend: Blend::Normal,
                kind: FunctionKind::Chaser(Chaser { steps, timing }),
            },
        );
        id
    }

    fn read_xy_pad(&mut self, node: Node) -> XyPad {
        let set = |name| node.attribute(name).is_some_and(|value| value != "0");
        if set("FloorControl") {
            (self.skip)("VirtualConsole/XYPad/FloorControl".into());
        }
        let named =
            |name: &'static str| elements(node).filter(move |node| node.tag_name().name() == name);
        if named("FloorPosition").any(|node| elements(node).next().is_some()) {
            (self.skip)("VirtualConsole/XYPad/FloorPosition".into());
        }
        if named("Group").next().is_some() {
            (self.skip)("VirtualConsole/XYPad/Group".into());
        }
        let mut heads: Vec<PadHead> = Vec::new();
        let mut count = 0;
        for node in named("Fixture") {
            let Some((fixture, head)) = self.read_head(node) else {
                count += 1;
                continue;
            };
            // QLC+ only takes the first one too.
            if heads.iter().any(|known| (known.fixture, known.head) == (fixture, head)) {
                continue;
            }
            let axis = |id| {
                let axis = elements(node).filter(|node| node.attribute("ID") == Some(id)).last();
                axis.map(read_axis).unwrap_or_default()
            };
            heads.push(PadHead { fixture, head, x: axis("X"), y: axis("Y") });
        }
        let mut presets: Vec<_> = named("Preset")
            .map(|preset| {
                let function = child_text(preset, "FuncID").and_then(|id| self.function(node, id));
                let kind = function.map(|id| &self.import.show.functions[&id].kind);
                let is_scene = matches!(kind, Some(FunctionKind::Scene(_)));
                let is_effect = matches!(kind, Some(FunctionKind::Efx(_)));
                let action = match child_text(preset, "Type") {
                    Some("EFX") => PresetAction::Effect(function.filter(|_| is_effect)),
                    Some("Scene") => PresetAction::Scene(function.filter(|_| is_scene)),
                    Some("FixtureGroup") => {
                        if child(preset, "Group").is_some() {
                            (self.skip)("VirtualConsole/XYPad/Preset/Group".into());
                        }
                        let all = elements(preset);
                        let all = all.filter(|node| node.tag_name().name() == "Fixture");
                        let heads: Vec<_> = all.map(|node| self.read_head(node)).collect();
                        count += heads.iter().filter(|head| head.is_none()).count();
                        PresetAction::Heads(heads.into_iter().flatten().collect())
                    }
                    _ => {
                        // QLC+ reads them with this precision.
                        let place = |name| {
                            let place = child_text(preset, name).map(str::trim);
                            let place = place.and_then(|place| place.parse::<f32>().ok());
                            pad_place(place.unwrap_or(0.0).into())
                        };
                        PresetAction::Position(PadPoint { x: place("X"), y: place("Y") })
                    }
                };
                let name = child_text(preset, "Name").unwrap_or_default().into();
                let id = preset.attribute("ID").map_or(0, number);
                (id, PadPreset { name, action, trigger: read_trigger(preset) })
            })
            .collect();
        presets.sort_by_key(|(id, _)| *id);
        if count > 0 {
            let widget = name_of(node);
            self.import.skipped.push(Skipped::WidgetChannels { widget, count });
        }
        // Old files have both in one element.
        let place = |name, old| {
            let place = child(node, name).and_then(|node| node.attribute("Position"));
            let old = || child(node, "Position")?.attribute(old);
            pad_place(place.or_else(old).and_then(|at| at.trim().parse().ok()).unwrap_or(0.0))
        };
        let window = child(node, "Window");
        let limit = |name, default| {
            let limit = window.and_then(|node| node.attribute(name));
            // QLC+ 5 also has limits between two whole ones.
            let limit = limit.and_then(|limit| limit.trim().parse::<f32>().ok());
            let limit = limit.map_or(default, |limit| limit.round().clamp(0.0, 256.0) as u16);
            // The whole pad ends here in QLC+ 5.
            if self.is_qlc5 && limit == 255 { 256 } else { limit }
        };
        let order = |a: u16, b: u16| (a.min(b), a.max(b));
        let trigger = |name| child(node, name).map(read_trigger).unwrap_or_default();
        XyPad {
            heads,
            position: PadPoint { x: place("Pan", "X"), y: place("Tilt", "Y") },
            range: PadRange {
                x: order(limit("hMin", 0), limit("hMax", 256)),
                y: order(limit("vMin", 0), limit("vMax", 256)),
            },
            inverted: set("InvertedAppearance"),
            presets: presets.into_iter().map(|(_, preset)| preset).collect(),
            pan: trigger("Pan"),
            pan_fine: trigger("PanFine"),
            tilt: trigger("Tilt"),
            tilt_fine: trigger("TiltFine"),
            width: trigger("Width"),
            height: trigger("Height"),
        }
    }

    fn read_matrix(&mut self, node: Node) -> MatrixWidget {
        let own = child(node, "Function");
        let function = own.and_then(|node| node.attribute("ID"));
        let function = function.and_then(|id| self.function(node, id));
        // QLC+ never reads that it was turned off, and writes nothing then. So only our own "false" counts.
        let waits = own.and_then(|node| node.attribute("InstantApply")) == Some("false");
        let is_matrix = |id: &FunctionId| {
            matches!(self.import.show.functions[id].kind, FunctionKind::Matrix(_))
        };
        let controls = elements(node).filter(|node| node.tag_name().name() == "Control");
        let mut controls = Vec::from_iter(controls);
        controls.sort_by_key(|control| control.attribute("ID").map_or(0, number));
        // QLC+ 5 only shows the first two colours unless it says something else.
        let default = if self.is_qlc5 { 0b1_1111 } else { u32::MAX };
        let seen = child(node, "Visibility").map_or(default, |node| number(text(node)));
        MatrixWidget {
            waits,
            function: function.filter(is_matrix),
            fader: read_trigger(node),
            parts: (0..)
                .zip(MatrixPart::all())
                .filter(|(bit, _)| seen >> bit & 1 == 1)
                .map(|(_, part)| part)
                .collect(),
            controls: controls
                .into_iter()
                .filter_map(|node| {
                    let sets = self.read_matrix_setting(node)?;
                    Some(MatrixControl { sets, trigger: read_trigger(node) })
                })
                .collect(),
        }
    }

    fn read_matrix_setting(&mut self, node: Node) -> Option<MatrixSetting> {
        let colour = child_text(node, "Color").and_then(read_colour);
        let kind = child_text(node, "Type").unwrap_or_default().trim();
        // Older versions of QLC+ only have these two.
        let kind = kind.replace("StartColor", "Color1").replace("EndColor", "Color2");
        if kind == "Animation" {
            let name = child_text(node, "Resource").unwrap_or_default();
            let properties = elements(node).filter(|node| node.tag_name().name() == "Property");
            let properties = properties
                .filter_map(|node| Some((node.attribute("Name")?.into(), text(node).into())))
                .collect();
            let pattern = match name {
                "Plain Color" => PatternRef::Plain,
                "Audio Spectrum" => PatternRef::Sound,
                "Text" => PatternRef::Text(MatrixText::new()),
                name if !is_known_matrix_control(&kind, name) => {
                    (self.skip)(format!("VirtualConsole/Matrix/{name}"));
                    return None;
                }
                name => PatternRef::Script(name.into()),
            };
            if let PatternRef::Script(name) = &pattern {
                match self.library.script(name) {
                    Some(source) => {
                        let scripts = &mut self.import.show.scripts;
                        scripts.entry(name.clone()).or_insert_with(|| source.clone());
                    }
                    None => (self.skip)(format!("VirtualConsole/Matrix/{name}")),
                }
            }
            return Some(MatrixSetting::Pattern(pattern, properties));
        }
        if kind == "Text" {
            let text = child(node, "Resource").and_then(|node| node.text()).unwrap_or("").into();
            let text = MatrixText { text, ..MatrixText::new() };
            return Some(MatrixSetting::Pattern(PatternRef::Text(text), BTreeMap::new()));
        }
        if !is_known_matrix_control(&kind, "") {
            (self.skip)(format!("VirtualConsole/Matrix/{kind}"));
            return None;
        }
        let index = |digit: &str| {
            let digit = digit.parse().ok().filter(|digit| (1..=MATRIX_COLOURS).contains(digit));
            digit.map(|digit| digit - 1)
        };
        if let Some(index) = kind.strip_prefix("ResetColor").and_then(index) {
            return Some(MatrixSetting::Colour(index, None));
        }
        let own = kind.strip_prefix("Color").unwrap_or_default();
        if let Some(index) = own.strip_suffix("Knob").and_then(index) {
            let part = match colour {
                Some(0x00_ff00) => Primary::Green,
                Some(0x00_00ff) => Primary::Blue,
                _ => Primary::Red,
            };
            return Some(MatrixSetting::Knob(index, part));
        }
        // QLC+ takes everything that it does not know for the first colour.
        Some(MatrixSetting::Colour(index(own).unwrap_or(0), colour))
    }

    /// `None` if the fixture is missing.
    fn read_head(&self, node: Node) -> Option<(FixtureId, u16)> {
        let id = FixtureId(node.attribute("ID")?.trim().parse().ok()?);
        let head = node.attribute("Head").map_or(0, number) as u16;
        self.import.show.fixtures.contains_key(&id).then_some((id, head))
    }

    fn read_slider(&mut self, node: Node) -> Slider {
        let mode = child(node, "SliderMode");
        let mode_is = |name, value| mode.and_then(|node| node.attribute(name)) == Some(value);
        let level = child(node, "Level");
        let limit = |name, default| {
            // Like in QLC+, a limit that is left out is 0.
            level.map_or(default, |node| node.attribute(name).map_or(0, number).min(255) as u8)
        };
        let drives = match mode.map(text) {
            Some("Level") => {
                let (low, high) = (limit("LowLimit", 0), limit("HighLimit", 255));
                let show = &self.import.show;
                let channel_of = |node: Node| {
                    let id = FixtureId(node.attribute("Fixture")?.trim().parse().ok()?);
                    let channel: u16 = text(node).trim().parse().ok()?;
                    let count = show.channel_count(show.fixtures.get(&id)?);
                    (usize::from(channel) < count).then_some((id, channel))
                };
                let all: Vec<_> = level.into_iter().flat_map(elements).map(channel_of).collect();
                let count = all.iter().filter(|channel| channel.is_none()).count();
                if count > 0 {
                    let widget = name_of(node);
                    self.import.skipped.push(Skipped::WidgetChannels { widget, count });
                }
                let reset = child(node, "Reset").map_or_else(|| read_part(node, 1), read_trigger);
                SliderDrives::Level(Level {
                    // QLC+ sorts them and drops duplicates too.
                    channels: BTreeSet::from_iter(all.into_iter().flatten()).into_iter().collect(),
                    low: low.min(high),
                    high: high.max(low),
                    value: limit("Value", 0).clamp(low.min(high), high.max(low)),
                    follows: mode_is("Monitor", "true").then_some(reset),
                    colour: match mode.and_then(|node| node.attribute("ClickAndGoType")) {
                        None | Some("None" | "") => ClickAndGo::Nothing,
                        Some("RGB") => ClickAndGo::Rgb,
                        Some("CMY") => ClickAndGo::Cmy,
                        Some("Preset") => ClickAndGo::Preset,
                        Some(_) => ClickAndGo::Single,
                    },
                })
            }
            Some("Playback") | None => {
                let playback = child(node, "Playback");
                let function = playback.and_then(|node| child_text(node, "Function"));
                SliderDrives::Function {
                    function: function.and_then(|id| self.function(node, id)),
                    flash: match playback.and_then(|node| child(node, "Flash")) {
                        Some(node) => Some(read_trigger(node)),
                        None => {
                            Some(read_part(node, 2)).filter(|flash| *flash != Trigger::default())
                        }
                    },
                }
            }
            Some("Submaster") => SliderDrives::Submaster { value: limit("Value", 0) },
            Some("GrandMaster") if self.is_qlc5 => SliderDrives::GrandMaster,
            // The first attribute is the level. QLC+ 5 writes sliders for functions like that.
            Some("Adjust")
                if self.is_qlc5
                    && child(node, "Adjust").is_none_or(|node| attribute_is_level(node)) =>
            {
                if (limit("LowLimit", 0), limit("HighLimit", 255)) != (0, 255) {
                    (self.skip)("VirtualConsole/Slider/Adjust/Level".into());
                }
                let function = child(node, "Adjust").and_then(|node| node.attribute("Function"));
                SliderDrives::Function {
                    function: function.and_then(|id| self.function(node, id)),
                    flash: child(node, "Flash").map(read_trigger),
                }
            }
            Some(name) => {
                (self.skip)(format!("VirtualConsole/Slider/{name}"));
                SliderDrives::Function { function: None, flash: None }
            }
        };
        let is_numbered = child(node, "Input").is_some_and(|input| input.has_attribute("ID"));
        Slider {
            drives,
            trigger: if is_numbered { read_part(node, 0) } else { read_trigger(node) },
            knob: node.attribute("WidgetStyle") == Some("Knob"),
            inverted: node.attribute("InvertedAppearance") == Some("true"),
            percent: mode_is("ValueDisplayStyle", "Percentage"),
            catch: node.has_attribute("CatchValues"),
        }
    }
}

/// In thousandths, as QLC+ rounds them.
pub(crate) const DIAL_FACTORS: [u32; 11] =
    [0, 0, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16_000];

/// The number of the volume bar of audio triggers.
pub(crate) const VOLUME_BAR: u32 = 1000;

/// Among the days of a planned function of a clock.
pub(crate) const REPEATS: u32 = 0x80;

pub(crate) const DIAL_PARTS: [(u32, DialPart); 9] = [
    (1, DialPart::PlusMinus),
    (1 << 1, DialPart::Dial),
    (1 << 2, DialPart::Tap),
    (1 << 3, DialPart::Hours),
    (1 << 4, DialPart::Minutes),
    (1 << 5, DialPart::Seconds),
    (1 << 6, DialPart::Milliseconds),
    (1 << 16, DialPart::Factor),
    (1 << 17, DialPart::Apply),
];

fn pad_place(place: f64) -> f64 {
    if place.is_nan() { 0.0 } else { place.clamp(0.0, 256.0) }
}

fn read_axis(node: Node) -> PadAxis {
    let limit = |name| {
        let limit = node.attribute(name).and_then(|limit| limit.trim().parse::<f64>().ok());
        limit.filter(|limit| !limit.is_nan()).unwrap_or(0.0).clamp(0.0, 1.0)
    };
    let reverse = node.attribute("Reverse") == Some("True");
    PadAxis { low: limit("LowLimit"), high: limit("HighLimit"), reverse }
}

/// QLC+ writes -2 for endless.
fn dial_time(time: i32) -> u32 {
    if time == -2 { FOREVER } else { time.max(0) as u32 }
}

/// For messages to the user.
fn name_of(node: Node) -> String {
    let kind = node.tag_name().name();
    match node.attribute("Caption").map(str::trim) {
        None | Some("") => format!("{kind} without a caption"),
        Some(caption) => format!("{kind} {caption}"),
    }
}

fn read_frame(node: Node, is_qlc5: bool) -> Frame {
    let trigger = |name| child(node, name).map(read_trigger).unwrap_or_default();
    let pages = child(node, "Multipage").map(|multipage| {
        let count = multipage.attribute("PagesNum").map_or(1, number).clamp(1, 1000);
        // Each version has its own name for a page without one.
        let colon = if is_qlc5 { "" } else { ":" };
        let mut pages: Vec<_> = (1..=count)
            .map(|page| Page { name: format!("Page{colon} {page}"), open: Trigger::default() })
            .collect();
        for node in elements(node).filter(|node| node.tag_name().name() == "Shortcut") {
            let page = node.attribute("Page").map_or(0, number) as usize;
            if let Some(page) = pages.get_mut(page) {
                page.open = read_trigger(node);
                if let Some(name) = node.attribute("Name").filter(|name| !name.is_empty()) {
                    page.name = name.into();
                }
            }
        }
        let first = multipage.attribute("CurrentPage").map_or(0, number);
        Pages {
            first: if first < count { first as u16 } else { 0 },
            wrap: is_true(node, "PagesLoop"),
            next: trigger("Next"),
            previous: trigger("Previous"),
            pages,
        }
    });
    Frame {
        solo: (node.tag_name().name() == "SoloFrame").then(|| Solo {
            mixing: is_true(node, "Mixing"),
            elsewhere: match is_true(node, "ExcludeMonitored") {
                _ if !is_qlc5 => Elsewhere::GoesOn,
                true => Elsewhere::OnlyStartupStops,
                false => Elsewhere::Stops,
            },
        }),
        enabled: !is_true(node, "Disabled"),
        enable: trigger("Enable"),
        show_header: child_text(node, "ShowHeader") != Some("False"),
        show_enable_button: child_text(node, "ShowEnableButton") != Some("False"),
        collapsed: is_true(node, "Collapsed"),
        allows_widgets: child_text(node, "AllowChildren") != Some("False"),
        allows_resizing: child_text(node, "AllowResize") != Some("False"),
        pages,
    }
}

fn read_area(node: Node) -> Area {
    let state = child(node, "WindowState");
    let value = |name| state.and_then(|node| node.attribute(name)).unwrap_or_default().trim();
    Area {
        x: value("X").parse().unwrap_or(0),
        y: value("Y").parse().unwrap_or(0),
        width: number(value("Width")),
        height: number(value("Height")),
    }
}

fn read_style(widget: Node, kind: &WidgetKind) -> Style {
    let node = child(widget, "Appearance");
    let set = |name, default| child_text(node?, name).filter(|t| !t.is_empty() && *t != default);
    let colour = |name| {
        // The first byte would be the opacity, but QLC+ ignores it.
        set(name, "Default").map(|colour| number(colour) & 0xff_ffff)
    };
    Style {
        background: colour("BackgroundColor"),
        foreground: colour("ForegroundColor"),
        picture: set("BackgroundImage", "None").map(Into::into),
        font: set("Font", "Default").map(Into::into),
        border: match set("FrameStyle", "") {
            Some("Sunken") => Border::Sunken,
            Some("Raised") => Border::Raised,
            Some(_) => Border::None,
            None => match kind {
                WidgetKind::Button(_) | WidgetKind::Label | WidgetKind::Clock(_) => Border::None,
                _ => Border::Sunken,
            },
        },
    }
}

/// Seconds since midnight, from `HH:mm:ss`.
fn read_time(text: &str) -> Option<u32> {
    let mut parts = text.trim().split(':').map(|part| part.parse::<u32>().ok());
    let (hours, minutes, seconds) = (parts.next()??, parts.next()??, parts.next()??);
    let is_time = hours < 24 && minutes < 60 && seconds < 60 && parts.next().is_none();
    is_time.then_some((hours * 60 + minutes) * 60 + seconds)
}

/// The `<Input>` and `<Key>` in a widget or in one of its parts.
fn read_trigger(node: Node) -> Trigger {
    // Of several inputs, QLC+ keeps the last.
    let input = elements(node).filter(|node| node.tag_name().name() == "Input").last();
    let key = child_text(node, "Key").or_else(|| input?.attribute("Key"));
    Trigger {
        control: input.and_then(read_control),
        key: key.filter(|key| !key.is_empty()).map(Into::into),
    }
}

fn read_grand_master(node: Node) -> GrandMaster {
    let is = |name, value| node.attribute(name) == Some(value);
    let input = child(node, "Input").and_then(read_control);
    GrandMaster {
        all_channels: is("ChannelMode", "All"),
        limits: is("ValueMode", "Limit"),
        inverted: is("SliderMode", "Inverted"),
        hidden: node.attribute("Visible").is_some_and(|visible| visible != "1"),
        control: input.map(|Control { universe, channel, .. }| (universe, channel)),
    }
}

fn attribute_is_level(node: Node) -> bool {
    node.attribute("Attribute").map_or(0, number) == 0
}

/// Such as `#ff8000`.
fn read_colour(name: &str) -> Option<u32> {
    let digits = name.trim().strip_prefix('#').filter(|digits| digits.len() == 6)?;
    u32::from_str_radix(digits, 16).ok()
}

/// One of the numbered inputs of a widget from QLC+ 5.
fn read_part(node: Node, id: u32) -> Trigger {
    let inputs = elements(node).filter(|node| {
        node.tag_name().name() == "Input" && node.attribute("ID").map(number) == Some(id)
    });
    let inputs = Vec::from_iter(inputs);
    Trigger {
        control: inputs.iter().rev().find_map(|node| read_control(*node)),
        key: inputs.iter().find_map(|node| node.attribute("Key")).map(Into::into),
    }
}

fn read_control(node: Node) -> Option<Control> {
    let universe = node.attribute("Universe")?.trim().parse().ok()?;
    let channel: u32 = node.attribute("Channel")?.trim().parse().ok()?;
    let default = Feedback::default();
    let signal = |name: &str, default: Signal| {
        let value = node.attribute(format!("{name}Value").as_str());
        let variant = node.attribute(format!("{name}Params").as_str());
        Signal {
            value: value.map_or(default.value, |value| number(value) as u8),
            variant: variant.and_then(|variant| variant.trim().parse().ok()),
        }
    };
    Some(Control {
        universe,
        // The upper half repeats the page of the widget.
        channel: channel & 0xffff,
        feedback: Feedback {
            off: signal("Lower", default.off),
            on: signal("Upper", default.on),
            elsewhere: signal("Monitor", default.elsewhere),
        },
    })
}

/// Whether a control of a matrix widget does something that QLCrs has too.
pub(crate) fn is_known_matrix_control(kind: &str, resource: &str) -> bool {
    match kind {
        // They have no file, so they do nothing.
        "Animation" => resource != "Image",
        kind => kind != "Image",
    }
}
