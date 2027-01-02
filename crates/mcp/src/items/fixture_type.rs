use std::sync::Arc;

use qlcrs_core::{
    Capability, ChannelDef, ChannelGroup, Colour, Command, DefKey, FixtureDef, FixtureMode, Part,
    Physical,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Fields, needed};
use crate::draft::Draft;
use crate::values::{Level, from_one, parse, set, write};

#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct TypeFields {
    manufacturer: Option<String>,
    model: Option<String>,
    r#type: Option<String>,
    channels: Option<Vec<ChannelFields>>,
    modes: Option<Vec<ModeFields>>,
    physical: Option<Physical>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ChannelFields {
    name: String,
    group: Option<String>,
    colour: Option<String>,
    fine: Option<bool>,
    default: Option<Level>,
    ranges: Option<Vec<RangeFields>>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RangeFields {
    from: Level,
    to: Level,
    name: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ModeFields {
    name: String,
    channels: Vec<String>,
    /// The channels of each head by their numbers in the mode.
    heads: Option<Vec<Vec<u32>>>,
}

pub fn put(draft: &mut Draft, old: Option<&DefKey>, fields: Fields) -> Result<Part, String> {
    let fields: TypeFields = parse(fields)?;
    let mut def = match old {
        Some(key) => FixtureDef::clone(&draft.show.definitions[key]),
        None => FixtureDef {
            manufacturer: needed(fields.manufacturer.clone(), "manufacturer")?,
            model: needed(fields.model.clone(), "model")?,
            kind: needed(fields.r#type.clone(), "type")?,
            ..FixtureDef::default()
        },
    };
    set(&mut def.manufacturer, fields.manufacturer);
    set(&mut def.model, fields.model);
    let key = DefKey::of(&def);
    match old {
        Some(old) if *old != key => {
            return Err("A fixture type keeps its manufacturer and model. Add another one.".into());
        }
        None if draft.show.definitions.contains_key(&key) => {
            return Err(format!("The show has {} already. Change that one.", def.title()));
        }
        _ => {}
    }
    set(&mut def.kind, fields.r#type);
    set(&mut def.physical, fields.physical);
    // By their names, because the numbers can change with the channels.
    let names = |mode: &FixtureMode| -> Vec<String> {
        mode.channels.iter().map(|at| def.channels[*at].name.clone()).collect()
    };
    let mut modes: Vec<_> = def.modes.iter().map(|mode| (names(mode), mode.clone())).collect();
    if let Some(channels) = fields.channels {
        let channels = channels.into_iter().map(|channel| channel.read(&def));
        def.channels = channels.collect::<Result<_, _>>()?;
    }
    if let Some(new) = fields.modes {
        let new = new.into_iter().map(|mode| {
            let known = def.mode(&mode.name).cloned().unwrap_or_default();
            let heads = mode.heads.map(read_heads).transpose()?;
            let heads = heads.unwrap_or_else(|| known.heads.clone());
            Ok((mode.channels, FixtureMode { name: mode.name, heads, ..known }))
        });
        modes = new.collect::<Result<_, String>>()?;
    }
    let modes = modes.into_iter().map(|(names, mode)| {
        let place = |name: &String| {
            let place = def.channels.iter().position(|channel| channel.name == *name);
            place.ok_or_else(|| format!("Mode {} has an unknown channel \"{name}\".", mode.name))
        };
        let channels = names.iter().map(place).collect::<Result<_, _>>()?;
        Ok(FixtureMode { channels, ..mode })
    });
    def.modes = modes.collect::<Result<_, String>>()?;
    let problems = def.problems();
    if !problems.is_empty() {
        let problems: Vec<_> = problems.iter().map(ToString::to_string).collect();
        return Err(problems.join(" "));
    }
    draft.run(vec![Command::PutDefinition(Arc::new(def))])?;
    Ok(Part::Definition(key))
}

fn read_heads(heads: Vec<Vec<u32>>) -> Result<Vec<Vec<u16>>, String> {
    let head = |head: Vec<u32>| head.into_iter().map(|at| from_one(at, "channel")).collect();
    heads.into_iter().map(head).collect()
}

impl ChannelFields {
    /// What the agent does not know of a channel with this name stays.
    fn read(self, def: &FixtureDef) -> Result<ChannelDef, String> {
        let known = def.channels.iter().find(|channel| channel.name == self.name);
        let mut channel = known.cloned().unwrap_or_default();
        channel.name = self.name;
        if let Some(name) = self.group {
            channel.group = ChannelGroup::named(&name).ok_or_else(|| {
                let names = ChannelGroup::ALL.map(ChannelGroup::name).join(", ");
                format!("\"{name}\" is no group of channels. There are: {names}.")
            })?;
        }
        if let Some(name) = self.colour {
            channel.colour = Some(Colour::named(&name).ok_or_else(|| {
                let names = Colour::ALL.map(Colour::name).join(", ");
                format!("\"{name}\" is no colour of a channel. There are: {names}.")
            })?);
        }
        set(&mut channel.fine, self.fine);
        set(&mut channel.default, self.default.map(|level| level.0));
        if let Some(ranges) = self.ranges {
            let ranges = ranges.into_iter().map(|RangeFields { from, to, name }| {
                let (min, max) = (from.0, to.0);
                let mut known = channel.capabilities.iter();
                let known = known.find(|it| (it.min, it.max, &it.name) == (min, max, &name));
                known.cloned().unwrap_or(Capability { min, max, name, ..Capability::default() })
            });
            channel.capabilities = ranges.collect();
        }
        Ok(channel)
    }
}

pub fn read(def: &FixtureDef) -> Value {
    let channels = def.channels.iter().map(|channel| {
        let ranges = channel.capabilities.iter().map(|it| RangeFields {
            from: Level(it.min),
            to: Level(it.max),
            name: it.name.clone(),
        });
        ChannelFields {
            name: channel.name.clone(),
            group: Some(channel.group.name().into()),
            colour: channel.colour.map(|colour| colour.name().into()),
            fine: channel.fine.then_some(true),
            default: Some(Level(channel.default)).filter(|level| level.0 > 0),
            ranges: Some(ranges.collect()).filter(|ranges: &Vec<_>| !ranges.is_empty()),
        }
    });
    let modes = def.modes.iter().map(|mode| {
        let heads = mode.heads.iter().map(|head| head.iter().map(|at| u32::from(*at) + 1));
        let heads: Vec<Vec<_>> = heads.map(Iterator::collect).collect();
        ModeFields {
            name: mode.name.clone(),
            channels: mode.channels.iter().map(|at| def.channels[*at].name.clone()).collect(),
            heads: Some(heads).filter(|heads| !heads.is_empty()),
        }
    });
    write(TypeFields {
        manufacturer: Some(def.manufacturer.clone()),
        model: Some(def.model.clone()),
        r#type: Some(def.kind.clone()),
        channels: Some(channels.collect()),
        modes: Some(modes.collect()),
        physical: Some(def.physical.clone()),
    })
}
