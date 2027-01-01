//! What can be seen of a fixture from above: its light, and where its heads point.

use qlcrs_core::{ChannelDef, ChannelGroup, Fixture, Show, Shows};

use crate::shared::look::{HeadLight, Light};

/// What QLC+ assumes if the fixture type does not say it, in millimetres and degrees.
const SIDE: f32 = 300.0;
const PAN: f32 = 360.0;
const TILT: f32 = 270.0;

/// Prepared once for each show, because it is used for every frame.
pub struct Lamp {
    universe: usize,
    address: usize,
    /// Width, height and depth in millimetres.
    pub size: [f32; 3],
    heads: Vec<Head>,
}

struct Head {
    light: HeadLight,
    /// For each value of such a channel, the colour that it puts in front of the lamp.
    wheels: Vec<(u16, Vec<Option<Light>>)>,
    shutters: Vec<(u16, Vec<Gate>)>,
    pan: Option<Turn>,
    tilt: Option<Turn>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Gate {
    Open,
    Strobe,
    Closed,
}

#[derive(Clone, Copy)]
struct Turn {
    channel: u16,
    degrees: f32,
}

/// Where a head points, in degrees from the middle, and how far it can turn in all.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Points {
    pub at: f32,
    pub of: f32,
}

/// A head with the values that go out now.
#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    pub light: Light,
    /// The light is dark half of the time.
    pub strobes: bool,
    pub pan: Option<Points>,
    pub tilt: Option<Points>,
}

impl Lamp {
    pub fn new(show: &Show, fixture: &Fixture) -> Self {
        let channels = show.channels(fixture).unwrap_or_default();
        let def = show.definitions.get(&fixture.def);
        let physical = def.map(|def| def.physical(&fixture.mode));
        let own = |size: u32| if size == 0 { SIDE } else { size as f32 };
        let size = match physical {
            Some(it) => [it.width_mm, it.height_mm, it.depth_mm],
            None => [0; 3],
        }
        .map(own);
        let of_heads = def.and_then(|def| def.mode(&fixture.mode));
        let of_heads = of_heads.map_or(&[][..], |mode| &mode.heads);
        let head = |index: u16| {
            let head = def?.head(&fixture.mode, index)?;
            // What belongs to no head is for all of them.
            let others = of_heads.iter().enumerate().filter(|(it, _)| *it != usize::from(index));
            let others: Vec<u16> = others.flat_map(|(_, channels)| channels).copied().collect();
            let own = (0..).zip(&channels).filter(|(at, _)| !others.contains(at));
            let turn = |channel: Option<u16>, degrees: Option<u16>, usual| {
                let degrees = degrees.filter(|degrees| *degrees > 0).map_or(usual, f32::from);
                channel.map(|channel| Turn { channel, degrees })
            };
            Some(Head {
                light: HeadLight::new(&head),
                wheels: own.clone().filter_map(|(at, it)| Some((at, colours(it)?))).collect(),
                shutters: own.filter_map(|(at, it)| Some((at, gates(it)?))).collect(),
                pan: turn(head.pan, physical.map(|it| it.pan_degrees), PAN),
                tilt: turn(head.tilt, physical.map(|it| it.tilt_degrees), TILT),
            })
        };
        Self {
            universe: fixture.universe.into(),
            address: fixture.address.into(),
            size,
            heads: (0..u16::MAX).map_while(head).collect(),
        }
    }

    /// How each head looks. A gel colours the lamps that have no colours of their own.
    pub fn seen(&self, frames: &[Vec<u8>], gel: Option<Light>) -> Vec<Seen> {
        let frame = frames.get(self.universe).map_or(&[][..], Vec::as_slice);
        let value = |channel: u16| {
            frame.get(self.address + usize::from(channel)).copied().unwrap_or_default()
        };
        self.heads.iter().map(|head| head.seen(value, gel)).collect()
    }
}

impl Head {
    fn seen(&self, value: impl Fn(u16) -> u8, gel: Option<Light>) -> Seen {
        let part = |channel: Option<u16>| Some(f32::from(value(channel?)) / 255.0);
        let wheel = self.wheels.iter().find_map(|(at, colours)| colours[usize::from(value(*at))]);
        let filter = wheel.or(gel.filter(|_| !self.light.has_colour()));
        let light = match filter {
            Some(colour) => colour.map(|it| it * self.light.level(part)),
            None => self.light.light(part),
        };
        let gates = self.shutters.iter().map(|(at, gates)| gates[usize::from(value(*at))]);
        let is_closed = gates.clone().any(|gate| gate == Gate::Closed);
        let points = |turn: Turn| {
            let at = f32::from(value(turn.channel)) / 256.0 * turn.degrees - turn.degrees / 2.0;
            Points { at, of: turn.degrees }
        };
        Seen {
            light: if is_closed { [0.0; 3] } else { light },
            strobes: gates.clone().any(|gate| gate == Gate::Strobe),
            pan: self.pan.map(points),
            tilt: self.tilt.map(points),
        }
    }
}

/// `None` if the channel never changes the colour of the lamp.
fn colours(channel: &ChannelDef) -> Option<Vec<Option<Light>>> {
    // Others, such as a dimmer for amber, only name the colour of their own light.
    if channel.group != ChannelGroup::Colour || channel.fine {
        return None;
    }
    let colour = |value: u8| {
        let mut ranges = channel.capabilities.iter();
        let range = ranges.find(|range| (range.min..=range.max).contains(&value))?;
        match range.shows {
            // Black stands for no filter.
            Some(Shows::Colour(colour, _)) if colour != 0 => Some(parts(colour)),
            _ => None,
        }
    };
    let all: Vec<_> = (0..=u8::MAX).map(colour).collect();
    all.iter().any(Option::is_some).then_some(all)
}

/// `None` if the channel never closes the shutter. The rules are those of QLC+.
fn gates(channel: &ChannelDef) -> Option<Vec<Gate>> {
    if channel.group != ChannelGroup::Shutter || channel.fine {
        return None;
    }
    if ["ShutterStrobeSlowFast", "ShutterStrobeFastSlow"].contains(&channel.preset.as_str()) {
        return Some(
            (0..=u8::MAX).map(|it| if it == 0 { Gate::Open } else { Gate::Strobe }).collect(),
        );
    }
    let gate = |value: u8| {
        let mut ranges = channel.capabilities.iter();
        let range = ranges.find(|range| (range.min..=range.max).contains(&value));
        match range.map_or("", |range| range.preset.as_str()) {
            "" | "Custom" | "ShutterOpen" => Gate::Open,
            "ShutterClose" => Gate::Closed,
            _ => Gate::Strobe,
        }
    };
    let all: Vec<_> = (0..=u8::MAX).map(gate).collect();
    all.iter().any(|gate| *gate != Gate::Open).then_some(all)
}

/// From 0xRRGGBB.
pub fn parts(colour: u32) -> Light {
    let [_, rgb @ ..] = colour.to_be_bytes();
    rgb.map(|part| f32::from(part) / 255.0)
}

/// Columns and rows of the heads in a fixture of this size, so that they are as large as they can be.
pub fn layout(heads: usize, [width, height]: [f32; 2]) -> [usize; 2] {
    let heads = heads.max(1);
    let side = (width * height / heads as f32).sqrt().max(f32::EPSILON);
    let [mut columns, mut rows] = [width, height].map(|it| (it / side + 0.5) as usize);
    if rows <= 1 {
        columns = heads;
    }
    if columns <= 1 {
        rows = heads;
    }
    let columns = columns.clamp(1, heads);
    // QLC+ leaves heads out that do not fit.
    [columns, rows.max(heads.div_ceil(columns))]
}

#[cfg(test)]
mod tests {
    use qlcrs_core::{Capability, Colour, DefKey, FixtureDef, FixtureMode, Physical};

    use super::*;

    fn range(min: u8, max: u8, preset: &str, shows: Option<Shows>) -> Capability {
        Capability { min, max, preset: preset.into(), shows, ..Default::default() }
    }

    fn channel(group: ChannelGroup, capabilities: Vec<Capability>) -> ChannelDef {
        ChannelDef { group, capabilities, ..Default::default() }
    }

    fn lamp(channels: Vec<ChannelDef>, physical: Physical) -> Lamp {
        let mode = FixtureMode { channels: (0..channels.len()).collect(), ..Default::default() };
        let def = FixtureDef { channels, modes: vec![mode], physical, ..Default::default() };
        let fixture = Fixture {
            name: String::new(),
            def: DefKey::of(&def),
            mode: String::new(),
            universe: 0,
            address: 0,
            merge: Default::default(),
            no_fade: Default::default(),
            modifiers: Default::default(),
        };
        let definitions = [(DefKey::of(&def), def.into())].into();
        Lamp::new(&Show { definitions, ..Default::default() }, &fixture)
    }

    fn seen(lamp: &Lamp, values: &[u8], gel: Option<Light>) -> Seen {
        lamp.seen(&[values.to_vec()], gel).remove(0)
    }

    const RED: Light = [1.0, 0.0, 0.0];

    #[test]
    fn a_closed_shutter_is_dark_and_a_wheel_colours_the_lamp() {
        let shutter = vec![
            range(0, 9, "ShutterClose", None),
            range(10, 99, "StrobeSlowToFast", None),
            range(100, 255, "ShutterOpen", None),
        ];
        let wheel = vec![
            range(0, 9, "", None),
            range(10, 255, "ColorMacro", Some(Shows::Colour(0xff_0000, None))),
        ];
        let lamp = lamp(
            vec![
                channel(ChannelGroup::Intensity, Vec::new()),
                channel(ChannelGroup::Shutter, shutter),
                channel(ChannelGroup::Colour, wheel),
            ],
            Physical::default(),
        );
        assert_eq!(seen(&lamp, &[255, 255, 10], None).light, RED);
        assert_eq!(seen(&lamp, &[255, 0, 10], None).light, [0.0; 3]);
        assert!(seen(&lamp, &[255, 50, 10], None).strobes);
        assert!(!seen(&lamp, &[255, 100, 10], None).strobes);
        assert_ne!(seen(&lamp, &[255, 255, 0], None).light, RED);
    }

    #[test]
    fn a_gel_only_colours_what_has_no_colours() {
        let dimmer = lamp(vec![channel(ChannelGroup::Intensity, vec![])], Physical::default());
        assert_eq!(seen(&dimmer, &[255], Some(RED)).light, RED);
        assert_eq!(seen(&dimmer, &[0], Some(RED)).light, [0.0; 3]);
        let light = |colour| ChannelDef {
            colour: Some(colour),
            ..channel(ChannelGroup::Intensity, Vec::new())
        };
        let mixes =
            lamp([Colour::Red, Colour::Green, Colour::Blue].map(light).into(), Physical::default());
        assert_eq!(seen(&mixes, &[0, 255, 0], Some(RED)).light, [0.0, 1.0, 0.0]);
    }

    #[test]
    fn a_dimmer_that_names_its_colour_is_no_wheel() {
        let names = vec![range(0, 255, "ColorMacro", Some(Shows::Colour(0xff_0000, None)))];
        let light = |colour, capabilities| ChannelDef {
            colour: Some(colour),
            ..channel(ChannelGroup::Intensity, capabilities)
        };
        let lamp = lamp(
            vec![light(Colour::Blue, Vec::new()), light(Colour::Amber, names)],
            Physical::default(),
        );
        assert_eq!(seen(&lamp, &[255, 0], None).light, [0.0, 0.0, 1.0]);
    }

    #[test]
    fn a_head_turns_as_far_as_its_type_does() {
        let moves = [ChannelGroup::Pan, ChannelGroup::Tilt].map(|group| channel(group, vec![]));
        let physical = Physical { pan_degrees: 540, width_mm: 400, ..Default::default() };
        let lamp = lamp(moves.into(), physical);
        assert_eq!(lamp.size, [400.0, 300.0, 300.0]);
        let now = seen(&lamp, &[128, 0], None);
        assert_eq!(now.pan, Some(Points { at: 0.0, of: 540.0 }));
        assert_eq!(now.tilt, Some(Points { at: -135.0, of: 270.0 }));
    }

    #[test]
    fn every_head_has_a_cell() {
        assert_eq!(layout(1, [300.0, 300.0]), [1, 1]);
        assert_eq!(layout(8, [1000.0, 60.0]), [8, 1]);
        assert_eq!(layout(8, [60.0, 1000.0]), [1, 8]);
        assert_eq!(layout(16, [500.0, 500.0]), [4, 4]);
        for heads in 1..40 {
            let [columns, rows] = layout(heads, [500.0, 300.0]);
            assert!(columns * rows >= heads);
        }
    }
}
