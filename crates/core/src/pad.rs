use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::playback::Playback;
use crate::{
    FixtureId, FunctionId, LiveAction, PadPoint, PadPreset, PadRange, PresetAction, Trigger,
    WidgetId, XyPad,
};

/// The ways to use an XY pad.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PadAction {
    Move(PadPoint),
    /// The area for controllers and effects.
    Narrow(PadRange),
    /// By its position in the list. Effects, scenes and heads are turned off by a second press.
    Preset(u16),
}

/// What an XY pad shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PadState {
    pub position: PadPoint,
    pub range: PadRange,
    /// The preset with the position, effect or scene in use.
    pub active: Option<u16>,
    /// The preset with the heads that move. `None` moves all.
    pub heads: Option<u16>,
    /// It has moved its heads, and it holds them there.
    pub moved: bool,
}

/// The furthest position, one fine step before the end.
const LAST: f64 = 256.0 - 1.0 / 256.0;

/// An XY pad in use.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct Pad {
    pub position: PadPoint,
    pub range: PadRange,
    pub active: Option<u16>,
    pub heads: Option<u16>,
    /// Where the faders of a controller are, first for pan and then for tilt.
    coarse: [u8; 2],
    fine: [u8; 2],
    /// Where each head of a fixture was sent last.
    held: BTreeMap<FixtureId, BTreeMap<u16, PadPoint>>,
    /// It moved while it shifted a scene, and no tick has shown that yet.
    waits: bool,
    /// Faders cover the whole pad while it shifts a scene, until somebody sets the area.
    #[serde(default)]
    is_whole: bool,
}

impl Pad {
    pub fn new(pad: &XyPad) -> Self {
        Self { position: pad.position, range: pad.range, ..Self::default() }
    }

    pub fn state(&self) -> PadState {
        PadState {
            position: self.position,
            range: self.range,
            active: self.active,
            heads: self.heads,
            moved: !self.held.is_empty(),
        }
    }

    fn preset<'a>(&self, pad: &'a XyPad) -> Option<&'a PresetAction> {
        Some(&pad.presets.get(usize::from(self.active?))?.action)
    }

    fn effect(&self, pad: &XyPad) -> Option<FunctionId> {
        match self.preset(pad)? {
            PresetAction::Effect(function) => *function,
            _ => None,
        }
    }

    fn scene(&self, pad: &XyPad) -> Option<FunctionId> {
        match self.preset(pad)? {
            PresetAction::Scene(function) => *function,
            _ => None,
        }
    }

    pub fn act(&mut self, id: WidgetId, pad: &XyPad, playback: &mut Playback, action: PadAction) {
        match action {
            PadAction::Move(point) => self.go_to(id, pad, playback, point),
            PadAction::Narrow(range) => {
                self.range = range.ordered();
                self.is_whole = false;
                if let Some(effect) = self.effect(pad) {
                    playback.change_window(effect, self.range);
                }
            }
            PadAction::Preset(number) => {
                if let Some(preset) = pad.presets.get(usize::from(number)) {
                    self.press(id, pad, playback, number, &preset.action);
                }
            }
        }
    }

    fn go_to(&mut self, id: WidgetId, pad: &XyPad, playback: &mut Playback, point: PadPoint) {
        let point = PadPoint { x: point.x.clamp(0.0, LAST), y: point.y.clamp(0.0, LAST) };
        // Like in QLC+, a pad that stays where it is leaves its heads alone.
        if point == self.position {
            return;
        }
        self.position = point;
        if self.scene(pad).is_some() {
            // The next tick shifts it.
            self.waits = true;
            return;
        }
        self.send(id, pad, playback);
    }

    /// Sends the heads that are in use to the position.
    fn send(&mut self, id: WidgetId, pad: &XyPad, playback: &mut Playback) {
        self.waits = false;
        let chosen = self.heads.and_then(|number| pad.presets.get(usize::from(number)));
        for head in &pad.heads {
            let place = (head.fixture, head.head);
            let is_used = match chosen {
                Some(PadPreset { action: PresetAction::Heads(heads), .. }) => {
                    heads.contains(&place)
                }
                _ => true,
            };
            if is_used {
                self.held.entry(head.fixture).or_default().insert(head.head, self.position);
            }
        }
        self.write(id, pad, playback);
    }

    /// Writes what the pad holds, also after the show has changed.
    pub fn write(&self, id: WidgetId, pad: &XyPad, playback: &mut Playback) {
        if self.scene(pad).is_none() {
            playback.release_shift(id);
        }
        if self.held.is_empty() {
            return;
        }
        let heads = pad.heads.iter().filter_map(|head| {
            let at = self.held.get(&head.fixture)?.get(&head.head)?;
            let y = if pad.inverted { 256.0 - at.y } else { at.y };
            let at = (head.x.at(at.x / 256.0), head.y.at(y / 256.0));
            Some(((head.fixture, head.head), at))
        });
        playback.hold_heads(id, &heads.collect::<Vec<_>>());
        if let Some(scene) = self.scene(pad) {
            playback.leave_to_scene(id, scene);
        }
    }

    fn press(
        &mut self,
        id: WidgetId,
        pad: &XyPad,
        playback: &mut Playback,
        number: u16,
        action: &PresetAction,
    ) {
        let was_active = self.active == Some(number);
        let had_scene = self.scene(pad).is_some();
        // Like in QLC+, choosing heads ends an effect or a scene too.
        if let Some(function) = self.effect(pad).or(self.scene(pad)) {
            playback.act(LiveAction::Stop(function));
        }
        if had_scene {
            playback.release_pad(id);
            self.held.clear();
        }
        self.active = None;
        self.is_whole = false;
        match action {
            PresetAction::Heads(_) => {
                self.heads = (self.heads != Some(number)).then_some(number);
            }
            PresetAction::Position(point) => {
                self.active = Some(number);
                self.go_to(id, pad, playback, *point);
            }
            PresetAction::Effect(Some(effect)) if !was_active => {
                self.active = Some(number);
                playback.set_window(*effect, self.range);
                playback.act(LiveAction::Start(*effect));
            }
            PresetAction::Scene(Some(scene)) if !was_active => {
                playback.leave_to_scene(id, *scene);
                let middle = PadPoint { x: 128.0, y: 128.0 };
                self.waits |= self.position != middle;
                self.position = middle;
                self.is_whole = true;
                self.active = Some(number);
                playback.act(LiveAction::Start(*scene));
                return;
            }
            PresetAction::Effect(_) | PresetAction::Scene(_) => {}
        }
        if self.waits {
            self.send(id, pad, playback);
        }
    }

    /// Shifts the scene, and notices when the effect or scene of the active preset has ended for
    /// another reason. This comes before the faders of the tick, because the shift would come on
    /// top of what the scene leaves behind, and after the scene got its own fader, so it is below.
    pub fn follow_functions(&mut self, id: WidgetId, pad: &XyPad, playback: &mut Playback) {
        let scene = self.scene(pad);
        if let Some(scene) = scene {
            self.waits = false;
            if playback.is_running(scene) {
                let parts = |at: f64| [at as u8, (at.fract() * 256.0) as u8];
                let (x, y) = (parts(self.position.x), parts(self.position.y));
                playback.shift_scene(id, scene, x, y);
            }
        }
        if let Some(function) = scene.or(self.effect(pad))
            && !playback.is_running(function)
        {
            self.active = None;
            self.is_whole = false;
            if scene.is_some() {
                playback.release_pad(id);
                self.held.clear();
            }
        }
    }

    /// A fader of the controller was moved. Returns whether it was one of the pad.
    pub fn input(
        &mut self,
        id: WidgetId,
        pad: &XyPad,
        playback: &mut Playback,
        is_used: &dyn Fn(&Trigger) -> bool,
        value: u8,
    ) -> bool {
        let faders = [&pad.pan, &pad.pan_fine, &pad.tilt, &pad.tilt_fine, &pad.width, &pad.height];
        let Some(number) = faders.into_iter().position(is_used) else { return false };
        if self.effect(pad).is_some() {
            // Then they set the area that the effect moves in.
            let PadRange { mut x, mut y } = self.range;
            let value = u16::from(value);
            match number {
                0 => x = (value, x.1.max(value)),
                2 => y = (value, y.1.max(value)),
                4 => x = (x.0.min(value), value),
                5 => y = (y.0.min(value), value),
                _ => return true,
            }
            self.act(id, pad, playback, PadAction::Narrow(PadRange { x, y }));
            return true;
        }
        match number {
            0 | 2 => self.coarse[number / 2] = value,
            1 | 3 => self.fine[number / 2] = value,
            _ => return true,
        }
        let range = Some(self.range).filter(|range| !range.is_empty() && !self.is_whole);
        let PadRange { x, y } = range.unwrap_or_default();
        let place = |axis: usize, (from, to): (u16, u16), is_inverted: bool| {
            let part = f64::from(u16::from_be_bytes([self.coarse[axis], self.fine[axis]]));
            let part = if is_inverted { 65535.0 - part } else { part };
            f64::from(from) + part * f64::from(to - from) / 65535.0
        };
        // Only the axis of the fader, because the other one may have been moved with the mouse.
        let mut point = self.position;
        if number < 2 {
            point.x = place(0, x, false);
        } else {
            point.y = place(1, y, pad.inverted);
        }
        self.go_to(id, pad, playback, point);
        true
    }

    /// Adapts to an edit of the pad.
    pub fn change(&mut self, old: &XyPad, new: &XyPad) {
        let is_same = |number: &u16| {
            let number = usize::from(*number);
            old.presets.get(number).map(|preset| &preset.action)
                == new.presets.get(number).map(|preset| &preset.action)
        };
        self.active = self.active.filter(is_same);
        self.is_whole &= self.active.is_some();
        self.heads = self.heads.filter(is_same);
        if old.position != new.position {
            self.position = new.position;
        }
        if old.range != new.range {
            self.range = new.range;
        }
        self.held.retain(|fixture, held| {
            held.retain(|head, _| {
                new.heads.iter().any(|new| (new.fixture, new.head) == (*fixture, *head))
            });
            !held.is_empty()
        });
    }

    /// Goes where the pad was in another version of the show.
    pub fn take_over(
        &mut self,
        id: WidgetId,
        pad: &XyPad,
        playback: &mut Playback,
        saved: PadState,
    ) {
        let is_heads = |number: &u16| {
            let preset = pad.presets.get(usize::from(*number));
            preset.is_some_and(|preset| matches!(preset.action, PresetAction::Heads(_)))
        };
        self.heads = saved.heads.filter(is_heads);
        (self.position, self.range) = (saved.position, saved.range);
        if saved.moved {
            self.send(id, pad, playback);
        }
    }
}
