//! What can be done with the steps of a chaser or sequence, as in QLC+.

use std::collections::BTreeSet;

use qlcrs_core::{
    ChaserStep, FixtureId, Followers, Function, FunctionId, FunctionKind, Sequence, SequenceStep,
    Speed, SpeedSource, Timing, Values,
};

#[derive(Clone, Debug, PartialEq)]
pub enum Plays {
    Function(FunctionId),
    /// With the fixtures in them that follow a central colour.
    Values(Values, Followers),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub plays: Plays,
    pub speed: Speed,
    pub note: String,
    /// See [`SequenceStep::colour`]. Steps of chasers have none.
    pub colour: Option<u32>,
}

/// A chaser or sequence, whichever it is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Steps {
    pub list: Vec<Step>,
    pub timing: Timing,
    /// What all steps share.
    pub common: Speed,
}

/// A time of a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    FadeIn,
    /// From the end of the fade in to the end of the step.
    Hold,
    FadeOut,
    /// The fade in and the hold.
    Duration,
}

impl Steps {
    pub fn of(function: &Function) -> Option<Self> {
        Self::read(function, true)
    }

    /// Without the values of sequences, for who only shows the list.
    pub fn outline(function: &Function) -> Option<Self> {
        Self::read(function, false)
    }

    fn read(function: &Function, with_values: bool) -> Option<Self> {
        let (list, timing) = match &function.kind {
            FunctionKind::Chaser(chaser) => {
                let step = |step: &ChaserStep| Step {
                    plays: Plays::Function(step.function),
                    speed: step.speed,
                    note: step.note.clone(),
                    colour: None,
                };
                (chaser.steps.iter().map(step).collect(), chaser.timing)
            }
            FunctionKind::Sequence(sequence) => {
                let step = |step: &SequenceStep| Step {
                    plays: match with_values {
                        true => Plays::Values(step.values.clone(), step.followers.clone()),
                        false => Plays::Values(Values::default(), Followers::default()),
                    },
                    speed: step.speed,
                    note: step.note.clone(),
                    colour: step.colour,
                };
                (sequence.steps.iter().map(step).collect(), sequence.timing)
            }
            _ => return None,
        };
        Some(Self { list, timing, common: function.speed })
    }

    /// Steps of the other kind are left out.
    pub fn put_into(self, function: &mut Function) {
        function.speed = self.common;
        match &mut function.kind {
            FunctionKind::Chaser(chaser) => {
                let step = |step: Step| match step.plays {
                    Plays::Function(function) => {
                        Some(ChaserStep { function, speed: step.speed, note: step.note })
                    }
                    Plays::Values(..) => None,
                };
                chaser.steps = self.list.into_iter().filter_map(step).collect();
                chaser.timing = self.timing;
            }
            FunctionKind::Sequence(sequence) => {
                let step = |step: Step| match step.plays {
                    Plays::Values(values, followers) => {
                        let (speed, note, colour) = (step.speed, step.note, step.colour);
                        Some(SequenceStep { values, followers, speed, note, colour })
                    }
                    Plays::Function(_) => None,
                };
                sequence.steps = self.list.into_iter().filter_map(step).collect();
                sequence.timing = self.timing;
            }
            _ => {}
        }
    }

    pub fn source(&self, part: Part) -> SpeedSource {
        match part {
            Part::FadeIn => self.timing.fade_in,
            Part::FadeOut => self.timing.fade_out,
            Part::Hold | Part::Duration => match self.timing.is_duration_shared() {
                true => SpeedSource::Common,
                false => SpeedSource::Step,
            },
        }
    }

    /// The speed of a step, with what it shares with the others. Without a step, what all share.
    fn speed(&self, step: Option<usize>) -> Speed {
        let Some(own) = step.and_then(|step| self.list.get(step)).map(|step| step.speed) else {
            return self.common;
        };
        let times = self.timing.times(self.common, own);
        Speed {
            fade_in: times.fade_in.unwrap_or(own.fade_in),
            fade_out: times.fade_out.unwrap_or(own.fade_out),
            duration: times.duration,
        }
    }

    /// `None` if the function of the step decides, or if every step has its own and none is given.
    pub fn time(&self, step: Option<usize>, part: Part) -> Option<u32> {
        let speed = self.speed(step);
        match self.source(part) {
            SpeedSource::Function => return None,
            SpeedSource::Step if step.is_none() => return None,
            _ => {}
        }
        Some(match part {
            Part::FadeIn => speed.fade_in,
            Part::Hold => speed.hold(),
            Part::FadeOut => speed.fade_out,
            Part::Duration => speed.duration,
        })
    }

    /// Changes a time of these steps, or of all if they share it. The hold stays when the fade in
    /// changes, unless only one of the two is shared.
    pub fn set_time(&mut self, steps: &BTreeSet<usize>, part: Part, time: u32) {
        let shares = match self.source(part) {
            SpeedSource::Function => return,
            SpeedSource::Common => true,
            SpeedSource::Step => false,
        };
        let first = steps.first().copied();
        let targets: Vec<_> = match shares {
            true => vec![first],
            false => steps.iter().copied().map(Some).collect(),
        };
        let is_together = self.source(Part::FadeIn) == self.source(Part::Duration);
        for step in targets {
            let speed = self.speed(step);
            let target = match step.filter(|_| !shares) {
                Some(step) => match self.list.get_mut(step) {
                    Some(step) => &mut step.speed,
                    None => continue,
                },
                None => &mut self.common,
            };
            match part {
                Part::FadeIn => {
                    target.fade_in = time;
                    if is_together {
                        target.duration = speed.with_fade_in(time).duration;
                    }
                }
                Part::Hold => target.duration = speed.with_hold(time).duration,
                Part::FadeOut => target.fade_out = time,
                Part::Duration => target.duration = time,
            }
        }
    }

    /// Makes all steps together last this long. Each keeps its share of the time, and so do its fades.
    /// A common duration is rounded down and its fades stay, as in QLC+.
    pub fn stretch(&mut self, total: u32) {
        let count = self.list.len() as u64;
        let is_common = self.source(Part::Duration) == SpeedSource::Common;
        let durations = self.list.iter().map(|step| u64::from(step.speed.duration));
        let before =
            if is_common { count * u64::from(self.common.duration) } else { durations.sum() };
        if before == 0 {
            return;
        }
        let scaled = |time: u64| {
            u32::try_from((time * u64::from(total) + before / 2) / before).unwrap_or(u32::MAX)
        };
        if is_common {
            self.common.duration = u32::try_from(u64::from(total) / count).unwrap_or(total).max(1);
            return;
        }
        // What is lost by rounding one step goes to the next, so that the end is right.
        let (mut passed, mut end) = (0, 0);
        for step in &mut self.list {
            passed += u64::from(step.speed.duration);
            let next = scaled(passed);
            step.speed.duration = next - end;
            end = next;
            step.speed.fade_in = scaled(step.speed.fade_in.into());
            step.speed.fade_out = scaled(step.speed.fade_out.into());
        }
    }

    /// A step that is new starts with what the others share.
    pub fn new_step(&self, plays: Plays) -> Step {
        let common = |part, time| if self.source(part) == SpeedSource::Common { time } else { 0 };
        let speed = Speed {
            fade_in: common(Part::FadeIn, self.common.fade_in),
            fade_out: common(Part::FadeOut, self.common.fade_out),
            duration: common(Part::Duration, self.common.duration),
        };
        Step { plays, speed, note: String::new(), colour: None }
    }
}

/// Mixes the marked entries, or all if none is marked. `random` gives a number below the one it
/// gets.
pub fn shuffle<T>(list: &mut [T], marked: &BTreeSet<usize>, random: impl Fn(usize) -> usize) {
    let places: Vec<_> = match marked.is_empty() {
        true => (0..list.len()).collect(),
        false => marked.iter().copied().filter(|&place| place < list.len()).collect(),
    };
    for last in (1..places.len()).rev() {
        list.swap(places[last], places[random(last + 1)]);
    }
}

/// Changes the values of a step, or those that new steps start with. All steps and the scene of a
/// sequence control the same channels, so a channel that is new is 0 in the other steps.
pub fn set_values(
    sequence: &mut Sequence,
    scene: &mut Values,
    step: Option<usize>,
    values: Values,
) {
    let channels = |values: &Values| -> BTreeSet<(FixtureId, u16)> {
        let each = values.iter();
        each.flat_map(|(&id, channels)| channels.keys().map(move |&channel| (id, channel)))
            .collect()
    };
    let before = step.and_then(|step| sequence.steps.get(step)).map(|step| &step.values);
    let (old, new) = (channels(before.unwrap_or(scene)), channels(&values));
    for (index, other) in sequence.steps.iter_mut().enumerate() {
        if Some(index) == step {
            other.values = values.clone();
        } else {
            for (id, channel) in new.difference(&old) {
                other.values.entry(*id).or_default().entry(*channel).or_insert(0);
            }
            for (id, channel) in old.difference(&new) {
                if let Some(channels) = other.values.get_mut(id) {
                    channels.remove(channel);
                }
            }
        }
        other.values.retain(|_, channels| !channels.is_empty());
    }
    // It also keeps the fixtures without channels.
    *scene = values;
}

/// Makes copied steps fit a sequence with these channels. `None` if they control others.
pub fn fit(steps: Vec<Step>, channels: &Values) -> Option<Vec<Step>> {
    let fit = |mut step: Step| {
        let Plays::Values(values, _) = &mut step.plays else { return None };
        for (id, own) in &*values {
            let known = channels.get(id)?;
            own.keys().all(|channel| known.contains_key(channel)).then_some(())?;
        }
        for (id, known) in channels.iter().filter(|(_, known)| !known.is_empty()) {
            let own = values.entry(*id).or_default();
            known.keys().for_each(|&channel| _ = own.entry(channel).or_insert(0));
        }
        Some(step)
    };
    steps.into_iter().map(fit).collect()
}

#[cfg(test)]
mod tests {
    use qlcrs_core::FOREVER;

    use super::*;

    const LAMP: FixtureId = FixtureId(1);
    const OTHER: FixtureId = FixtureId(2);

    fn steps(timing: Timing) -> Steps {
        let step = |fade_in, duration| Step {
            plays: Plays::Function(FunctionId(1)),
            speed: Speed { fade_in, fade_out: 0, duration },
            note: String::new(),
            colour: None,
        };
        let common = Speed { fade_in: 200, fade_out: 300, duration: 1000 };
        Steps { list: vec![step(10, 110), step(20, 220)], timing, common }
    }

    fn timing(fade_in: SpeedSource, duration: SpeedSource) -> Timing {
        Timing { fade_in, duration, ..Timing::default() }
    }

    fn marked(places: &[usize]) -> BTreeSet<usize> {
        places.iter().copied().collect()
    }

    fn values(all: &[(FixtureId, &[(u16, u8)])]) -> Values {
        all.iter().map(|(id, channels)| (*id, channels.iter().copied().collect())).collect()
    }

    #[test]
    fn times_come_from_the_step_or_from_what_all_share() {
        let own = steps(timing(SpeedSource::Step, SpeedSource::Step));
        assert_eq!(own.time(Some(1), Part::FadeIn), Some(20));
        assert_eq!(own.time(Some(1), Part::Hold), Some(200));
        assert_eq!(own.time(None, Part::Hold), None);
        assert_eq!(own.time(Some(1), Part::FadeOut), None, "the function decides");
        let shared = steps(timing(SpeedSource::Common, SpeedSource::Common));
        assert_eq!(shared.time(Some(1), Part::Hold), Some(800));
        assert_eq!(shared.time(None, Part::Duration), Some(1000));
        let mixed = steps(timing(SpeedSource::Step, SpeedSource::Common));
        assert_eq!(mixed.time(Some(1), Part::Hold), Some(980));
    }

    #[test]
    fn stretched_steps_keep_their_shares() {
        let mut own = steps(timing(SpeedSource::Step, SpeedSource::Step));
        own.stretch(1000);
        let times: Vec<_> =
            own.list.iter().map(|step| (step.speed.fade_in, step.speed.duration)).collect();
        assert_eq!(times, [(30, 333), (61, 667)]);
        let mut shared = steps(timing(SpeedSource::Common, SpeedSource::Common));
        let fade = shared.common.fade_in;
        shared.stretch(1001);
        assert_eq!((shared.common.fade_in, shared.common.duration), (fade, 500));
        shared.stretch(1);
        assert_eq!(shared.common.duration, 1);
        let mut none = Steps::default();
        none.stretch(1000);
        assert_eq!(none, Steps::default());
    }

    #[test]
    fn the_hold_stays_when_the_fade_in_changes() {
        let mut own = steps(timing(SpeedSource::Step, SpeedSource::Step));
        own.set_time(&marked(&[0, 1]), Part::FadeIn, 50);
        let durations: Vec<_> = own.list.iter().map(|step| step.speed.duration).collect();
        assert_eq!(durations, [150, 250]);
        assert_eq!(own.common.duration, 1000);

        let mut shared = steps(timing(SpeedSource::Common, SpeedSource::Common));
        shared.set_time(&marked(&[]), Part::FadeIn, 500);
        assert_eq!((shared.common.fade_in, shared.common.duration), (500, 1300));
        shared.set_time(&marked(&[1]), Part::Hold, FOREVER);
        assert_eq!(shared.common.duration, FOREVER);
        assert_eq!(shared.list[1].speed.duration, 220);

        let mut mixed = steps(timing(SpeedSource::Step, SpeedSource::Common));
        mixed.set_time(&marked(&[0]), Part::FadeIn, 50);
        assert_eq!((mixed.list[0].speed.fade_in, mixed.common.duration), (50, 1000));
        mixed.set_time(&marked(&[0]), Part::FadeOut, 50);
        assert_eq!(mixed.common.fade_out, 300, "the function decides");
    }

    #[test]
    fn only_marked_steps_are_shuffled() {
        let mut list = ['a', 'b', 'c', 'd'];
        shuffle(&mut list, &marked(&[0, 1, 3]), |_| 0);
        assert_eq!(list, ['b', 'd', 'c', 'a']);
        shuffle(&mut list, &marked(&[]), |_| 0);
        assert_eq!(list, ['d', 'c', 'a', 'b']);
    }

    #[test]
    fn all_steps_control_the_same_channels() {
        let step = |value| SequenceStep {
            values: values(&[(LAMP, &[(0, value), (1, value)])]),
            ..SequenceStep::default()
        };
        let mut sequence = Sequence {
            scene: FunctionId(1),
            steps: vec![step(1), step(2)],
            timing: Timing::default(),
        };
        let mut scene = values(&[(LAMP, &[(0, 0), (1, 0)])]);
        let new = values(&[(LAMP, &[(0, 9), (2, 7)]), (OTHER, &[])]);
        set_values(&mut sequence, &mut scene, Some(0), new.clone());
        assert_eq!(sequence.steps[0].values, values(&[(LAMP, &[(0, 9), (2, 7)])]));
        assert_eq!(sequence.steps[1].values, values(&[(LAMP, &[(0, 2), (2, 0)])]));
        assert_eq!(scene, new);
    }

    #[test]
    fn copied_steps_have_to_fit() {
        let sequence = steps(Timing::default());
        let step = |all: &[_]| sequence.new_step(Plays::Values(values(all), Followers::new()));
        let channels = values(&[(LAMP, &[(0, 5), (1, 5)]), (OTHER, &[])]);
        let fitting = fit(vec![step(&[(LAMP, &[(1, 8)])])], &channels);
        assert_eq!(fitting, Some(vec![step(&[(LAMP, &[(0, 0), (1, 8)])])]));
        assert_eq!(fit(vec![step(&[(LAMP, &[(3, 8)])])], &channels), None);
        assert_eq!(fit(vec![step(&[(OTHER, &[(0, 8)])])], &channels), None);
    }
}
