//! The channels of fixtures as a scene sees them: what they do, which of them belong together on
//! several fixtures, and what an edit of some of them changes.

use std::collections::{BTreeMap, BTreeSet};

use qlcrs_core::{ChannelDef, ChannelGroup, Colour, Fixture, FixtureId, Show, Values};

use crate::icons::QlcIcon;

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
            Self::Dimmer => "Dimmer",
            Self::Colour => "Colour",
            Self::Position => "Position",
            Self::Shutter => "Shutter",
            Self::Gobo => "Gobo",
            Self::Beam => "Beam and prism",
            Self::Speed => "Speed",
            Self::Effect => "Effect",
            Self::Other => "Other",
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

/// How QLC+ marks a channel: with the colour it mixes in as 0xRRGGBB, or with an icon.
pub enum Mark {
    Colour(u32),
    Icon(QlcIcon),
}

pub fn mark_of(channel: &ChannelDef) -> Mark {
    let icon = match channel.group {
        ChannelGroup::Intensity => match channel.colour {
            Some(colour) => return Mark::Colour(rgb_of(colour)),
            None => QlcIcon::Intensity,
        },
        ChannelGroup::Colour => QlcIcon::ColourWheel,
        ChannelGroup::Gobo => QlcIcon::Gobo,
        ChannelGroup::Speed => QlcIcon::Speed,
        ChannelGroup::Pan => QlcIcon::Pan,
        ChannelGroup::Tilt => QlcIcon::Tilt,
        ChannelGroup::Shutter => QlcIcon::Shutter,
        ChannelGroup::Prism => QlcIcon::Prism,
        ChannelGroup::Beam => QlcIcon::Beam,
        ChannelGroup::Effect => QlcIcon::Effect,
        ChannelGroup::Maintenance => QlcIcon::Maintenance,
        ChannelGroup::Nothing => QlcIcon::Uncheck,
    };
    Mark::Icon(icon)
}

/// The colours of QLC+.
fn rgb_of(colour: Colour) -> u32 {
    match colour {
        Colour::Red => 0xff0000,
        Colour::Green => 0x00ff00,
        Colour::Blue => 0x0000ff,
        Colour::Cyan => 0x00ffff,
        Colour::Magenta => 0xff00ff,
        Colour::Yellow => 0xffff00,
        Colour::Amber => 0xff7e00,
        Colour::White => 0xffffff,
        Colour::Uv => 0x9400d3,
        Colour::Lime => 0xadff2f,
        Colour::Indigo => 0x4b0082,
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

/// Sets channels or, with `None`, leaves them to other functions. A fixture stays in the scene
/// without any channel, as in QLC+.
pub fn set(values: &mut Values, channels: &[Channel], value: Option<u8>) {
    for (fixture, channel) in channels {
        let fixture = values.entry(*fixture).or_default();
        match value {
            Some(value) => _ = fixture.insert(*channel, value),
            None => _ = fixture.remove(channel),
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

/// Copies the values and ticks of one fixture to others, where they have the same channels.
pub fn copy(show: &Show, values: &mut Values, from: FixtureId, copied: &Copied, to: FixtureId) {
    let all = all_of(show, [from]);
    for (channel, value) in all.into_iter().zip(copied) {
        set(values, &on_each(show, channel, [to]), *value);
    }
}

/// The value of each channel of a fixture, or `None` where the scene does not control it.
pub type Copied = Vec<Option<u8>>;

pub fn copied(show: &Show, values: &Values, from: FixtureId) -> Copied {
    let value = |(fixture, channel): Channel| values.get(&fixture)?.get(&channel).copied();
    all_of(show, [from]).into_iter().map(value).collect()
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
                        fine: false,
                        default: 0,
                        capabilities: Vec::new(),
                    })
                    .collect(),
                modes: vec![FixtureMode {
                    name: "All".into(),
                    channels: (0..channels.len()).collect(),
                    ..FixtureMode::default()
                }],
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
        let source = copied(&show, &values, from);
        copy(&show, &mut values, from, &source, to);
        assert_eq!(values[&to], [(0, 200), (1, 7)].into(), "the gobo has no counterpart");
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
