use qlcrs_core::{
    Chaser, ChaserStep, FixtureId, Followers, Part, RunOrder, Sequence, SequenceStep, Show, Speed,
    SpeedSource, Tempo, Timing,
};
use serde::{Deserialize, Serialize};

use super::scene::{
    FollowFields, ValueFields, change_followers, change_values, follow_fields, value_fields,
};
use super::{fixture_label, label};
use crate::draft::Draft;
use crate::values::{Rgb, Time, set};

/// Of a chaser, whose steps have a `function`, or of a sequence, whose steps have `values`.
#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StepsFields {
    /// Only of a sequence.
    pub scene: Option<String>,
    steps: Option<Vec<StepFields>>,
    order: Option<RunOrder>,
    backward: Option<bool>,
    fade_in_from: Option<SpeedSource>,
    fade_out_from: Option<SpeedSource>,
    duration_from: Option<SpeedSource>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StepFields {
    function: Option<String>,
    values: Option<ValueFields>,
    follows: Option<FollowFields>,
    fade_in: Option<Time>,
    fade_out: Option<Time>,
    /// With the fade in.
    duration: Option<Time>,
    note: Option<String>,
    /// On a timeline, and only of a sequence.
    colour: Option<Rgb>,
}

impl StepsFields {
    fn of(timing: &Timing, steps: Vec<StepFields>) -> Self {
        Self {
            scene: None,
            steps: Some(steps),
            order: Some(timing.order),
            backward: Some(timing.backward),
            fade_in_from: Some(timing.fade_in),
            fade_out_from: Some(timing.fade_out),
            duration_from: Some(timing.duration),
        }
    }

    pub fn of_chaser(show: &Show, tempo: Tempo, chaser: &Chaser) -> Self {
        let steps = chaser.steps.iter().map(|step| StepFields {
            function: Some(label(show, Part::Function(step.function))),
            ..StepFields::of(&chaser.timing, tempo, step.speed, &step.note)
        });
        Self::of(&chaser.timing, steps.collect())
    }

    pub fn of_sequence(show: &Show, tempo: Tempo, sequence: &Sequence) -> Self {
        let steps = sequence.steps.iter().map(|step| StepFields {
            values: Some(value_fields(show, &step.values)),
            colour: step.colour.map(|colour| Rgb(Some(colour))),
            follows: Some(follow_fields(show, &step.followers)).filter(|all| !all.is_empty()),
            ..StepFields::of(&sequence.timing, tempo, step.speed, &step.note)
        });
        let fields = Self::of(&sequence.timing, steps.collect());
        Self { scene: Some(label(show, Part::Function(sequence.scene))), ..fields }
    }

    pub fn change_chaser(
        mut self,
        draft: &Draft,
        tempo: Tempo,
        chaser: &mut Chaser,
    ) -> Result<(), String> {
        let old: Vec<_> = chaser.steps.iter().map(|step| step.speed).collect();
        self.change_timing(tempo, &old, &mut chaser.timing);
        let Some(steps) = self.steps else { return Ok(()) };
        let steps = steps.into_iter().map(|step| {
            let function = step.function.as_ref().ok_or("A step needs a `function`.")?;
            let function = draft.function(function)?;
            if step.colour.is_some() {
                return Err("Only the steps of a sequence have a `colour`.".into());
            }
            let speed = step.speed(tempo)?;
            Ok(ChaserStep { function, speed, note: step.note.unwrap_or_default() })
        });
        chaser.steps = steps.collect::<Result<_, String>>()?;
        Ok(())
    }

    pub fn change_sequence(
        mut self,
        draft: &Draft,
        tempo: Tempo,
        sequence: &mut Sequence,
    ) -> Result<(), String> {
        let old: Vec<_> = sequence.steps.iter().map(|step| step.speed).collect();
        self.change_timing(tempo, &old, &mut sequence.timing);
        if let Some(scene) = self.scene {
            sequence.scene = draft.function(&scene)?;
        }
        let Some(steps) = self.steps else { return Ok(()) };
        let steps = steps.into_iter().map(|step| {
            let speed = step.speed(tempo)?;
            let mut values = Default::default();
            change_values(draft, &mut values, step.values.ok_or("A step needs `values`.")?)?;
            let colour = step.colour.and_then(|Rgb(colour)| colour);
            let mut followers = Followers::new();
            let given = values.clone();
            change_followers(draft, (&mut values, &mut followers), step.follows.unwrap_or_default())?;
            let is_other = |id: &&FixtureId| {
                given.get(id).is_some_and(|own| own.iter().any(|(at, value)| values[id][at] != *value))
            };
            if let Some(&id) = followers.keys().find(is_other) {
                let name = fixture_label(&draft.show, id);
                return Err(format!(
                    "{name} has other values in a step than the colour that it `follows` there. Leave out one of them."
                ));
            }
            Ok(SequenceStep { values, followers, speed, note: step.note.unwrap_or_default(), colour })
        });
        sequence.steps = steps.collect::<Result<_, String>>()?;
        Ok(())
    }

    /// A new time that a step brings counts, unless the agent says otherwise. Steps can have brought
    /// times before that do not count.
    fn change_timing(&mut self, tempo: Tempo, old: &[Speed], timing: &mut Timing) {
        let steps = self.steps.as_deref().unwrap_or_default();
        type Given = fn(&StepFields) -> Option<&Time>;
        let choose = |field: &mut SpeedSource, chosen, given: Given, time: fn(&Speed) -> u32| {
            let is_old = |new| new != 0 && old.iter().any(|old| time(old) == new);
            let is_new = |step| {
                given(step).and_then(|time| time.read(tempo).ok()).is_some_and(|new| !is_old(new))
            };
            let from_steps = steps.iter().any(is_new).then_some(SpeedSource::Step);
            set(field, Option::or(chosen, from_steps));
        };
        choose(
            &mut timing.fade_in,
            self.fade_in_from,
            |step| step.fade_in.as_ref(),
            |speed| speed.fade_in,
        );
        choose(
            &mut timing.fade_out,
            self.fade_out_from,
            |step| step.fade_out.as_ref(),
            |speed| speed.fade_out,
        );
        choose(
            &mut timing.duration,
            self.duration_from,
            |step| step.duration.as_ref(),
            |speed| speed.duration,
        );
        set(&mut timing.order, self.order);
        set(&mut timing.backward, self.backward);
    }
}

impl StepFields {
    fn of(timing: &Timing, tempo: Tempo, speed: Speed, note: &str) -> Self {
        // Times that do not count are still in the project.
        let is_told = |source, time| source == SpeedSource::Step || time != 0;
        let time = |source, time| is_told(source, time).then(|| Time::new(tempo, time));
        Self {
            function: None,
            values: None,
            follows: None,
            fade_in: time(timing.fade_in, speed.fade_in),
            fade_out: time(timing.fade_out, speed.fade_out),
            duration: time(timing.duration, speed.duration),
            note: Some(note.into()).filter(|note: &String| !note.is_empty()),
            colour: None,
        }
    }

    fn speed(&self, tempo: Tempo) -> Result<Speed, String> {
        let time = |time: &Option<Time>| time.as_ref().map_or(Ok(0), |time| time.read(tempo));
        Ok(Speed {
            fade_in: time(&self.fade_in)?,
            fade_out: time(&self.fade_out)?,
            duration: time(&self.duration)?,
        })
    }
}
