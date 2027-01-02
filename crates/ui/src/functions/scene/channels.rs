//! The channels of fixtures as a scene sees them: what they do, which of them belong together on
//! several fixtures, and what an edit of some of them changes.

use std::collections::{BTreeMap, BTreeSet};

use qlcrs_core::{ChannelDef, ChannelGroup, Colour, Fixture, FixtureId, Show, Values, inks};
use qlcrs_language::tr;

use crate::session::CopiedChannels;
use crate::shared::channel_mark::rgb_of;
use crate::shared::head_light::part;

/// A channel of a fixture, as its position there.
pub type Channel = (FixtureId, u16);

/// What a user thinks of as one thing, although it can take several channels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Aspect {
    Dimmer,
    Colour,
    Position,
    Shutter,
    Gobo,
    Beam,
    Speed,
    Effect,
    Other,
}

impl Aspect {
    pub const ALL: [Self; 9] = [
        Self::Dimmer,
        Self::Colour,
        Self::Position,
        Self::Shutter,
        Self::Gobo,
        Self::Beam,
        Self::Speed,
        Self::Effect,
        Self::Other,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Dimmer => tr!("Dimmer"),
            Self::Colour => tr!("Colour"),
            Self::Position => tr!("Position"),
            Self::Shutter => tr!("Shutter"),
            Self::Gobo => tr!("Gobo"),
            Self::Beam => tr!("Beam and prism"),
            Self::Speed => tr!("Speed"),
            Self::Effect => tr!("Effect"),
            Self::Other => tr!("Other"),
        }
    }

    pub fn of(channel: &ChannelDef) -> Self {
        match channel.group {
            ChannelGroup::Intensity if channel.colour.is_none() => Self::Dimmer,
            ChannelGroup::Intensity | ChannelGroup::Colour => Self::Colour,
            ChannelGroup::Pan | ChannelGroup::Tilt => Self::Position,
            ChannelGroup::Shutter => Self::Shutter,
            ChannelGroup::Gobo => Self::Gobo,
            ChannelGroup::Beam | ChannelGroup::Prism => Self::Beam,
            ChannelGroup::Speed => Self::Speed,
            ChannelGroup::Effect => Self::Effect,
            ChannelGroup::Maintenance | ChannelGroup::Nothing => Self::Other,
        }
    }
}

fn same_type(a: &Fixture, b: &Fixture) -> bool {
    a.def == b.def && a.mode == b.mode
}

/// The same channel on all of these fixtures that have exactly the same type and mode.
pub fn on_same_type(
    show: &Show,
    (id, channel): Channel,
    among: impl IntoIterator<Item = FixtureId>,
) -> Vec<Channel> {
    let Some(fixture) = show.fixtures.get(&id) else { return Vec::new() };
    let same =
        |other: &FixtureId| show.fixtures.get(other).is_some_and(|other| same_type(fixture, other));
    among.into_iter().filter(same).map(|other| (other, channel)).collect()
}

/// The channel that does the same on each of these fixtures, for those that have one. Of several,
/// such as the reds of a bar, it is the one with the same number.
pub fn on_each(
    show: &Show,
    (id, channel): Channel,
    among: impl IntoIterator<Item = FixtureId>,
) -> Vec<Channel> {
    let Some(fixture) = show.fixtures.get(&id) else { return Vec::new() };
    let Some(own) = show.channels(fixture) else { return Vec::new() };
    let Some(&wanted) = own.get(usize::from(channel)) else { return Vec::new() };
    let does_same = |other: &ChannelDef| {
        let key = |channel: &ChannelDef| (channel.group, channel.colour, channel.fine);
        // Everything in this group is something else, so only the name can tell.
        key(other) == key(wanted)
            && (wanted.group != ChannelGroup::Nothing || other.name == wanted.name)
    };
    let nth = own[..usize::from(channel)].iter().filter(|other| does_same(other)).count();
    let find = |other: FixtureId| {
        let patched = show.fixtures.get(&other)?;
        if same_type(fixture, patched) {
            return Some((other, channel));
        }
        let channels = show.channels(patched)?;
        let mut fitting = (0..).zip(channels).filter(|(_, other)| does_same(other));
        Some((other, fitting.nth(nth)?.0))
    };
    among.into_iter().filter_map(find).collect()
}

/// The channels of these fixtures for one thing.
pub fn of_aspect(
    show: &Show,
    aspect: Aspect,
    among: impl IntoIterator<Item = FixtureId>,
) -> Vec<Channel> {
    all_of(show, among)
        .into_iter()
        .filter(|&(id, channel)| {
            let fixture = &show.fixtures[&id];
            show.channels(fixture)
                .is_some_and(|channels| Aspect::of(channels[usize::from(channel)]) == aspect)
        })
        .collect()
}

pub fn all_of(show: &Show, among: impl IntoIterator<Item = FixtureId>) -> Vec<Channel> {
    let channels = |id: FixtureId| {
        let count = show.fixtures.get(&id).map_or(0, |fixture| show.channel_count(fixture));
        (0..count as u16).map(move |channel| (id, channel))
    };
    among.into_iter().flat_map(channels).collect()
}

/// The values that give this colour on fixtures that mix it, as 0xRRGGBB. As in QLC+, white, amber and
/// the like stay as they are.
pub fn mixed(
    show: &Show,
    among: impl IntoIterator<Item = FixtureId>,
    colour: u32,
) -> Vec<(Channel, u8)> {
    let [cyan, magenta, yellow] = inks(colour);
    let value = move |mixes| match mixes {
        Colour::Cyan => cyan,
        Colour::Magenta => magenta,
        Colour::Yellow => yellow,
        _ => part(mixes, colour),
    };
    let values = |id: FixtureId| {
        let parts = show.fixtures.get(&id).and_then(|fixture| parts(&show.channels(fixture)?));
        let parts = parts.unwrap_or_default().into_iter();
        parts.map(move |(channel, mixes)| ((id, channel), value(mixes))).collect::<Vec<_>>()
    };
    among.into_iter().flat_map(values).collect()
}

/// The colour that the first head of a fixture mixes with these values.
pub fn colour_of(show: &Show, id: FixtureId, value: impl Fn(Channel) -> u8) -> Option<u32> {
    let parts = parts(&show.channels(show.fixtures.get(&id)?)?)?;
    let first = |wanted| parts.iter().find(|(_, part)| *part == wanted);
    let level = |add, take| match (first(add), first(take)) {
        (Some((channel, _)), _) => Some(value((id, *channel))),
        (_, Some((channel, _))) => Some(u8::MAX - value((id, *channel))),
        (None, None) => None,
    };
    let red = level(Colour::Red, Colour::Cyan)?;
    let green = level(Colour::Green, Colour::Magenta)?;
    let blue = level(Colour::Blue, Colour::Yellow)?;
    Some(u32::from_be_bytes([0, red, green, blue]))
}

/// The light of the lamps beside those that mix, such as white and amber, if they are on.
pub fn more_light(show: &Show, set: &[Channel], value: impl Fn(Channel) -> u8) -> Vec<u32> {
    use Colour::{Blue, Cyan, Green, Magenta, Red, Yellow};
    let mut seen = Vec::new();
    let light = |&channel: &Channel| {
        let colour = show.channel(channel.0, channel.1)?.colour?;
        let mixes = matches!(colour, Red | Green | Blue | Cyan | Magenta | Yellow);
        // Of several heads, the first one.
        if mixes || seen.contains(&colour) {
            return None;
        }
        seen.push(colour);
        let level = u32::from(value(channel));
        let parts = rgb_of(colour).to_be_bytes().map(|part| (u32::from(part) * level / 255) as u8);
        (level > 0).then(|| u32::from_be_bytes(parts))
    };
    set.iter().filter_map(light).collect()
}

/// The channels that mix all colours together, cyan, magenta and yellow before red, green and blue.
fn parts(channels: &[&ChannelDef]) -> Option<Vec<(u16, Colour)>> {
    let of = |wanted: [Colour; 3]| {
        let found: Vec<_> = (0..)
            .zip(channels)
            .filter(|(_, channel)| channel.group == ChannelGroup::Intensity)
            .filter_map(|(at, channel)| Some((at, channel.colour?)))
            .filter(|(_, colour)| wanted.contains(colour))
            .collect();
        let has = |colour| found.iter().any(|(_, other)| *other == colour);
        wanted.into_iter().all(has).then_some(found)
    };
    of([Colour::Cyan, Colour::Magenta, Colour::Yellow])
        .or_else(|| of([Colour::Red, Colour::Green, Colour::Blue]))
}

/// Sets channels or, with `None`, leaves them to other functions. A fixture stays in the scene
/// without any channel, as in QLC+.
pub fn set(values: &mut Values, channels: &[Channel], value: Option<u8>) {
    for (fixture, channel) in channels {
        match value {
            Some(value) => _ = values.entry(*fixture).or_default().insert(*channel, value),
            // Leaving a channel alone brings no fixture into the scene.
            None => _ = values.get_mut(fixture).and_then(|fixture| fixture.remove(channel)),
        }
    }
}

/// Lets the scene control these channels. Those it controls already keep their value, the others
/// get the one that `last` knows or 0.
pub fn tick(values: &mut Values, channels: &[Channel], last: impl Fn(&Channel) -> Option<u8>) {
    for key @ (fixture, channel) in channels {
        let fixture = values.entry(*fixture).or_default();
        fixture.entry(*channel).or_insert_with(|| last(key).unwrap_or(0));
    }
}

/// What is different in `after`, which has the same fixtures.
pub fn changes(before: &Values, after: &Values) -> impl Iterator<Item = (Channel, Option<u8>)> {
    let in_fixture = |(&id, after): (&FixtureId, &BTreeMap<u16, u8>)| {
        let before = &before[&id];
        let channels: BTreeSet<_> = before.keys().chain(after.keys()).copied().collect();
        let changed =
            channels.into_iter().filter(|channel| before.get(channel) != after.get(channel));
        changed.map(|channel| ((id, channel), after.get(&channel).copied())).collect::<Vec<_>>()
    };
    after.iter().flat_map(in_fixture)
}

/// Gives a fixture the copied values and ticks, where it has the same channels.
pub fn copy(show: &Show, values: &mut Values, copied: &CopiedChannels, to: FixtureId) {
    for (channel, value) in copied {
        set(values, &on_each(show, *channel, [to]), *value);
    }
}

pub fn copied(values: &Values, channels: Vec<Channel>) -> CopiedChannels {
    let value = |(fixture, channel): Channel| values.get(&fixture)?.get(&channel).copied();
    channels.into_iter().map(|channel| (channel, value(channel))).collect()
}

/// Whether the scene controls all, some or none of these channels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ticked {
    All,
    Some,
    None,
}

pub fn ticked(values: &Values, channels: &[Channel]) -> Ticked {
    let is_set = |(fixture, channel): &Channel| {
        values.get(fixture).is_some_and(|fixture| fixture.contains_key(channel))
    };
    match channels.iter().map(is_set).collect::<BTreeSet<_>>() {
        found if found.len() == 2 => Ticked::Some,
        found if found.contains(&true) => Ticked::All,
        _ => Ticked::None,
    }
}

#[cfg(test)]
mod tests {
    use qlcrs_core::{Command, DefKey, FixtureDef, FixtureMode};

    use super::*;

    /// One fixture per entry, with these channels. Equal entries have the same type.
    fn show(fixtures: &[&[(ChannelGroup, Option<Colour>)]]) -> Show {
        let mut show = Show::default();
        for (index, channels) in (0..).zip(fixtures) {
            let def = FixtureDef {
                manufacturer: "Acme".into(),
                model: format!("{channels:?}"),
                kind: String::new(),
                channels: channels
                    .iter()
                    .map(|&(group, colour)| ChannelDef {
                        name: format!("{group:?}"),
                        group,
                        colour,
                        ..ChannelDef::default()
                    })
                    .collect(),
                modes: vec![FixtureMode {
                    name: "All".into(),
                    channels: (0..channels.len()).collect(),
                    ..FixtureMode::default()
                }],
                ..FixtureDef::default()
            };
            let fixture = Fixture {
                name: format!("F{index}"),
                def: DefKey::of(&def),
                mode: "All".into(),
                universe: 0,
                address: index as u16 * 10,
                merge: Default::default(),
                no_fade: Default::default(),
                modifiers: Default::default(),
            };
            let commands = [
                Command::PutDefinition(def.into()),
                Command::PutFixture(FixtureId(index), fixture),
            ];
            show.apply(&commands).unwrap();
        }
        show
    }

    const DIMMER: (ChannelGroup, Option<Colour>) = (ChannelGroup::Intensity, None);
    const RED: (ChannelGroup, Option<Colour>) = (ChannelGroup::Intensity, Some(Colour::Red));
    const GOBO: (ChannelGroup, Option<Colour>) = (ChannelGroup::Gobo, None);

    fn at(channels: &[(u32, u16)]) -> Vec<Channel> {
        channels.iter().map(|&(id, channel)| (FixtureId(id), channel)).collect()
    }

    #[test]
    fn only_the_same_type_and_what_does_the_same_belong_together() {
        let show = show(&[&[DIMMER, RED, RED], &[RED, GOBO, RED], &[DIMMER, RED, RED], &[GOBO]]);
        let all = || show.fixtures.keys().copied();
        let second_red = (FixtureId(0), 2);
        assert_eq!(on_same_type(&show, second_red, all()), at(&[(0, 2), (2, 2)]));
        assert_eq!(on_each(&show, second_red, all()), at(&[(0, 2), (1, 2), (2, 2)]));
        assert_eq!(of_aspect(&show, Aspect::Gobo, all()), at(&[(1, 1), (3, 0)]));
    }

    #[test]
    fn a_copy_takes_values_and_ticks_where_the_channels_fit() {
        let show = show(&[&[DIMMER, RED], &[RED, GOBO, DIMMER]]);
        let (from, to) = (FixtureId(0), FixtureId(1));
        let mut values = Values::from([(from, [(1, 200)].into()), (to, [(1, 7), (2, 9)].into())]);
        let source = copied(&values, all_of(&show, [from]));
        copy(&show, &mut values, &source, to);
        assert_eq!(values[&to], [(0, 200), (1, 7)].into(), "the gobo has no counterpart");
    }

    #[test]
    fn lamps_beside_the_mixed_colour_shine_in_their_own() {
        let light = |colour| (ChannelGroup::Intensity, Some(colour));
        let (white, amber) = (light(Colour::White), light(Colour::Amber));
        let show = show(&[&[RED, white, amber, white, DIMMER]]);
        let value = |(_, at): Channel| [255, 128, 0, 255, 255][usize::from(at)];
        let all = at(&[(0, 0), (0, 1), (0, 2), (0, 3), (0, 4)]);
        assert_eq!(
            more_light(&show, &all, value),
            [0x808080],
            "only what is on, of the first head"
        );
        assert!(more_light(&show, &all[..1], value).is_empty(), "the white is not in the scene");
    }

    #[test]
    fn a_colour_goes_to_every_head_that_mixes_it() {
        let light = |colour| (ChannelGroup::Intensity, Some(colour));
        let [red, green, blue] = [Colour::Red, Colour::Green, Colour::Blue].map(light);
        let [cyan, magenta, yellow] = [Colour::Cyan, Colour::Magenta, Colour::Yellow].map(light);
        let show = show(&[
            &[red, green, blue, light(Colour::White), red, green, blue],
            &[DIMMER, cyan, magenta, yellow],
            &[red, green],
        ]);
        let mixed = mixed(&show, show.fixtures.keys().copied(), 0xff8001);
        let values: Vec<_> = mixed.iter().map(|((id, at), value)| (id.0, *at, *value)).collect();
        let bar = [(0, 0, 255), (0, 1, 128), (0, 2, 1), (0, 4, 255), (0, 5, 128), (0, 6, 1)];
        assert_eq!(values, [&bar[..], &[(1, 1, 0), (1, 2, 127), (1, 3, 254)]].concat());
        let value = |channel| mixed.iter().find(|(at, _)| *at == channel).unwrap().1;
        for (id, colour) in [(0, Some(0xff8001)), (1, Some(0xff8001)), (2, None)] {
            assert_eq!(colour_of(&show, FixtureId(id), value), colour);
        }
        // Like QLC+, which leaves the black of a dark colour to the dimmer.
        let dark = super::mixed(&show, [FixtureId(1)], 0x800000);
        assert_eq!(dark.iter().map(|(_, value)| *value).collect::<Vec<_>>(), [0, 255, 255]);
    }

    #[test]
    fn changes_name_every_channel_once() {
        let id = FixtureId(1);
        let before = Values::from([(id, [(0, 1), (1, 2), (2, 3)].into())]);
        let after = Values::from([(id, [(0, 1), (1, 9), (3, 4)].into())]);
        let changes: Vec<_> = changes(&before, &after).collect();
        assert_eq!(changes, [((id, 1), Some(9)), ((id, 2), None), ((id, 3), Some(4))]);
    }
}
