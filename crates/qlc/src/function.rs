use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use percent_encoding::percent_decode_str;
use qlcrs_core::{
    Audio, Axis, Blend, Bpm, ChannelsGroupId, Chaser, ChaserStep, Drives, Efx, EfxFixture, Fan,
    FanAxis, FanOrder, FanShape, FixtureId, Function, FunctionId, FunctionKind, GroupId, Look,
    Matrix, MatrixDrives, MatrixPicture, MatrixText, Palette, PaletteId, PatternRef, PictureMotion,
    RunOrder, Scene, Script, ScriptLanguage, Sequence, SequenceStep, Shape, Show, Speed,
    SpeedSource, Spread, Tempo, TextMotion, Timeline, TimelineItem, Timing, Track, Values, Video,
    VideoPlace, VideoView,
};
use roxmltree::Node;

use crate::fixture::{finite, rgb};
use crate::project::NONE;
use crate::write::{Part, Parts};
use crate::xml::{child, child_text, elements, number, numbers, text};
use crate::{Library, Skipped};

/// As many as QLC+ has.
const MAX_COLOURS: usize = 5;

/// The functions of a project, while they are being read.
#[derive(Default)]
pub(crate) struct Functions {
    read: BTreeMap<FunctionId, Function>,
    /// Sequences that came before their scene in the file.
    before_scene: Vec<FunctionId>,
    left_out: BTreeMap<FunctionId, Skipped>,
    /// See [`Skipped::NoNumber`]. Nothing can refer to them.
    without_number: Vec<Skipped>,
    /// Functions of a type that is not supported yet.
    unsupported: BTreeMap<FunctionId, String>,
    /// Functions with values for channels that do not exist, and how many.
    lost_values: BTreeMap<FunctionId, usize>,
    /// The scripts that matrices use.
    scripts: BTreeMap<String, Arc<str>>,
    parts: Parts,
}

impl Functions {
    pub fn read_palette(&mut self, show: &mut Show, node: Node, skip: &mut impl FnMut(String)) {
        let Some(id) = node.attribute("ID").and_then(|id| id.trim().parse().ok()) else { return };
        if id == NONE {
            let name = node.attribute("Name").unwrap_or_default().to_owned();
            self.without_number.push(Skipped::NoNumber { name });
            return;
        }
        let id = PaletteId(id);
        let field = |name| node.attribute(name).unwrap_or_default();
        match read_look(field("Type"), field("Value")) {
            Some(look) => {
                let fan = read_fan(node, matches!(look, Look::Colour { .. }));
                show.palettes.insert(id, Palette { name: field("Name").into(), look, fan });
                self.parts.insert(node.id(), Part::Palette(id));
            }
            None => skip(format!("Palette/{}", field("Type"))),
        }
    }

    pub fn read(
        &mut self,
        show: &Show,
        library: &Library,
        node: Node,
        skip: &mut impl FnMut(String),
    ) {
        let id = FunctionId(node.attribute("ID").map_or(0, number));
        if id.0 == NONE {
            let name = node.attribute("Name").unwrap_or_default().to_owned();
            self.without_number.push(Skipped::NoNumber { name });
            return;
        }
        if self.read.contains_key(&id)
            || self.left_out.contains_key(&id)
            || self.unsupported.contains_key(&id)
        {
            return;
        }
        let mut lost = 0;
        let kind = match node.attribute("Type").unwrap_or("?") {
            "Scene" => FunctionKind::Scene(read_scene(show, node, &mut lost)),
            "Collection" => FunctionKind::Collection(read_members(id, node)),
            "Chaser" => FunctionKind::Chaser(Chaser {
                steps: read_steps(node, |step, speed, note| {
                    let function = FunctionId(number(text(step)));
                    ChaserStep { function, speed, note }
                }),
                timing: read_timing(node),
            }),
            "Sequence" => FunctionKind::Sequence(self.read_sequence(show, id, node, &mut lost)),
            "EFX" => FunctionKind::Efx(read_efx(show, node, &mut lost)),
            "RGBMatrix" => FunctionKind::Matrix(read_matrix(show, node)),
            "Show" => FunctionKind::Timeline(read_timeline(node, skip)),
            "Audio" => FunctionKind::Audio(read_audio(node)),
            "Video" => FunctionKind::Video(read_video(node)),
            "Script" => {
                let script = read_script(node);
                let exists = |(fixture, channel): &(FixtureId, u32)| {
                    let fixture = show.fixtures.get(fixture);
                    fixture.is_some_and(|fixture| (*channel as usize) < show.channel_count(fixture))
                };
                lost = script.channels().filter(|channel| !exists(channel)).count();
                FunctionKind::Script(script)
            }
            other => {
                skip(format!("Function/{other}"));
                self.unsupported.insert(id, other.to_owned());
                return;
            }
        };

        let name = node.attribute("Name").unwrap_or_default().to_owned();
        // A quirk of QLC+: it removes the type and its slash wherever they are, not only in front.
        let path = node.attribute("Path").unwrap_or_default();
        let folder = path.replace(&format!("{}/", node.attribute("Type").unwrap_or_default()), "");
        let hidden = node.has_attribute("Hidden");
        let uses = unsupported_parts(node);
        if let FunctionKind::Matrix(Matrix { pattern: PatternRef::Script(script), .. }) = &kind
            && uses.is_empty()
        {
            match library.script(script) {
                Some(source) => _ = self.scripts.insert(script.clone(), source.clone()),
                None => {
                    let script = script.clone();
                    self.left_out.insert(id, Skipped::UnknownScript { id, name, script });
                    return;
                }
            }
        }
        if uses.is_empty() {
            let default_ms = match kind {
                FunctionKind::Efx(_) => 20_000,
                FunctionKind::Matrix(_) => 500,
                _ => 0,
            };
            let speed =
                child_speed(node).unwrap_or(Speed { duration: default_ms, ..Speed::default() });
            let blend = match node.attribute("BlendMode") {
                Some("Mask") => Blend::Mask,
                Some("Additive") => Blend::Add,
                Some("Subtractive") => Blend::Subtract,
                _ => Blend::Normal,
            };
            let tempo = match child_text(node, "Tempo") {
                Some("Beats") => Tempo::Beats,
                _ => Tempo::Time,
            };
            self.read.insert(id, Function { name, folder, hidden, speed, tempo, blend, kind });
            self.parts.insert(node.id(), Part::Function(id));
            if lost > 0 {
                self.lost_values.insert(id, lost);
            }
        } else {
            let uses = Vec::from_iter(uses).join(", ");
            self.left_out.insert(id, Skipped::Function { id, name, uses });
        }
    }

    fn read_sequence(
        &mut self,
        show: &Show,
        id: FunctionId,
        node: Node,
        lost: &mut usize,
    ) -> Sequence {
        let scene = FunctionId(node.attribute("BoundScene").map_or(NONE, number));
        let base = self.read.get(&scene).and_then(Function::scene);
        if base.is_none() {
            self.before_scene.push(id);
        }
        let base = base.map(|scene| scene.values.clone()).unwrap_or_default();
        let steps = read_steps(node, |step, speed, note| {
            let mut values = base.clone();
            // "fixture:channel,value,channel,value:fixture:..."
            let parts: Vec<&str> = text(step).split(':').collect();
            for part in parts.as_chunks::<2>().0 {
                *lost += set_all(show, &mut values, number(part[0]), &numbers(part[1]));
            }
            SequenceStep { values, speed, note, ..SequenceStep::default() }
        });
        Sequence { scene, steps, timing: read_timing(node) }
    }

    /// Repairs references the way QLC+ does and moves everything complete into the show.
    pub fn finish(mut self, show: &mut Show) -> (Vec<Skipped>, Parts) {
        for id in std::mem::take(&mut self.before_scene) {
            self.complete_steps(id);
        }

        let ids: Vec<FunctionId> = self.read.keys().copied().collect();
        for &id in &ids {
            let keep = |child: &FunctionId| self.exists(*child) && !self.starts(*child, id);
            let mut function = self.read[&id].clone();
            match &mut function.kind {
                FunctionKind::Collection(members) => members.retain(keep),
                FunctionKind::Chaser(chaser) => chaser.steps.retain(|step| keep(&step.function)),
                FunctionKind::Timeline(timeline) => {
                    for track in &mut timeline.tracks {
                        track.items.retain(|item| keep(&item.function));
                        track.scene = track.scene.filter(|scene| {
                            self.read.get(scene).is_some_and(|scene| scene.scene().is_some())
                        });
                    }
                }
                FunctionKind::Scene(_)
                | FunctionKind::Audio(_)
                | FunctionKind::Video(_)
                | FunctionKind::Script(_)
                | FunctionKind::Sequence(_)
                | FunctionKind::Efx(_)
                | FunctionKind::Matrix(_) => {}
            }
            self.read.insert(id, function);
        }

        // Whatever uses something that was left out has to be left out as well.
        loop {
            let missing = |function: &Function| match &function.kind {
                // In QLC+, it can also name functions that do not exist.
                FunctionKind::Script(script) => {
                    script.functions().find(|id| !self.read.contains_key(id) && self.exists(*id))
                }
                FunctionKind::Sequence(sequence) => {
                    let scene = self.read.get(&sequence.scene).and_then(Function::scene);
                    scene.is_none().then_some(sequence.scene)
                }
                _ => {
                    let children = function.children();
                    children.into_iter().find(|child| !self.read.contains_key(child))
                }
            };
            let found = self.read.iter().find_map(|(&id, function)| Some((id, missing(function)?)));
            let Some((id, child)) = found else { break };
            let uses = match (self.unsupported.get(&child), self.left_out.get(&child)) {
                (Some(kind), _) => kind.clone(),
                (_, Some(Skipped::Function { uses, .. })) => uses.clone(),
                (_, Some(Skipped::UnknownScript { script, .. })) => format!("script {script}"),
                _ => "a missing scene".into(),
            };
            let name = self.read.remove(&id).expect("just found").name;
            self.left_out.insert(id, Skipped::Function { id, name, uses });
        }
        let lost = self.lost_values.into_iter().filter_map(|(id, count)| {
            let name = self.read.get(&id)?.name.clone();
            Some(Skipped::Values { id, name, count })
        });
        let skipped = self.without_number.into_iter().chain(self.left_out.into_values());
        let skipped = skipped.chain(lost).collect();
        let read = &self.read;
        self.parts.retain(|_, part| match part {
            Part::Function(id) => read.contains_key(id),
            _ => true,
        });
        let mut timelines = self.read.clone();
        timelines.retain(|_, function| matches!(function.kind, FunctionKind::Timeline(_)));
        for function in timelines.values_mut() {
            if let FunctionKind::Timeline(timeline) = &mut function.kind {
                timeline.follow_lengths(&self.read);
            }
        }
        self.read.append(&mut timelines);
        show.functions = self.read;
        show.scripts = self.scripts;
        (skipped, self.parts)
    }

    fn exists(&self, id: FunctionId) -> bool {
        self.read.contains_key(&id)
            || self.left_out.contains_key(&id)
            || self.unsupported.contains_key(&id)
    }

    /// Whether `id` is `target` or starts it, directly or through others.
    fn starts(&self, id: FunctionId, target: FunctionId) -> bool {
        let mut open = vec![id];
        let mut seen = BTreeSet::new();
        while let Some(id) = open.pop() {
            if id == target {
                return true;
            }
            if seen.insert(id) {
                open.extend(self.read.get(&id).map(Function::children).unwrap_or_default());
            }
        }
        false
    }

    /// Every step sets the channels of the scene, no more and no less.
    fn complete_steps(&mut self, id: FunctionId) {
        let Some(FunctionKind::Sequence(sequence)) = self.read.get(&id).map(|f| &f.kind) else {
            return;
        };
        let mut sequence = sequence.clone();
        let Some(Function { kind: FunctionKind::Scene(scene), .. }) =
            self.read.get_mut(&sequence.scene)
        else {
            return;
        };
        let scene = &mut scene.values;
        if scene.values().all(BTreeMap::is_empty) {
            if let Some(first) = sequence.steps.first() {
                *scene = first.values.clone();
                scene.values_mut().flat_map(BTreeMap::values_mut).for_each(|value| *value = 0);
            }
            return;
        }
        let count = |values: &Values| values.values().map(BTreeMap::len).sum::<usize>();
        for step in &mut sequence.steps {
            if count(&step.values) == count(scene) {
                continue;
            }
            let own = std::mem::replace(&mut step.values, scene.clone());
            for (fixture, channels) in &mut step.values {
                for (channel, value) in channels {
                    if let Some(&own) = own.get(fixture).and_then(|own| own.get(channel)) {
                        *value = own;
                    }
                }
            }
        }
        self.read.get_mut(&id).expect("exists").kind = FunctionKind::Sequence(sequence);
    }
}

fn read_script(node: Node) -> Script {
    let commands = elements(node).filter(|node| node.tag_name().name() == "Command");
    let lines = commands.map(|command| {
        percent_decode_str(command.text().unwrap_or_default()).decode_utf8_lossy().into_owned()
    });
    let language = match node.attribute("Version").map_or(1, number) {
        ..2 => ScriptLanguage::Commands,
        2.. => ScriptLanguage::JavaScript,
    };
    Script::of(language, &Vec::from_iter(lines).join("\n"))
}

fn unsupported_parts(node: Node) -> BTreeSet<&'static str> {
    let mut uses = BTreeSet::new();
    for child in elements(node) {
        match child.tag_name().name() {
            // Projects of QLC+ 3 keep their times in shared buses.
            "Bus" => uses.insert("Bus"),
            // Sequences before QLC+ 4.12, which newer versions do not read either.
            "Sequence" => uses.insert("old sequence"),
            _ => false,
        };
    }
    uses
}

/// The numbers that QLC+ gives to the presets of shutter channels, starting at 1.
pub(crate) const PRESETS: [&str; 27] = [
    "SlowToFast",
    "FastToSlow",
    "NearToFar",
    "FarToNear",
    "BigToSmall",
    "SmallToBig",
    "ShutterOpen",
    "ShutterClose",
    "StrobeSlowToFast",
    "StrobeFastToSlow",
    "StrobeRandom",
    "StrobeRandomSlowToFast",
    "StrobeRandomFastToSlow",
    "StrobeFrequency",
    "StrobeFreqRange",
    "PulseSlowToFast",
    "PulseFastToSlow",
    "PulseFrequency",
    "PulseFreqRange",
    "RampUpSlowToFast",
    "RampUpFastToSlow",
    "RampDownSlowToFast",
    "RampDownFastToSlow",
    "RampUpFrequency",
    "RampUpFreqRange",
    "RampDownFrequency",
    "RampDownFreqRange",
];

/// Returns what is not supported if it cannot read it.
/// `None` for a palette that does nothing in QLC+ either. It does not save which gobo one is for.
fn read_look(kind: &str, value: &str) -> Option<Look> {
    let degrees = |text: &str| Some(text.trim().parse().unwrap_or(0));
    let hex = |text| u32::from_str_radix(text, 16).unwrap_or(0);
    let pair = value.split_once(',');
    let real = |text: &str| finite(text.trim().parse().unwrap_or(0.0));
    Some(match (kind, pair) {
        ("Dimmer", _) => Look::Dimmer(value.trim().parse::<f32>().unwrap_or(0.0).round() as u8),
        // "#rrggbb" or "#rrggbbwwaauv"
        ("Color", _) if value.is_ascii() && matches!(value.len(), 7 | 13) => Look::Colour {
            rgb: hex(&value[1..7]),
            white_amber_uv: value.get(7..).filter(|rest| !rest.is_empty()).map(hex),
        },
        ("Pan", _) => Look::Position { pan: degrees(value), tilt: None },
        ("Tilt", _) => Look::Position { pan: None, tilt: degrees(value) },
        ("PanTilt", Some((pan, tilt))) => Look::Position { pan: degrees(pan), tilt: degrees(tilt) },
        ("Shutter", Some((preset, percent))) => {
            let preset = (number(preset) as usize).checked_sub(1).and_then(|at| PRESETS.get(at));
            Look::Shutter { preset: (*preset?).into(), percent: number(percent) as u8 }
        }
        ("Zoom", _) => Look::Zoom(real(value)),
        ("Position3D", _) => {
            let point: Vec<_> = value.split(',').map(real).collect();
            Look::Target(point.try_into().ok()?)
        }
        _ => return None,
    })
}

/// The names of QLC+, in front of which the axis stands.
pub(crate) const FAN_ORDERS: [(FanOrder, &str); 3] = [
    (FanOrder::Ascending, "Ascending"),
    (FanOrder::Descending, "Descending"),
    (FanOrder::Centred, "Centered"),
];

fn read_fan(node: Node, is_colour: bool) -> Option<Fan> {
    let field = |name| node.attribute(name).unwrap_or_default();
    let shape = match field("Fan") {
        "Linear" => FanShape::Linear,
        "Sine" => FanShape::Sine,
        "Square" => FanShape::Square,
        "Saw" => FanShape::Saw,
        _ => return None,
    };
    let layout = field("Layout").split_at_checked(1).and_then(|(axis, order)| {
        let axis = match axis {
            "X" => FanAxis::X,
            "Y" => FanAxis::Y,
            "Z" => FanAxis::Z,
            _ => return None,
        };
        FAN_ORDERS.iter().find(|(_, name)| *name == order).map(|(order, _)| (axis, *order))
    });
    let (axis, order) = layout.unwrap_or((FanAxis::X, FanOrder::Ascending));
    let whole = |text: &str| text.trim().parse().unwrap_or(0);
    let to = match field("FanValue").strip_prefix('#') {
        Some(colour) if is_colour => {
            (u32::from_str_radix(colour, 16).unwrap_or(0) & 0xff_ffff) as i32
        }
        _ if is_colour => 0,
        _ => whole(field("FanValue")),
    };
    let amount = node.attribute("Amount").map_or(100, whole);
    Some(Fan { shape, axis, order, amount, to })
}

fn read_scene(show: &Show, node: Node, lost: &mut usize) -> Scene {
    let mut scene = Scene::default();
    let values = &mut scene.values;
    for child in elements(node) {
        match child.tag_name().name() {
            "FixtureVal" => {
                let fixture = child.attribute("ID").map_or(0, number);
                *lost += set_all(show, values, fixture, &numbers(text(child)));
                let id = FixtureId(fixture);
                if show.fixtures.contains_key(&id) && !scene.palette_fixtures.contains(&id) {
                    // It is in the scene even without a value.
                    values.entry(id).or_default();
                    scene.palette_fixtures.push(id);
                }
            }
            // Written by old versions.
            "Value" => {
                let field = |name| child.attribute(name).map_or(0, number);
                let pair = [field("Channel"), number(text(child))];
                *lost += set_all(show, values, field("Fixture"), &pair);
            }
            // References to what does not exist are dropped, as in QLC+.
            "Palette" => {
                let id = PaletteId(child.attribute("ID").map_or(0, number));
                if show.palettes.contains_key(&id) && !scene.palettes.contains(&id) {
                    scene.palettes.push(id);
                }
            }
            "FixtureGroup" => {
                let id = GroupId(child.attribute("ID").map_or(0, number));
                if show.groups.contains_key(&id) && !scene.palette_groups.contains(&id) {
                    scene.palette_groups.push(id);
                }
            }
            "ChannelGroupsVal" => {
                let ids = numbers(text(child));
                let (groups, _) = ids.as_chunks::<2>();
                scene
                    .channels_groups
                    .extend(groups.iter().map(|&[id, level]| (ChannelsGroupId(id), level as u8)));
            }
            // Written by old versions.
            "ChannelGroups" => {
                let ids = numbers(text(child)).into_iter();
                scene.channels_groups.extend(ids.map(|id| (ChannelsGroupId(id), 0)));
            }
            _ => {}
        }
    }
    let is_known = |id| show.channels_groups.iter().any(|(known, _)| *known == id);
    scene.channels_groups.retain(|(id, _)| is_known(*id));
    if scene.palettes.is_empty() {
        scene.palette_fixtures.clear();
        scene.palette_groups.clear();
    }
    scene
}

/// Takes channels and values in turns. Returns how many were for fixtures or channels that do not
/// exist, which happens after a fixture was changed to a smaller mode.
fn set_all(show: &Show, values: &mut Values, fixture: u32, pairs: &[u32]) -> usize {
    let id = FixtureId(fixture);
    let channels = show.fixtures.get(&id).map_or(0, |fixture| show.channel_count(fixture));
    let mut lost = 0;
    for &[channel, value] in pairs.as_chunks::<2>().0 {
        if (channel as usize) < channels {
            values.entry(id).or_default().insert(channel as u16, value as u8);
        } else {
            lost += 1;
        }
    }
    lost
}

fn read_efx(show: &Show, node: Node, lost: &mut usize) -> Efx {
    let Timing { order, backward, .. } = read_timing(node);
    let mut efx = Efx { order, backward, ..Efx::default() };
    let up_to = |node, max: u16| (number(text(node))).min(max.into()) as u16;
    for child in elements(node) {
        match child.tag_name().name() {
            "Algorithm" => {
                efx.shape = match text(child) {
                    "Eight" => Shape::Eight,
                    "Line" => Shape::Line,
                    "Line2" => Shape::OneWayLine,
                    "Diamond" => Shape::Diamond,
                    "Square" => Shape::Square,
                    "SquareChoppy" => Shape::SquareChoppy,
                    "SquareTrue" => Shape::SquareJump,
                    "Leaf" => Shape::Leaf,
                    "Lissajous" => Shape::Lissajous,
                    _ => Shape::Circle,
                }
            }
            "PropagationMode" => {
                efx.spread = match text(child) {
                    "Serial" => Spread::Serial,
                    "Asymmetric" => Spread::Asymmetric,
                    _ => Spread::Parallel,
                }
            }
            "Width" => efx.width = up_to(child, 127) as u8,
            "Height" => efx.height = up_to(child, 127) as u8,
            "Rotation" => efx.rotation = up_to(child, 359),
            "StartOffset" => efx.start_offset = up_to(child, 359),
            "IsRelative" => efx.relative = number(text(child)) != 0,
            "DimmerControl" => efx.dimmer_follows = number(text(child)) != 0,
            "Axis" => {
                let field = |name, max| self::child(child, name).map_or(0, |node| up_to(node, max));
                let axis = Axis {
                    offset: field("Offset", 255) as u8,
                    frequency: field("Frequency", 32) as u8,
                    phase: field("Phase", 359),
                };
                match child.attribute("Name") {
                    Some("X") => efx.x = axis,
                    Some("Y") => efx.y = axis,
                    _ => {}
                }
            }
            "Fixture" => match read_efx_fixture(show, child) {
                Some(entry) => {
                    // QLC+ puts a second entry for the same head before the first one.
                    let same = |other: &EfxFixture| {
                        (other.fixture, other.head) == (entry.fixture, entry.head)
                    };
                    let at = efx.fixtures.iter().position(same).unwrap_or(efx.fixtures.len());
                    efx.fixtures.insert(at, entry);
                }
                None => *lost += 1,
            },
            _ => {}
        }
    }
    efx
}

fn read_matrix(show: &Show, node: Node) -> Matrix {
    let Timing { order, backward, .. } = read_timing(node);
    let mut matrix = Matrix {
        followed: BTreeMap::new(),
        group: None,
        pattern: PatternRef::Script("Stripes".into()),
        properties: BTreeMap::new(),
        colours: Vec::new(),
        drives: MatrixDrives::Colour,
        order,
        backward,
    };
    let mut legacy_dimmer = false;
    for child in elements(node) {
        let mut set_colour = |index: usize| {
            if index < MAX_COLOURS {
                if matrix.colours.is_empty() {
                    matrix.colours.push(Some(0xff_0000));
                }
                matrix.colours.resize(matrix.colours.len().max(index + 1), None);
                matrix.colours[index] = Some(number(text(child)) & 0xff_ffff);
            }
        };
        match child.tag_name().name() {
            "Algorithm" => matrix.pattern = read_pattern(child),
            // The first two are from old versions.
            "MonoColor" => set_colour(0),
            "EndColor" => set_colour(1),
            "Color" => set_colour(child.attribute("Index").map_or(0, number) as usize),
            "FixtureGroup" => {
                let id = GroupId(number(text(child)));
                matrix.group = show.groups.contains_key(&id).then_some(id);
            }
            "ControlMode" => {
                matrix.drives = match text(child) {
                    "Amber" => MatrixDrives::Amber,
                    "White" => MatrixDrives::White,
                    "UV" => MatrixDrives::Uv,
                    "Dimmer" => MatrixDrives::Dimmer,
                    "Shutter" => MatrixDrives::Shutter,
                    _ => MatrixDrives::Colour,
                }
            }
            "DimmerControl" => legacy_dimmer = number(text(child)) != 0,
            "Property" => {
                let field = |name| child.attribute(name).unwrap_or_default().to_owned();
                matrix.properties.insert(field("Name"), field("Value"));
            }
            _ => {}
        }
    }
    if legacy_dimmer && !matches!(matrix.drives, MatrixDrives::Colour | MatrixDrives::Shutter) {
        matrix.drives = MatrixDrives::Dimmer;
    }
    matrix
}

fn read_pattern(node: Node) -> PatternRef {
    let field = |name| child_text(node, name).unwrap_or_default();
    let offset = elements(node).find(|child| child.tag_name().name() == "Offset");
    let shift = |axis| {
        let value = offset.and_then(|offset| offset.attribute(axis));
        value.and_then(|value| value.trim().parse().ok()).unwrap_or(0)
    };
    let shift = (shift("X"), shift("Y"));
    match node.attribute("Type") {
        Some("Plain") => PatternRef::Plain,
        Some("Audio") => PatternRef::Sound,
        Some("Text") => {
            let new = MatrixText::default();
            // Spaces at the end keep a gap before the text comes again.
            let content = child(node, "Content").map(|node| node.text().unwrap_or("").into());
            PatternRef::Text(MatrixText {
                text: content.unwrap_or(new.text),
                font: field("Font").into(),
                motion: match child_text(node, "Animation") {
                    None => new.motion,
                    Some("Horizontal") => TextMotion::Horizontal,
                    Some("Vertical") => TextMotion::Vertical,
                    Some(_) => TextMotion::Letters,
                },
                shift,
            })
        }
        Some("Image") => PatternRef::Picture(MatrixPicture {
            file: field("Filename").into(),
            motion: match field("Animation") {
                "Horizontal" => PictureMotion::Horizontal,
                "Vertical" => PictureMotion::Vertical,
                "Animation" => PictureMotion::Pages,
                _ => PictureMotion::Still,
            },
            shift,
        }),
        _ => PatternRef::Script(text(node).into()),
    }
}

/// Returns `None` if the fixture does not exist.
fn read_efx_fixture(show: &Show, node: Node) -> Option<EfxFixture> {
    let field = |name| child_text(node, name).map_or(0, number);
    let id = FixtureId(field("ID"));
    let fixture = show.fixtures.get(&id)?;
    let head_number = field("Head") as u16;
    let mut drives = match field("Mode") {
        1 => Drives::Dimmer,
        2 => Drives::Colour,
        _ => Drives::Position,
    };
    let def = show.definitions.get(&fixture.def)?;
    if let Some(head) = def.head(&fixture.mode, head_number)
        && !head.can(drives)
    {
        let others = [Drives::Position, Drives::Dimmer, Drives::Colour];
        drives = others.into_iter().find(|&other| head.can(other)).unwrap_or(drives);
    }
    Some(EfxFixture {
        fixture: id,
        head: head_number,
        drives,
        backward: child_text(node, "Direction") == Some("Backward"),
        start_offset: field("StartOffset").min(359) as u16,
    })
}

fn read_members(id: FunctionId, node: Node) -> Vec<FunctionId> {
    let mut members = Vec::new();
    for step in elements(node).filter(|child| child.tag_name().name() == "Step") {
        let member = FunctionId(number(text(step)));
        if member != id && !members.contains(&member) {
            members.push(member);
        }
    }
    members
}

fn read_steps<T>(node: Node, mut read: impl FnMut(Node, Speed, String) -> T) -> Vec<T> {
    let mut steps = Vec::new();
    for step in elements(node).filter(|child| child.tag_name().name() == "Step") {
        let mut speed = read_speed(step);
        if let Some(hold) = step.attribute("Hold").map(number) {
            // Values this high stand for "forever".
            let endless = hold > i32::MAX as u32;
            speed.duration = if endless { hold } else { speed.fade_in.wrapping_add(hold) };
        }
        let note = step.attribute("Note").unwrap_or_default().to_owned();
        let at = step.attribute("Number").map_or(0, number) as usize;
        steps.insert(at.min(steps.len()), read(step, speed, note));
    }
    steps
}

fn read_timeline(node: Node, skip: &mut impl FnMut(String)) -> Timeline {
    let mut timeline = Timeline::default();
    let mut tracks = Vec::new();
    for child in elements(node) {
        match child.tag_name().name() {
            "TimeDivision" => {
                let beats = match child.attribute("Type") {
                    Some("BPM_4_4") => 4,
                    Some("BPM_3_4") => 3,
                    Some("BPM_2_4") => 2,
                    _ => 0,
                };
                let first = &mut timeline.tempo.first;
                timeline.is_in_bars = beats > 0;
                first.beats_per_bar = beats.try_into().unwrap_or(first.beats_per_bar);
                let bpm = child.attribute("BPM").and_then(|bpm| bpm.trim().parse().ok());
                first.bpm = bpm.and_then(Bpm::whole).unwrap_or(first.bpm);
            }
            "Track" => {
                tracks.push((child.attribute("ID").map_or(0, number), read_track(child, skip)))
            }
            other => skip(format!("Function/Show/{other}")),
        }
    }
    // Like in QLC+, the numbers decide about the order.
    tracks.sort_by_key(|(id, _)| *id);
    timeline.tracks = tracks.into_iter().map(|(_, track)| track).collect();
    timeline
}

fn read_track(node: Node, skip: &mut impl FnMut(String)) -> Track {
    let read_item = |item: Node| {
        let field = |name| item.attribute(name).map_or(0, number);
        TimelineItem {
            function: FunctionId(field("ID")),
            start: field("StartTime"),
            duration: Some(field("Duration")).filter(|duration| *duration > 0),
            colour: item.attribute("Color").and_then(rgb),
            is_locked: item.has_attribute("Locked"),
        }
    };
    let mut items = Vec::new();
    for child in elements(node) {
        match child.tag_name().name() {
            "ShowFunction" => items.push(read_item(child)),
            // Old files only have the numbers.
            "Functions" => {
                let ids = text(child).split(',').filter(|id| !id.trim().is_empty());
                items.extend(ids.map(|id| TimelineItem {
                    function: FunctionId(number(id)),
                    start: 0,
                    duration: None,
                    colour: None,
                    is_locked: false,
                }));
            }
            other => skip(format!("Function/Show/Track/{other}")),
        }
    }
    Track {
        name: node.attribute("Name").unwrap_or_default().into(),
        is_muted: node.attribute("isMute").is_some_and(|mute| number(mute) != 0),
        scene: node.attribute("SceneID").map(|id| FunctionId(number(id))),
        items,
    }
}

fn read_audio(node: Node) -> Audio {
    let source = child(node, "Source");
    let field = |name| source.and_then(|source| source.attribute(name));
    let volume = field("Volume").and_then(|volume| volume.trim().parse::<f64>().ok());
    Audio {
        file: source.map_or("", text).into(),
        device: field("Device").unwrap_or_default().into(),
        volume: (volume.unwrap_or(1.0) * 100.0).round().clamp(0.0, 100.0) as u8,
        loops: child_text(node, "RunOrder") == Some("Loop"),
    }
}

fn read_video(node: Node) -> Video {
    let source = child(node, "Source");
    let field = |name| source.and_then(|source| source.attribute(name));
    let whole = |text: &str| text.trim().parse::<i32>().unwrap_or(0);
    let list = |name| field(name).map(|all| all.split(',').map(whole).collect::<Vec<_>>());
    let place = match list("Geometry").as_deref() {
        // QLC+ takes one without a size for none.
        Some(&[x, y, width, height]) if width > 0 && height > 0 => {
            Some(VideoPlace { x, y, width: width as u32, height: height as u32 })
        }
        _ => None,
    };
    Video {
        source: source.map_or("", text).into(),
        loops: child_text(node, "RunOrder") == Some("Loop"),
        view: VideoView {
            screen: field("Screen").map_or(0, number),
            full_screen: field("Fullscreen") == Some("1"),
            place,
            rotation: list("Rotation").and_then(|all| all.try_into().ok()).unwrap_or_default(),
            layer: field("ZIndex").map_or(0, whole),
        },
    }
}

fn read_speed(node: Node) -> Speed {
    let field = |name| node.attribute(name).map_or(0, number);
    Speed { fade_in: field("FadeIn"), fade_out: field("FadeOut"), duration: field("Duration") }
}

pub(crate) fn child_speed(node: Node) -> Option<Speed> {
    let speed = elements(node).filter(|child| child.tag_name().name() == "Speed").last();
    speed.map(read_speed)
}

fn read_timing(node: Node) -> Timing {
    let mut timing = Timing { duration: SpeedSource::Common, ..Timing::default() };
    for child in elements(node) {
        match child.tag_name().name() {
            "Direction" => timing.backward = text(child) == "Backward",
            "RunOrder" => {
                timing.order = match text(child) {
                    "SingleShot" => RunOrder::Once,
                    "PingPong" => RunOrder::PingPong,
                    "Random" => RunOrder::Random,
                    _ => RunOrder::Loop,
                }
            }
            "SpeedModes" => {
                let source = |name| match child.attribute(name) {
                    Some("Common") => SpeedSource::Common,
                    Some("PerStep") => SpeedSource::Step,
                    _ => SpeedSource::Function,
                };
                timing.fade_in = source("FadeIn");
                timing.fade_out = source("FadeOut");
                timing.duration = source("Duration");
            }
            _ => {}
        }
    }
    timing
}
