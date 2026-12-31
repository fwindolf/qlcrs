use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;

use qlcrs_core::{
    BeatSource, Beats, Bpm, ChannelDef, ChannelGroup, ChannelsGroup, ChannelsGroupId, Colour,
    DefKey, DeviceRef, Fixture, FixtureDef, FixtureGroup, FixtureId, FixtureMode, FunctionId,
    GroupHead, GroupId, GroupInput, Merge, Patch, Show, UNIVERSE_SIZE, Universe,
};
use roxmltree::Node;

use crate::console::read_console;
use crate::function::Functions;
use crate::stage::read_stage;
use crate::write::{Element, Original, Part, Parts};
use crate::xml::{child, child_name, child_text, elements, number, numbers, parse, text};
use crate::{Companion, Error, Library};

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
    /// The file beside the project could not be read.
    Companion { error: String },
    /// The response curve was not found, so the channel responds directly.
    UnknownModifier { fixture: String, modifier: String },
    /// The message was not found, so the controller may not light up.
    UnknownMidiTemplate { template: String },
    /// The input profile was not found, so its lights and the names of its controls are missing.
    UnknownProfile { profile: String },
    /// The script of the matrix was not found, so the matrix is left out.
    UnknownScript { id: FunctionId, name: String, script: String },
    /// The fixture shares DMX addresses with an earlier one. QLC+ drops it too.
    Overlapping { fixture: String },
    /// The function uses something that is not supported yet, so it is left out.
    Function { id: FunctionId, name: String, uses: String },
    /// The function has values for fixtures or channels that do not exist. QLC+ 4.14 may send
    /// them to the fixture at the next addresses, QLC+ 5 ignores them too.
    Values { id: FunctionId, name: String, count: usize },
    /// The function that starts with the show was left out or does not exist.
    Startup { id: FunctionId },
    /// The function was left out or does not exist, so the button or slider does nothing.
    WidgetFunction { widget: String, id: FunctionId },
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
                write!(
                    f,
                    "the fixture types of the show could not be read, so those of the library are used: {error}"
                )
            }
            Self::UnknownModifier { fixture, modifier } => {
                write!(f, "{fixture}: response curve {modifier} not found")
            }
            Self::UnknownMidiTemplate { template } => {
                write!(f, "MIDI template {template} not found")
            }
            Self::UnknownProfile { profile } => write!(f, "input profile {profile} not found"),
            Self::UnknownScript { name, script, .. } => {
                write!(f, "{name}: left out, because script {script} was not found")
            }
            Self::Overlapping { fixture } => {
                write!(f, "{fixture}: left out, because its addresses are taken")
            }
            Self::Startup { id } => {
                write!(f, "function {} does not start with the show, because it is missing", id.0)
            }
            Self::Function { name, uses, .. } => {
                write!(f, "{name}: left out, because {uses} is not supported yet")
            }
            Self::Values { name, count, .. } => {
                write!(f, "{name}: {count} values for channels that do not exist")
            }
            Self::Places { count } => {
                write!(f, "stage: {count} places of fixtures that do not exist")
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

/// Reads a `.qxw` file that has no companion.
pub fn read_project(file: &str, library: &Library) -> Result<Import, Error> {
    read_project_with(file, library, &Companion::default())
}

/// Reads a `.qxw` file. What the companion has comes before the library.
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
                let fixtures = || elements(part).filter(|node| node.tag_name().name() == "Fixture");
                let own = own_definitions(fixtures(), companion, library);
                for node in fixtures() {
                    import.read_fixture(node, library, &own, &mut skip);
                }
                for (key, def) in &own {
                    let is_other = library.get(key).is_some_and(|other| other != def);
                    if is_other && import.show.definitions.contains_key(key) {
                        import.skipped.push(Skipped::OtherDefinition { def: key.clone() });
                    }
                }
                for node in elements(part).filter(|node| node.tag_name().name() == "FixtureGroup") {
                    import.read_group(node);
                }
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
                            import.read_universes(node, library, &mut skip);
                        }
                        "Function" => functions.read(&import.show, library, node, &mut skip),
                        name => skip(name.to_owned()),
                    }
                }
                let (skipped, parts) = functions.finish(&mut import.show);
                import.skipped.extend(skipped);
                import.parts.extend(parts);
                let startup = part.attribute("Autostart").and_then(|id| id.parse().ok());
                // QLC+ writes the highest number for none.
                if let Some(id) = startup.filter(|id| *id != u32::MAX).map(FunctionId) {
                    match import.show.functions.contains_key(&id) {
                        true => import.show.startup = Some(id),
                        false => import.skipped.push(Skipped::Startup { id }),
                    }
                }
            }
            "VirtualConsole" => read_console(&mut import, part, &mut skip),
            name => skip(name.to_owned()),
        }
    }
    let unsupported =
        unsupported.into_iter().map(|(what, count)| Skipped::Unsupported { what, count });
    import.skipped.extend(unsupported);
    let parts = std::mem::take(&mut import.parts);
    let root = document.root_element();
    let mut file = Element::read(root, &parts);
    if let Some(namespace) = root.default_namespace() {
        file.attributes.insert(0, ("xmlns".into(), namespace.into()));
    }
    import.original = Original::new(file, import.show.clone());
    // The original does not have it, so the next file gets it again.
    companion.complete(&mut import.show, &import.original.places_from_qlc4());
    companion.complete_tempos(&mut import.show);
    Ok(import)
}

/// Manufacturer, model and mode.
fn fixture_type<'a>(node: Node<'a, '_>) -> (&'a str, &'a str, &'a str) {
    let name = |name| child_name(node, name).unwrap_or_default();
    (name("Manufacturer"), name("Model"), child_text(node, "Mode").unwrap_or_default())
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
        if let Some(other) = library.get(&key)
            && let Some(mode) = other.mode(mode)
        {
            take_mode(Arc::make_mut(def), other, mode);
        }
    }
    own
}

/// Adds a mode of another definition, with the channels as they are there.
fn take_mode(def: &mut FixtureDef, other: &FixtureDef, mode: &FixtureMode) {
    let mut channels = Vec::new();
    for channel in mode.channels.iter().filter_map(|&index| other.channels.get(index)) {
        let known = def.channels.iter().position(|known| known == channel);
        channels.push(known.unwrap_or_else(|| {
            let mut channel = channel.clone();
            // Files refer to channels by their names.
            let is_taken = |name: &str| def.channels.iter().any(|known| known.name == name);
            let mut names = (2..).map(|number| format!("{} ({number})", channel.name));
            if is_taken(&channel.name) {
                channel.name = names.find(|name| !is_taken(name)).expect("there is no last number");
            }
            def.channels.push(channel);
            def.channels.len() - 1
        }));
    }
    let mut physical = mode.physical.clone();
    if physical.is_none() && other.physical != def.physical {
        physical = Some(other.physical.clone());
    }
    def.modes.push(FixtureMode { channels, physical, ..mode.clone() });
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
    fn read_universes(&mut self, node: Node, library: &Library, skip: &mut impl FnMut(String)) {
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
            if node.attribute("Passthrough").is_some_and(|mode| !matches!(mode, "False" | "0")) {
                skip("Universe/Passthrough".into());
            }
            for patch in [&universe.input, &universe.feedback].into_iter().flatten() {
                let Some(name) = patch.options.get("initmessage") else { continue };
                if let Some(message) = library.midi_template(name) {
                    self.show.midi_templates.insert(name.clone(), message.clone());
                } else {
                    self.skipped.push(Skipped::UnknownMidiTemplate { template: name.clone() });
                }
            }
            if let Some(name) = &universe.profile {
                if let Some(profile) = library.profile(name) {
                    self.show.profiles.insert(name.clone(), profile.clone());
                } else {
                    self.skipped.push(Skipped::UnknownProfile { profile: name.clone() });
                }
            }
            let id = id.unwrap_or(index as u16);
            self.show.universes.insert(id, universe);
            self.parts.insert(node.id(), Part::Universe(id));
        }
    }

    /// Drops heads of fixtures that do not exist, because they have no effect.
    fn read_group(&mut self, node: Node) {
        let Some(id) = node.attribute("ID").and_then(|id| id.trim().parse().ok()) else { return };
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
        self.show.groups.insert(GroupId(id), group);
        self.parts.insert(node.id(), Part::Group(GroupId(id)));
    }

    /// Leaves out channels that do not exist, as QLC+ does.
    fn read_channels_group(&mut self, node: Node, skip: &mut impl FnMut(String)) {
        let id = node.attribute("ID").and_then(|id| id.trim().parse().ok());
        let Some(id) = id.filter(|id| *id != u32::MAX).map(ChannelsGroupId) else {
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

    fn read_fixture(
        &mut self,
        node: Node,
        library: &Library,
        own: &BTreeMap<DefKey, Arc<FixtureDef>>,
        skip: &mut impl FnMut(String),
    ) {
        let field = |name| child_text(node, name).unwrap_or_default();
        let id = FixtureId(number(field("ID")));
        let name = field("Name").to_owned();
        let count = number(field("Channels")).max(1) as usize;
        let mut address = number(field("Address"));
        if address as usize + count > UNIVERSE_SIZE {
            address = 0;
        }
        if child(node, "CrossUniverse").is_some() {
            skip("Fixture/CrossUniverse".into());
        }

        let (manufacturer, model, mode) = fixture_type(node);
        let key = DefKey(format!("{manufacturer}/{model}"));
        let known = own.get(&key).or_else(|| library.get(&key));
        let (def, mode) = match model {
            "Generic" => self.add_mode("Generic", "Generic", dimmers(count)),
            "RGBPanel" => self.add_mode("Generic", "RGBPanel", rgb_panel(mode, count)),
            _ => match known.filter(|def| def.mode(mode).is_some()) {
                Some(def) => {
                    self.show.definitions.entry(key.clone()).or_insert_with(|| def.clone());
                    (key, mode.to_owned())
                }
                None => {
                    self.skipped
                        .push(Skipped::UnknownFixtureType { fixture: name.clone(), def: key });
                    self.add_mode("Unknown", &format!("{manufacturer} {model}"), dimmers(count))
                }
            },
        };

        let mut modifiers = BTreeMap::new();
        for child in elements(node).filter(|child| child.tag_name().name() == "Modifier") {
            let modifier = child.attribute("Name").unwrap_or_default();
            let channel = child.attribute("Channel").map_or(0, number) as u16;
            if let Some(found) = library.modifier(modifier) {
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

    /// Adds a mode with its own channels, split into heads of the same size, to a definition that is not in the library.
    fn add_mode(
        &mut self,
        manufacturer: &str,
        model: &str,
        (name, channels, head_size): (String, Vec<ChannelDef>, usize),
    ) -> (DefKey, String) {
        let key = DefKey(format!("{manufacturer}/{model}"));
        let def = self.show.definitions.entry(key.clone()).or_insert_with(|| {
            Arc::new(FixtureDef {
                manufacturer: manufacturer.into(),
                model: model.into(),
                kind: "Dimmer".into(),
                ..FixtureDef::default()
            })
        });
        if def.mode(&name).is_none() {
            let def = Arc::make_mut(def);
            let first = def.channels.len();
            let heads: Vec<u16> = (0..channels.len() as u16).collect();
            let heads = heads.chunks(head_size).map(<[u16]>::to_vec).collect();
            def.channels.extend(channels);
            let channels = (first..def.channels.len()).collect();
            def.modes.push(FixtureMode {
                name: name.clone(),
                channels,
                heads,
                ..FixtureMode::default()
            });
        }
        (key, name)
    }
}

fn intensity(name: String, colour: Option<Colour>, fine: bool) -> ChannelDef {
    let group = ChannelGroup::Intensity;
    ChannelDef { name, group, colour, fine, ..ChannelDef::default() }
}

fn dimmers(count: usize) -> (String, Vec<ChannelDef>, usize) {
    let channels =
        (1..=count).map(|number| intensity(format!("Dimmer {number}"), None, false)).collect();
    (format!("{count} channels"), channels, 1)
}

/// `mode` is the order of the colours, such as `RGB`, `GRB` or `RGBW 16bit`.
fn rgb_panel(mode: &str, count: usize) -> (String, Vec<ChannelDef>, usize) {
    let (order, bits) = mode.split_once(' ').unwrap_or((mode, ""));
    let order = match order {
        "BGR" | "BRG" | "GBR" | "GRB" | "RBG" | "RGBW" => order,
        _ => "RGB",
    };
    let bytes: &[bool] = if bits == "16bit" { &[false, true] } else { &[false] };
    let pixels = count / (order.len() * bytes.len());
    let mut channels = Vec::new();
    for pixel in 1..=pixels {
        for letter in order.chars() {
            let (name, colour) = match letter {
                'R' => ("Red", Colour::Red),
                'G' => ("Green", Colour::Green),
                'B' => ("Blue", Colour::Blue),
                _ => ("White", Colour::White),
            };
            for &fine in bytes {
                let suffix = if fine { " fine" } else { "" };
                channels.push(intensity(format!("{name}{suffix} {pixel}"), Some(colour), fine));
            }
        }
    }
    (format!("{mode}, {pixels} pixels"), channels, order.len() * bytes.len())
}
