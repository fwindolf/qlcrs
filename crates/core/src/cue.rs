use serde::{Deserialize, Serialize};

use crate::playback::Playback;
use crate::runner::{StepRequest, StepTarget};
use crate::{CueList, FunctionId, LiveAction, PlayButtons, SideFader, SkipWhenStopped};

/// Uses a cue list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CueAction {
    /// The first of the two buttons. What it does while the list runs depends on [`PlayButtons`].
    Play,
    /// The second button.
    Stop,
    Next,
    Previous,
    /// Plays a cue.
    Cue(u32),
    /// Only marks a cue, which is then the one to start with.
    Select(u32),
    /// Moves the side fader, see [`SideFader::top`].
    Fade(u8),
}

/// What a cue list shows. Cues are numbered from 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CueState {
    pub playing: Playing,
    pub selected: Option<u32>,
    /// The cue that runs or ran last.
    pub current: u32,
    /// The cue that the side fader fades to.
    pub next: Option<u32>,
    /// The position of the side fader, up to [`SideFader::top`].
    pub fader: u8,
    /// The end of a crossfader that belongs to the current cue. After each crossfade, it is the
    /// other one.
    pub current_on_top: bool,
}

/// How far the cue of a running list has come. In milliseconds, or in thousandths of beats if the
/// function of the list counts them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CueProgress {
    /// In steps of [`Self::GRAIN`].
    pub elapsed: u32,
    /// `None` if the function of the cue decides.
    pub fade_in: Option<u32>,
    /// With the fade in. Can be [`FOREVER`](crate::FOREVER).
    pub duration: u32,
}

impl CueProgress {
    /// Finer steps would only make more messages.
    pub const GRAIN: u32 = 100;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Playing {
    #[default]
    Stopped,
    Running,
    Paused,
}

impl Playing {
    pub(crate) fn of(playback: &Playback, function: Option<FunctionId>) -> Self {
        match function.filter(|&function| playback.is_running(function)) {
            Some(function) if playback.is_paused(function) => Self::Paused,
            Some(_) => Self::Running,
            None => Self::Stopped,
        }
    }
}

impl SideFader {
    /// The highest position. The fader starts there.
    pub fn top(self) -> u8 {
        match self {
            Self::None | Self::Crossfade => 100,
            Self::Steps => 255,
        }
    }
}

impl CueState {
    pub(crate) fn new(list: &CueList) -> Self {
        Self {
            playing: Playing::Stopped,
            selected: None,
            current: 0,
            next: None,
            fader: list.side_fader.top(),
            current_on_top: true,
        }
    }

    /// Returns whether it started the function. `level` is what the submasters leave.
    pub(crate) fn act(
        &mut self,
        list: &CueList,
        playback: &mut Playback,
        level: f64,
        action: CueAction,
    ) -> bool {
        let Some(function) = list.function else { return false };
        let Some((count, backward)) = playback.steps(function).filter(|(count, _)| *count > 0)
        else {
            return false;
        };
        let count = count as u32;
        let playing = Playing::of(playback, Some(function));
        let selected = self.selected.unwrap_or(0).min(count - 1);
        let neighbour = |back: bool| match back != backward {
            true => selected.checked_sub(1).unwrap_or(count - 1),
            false => (selected + 1) % count,
        };
        let first = |back: bool| if back != backward { count - 1 } else { 0 };
        let start = match (action, playing) {
            (CueAction::Play, Playing::Stopped) => self.selected.map(|_| selected),
            (CueAction::Play, _) if list.buttons == PlayButtons::PlayStop => {
                playback.act(LiveAction::Stop(function));
                return false;
            }
            (CueAction::Stop, Playing::Running | Playing::Paused)
                if list.buttons == PlayButtons::PlayPause =>
            {
                playback.act(LiveAction::Stop(function));
                return false;
            }
            (CueAction::Stop, Playing::Stopped) => {
                self.current = 0;
                self.selected = Some(first(false));
                return false;
            }
            (CueAction::Play | CueAction::Stop, _) => {
                let was_paused = playing == Playing::Paused;
                // QLC+ means to go on with the cue that was selected during the pause, but loses it.
                if was_paused
                    && action == CueAction::Play
                    && self
                        .selected
                        .is_some_and(|_| playback.current_step(function) != Some(selected as usize))
                {
                    self.go(playback, list, function, StepTarget::Step(selected as usize));
                    self.current = selected;
                }
                playback.pause(function, !was_paused);
                return false;
            }
            (CueAction::Next | CueAction::Previous, playing) => {
                let back = action == CueAction::Previous;
                match (playing, list.skip) {
                    (Playing::Running, _) => {
                        let to = if back { StepTarget::Previous } else { StepTarget::Next };
                        self.go(playback, list, function, to);
                        return false;
                    }
                    (Playing::Paused, _) | (_, SkipWhenStopped::Select) => {
                        self.selected = Some(neighbour(back));
                        return false;
                    }
                    (_, SkipWhenStopped::PlayFirst) => Some(first(back)),
                    (_, SkipWhenStopped::PlayNext) => Some(neighbour(back)),
                    (_, SkipWhenStopped::Nothing) => return false,
                }
            }
            (CueAction::Select(cue), _) => {
                self.selected = Some(cue.min(count - 1));
                return false;
            }
            (CueAction::Cue(cue), _) if cue >= count => return false,
            (CueAction::Cue(cue), Playing::Stopped) => {
                self.current = cue;
                Some(cue)
            }
            (CueAction::Cue(cue), _) => {
                self.current = cue;
                self.next = playback.step_after(function, cue as usize).map(|next| next as u32);
                self.go(playback, list, function, StepTarget::Step(cue as usize));
                return false;
            }
            (CueAction::Fade(position), _) => {
                self.fade(list, playback, function, position, count);
                return false;
            }
        };
        playback.act(LiveAction::Level(function, level));
        let to = start.map_or(StepTarget::Next, |cue| StepTarget::Step(cue as usize));
        self.go(playback, list, function, to);
        playback.act(LiveAction::Start(function));
        true
    }

    /// Goes on with the cue that was there before a restart. The function is about to start.
    pub(crate) fn go_on(&self, list: &CueList, playback: &mut Playback) {
        if let Some(function) = list.function
            && playback.is_running(function)
        {
            self.go(playback, list, function, StepTarget::Exactly(self.current as usize));
        }
    }

    fn go(&self, playback: &mut Playback, list: &CueList, function: FunctionId, to: StepTarget) {
        let level = match list.side_fader {
            SideFader::Crossfade => self.crossfade().0,
            SideFader::None | SideFader::Steps => 1.0,
        };
        let instant = self.is_halfway(list);
        playback.go_to_step(function, StepRequest { to, level, instant, begun_ms: None });
    }

    /// The levels of the current and the next cue.
    fn crossfade(&self) -> (f64, f64) {
        let top = f64::from(self.fader) / 100.0;
        let bottom = f64::from(100 - self.fader.min(100)) / 100.0;
        if self.current_on_top { (top, bottom) } else { (bottom, top) }
    }

    /// Cues do not fade by themselves then, because the fader does it.
    fn is_halfway(&self, list: &CueList) -> bool {
        list.side_fader == SideFader::Crossfade && (1..100).contains(&self.fader)
    }

    fn fade(
        &mut self,
        list: &CueList,
        playback: &mut Playback,
        function: FunctionId,
        position: u8,
        count: u32,
    ) {
        let position = position.min(list.side_fader.top());
        if list.side_fader == SideFader::None
            || position == std::mem::replace(&mut self.fader, position)
            || !playback.is_running(function)
        {
            return;
        }
        match list.side_fader {
            SideFader::None => {}
            SideFader::Steps => {
                let cue = cue_at(255 - position, count);
                if playback.current_step(function) != Some(cue as usize) {
                    self.go(playback, list, function, StepTarget::Step(cue as usize));
                }
            }
            SideFader::Crossfade => {
                let (current, next) = self.crossfade();
                let instant = self.is_halfway(list);
                playback.fade_step(function, self.current as usize, current, instant);
                let Some(second) = self.next else { return };
                playback.fade_step(function, second as usize, next, instant);
                if playback.running_steps(function) != 2 {
                    return;
                }
                let done = if current == 0.0 {
                    self.current_on_top = !self.current_on_top;
                    self.current
                } else if next == 0.0 {
                    second
                } else {
                    return;
                };
                if let Some(left) = playback.stop_step(function, done as usize) {
                    self.step_changed(list, playback, left as u32);
                }
            }
        }
    }

    /// The function has got to this step, by itself or because of the cue list.
    pub(crate) fn step_changed(&mut self, list: &CueList, playback: &Playback, step: u32) {
        self.selected = Some(step);
        self.current = step;
        let Some(function) = list.function else { return };
        let next = playback.step_after(function, step as usize);
        self.next = next.map(|next| next as u32);
        if list.side_fader == SideFader::Steps {
            let count = playback.steps(function).map_or(1, |(count, _)| count as u32);
            let from = (f64::from(step) * width(count)).min(255.0);
            let top = 255 - from.ceil() as i32;
            let bottom = (256.0 - from - width(count)).floor() as i32;
            // Like in QLC+, a fader that somebody moves right now stays where it is.
            if !(bottom..top).contains(&i32::from(self.fader)) {
                self.fader = top as u8;
            }
        }
    }

    /// Adapts to an edited show.
    pub(crate) fn fit(&mut self, list: &CueList, playback: &Playback) {
        let count = list.function.and_then(|function| playback.steps(function));
        let count = count.map_or(0, |(count, _)| count as u32);
        self.selected = self.selected.filter(|&cue| cue < count);
        self.current = self.current.min(count.saturating_sub(1));
        self.next = match list.function {
            Some(function) if playback.running_steps(function) == 1 => {
                playback.step_after(function, self.current as usize).map(|next| next as u32)
            }
            _ => self.next.filter(|&cue| cue < count),
        };
        self.fader = self.fader.min(list.side_fader.top());
        self.playing = Playing::of(playback, list.function);
    }
}

/// The part of the side fader that belongs to each cue. Rounded like in QLC+.
fn width(count: u32) -> f64 {
    if count >= 256 {
        return 1.0;
    }
    let width = f64::from(256.0 / count.max(1) as f32);
    f64::from(((width * 100_000.0 + 0.5).floor() / 100_000.0) as f32)
}

fn cue_at(position: u8, count: u32) -> u32 {
    let position = f64::from(position);
    if count < 256 && position >= 256.0 - width(count) {
        return count - 1;
    }
    (position / width(count)) as u32
}
