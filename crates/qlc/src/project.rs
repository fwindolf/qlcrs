use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use qlcrs_core::{
    ChannelDef, ChannelGroup, Colour, DefKey, Fixture, FixtureDef, FixtureId, FixtureMode, Merge,
    Scene, SceneId, Show, UNIVERSE_SIZE,
};
use roxmltree::Node;

use crate::xml::{child, child_text, elements, number, numbers, parse, text};
use crate::{Error, Library};

/// A project as far as QLCrs understands it.
#[derive(Clone, Debug, Default)]
pub struct Import {
    pub show: Show,
    /// What is in the file but not, or not exactly, in the show.
    pub skipped: Vec<Skipped>,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Skipped {
    /// A part of the file that is not supported yet, such as `Function/Chaser`.
    Unsupported { what: String, count: usize },
    /// The fixture works as plain dimmers because its definition was not found.
    UnknownFixtureType { fixture: String, def: DefKey },
    /// The response curve was not found, so the channel responds directly.
    UnknownModifier { fixture: String, modifier: String },
    /// The fixture shares DMX addresses with an earlier one. QLC+ drops it too.
    Overlapping { fixture: String },
    /// The scene uses something that is not supported yet, so it is left out.
    Scene { id: SceneId, name: String, uses: String },
}

/// Reads a `.qxw` file.
pub fn read_project(file: &str, library: &Library) -> Result<Import, Error> {
    let document = parse(file, "Workspace")?;
    let mut import = Import::default();
    let mut unsupported = BTreeMap::new();
    let mut skip = |what: String| *unsupported.entry(what).or_insert(0) += 1;

    for part in elements(document.root_element()) {
        match part.tag_name().name() {
            "Creator" => {}
            "Engine" => {
                // Scenes refer to fixtures, so all fixtures come first.
                for node in elements(part).filter(|node| node.tag_name().name() == "Fixture") {
                    import.read_fixture(node, library, &mut skip);
                }
                for node in elements(part) {
                    match (node.tag_name().name(), node.attribute("Type")) {
                        ("Fixture", _) => {}
                        ("Function", Some("Scene")) => import.read_scene(node),
                        ("Function", kind) => skip(format!("Function/{}", kind.unwrap_or("?"))),
                        (name, _) => skip(name.to_owned()),
                    }
                }
            }
            name => skip(name.to_owned()),
        }
    }
    let unsupported =
        unsupported.into_iter().map(|(what, count)| Skipped::Unsupported { what, count });
    import.skipped.extend(unsupported);
    Ok(import)
}

impl Import {
    fn read_fixture(&mut self, node: Node, library: &Library, skip: &mut impl FnMut(String)) {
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

        let (manufacturer, model, mode) = (field("Manufacturer"), field("Model"), field("Mode"));
        let key = DefKey(format!("{manufacturer}/{model}"));
        let (def, mode) = match model {
            "Generic" => self.add_mode("Generic", "Generic", dimmers(count)),
            "RGBPanel" => self.add_mode("Generic", "RGBPanel", rgb_panel(mode, count)),
            _ => match library.get(&key).filter(|def| def.mode(mode).is_some()) {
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

    /// Adds a mode with its own channels to a definition that is not in the library.
    fn add_mode(
        &mut self,
        manufacturer: &str,
        model: &str,
        (name, channels): (String, Vec<ChannelDef>),
    ) -> (DefKey, String) {
        let key = DefKey(format!("{manufacturer}/{model}"));
        let def = self.show.definitions.entry(key.clone()).or_insert_with(|| {
            Arc::new(FixtureDef {
                manufacturer: manufacturer.into(),
                model: model.into(),
                kind: "Dimmer".into(),
                channels: Vec::new(),
                modes: Vec::new(),
            })
        });
        if def.mode(&name).is_none() {
            let def = Arc::make_mut(def);
            let first = def.channels.len();
            def.channels.extend(channels);
            let channels = (first..def.channels.len()).collect();
            def.modes.push(FixtureMode { name: name.clone(), channels });
        }
        (key, name)
    }

    fn read_scene(&mut self, node: Node) {
        let id = SceneId(node.attribute("ID").map_or(0, number));
        let name = node.attribute("Name").unwrap_or_default().to_owned();
        let mut scene = Scene { name, ..Scene::default() };
        let mut uses = BTreeSet::new();
        if node.attribute("BlendMode").is_some_and(|mode| mode != "Normal") {
            uses.insert("BlendMode");
        }
        for child in elements(node) {
            match child.tag_name().name() {
                "Speed" => {
                    scene.fade_in_ms = child.attribute("FadeIn").map_or(0, number);
                    scene.fade_out_ms = child.attribute("FadeOut").map_or(0, number);
                }
                // Projects of QLC+ 3 keep their fade times in shared buses.
                "Bus" => {
                    uses.insert("Bus");
                }
                "Tempo" if text(child) == "Beats" => {
                    uses.insert("Beats");
                }
                "FixtureVal" => {
                    let fixture = child.attribute("ID").map_or(0, number);
                    for &[channel, value] in numbers(text(child)).as_chunks::<2>().0 {
                        self.set(&mut scene, fixture, channel, value);
                    }
                }
                // Written by old versions.
                "Value" => {
                    let field = |name| child.attribute(name).map_or(0, number);
                    self.set(&mut scene, field("Fixture"), field("Channel"), number(text(child)));
                }
                "Palette" => {
                    uses.insert("Palette");
                }
                _ => {}
            }
        }
        if uses.is_empty() {
            self.show.scenes.entry(id).or_insert(scene);
        } else {
            let uses = Vec::from_iter(uses).join(", ");
            self.skipped.push(Skipped::Scene { id, name: scene.name, uses });
        }
    }

    /// Ignores fixtures and channels that do not exist, which old projects often still mention.
    fn set(&self, scene: &mut Scene, fixture: u32, channel: u32, value: u32) {
        let id = FixtureId(fixture);
        let channels =
            self.show.fixtures.get(&id).map_or(0, |fixture| self.show.channel_count(fixture));
        if (channel as usize) < channels {
            scene.values.entry(id).or_default().insert(channel as u16, value as u8);
        }
    }
}

fn intensity(name: String, colour: Option<Colour>, fine: bool) -> ChannelDef {
    let group = ChannelGroup::Intensity;
    ChannelDef { name, group, colour, fine, default: 0, capabilities: Vec::new() }
}

fn dimmers(count: usize) -> (String, Vec<ChannelDef>) {
    let channels =
        (1..=count).map(|number| intensity(format!("Dimmer {number}"), None, false)).collect();
    (format!("{count} channels"), channels)
}

/// `mode` is the order of the colours, such as `RGB`, `GRB` or `RGBW 16bit`.
fn rgb_panel(mode: &str, count: usize) -> (String, Vec<ChannelDef>) {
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
    (format!("{mode}, {pixels} pixels"), channels)
}
