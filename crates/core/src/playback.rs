use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::central::PlannedColours;
use crate::desk::{Desk, DeskAction, DeskLight, DeskState, Layout};
use crate::efx::Move;
use crate::matrix::{Canvas, NoPatterns, Part, set_colour};
use crate::palette::{over_palettes, palette_values};
use crate::runner::{Runner, StepRequest, StepTarget};
use crate::simple_desk::SimpleDesk;
use crate::{
    Beats, Blend, CentralColourId, ChannelGroup, ChannelsGroupId, Colour, Cue, CueProgress,
    CueStack, CueStackId, DayTime, DmxChannel, Drives, Efx, Fixture, FixtureId, Function,
    FunctionId, FunctionKind, GroupInput, Head, Levels, Listener, ListenerId, MATRIX_COLOURS,
    Matrix, MatrixDrives, MatrixWidget, Merge, PadRange, Passthrough, PatternRef, PatternSource,
    Pixels, PresetAction, Program, Scene, Show, SimpleDeskAction, SimpleDeskState, Sound, SoundId,
    Speed, Staged, UNIVERSE_SIZE, Values, Widget, WidgetId, WidgetKind, gradient,
};

/// A show reduced to what playback needs, with every channel resolved to its DMX address.
///
/// Editing builds a new plan and hands it to playback, so playback never reads the show.
#[derive(Clone, Debug, Default)]
pub struct Plan {
    universes: usize,
    /// One entry per DMX channel, `None` when nothing is patched there.
    slots: Vec<Option<Slot>>,
    fixtures: BTreeMap<FixtureId, PlannedFixture>,
    pub(crate) functions: BTreeMap<FunctionId, Function>,
    startup: Option<FunctionId>,
    efx: BTreeMap<FunctionId, PlannedEfx>,
    /// What the palettes of scenes add below their own values.
    palettes: BTreeMap<FunctionId, Values>,
    pub(crate) colours: PlannedColours,
    pub(crate) beats: Beats,
    pub(crate) canvases: BTreeMap<FunctionId, Canvas>,
    /// All that the show has, because widgets can give them to matrices.
    scripts: BTreeMap<String, Arc<str>>,
    matrices: BTreeMap<FunctionId, Vec<PlannedPixel>>,
    /// DMX channels with a response curve.
    curves: Vec<(usize, [u8; 256])>,
    pads: PlannedPads,
    layout: Arc<Layout>,
    pub(crate) cue_stacks: BTreeMap<CueStackId, CueStack>,
    pub(crate) channels_groups: BTreeMap<ChannelsGroupId, PlannedGroup>,
    passthrough: BTreeMap<usize, Passthrough>,
}

/// The channels of a group, for Simple Desk.
#[derive(Clone, Debug)]
pub(crate) struct PlannedGroup {
    pub input: Option<GroupInput>,
    pub channels: Vec<DmxChannel>,
}

/// A head, and the 16-bit values of its pan and tilt.
pub(crate) type HeadPlace = ((FixtureId, u16), (u16, u16));

/// The channels that XY pads move.
#[derive(Clone, Debug, Default)]
struct PlannedPads {
    heads: BTreeMap<(FixtureId, u16), Vec<Mover>>,
    /// By scene that a pad shifts.
    scenes: BTreeMap<FunctionId, Vec<Mover>>,
}

/// A pan or tilt channel.
#[derive(Clone, Copy, Debug)]
struct Mover {
    index: usize,
    tilt: bool,
    fine: bool,
}

impl PlannedPads {
    fn new(show: &Show, fixtures: &BTreeMap<FixtureId, PlannedFixture>) -> Self {
        let mut planned = Self::default();
        let pads = show.console.values().filter_map(|widget| match &widget.kind {
            WidgetKind::XyPad(pad) => Some(pad),
            _ => None,
        });
        for pad in pads {
            for place in pad.heads.iter().map(|head| (head.fixture, head.head)) {
                planned.heads.insert(place, movers_of_head(show, fixtures, place));
            }
            for preset in &pad.presets {
                if let PresetAction::Scene(Some(id)) = preset.action
                    && let Some(scene) = show.functions.get(&id).and_then(Function::scene)
                {
                    planned.scenes.insert(id, movers_of_scene(show, fixtures, scene));
                }
            }
        }
        planned
    }
}

/// Like in QLC+ 4, a head needs both pan and tilt, and both fine channels or none count.
fn movers_of_head(
    show: &Show,
    fixtures: &BTreeMap<FixtureId, PlannedFixture>,
    (fixture, head): (FixtureId, u16),
) -> Vec<Mover> {
    let Some(PlannedFixture { first_slot, .. }) = fixtures.get(&fixture) else { return vec![] };
    let Fixture { def, mode, .. } = &show.fixtures[&fixture];
    let head = show.definitions.get(def).and_then(|def| def.head(mode, head));
    let movers = head.map(|head| head.movers()).unwrap_or_default();
    let movers = movers.into_iter().map(|mover| Mover {
        index: first_slot + usize::from(mover.channel),
        tilt: mover.tilt,
        fine: mover.fine,
    });
    movers.collect()
}

fn movers_of_scene(
    show: &Show,
    fixtures: &BTreeMap<FixtureId, PlannedFixture>,
    scene: &Scene,
) -> Vec<Mover> {
    let mut movers = Vec::new();
    for (id, values) in &scene.values {
        let Some(PlannedFixture { first_slot, .. }) = fixtures.get(id) else { continue };
        let channels = show.channels(&show.fixtures[id]).unwrap_or_default();
        for &channel in values.keys() {
            let Some(def) = channels.get(usize::from(channel)) else { continue };
            let tilt = def.group == ChannelGroup::Tilt;
            if tilt || def.group == ChannelGroup::Pan {
                let index = first_slot + usize::from(channel);
                movers.push(Mover { index, tilt, fine: def.fine });
            }
        }
    }
    movers
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Slot {
    owner: FixtureId,
    merge: Merge,
    /// Follows the grand master.
    mastered: bool,
    default: u8,
}

#[derive(Clone, Debug)]
struct PlannedFixture {
    first_slot: usize,
    channels: Vec<PlannedChannel>,
}

#[derive(Clone, Copy, Debug)]
struct PlannedChannel {
    /// The channel is the fine half of the one before it.
    fine: bool,
    can_fade: bool,
    intensity: bool,
    colour: Option<Colour>,
}

impl PlannedChannel {
    /// A channel without a fixture works like one.
    const DIMMER: Self = Self { fine: false, can_fade: true, intensity: true, colour: None };

    /// A fade that is already at `value`. `index` is where the channel is, and `width` is 2 if the one behind it
    /// is a part of the value.
    fn fade(self, index: usize, width: usize, value: u32) -> Fade {
        Fade {
            index,
            width,
            start: value,
            target: value,
            current: value,
            elapsed_ms: 0,
            fade_ms: 0,
            can_fade: self.can_fade,
            intensity: self.intensity,
            relative: false,
            crossfade: false,
            force: false,
            end: FadeEnd::None,
        }
    }
}

/// An effect with the DMX channels that it drives.
#[derive(Clone, Debug)]
struct PlannedEfx {
    relative: bool,
    /// One per entry of the effect. `None` drives nothing.
    drives: Vec<Option<Driven>>,
}

#[derive(Clone, Debug)]
enum Driven {
    Position { pan: Option<Driver>, tilt: Option<Driver>, dimmer: Option<Driver> },
    Dimmer(Driver),
    Colour([Driver; 3]),
}

/// A channel, and where the fine half of its value goes.
#[derive(Clone, Copy, Debug)]
struct Driver {
    index: usize,
    channel: PlannedChannel,
    fine: Fine,
}

#[derive(Clone, Copy, Debug)]
enum Fine {
    None,
    /// The next channel, so both are one 16-bit value.
    Next,
    Elsewhere(usize, PlannedChannel),
}

impl PlannedEfx {
    fn new(show: &Show, fixtures: &BTreeMap<FixtureId, PlannedFixture>, efx: &Efx) -> Self {
        let driven = |entry: &crate::EfxFixture| {
            let fixture = show.fixtures.get(&entry.fixture)?;
            let head = show.definitions.get(&fixture.def)?.head(&fixture.mode, entry.head)?;
            if !head.can(entry.drives) {
                return None;
            }
            let PlannedFixture { first_slot, channels } = fixtures.get(&entry.fixture)?;
            let driver = |coarse: Option<u16>, fine: Option<u16>| {
                let coarse = coarse?;
                let fine = match fine {
                    None => Fine::None,
                    Some(fine) if fine == coarse + 1 => Fine::Next,
                    Some(fine) => {
                        Fine::Elsewhere(first_slot + fine as usize, channels[fine as usize])
                    }
                };
                let index = first_slot + coarse as usize;
                Some(Driver { index, channel: channels[coarse as usize], fine })
            };
            Some(match entry.drives {
                Drives::Position => Driven::Position {
                    pan: driver(head.pan, head.pan_fine),
                    tilt: driver(head.tilt, head.tilt_fine),
                    dimmer: driver(head.dimmer, head.dimmer_fine).filter(|_| efx.dimmer_follows),
                },
                Drives::Dimmer => Driven::Dimmer(driver(head.dimmer, head.dimmer_fine)?),
                Drives::Colour => Driven::Colour([
                    driver(head.red, None)?,
                    driver(head.green, None)?,
                    driver(head.blue, None)?,
                ]),
            })
        };
        Self { relative: efx.relative, drives: efx.fixtures.iter().map(driven).collect() }
    }

    /// Where its fades begin.
    fn indices(&self) -> BTreeSet<usize> {
        let drivers = self.drives.iter().flatten().flat_map(|driven| match driven {
            Driven::Position { pan, tilt, dimmer } => [*pan, *tilt, *dimmer],
            Driven::Dimmer(driver) => [Some(*driver), None, None],
            Driven::Colour(drivers) => drivers.map(Some),
        });
        let indices = drivers.flatten().flat_map(|driver| {
            let fine = match driver.fine {
                Fine::Elsewhere(index, _) => Some(index),
                Fine::None | Fine::Next => None,
            };
            [Some(driver.index), fine]
        });
        indices.flatten().collect()
    }

    fn fades(&self, at: Move) -> Vec<Fade> {
        let mut fades = Vec::new();
        let mut set = |driver: &Driver, value: f32, relative| {
            // Like QLC+, this wraps around when the shape is larger than the DMX range.
            let coarse = value as i64 as u32;
            let fine = ((value - value.floor()) * 255.0) as u32;
            let mut push = |index, width, value, channel: PlannedChannel, relative| {
                fades.push(Fade { relative, ..channel.fade(index, width, value) });
            };
            let (width, value) = match driver.fine {
                Fine::Next => (2, (coarse << 8).wrapping_add(fine)),
                _ => (1, coarse),
            };
            push(driver.index, width, value, driver.channel, relative);
            if let Fine::Elsewhere(index, channel) = driver.fine {
                push(index, 1, fine, channel, false);
            }
        };
        match self.drives.get(at.entry).and_then(Option::as_ref) {
            None => {}
            Some(Driven::Position { pan, tilt, dimmer }) => {
                for (driver, value) in [(pan, at.x), (tilt, at.y)] {
                    if let Some(driver) = driver {
                        set(driver, value.max(0.0), self.relative);
                    }
                }
                if let Some(driver) = dimmer {
                    set(driver, at.level * 255.0, false);
                }
            }
            Some(Driven::Dimmer(driver)) => set(driver, at.y, false),
            Some(Driven::Colour(drivers)) => {
                for (driver, value) in drivers.iter().zip(gradient(at.x, at.y)) {
                    set(driver, value.into(), false);
                }
            }
        }
        fades
    }
}

/// A head in the group of a matrix.
#[derive(Clone, Debug)]
struct PlannedPixel {
    x: usize,
    y: usize,
    channels: Vec<PixelChannel>,
}

#[derive(Clone, Copy, Debug)]
struct PixelChannel {
    index: usize,
    part: Part,
    planned: PlannedChannel,
}

fn plan_matrix(
    show: &Show,
    fixtures: &BTreeMap<FixtureId, PlannedFixture>,
    matrix: &Matrix,
) -> Option<(Canvas, Vec<PlannedPixel>)> {
    let group = show.groups.get(&matrix.group?)?;
    let pixels = group.heads.iter().filter_map(|at| {
        let fixture = show.fixtures.get(&at.fixture)?;
        let head = show.definitions.get(&fixture.def)?.head(&fixture.mode, at.head)?;
        let planned = fixtures.get(&at.fixture)?;
        let channels = pixel_parts(&head, matrix.drives).into_iter().map(|(channel, part)| {
            let index = planned.first_slot + channel as usize;
            PixelChannel { index, part, planned: planned.channels[channel as usize] }
        });
        Some(PlannedPixel { x: at.x as usize, y: at.y as usize, channels: channels.collect() })
    });
    Some((Canvas::of(show, matrix)?, pixels.collect()))
}

pub(crate) fn pixel_parts(head: &Head, drives: MatrixDrives) -> Vec<(u16, Part)> {
    let grey = |channel: Option<u16>| channel.map(|channel| (channel, Part::Grey));
    match drives {
        MatrixDrives::Colour => {
            if let (Some(red), Some(green), Some(blue)) = (head.red, head.green, head.blue) {
                vec![(red, Part::Red), (green, Part::Green), (blue, Part::Blue)]
            } else if let (Some(cyan), Some(magenta), Some(yellow)) =
                (head.cyan, head.magenta, head.yellow)
            {
                vec![(cyan, Part::Cyan), (magenta, Part::Magenta), (yellow, Part::Yellow)]
            } else {
                Vec::new()
            }
        }
        MatrixDrives::Dimmer => match (head.master_dimmer, head.own_dimmer) {
            (Some(master), Some(own)) if master != own => {
                vec![(master, Part::Grey), (own, Part::Open)]
            }
            (master, own) => Vec::from_iter(grey(master.or(own))),
        },
        MatrixDrives::White => Vec::from_iter(grey(head.white)),
        MatrixDrives::Amber => Vec::from_iter(grey(head.amber)),
        MatrixDrives::Uv => Vec::from_iter(grey(head.uv)),
        MatrixDrives::Shutter => Vec::from_iter(grey(head.shutter)),
    }
}

/// One channel of a scene, or a coarse and fine pair that fades as a single 16-bit value.
#[derive(Clone, Debug)]
struct PlannedFade {
    index: usize,
    coarse: Option<u8>,
    fine: Option<u8>,
    can_fade: bool,
    intensity: bool,
    /// Where the fade starts when a chaser goes from one scene to the next: the value in the
    /// scene before.
    coarse_from: Option<u8>,
    fine_from: Option<u8>,
}

impl PlannedFade {
    fn width(&self) -> usize {
        1 + usize::from(self.fine.is_some())
    }

    fn target(&self) -> u32 {
        let coarse = u32::from(self.coarse.unwrap_or(0));
        self.fine.map_or(coarse, |fine| coarse << 8 | u32::from(fine))
    }
}

impl Plan {
    pub fn new(show: &Show) -> Self {
        let in_use = show.fixtures.values().map(|fixture| fixture.universe);
        let universes = in_use.chain(show.universe_range());
        let universes = universes.map(|universe| usize::from(universe) + 1).max().unwrap_or(0);
        let mut slots = vec![None; universes * UNIVERSE_SIZE];
        let mut curves = Vec::new();
        let mut fixtures = BTreeMap::new();
        for (&id, fixture) in &show.fixtures {
            let first_slot = fixture.universe as usize * UNIVERSE_SIZE + fixture.address as usize;
            for (&channel, name) in &fixture.modifiers {
                curves.push((first_slot + channel as usize, show.modifiers[name].curve()));
            }
            let channels = show.channels(fixture).unwrap_or_default();
            for (offset, channel) in channels.iter().enumerate() {
                let merge = fixture.merge.get(&(offset as u16)).copied();
                let merge = merge.unwrap_or_else(|| channel.default_merge());
                slots[first_slot + offset] = Some(Slot {
                    owner: id,
                    merge,
                    mastered: channel.group == ChannelGroup::Intensity && merge == Merge::Htp,
                    default: channel.default,
                });
            }
            let planned = channels.iter().enumerate().map(|(offset, channel)| PlannedChannel {
                fine: channel.fine
                    && offset > 0
                    && !channels[offset - 1].fine
                    && channels[offset - 1].group == channel.group,
                can_fade: !fixture.no_fade.contains(&(offset as u16)),
                intensity: channel.group == ChannelGroup::Intensity,
                colour: channel.colour,
            });
            fixtures.insert(id, PlannedFixture { first_slot, channels: planned.collect() });
        }
        let efx = show.functions.iter().filter_map(|(&id, function)| match &function.kind {
            FunctionKind::Efx(efx) => Some((id, PlannedEfx::new(show, &fixtures, efx))),
            _ => None,
        });
        let efx = efx.collect();
        let (mut canvases, mut matrices) = (BTreeMap::new(), BTreeMap::new());
        for (&id, function) in &show.functions {
            if let FunctionKind::Matrix(matrix) = &function.kind
                && let Some((canvas, pixels)) = plan_matrix(show, &fixtures, matrix)
            {
                canvases.insert(id, canvas);
                matrices.insert(id, pixels);
            }
        }
        let palettes = show.functions.iter().filter_map(|(&id, function)| {
            let scene = function.scene().filter(|scene| !scene.palettes.is_empty())?;
            Some((id, palette_values(show, scene)))
        });
        let palettes = palettes.collect();
        let channels_groups = show.channels_groups.iter().map(|(id, group)| {
            let channels = group.channels.iter().map(|(id, channel)| {
                let fixture = &show.fixtures[id];
                DmxChannel::new(fixture.universe, fixture.address + channel)
            });
            (*id, PlannedGroup { input: group.input, channels: channels.collect() })
        });
        let channels_groups = channels_groups.collect();
        Self {
            pads: PlannedPads::new(show, &fixtures),
            passthrough: show
                .universes
                .iter()
                .filter_map(|(&id, universe)| Some((usize::from(id), universe.passthrough?)))
                .collect(),
            universes,
            slots,
            fixtures,
            functions: show.functions.clone(),
            startup: show.startup,
            efx,
            palettes,
            colours: PlannedColours::new(show),
            beats: show.beats,
            canvases,
            scripts: show.scripts.clone(),
            matrices,
            curves,
            layout: Arc::new(Layout::new(show)),
            cue_stacks: show.cue_stacks.clone(),
            channels_groups,
        }
    }

    fn script(&self, pattern: &PatternRef) -> Option<Arc<str>> {
        match pattern {
            PatternRef::Script(name) => self.scripts.get(name).cloned(),
            PatternRef::Plain
            | PatternRef::Text(_)
            | PatternRef::Picture(_)
            | PatternRef::Sound => None,
        }
    }

    fn has_pattern(&self, pattern: &PatternRef) -> bool {
        !matches!(pattern, PatternRef::Script(_)) || self.script(pattern).is_some()
    }

    /// Changes how a matrix looks, but not where it is.
    fn set_matrix(&mut self, id: FunctionId, matrix: Matrix) {
        let script = self.script(&matrix.pattern);
        if let Some(canvas) = self.canvases.get_mut(&id) {
            canvas.script = script;
        }
        if let Some(function) = self.functions.get_mut(&id) {
            function.kind = FunctionKind::Matrix(matrix);
        }
    }

    pub(crate) fn has_channel(&self, fixture: FixtureId, channel: u32) -> bool {
        let channel = u16::try_from(channel).ok();
        channel.is_some_and(|channel| self.channel(fixture, channel).is_some())
    }

    /// How many channels each fixture has.
    pub(crate) fn channel_counts(&self) -> BTreeMap<FixtureId, u32> {
        self.fixtures.iter().map(|(&id, fixture)| (id, fixture.channels.len() as u32)).collect()
    }

    fn channel(&self, fixture: FixtureId, channel: u16) -> Option<(usize, PlannedChannel)> {
        let fixture = self.fixtures.get(&fixture)?;
        let channel = usize::from(channel);
        Some((fixture.first_slot + channel, *fixture.channels.get(channel)?))
    }

    pub(crate) fn has(&self, DmxChannel(channel): DmxChannel) -> bool {
        (channel as usize) < self.slots.len()
    }

    /// See [`PlannedChannel::fade`].
    fn fixed_fade(&self, DmxChannel(channel): DmxChannel, value: u8) -> Option<Fade> {
        let index = channel as usize;
        let owner = self.slots.get(index)?.map(|slot| &self.fixtures[&slot.owner]);
        let known = owner.map(|fixture| fixture.channels[index - fixture.first_slot]);
        Some(known.unwrap_or(PlannedChannel::DIMMER).fade(index, 1, value.into()))
    }

    /// How many channels of the universe are in use, up to and including the last fixture.
    fn used_channels(&self, universe: u16) -> usize {
        let slots = self.slots.chunks(UNIVERSE_SIZE).nth(universe as usize).unwrap_or_default();
        slots.iter().rposition(Option::is_some).map_or(0, |last| last + 1)
    }

    /// Where the values of a matrix or an effect go. `None` for other functions.
    fn driven_by(&self, id: FunctionId) -> Option<BTreeSet<usize>> {
        match self.functions[&id].kind {
            FunctionKind::Matrix(_) => {
                let pixels = self.matrices.get(&id).into_iter().flatten();
                let channels = pixels.flat_map(|pixel| &pixel.channels);
                Some(channels.map(|channel| channel.index).collect())
            }
            FunctionKind::Efx(_) => Some(self.efx[&id].indices()),
            _ => None,
        }
    }

    /// Takes these central colours instead of those of the show. Returns the ones that are others now.
    fn recolour(&mut self, live: &LiveColours) -> BTreeSet<CentralColourId> {
        let live = live.iter().map(|(id, (rgb, _))| (*id, *rgb)).collect();
        let (changed, users) = self.colours.set(&live);
        for user in users {
            let Some(function) = self.functions.get_mut(&user) else { continue };
            for (values, followers) in function.followers_mut() {
                self.colours.paint(values, followers);
            }
            if let FunctionKind::Matrix(matrix) = &mut function.kind {
                matrix.paint(|id| self.colours.now.get(&id).copied());
            }
        }
        changed
    }

    fn with_palettes(&self, scene: FunctionId, values: Values) -> Values {
        let Some(palettes) = self.palettes.get(&scene) else { return values };
        over_palettes(palettes.clone(), values)
    }

    /// `from` holds the values of the scene before, if a chaser goes from one to the next.
    fn fades(&self, values: &Values, from: Option<&Values>) -> Vec<PlannedFade> {
        let mut fades: Vec<PlannedFade> = Vec::new();
        for (id, values) in values {
            let Some(fixture) = self.fixtures.get(id) else { continue };
            for (&number, &value) in values {
                let from = from.and_then(|from| from.get(id)?.get(&number).copied());
                let number = number as usize;
                let Some(&channel) = fixture.channels.get(number) else { continue };
                let index = fixture.first_slot + number;
                if !channel.fine {
                    fades.push(PlannedFade {
                        index,
                        coarse: Some(value),
                        fine: None,
                        can_fade: channel.can_fade,
                        intensity: channel.intensity,
                        coarse_from: from,
                        fine_from: None,
                    });
                } else if let Some(fade) = fades.last_mut().filter(|fade| fade.index == index - 1) {
                    fade.fine = Some(value);
                    fade.fine_from = from;
                } else {
                    let coarse = fixture.channels[number - 1];
                    fades.push(PlannedFade {
                        index: index - 1,
                        coarse: None,
                        fine: Some(value),
                        can_fade: coarse.can_fade,
                        intensity: coarse.intensity,
                        coarse_from: None,
                        fine_from: from,
                    });
                }
            }
        }
        fades
    }
}

/// Something that changes the light now. Unlike a command, it cannot be undone.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum LiveAction {
    Start(FunctionId),
    /// Starts a function as if it had started this many milliseconds ago, also when it runs.
    StartFrom(FunctionId, u32),
    /// Starts a chaser or sequence at a step, or goes there if it runs. Counted as the steps are in
    /// the show, also in random order.
    StartAt(FunctionId, u32),
    /// Goes to the next step of a running chaser or sequence, or to the one before.
    NextStep(FunctionId),
    PreviousStep(FunctionId),
    Stop(FunctionId),
    /// Holds a running function and everything that it runs, with its light, or lets it go on.
    Pause(FunctionId, bool),
    /// From 0 to 1, until the function ends. It can be set before the function starts. A function
    /// that starts others passes its level on to them.
    Level(FunctionId, f64),
    StopAll {
        /// In milliseconds, for functions that do not fade out by themselves.
        fade_out: u32,
    },
    GrandMaster(u8),
    Blackout(bool),
    /// Switches between operating the show, which starts its startup function, and designing it,
    /// which stops everything like [`LiveAction::StopAll`]. That is how QLC+ 4 does it. QLC+ 5
    /// starts the function as soon as the show is opened.
    Operate(bool),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveState {
    /// Running functions, including the ones started by other functions. The latest is last.
    pub active: Vec<FunctionId>,
    /// The current step of the chasers and sequences among them, once the first one has begun.
    pub steps: BTreeMap<FunctionId, u32>,
    pub grand_master: u8,
    pub blackout: bool,
    /// The show is operated and not designed.
    pub operating: bool,
    /// The central colours that are others than in the show, and the scene that sets each.
    pub colours: BTreeMap<CentralColourId, FunctionId>,
}

/// Where a timeline or a sound is that runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Position {
    pub function: FunctionId,
    pub position_ms: u32,
    pub is_paused: bool,
}

impl Default for LiveState {
    fn default() -> Self {
        Self {
            active: Vec::new(),
            steps: BTreeMap::new(),
            grand_master: 255,
            blackout: false,
            operating: false,
            colours: BTreeMap::new(),
        }
    }
}

/// A channel on its way from one value to another.
///
/// The arithmetic copies QLC+, including that it cuts off fractions.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Fade {
    index: usize,
    width: usize,
    start: u32,
    target: u32,
    current: u32,
    elapsed_ms: u32,
    fade_ms: u32,
    can_fade: bool,
    intensity: bool,
    /// The value is added to what is there. The middle of the range changes nothing.
    relative: bool,
    /// It fades from the value of the scene before, instead of from what is there.
    crossfade: bool,
    /// The value wins, even over higher ones.
    force: bool,
    end: FadeEnd,
}

/// What a fade does once its scene has been stopped.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
enum FadeEnd {
    /// The scene is running, or this is an intensity channel that fades to 0.
    None,
    /// Look up which value the scenes below leave on the channel, and fade there.
    FindTarget,
    /// Let go of the channel when the target is reached.
    Release,
}

impl Fade {
    fn new(planned: &PlannedFade, fade_ms: u32, values: &[u8]) -> Self {
        let mut fade = Self {
            index: planned.index,
            width: planned.width(),
            start: 0,
            target: planned.target(),
            current: 0,
            elapsed_ms: 0,
            fade_ms: if planned.can_fade { fade_ms } else { 0 },
            can_fade: planned.can_fade,
            intensity: planned.intensity,
            relative: false,
            crossfade: planned.coarse_from.or(planned.fine_from).is_some(),
            force: false,
            end: FadeEnd::None,
        };
        fade.current = fade.read(values);
        if let Some(from) = planned.coarse_from {
            let shift = 8 * (fade.width - 1);
            fade.current = fade.current & !(0xff << shift) | u32::from(from) << shift;
        }
        if let Some(from) = planned.fine_from {
            fade.current = fade.current & !0xff | u32::from(from);
        }
        fade.start = fade.current;
        if planned.coarse.is_none() {
            // QLC+ moves the coarse channel to 0 when a scene only holds the fine one.
            fade.start &= 0xff;
        }
        fade
    }

    fn read(&self, values: &[u8]) -> u32 {
        values[self.index..self.index + self.width]
            .iter()
            .fold(0, |sum, &byte| sum << 8 | u32::from(byte))
    }

    fn retarget(&mut self, target: u32, fade_ms: u32) {
        self.start = self.current;
        self.target = target;
        self.elapsed_ms = 0;
        self.fade_ms = if self.can_fade { fade_ms } else { 0 };
    }

    fn advance(&mut self, elapsed_ms: u32) {
        self.elapsed_ms = self.elapsed_ms.saturating_add(elapsed_ms);
        self.current = if self.done() {
            self.target
        } else {
            let part = f64::from(self.elapsed_ms) / f64::from(self.fade_ms);
            let moved = (f64::from(self.start.abs_diff(self.target)) * part) as u32;
            if self.target > self.start { self.start + moved } else { self.start - moved }
        };
    }

    fn done(&self) -> bool {
        self.elapsed_ms >= self.fade_ms
    }

    /// The value at the level of the function and of the chaser that runs it.
    fn at_level(&self, level: f64, parent_level: f64) -> u32 {
        if self.can_fade && self.crossfade && self.fade_ms == 0 {
            // Stops on the way from the scene before.
            let moved = (f64::from(self.start.abs_diff(self.target)) * level) as u32;
            let value =
                if self.target > self.start { self.start + moved } else { self.start - moved };
            (f64::from(value) * parent_level) as u32
        } else if self.can_fade && self.intensity {
            (f64::from(self.current) * (level * parent_level) + 0.5).floor() as u32
        } else {
            self.current
        }
    }

    fn write(&self, current: u32, values: &mut [u8], slots: &[Option<Slot>], blend: Blend) {
        let htp = slots[self.index].is_some_and(|slot| slot.merge == Merge::Htp);
        let mut new = current;
        if self.relative {
            let shift = 8 * (self.width - 1);
            let sum = (self.read(values) + current).saturating_sub(0x7f << shift);
            new = sum.min((0x100 << shift) - 1);
        } else {
            let below = self.read(values);
            let max = (0x100_u32 << (8 * (self.width - 1))) - 1;
            new = match blend {
                _ if self.force => new,
                Blend::Normal if htp && new < below => return,
                Blend::Normal => new,
                Blend::Mask => (below as f32 * (new as f32 / max as f32)) as u32,
                Blend::Add => (below + new).min(max),
                Blend::Subtract => below.saturating_sub(new),
            };
        }
        for (offset, value) in values[self.index..self.index + self.width].iter_mut().enumerate() {
            *value = (new >> (8 * (self.width - 1 - offset))) as u8;
        }
    }
}

/// The ticks after a restart, which catch up with the show. One long tick would not do, because
/// chasers and beats advance by one step per tick at most.
const CATCH_UP_TICK: Duration = Duration::from_millis(20);

/// A speed that somebody set by hand.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct LiveSpeed {
    /// The one in the show.
    edited: Speed,
    live: Speed,
}

/// A matrix whose looks somebody changed on the console.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct LiveMatrix {
    /// The one in the show.
    edited: Matrix,
    live: Matrix,
}

/// Something new for the looks of a matrix.
#[derive(Clone, Debug)]
pub(crate) enum MatrixChange {
    /// One of its colours, counted from 0.
    Colour(u8, Option<u32>),
    /// A pattern and some of its settings.
    Pattern(PatternRef, BTreeMap<String, String>),
}

/// What changes in a matrix once its round is over.
#[derive(Debug)]
struct Waiting {
    /// The round in which it was asked for.
    round: u32,
    changes: Vec<MatrixChange>,
}

impl Waiting {
    /// Takes out what a newer change replaces. The new pattern gets the settings that waited, because
    /// the settings of a matrix outlast its pattern.
    fn replace(&mut self, change: &mut MatrixChange) {
        let replaced = |before: &mut MatrixChange| match (&*before, &*change) {
            (MatrixChange::Colour(old, _), MatrixChange::Colour(new, _)) => old == new,
            (MatrixChange::Pattern(..), MatrixChange::Pattern(..)) => true,
            _ => false,
        };
        let replaced: Vec<_> = self.changes.extract_if(.., replaced).collect();
        for before in replaced {
            if let (MatrixChange::Pattern(_, mut old), MatrixChange::Pattern(_, new)) =
                (before, &mut *change)
            {
                old.append(new);
                *new = old;
            }
        }
    }
}

/// Central colours that running scenes set, each with the scene that started last.
type LiveColours = BTreeMap<CentralColourId, (u32, FunctionId)>;

/// Everything that a restart must not lose, see [`Playback::saved`].
#[derive(Debug, Serialize)]
pub struct SavedPlayback<'a> {
    runner: &'a Runner,
    faders: &'a [Fader],
    grand_master: u8,
    blackout: bool,
    operating: bool,
    speeds: &'a BTreeMap<FunctionId, LiveSpeed>,
    live_matrices: &'a BTreeMap<FunctionId, LiveMatrix>,
    colour_setters: &'a [FunctionId],
    now_ms: i64,
    values: Cow<'a, [u8]>,
    below: &'a [u8],
    desk: &'a Desk,
    simple_desk: &'a SimpleDesk,
    received: &'a BTreeMap<usize, Received>,
}

/// What was read back, see [`Playback::restore`].
#[derive(Debug, Deserialize)]
pub struct RestoredPlayback {
    runner: Runner,
    faders: Vec<Fader>,
    grand_master: u8,
    blackout: bool,
    operating: bool,
    speeds: BTreeMap<FunctionId, LiveSpeed>,
    #[serde(default)]
    live_matrices: BTreeMap<FunctionId, LiveMatrix>,
    #[serde(default)]
    colour_setters: Vec<FunctionId>,
    now_ms: i64,
    values: Vec<u8>,
    below: Vec<u8>,
    desk: Desk,
    /// Older versions do not have it.
    #[serde(default)]
    simple_desk: SimpleDesk,
    #[serde(default)]
    received: BTreeMap<usize, Received>,
}

/// The channels that something holds or is letting go of.
#[derive(Debug, Serialize, Deserialize)]
struct Fader {
    owner: Owner,
    priority: Priority,
    blend: Blend,
    fades: Vec<Fade>,
    level: f64,
    parent_level: f64,
    stopping: bool,
    /// Its fades stand still.
    #[serde(default)]
    paused: bool,
    /// What is left of the fade with which the function came in.
    #[serde(default)]
    fade_in_left_ms: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
enum Owner {
    Function(FunctionId),
    /// The function is only shown as long as a button is held.
    Flash(FunctionId),
    /// The channels of a script in one universe. Like in QLC+, the first one that it sets decides which
    /// functions it wins over there.
    Script(FunctionId, usize),
    /// A level slider of the console.
    Slider(WidgetId),
    /// An XY pad of the console.
    Pad(WidgetId),
    /// How far an XY pad moves the heads of a scene.
    Shift(WidgetId),
    /// What somebody is editing right now, see [`Playback::preview`].
    Preview(u64),
    /// The cue of a playback of Simple Desk, in one universe. Like in QLC+, the first cue that uses the
    /// universe decides which playbacks it wins over there.
    Cues(CueStackId, u32),
    /// The first cue of a playback, as long as somebody holds its button.
    CueFlash(CueStackId),
    SimpleDesk,
}

impl Owner {
    fn function(self) -> Option<FunctionId> {
        match self {
            Self::Function(id) | Self::Flash(id) | Self::Script(id, _) => Some(id),
            Self::Slider(_)
            | Self::Pad(_)
            | Self::Shift(_)
            | Self::Preview(_)
            | Self::Cues(..)
            | Self::CueFlash(_)
            | Self::SimpleDesk => None,
        }
    }
}

/// Faders with a higher priority come later, and so they can win.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
enum Priority {
    Normal,
    /// Relative effects, which build on everything else, and sliders that follow their channels.
    OnTop,
    Flash,
    SimpleDesk,
}

/// Turns running functions into DMX, one tick at a time.
#[derive(Debug)]
pub struct Playback {
    plan: Arc<Plan>,
    patterns: Box<dyn PatternSource>,
    runner: Runner,
    /// In the order they were started. Later ones win on latest-value channels.
    faders: Vec<Fader>,
    /// By editor, see [`Self::preview`].
    previews: BTreeMap<u64, Staged>,
    grand_master: u8,
    blackout: bool,
    operating: bool,
    time: Option<DayTime>,
    /// The speeds that were set by hand, until somebody edits them.
    speeds: BTreeMap<FunctionId, LiveSpeed>,
    /// The same for the looks of matrices.
    live_matrices: BTreeMap<FunctionId, LiveMatrix>,
    /// A restart finds them again, because the scenes run.
    live_colours: LiveColours,
    /// The scenes that set them, in the order in which they started.
    colour_setters: Vec<FunctionId>,
    /// A restart loses these. Each holds at most one pattern and one change of each colour.
    waiting: BTreeMap<FunctionId, Waiting>,
    /// How long it plays already.
    now_ms: i64,
    /// Where between two ticks the current action is.
    offset_ms: i64,
    /// Values before grand master and blackout. Latest-value channels keep theirs between ticks.
    values: Vec<u8>,
    output: Vec<[u8; UNIVERSE_SIZE]>,
    /// The values below everything with a higher priority, for sliders that follow them.
    below: Vec<u8>,
    desk: Desk,
    simple_desk: SimpleDesk,
    received: BTreeMap<usize, Received>,
    /// How many channels of each universe Simple Desk or an input has used. This never gets less, because a
    /// device would keep the value of a channel that is no longer sent.
    used: BTreeMap<usize, usize>,
}

/// What the input of a universe has sent last. It is known for every universe, so that it is there as soon as
/// one passes it on.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Received {
    values: Vec<u8>,
    /// The channels that the input has changed later than the show, for [`Passthrough::Latest`].
    is_later: Vec<bool>,
    /// What the show had there in the last tick.
    #[serde(skip)]
    shown: Vec<u8>,
    /// The number of channels up to the last one that was ever sent.
    used: usize,
}

impl Received {
    fn new(shown: &[u8]) -> Self {
        Self {
            values: vec![0; UNIVERSE_SIZE],
            is_later: vec![false; UNIVERSE_SIZE],
            shown: shown.into(),
            used: 0,
        }
    }

    fn is_complete(&self) -> bool {
        let Self { values, is_later, used, .. } = self;
        values.len() == UNIVERSE_SIZE && is_later.len() == UNIVERSE_SIZE && *used <= UNIVERSE_SIZE
    }

    /// Passing on begins: the input has every channel where it sends something, like in QLC+.
    fn begin(&mut self, shown: &[u8]) {
        self.shown = shown.into();
        self.is_later = self.values.iter().map(|value| *value != 0).collect();
    }

    /// Takes note of what the show has changed.
    fn follow(&mut self, shown: &[u8]) {
        for ((before, &now), is_later) in self.shown.iter_mut().zip(shown).zip(&mut self.is_later) {
            if std::mem::replace(before, now) != now {
                *is_later = false;
            }
        }
    }

    fn merged(&self, mode: Passthrough, channel: usize, value: u8) -> u8 {
        match mode {
            Passthrough::Highest => self.values[channel].max(value),
            Passthrough::Latest if !self.is_later[channel] => value,
            Passthrough::Latest | Passthrough::Input => self.values[channel],
        }
    }
}

/// What scripts in JavaScript need of the playback around them.
pub(crate) struct Stage<'a> {
    pub plan: &'a Plan,
    /// Those of the tick before, before grand master and blackout.
    pub values: &'a [u8],
    pub sources: &'a mut dyn PatternSource,
}

/// What happened to functions in a tick.
#[derive(Clone, Copy, Debug)]
pub(crate) enum RunEvent {
    Started(FunctionId),
    Ended(FunctionId),
    /// A function with steps has got to this one.
    Step(FunctionId, usize),
}

/// What running functions ask for. See [`Runner::tick`].
#[derive(Debug)]
pub(crate) enum FaderChange {
    Start {
        function: FunctionId,
        fade_in_ms: u32,
        blend_from: Option<Values>,
        values: Values,
    },
    Move {
        efx: FunctionId,
        moves: Vec<Move>,
    },
    Paint {
        matrix: FunctionId,
        pixels: Pixels,
        fade_in_ms: u32,
        fade_out_ms: u32,
    },
    Level {
        function: FunctionId,
        level: f64,
        parent_level: f64,
    },
    Stop {
        function: FunctionId,
        fade_out_ms: u32,
    },
    /// The values no longer start at those of the scene before.
    Unblend(FunctionId),
    Pause {
        function: FunctionId,
        on: bool,
    },
    /// A script sets a channel, which keeps the value until the script ends.
    Set {
        script: FunctionId,
        fixture: FixtureId,
        channel: u32,
        value: u8,
        fade_ms: u32,
        level: f64,
    },
    /// A script has ended.
    LetGo {
        script: FunctionId,
    },
    Blackout(bool),
    /// Only for what still fades out.
    PauseEnd {
        function: FunctionId,
        on: bool,
    },
}

impl Default for Playback {
    fn default() -> Self {
        Self {
            plan: Arc::default(),
            patterns: Box::new(NoPatterns),
            runner: Runner::default(),
            faders: Vec::new(),
            previews: BTreeMap::new(),
            grand_master: 255,
            blackout: false,
            operating: false,
            time: None,
            speeds: BTreeMap::new(),
            live_matrices: BTreeMap::new(),
            live_colours: LiveColours::new(),
            colour_setters: Vec::new(),
            waiting: BTreeMap::new(),
            now_ms: 0,
            offset_ms: 0,
            values: Vec::new(),
            output: Vec::new(),
            below: Vec::new(),
            desk: Desk::default(),
            simple_desk: SimpleDesk::default(),
            received: BTreeMap::new(),
            used: BTreeMap::new(),
        }
    }
}

impl Playback {
    /// `seed` decides the order of random chasers.
    pub fn with_seed(seed: u64) -> Self {
        Self { runner: Runner::new(seed), ..Self::default() }
    }

    /// Without this, matrices with scripts, texts or pictures stay dark.
    pub fn with_patterns(self, patterns: Box<dyn PatternSource>) -> Self {
        Self { patterns, ..self }
    }

    /// What the user started, with the level it was given.
    pub fn started(&self) -> Vec<(FunctionId, Option<f64>)> {
        self.runner.started()
    }

    pub fn saved(&self) -> SavedPlayback<'_> {
        SavedPlayback {
            runner: &self.runner,
            faders: &self.faders,
            grand_master: self.grand_master,
            blackout: self.blackout,
            operating: self.operating,
            speeds: &self.speeds,
            live_matrices: &self.live_matrices,
            colour_setters: &self.colour_setters,
            now_ms: self.now_ms,
            values: self.unlit_values(),
            below: &self.below,
            desk: &self.desk,
            simple_desk: &self.simple_desk,
            received: &self.received,
        }
    }

    /// Without what only lights an edit, because editors do not come back.
    fn unlit_values(&self) -> Cow<'_, [u8]> {
        let mut values = Cow::Borrowed(&*self.values);
        for (&fixture, channels) in self.previews.values().flat_map(|staged| &staged.light) {
            let planned =
                channels.keys().filter_map(|&channel| self.plan.channel(fixture, channel));
            for (index, _) in planned {
                let slot = self.plan.slots.get(index).copied().flatten();
                values.to_mut()[index] = slot.map_or(0, |slot| slot.default);
            }
        }
        values
    }

    /// Goes on where the saved playback was, and `later` than that, which takes a while if it is
    /// long. The plan has to be of the same show. Returns false if it cannot be, and then nothing has changed.
    pub fn restore(&mut self, plan: Arc<Plan>, saved: RestoredPlayback, later: Duration) -> bool {
        let RestoredPlayback {
            runner,
            faders,
            grand_master,
            blackout,
            operating,
            speeds,
            live_matrices,
            colour_setters,
            now_ms,
            mut values,
            below,
            desk,
            simple_desk,
            received,
        } = saved;
        if below.len() > values.len() {
            return false;
        }
        // It keeps universes that were removed while it played.
        let universes = plan.universes.max(values.len().div_ceil(UNIVERSE_SIZE));
        values.resize(universes * UNIVERSE_SIZE, 0);
        self.output = vec![[0; UNIVERSE_SIZE]; universes];
        (self.runner, self.faders, self.desk) = (runner, faders, desk);
        self.simple_desk = simple_desk;
        self.simple_desk.let_go();
        for index in 0..self.faders.len() {
            let owner = self.faders[index].owner;
            if let Owner::SimpleDesk | Owner::Cues(..) | Owner::CueFlash(_) = owner {
                self.use_channels(index);
            }
        }
        // Whoever edited something is gone.
        self.faders.retain(|fader| !matches!(fader.owner, Owner::Preview(_)));
        self.previews.clear();
        (self.grand_master, self.blackout) = (grand_master, blackout);
        self.operating = operating;
        (self.values, self.below) = (values, below);
        self.received = received;
        self.received.retain(|universe, it| it.is_complete() && *universe < plan.universes);
        for (universe, received) in &mut self.received {
            received.shown = self.values[universe * UNIVERSE_SIZE..][..UNIVERSE_SIZE].into();
        }
        (self.speeds, self.now_ms) = (speeds, now_ms);
        self.live_matrices = live_matrices;
        self.colour_setters = colour_setters;
        self.plan = self.with_live_changes(plan);
        self.runner.restore(&self.plan, self.patterns.as_mut());
        let layout = self.plan.layout.clone();
        self.with_desk(|desk, playback| desk.restarted(&layout.console, playback));
        for _ in 0..later.as_millis() / CATCH_UP_TICK.as_millis() {
            self.tick(CATCH_UP_TICK);
        }
        // They may have started before the playback was interrupted.
        self.runner.take_programs();
        true
    }

    pub fn state(&self) -> LiveState {
        let active = self.runner.active();
        let step = |&id: &FunctionId| Some((id, self.runner.current_step(id)? as u32));
        LiveState {
            steps: active.iter().filter_map(step).collect(),
            active,
            grand_master: self.grand_master,
            blackout: self.blackout,
            operating: self.operating,
            colours: self.live_colours.iter().map(|(id, (_, setter))| (*id, *setter)).collect(),
        }
    }

    /// The result of the last tick.
    pub fn output(&self) -> &[[u8; UNIVERSE_SIZE]] {
        &self.output
    }

    /// What all channels of all fixtures have in [`Self::output`], but without the grand master, the
    /// blackout and the curves. A scene with these values gives the same picture.
    pub fn stage_values(&self) -> Values {
        let of = |fixture: &PlannedFixture| {
            let slots = fixture.first_slot..fixture.first_slot + fixture.channels.len();
            (0..).zip(slots.map(|slot| self.with_input(slot))).collect()
        };
        self.plan.fixtures.iter().map(|(&id, fixture)| (id, of(fixture))).collect()
    }

    fn with_input(&self, slot: usize) -> u8 {
        let (universe, value) = (slot / UNIVERSE_SIZE, self.values[slot]);
        let mode = self.plan.passthrough.get(&universe);
        mode.zip(self.received.get(&universe))
            .map_or(value, |(mode, received)| received.merged(*mode, slot % UNIVERSE_SIZE, value))
    }

    /// Switches to an edited show. Running functions go on with their new values.
    pub fn set_plan(&mut self, plan: Arc<Plan>) {
        self.change_plan(plan, false);
    }

    /// The same, but scenes that run keep their old values until they start again.
    pub fn set_plan_blind(&mut self, plan: Arc<Plan>) {
        self.change_plan(plan, true);
    }

    fn change_plan(&mut self, plan: Arc<Plan>, blind: bool) {
        let plan = self.with_live_changes(plan);
        // Never drop a universe, so that its fixtures go dark instead of keeping their last frame.
        let universes = plan.universes.max(self.output.len());
        self.values.resize(universes * UNIVERSE_SIZE, 0);
        self.output.resize(universes, [0; UNIVERSE_SIZE]);
        for (universe, mode) in &plan.passthrough {
            if self.plan.passthrough.get(universe) != Some(mode)
                && let Some(received) = self.received.get_mut(universe)
            {
                received.begin(&self.values[universe * UNIVERSE_SIZE..][..UNIVERSE_SIZE]);
            }
        }
        let slot = |plan: &Plan, index: usize| plan.slots.get(index).copied().flatten();
        for (index, value) in self.values.iter_mut().enumerate() {
            let new = slot(&plan, index);
            if new != slot(&self.plan, index) {
                *value = new.map_or(0, |slot| slot.default);
            }
        }

        self.runner.change_plan(&self.plan, &plan, blind, self.patterns.as_mut());
        self.faders.retain(|fader| {
            let Some(id) = fader.owner.function() else { return true };
            let Some(new) = plan.functions.get(&id) else { return false };
            let has_place = match &new.kind {
                FunctionKind::Efx(efx) => efx.relative == (fader.priority == Priority::OnTop),
                _ => true,
            };
            has_place && self.plan.functions.get(&id).is_some_and(|old| old.goes_on_as(new))
        });
        for fader in self.faders.iter_mut().filter(|fader| fader.stopping && fader.paused) {
            let function = fader.owner.function();
            fader.paused = function.is_some_and(|id| self.runner.holds(&plan.functions, id));
        }
        for fader in &mut self.faders {
            if let Owner::Pad(_) | Owner::Shift(_) = fader.owner {
                // The desk fills it again, below or in the next tick.
                fader.fades.clear();
                continue;
            }
            if let Owner::Slider(id) = fader.owner {
                // The fixtures may have moved.
                let channels = self.plan.layout.console.get(&id).into_iter();
                let places: BTreeMap<_, _> = channels
                    .flat_map(Widget::channels)
                    .filter_map(|(id, channel)| {
                        Some((self.plan.channel(id, channel)?.0, plan.channel(id, channel)?.0))
                    })
                    .collect();
                fader.fades.retain_mut(|fade| {
                    let place = places.get(&fade.index);
                    fade.index = place.copied().unwrap_or(fade.index);
                    place.is_some()
                });
                continue;
            }
            if let Owner::Cues(..) | Owner::CueFlash(_) = fader.owner {
                fader.fades.retain_mut(|fade| {
                    let now = plan.fixed_fade(DmxChannel(fade.index as u32), 0);
                    let Some(Fade { can_fade, intensity, .. }) = now else { return false };
                    (fade.can_fade, fade.intensity) = (can_fade, intensity);
                    true
                });
                continue;
            }
            if fader.owner == Owner::SimpleDesk {
                // It is filled again in the next tick.
                fader.fades.retain(|fade| fade.index < plan.slots.len());
                continue;
            }
            // Previews start again below.
            let Some(id) = fader.owner.function() else { continue };
            let function = &plan.functions[&id];
            fader.blend = function.blend;
            let is_flash = matches!(fader.owner, Owner::Flash(_));
            if fader.stopping || is_flash || function.scene().is_none() {
                let driven = plan.driven_by(id).filter(|_| !fader.stopping);
                fader.fades.retain(|fade| {
                    let still_used =
                        driven.as_ref().is_none_or(|driven| driven.contains(&fade.index));
                    let mut slots = fade.index..fade.index + fade.width;
                    still_used && slots.all(|index| slot(&plan, index) == slot(&self.plan, index))
                });
                continue;
            }
            let old = std::mem::take(&mut fader.fades);
            let values = self.runner.scene_values(&plan.functions, id).clone();
            let values = plan.with_palettes(id, values);
            fader.fades = plan
                .fades(&values, None)
                .iter()
                .map(|planned| {
                    let same =
                        |fade: &&Fade| fade.index == planned.index && fade.width == planned.width();
                    let Some(fade) = old.iter().find(same) else {
                        return Fade::new(planned, 0, &self.values);
                    };
                    let mut fade = fade.clone();
                    if fade.target != planned.target() {
                        fade.retarget(planned.target(), 0);
                    }
                    fade
                })
                .collect();
        }
        self.simple_desk.change_plan(&self.plan, &plan);
        let old = std::mem::replace(&mut self.plan, plan);
        let (old, new) = (old.layout.clone(), self.plan.layout.clone());
        // The fixtures may have moved.
        for (editor, staged) in self.previews.clone() {
            self.preview(editor, Some(staged));
        }
        self.with_desk(|desk, playback| {
            if old.console != new.console {
                desk.change(&old, &new, playback);
            }
            // The cues may have moved, and the next action comes before the next tick.
            desk.after_tick(&new, playback);
            desk.fit_cues(&new, playback);
            desk.hold_pads(&new, playback);
            desk.look_at_matrices(&new.console, playback, |_| true);
        });
    }

    /// Keeps the speeds and the looks of matrices that were set by hand, except those that the show has
    /// changed.
    fn with_live_changes(&mut self, mut plan: Arc<Plan>) -> Arc<Plan> {
        self.speeds.retain(|id, speed| {
            plan.functions.get(id).is_some_and(|function| function.speed == speed.edited)
        });
        for (id, speed) in &self.speeds {
            if let Some(function) = Arc::make_mut(&mut plan).functions.get_mut(id) {
                function.speed = speed.live;
            }
        }
        self.live_matrices.retain(|id, LiveMatrix { edited, live }| {
            // It can have the colours that a scene had set.
            edited.paint(|colour| plan.colours.now.get(&colour).copied());
            let own = plan.functions.get(id).and_then(Function::matrix);
            own == Some(&*edited) && plan.has_pattern(&live.pattern)
        });
        if !self.live_colours.is_empty() {
            Arc::make_mut(&mut plan).recolour(&self.live_colours);
        }
        for (&id, LiveMatrix { live, .. }) in &mut self.live_matrices {
            live.paint(|colour| plan.colours.now.get(&colour).copied());
            Arc::make_mut(&mut plan).set_matrix(id, live.clone());
        }
        plan
    }

    pub(crate) fn speed(&self, function: FunctionId) -> Option<Speed> {
        Some(self.plan.functions.get(&function)?.speed)
    }

    /// Changes the speed of a function without an edit. Whatever runs adapts to it.
    pub(crate) fn set_speed(&mut self, function: FunctionId, live: Speed, new_duration: bool) {
        let plan = Arc::make_mut(&mut self.plan);
        let Some(Function { speed, .. }) = plan.functions.get_mut(&function) else { return };
        let edited = *speed;
        self.speeds.entry(function).or_insert(LiveSpeed { edited, live }).live = live;
        *speed = live;
        self.runner.change_speed(&plan.functions, function, new_duration);
    }

    /// A matrix as it looks right now.
    pub(crate) fn matrix(&self, id: FunctionId) -> Option<&Matrix> {
        self.plan.functions.get(&id)?.matrix()
    }

    /// Changes the looks of a matrix without an edit: from its next step on, or from its next round on.
    pub(crate) fn change_matrix(&mut self, id: FunctionId, mut change: MatrixChange, waits: bool) {
        if matches!(&change, MatrixChange::Pattern(pattern, _) if !self.plan.has_pattern(pattern)) {
            return;
        }
        if let Some(waiting) = self.waiting.get_mut(&id) {
            waiting.replace(&mut change);
        }
        if waits && let Some(round) = self.runner.matrix_round(id) {
            let waiting = self.waiting.entry(id);
            waiting.or_insert_with(|| Waiting { round, changes: Vec::new() }).changes.push(change);
        } else {
            self.change_matrix_now(id, &change);
        }
    }

    fn change_matrix_now(&mut self, id: FunctionId, change: &MatrixChange) {
        match change {
            MatrixChange::Colour(index, colour) => self.set_matrix_colour(id, *index, *colour),
            MatrixChange::Pattern(pattern, properties) => {
                self.set_matrix_pattern(id, pattern, properties);
            }
        }
    }

    /// Gives the matrices that began another round, or stopped, what waited for that.
    fn change_waiting_matrices(&mut self) {
        let runner = &self.runner;
        let is_due = |id: &FunctionId, waiting: &mut Waiting| {
            runner.matrix_round(*id) != Some(waiting.round)
        };
        let due: Vec<_> = self.waiting.extract_if(.., is_due).collect();
        if due.is_empty() {
            return;
        }
        for (id, waiting) in &due {
            for change in &waiting.changes {
                self.change_matrix_now(*id, change);
            }
            if let Some(matrix) = self.matrix(*id).cloned() {
                self.runner.begin_round(*id, &matrix);
            }
        }
        let layout = self.plan.layout.clone();
        self.with_desk(|desk, playback| {
            let is_due = |id| due.iter().any(|(due, _)| *due == id);
            desk.look_at_matrices(&layout.console, playback, |it| it.function.is_some_and(is_due));
        });
    }

    /// What a matrix was asked for and waits with, the latest first.
    fn waiting_changes(&self, id: FunctionId) -> impl DoubleEndedIterator<Item = &MatrixChange> {
        self.waiting.get(&id).into_iter().flat_map(|waiting| &waiting.changes).rev()
    }

    /// The pattern of a matrix, also if it still waits for it.
    pub(crate) fn matrix_pattern(&self, id: FunctionId) -> Option<PatternRef> {
        let waiting = self.waiting_changes(id).find_map(|change| match change {
            MatrixChange::Pattern(pattern, _) => Some(pattern),
            MatrixChange::Colour(..) => None,
        });
        waiting.or_else(|| Some(&self.matrix(id)?.pattern)).cloned()
    }

    /// The colours of a matrix, also those that it still waits for.
    pub(crate) fn matrix_colours(&mut self, id: FunctionId) -> Vec<Option<u32>> {
        let mut colours = self.matrix_colours_now(id);
        for change in self.waiting_changes(id).rev() {
            if let MatrixChange::Colour(index, colour) = change {
                set_colour(&mut colours, (*index).into(), *colour);
            }
        }
        colours
    }

    /// The colours of a matrix right now, also if it leaves them to its pattern.
    fn matrix_colours_now(&mut self, id: FunctionId) -> Vec<Option<u32>> {
        let colours = self.matrix(id).map(|matrix| matrix.colours.clone()).unwrap_or_default();
        if !colours.is_empty() {
            return colours;
        }
        let own = self.runner.pattern_colours(id);
        if own.is_empty() { vec![Some(0xff_0000)] } else { own.into_iter().map(Some).collect() }
    }

    /// A setting of the pattern of a matrix, also if it still waits for it.
    pub(crate) fn matrix_property(&mut self, id: FunctionId, name: &str) -> Option<String> {
        let waiting = self.waiting_changes(id).find_map(|change| match change {
            MatrixChange::Pattern(_, properties) => properties.get(name).cloned(),
            MatrixChange::Colour(..) => None,
        });
        if waiting.is_some() {
            return waiting;
        }
        let own = self.runner.matrix_property(id, name);
        own.or_else(|| self.matrix(id)?.properties.get(name).cloned())
    }

    /// Changes a colour of a matrix from its next step on, without an edit.
    fn set_matrix_colour(&mut self, id: FunctionId, index: u8, colour: Option<u32>) {
        if index >= MATRIX_COLOURS {
            return;
        }
        let mut colours = self.matrix_colours_now(id);
        set_colour(&mut colours, index.into(), colour);
        let Some(matrix) = self.matrix(id) else { return };
        let mut live = Matrix { colours, ..matrix.clone() };
        live.followed.remove(&index);
        self.runner.recolour(id, &live);
        self.keep_matrix(id, live);
    }

    /// Changes the pattern of a matrix from its next step on, without an edit. Its other settings stay if
    /// the new pattern has them too.
    fn set_matrix_pattern(
        &mut self,
        id: FunctionId,
        pattern: &PatternRef,
        properties: &BTreeMap<String, String>,
    ) {
        let Some(mut live) = self.matrix(id).cloned() else { return };
        if !self.plan.has_pattern(pattern) {
            return;
        }
        live.pattern = pattern.clone();
        live.properties.extend(properties.clone());
        if let Some(canvas) = self.plan.canvases.get(&id) {
            let canvas = Canvas { script: self.plan.script(pattern), ..canvas.clone() };
            if !self.runner.switch_pattern(id, &mut live, canvas, self.patterns.as_mut()) {
                return;
            }
        }
        let now = &self.plan.colours.now;
        live.drop_strays(|id| now.get(&id).copied());
        self.keep_matrix(id, live);
    }

    fn keep_matrix(&mut self, id: FunctionId, live: Matrix) {
        let Some(edited) = self.matrix(id).cloned() else { return };
        self.live_matrices
            .entry(id)
            .or_insert_with(|| LiveMatrix { edited, live: live.clone() })
            .live = live.clone();
        Arc::make_mut(&mut self.plan).set_matrix(id, live);
    }

    pub(crate) fn tap(&mut self, function: FunctionId) {
        self.runner.tap(&self.plan.functions, function);
    }

    /// The time in milliseconds, for what is counted between ticks too.
    pub(crate) fn now(&self) -> i64 {
        self.now_ms + self.offset_ms
    }

    /// The desk lives in here, but it operates the playback like a user does.
    fn with_desk<T>(&mut self, act: impl FnOnce(&mut Desk, &mut Self) -> T) -> T {
        let mut desk = std::mem::take(&mut self.desk);
        let result = act(&mut desk, self);
        self.desk = desk;
        result
    }

    /// Uses the console.
    pub fn operate(&mut self, action: DeskAction) {
        self.operate_at(None, action, 0);
    }

    /// Uses the console so many milliseconds after the last tick, or before it if negative. That
    /// makes taps more precise than ticks. `by` tells clients apart, because a flash goes on until
    /// the last of them lets go.
    pub fn operate_at(&mut self, by: Option<u64>, action: DeskAction, offset_ms: i64) {
        if let DeskAction::Input { universe, channel, value } = action {
            if self.pass_on(universe, channel, value) {
                return;
            }
            if !self.operating {
                self.simple_desk.input(&self.plan, universe, channel, value);
            }
        }
        self.offset_ms = offset_ms;
        let layout = self.plan.layout.clone();
        self.with_desk(|desk, playback| desk.act(&layout, playback, by, action));
        self.offset_ms = 0;
    }

    /// Takes note of an input that must not change anything. A fader that moved like this only moves something
    /// again once it is where that is.
    pub fn keep_out(&mut self, universe: u16, channel: u32, value: u8) {
        let layout = self.plan.layout.clone();
        self.desk.keep_out(&layout, (universe, channel), value);
    }

    /// Ends the flashes that nobody but this client holds.
    pub fn let_go_of_client(&mut self, by: u64) {
        let layout = self.plan.layout.clone();
        self.with_desk(|desk, playback| desk.let_go_of_client(&layout.console, playback, by));
        self.simple_desk.let_go_of_client(by);
    }

    /// Takes an input for the output of its universe, if that passes it on. Otherwise it is for
    /// [`Self::operate`].
    pub fn pass_on(&mut self, universe: u16, channel: u32, value: u8) -> bool {
        let universe = usize::from(universe);
        let channel = channel as usize;
        let values =
            self.values.get(universe * UNIVERSE_SIZE..).filter(|_| channel < UNIVERSE_SIZE);
        if let Some(shown) = values.and_then(|values| values.get(..UNIVERSE_SIZE)) {
            let received = self.received.entry(universe).or_insert_with(|| Received::new(shown));
            if std::mem::replace(&mut received.values[channel], value) != value {
                received.is_later[channel] = true;
            }
            received.used = received.used.max(channel + 1);
        }
        self.plan.passthrough.contains_key(&universe)
    }

    /// What the input of a universe has sent last, without zeros.
    pub fn received(&self, universe: u16) -> BTreeMap<u32, u8> {
        let values = self.received.get(&usize::from(universe)).map(|received| &received.values);
        (0..).zip(values.into_iter().flatten().copied()).filter(|(_, value)| *value != 0).collect()
    }

    /// The device that has sent something to this universe is not its input any more.
    pub fn forget_input(&mut self, universe: u16) {
        self.received.remove(&usize::from(universe));
    }

    /// Takes over what the inputs of these universes have sent to another playback, after
    /// [`Self::set_plan`]. Their devices only tell what changes.
    pub fn take_inputs(&mut self, from: &Self, universes: impl IntoIterator<Item = u16>) {
        for universe in universes.into_iter().map(usize::from) {
            let values = self.values.get(universe * UNIVERSE_SIZE..);
            if let Some(shown) = values.and_then(|values| values.get(..UNIVERSE_SIZE))
                && let Some(received) = from.received.get(&universe)
            {
                let mut received = received.clone();
                received.begin(shown);
                self.received.insert(universe, received);
            }
        }
    }

    /// Who needs to know how loud the sound input is right now. Without anybody, it can stay closed.
    pub fn listeners(&self) -> Vec<(ListenerId, Listener)> {
        let mut listeners = self.desk.listening(&self.plan.layout);
        listeners.extend(self.runner.listeners(&self.plan));
        listeners
    }

    /// Tells how loud it is for one of [`Self::listeners`].
    pub fn hear(&mut self, listener: ListenerId, levels: Levels) {
        let id = match listener {
            ListenerId::Widget(id) => id,
            ListenerId::Matrix(id) => return self.runner.hear(id, &levels),
            // Not for the show.
            ListenerId::Setup | ListenerId::Preview(_) => return,
        };
        let layout = self.plan.layout.clone();
        self.with_desk(|desk, playback| desk.hear_levels(&layout, playback, id, levels));
    }

    /// Why matrices stay dark, for the user.
    pub fn matrix_problems(&self) -> BTreeMap<FunctionId, String> {
        self.runner.matrix_problems()
    }

    /// Whether [`Self::matrix_problems`] may be others since the last call, although nobody gave this
    /// another show.
    pub fn take_new_problems(&mut self) -> bool {
        self.runner.take_new_problems()
    }

    /// The levels of the audio triggers that are on.
    pub fn levels(&self) -> BTreeMap<WidgetId, Levels> {
        self.desk.levels()
    }

    /// The levels of audio triggers that are new since the last call.
    pub fn take_levels(&mut self) -> BTreeMap<WidgetId, Levels> {
        self.desk.take_levels()
    }

    /// Keeps how the matrices looked on the console before a restart, for the next plan. Those that somebody has
    /// edited since then look as they do in the show.
    pub fn restore_looks(&mut self, saved: &RestoredPlayback) {
        self.live_matrices.clone_from(&saved.live_matrices);
    }

    /// Goes back to operating, without starting the startup function, and puts the console where it
    /// was in another version of the show.
    pub fn restore_desk(&mut self, operating: bool, saved: &DeskState) {
        self.operating = operating;
        let layout = self.plan.layout.clone();
        self.with_desk(|desk, playback| desk.take_over(&layout.console, playback, saved));
    }

    /// Cue lists go on with the cue that they had, if their functions were just started.
    pub fn restore_cues(&mut self, saved: &DeskState) {
        let layout = self.plan.layout.clone();
        self.with_desk(|desk, playback| desk.go_on(&layout.console, playback, saved));
    }

    /// Tells the local time, for clocks. They stand still without it.
    pub fn set_time(&mut self, time: DayTime) {
        self.time = Some(time);
    }

    /// Whether something in the show depends on [`Self::set_time`].
    pub fn needs_time(&self) -> bool {
        self.plan.layout.has_clocks()
    }

    pub(crate) fn time(&self) -> Option<DayTime> {
        self.time
    }

    pub(crate) fn is_operating(&self) -> bool {
        self.operating
    }

    /// `by` is as in [`Self::operate_at`].
    pub fn act_simple_desk(&mut self, by: Option<u64>, action: SimpleDeskAction) {
        let plan = self.plan.clone();
        let mut simple_desk = std::mem::take(&mut self.simple_desk);
        simple_desk.act(&plan, self, by, action);
        self.simple_desk = simple_desk;
    }

    pub fn simple_desk(&self) -> &SimpleDeskState {
        self.simple_desk.state()
    }

    /// Puts Simple Desk where it was in another version of the show. Its cues fade in again.
    pub fn restore_simple_desk(&mut self, saved: &SimpleDeskState) {
        self.simple_desk.take_over(&self.plan, saved);
    }

    /// How many channels of the universe are in use, up to and including the last one.
    pub fn used_channels(&self, universe: u16) -> usize {
        let used = self.used.get(&usize::from(universe)).copied().unwrap_or(0);
        self.plan.used_channels(universe).max(used)
    }

    /// How many channels of a universe reach to the end of its last fixture, whatever Simple Desk does.
    pub fn patched_channels(&self, universe: u16) -> usize {
        self.plan.used_channels(universe)
    }

    /// Simple Desk wins over everything else on these channels, and holds no others.
    pub(crate) fn hold_channels(&mut self, values: &BTreeMap<DmxChannel, u8>) {
        if values.is_empty() {
            return self.stop_fader(Owner::SimpleDesk, 0);
        }
        let plan = self.plan.clone();
        let fades = values.iter().filter_map(|(&channel, &value)| plan.fixed_fade(channel, value));
        let at = self.fader(Owner::SimpleDesk, Priority::SimpleDesk);
        self.faders[at].fades = fades.map(|fade| Fade { force: true, ..fade }).collect();
        self.use_channels(at);
    }

    pub(crate) fn reset_channel(&mut self, DmxChannel(channel): DmxChannel) {
        let index = channel as usize;
        if let Some(value) = self.values.get_mut(index) {
            *value = self.plan.slots.get(index).copied().flatten().map_or(0, |slot| slot.default);
        }
    }

    /// Like in QLC+, only the channels that Simple Desk held go to their defaults. The others go to 0,
    /// also if nothing sets them any more.
    pub(crate) fn reset_universe(&mut self, universe: u16) {
        let first = usize::from(universe) * UNIVERSE_SIZE;
        let Some(values) = self.values.get_mut(first..first + UNIVERSE_SIZE) else { return };
        values.fill(0);
        let held = self.faders.iter().filter(|fader| fader.owner == Owner::SimpleDesk);
        for fade in held.flat_map(|fader| &fader.fades) {
            let slot = self.plan.slots.get(fade.index).copied().flatten();
            if let (true, Some(slot)) = (fade.index / UNIVERSE_SIZE == usize::from(universe), slot)
            {
                self.values[fade.index] = slot.default;
            }
        }
    }

    /// Goes from one cue to the next. Like in QLC+, latest-value channels of the cue before stay, and
    /// channels that never fade do so here.
    pub(crate) fn play_cue(&mut self, stack: CueStackId, old: Option<&Cue>, new: &Cue, level: f64) {
        let plan = self.plan.clone();
        let out = old
            .into_iter()
            .flat_map(|cue| cue.values.keys().map(|&channel| (channel, None, cue.speed.fade_out)));
        let into =
            new.values.iter().map(|(&channel, &value)| (channel, Some(value), new.speed.fade_in));
        for (channel, value, fade_ms) in out.chain(into) {
            let Some(fixed) = plan.fixed_fade(channel, 0) else { continue };
            if value.is_none() && !fixed.intensity {
                continue;
            }
            let at = self.fader(Owner::Cues(stack, channel.universe()), Priority::Normal);
            self.faders[at].level = level;
            let fades = &mut self.faders[at].fades;
            let known = fades.iter().position(|fade| fade.index == fixed.index);
            let known = known.unwrap_or_else(|| {
                let current = self.values[fixed.index].into();
                fades.push(Fade { current, ..fixed });
                fades.len() - 1
            });
            fades[known].retarget(value.unwrap_or(0).into(), 0);
            fades[known].fade_ms = fade_ms;
            self.use_channel(channel);
        }
    }

    pub(crate) fn dim_cues(&mut self, stack: CueStackId, level: f64) {
        for owner in self.cues_of(stack) {
            self.dim(owner, level);
        }
    }

    pub(crate) fn end_cues(&mut self, stack: CueStackId, fade_out_ms: u32) {
        for owner in self.cues_of(stack) {
            self.stop_fader(owner, fade_out_ms);
        }
    }

    fn cues_of(&self, stack: CueStackId) -> Vec<Owner> {
        let owners = self.faders.iter().filter(|fader| !fader.stopping).map(|fader| fader.owner);
        owners.filter(|owner| matches!(owner, Owner::Cues(id, _) if *id == stack)).collect()
    }

    pub(crate) fn end_cue_flash(&mut self, stack: CueStackId, fade_out_ms: u32) {
        self.stop_fader(Owner::CueFlash(stack), fade_out_ms);
    }

    pub(crate) fn flash_cue(&mut self, stack: CueStackId, cue: &Cue) {
        let owner = Owner::CueFlash(stack);
        if self.faders.iter().any(|fader| fader.owner == owner && !fader.stopping) {
            return;
        }
        let plan = self.plan.clone();
        let fades =
            cue.values.iter().filter_map(|(&channel, &value)| plan.fixed_fade(channel, value));
        let at = self.fader(owner, Priority::Normal);
        self.faders[at].fades = fades.collect();
        self.use_channels(at);
    }

    fn use_channels(&mut self, fader: usize) {
        let channels = self.faders[fader].fades.iter().map(|fade| DmxChannel(fade.index as u32));
        for channel in channels.collect::<Vec<_>>() {
            self.use_channel(channel);
        }
    }

    fn use_channel(&mut self, channel: DmxChannel) {
        let used = self.used.entry(channel.universe() as usize).or_default();
        *used = (*used).max(channel.0 as usize % UNIVERSE_SIZE + 1);
    }

    pub fn desk(&self) -> &DeskState {
        self.desk.state()
    }

    /// The widgets that show something else than at the last call.
    pub fn take_desk_changes(&mut self) -> DeskState {
        self.desk.take_changes()
    }

    /// The lights of controllers that have changed since the last call.
    pub fn take_lights(&mut self) -> Vec<DeskLight> {
        self.desk.take_lights(&self.plan.layout, self.grand_master)
    }

    /// Where faders of controllers stand that were moved by hand since the last call. They do not
    /// have to be told, unless they forget it. Older than what [`Self::take_lights`] returns next.
    pub fn take_moved_faders(&mut self) -> Vec<DeskLight> {
        self.desk.take_moved()
    }

    /// Returns all lights of the universe again with the next [`Self::take_lights`].
    pub fn forget_lights(&mut self, universe: u16) {
        self.desk.forget_lights(universe);
    }

    pub(crate) fn active(&self) -> Vec<FunctionId> {
        self.runner.active()
    }

    pub(crate) fn grand_master(&self) -> u8 {
        self.grand_master
    }

    pub(crate) fn is_blackout(&self) -> bool {
        self.blackout
    }

    /// The programs that scripts have started since the last call. Whoever plays the show has to run
    /// them.
    pub fn take_programs(&mut self) -> Vec<(FunctionId, Program)> {
        self.runner.take_programs()
    }

    /// Why scripts ended early, until they start again.
    pub fn script_mistakes(&self) -> &BTreeMap<FunctionId, String> {
        self.runner.script_mistakes()
    }

    pub(crate) fn take_run_events(&mut self) -> Vec<RunEvent> {
        self.runner.take_events()
    }

    /// A widget starts a function by itself, see [`Runner::start_for`].
    pub(crate) fn start_for(&mut self, widget: WidgetId, function: FunctionId) {
        if self.plan.functions.contains_key(&function) {
            self.runner.start_for(widget, function);
        }
    }

    pub(crate) fn stop_for(&mut self, widget: WidgetId, function: FunctionId) {
        self.runner.stop_for(widget, function);
    }

    pub(crate) fn startup(&self) -> Option<FunctionId> {
        self.plan.startup
    }

    pub(crate) fn is_running(&self, function: FunctionId) -> bool {
        self.runner.is_running(function)
    }

    /// How long functions take to go through everything once, as on a timeline. `None` as long as the
    /// pattern of a matrix is loading.
    pub fn lengths(&self, functions: &[FunctionId]) -> Vec<Option<u32>> {
        self.runner.lengths(&self.plan.functions, functions)
    }

    /// The number of steps of a chaser or sequence, and whether it goes backwards. `None` for other
    /// functions.
    pub(crate) fn steps(&self, function: FunctionId) -> Option<(usize, bool)> {
        self.plan.functions.get(&function)?.steps()
    }

    pub(crate) fn current_step(&self, function: FunctionId) -> Option<usize> {
        self.runner.current_step(function)
    }

    pub(crate) fn running_steps(&self, function: FunctionId) -> usize {
        self.runner.running_steps(function)
    }

    pub(crate) fn step_after(&self, function: FunctionId, index: usize) -> Option<usize> {
        self.runner.step_after(&self.plan.functions, function, index)
    }

    pub(crate) fn go_to_step(&mut self, function: FunctionId, request: StepRequest) {
        self.runner.go_to(function, request);
    }

    pub(crate) fn fade_step(
        &mut self,
        function: FunctionId,
        index: usize,
        level: f64,
        instant: bool,
    ) {
        self.runner.fade_step(&self.plan.functions, function, index, level, instant);
        self.apply_changes();
    }

    /// Returns the step that is left.
    pub(crate) fn stop_step(&mut self, function: FunctionId, index: usize) -> Option<usize> {
        self.runner.stop_step(&self.plan.functions, function, index)
    }

    /// How far a timeline has come.
    pub fn position_ms(&self, function: FunctionId) -> Option<u32> {
        self.runner.position_ms(function)
    }

    /// Where all timelines and sounds are that run.
    pub fn positions(&self) -> Vec<Position> {
        let position = |function| {
            let position_ms = self.runner.position_ms(function)?;
            Some(Position { function, position_ms, is_paused: self.runner.is_paused(function) })
        };
        self.runner.active().into_iter().filter_map(position).collect()
    }

    /// How far the cues of all cue lists are that run, by the function of the list.
    pub fn cues(&self) -> BTreeMap<FunctionId, CueProgress> {
        let progress =
            |function| Some((function, self.runner.step_progress(&self.plan.functions, function)?));
        self.plan.layout.cued_functions().filter_map(progress).collect()
    }

    /// What should be audible after the last tick.
    pub fn sounds(&self) -> Vec<Sound> {
        self.runner.sounds(&self.plan.functions)
    }

    /// Sounds that ended with the last tick, and how many milliseconds each takes to fade out. One
    /// that disappears without being here ends at once.
    pub fn ended_sounds(&self) -> &[(SoundId, u32)] {
        self.runner.ended_sounds()
    }

    /// Tells how much of a sound is heard by now. Timelines follow it.
    pub fn report_sound(&mut self, id: SoundId, position_ms: u32) {
        self.runner.report_sound(id, position_ms);
    }

    /// The end of the file.
    pub fn end_sound(&mut self, id: SoundId) {
        self.runner.end_sound(id);
    }

    pub(crate) fn is_paused(&self, function: FunctionId) -> bool {
        self.runner.is_paused(function)
    }

    pub(crate) fn pause(&mut self, function: FunctionId, on: bool) {
        self.runner.pause(&self.plan.functions, function, on);
        self.apply_changes();
    }

    fn apply_changes(&mut self) {
        for change in self.runner.take_changes() {
            self.change_fader(change);
        }
    }

    pub(crate) fn is_started_by_function(&self, function: FunctionId) -> bool {
        self.runner.is_started_by_function(function)
    }

    /// `None` if nobody has set the level since the function last ended.
    pub(crate) fn level(&self, function: FunctionId) -> Option<f64> {
        self.runner.own_level(function)
    }

    pub(crate) fn colour(&self, fixture: FixtureId, channel: u16) -> Option<Colour> {
        self.plan.channel(fixture, channel)?.1.colour
    }

    /// The value of a channel in the last tick, below everything with a higher priority.
    pub(crate) fn below(&self, fixture: FixtureId, channel: u16) -> Option<u8> {
        self.below.get(self.plan.channel(fixture, channel)?.0).copied()
    }

    /// Shows a scene until [`Self::end_flash`]. Does nothing for other functions, like QLC+.
    pub(crate) fn flash(&mut self, function: FunctionId, force: bool, on_top: bool) {
        if self.plan.functions.get(&function).and_then(Function::scene).is_none() {
            return;
        }
        let values = self.runner.scene_values(&self.plan.functions, function).clone();
        let values = self.plan.with_palettes(function, values);
        let channels = values.iter().flat_map(|(&id, values)| {
            values.iter().map(move |(&channel, &value)| (id, channel, value))
        });
        let fades = channels.filter_map(|(id, channel, value)| {
            let (index, planned) = self.plan.channel(id, channel)?;
            Some(Fade { force, ..planned.fade(index, 1, value.into()) })
        });
        let fades = fades.collect();
        let priority = if on_top { Priority::Flash } else { Priority::Normal };
        let index = self.fader(Owner::Flash(function), priority);
        self.faders[index].fades = fades;
    }

    pub(crate) fn dim_flash(&mut self, function: FunctionId, level: f64) {
        self.dim(Owner::Flash(function), level);
    }

    pub(crate) fn end_flash(&mut self, function: FunctionId) {
        if !self.plan.functions.contains_key(&function) {
            // It ended when the function was removed.
            return;
        }
        let fade_out_ms = self.runner.fade_out_ms(&self.plan.functions, function);
        self.stop_fader(Owner::Flash(function), fade_out_ms);
    }

    /// Brings channels to the values of a slider. With `force`, they stay there whatever else
    /// happens. Otherwise latest-value channels are free again at once.
    pub(crate) fn hold_slider(
        &mut self,
        slider: WidgetId,
        values: &[((FixtureId, u16), u8)],
        force: bool,
        level: f64,
    ) {
        let priority = if force { Priority::OnTop } else { Priority::Normal };
        let at = self.fader(Owner::Slider(slider), priority);
        self.faders[at].level = level;
        for &((fixture, channel), value) in values {
            let Some((index, planned)) = self.plan.channel(fixture, channel) else { continue };
            let end = if planned.intensity { FadeEnd::None } else { FadeEnd::Release };
            let fade = Fade { force, end, ..planned.fade(index, 1, value.into()) };
            let fades = &mut self.faders[at].fades;
            match fades.iter_mut().find(|fade| fade.index == index) {
                Some(old) => *old = fade,
                None => fades.push(fade),
            }
        }
    }

    pub(crate) fn dim_slider(&mut self, slider: WidgetId, level: f64) {
        self.dim(Owner::Slider(slider), level);
    }

    pub(crate) fn release_slider(&mut self, slider: WidgetId) {
        self.stop_fader(Owner::Slider(slider), 0);
    }

    /// Points heads somewhere, with 16-bit values for pan and tilt.
    pub(crate) fn hold_heads(&mut self, pad: WidgetId, heads: &[HeadPlace]) {
        let plan = self.plan.clone();
        let mut fades = Vec::new();
        for (place, (x, y)) in heads {
            let Some(movers) = plan.pads.heads.get(place) else { continue };
            for mover in movers {
                let [coarse, fine] = if mover.tilt { y } else { x }.to_be_bytes();
                fades.push((mover.index, if mover.fine { fine } else { coarse }, false));
            }
        }
        self.hold_pad(Owner::Pad(pad), &fades);
    }

    /// Moves the heads of a scene away from where it puts them, by a coarse and a fine value for
    /// pan and for tilt. The middle is 127. Like in QLC+, functions that start later are not moved.
    pub(crate) fn shift_scene(&mut self, pad: WidgetId, scene: FunctionId, x: [u8; 2], y: [u8; 2]) {
        let plan = self.plan.clone();
        let movers = plan.pads.scenes.get(&scene).into_iter().flatten();
        let fades = movers.map(|mover| {
            let parts = if mover.tilt { y } else { x };
            (mover.index, parts[usize::from(mover.fine)], true)
        });
        self.hold_pad(Owner::Shift(pad), &fades.collect::<Vec<_>>());
    }

    fn hold_pad(&mut self, owner: Owner, values: &[(usize, u8, bool)]) {
        let at = self.fader(owner, Priority::Normal);
        // Whatever these channels are, a pad moves them at once and lets go of them in the end.
        let moved = PlannedChannel { fine: false, can_fade: false, intensity: false, colour: None };
        let fades = values.iter().map(|&(index, value, relative)| Fade {
            relative,
            ..moved.fade(index, 1, value.into())
        });
        self.faders[at].fades = fades.collect();
    }

    /// Lets go of the channels that a scene has, so that the pad can shift them.
    pub(crate) fn leave_to_scene(&mut self, pad: WidgetId, scene: FunctionId) {
        let plan = self.plan.clone();
        let Some(movers) = plan.pads.scenes.get(&scene) else { return };
        for fader in self.faders.iter_mut().filter(|fader| fader.owner == Owner::Pad(pad)) {
            fader.fades.retain(|fade| movers.iter().all(|mover| mover.index != fade.index));
        }
    }

    pub(crate) fn release_pad(&mut self, pad: WidgetId) {
        self.stop_fader(Owner::Pad(pad), 0);
        self.release_shift(pad);
    }

    pub(crate) fn release_shift(&mut self, pad: WidgetId) {
        self.stop_fader(Owner::Shift(pad), 0);
    }

    /// Lets an effect move inside this area until it ends, instead of its own. Like in QLC+, an
    /// empty area leaves it alone.
    pub(crate) fn set_window(&mut self, effect: FunctionId, area: PadRange) {
        self.runner.set_window(effect, Some(area).filter(|area| !area.is_empty()));
    }

    /// Changes the area of an effect that has one, also to a line or a point.
    pub(crate) fn change_window(&mut self, effect: FunctionId, area: PadRange) {
        if self.runner.has_window(effect) {
            self.runner.set_window(effect, Some(area));
        }
    }

    /// Shows values on stage while somebody edits them, without a fade. They replace what the same
    /// `editor` showed before. `None` ends it.
    pub fn preview(&mut self, editor: u64, staged: Option<Staged>) {
        let owner = Owner::Preview(editor);
        let mut fades = BTreeMap::new();
        // The light comes first, so that what is edited wins.
        for values in staged.iter().flat_map(|staged| [&staged.light, &staged.values]) {
            for (&fixture, channels) in values {
                for (&channel, &value) in channels {
                    let planned = self.plan.channel(fixture, channel);
                    let Some((index, planned)) = planned else { continue };
                    fades.insert(index, planned.fade(index, 1, value.into()));
                }
            }
        }
        let before = match &staged {
            Some(staged) => self.previews.insert(editor, staged.clone()),
            None => self.previews.remove(&editor),
        };
        for (fixture, channels) in before.unwrap_or_default().light {
            for channel in channels.into_keys() {
                if let Some((index, _)) = self.plan.channel(fixture, channel)
                    && !fades.contains_key(&index)
                {
                    self.reset_channel(DmxChannel(index as u32));
                }
            }
        }
        if staged.is_none() {
            return self.stop_fader(owner, 0);
        }
        let at = self.fader(owner, Priority::Normal);
        self.faders[at].fades = fades.into_values().collect();
    }

    fn dim(&mut self, owner: Owner, level: f64) {
        let holds = |fader: &&mut Fader| fader.owner == owner && !fader.stopping;
        if let Some(fader) = self.faders.iter_mut().find(holds) {
            fader.level = level;
        }
    }

    fn move_to(&mut self, id: FunctionId, to: StepTarget) {
        self.go_to_step(id, StepRequest { to, level: 1.0, instant: false, begun_ms: None });
    }

    fn move_running(&mut self, id: FunctionId, to: StepTarget) {
        if self.runner.is_running(id) && self.steps(id).is_some() {
            self.move_to(id, to);
        }
    }

    pub fn act(&mut self, action: LiveAction) {
        match action {
            LiveAction::Start(id) => {
                if self.plan.functions.contains_key(&id) {
                    self.runner.start(id);
                }
            }
            LiveAction::StartFrom(id, start_ms) => {
                if self.plan.functions.contains_key(&id) {
                    let level = self.runner.own_level(id).filter(|_| self.runner.is_running(id));
                    self.runner.stop(id);
                    if let Some(level) = level {
                        self.runner.set_level(&self.plan.functions, id, level);
                    }
                    self.runner.start_at(id, start_ms);
                }
            }
            LiveAction::StartAt(id, step) => {
                if self.steps(id).is_some_and(|(count, _)| (step as usize) < count) {
                    self.move_to(id, StepTarget::Exactly(step as usize));
                    self.runner.start(id);
                }
            }
            LiveAction::NextStep(id) => self.move_running(id, StepTarget::Next),
            LiveAction::PreviousStep(id) => self.move_running(id, StepTarget::Previous),
            LiveAction::Stop(id) => self.runner.stop(id),
            LiveAction::Pause(id, on) => self.pause(id, on),
            LiveAction::Level(id, level) => {
                if self.plan.functions.contains_key(&id) {
                    self.runner.set_level(&self.plan.functions, id, level.clamp(0.0, 1.0));
                    self.apply_changes();
                }
            }
            LiveAction::StopAll { fade_out } => self.runner.stop_all(fade_out),
            LiveAction::GrandMaster(value) => self.grand_master = value,
            LiveAction::Blackout(on) => self.blackout = on,
            LiveAction::Operate(on) => {
                if self.operating == on {
                    return;
                }
                self.operating = on;
                self.desk.deselect_cues();
                if !on {
                    let layout = self.plan.layout.clone();
                    self.with_desk(|desk, playback| desk.stop_listening(&layout, playback));
                }
                match self.plan.startup.filter(|_| on) {
                    Some(id) => self.runner.start(id),
                    None if on => {}
                    None => self.runner.stop_all(0),
                }
            }
        }
    }

    /// Gives everything that runs the central colours that the running scenes want. It fades as the scene does that
    /// has just started or ended.
    fn set_colours(&mut self, changes: &mut [FaderChange]) {
        let asked_for = self.runner.take_asked_for();
        if self.plan.colours.setters.is_empty() && self.live_colours.is_empty() {
            return;
        }
        let flashed = self.faders.iter().filter(|fader| !fader.stopping);
        let flashed = flashed.filter_map(|fader| match fader.owner {
            Owner::Flash(id) => Some(id),
            _ => None,
        });
        let setters = &self.plan.colours.setters;
        let active = self.runner.running().iter().copied().chain(flashed);
        let active: Vec<_> = active.filter(|id| setters.contains(id)).collect();
        self.colour_setters.retain(|id| active.contains(id));
        for &id in &active {
            if !self.colour_setters.contains(&id) {
                self.colour_setters.push(id);
            }
        }
        for id in asked_for.into_iter().filter(|id| active.contains(id)) {
            self.colour_setters.retain(|other| *other != id);
            self.colour_setters.push(id);
        }
        let mut live = LiveColours::new();
        for &id in &self.colour_setters {
            if let Some(scene) = self.plan.functions[&id].scene() {
                live.extend(scene.sets_colours.iter().map(|(colour, rgb)| (*colour, (*rgb, id))));
            }
        }
        if live == self.live_colours {
            return;
        }
        let before = std::mem::replace(&mut self.live_colours, live);
        let changed = Arc::make_mut(&mut self.plan).recolour(&self.live_colours);
        if changed.is_empty() {
            return;
        }
        let setter = |live: &LiveColours, id| live.get(&id).map(|(_, setter)| *setter);
        let fade_ms = |colour: CentralColourId| {
            let (new, old) = (setter(&self.live_colours, colour), setter(&before, colour));
            let begins = changes.iter().find_map(|change| match change {
                FaderChange::Start { function, fade_in_ms, .. } if Some(*function) == new => {
                    Some(*fade_in_ms)
                }
                _ => None,
            });
            let ends = || {
                changes.iter().find_map(|change| match change {
                    FaderChange::Stop { function, fade_out_ms } if Some(*function) == old => {
                        Some(*fade_out_ms)
                    }
                    _ => None,
                })
            };
            let own = || Some(self.runner.fade_in_ms(self.plan.functions.get(&new?)?));
            (colour, begins.or_else(ends).or_else(own).unwrap_or(0))
        };
        let fades: BTreeMap<_, _> = changed.into_iter().map(fade_ms).collect();
        self.runner.paint(&self.plan.colours, &fades.keys().copied().collect());
        let mut repainted = BTreeSet::new();
        for (&id, function) in &self.plan.functions {
            let Some(matrix) = function.matrix() else { continue };
            if matrix.followed.values().any(|id| fades.contains_key(id)) {
                self.runner.repaint(id, matrix);
                repainted.insert(id);
                if let Some(kept) = self.live_matrices.get_mut(&id) {
                    kept.live.clone_from(matrix);
                }
            }
        }
        if !repainted.is_empty() {
            let layout = self.plan.layout.clone();
            self.with_desk(|desk, playback| {
                let is_it =
                    |it: &MatrixWidget| it.function.is_some_and(|id| repainted.contains(&id));
                desk.look_at_matrices(&layout.console, playback, is_it);
            });
        }
        for change in changes {
            if let FaderChange::Start { function, values, .. } = change {
                values.clone_from(self.runner.scene_values(&self.plan.functions, *function));
            }
        }
        for fader in self.faders.iter_mut().filter(|fader| !fader.stopping) {
            let (Owner::Function(id) | Owner::Flash(id)) = fader.owner else { continue };
            let scene = self.plan.functions.get(&id).and_then(Function::scene);
            let Some(scene) = scene else { continue };
            let followers = self.runner.followers(id).unwrap_or(&scene.followers);
            if followers.is_empty() {
                continue;
            }
            // A lamp that is still coming in does not jump to full.
            let least = fader.fade_in_left_ms;
            let places = self.plan.colours.channels(followers).filter_map(|(id, colour, at, _)| {
                let fade_ms = (*fades.get(&colour)?).max(least);
                let fade_ms = if self.plan.colours.snaps(id) { 0 } else { fade_ms };
                Some((self.plan.channel(id, at)?.0, fade_ms))
            });
            let places: BTreeMap<_, _> = places.collect();
            let values = self.runner.scene_values(&self.plan.functions, id);
            let force = fader.fades.iter().any(|fade| fade.force);
            for planned in self.plan.fades(values, None) {
                let Some(&fade_ms) = places.get(&planned.index) else { continue };
                let target = planned.target();
                let is_it = |fade: &&mut Fade| fade.index == planned.index;
                match fader.fades.iter_mut().find(is_it) {
                    Some(fade) if fade.target != target => fade.retarget(target, fade_ms),
                    Some(_) => {}
                    // Channels at 0 are left out as soon as they are there.
                    None if target == 0 => {}
                    None => {
                        let fade = Fade::new(&planned, fade_ms, &self.values);
                        fader.fades.push(Fade { force, ..fade });
                    }
                }
            }
        }
    }

    fn change_fader(&mut self, change: FaderChange) {
        match change {
            FaderChange::Start { function, fade_in_ms, blend_from, values } => {
                let values = self.plan.with_palettes(function, values);
                let fades = self.plan.fades(&values, blend_from.as_ref());
                let fades =
                    fades.iter().map(|fade| Fade::new(fade, fade_in_ms, &self.values)).collect();
                let index = self.fader(Owner::Function(function), Priority::Normal);
                self.faders[index].fades = fades;
                self.faders[index].fade_in_left_ms = fade_in_ms;
            }
            FaderChange::Move { efx, moves } => {
                let plan = self.plan.clone();
                let planned = &plan.efx[&efx];
                let priority = if planned.relative { Priority::OnTop } else { Priority::Normal };
                let index = self.fader(Owner::Function(efx), priority);
                let fades = &mut self.faders[index].fades;
                for new in moves.into_iter().flat_map(|at| planned.fades(at)) {
                    match fades.iter_mut().find(|fade| fade.index == new.index) {
                        Some(fade) => *fade = new,
                        None => fades.push(new),
                    }
                }
            }
            FaderChange::Paint { matrix, pixels, fade_in_ms, fade_out_ms } => {
                let index = self.fader(Owner::Function(matrix), Priority::Normal);
                let fades = &mut self.faders[index].fades;
                let mut known: BTreeMap<usize, usize> =
                    fades.iter().enumerate().map(|(at, fade)| (fade.index, at)).collect();
                for pixel in &self.plan.matrices[&matrix] {
                    let colour = pixels.get(pixel.y).and_then(|row| row.get(pixel.x));
                    let Some(&colour) = colour else { continue };
                    for channel in &pixel.channels {
                        let at = *known.entry(channel.index).or_insert_with(|| {
                            let current = self.values[channel.index].into();
                            let fade = channel.planned.fade(channel.index, 1, current);
                            fades.push(Fade { target: 0, ..fade });
                            fades.len() - 1
                        });
                        let value = u32::from(channel.part.of(colour));
                        // A fade that is on its way there already just goes on.
                        if fades[at].target != value {
                            fades[at].retarget(value, 0);
                            fades[at].fade_ms = if value == 0 { fade_out_ms } else { fade_in_ms };
                        }
                    }
                }
            }
            FaderChange::Level { function, level, parent_level } => {
                let owner = Owner::Function(function);
                let holds = |fader: &&mut Fader| fader.owner == owner && !fader.stopping;
                if let Some(fader) = self.faders.iter_mut().find(holds) {
                    (fader.level, fader.parent_level) = (level, parent_level);
                }
            }
            FaderChange::Pause { function, on } => {
                for fader in &mut self.faders {
                    if fader.owner == Owner::Function(function) {
                        fader.paused = on;
                    }
                }
            }
            FaderChange::PauseEnd { function, on } => {
                let owner = Owner::Function(function);
                let ends = |fader: &&mut Fader| fader.owner == owner && fader.stopping;
                self.faders.iter_mut().filter(ends).for_each(|fader| fader.paused = on);
            }
            FaderChange::Set { script, fixture, channel, value, fade_ms, level } => {
                let channel = u16::try_from(channel).ok();
                let planned = channel.and_then(|channel| self.plan.channel(fixture, channel));
                let Some((index, planned)) = planned else { return };
                let owner = Owner::Script(script, index / UNIVERSE_SIZE);
                let is_new = !self.faders.iter().any(|fader| fader.owner == owner);
                let at = self.fader(owner, Priority::Normal);
                let fader = &mut self.faders[at];
                if is_new {
                    fader.level = level;
                }
                let fade = match fader.fades.iter().position(|fade| fade.index == index) {
                    Some(at) => &mut fader.fades[at],
                    None => {
                        let current = self.values[index].into();
                        fader.fades.push(planned.fade(index, 1, current));
                        fader.fades.last_mut().expect("just added")
                    }
                };
                fade.retarget(value.into(), fade_ms);
            }
            FaderChange::LetGo { script } => {
                let holds =
                    |fader: &Fader| matches!(fader.owner, Owner::Script(id, _) if id == script);
                self.faders.retain(|fader| !holds(fader));
            }
            FaderChange::Blackout(on) => self.blackout = on,
            FaderChange::Unblend(function) => {
                let owner = Owner::Function(function);
                let holds = |fader: &&mut Fader| fader.owner == owner && !fader.stopping;
                for fader in self.faders.iter_mut().filter(holds) {
                    fader.fades.iter_mut().for_each(|fade| fade.crossfade = false);
                }
            }
            FaderChange::Stop { function, fade_out_ms } => {
                self.stop_fader(Owner::Function(function), fade_out_ms);
            }
        }
    }

    fn stop_fader(&mut self, owner: Owner, fade_out_ms: u32) {
        let holds = |fader: &Fader| fader.owner == owner && !fader.stopping;
        if fade_out_ms == 0 {
            self.faders.retain(|fader| !holds(fader));
        }
        for fader in self.faders.iter_mut().filter(|fader| holds(fader)) {
            fader.stopping = true;
            for fade in &mut fader.fades {
                fade.retarget(0, fade_out_ms);
                fade.force = false;
                // After a flash, QLC+ lets every channel go down to 0.
                if !fade.intensity && !matches!(owner, Owner::Flash(_) | Owner::CueFlash(_)) {
                    fade.end = FadeEnd::FindTarget;
                }
            }
        }
    }

    /// The place of the fader, which is added if there is none yet.
    fn fader(&mut self, owner: Owner, priority: Priority) -> usize {
        let holds = |fader: &Fader| fader.owner == owner && !fader.stopping;
        if let Some(index) = self.faders.iter().position(holds) {
            return index;
        }
        let index = self.faders.iter().position(|fader| fader.priority > priority);
        let index = index.unwrap_or(self.faders.len());
        let blend = match owner {
            Owner::Function(id) | Owner::Flash(id) | Owner::Script(id, _) => {
                self.plan.functions[&id].blend
            }
            _ => Blend::Normal,
        };
        self.faders.insert(
            index,
            Fader {
                owner,
                priority,
                blend,
                fades: Vec::new(),
                level: 1.0,
                parent_level: 1.0,
                stopping: false,
                paused: false,
                fade_in_left_ms: 0,
            },
        );
        index
    }

    /// Advances all fades by `elapsed` and returns one frame per universe.
    pub fn tick(&mut self, elapsed: Duration) -> &[[u8; UNIVERSE_SIZE]] {
        let elapsed_ms = u32::try_from(elapsed.as_millis()).unwrap_or(u32::MAX);
        self.now_ms += i64::from(elapsed_ms);
        let layout = self.plan.layout.clone();
        self.with_desk(|desk, playback| desk.before_tick(&layout, playback, elapsed_ms));
        // A tap may have begun a round, whose first step is drawn now.
        self.change_waiting_matrices();
        self.patterns.begin_tick();
        let stage = Stage { plan: &self.plan, values: &self.values, sources: &mut *self.patterns };
        let mut changes = self.runner.tick(stage, elapsed_ms);
        self.set_colours(&mut changes);
        for change in changes {
            self.change_fader(change);
        }
        self.patterns.end_tick();
        self.change_waiting_matrices();
        self.with_desk(|desk, playback| desk.pads_follow(&layout, playback));
        let plan = self.plan.clone();
        let mut simple_desk = std::mem::take(&mut self.simple_desk);
        simple_desk.tick(&plan, self);
        self.simple_desk = simple_desk;

        let slots = &self.plan.slots;
        let values = &mut self.values;
        for (value, slot) in values.iter_mut().zip(slots) {
            if slot.is_some_and(|slot| slot.merge == Merge::Htp) {
                *value = 0;
            }
        }

        let first_on_top = self.faders.iter().position(|fader| fader.priority > Priority::Normal);
        for (index, fader) in self.faders.iter_mut().enumerate() {
            if first_on_top == Some(index) {
                self.below.clone_from(values);
            }
            let Fader { stopping, paused, blend, level, parent_level, .. } = *fader;
            if !paused {
                fader.fade_in_left_ms = fader.fade_in_left_ms.saturating_sub(elapsed_ms);
            }
            fader.fades.retain_mut(|fade| {
                let releasing = fade.end == FadeEnd::Release;
                if fade.end == FadeEnd::FindTarget {
                    fade.target = fade.read(values);
                    fade.end = FadeEnd::Release;
                }
                if !paused {
                    fade.advance(elapsed_ms);
                }
                fade.write(fade.at_level(level, parent_level), values, slots, blend);
                // Channels without a fixture keep the last value, but QLC+ still drops them at 0.
                let htp = slots[fade.index].is_none_or(|slot| slot.merge == Merge::Htp);
                if fade.force {
                    return true;
                }
                let no_effect = fade.intensity && htp && blend == Blend::Normal;
                let dark =
                    (stopping || no_effect) && fade.done() && fade.current == 0 && fade.target == 0;
                !(dark || releasing && fade.current == fade.target)
            });
        }
        if first_on_top.is_none() {
            self.below.clone_from(values);
        }
        self.faders.retain(|fader| !fader.stopping || !fader.fades.is_empty());

        let master = layout.grand_master;
        for (index, &value) in values.iter().enumerate() {
            let slot = slots.get(index).copied().flatten();
            self.output[index / UNIVERSE_SIZE][index % UNIVERSE_SIZE] = match slot {
                _ if !master.all_channels && !slot.is_some_and(|slot| slot.mastered) => value,
                _ if master.limits => value.min(self.grand_master),
                _ => {
                    let level = f64::from(self.grand_master) / 255.0;
                    (f64::from(value) * level + 0.5).floor() as u8
                }
            };
        }
        for (index, curve) in &self.plan.curves {
            let value = &mut self.output[index / UNIVERSE_SIZE][index % UNIVERSE_SIZE];
            *value = curve[*value as usize];
        }
        for (&universe, &mode) in &self.plan.passthrough {
            let shown = &self.values[universe * UNIVERSE_SIZE..][..UNIVERSE_SIZE];
            let received = self.received.entry(universe).or_insert_with(|| Received::new(shown));
            received.follow(shown);
            let used = self.used.entry(universe).or_default();
            *used = (*used).max(received.used);
            // In a blackout, nothing of the input goes out.
            if !self.blackout {
                for (channel, value) in self.output[universe].iter_mut().enumerate() {
                    *value = received.merged(mode, channel, *value);
                }
            }
        }
        if self.blackout {
            // Dark is 0, whatever the curve of the channel says.
            for (index, slot) in slots.iter().enumerate() {
                if slot.is_some_and(|slot| slot.merge == Merge::Htp) {
                    self.output[index / UNIVERSE_SIZE][index % UNIVERSE_SIZE] = 0;
                }
            }
        }
        self.with_desk(|desk, playback| desk.after_tick(&layout, playback));
        &self.output
    }
}
