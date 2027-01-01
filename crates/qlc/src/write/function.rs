use std::collections::BTreeMap;

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use qlcrs_core::{
    Axis, Blend, Drives, Efx, EfxFixture, Fan, FixtureGroup, FixtureId, Function, FunctionId,
    FunctionKind, GroupId, Look, Matrix, MatrixDrives, Palette, PaletteId, PatternRef,
    PictureMotion, RunOrder, Scene, ScriptLanguage, Shape, Speed, SpeedSource, Spread, Tempo,
    TextMotion, Timeline, Timing, Values, VideoPlace, VideoView,
};

use super::Writer;
use super::element::Element;
use crate::function::{FAN_ORDERS, PRESETS};

/// What QLC+ writes as a number in the lines of a script.
const ENCODED: &AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'.').remove(b'_').remove(b'~');

const NONE: u32 = u32::MAX;

/// The beats of a bar, if the timeline shows bars, and the tempo, as far as QLC+ can save them.
pub(crate) fn saved_tempo(timeline: &Timeline) -> (Option<u8>, u16) {
    let first = timeline.tempo.first;
    let beats = Some(first.beats_per_bar.get()).filter(|beats| (2..=4).contains(beats));
    (timeline.is_in_bars.then(|| beats.unwrap_or(4)), first.bpm.rounded())
}

impl Writer<'_> {
    pub(super) fn function(&self, id: FunctionId, function: &Function) -> Element {
        let kind = match &function.kind {
            FunctionKind::Scene(_) => "Scene",
            FunctionKind::Collection(_) => "Collection",
            FunctionKind::Chaser(_) => "Chaser",
            FunctionKind::Sequence(_) => "Sequence",
            FunctionKind::Efx(_) => "EFX",
            FunctionKind::Matrix(_) => "RGBMatrix",
            FunctionKind::Timeline(_) => "Show",
            FunctionKind::Audio(_) => "Audio",
            FunctionKind::Video(_) => "Video",
            FunctionKind::Script(_) => "Script",
        };
        let mut element = Element::new("Function")
            .with("ID", self.ids.function(id))
            .with("Type", kind)
            .with("Name", &function.name);
        if function.hidden {
            element.set("Hidden", "True");
        }
        if !function.folder.is_empty() {
            element.set("Path", &function.folder);
        }
        match function.blend {
            Blend::Normal => {}
            Blend::Mask => element.set("BlendMode", "Mask"),
            Blend::Add => element.set("BlendMode", "Additive"),
            Blend::Subtract => element.set("BlendMode", "Subtractive"),
        }
        if let FunctionKind::Sequence(sequence) = &function.kind {
            element.set("BoundScene", self.ids.function(sequence.scene));
        }
        if !matches!(function.kind, FunctionKind::Collection(_) | FunctionKind::Timeline(_)) {
            element.children.push(write_speed(function.speed));
        }
        if function.tempo == Tempo::Beats {
            element.field("Tempo", "Beats");
        }
        match &function.kind {
            FunctionKind::Scene(scene) => self.scene(&mut element, scene),
            FunctionKind::Collection(members) => {
                for (number, member) in members.iter().enumerate() {
                    let step = Element::new("Step").with("Number", number);
                    element.children.push(step.containing(self.ids.function(*member)));
                }
            }
            FunctionKind::Chaser(chaser) => {
                timing(&mut element, chaser.timing);
                for (number, chosen) in chaser.steps.iter().enumerate() {
                    let step = step(number, chosen.speed, &chosen.note);
                    element.children.push(step.containing(self.ids.function(chosen.function)));
                }
            }
            FunctionKind::Sequence(sequence) => {
                timing(&mut element, sequence.timing);
                let scene = self.show.functions.get(&sequence.scene).and_then(Function::scene);
                for (number, chosen) in sequence.steps.iter().enumerate() {
                    let count: usize = chosen.values.values().map(BTreeMap::len).sum();
                    let step = step(number, chosen.speed, &chosen.note).with("Values", count);
                    let values = self.step_values(&chosen.values, scene);
                    element.children.push(step.containing(values));
                }
            }
            FunctionKind::Efx(efx) => self.efx(&mut element, efx),
            FunctionKind::Matrix(matrix) => self.matrix(&mut element, matrix),
            FunctionKind::Timeline(timeline) => self.timeline(&mut element, timeline),
            FunctionKind::Audio(audio) => {
                let order = if audio.loops { RunOrder::Loop } else { RunOrder::Once };
                element.field("RunOrder", run_order(order));
                let mut source = Element::new("Source");
                if !audio.device.is_empty() {
                    source.set("Device", &audio.device);
                }
                if audio.volume < 100 {
                    source.set("Volume", f64::from(audio.volume) / 100.0);
                }
                element.children.push(source.containing(&audio.file));
            }
            FunctionKind::Video(video) => {
                let order = if video.loops { RunOrder::Loop } else { RunOrder::Once };
                element.field("RunOrder", run_order(order));
                let VideoView { screen, full_screen, place, rotation, layer } = video.view;
                let mut source = Element::new("Source");
                if screen > 0 {
                    source.set("Screen", screen);
                }
                if full_screen {
                    source.set("Fullscreen", 1);
                }
                // The rest is from QLC+ 5, and QLC+ 4 ignores it.
                if let Some(VideoPlace { x, y, width, height }) = place {
                    source.set("Geometry", format!("{x},{y},{width},{height}"));
                }
                if rotation != [0; 3] {
                    source.set("Rotation", rotation.map(|angle| angle.to_string()).join(","));
                }
                if layer != 0 {
                    source.set("ZIndex", layer);
                }
                element.children.push(source.containing(&video.source));
            }
            FunctionKind::Script(script) => {
                if script.language() == ScriptLanguage::JavaScript {
                    element.set("Version", 2);
                }
                element.field("Direction", "Forward");
                element.field("RunOrder", run_order(RunOrder::Loop));
                let script = script.renumbered(
                    |id| FunctionId(self.ids.function(id)),
                    |id| FixtureId(self.ids.fixture(id)),
                );
                let lines = script.text().split('\n').filter(|_| !script.text().is_empty());
                for line in lines {
                    element.field("Command", utf8_percent_encode(line, ENCODED));
                }
            }
        }
        element
    }

    fn timeline(&self, element: &mut Element, timeline: &Timeline) {
        let (beats_per_bar, bpm) = saved_tempo(timeline);
        let grid = match beats_per_bar {
            None => "Time".into(),
            Some(beats) => format!("BPM_{beats}_4"),
        };
        element.children.push(Element::new("TimeDivision").with("Type", grid).with("BPM", bpm));
        for (number, track) in timeline.tracks.iter().enumerate() {
            let mut node = Element::new("Track").with("ID", number).with("Name", &track.name);
            if let Some(scene) = track.scene {
                node.set("SceneID", self.ids.function(scene));
            }
            node.set("isMute", u8::from(track.is_muted));
            for item in &track.items {
                let mut child = Element::new("ShowFunction")
                    .with("ID", self.ids.function(item.function))
                    .with("StartTime", item.start);
                // QLC+ also writes the one of the function.
                let own = || self.show.functions.get(&item.function)?.leading_length();
                if let Some(duration) = item.duration.or_else(own).filter(|it| *it > 0) {
                    child.set("Duration", duration);
                }
                if let Some(colour) = item.colour {
                    child.set("Color", format!("#{colour:06x}"));
                }
                if item.is_locked {
                    child.set("Locked", 1);
                }
                node.children.push(child);
            }
            element.children.push(node);
        }
    }

    fn scene(&self, element: &mut Element, scene: &Scene) {
        if !scene.channels_groups.is_empty() {
            let groups = scene.channels_groups.iter();
            let groups: Vec<_> = groups.map(|(id, level)| format!("{},{level}", id.0)).collect();
            element.field("ChannelGroupsVal", groups.join(","));
        }
        // The palettes follow the order of the fixtures.
        let mut fixtures = scene.palette_fixtures.clone();
        fixtures.extend(scene.values.keys().filter(|id| !scene.palette_fixtures.contains(id)));
        for id in fixtures {
            let values = scene.values.get(&id).into_iter().flatten();
            let values: Vec<_> =
                values.map(|(channel, value)| format!("{channel},{value}")).collect();
            let fixture = Element::new("FixtureVal").with("ID", self.ids.fixture(id));
            element.children.push(fixture.containing(values.join(",")));
        }
        for id in &scene.palette_groups {
            element.children.push(Element::new("FixtureGroup").with("ID", self.ids.group(*id)));
        }
        for id in &scene.palettes {
            element.children.push(Element::new("Palette").with("ID", self.ids.palette(*id)));
        }
    }

    /// QLC+ takes what is missing from the scene, so a 0 can only be left out where the scene has it too.
    fn step_values(&self, values: &Values, scene: Option<&Scene>) -> String {
        let mut fixtures = Vec::new();
        for (id, channels) in values {
            let scene = scene.and_then(|scene| scene.values.get(id));
            let is_needed = |channel: &u16, value: u8| {
                value != 0 || scene.and_then(|scene| scene.get(channel)) != Some(&0)
            };
            let channels: Vec<_> = channels
                .iter()
                .filter(|(channel, value)| is_needed(channel, **value))
                .map(|(channel, value)| format!("{channel},{value}"))
                .collect();
            if !channels.is_empty() {
                fixtures.push(format!("{}:{}", self.ids.fixture(*id), channels.join(",")));
            }
        }
        fixtures.join(":")
    }

    fn efx(&self, element: &mut Element, efx: &Efx) {
        for (at, entry) in efx.fixtures.iter().enumerate() {
            // QLC+ turns around the entries of the same head when it reads them.
            let is_same =
                |other: &&EfxFixture| (other.fixture, other.head) == (entry.fixture, entry.head);
            let earlier = efx.fixtures[..at].iter().filter(is_same).count();
            let entry = efx.fixtures.iter().rev().filter(is_same).nth(earlier).unwrap_or(entry);
            let mut fixture = Element::new("Fixture");
            fixture.field("ID", self.ids.fixture(entry.fixture));
            fixture.field("Head", entry.head);
            let mode = match entry.drives {
                Drives::Position => 0,
                Drives::Dimmer => 1,
                Drives::Colour => 2,
            };
            fixture.field("Mode", mode);
            fixture.field("Direction", direction(entry.backward));
            fixture.field("StartOffset", entry.start_offset);
            element.children.push(fixture);
        }
        let spread = match efx.spread {
            Spread::Parallel => "Parallel",
            Spread::Serial => "Serial",
            Spread::Asymmetric => "Asymmetric",
        };
        element.field("PropagationMode", spread);
        element.field("Direction", direction(efx.backward));
        element.field("RunOrder", run_order(efx.order));
        let shape = match efx.shape {
            Shape::Circle => "Circle",
            Shape::Eight => "Eight",
            Shape::Line => "Line",
            Shape::OneWayLine => "Line2",
            Shape::Diamond => "Diamond",
            Shape::Square => "Square",
            Shape::SquareChoppy => "SquareChoppy",
            Shape::SquareJump => "SquareTrue",
            Shape::Leaf => "Leaf",
            Shape::Lissajous => "Lissajous",
        };
        element.field("Algorithm", shape);
        element.field("Width", efx.width);
        element.field("Height", efx.height);
        element.field("Rotation", efx.rotation);
        element.field("StartOffset", efx.start_offset);
        element.field("IsRelative", u8::from(efx.relative));
        if efx.dimmer_follows {
            element.field("DimmerControl", 1);
        }
        for (name, Axis { offset, frequency, phase }) in [("X", efx.x), ("Y", efx.y)] {
            let mut axis = Element::new("Axis").with("Name", name);
            axis.field("Offset", offset);
            axis.field("Frequency", frequency);
            axis.field("Phase", phase);
            element.children.push(axis);
        }
    }

    fn matrix(&self, element: &mut Element, matrix: &Matrix) {
        element.field("Direction", direction(matrix.backward));
        element.field("RunOrder", run_order(matrix.order));
        let algorithm = Element::new("Algorithm");
        element.children.push(match &matrix.pattern {
            PatternRef::Plain => algorithm.with("Type", "Plain"),
            PatternRef::Script(name) => algorithm.with("Type", "Script").containing(name),
            PatternRef::Sound => algorithm.with("Type", "Audio"),
            PatternRef::Text(text) => {
                let mut algorithm = algorithm.with("Type", "Text");
                algorithm.field("Content", &text.text);
                if !text.font.is_empty() {
                    algorithm.field("Font", &text.font);
                }
                algorithm.field(
                    "Animation",
                    match text.motion {
                        TextMotion::Letters => "Letters",
                        TextMotion::Horizontal => "Horizontal",
                        TextMotion::Vertical => "Vertical",
                    },
                );
                algorithm.children.push(offset(text.shift));
                algorithm
            }
            PatternRef::Picture(picture) => {
                let mut algorithm = algorithm.with("Type", "Image");
                algorithm.field("Filename", &picture.file);
                algorithm.field(
                    "Animation",
                    match picture.motion {
                        PictureMotion::Still => "Static",
                        PictureMotion::Horizontal => "Horizontal",
                        PictureMotion::Vertical => "Vertical",
                        PictureMotion::Pages => "Animation",
                    },
                );
                algorithm.children.push(offset(picture.shift));
                algorithm
            }
        });
        for (index, colour) in matrix.colours.iter().enumerate() {
            if let Some(colour) = colour {
                // The first byte is the opacity.
                let colour = 0xff00_0000 | colour;
                element
                    .children
                    .push(Element::new("Color").with("Index", index).containing(colour));
            }
        }
        let drives = match matrix.drives {
            MatrixDrives::Colour => "RGB",
            MatrixDrives::Dimmer => "Dimmer",
            MatrixDrives::White => "White",
            MatrixDrives::Amber => "Amber",
            MatrixDrives::Uv => "UV",
            MatrixDrives::Shutter => "Shutter",
        };
        element.field("ControlMode", drives);
        element.field("FixtureGroup", matrix.group.map_or(NONE, |id| self.ids.group(id)));
        for (name, value) in &matrix.properties {
            let property = Element::new("Property").with("Name", name).with("Value", value);
            element.children.push(property);
        }
    }

    pub(super) fn group(&self, id: GroupId, group: &FixtureGroup) -> Element {
        let mut element = Element::new("FixtureGroup").with("ID", self.ids.group(id));
        element.field("Name", &group.name);
        element.children.push(Element::new("Size").with("X", group.width).with("Y", group.height));
        for head in &group.heads {
            let fixture = self.ids.fixture(head.fixture);
            let place = Element::new("Head").with("X", head.x).with("Y", head.y);
            element.children.push(place.with("Fixture", fixture).containing(head.head));
        }
        element
    }

    pub(super) fn palette(&self, id: PaletteId, Palette { name, look, fan }: &Palette) -> Element {
        let (kind, value) = match look {
            Look::Dimmer(value) => ("Dimmer", value.to_string()),
            Look::Colour { rgb, white_amber_uv } => {
                let more = white_amber_uv.map(|more| format!("{more:06x}")).unwrap_or_default();
                ("Color", format!("#{rgb:06x}{more}"))
            }
            Look::Position { pan: Some(pan), tilt: None } => ("Pan", pan.to_string()),
            Look::Position { pan: None, tilt: Some(tilt) } => ("Tilt", tilt.to_string()),
            Look::Position { pan, tilt } => {
                ("PanTilt", format!("{},{}", pan.unwrap_or(0), tilt.unwrap_or(0)))
            }
            Look::Shutter { preset, percent } => {
                let number =
                    PRESETS.iter().position(|known| known == preset).map_or(0, |at| at + 1);
                ("Shutter", format!("{number},{percent}"))
            }
            Look::Zoom(degrees) => ("Zoom", degrees.to_string()),
            Look::Target([x, y, z]) => ("Position3D", format!("{x},{y},{z}")),
        };
        let mut palette = Element::new("Palette")
            .with("ID", self.ids.palette(id))
            .with("Type", kind)
            .with("Name", name)
            .with("Value", value);
        if let Some(Fan { shape, axis, order, amount, to }) = fan {
            let order = FAN_ORDERS.iter().find(|(known, _)| known == order);
            let order = order.map_or("Ascending", |(_, name)| name);
            palette.set("Fan", format!("{shape:?}"));
            palette.set("Layout", format!("{axis:?}{order}"));
            palette.set("Amount", amount);
            match look {
                Look::Colour { .. } => palette.set("FanValue", format!("#{to:06x}")),
                _ => palette.set("FanValue", to),
            }
        }
        palette
    }
}

pub(super) fn write_speed(Speed { fade_in, fade_out, duration }: Speed) -> Element {
    Element::new("Speed")
        .with("FadeIn", fade_in)
        .with("FadeOut", fade_out)
        .with("Duration", duration)
}

fn step(number: usize, speed: Speed, note: &str) -> Element {
    // Values this high stand for "forever", and then the fade in does not count.
    let endless = speed.duration > i32::MAX as u32;
    let hold = if endless { speed.duration } else { speed.duration.saturating_sub(speed.fade_in) };
    let mut step = Element::new("Step")
        .with("Number", number)
        .with("FadeIn", speed.fade_in)
        .with("Hold", hold)
        .with("FadeOut", speed.fade_out);
    if !note.is_empty() {
        step.set("Note", note);
    }
    step
}

fn direction(backward: bool) -> &'static str {
    if backward { "Backward" } else { "Forward" }
}

fn run_order(order: RunOrder) -> &'static str {
    match order {
        RunOrder::Loop => "Loop",
        RunOrder::Once => "SingleShot",
        RunOrder::PingPong => "PingPong",
        RunOrder::Random => "Random",
    }
}

fn timing(element: &mut Element, timing: Timing) {
    let source = |source| match source {
        SpeedSource::Function => "Default",
        SpeedSource::Common => "Common",
        SpeedSource::Step => "PerStep",
    };
    element.field("Direction", direction(timing.backward));
    element.field("RunOrder", run_order(timing.order));
    element.children.push(
        Element::new("SpeedModes")
            .with("FadeIn", source(timing.fade_in))
            .with("FadeOut", source(timing.fade_out))
            .with("Duration", source(timing.duration)),
    );
}

/// Where a matrix has its text or picture.
fn offset((x, y): (i32, i32)) -> Element {
    Element::new("Offset").with("X", x).with("Y", y)
}
