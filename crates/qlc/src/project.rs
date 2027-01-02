use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;

use qlcrs_core::{
    BeatSource, Beats, Bpm, ChannelsGroup, ChannelsGroupId, Cue, CueStack, CueStackId, DefKey,
    DeviceRef, DmxChannel, FOREVER, Fixture, FixtureDef, FixtureGroup, FixtureId, FunctionId,
    GenericMode, GroupHead, GroupId, GroupInput, Merge, Passthrough, Patch, Show, Speed,
    UNIVERSE_SIZE, Universe,
};
use roxmltree::Node;

use crate::console::read_console;
use crate::function::{Functions, child_speed};
use crate::stage::{drop_unknown_functions, read_stage};
use crate::write::{Element, Original, Part, Parts};
use crate::xml::{child, child_name, child_text, elements, number, numbers, parse, text};
use crate::{Companion, Error, Library};

/// Of cues that have no speed in the file.
const HELD: Speed = Speed { fade_in: 0, fade_out: 0, duration: FOREVER };

/// A project as far as QLCrs understands it.
#[derive(Clone, Debug, Default)]
pub struct Import {
    pub show: Show,
    /// What is in the file but not, or not exactly, in the show.
    pub skipped: Vec<Skipped>,
    /// Takes the show back to a file.
    pub original: Original,
    /// Which elements of the file are in the show.
    pub(crate) parts: Parts,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Skipped {
    /// A part of the file that is not supported yet, such as `Function/Chaser`.
    Unsupported { what: String, count: usize },
    /// The fixture works as plain dimmers because its definition was not found.
    UnknownFixtureType { fixture: String, def: DefKey },
    /// The show keeps the definition it was saved with, although the library has another one now.
    OtherDefinition { def: DefKey },
    /// What QLCrs keeps for the project could not be read.
    Companion { error: String },
    /// QLCrs kept more of it than QLC+ can, and that does not fit any more.
    ChangedInQlc { what: String },
    /// The response curve was not found, so the channel responds directly.
    UnknownModifier { fixture: String, modifier: String },
    /// The message was not found, so the controller may not light up.
    UnknownMidiTemplate { template: String },
    /// The input profile was not found, so its lights and the names of its controls are missing.
    UnknownProfile { profile: String },
    /// The drawing of a controller, because its profile is another one on this computer.
    Layout { profile: String },
    /// The scan of the room has no file, size or direction.
    Scan,
    /// A piece of the scanned room is not flat or has no size, or its room is left out.
    Surface { name: String },
    /// The script of the matrix was not found, so the matrix is left out.
    UnknownScript { id: FunctionId, name: String, script: String },
    /// A fixture, group, palette or function has the number that QLC+ uses for none.
    NoNumber { name: String },
    /// The fixture shares DMX addresses with an earlier one. QLC+ drops it too.
    Overlapping { fixture: String },
    /// The fixture has more channels than a universe, so it is left out.
    TooManyChannels { fixture: String },
    /// The fixture group has more columns or rows than QLC+ allows, so its matrices do nothing.
    LargeGroup { name: String },
    /// The fixture does not fit at its address, which is counted from 1. QLC+ moves it, too, unless
    /// it may be in two universes.
    Moved { fixture: String, address: u32 },
    /// The function uses something that is not supported yet, so it is left out.
    Function { id: FunctionId, name: String, uses: String },
    /// The function has values for fixtures or channels that do not exist. QLC+ 4.14 may send
    /// them to the fixture at the next addresses, QLC+ 5 ignores them too.
    Values { id: FunctionId, name: String, count: usize },
    /// The function that starts with the show was left out or does not exist.
    Startup { id: FunctionId },
    /// The function was left out or does not exist, so the button or slider does nothing.
    WidgetFunction { widget: String, id: FunctionId },
    /// The stage has pictures for functions that are not in the show. They stay in the file.
    Pictures { count: usize },
    /// The stage has places for fixtures that do not exist. QLC+ does not show them either.
    Places { count: usize },
    /// The channels group has channels that do not exist. QLC+ ignores them too.
    ChannelsGroup { name: String, count: usize },
    /// The slider controls channels of fixtures that do not exist. QLC+ ignores them too.
    WidgetChannels { widget: String, count: usize },
}

impl fmt::Display for Skipped {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported { what, count } => write!(f, "not supported yet: {what} ({count})"),
            Self::UnknownFixtureType { fixture, def } => {
                write!(f, "{fixture}: no definition for {}, so it works as plain dimmers", def.0)
            }
            Self::OtherDefinition { def } => {
                write!(f, "{}: the show keeps its own definition, the library has another", def.0)
            }
            Self::Companion { error } => {
                write!(f, "what QLCrs keeps with this project could not be read: {error}")
            }
            Self::ChangedInQlc { what } => {
                write!(f, "{what}: lost, because QLC+ has changed the project")
            }
            Self::UnknownModifier { fixture, modifier } => {
                write!(f, "{fixture}: response curve {modifier} not found")
            }
            Self::UnknownMidiTemplate { template } => {
                write!(f, "MIDI template {template} not found")
            }
            Self::Layout { profile } => {
                write!(f, "the layout of {profile} does not fit its input profile any more")
            }
            Self::Scan => write!(f, "the scan of the room is damaged and was left out"),
            Self::Surface { name } => write!(f, "surface {name} is damaged and was left out"),
            Self::UnknownProfile { profile } => write!(f, "input profile {profile} not found"),
            Self::UnknownScript { name, script, .. } => {
                write!(f, "{name}: left out, because script {script} was not found")
            }
            Self::NoNumber { name } => {
                write!(f, "{name}: left out, because the number {NONE} stands for nothing")
            }
            Self::Overlapping { fixture } => {
                write!(f, "{fixture}: left out, because its addresses are taken")
            }
            Self::TooManyChannels { fixture } => {
                write!(f, "{fixture}: left out, because it has more than {UNIVERSE_SIZE} channels")
            }
            Self::LargeGroup { name } => {
                write!(f, "{name}: this fixture group is too large, so its matrices do nothing")
            }
            Self::Moved { fixture, address } => {
                write!(f, "{fixture}: starts at address 1, because it does not fit at {address}")
            }
            Self::Startup { id } => {
                write!(f, "function {} does not start with the show, because it is missing", id.0)
            }
            Self::Function { name, uses, .. } => {
                write!(f, "{name}: left out, because {uses} is not supported yet")
            }
            Self::Values { name, count: 1, .. } => {
                write!(f, "{name}: 1 value for a channel that does not exist")
            }
            Self::Values { name, count, .. } => {
                write!(f, "{name}: {count} values for channels that do not exist")
            }
            Self::Places { count } => {
                write!(f, "stage: {count} places of fixtures that do not exist")
            }
            Self::Pictures { count } => {
                write!(f, "stage: {count} pictures of functions that are not in the show")
            }
            Self::WidgetFunction { widget, id } => {
                write!(f, "{widget}: does nothing, because function {} is missing", id.0)
            }
            Self::ChannelsGroup { name, count } => {
                write!(f, "{name}: {count} channels that do not exist")
            }
            Self::WidgetChannels { widget, count } => {
                write!(f, "{widget}: {count} channels that do not exist")
            }
        }
    }
}

/// QLC+ writes it where something refers to nothing.
pub(crate) const NONE: u32 = u32::MAX;

/// Whether this version of QLC+ has the console with pages and what came with it.
pub(crate) fn is_qlc5(version: &str) -> bool {
    let major = version.trim().split('.').next().and_then(|major| major.parse().ok());
    major.is_some_and(|major: u32| major >= 5)
}

/// Reads a `.qxw` file that has no companion beside it.
pub fn read_project(file: &str, library: &Library) -> Result<Import, Error> {
    let (companion, problem) = match Companion::in_project(file) {
        Ok(companion) => (companion.unwrap_or_default(), None),
        Err(problem) => (Companion::default(), Some(problem)),
    };
    let mut import = read_project_with(file, library, &companion)?;
    import.skipped.extend(problem.map(|error| Skipped::Companion { error }));
    Ok(import)
}

/// Reads a `.qxw` file. What `companion` has comes before the library, and what the file itself has
/// of it does not count.
pub fn read_project_with(
    file: &str,
    library: &Library,
    companion: &Companion,
) -> Result<Import, Error> {
    let document = parse(file, "Workspace")?;
    let mut import = Import::default();
    let mut unsupported = BTreeMap::new();
    let mut skip = |what: String| *unsupported.entry(what).or_insert(0) += 1;

    for part in elements(document.root_element()) {
        match part.tag_name().name() {
            "Creator" => {}
            "Engine" => {
                // Scenes refer to fixtures, so all fixtures come first.
                import.read_rig(part, library, companion, &mut skip);
                for node in elements(part).filter(|node| node.tag_name().name() == "ChannelsGroup")
                {
                    import.read_channels_group(node, &mut skip);
                }
                let mut functions = Functions::default();
                for node in elements(part).filter(|node| node.tag_name().name() == "Palette") {
                    functions.read_palette(&mut import.show, node, &mut skip);
                }
                for node in elements(part) {
                    match node.tag_name().name() {
                        "Fixture" | "FixtureGroup" | "ChannelsGroup" | "Palette" => {}
                        "Monitor" => read_stage(&mut import, node, &mut skip),
                        "InputOutputMap" => {
                            if let Some(node) = child(node, "BeatGenerator") {
                                import.show.beats = read_beats(node);
                            }
                            import.read_universes(node, library, companion, &mut skip);
                        }
                        "Function" => functions.read(&import.show, library, node, &mut skip),
                        name => skip(name.to_owned()),
                    }
                }
                let (skipped, parts) = functions.finish(&mut import.show);
                import.skipped.extend(skipped);
                import.parts.extend(parts);
                drop_unknown_functions(&mut import);
                let startup = part.attribute("Autostart").and_then(|id| id.parse().ok());
                if let Some(id) = startup.filter(|id| *id != NONE).map(FunctionId) {
                    match import.show.functions.contains_key(&id) {
                        true => import.show.startup = Some(id),
                        false => import.skipped.push(Skipped::Startup { id }),
                    }
                }
            }
            "VirtualConsole" => read_console(&mut import, library, part, &mut skip),
            "SimpleDesk" => {
                for node in elements(part) {
                    match node.tag_name().name() {
                        "Engine" => import.read_cue_stacks(node, &mut skip),
                        name => skip(format!("SimpleDesk/{name}")),
                    }
                }
            }
            name => skip(name.to_owned()),
        }
    }
    let unsupported =
        unsupported.into_iter().map(|(what, count)| Skipped::Unsupported { what, count });
    import.skipped.extend(unsupported);
    let parts = std::mem::take(&mut import.parts);
    let root = document.root_element();
    let mut content = Element::read(root, &parts);
    if let Some(namespace) = root.default_namespace() {
        content.attributes.insert(0, ("xmlns".into(), namespace.into()));
    }
    import.original = Original::new(content, file, import.show.clone());
    // The original does not have it, so the next file gets it again.
    let places = companion.complete(&mut import.show, &import.original.places_from_qlc4());
    let tempos = companion.complete_tempos(&mut import.show);
    let notes = companion.complete_notes(&mut import.show);
    let step_colours = companion.complete_step_colours(&mut import.show);
    let selections = companion.complete_selections(&mut import.show);
    let colours = companion.complete_colours(&mut import.show);
    let lost = places
        .into_iter()
        .chain(tempos)
        .chain(notes)
        .chain(step_colours)
        .chain(selections)
        .chain(colours);
    let lost = lost.map(|what| Skipped::ChangedInQlc { what });
    // What is new comes before what is missing each time.
    import.skipped.splice(..0, lost);
    let (skipped, spare) = companion.complete_spare(&mut import.show, library)?;
    import.skipped.extend(skipped);
    import.original.spare = spare;
    companion.complete_locks(&mut import.show);
    let misfits = companion.complete_layouts(&mut import.show);
    import.skipped.extend(misfits.into_iter().map(|profile| Skipped::Layout { profile }));
    companion.complete_looks(&mut import.show);
    if !companion.complete_scan(&mut import.show) {
        import.skipped.push(Skipped::Scan);
    }
    let damaged = companion.complete_surfaces(&mut import.show).into_iter();
    import.skipped.extend(damaged.map(|name| Skipped::Surface { name }));
    Ok(import)
}

/// Reads a `.qxfl` file, the fixtures and fixture groups that QLC+ 4 exports. The show has nothing else.
pub fn read_fixture_list(file: &str, library: &Library) -> Result<Import, Error> {
    let document = parse(file, "FixtureList")?;
    let mut import = Import::default();
    let mut unsupported = BTreeMap::new();
    let mut skip = |what: String| *unsupported.entry(what).or_insert(0) += 1;
    import.read_rig(document.root_element(), library, &Companion::default(), &mut skip);
    for node in elements(document.root_element()) {
        match node.tag_name().name() {
            "Creator" | "Fixture" | "FixtureGroup" => {}
            name => skip(name.to_owned()),
        }
    }
    let unsupported = unsupported.into_iter();
    import.skipped.extend(unsupported.map(|(what, count)| Skipped::Unsupported { what, count }));
    Ok(import)
}

/// Manufacturer, model and mode.
fn fixture_type<'a>(node: Node<'a, '_>) -> (&'a str, &'a str, &'a str) {
    let name = |name| child_name(node, name).unwrap_or_default();
    (name("Manufacturer"), name("Model"), name("Mode"))
}

/// The definitions of the companion. QLC+ may have added a fixture since, with a mode that only the
/// library knows. The definition gets that mode too, and everything else stays as it is.
fn own_definitions<'a>(
    fixtures: impl Iterator<Item = Node<'a, 'a>>,
    companion: &Companion,
    library: &Library,
) -> BTreeMap<DefKey, Arc<FixtureDef>> {
    let mut own = companion.definitions.clone();
    for (manufacturer, model, mode) in fixtures.map(fixture_type) {
        let key = DefKey(format!("{manufacturer}/{model}"));
        let Some(def) = own.get_mut(&key).filter(|def| def.mode(mode).is_none()) else { continue };
        if let Some(other) = library.get(&key) {
            Arc::make_mut(def).take_mode(other, mode);
        }
    }
    own
}

fn read_beats(node: Node) -> Beats {
    let source = match node.attribute("BeatType") {
        Some("Internal") => BeatSource::Internal,
        Some("Plugin") => BeatSource::Input,
        Some("Audio") => BeatSource::Audio,
        // QLC+ ignores the BPM too.
        _ => return Beats::default(),
    };
    let bpm = node.attribute("BPM").and_then(|bpm| bpm.trim().parse().ok());
    Beats { source, bpm: bpm.and_then(Bpm::whole).unwrap_or_default() }
}

fn read_patch(node: Node) -> Option<Patch> {
    // QLC+ writes "None" when it did not find the device.
    let field = |name| node.attribute(name).filter(|text| !text.is_empty() && *text != "None");
    let device = DeviceRef {
        id: field("UID").map(Into::into),
        name: field("Name").map(Into::into),
        line: field("Line").and_then(|line| line.trim().parse().ok()),
    };
    let options = child(node, "PluginParameters").map(|node| {
        let options = node.attributes();
        options.map(|option| (option.name().to_owned(), option.value().to_owned())).collect()
    });
    let adapter = field("Plugin")?.to_owned();
    Some(Patch { adapter, device, options: options.unwrap_or_default() })
}

impl Import {
    fn read_universes(
        &mut self,
        node: Node,
        library: &Library,
        companion: &Companion,
        skip: &mut impl FnMut(String),
    ) {
        let universes = elements(node).filter(|node| node.tag_name().name() == "Universe");
        for (index, node) in universes.enumerate() {
            let id = node.attribute("ID").and_then(|id| id.trim().parse().ok());
            let name = node.attribute("Name").unwrap_or_default().to_owned();
            let mut universe = Universe { name, ..Universe::default() };
            for part in elements(node) {
                match part.tag_name().name() {
                    "Output" => universe.outputs.extend(read_patch(part)),
                    "Feedback" => universe.feedback = read_patch(part),
                    "Input" => {
                        universe.input = read_patch(part);
                        let profile = part.attribute("Profile").filter(|name| *name != "None");
                        universe.profile = profile.map(Into::into);
                    }
                    name => skip(format!("Universe/{name}")),
                }
            }
            // QLC+ 4 cannot read what QLC+ 5 writes there, and turns it off.
            universe.passthrough = match node.attribute("Passthrough") {
                Some("True" | "1" | "HTP") => Some(Passthrough::Highest),
                Some("LTP") => Some(Passthrough::Latest),
                Some("Overwrite") => Some(Passthrough::Input),
                None | Some("False" | "0") => None,
                Some(_) => {
                    skip("Universe/Passthrough".into());
                    None
                }
            };
            for patch in [&universe.input, &universe.feedback].into_iter().flatten() {
                let Some(name) = patch.options.get("initmessage") else { continue };
                if let Some(message) = library.midi_template(name) {
                    self.show.midi_templates.insert(name.clone(), message.clone());
                } else {
                    self.skipped.push(Skipped::UnknownMidiTemplate { template: name.clone() });
                }
            }
            if let Some(name) = &universe.profile {
                // It describes a controller and not the show, so the one of this computer counts.
                let other = companion.profiles.iter().find(|other| other.name() == *name);
                if let Some(profile) = library.profile(name).or(other) {
                    self.show.profiles.insert(name.clone(), profile.clone());
                    if let Some(layout) = library.fitting_layout(profile) {
                        self.show.layouts.insert(name.clone(), layout.clone());
                    }
                } else {
                    self.skipped.push(Skipped::UnknownProfile { profile: name.clone() });
                }
            }
            let id = id.unwrap_or(index as u16);
            self.show.universes.insert(id, universe);
            self.parts.insert(node.id(), Part::Universe(id));
        }
    }

    /// The fixtures and fixture groups.
    fn read_rig(
        &mut self,
        part: Node,
        library: &Library,
        companion: &Companion,
        skip: &mut impl FnMut(String),
    ) {
        let fixtures = || elements(part).filter(|node| node.tag_name().name() == "Fixture");
        let own = own_definitions(fixtures(), companion, library);
        for node in fixtures() {
            self.read_fixture(node, library, companion, &own, skip);
        }
        for key in self.show.definitions.keys() {
            if let Some(look) = library.look(key) {
                self.show.looks.insert(key.clone(), look.clone());
            }
        }
        for (key, def) in &own {
            let is_other = library.get(key).is_some_and(|other| other != def);
            if is_other && self.show.definitions.contains_key(key) {
                self.skipped.push(Skipped::OtherDefinition { def: key.clone() });
            }
        }
        for node in elements(part).filter(|node| node.tag_name().name() == "FixtureGroup") {
            self.read_group(node);
        }
    }

    /// Drops heads of fixtures that do not exist, because they have no effect.
    fn read_group(&mut self, node: Node) {
        let Some(id) = node.attribute("ID").and_then(|id| id.trim().parse().ok()) else { return };
        if id == NONE {
            let name = child_text(node, "Name").unwrap_or_default().to_owned();
            self.skipped.push(Skipped::NoNumber { name });
            return;
        }
        let mut group = FixtureGroup::default();
        let mut heads = BTreeMap::new();
        for child in elements(node) {
            let field = |name| child.attribute(name).and_then(|text| text.trim().parse().ok());
            match child.tag_name().name() {
                "Name" => group.name = text(child).into(),
                "Size" => {
                    if let (Some(x), Some(y)) = (field("X"), field("Y")) {
                        (group.width, group.height) = (x, y);
                    }
                }
                "Head" => {
                    if let (Some(x), Some(y), Some(fixture)) =
                        (field("X"), field("Y"), field("Fixture"))
                    {
                        heads.insert((y, x), (FixtureId(fixture), number(text(child)) as u16));
                    }
                }
                _ => {}
            }
        }
        let heads =
            heads.into_iter().map(|((y, x), (fixture, head))| GroupHead { x, y, fixture, head });
        group.heads = heads.filter(|at| self.show.fixtures.contains_key(&at.fixture)).collect();
        if group.is_too_large() {
            self.skipped.push(Skipped::LargeGroup { name: group.name.clone() });
        }
        self.show.groups.insert(GroupId(id), group);
        self.parts.insert(node.id(), Part::Group(GroupId(id)));
    }

    /// Leaves out channels that do not exist, as QLC+ does.
    fn read_channels_group(&mut self, node: Node, skip: &mut impl FnMut(String)) {
        let id = node.attribute("ID").and_then(|id| id.trim().parse().ok());
        let Some(id) = id.filter(|id| *id != NONE).map(ChannelsGroupId) else {
            return skip("ChannelsGroup without a number".into());
        };
        let field = |name| node.attribute(name).map(number);
        let mut group = ChannelsGroup {
            name: node.attribute("Name").unwrap_or_default().to_owned(),
            level: field("Value").unwrap_or(0) as u8,
            input: match (field("InputUniverse"), field("InputChannel")) {
                (Some(universe), Some(channel)) if universe < u32::from(u16::MAX) => {
                    Some(GroupInput { universe: universe as u16, channel })
                }
                _ => None,
            },
            channels: Vec::new(),
        };
        let mut count = 0;
        for pair in numbers(text(node)).chunks(2) {
            let &[fixture, channel] = pair else { continue };
            let known = self.show.fixtures.get(&FixtureId(fixture));
            if known.is_some_and(|known| (channel as usize) < self.show.channel_count(known)) {
                group.channels.push((FixtureId(fixture), channel as u16));
            } else {
                count += 1;
            }
        }
        if count > 0 {
            let name = group.name.clone();
            self.skipped.push(Skipped::ChannelsGroup { name, count });
        }
        // QLC+ takes the last one of the same number, at the place of the first.
        match self.show.channels_groups.iter_mut().find(|(known, _)| *known == id) {
            Some((_, known)) => *known = group,
            None => self.show.channels_groups.push((id, group)),
        }
        self.parts.insert(node.id(), Part::ChannelsGroup(id));
    }

    fn read_cue_stacks(&mut self, engine: Node, skip: &mut impl FnMut(String)) {
        for node in elements(engine) {
            let id = node.attribute("ID").and_then(|id| id.trim().parse().ok());
            let Some(id) = id.filter(|id| *id != NONE).map(CueStackId) else {
                skip("CueStack without a number".into());
                continue;
            };
            let speed = child_speed(node).unwrap_or(HELD);
            let cues = elements(node).filter(|child| child.tag_name().name() == "Cue");
            let cues = cues.map(|node| {
                let values = elements(node).filter(|child| child.tag_name().name() == "Value");
                let values = values.filter_map(|value| {
                    let channel = value.attribute("Channel")?.trim().parse().ok()?;
                    let level: u32 = text(value).trim().parse().ok()?;
                    Some((DmxChannel(channel), level as u8))
                });
                Cue {
                    name: node.attribute("Name").unwrap_or_default().to_owned(),
                    speed: child_speed(node).unwrap_or(HELD),
                    values: values.collect(),
                }
            });
            // QLC+ takes the last one of the same number.
            self.show.cue_stacks.insert(id, CueStack { speed, cues: cues.collect() });
            self.parts.insert(node.id(), Part::CueStack(id));
        }
    }

    fn read_fixture(
        &mut self,
        node: Node,
        library: &Library,
        companion: &Companion,
        own: &BTreeMap<DefKey, Arc<FixtureDef>>,
        skip: &mut impl FnMut(String),
    ) {
        let field = |name| child_text(node, name).unwrap_or_default();
        let id = FixtureId(number(field("ID")));
        let name = field("Name").to_owned();
        if id.0 == NONE {
            self.skipped.push(Skipped::NoNumber { name });
            return;
        }
        let (manufacturer, model, mode) = fixture_type(node);
        let key = DefKey(format!("{manufacturer}/{model}"));
        let known = own.get(&key).or_else(|| library.get(&key));
        let known = known.filter(|def| def.mode(mode).is_some());
        let count = number(field("Channels")).max(1) as usize;
        // The others have as many as their definition says.
        let is_made_of_count = known.is_none() || matches!(model, "Generic" | "RGBPanel");
        if is_made_of_count && count > UNIVERSE_SIZE {
            self.skipped.push(Skipped::TooManyChannels { fixture: name });
            return;
        }
        let mut address = number(field("Address"));
        if address as usize + count > UNIVERSE_SIZE {
            self.skipped
                .push(Skipped::Moved { fixture: name.clone(), address: address.saturating_add(1) });
            address = 0;
        }
        if child(node, "CrossUniverse").is_some() {
            skip("Fixture/CrossUniverse".into());
        }

        let (def, mode) = match model {
            "Generic" => self.add_mode("Generic", "Generic", GenericMode::dimmers(count)),
            "RGBPanel" => {
                let mut pixels = GenericMode::pixels_in(mode, count);
                if let [Some(width), Some(height)] =
                    ["Width", "Height"].map(|it| child_text(node, it))
                {
                    pixels = pixels.with_size(number(width), number(height));
                }
                self.add_mode("Generic", "RGBPanel", pixels)
            }
            _ => match known {
                Some(def) => {
                    self.show.definitions.entry(key.clone()).or_insert_with(|| def.clone());
                    (key, mode.to_owned())
                }
                None => {
                    self.skipped
                        .push(Skipped::UnknownFixtureType { fixture: name.clone(), def: key });
                    self.add_mode(
                        "Unknown",
                        &format!("{manufacturer} {model}"),
                        GenericMode::dimmers(count),
                    )
                }
            },
        };

        let mut modifiers = BTreeMap::new();
        for child in elements(node).filter(|child| child.tag_name().name() == "Modifier") {
            let modifier = child.attribute("Name").unwrap_or_default();
            let channel = child.attribute("Channel").map_or(0, number) as u16;
            let own = companion.modifiers.iter().find(|own| own.name == modifier);
            if let Some(found) = own.or_else(|| library.modifier(modifier)) {
                self.show.modifiers.entry(modifier.into()).or_insert_with(|| found.clone());
                modifiers.insert(channel, modifier.into());
            } else {
                let (fixture, modifier) = (name.clone(), modifier.into());
                self.skipped.push(Skipped::UnknownModifier { fixture, modifier });
            }
        }

        let merge = BTreeMap::new();
        let no_fade = BTreeSet::new();
        let universe = number(field("Universe")) as u16;
        let address = address as u16;
        let mut fixture = Fixture { name, def, mode, universe, address, merge, no_fade, modifiers };
        let channels = self.show.channel_count(&fixture) as u16;
        // Lists left over from a larger mode have too many entries. QLC+ ignores those lists.
        let list = |name| {
            let numbers = numbers(field(name));
            let fits = numbers.len() <= channels as usize;
            numbers.into_iter().filter(move |_| fits).map(|channel| channel as u16)
        };
        fixture.no_fade = list("ExcludeFade").collect();
        for (name, rule) in [("ForcedHTP", Merge::Htp), ("ForcedLTP", Merge::Ltp)] {
            fixture.merge.extend(list(name).map(|channel| (channel, rule)));
        }
        fixture.merge.retain(|&channel, _| channel < channels);
        fixture.no_fade.retain(|&channel| channel < channels);
        fixture.modifiers.retain(|&channel, _| channel < channels);
        if self.show.fixtures.contains_key(&id) || self.overlaps(&fixture) {
            self.skipped.push(Skipped::Overlapping { fixture: fixture.name });
        } else {
            self.show.fixtures.insert(id, fixture);
            self.parts.insert(node.id(), Part::Fixture(id));
        }
    }

    fn overlaps(&self, fixture: &Fixture) -> bool {
        let range = |fixture: &Fixture| {
            let start = fixture.address as usize;
            start..start + self.show.channel_count(fixture)
        };
        let wanted = range(fixture);
        wanted.end > UNIVERSE_SIZE
            || self.show.fixtures.values().any(|other| {
                let used = range(other);
                other.universe == fixture.universe
                    && wanted.start < used.end
                    && used.start < wanted.end
            })
    }

    /// For a fixture that has no definition in the library.
    fn add_mode(&mut self, manufacturer: &str, model: &str, mode: GenericMode) -> (DefKey, String) {
        let key = DefKey::new(manufacturer, model);
        let def = self.show.definitions.entry(key.clone());
        let def = def.or_insert_with(|| Arc::new(FixtureDef::generic(manufacturer, model)));
        let name = mode.name.clone();
        mode.add_to(def);
        (key, name)
    }
}
