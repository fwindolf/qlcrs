//! What can be seen of a fixture: its light, and where its heads point.

use std::collections::BTreeSet;

use qlcrs_core::{ChannelDef, ChannelGroup, Fixture, Show, Shows};

use qlcrs_stage::{Model, Usual, body_size, told_size};

use crate::shared::look::{DARK_KINDS, HeadLight, Light};

/// What QLC+ assumes if the fixture type does not say it, in degrees.
const PAN: f32 = 360.0;
const TILT: f32 = 270.0;
const BEAM: (f32, f32) = (10.0, 30.0);
/// Lamps that do not move mostly light an area.
const FLOOD: (f32, f32) = (25.0, 25.0);

/// Prepared once for each show, because it is used for every frame.
pub struct Lamp {
    universe: usize,
    address: usize,
    /// Width, height and depth in millimetres.
    pub size: [f32; 3],
    /// The same without the mistakes of some fixture files, for the view in three dimensions.
    pub body_size: [f32; 3],
    pub model: Model,
    heads: Vec<Head>,
    pub moves: Moves,
    /// The narrowest and the widest beam in degrees.
    beam: (f32, f32),
    zoom: Option<Zoom>,
}

/// How a fixture turns its light.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moves {
    Not,
    Head,
    Mirror,
}

struct Zoom {
    channel: u16,
    narrows: bool,
}

struct Head {
    light: HeadLight,
    /// Not the dimmer of a fog machine.
    shines: bool,
    /// For each value of such a channel, the colour that it gives the light.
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
    fine: Option<u16>,
    degrees: f32,
}

/// Where a head points, in degrees from the middle, and how far it can turn in all.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Points {
    pub at: f32,
    pub of: f32,
}

/// A head with the values that go out.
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
        let of_heads = def.and_then(|def| def.mode(&fixture.mode));
        let of_heads = of_heads.map_or(&[][..], |mode| &mode.heads);
        let head = |index: u16| {
            let head = def?.head(&fixture.mode, index)?;
            // What belongs to no head is for all of them.
            let others = of_heads.iter().enumerate().filter(|(it, _)| *it != usize::from(index));
            let others: Vec<u16> = others.flat_map(|(_, channels)| channels).copied().collect();
            let own = (0..).zip(&channels).filter(|(at, _)| !others.contains(at));
            let turn = |channel: Option<u16>, fine, degrees: Option<u16>, usual| {
                let degrees = degrees.filter(|degrees| *degrees > 0).map_or(usual, f32::from);
                channel.map(|channel| Turn { channel, fine, degrees })
            };
            let light = HeadLight::new(&head);
            Some(Head {
                shines: light.is_light() && !DARK_KINDS.contains(&def?.kind.as_str()),
                wheels: own
                    .clone()
                    .filter_map(|(at, it)| Some((at, colours(it, &light)?)))
                    .collect(),
                light,
                shutters: own.filter_map(|(at, it)| Some((at, gates(it)?))).collect(),
                pan: turn(head.pan, head.pan_fine, physical.map(|it| it.pan_degrees), PAN),
                tilt: turn(head.tilt, head.tilt_fine, physical.map(|it| it.tilt_degrees), TILT),
            })
        };
        let heads: Vec<Head> = (0..u16::MAX).map_while(head).collect();
        let moves = match def.map(|def| def.kind.as_str()) {
            Some("Scanner") => Moves::Mirror,
            _ if heads.iter().any(|head| head.pan.is_some() || head.tilt.is_some()) => Moves::Head,
            _ => Moves::Not,
        };
        let kind = def.map_or("", |def| def.kind.as_str());
        let body_size = body_size(def.map(|def| &**def), &fixture.mode);
        let [width, height, depth] = body_size;
        let number = heads.iter().filter(|head| head.shines).count();
        let own = physical.and_then(|it| it.layout).map(|(columns, rows)| [columns, rows]);
        let own =
            own.filter(|[columns, rows]| usize::from(*columns) * usize::from(*rows) == number);
        let heads_of_model = match number {
            0 => [0; 2],
            _ => own.unwrap_or_else(|| {
                let front = if moves == Moves::Not { [width, height] } else { [width, depth] };
                // Lenses that are left over at the end stay dark.
                layout(number, front).map(|side| side as u16)
            }),
        };
        let tilts = heads.iter().filter_map(|head| Some(head.tilt.as_ref()?.channel));
        let tilts: BTreeSet<_> = tilts.collect();
        let is_apart = number > 1 && tilts.len() == number;
        let look = Usual {
            kind,
            size: body_size,
            turns: moves == Moves::Head,
            is_apart,
            heads: heads_of_model,
        };
        let model = match show.looks.get(&fixture.def) {
            Some(look) => Model::new(look, heads.len()),
            None => Model::new(&look.look(), heads.len()),
        };
        let usual = if moves == Moves::Not { FLOOD } else { BEAM };
        let beam = physical.map_or((0.0, 0.0), |it| it.beam_degrees);
        let angle = |degrees: f64, usual| if degrees > 0.0 { degrees as f32 } else { usual };
        let zoom = (0..).zip(&channels).find_map(|(channel, def)| {
            let narrows = match def.preset.as_str() {
                "BeamZoomSmallBig" => false,
                "BeamZoomBigSmall" => true,
                _ => return None,
            };
            Some(Zoom { channel, narrows })
        });
        Self {
            universe: fixture.universe.into(),
            address: fixture.address.into(),
            size: told_size(def.map(|def| &**def), &fixture.mode),
            body_size,
            model,
            heads,
            moves,
            beam: (angle(beam.0, usual.0), angle(beam.1, usual.1)),
            zoom,
        }
    }

    /// The whole angle of the beam in degrees.
    pub fn beam(&self, frames: &[Vec<u8>]) -> f32 {
        let (narrow, wide) = self.beam;
        let Some(zoom) = &self.zoom else { return narrow };
        let channel = self.address + usize::from(zoom.channel);
        let value = frames.get(self.universe).and_then(|frame| frame.get(channel));
        let part = f32::from(value.copied().unwrap_or_default()) / 255.0;
        narrow + (wide - narrow) * if zoom.narrows { 1.0 - part } else { part }
    }

    /// Which heads give light at all.
    pub fn shining(&self) -> impl Iterator<Item = bool> {
        self.heads.iter().map(|head| head.shines)
    }

    /// Where its first head points with pan and tilt at these 16-bit values, without light.
    pub fn turned(&self, [pan, tilt]: [u16; 2]) -> Option<Seen> {
        let head = self.heads.first()?;
        let points = |turn: &Turn, at: u16| {
            let at = f32::from(at) / 65536.0 * turn.degrees - turn.degrees / 2.0;
            Points { at, of: turn.degrees }
        };
        Some(Seen {
            light: [0.0; 3],
            strobes: false,
            pan: head.pan.as_ref().map(|turn| points(turn, pan)),
            tilt: head.tilt.as_ref().map(|turn| points(turn, tilt)),
        })
    }

    /// Whether its first head turns both ways.
    pub fn can_aim(&self) -> bool {
        self.heads.first().is_some_and(|head| head.pan.is_some() && head.tilt.is_some())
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
        let times = |one: Light, other: Light| std::array::from_fn(|at| one[at] * other[at]);
        let mut wheels =
            self.wheels.iter().filter_map(|(at, colours)| colours[usize::from(value(*at))]);
        let light = if mixes_itself(&self.light) {
            // Mostly, such a wheel only names colours that the lamp mixes itself.
            match wheels.next() {
                Some(colour) => colour.map(|it| it * self.light.level(part)),
                None => self.light.light(part),
            }
        } else if self.light.takes_away() {
            wheels.fold(self.light.light(part), times)
        } else {
            match wheels.reduce(times).or(gel) {
                Some(colour) => colour.map(|it| it * self.light.level(part)),
                None => self.light.light(part),
            }
        };
        let gates = self.shutters.iter().map(|(at, gates)| gates[usize::from(value(*at))]);
        let is_closed = gates.clone().any(|gate| gate == Gate::Closed);
        let points = |turn: Turn| {
            let fine = turn.fine.map_or(0.0, |fine| f32::from(value(fine)) / 256.0);
            let part = (f32::from(value(turn.channel)) + fine) / 256.0;
            let at = part * turn.degrees - turn.degrees / 2.0;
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

/// It has lights of several colours, and no white one with filters in front.
fn mixes_itself(light: &HeadLight) -> bool {
    light.has_colour() && !light.takes_away()
}

/// `None` if the channel never changes the colour of the lamp.
fn colours(channel: &ChannelDef, light: &HeadLight) -> Option<Vec<Option<Light>>> {
    // Others, such as a dimmer for amber, only name the colour of their own light.
    if channel.group != ChannelGroup::Colour || channel.fine {
        return None;
    }
    let can_mix = mixes_itself(light);
    let colour = |value: u8| {
        let mut ranges = channel.capabilities.iter();
        let range = ranges.find(|range| (range.min..=range.max).contains(&value))?;
        let Some(Shows::Colour(colour, _)) = range.shows else { return None };
        // White can also be one of the colours of such a lamp.
        let says_open = range.min == 0 || range.name.to_lowercase().contains("open");
        let is_open = value == 0 || (colour == 0xff_ffff && says_open);
        // Black stands for no filter.
        (colour != 0 && !(can_mix && is_open)).then(|| parts(colour))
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

    /// Open, red, a white of its own, and open again.
    fn wheel() -> ChannelDef {
        let colour = |min, max, name: &str, colour| Capability {
            name: name.into(),
            ..range(min, max, "ColorMacro", Some(Shows::Colour(colour, None)))
        };
        let ranges = vec![
            colour(0, 9, "No function", 0xff_ffff),
            colour(10, 19, "Red", 0xff_0000),
            colour(20, 29, "White", 0xff_ffff),
            colour(30, 255, "Open", 0xff_ffff),
        ];
        channel(ChannelGroup::Colour, ranges)
    }

    fn mixing(colours: [Colour; 3]) -> Lamp {
        let light = |colour| ChannelDef {
            colour: Some(colour),
            ..channel(ChannelGroup::Intensity, vec![])
        };
        let channels = [wheel()].into_iter().chain(colours.map(light)).collect();
        lamp(channels, Physical::default())
    }

    #[test]
    fn an_open_wheel_lets_the_mixed_colour_through() {
        let lamp = mixing([Colour::Red, Colour::Green, Colour::Blue]);
        for open in [0, 200] {
            assert_eq!(seen(&lamp, &[open, 0, 0, 255], None).light, [0.0, 0.0, 1.0]);
            assert_eq!(seen(&lamp, &[open, 0, 0, 0], None).light, [0.0; 3]);
        }
        // The lamp mixes these itself, whatever the other channels say.
        assert_eq!(seen(&lamp, &[10, 0, 0, 255], None).light, RED);
        assert_eq!(seen(&lamp, &[20, 0, 0, 0], None).light, [1.0; 3]);
    }

    #[test]
    fn a_wheel_filters_what_other_filters_leave() {
        let lamp = mixing([Colour::Cyan, Colour::Magenta, Colour::Yellow]);
        // Cyan and yellow are in front of the lamp.
        for open in [0, 20, 200] {
            assert_eq!(seen(&lamp, &[open, 255, 0, 255], None).light, [0.0, 1.0, 0.0]);
        }
        assert_eq!(seen(&lamp, &[10, 0, 255, 255], None).light, RED);
        assert_eq!(seen(&lamp, &[10, 255, 0, 0], None).light, [0.0; 3]);
    }

    #[test]
    fn a_lamp_that_mixes_its_colour_does_so_at_0() {
        let warm = range(0, 9, "ColorMacro", Some(Shows::Colour(0xff_b87b, None)));
        let blue = ChannelDef {
            colour: Some(Colour::Blue),
            ..channel(ChannelGroup::Intensity, Vec::new())
        };
        let lamp = lamp(vec![channel(ChannelGroup::Colour, vec![warm]), blue], Physical::default());
        assert_eq!(seen(&lamp, &[0, 255], None).light, [0.0, 0.0, 1.0]);
        assert_eq!(seen(&lamp, &[5, 255], None).light, parts(0xff_b87b));
    }

    #[test]
    fn the_light_goes_through_all_wheels() {
        let dimmer = channel(ChannelGroup::Intensity, vec![]);
        let wheel = |colour| {
            let white = range(0, 9, "ColorMacro", Some(Shows::Colour(0xff_ffff, None)));
            let colour = range(10, 255, "ColorMacro", Some(Shows::Colour(colour, None)));
            channel(ChannelGroup::Colour, vec![white, colour])
        };
        let lamp = lamp(vec![dimmer, wheel(0xff_ff00), wheel(0x00_ffff)], Physical::default());
        assert_eq!(seen(&lamp, &[255, 10, 10], None).light, [0.0, 1.0, 0.0]);
        assert_eq!(seen(&lamp, &[255, 0, 10], None).light, [0.0, 1.0, 1.0]);
        assert_eq!(seen(&lamp, &[255, 0, 0], None).light, [1.0; 3]);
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
