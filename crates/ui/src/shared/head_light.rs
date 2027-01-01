//! Lights the heads whose positions somebody sets, to see where they point. What is edited gets none
//! of these values.

use std::collections::BTreeMap;

use qlcrs_core::{Capability, ChannelDef, ChannelGroup, Colour, FixtureId, Show, Shows, Values};

/// One after the other, so that heads next to each other can be told apart.
const COLOURS: [u32; 8] =
    [0xffffff, 0xff0000, 0x00ff00, 0x0000ff, 0xff7e00, 0xff00ff, 0x00ffff, 0xffff00];
const WHITE: u32 = COLOURS[0];
/// Colours of wheels that are closer to each other look the same on stage, as a squared distance.
const ALIKE: u32 = 5000;

/// Why a head shows nothing although it has a position.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dark {
    /// What is edited closes its dimmer or shutter, or has all its colours at 0.
    Set,
    /// The fixture definition does not tell what opens it.
    Unknown,
}

/// What makes a fixture visible.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lit {
    pub values: BTreeMap<u16, u8>,
    /// As 0xRRGGBB, unless the values or the lamp decide it.
    pub colour: Option<u32>,
    pub dark: Option<Dark>,
}

/// The fixtures whose pan or tilt is in `values`, in this order. Channels that are in there, too,
/// stay as they are.
pub fn light(
    show: &Show,
    fixtures: impl IntoIterator<Item = FixtureId>,
    values: &Values,
    a_colour_for_each: bool,
) -> BTreeMap<FixtureId, Lit> {
    let mut colours = COLOURS.into_iter().cycle();
    let mut taken = Vec::new();
    let lit = fixtures.into_iter().filter_map(|id| {
        let set = values.get(&id)?;
        let channels = show.channels(show.fixtures.get(&id)?)?;
        let moves =
            |channel: &ChannelDef| matches!(channel.group, ChannelGroup::Pan | ChannelGroup::Tilt);
        if !numbered(&channels).any(|(at, channel)| moves(channel) && set.contains_key(&at)) {
            return None;
        }
        let wanted = if a_colour_for_each { colours.next()? } else { WHITE };
        let lit = lit(&channels, set, wanted, &taken);
        if a_colour_for_each {
            taken.extend(lit.colour);
        }
        Some((id, lit))
    });
    lit.collect()
}

fn numbered<'a>(channels: &'a [&ChannelDef]) -> impl Iterator<Item = (u16, &'a ChannelDef)> {
    (0..).zip(channels.iter().copied())
}

fn lit(channels: &[&ChannelDef], set: &BTreeMap<u16, u8>, wanted: u32, taken: &[u32]) -> Lit {
    let mut lit = Lit { dark: dark(channels, set), ..Lit::default() };
    let free = || numbered(channels).filter(|(at, _)| !set.contains_key(at));
    for (at, channel) in free() {
        let value = match channel.group {
            ChannelGroup::Intensity if channel.colour.is_none() => full(channel),
            ChannelGroup::Shutter if !channel.fine => open(channel),
            _ => None,
        };
        lit.values.extend(value.map(|value| (at, value)));
    }
    let colours = |channel: &ChannelDef| {
        channel.colour.is_some() || channel.group == ChannelGroup::Colour && !channel.fine
    };
    if numbered(channels).any(|(at, channel)| colours(channel) && set.contains_key(&at)) {
        return lit;
    }
    let can_mix = [Colour::Red, Colour::Cyan]
        .iter()
        .any(|first| channels.iter().any(|channel| channel.colour == Some(*first)));
    for (at, channel) in free() {
        let value = match channel.colour {
            Some(colour) => part(colour, wanted),
            None if !colours(channel) => continue,
            // At 0 the colour is mixed.
            None if can_mix => 0,
            None => {
                let Some((value, colour)) = nearest(&channel.capabilities, wanted, taken) else {
                    continue;
                };
                // A second wheel would only take light away.
                let is_first = lit.colour.is_none();
                lit.colour.get_or_insert(colour);
                if is_first { value } else { 0 }
            }
        };
        lit.values.insert(at, value);
    }
    if can_mix {
        lit.colour = Some(wanted);
    }
    lit
}

fn dark(channels: &[&ChannelDef], set: &BTreeMap<u16, u8>) -> Option<Dark> {
    let rough = || numbered(channels).filter(|(_, channel)| !channel.fine);
    let all_at_0 = |is_light: &dyn Fn(&ChannelDef) -> bool| {
        let mut lights = rough().filter(|(_, channel)| is_light(channel)).peekable();
        lights.peek().is_some() && lights.all(|(at, _)| set.get(&at) == Some(&0))
    };
    let is_dimmer =
        |channel: &ChannelDef| channel.group == ChannelGroup::Intensity && channel.colour.is_none();
    let adds = |channel: &ChannelDef| {
        let takes_away = [Colour::Cyan, Colour::Magenta, Colour::Yellow];
        channel.colour.is_some_and(|colour| !takes_away.contains(&colour))
    };
    // As soon as one of them is set, the light leaves all of them alone.
    let mut set_colours =
        rough().filter_map(|(at, channel)| set.get(&at).filter(|_| adds(channel)));
    let has_no_colour = set_colours.next() == Some(&0) && set_colours.all(|value| *value == 0);
    let closes =
        |range: &Capability| range.preset == "ShutterClose" || says(range, &["clos", "blackout"]);
    let is_closed = |(at, channel): (u16, &ChannelDef)| {
        let value = set.get(&at).filter(|_| channel.group == ChannelGroup::Shutter);
        value.is_some_and(|value| {
            let mut ranges = channel.capabilities.iter();
            ranges.any(|range| (range.min..=range.max).contains(value) && closes(range))
        })
    };
    if all_at_0(&is_dimmer) || has_no_colour || rough().any(is_closed) {
        return Some(Dark::Set);
    }
    let is_unknown = rough().any(|(at, channel)| {
        !set.contains_key(&at)
            && (is_dimmer(channel) && full(channel).is_none()
                || channel.group == ChannelGroup::Shutter
                    && open(channel).is_none()
                    && channel.capabilities.iter().any(closes))
    });
    is_unknown.then_some(Dark::Unknown)
}

/// How much of a colour a lamp needs for another one.
pub fn part(colour: Colour, wanted: u32) -> u8 {
    let [_, red, green, blue] = wanted.to_be_bytes();
    let only = |other| if wanted == other { u8::MAX } else { 0 };
    match colour {
        Colour::Red => red,
        Colour::Green => green,
        Colour::Blue => blue,
        Colour::Cyan => u8::MAX - red,
        Colour::Magenta => u8::MAX - green,
        Colour::Yellow => u8::MAX - blue,
        Colour::White => only(WHITE),
        Colour::Amber => only(0xff7e00),
        Colour::Uv | Colour::Lime | Colour::Indigo => 0,
    }
}

fn middle(range: &Capability) -> u8 {
    // A definition can have the two the wrong way round.
    range.min.midpoint(range.max)
}

fn apart(one: u32, other: u32) -> u32 {
    let parts = one.to_be_bytes().into_iter().zip(other.to_be_bytes());
    parts.map(|(a, b)| u32::from(a.abs_diff(b)).pow(2)).sum()
}

/// The value of a wheel for the colour that is most like this one, and that colour. One that no other
/// head has comes first.
fn nearest(ranges: &[Capability], wanted: u32, taken: &[u32]) -> Option<(u8, u32)> {
    let single = ranges.iter().filter_map(|range| match range.shows {
        Some(Shows::Colour(colour, None)) if colour != 0 => Some((middle(range), colour)),
        _ => None,
    });
    single.min_by_key(|(_, colour)| {
        let is_taken = taken.iter().any(|other| apart(*other, *colour) < ALIKE);
        (is_taken, apart(*colour, wanted))
    })
}

fn says(range: &Capability, words: &[&str]) -> bool {
    let name = range.name.to_lowercase();
    words.iter().any(|word| name.contains(word))
}

/// Where a shutter lets all the light through. `None` if the definition does not tell, because a
/// guess could strobe or reset the lamp.
fn open(channel: &ChannelDef) -> Option<u8> {
    match channel.preset.as_str() {
        "ShutterStrobeSlowFast" | "ShutterStrobeFastSlow" | "ShutterIrisMaxToMin" => {
            return Some(0);
        }
        "ShutterIrisMinToMax" => return Some(u8::MAX),
        _ => {}
    }
    let ranges = &channel.capabilities;
    let by_kind = ranges.iter().find(|range| range.preset == "ShutterOpen");
    let plain = || ranges.iter().find(|range| range.name.trim().eq_ignore_ascii_case("open"));
    let by_name = || {
        ranges.iter().find(|range| {
            let words = ["open", "no strobe", "strobe off", "no function", "light on"];
            says(range, &words) && !says(range, &["clos", "slow", "fast", "puls", "speed"])
        })
    };
    by_kind.or_else(plain).or_else(by_name).map(middle)
}

/// Where a dimmer is brightest, with the same care.
fn full(channel: &ChannelDef) -> Option<u8> {
    let ranges = &channel.capabilities;
    if ranges.len() < 2 {
        return Some(u8::MAX);
    }
    let is_open = |range: &&Capability| {
        range.preset == "ShutterOpen" || says(range, &["open"]) && !says(range, &["clos"])
    };
    if let Some(range) = ranges.iter().find(is_open) {
        return Some(middle(range));
    }
    let dims = |range: &&Capability| {
        says(range, &["dim", "intensity", "%", "bright"])
            && !says(range, &["clos", "black", "zero", "full dim", "strob", "curve"])
    };
    let range = ranges.iter().find(dims)?;
    // Some go from bright to dark.
    let numbers = range.name.split(|sign: char| !sign.is_ascii_digit());
    let mut numbers = numbers.filter_map(|number| number.parse::<u32>().ok());
    let falls = numbers.any(|number| number == 100) && numbers.any(|number| number < 100);
    Some(if falls { range.min } else { range.max })
}

#[cfg(test)]
mod tests {
    use qlcrs_core::{Command, DefKey, Fixture, FixtureDef, FixtureMode};

    use super::*;

    fn range(min: u8, max: u8, name: &str, preset: &str, colour: Option<u32>) -> Capability {
        let shows = colour.map(|colour| Shows::Colour(colour, None));
        Capability {
            min,
            max,
            name: name.into(),
            preset: preset.into(),
            shows,
            ..Default::default()
        }
    }

    fn channel(group: ChannelGroup, capabilities: Vec<Capability>) -> ChannelDef {
        ChannelDef { group, capabilities, ..Default::default() }
    }

    fn mixes(colour: Colour) -> ChannelDef {
        ChannelDef { colour: Some(colour), ..channel(ChannelGroup::Intensity, vec![]) }
    }

    /// Fixtures of one type, whose first channel is pan.
    fn show(count: u32, channels: Vec<ChannelDef>) -> Show {
        let channels: Vec<_> =
            [channel(ChannelGroup::Pan, vec![])].into_iter().chain(channels).collect();
        let mode = FixtureMode { channels: (0..channels.len()).collect(), ..Default::default() };
        let def = FixtureDef { channels, modes: vec![mode], ..Default::default() };
        let mut show = Show::default();
        let key = DefKey::of(&def);
        show.apply(&[Command::PutDefinition(def.into())]).unwrap();
        for id in 0..count {
            let fixture = Fixture {
                name: String::new(),
                def: key.clone(),
                mode: String::new(),
                universe: 0,
                address: id as u16 * 20,
                merge: Default::default(),
                no_fade: Default::default(),
                modifiers: Default::default(),
            };
            show.apply(&[Command::PutFixture(FixtureId(id), fixture)]).unwrap();
        }
        show
    }

    fn lit_by(show: &Show, values: &[(u32, &[(u16, u8)])], each: bool) -> BTreeMap<FixtureId, Lit> {
        let values: Values = values
            .iter()
            .map(|(id, channels)| (FixtureId(*id), channels.iter().copied().collect()))
            .collect();
        light(show, show.fixtures.keys().copied(), &values, each)
    }

    #[test]
    fn heads_with_a_position_get_light_and_a_colour_each() {
        let shutter = vec![
            range(0, 9, "", "ShutterClose", None),
            range(10, 99, "", "StrobeSlowToFast", None),
            range(100, 201, "", "ShutterOpen", None),
        ];
        let colours = [Colour::Red, Colour::Green, Colour::Blue, Colour::White].map(mixes);
        let dimmer = channel(ChannelGroup::Intensity, vec![]);
        let channels = [dimmer, channel(ChannelGroup::Shutter, shutter)];
        let show = show(4, channels.into_iter().chain(colours).collect());
        // The second one has no position, and the last one is already red by the scene.
        let scene: &[(u32, &[_])] =
            &[(0, &[(0, 5)]), (1, &[(1, 9)]), (2, &[(0, 5)]), (3, &[(0, 5), (3, 9)])];
        let lit = lit_by(&show, scene, true);
        assert_eq!(lit.keys().map(|id| id.0).collect::<Vec<_>>(), [0, 2, 3]);
        let values = |id| lit[&FixtureId(id)].values.values().copied().collect::<Vec<_>>();
        assert_eq!(values(0), [255, 150, 255, 255, 255, 255]);
        assert_eq!(values(2), [255, 150, 255, 0, 0, 0]);
        assert_eq!(values(3), [255, 150]);
        assert_eq!(lit[&FixtureId(3)].colour, None);
        let plain = lit_by(&show, scene, false);
        assert_eq!(plain[&FixtureId(2)].values, lit[&FixtureId(0)].values);
    }

    #[test]
    fn what_the_scene_sets_stays() {
        let show = show(1, vec![channel(ChannelGroup::Intensity, vec![]), mixes(Colour::Red)]);
        let lit = lit_by(&show, &[(0, &[(0, 5), (1, 0)])], true);
        assert_eq!(lit[&FixtureId(0)].values, [(2, 255)].into());
    }

    #[test]
    fn a_wheel_gives_the_colour_that_it_has() {
        let wheel = vec![
            range(0, 9, "", "", Some(0xffffff)),
            range(10, 19, "", "", Some(0xe01010)),
            range(20, 255, "", "", None),
        ];
        let show = show(2, vec![channel(ChannelGroup::Colour, wheel)]);
        let lit = lit_by(&show, &[(0, &[(0, 5)]), (1, &[(0, 5)])], true);
        assert_eq!(
            lit[&FixtureId(0)],
            Lit { values: [(1, 4)].into(), colour: Some(0xffffff), dark: None }
        );
        assert_eq!(
            lit[&FixtureId(1)],
            Lit { values: [(1, 14)].into(), colour: Some(0xe01010), dark: None }
        );
    }

    #[test]
    fn heads_with_a_wheel_differ_as_long_as_it_has_colours() {
        let colours = [0xffffff, 0xff0000, 0xf01010, 0x0000ff];
        let wheel = (0..).zip(colours).map(|(at, it)| range(at, at, "", "", Some(it))).collect();
        let show = show(4, vec![channel(ChannelGroup::Colour, wheel)]);
        let heads: Vec<(u32, &[_])> = (0..4).map(|id| (id, &[(0, 5)][..])).collect();
        let lit = lit_by(&show, &heads, true);
        let values: Vec<_> = lit.values().map(|lit| lit.values[&1]).collect();
        // The fourth one has to repeat, and its own colour is blue.
        assert_eq!(values, [0, 1, 3, 3]);
    }

    #[test]
    fn a_head_that_stays_dark_says_why() {
        let shutter = vec![range(0, 9, "Closed", "", None), range(10, 255, "Open", "", None)];
        let dimmer = || channel(ChannelGroup::Intensity, vec![]);
        let known = show(5, vec![dimmer(), channel(ChannelGroup::Shutter, shutter)]);
        let scene: &[(u32, &[_])] = &[
            (0, &[(0, 5)]),
            (1, &[(0, 5), (1, 0)]),
            (2, &[(0, 5), (2, 3)]),
            (3, &[(0, 5), (1, 9), (2, 99)]),
        ];
        let dark = |show: &Show, scene| {
            lit_by(show, scene, true).values().map(|lit| lit.dark).collect::<Vec<_>>()
        };
        assert_eq!(dark(&known, scene), [None, Some(Dark::Set), Some(Dark::Set), None]);
        let one = |name| {
            let ranges = vec![range(0, 255, name, "", None)];
            show(1, vec![dimmer(), channel(ChannelGroup::Shutter, ranges)])
        };
        assert_eq!(dark(&one("Closed, see manual"), &[(0, &[(0, 5)])]), [Some(Dark::Unknown)]);
        // Blades and irises are shutters, too, but leave light.
        assert_eq!(dark(&one("Blade in"), &[(0, &[(0, 5)])]), [None]);
        let mixed = show(1, vec![dimmer(), mixes(Colour::Red), mixes(Colour::Blue)]);
        assert_eq!(dark(&mixed, &[(0, &[(0, 5), (2, 0)])]), [Some(Dark::Set)]);
    }

    #[test]
    fn a_dimmer_with_other_functions_is_neither_reset_nor_strobed() {
        let of = |ranges: &[(u8, u8, &str)]| {
            let ranges = ranges.iter().map(|(min, max, name)| range(*min, *max, name, "", None));
            full(&channel(ChannelGroup::Intensity, ranges.collect()))
        };
        assert_eq!(of(&[(0, 7, "Closed"), (8, 255, "Dimmer")]), Some(255));
        assert_eq!(
            of(&[(0, 4, "Light off"), (5, 154, "Dimmer intensity"), (250, 255, "Reset")]),
            Some(154)
        );
        assert_eq!(of(&[(0, 7, "Closed"), (8, 134, "100% -> 0%"), (135, 255, "Strobe")]), Some(8));
        assert_eq!(of(&[(0, 8, "Dark"), (9, 134, "0% - 100%"), (135, 255, "Strobe")]), Some(134));
        assert_eq!(of(&[(0, 25, "Free"), (26, 100, "Lamp OFF"), (101, 255, "Lamp ON")]), None);
        for name in ["Dimmer 1-100%", "1% to 100%", "min to 100%"] {
            assert_eq!(of(&[(0, 7, "Closed"), (8, 200, name)]), Some(200), "{name}");
        }
        let pulse = [(0, 9, "Pulse open speed up"), (10, 19, "No function"), (20, 29, "Open")];
        let ranges = pulse.map(|(min, max, name)| range(min, max, name, "", None));
        assert_eq!(open(&channel(ChannelGroup::Shutter, ranges.into())), Some(24));
        let shutter =
            |name| open(&channel(ChannelGroup::Shutter, vec![range(0, 9, name, "", None)]));
        let backwards = vec![range(200, 100, "Open", "", None)];
        assert_eq!(open(&channel(ChannelGroup::Shutter, backwards)), Some(150));
        assert_eq!((shutter("Open"), shutter("Blade in")), (Some(4), None));
    }
}
