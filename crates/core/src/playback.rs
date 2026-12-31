use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::efx::Move;
use crate::runner::Runner;
use crate::{
    ChannelGroup, Drives, Efx, FixtureId, Function, FunctionId, FunctionKind, Merge, Show,
    UNIVERSE_SIZE, Values, gradient,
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
    efx: BTreeMap<FunctionId, PlannedEfx>,
    /// DMX channels with a response curve.
    curves: Vec<(usize, [u8; 256])>,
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
    fine: Fine,
}

#[derive(Clone, Copy, Debug)]
enum Fine {
    None,
    /// The next channel, so both are one 16-bit value.
    Next,
    Elsewhere(usize),
}

impl PlannedEfx {
    fn new(show: &Show, fixtures: &BTreeMap<FixtureId, PlannedFixture>, efx: &Efx) -> Self {
        let driven = |entry: &crate::EfxFixture| {
            let fixture = show.fixtures.get(&entry.fixture)?;
            let head = show.definitions.get(&fixture.def)?.head(&fixture.mode, entry.head)?;
            if !head.can(entry.drives) {
                return None;
            }
            let first_slot = fixtures.get(&entry.fixture)?.first_slot;
            let driver = |coarse: Option<u16>, fine: Option<u16>| {
                let coarse = coarse?;
                let fine = match fine {
                    None => Fine::None,
                    Some(fine) if fine == coarse + 1 => Fine::Next,
                    Some(fine) => Fine::Elsewhere(first_slot + fine as usize),
                };
                Some(Driver { index: first_slot + coarse as usize, fine })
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

    fn fades(&self, at: Move) -> Vec<Fade> {
        let mut fades = Vec::new();
        let mut set = |driver: &Driver, value: f32, relative| {
            // Like QLC+, this wraps around when the shape is larger than the DMX range.
            let coarse = value as i64 as u32;
            let fine = ((value - value.floor()) * 255.0) as u32;
            fades.push(match driver.fine {
                Fine::Next => Fade::fixed(driver.index, 2, (coarse << 8).wrapping_add(fine)),
                _ => Fade::fixed(driver.index, 1, coarse),
            });
            fades.last_mut().expect("just added").relative = relative;
            if let Fine::Elsewhere(index) = driver.fine {
                fades.push(Fade::fixed(index, 1, fine));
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
        let universes =
            show.fixtures.values().map(|fixture| fixture.universe as usize + 1).max().unwrap_or(0);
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
            });
            fixtures.insert(id, PlannedFixture { first_slot, channels: planned.collect() });
        }
        let efx = show.functions.iter().filter_map(|(&id, function)| match &function.kind {
            FunctionKind::Efx(efx) => Some((id, PlannedEfx::new(show, &fixtures, efx))),
            _ => None,
        });
        let efx = efx.collect();
        Self { universes, slots, fixtures, functions: show.functions.clone(), efx, curves }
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LiveAction {
    Start(FunctionId),
    Stop(FunctionId),
    StopAll,
    GrandMaster(u8),
    Blackout(bool),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveState {
    /// Running functions, including the ones started by other functions. The latest is last.
    pub active: Vec<FunctionId>,
    pub grand_master: u8,
    pub blackout: bool,
}

impl Default for LiveState {
    fn default() -> Self {
        Self { active: Vec::new(), grand_master: 255, blackout: false }
    }
}

/// A channel on its way from one value to another.
///
/// The arithmetic copies QLC+, including that it cuts off fractions.
#[derive(Clone, Debug)]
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
    end: FadeEnd,
}

/// What a fade does once its scene has been stopped.
#[derive(Clone, Copy, Debug, PartialEq)]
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

    /// Goes to its value at once.
    fn fixed(index: usize, width: usize, value: u32) -> Self {
        Self {
            index,
            width,
            start: value,
            target: value,
            current: value,
            elapsed_ms: 0,
            fade_ms: 0,
            can_fade: false,
            intensity: false,
            relative: false,
            end: FadeEnd::None,
        }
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

    fn write(&self, values: &mut [u8], slots: &[Option<Slot>]) {
        let htp = slots[self.index].is_some_and(|slot| slot.merge == Merge::Htp);
        let mut new = self.current;
        if self.relative {
            let shift = 8 * (self.width - 1);
            let sum = (self.read(values) + self.current).saturating_sub(0x7f << shift);
            new = sum.min((0x100 << shift) - 1);
        } else if htp && self.current < self.read(values) {
            return;
        }
        for (offset, value) in values[self.index..self.index + self.width].iter_mut().enumerate() {
            *value = (new >> (8 * (self.width - 1 - offset))) as u8;
        }
    }
}

/// The channels that a scene or effect holds or is letting go of.
#[derive(Debug)]
struct Fader {
    function: FunctionId,
    /// Relative effects come after everything else, because they build on it.
    on_top: bool,
    fades: Vec<Fade>,
    stopping: bool,
}

/// Turns running functions into DMX, one tick at a time.
#[derive(Debug)]
pub struct Playback {
    plan: Arc<Plan>,
    runner: Runner,
    /// In the order they were started. Later ones win on latest-value channels.
    faders: Vec<Fader>,
    grand_master: u8,
    blackout: bool,
    /// Values before grand master and blackout. Latest-value channels keep theirs between ticks.
    values: Vec<u8>,
    output: Vec<[u8; UNIVERSE_SIZE]>,
}

/// What running functions ask for. See [`Runner::tick`].
#[derive(Debug)]
pub(crate) enum FaderChange {
    Start { function: FunctionId, fade_in_ms: u32, blend_from: Option<Values>, values: Values },
    Move { efx: FunctionId, moves: Vec<Move> },
    Stop { function: FunctionId, fade_out_ms: u32 },
}

impl Default for Playback {
    fn default() -> Self {
        Self {
            plan: Arc::default(),
            runner: Runner::default(),
            faders: Vec::new(),
            grand_master: 255,
            blackout: false,
            values: Vec::new(),
            output: Vec::new(),
        }
    }
}

impl Playback {
    /// `seed` decides the order of random chasers.
    pub fn with_seed(seed: u64) -> Self {
        Self { runner: Runner::new(seed), ..Self::default() }
    }

    pub fn state(&self) -> LiveState {
        LiveState {
            active: self.runner.active(),
            grand_master: self.grand_master,
            blackout: self.blackout,
        }
    }

    /// Switches to an edited show. Running functions go on with their new values.
    pub fn set_plan(&mut self, plan: Arc<Plan>) {
        // Never drop a universe, so that its fixtures go dark instead of keeping their last frame.
        let universes = plan.universes.max(self.output.len());
        self.values.resize(universes * UNIVERSE_SIZE, 0);
        self.output.resize(universes, [0; UNIVERSE_SIZE]);
        let slot = |plan: &Plan, index: usize| plan.slots.get(index).copied().flatten();
        for (index, value) in self.values.iter_mut().enumerate() {
            let new = slot(&plan, index);
            if new != slot(&self.plan, index) {
                *value = new.map_or(0, |slot| slot.default);
            }
        }

        self.runner.change_functions(&self.plan.functions, &plan.functions);
        self.faders.retain(|fader| match &plan.functions.get(&fader.function).map(|f| &f.kind) {
            Some(FunctionKind::Efx(efx)) => efx.relative == fader.on_top,
            other => other.is_some(),
        });
        for fader in &mut self.faders {
            if fader.stopping {
                fader.fades.retain(|fade| {
                    (fade.index..fade.index + fade.width)
                        .all(|index| slot(&plan, index) == slot(&self.plan, index))
                });
                continue;
            }
            let old = std::mem::take(&mut fader.fades);
            let values = self.runner.scene_values(&plan.functions, fader.function);
            fader.fades = plan
                .fades(values, None)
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
        self.plan = plan;
    }

    pub fn act(&mut self, action: LiveAction) {
        match action {
            LiveAction::Start(id) => {
                if self.plan.functions.contains_key(&id) {
                    self.runner.start(id);
                }
            }
            LiveAction::Stop(id) => self.runner.stop(id),
            LiveAction::StopAll => self.runner.stop_all(),
            LiveAction::GrandMaster(value) => self.grand_master = value,
            LiveAction::Blackout(on) => self.blackout = on,
        }
    }

    fn change_fader(&mut self, change: FaderChange) {
        match change {
            FaderChange::Start { function, fade_in_ms, blend_from, values } => {
                let fades = self.plan.fades(&values, blend_from.as_ref());
                let fades =
                    fades.iter().map(|fade| Fade::new(fade, fade_in_ms, &self.values)).collect();
                let end = self.first_on_top();
                let fader = Fader { function, on_top: false, fades, stopping: false };
                self.faders.insert(end, fader);
            }
            FaderChange::Move { efx, moves } => {
                let plan = self.plan.clone();
                let planned = &plan.efx[&efx];
                let found = self.faders.iter().position(|fader| fader.function == efx);
                let index = found.unwrap_or_else(|| {
                    let on_top = planned.relative;
                    let end = if on_top { self.faders.len() } else { self.first_on_top() };
                    let fader = Fader { function: efx, on_top, fades: vec![], stopping: false };
                    self.faders.insert(end, fader);
                    end
                });
                let fades = &mut self.faders[index].fades;
                for new in moves.into_iter().flat_map(|at| planned.fades(at)) {
                    match fades.iter_mut().find(|fade| fade.index == new.index) {
                        Some(fade) => *fade = new,
                        None => fades.push(new),
                    }
                }
            }
            FaderChange::Stop { function, fade_out_ms } => {
                let holds = |fader: &Fader| fader.function == function && !fader.stopping;
                if fade_out_ms == 0 {
                    self.faders.retain(|fader| !holds(fader));
                }
                for fader in self.faders.iter_mut().filter(|fader| holds(fader)) {
                    fader.stopping = true;
                    for fade in &mut fader.fades {
                        fade.retarget(0, fade_out_ms);
                        if !fade.intensity {
                            fade.end = FadeEnd::FindTarget;
                        }
                    }
                }
            }
        }
    }

    fn first_on_top(&self) -> usize {
        self.faders.iter().position(|fader| fader.on_top).unwrap_or(self.faders.len())
    }

    /// Advances all fades by `elapsed` and returns one frame per universe.
    pub fn tick(&mut self, elapsed: Duration) -> &[[u8; UNIVERSE_SIZE]] {
        let elapsed_ms = u32::try_from(elapsed.as_millis()).unwrap_or(u32::MAX);
        for change in self.runner.tick(&self.plan.functions, elapsed_ms) {
            self.change_fader(change);
        }

        let slots = &self.plan.slots;
        let values = &mut self.values;
        for (value, slot) in values.iter_mut().zip(slots) {
            if slot.is_some_and(|slot| slot.merge == Merge::Htp) {
                *value = 0;
            }
        }

        for fader in &mut self.faders {
            let stopping = fader.stopping;
            fader.fades.retain_mut(|fade| {
                let releasing = fade.end == FadeEnd::Release;
                if fade.end == FadeEnd::FindTarget {
                    fade.target = fade.read(values);
                    fade.end = FadeEnd::Release;
                }
                fade.advance(elapsed_ms);
                fade.write(values, slots);
                let dark = stopping && fade.done() && fade.current == 0 && fade.target == 0;
                !(dark || releasing && fade.current == fade.target)
            });
        }
        self.faders.retain(|fader| !fader.stopping || !fader.fades.is_empty());

        for (index, &value) in values.iter().enumerate() {
            let slot = slots.get(index).copied().flatten();
            self.output[index / UNIVERSE_SIZE][index % UNIVERSE_SIZE] = match slot {
                Some(slot) if slot.merge == Merge::Htp && self.blackout => 0,
                Some(slot) if slot.mastered => {
                    let level = f64::from(self.grand_master) / 255.0;
                    (f64::from(value) * level + 0.5).floor() as u8
                }
                _ => value,
            };
        }
        for (index, curve) in &self.plan.curves {
            let value = &mut self.output[index / UNIVERSE_SIZE][index % UNIVERSE_SIZE];
            *value = curve[*value as usize];
        }
        &self.output
    }
}
