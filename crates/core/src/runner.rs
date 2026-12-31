use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::beat::{BeatClock, Position};
use crate::efx::EfxRun;
use crate::matrix::{LoadedMatrix, MatrixRun};
use crate::playback::{FaderChange, Plan, RunEvent};
use crate::{
    Chaser, FOREVER, Function, FunctionId, FunctionKind, RunOrder, ScriptEngine, Sequence, Speed,
    SpeedSource, Tempo, Timing, Values,
};

type Functions = BTreeMap<FunctionId, Function>;

/// Starts and stops functions, and the functions that these start in turn.
///
/// The order in which things happen within a tick copies QLC+, because it decides which function
/// wins on a latest-value channel.
#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct Runner {
    /// In the order they were started.
    running: Vec<FunctionId>,
    /// To be started at the end of this tick.
    queue: Vec<FunctionId>,
    runs: BTreeMap<FunctionId, Run>,
    /// Scenes whose values a sequence has replaced.
    replaced: BTreeMap<FunctionId, Values>,
    /// Loaded again after a restart.
    #[serde(skip)]
    matrices: BTreeMap<FunctionId, LoadedMatrix>,
    beats: BeatClock,
    random: u64,
    #[serde(skip)]
    changes: Vec<FaderChange>,
    #[serde(skip)]
    events: Vec<RunEvent>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
enum Source {
    User,
    Function(FunctionId),
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Run {
    /// Who wants the function to run. It stops when nobody does.
    sources: Vec<Source>,
    stop: bool,
    overrides: Overrides,
    state: State,
    /// The scene that a chaser ran before this one.
    blend_from: Option<FunctionId>,
    /// From 0 to 1. The user and the functions that start this one share it, and the last one to
    /// set it wins. `None` means that nobody has set it since the function last ended.
    level: Option<f64>,
    /// The level of the chaser that runs this scene.
    parent_level: Option<f64>,
    keep_levels: bool,
    /// For a function without a fade-out of its own that is stopped together with all others.
    least_fade_out: u32,
}

/// Speeds imposed by the function that started this one.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
struct Overrides {
    fade_in: Option<u32>,
    fade_out: Option<u32>,
    duration: Option<u32>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
enum State {
    #[default]
    Idle,
    Scene,
    Collection {
        /// Members that have not stopped yet.
        active: BTreeSet<FunctionId>,
        /// Members can be restarted by others during the first ticks and still count.
        young: u8,
    },
    Steps(Steps),
    Efx(EfxRun),
    Matrix(MatrixRun),
}

/// The position in a chaser or sequence.
#[derive(Debug, Serialize, Deserialize)]
struct Steps {
    current: Option<Step>,
    last_index: Option<usize>,
    /// The scene of the step before, which the next one fades from.
    last_scene: Option<FunctionId>,
    /// Shuffled step numbers, for random order.
    order: Vec<usize>,
    backward: bool,
    /// `None` before the first tick.
    position: Option<Position>,
    /// The next tick goes to the next step.
    tapped: bool,
    /// The speed has changed, which the function of the step does not know yet.
    new_speed: bool,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Step {
    index: usize,
    function: FunctionId,
    duration: u32,
    elapsed_ms: u32,
    /// Since the step began, without the time that the one before it was late.
    age_ms: u32,
    /// In beats, see [`Position`].
    start: i64,
}

impl Runner {
    pub fn new(seed: u64) -> Self {
        Self { random: seed, ..Self::default() }
    }

    pub fn active(&self) -> Vec<FunctionId> {
        let queued = self.queue.iter().filter(|id| !self.running.contains(id));
        self.running.iter().chain(queued).filter(|id| !self.runs[id].stop).copied().collect()
    }

    /// Does nothing when the function is already running.
    pub fn start(&mut self, id: FunctionId) {
        self.start_from(id, Source::User, Overrides::default());
    }

    pub fn stop(&mut self, id: FunctionId) {
        self.stop_from(id, Source::User, false);
    }

    /// Functions without a fade-out of their own get the given one.
    pub fn stop_all(&mut self, fade_out_ms: u32) {
        for id in self.active() {
            self.stop(id);
            self.run(id).least_fade_out = fade_out_ms;
        }
    }

    pub fn is_running(&self, id: FunctionId) -> bool {
        self.runs.get(&id).is_some_and(|run| !run.stop && !run.sources.is_empty())
    }

    pub fn is_started_by_function(&self, id: FunctionId) -> bool {
        let is_function = |source: &Source| matches!(source, Source::Function(_));
        self.runs.get(&id).is_some_and(|run| run.sources.iter().any(is_function))
    }

    /// What the user started, with the level it was given.
    pub fn started(&self) -> Vec<(FunctionId, Option<f64>)> {
        let mut started = self.active();
        started.retain(|id| self.runs[id].sources.contains(&Source::User));
        started.into_iter().map(|id| (id, self.runs[&id].level)).collect()
    }

    /// After a restart, for the show that was played before it.
    pub fn restore(&mut self, plan: &Plan, scripts: &mut dyn ScriptEngine) {
        self.load_matrices(&Functions::new(), plan, scripts);
    }

    pub fn own_level(&self, id: FunctionId) -> Option<f64> {
        self.runs.get(&id)?.level
    }

    pub fn fade_out_ms(&self, functions: &Functions, id: FunctionId) -> u32 {
        let Function { speed, tempo, .. } = &functions[&id];
        self.beats.to_ms(speed.fade_out, *tempo)
    }

    pub fn take_events(&mut self) -> Vec<RunEvent> {
        std::mem::take(&mut self.events)
    }

    fn start_from(&mut self, id: FunctionId, source: Source, overrides: Overrides) {
        let run = self.runs.entry(id).or_default();
        if run.sources.contains(&source) {
            return;
        }
        run.sources.push(source);
        if run.sources.len() == 1 {
            run.overrides = overrides;
            run.stop = false;
            // A matrix that still runs draws its step again before it restarts. That matters for
            // scripts that remember their earlier steps.
            if let State::Matrix(progress) = &mut run.state {
                progress.rewind();
            }
            if !self.queue.contains(&id) {
                self.queue.push(id);
            }
        }
    }

    /// The user can stop everything. A function only withdraws its own wish.
    ///
    /// `keep_levels` is for scenes that run again as the next step of a sequence.
    fn stop_from(&mut self, id: FunctionId, source: Source, keep_levels: bool) {
        let Some(run) = self.runs.get_mut(&id) else { return };
        run.sources.retain(|&other| source != Source::User && other != source);
        if run.sources.is_empty() {
            run.stop = true;
            run.keep_levels = keep_levels;
        }
    }

    fn level(&self, id: FunctionId) -> f64 {
        self.runs.get(&id).and_then(|run| run.level).unwrap_or(1.0)
    }

    pub fn set_level(&mut self, functions: &Functions, id: FunctionId, level: f64) {
        self.run(id).level = Some(level);
        self.pass_level_on(functions, id);
    }

    fn pass_level_on(&mut self, functions: &Functions, id: FunctionId) {
        let level = self.level(id);
        let run = &self.runs[&id];
        match &run.state {
            State::Idle | State::Scene | State::Efx(_) | State::Matrix(_) => {
                let parent_level = run.parent_level.unwrap_or(1.0);
                self.changes.push(FaderChange::Level { function: id, level, parent_level });
            }
            State::Collection { .. } => {
                for child in functions[&id].children() {
                    self.adjust_level(functions, child, level);
                }
            }
            State::Steps(steps) => {
                let Some(Step { function, .. }) = steps.current else { return };
                if functions[&function].scene().is_none() {
                    self.adjust_level(functions, function, level);
                } else if let Some(parent_level) = &mut self.run(function).parent_level {
                    *parent_level = level;
                    self.pass_level_on(functions, function);
                }
            }
        }
    }

    /// Does nothing if the child has ended since its parent set its level.
    fn adjust_level(&mut self, functions: &Functions, child: FunctionId, level: f64) {
        if self.run(child).level.is_some() {
            self.set_level(functions, child, level);
        }
    }

    /// Adapts a running function to its new speed.
    pub fn change_speed(&mut self, functions: &Functions, id: FunctionId, new_duration: bool) {
        let Some(run) = self.runs.get_mut(&id) else { return };
        let Function { speed, kind, .. } = &functions[&id];
        match &mut run.state {
            State::Steps(steps) => {
                let list = StepList::of(&functions[&id]).expect("has steps");
                steps.new_speed = true;
                if let Some(step) = &mut steps.current {
                    let speed = list.speed(step.index, run.overrides);
                    step.duration = speed.duration.unwrap_or(0);
                }
            }
            State::Efx(progress) if new_duration => {
                if let FunctionKind::Efx(efx) = kind {
                    let fade_in = run.overrides.fade_in.unwrap_or(speed.fade_in);
                    progress.change_duration(efx, fade_in, speed.duration);
                }
            }
            // The others look at their speed when they need it.
            _ => {}
        }
    }

    /// Somebody taps the beat, so a function with steps goes to the next one.
    pub fn tap(&mut self, functions: &Functions, id: FunctionId) {
        let Some(run) = self.runs.get_mut(&id).filter(|run| !run.stop) else { return };
        let Function { speed, kind, .. } = &functions[&id];
        match &mut run.state {
            State::Steps(steps) => {
                let list = StepList::of(&functions[&id]).expect("has steps");
                // Taps that are too close to each other do not count.
                let counts = |step: Step| step.age_ms >= step.duration / 4;
                if list.timing().duration == SpeedSource::Common
                    && steps.current.is_some_and(counts)
                {
                    steps.tapped = true;
                }
            }
            State::Matrix(progress) => {
                if let (FunctionKind::Matrix(matrix), Some(loaded)) = (kind, self.matrices.get(&id))
                    && !progress.tap(speed.duration, matrix, loaded)
                {
                    self.stop(id);
                }
            }
            _ => {}
        }
    }

    pub fn take_changes(&mut self) -> Vec<FaderChange> {
        std::mem::take(&mut self.changes)
    }

    pub fn scene_values<'a>(&'a self, functions: &'a Functions, id: FunctionId) -> &'a Values {
        static EMPTY: Values = Values::new();
        let own = || Some(&functions.get(&id)?.scene()?.values);
        self.replaced.get(&id).or_else(own).unwrap_or(&EMPTY)
    }

    /// Moves everything on by one tick and returns what that means for the faders, in order.
    pub fn tick(&mut self, functions: &Functions, elapsed_ms: u32) -> Vec<FaderChange> {
        self.beats.tick(elapsed_ms);
        let mut first = true;
        loop {
            let mut stopped = Vec::new();
            for id in self.running.clone() {
                if self.runs[&id].stop {
                    self.finish(functions, id);
                    stopped.push(id);
                } else if first {
                    self.advance(functions, id, elapsed_ms);
                }
            }
            first = false;
            if stopped.is_empty() {
                break;
            }
            self.running.retain(|id| !stopped.contains(id));
        }
        while !self.queue.is_empty() {
            for id in std::mem::take(&mut self.queue) {
                if self.running.contains(&id) {
                    self.finish(functions, id);
                } else {
                    self.running.push(id);
                }
                self.begin(functions, id);
                self.advance(functions, id, elapsed_ms);
            }
        }
        self.take_changes()
    }

    fn begin(&mut self, functions: &Functions, id: FunctionId) {
        let state = match &functions[&id].kind {
            FunctionKind::Scene(_) => State::Idle,
            FunctionKind::Efx(efx) => State::Efx(EfxRun::new(efx)),
            FunctionKind::Matrix(matrix) => match self.matrices.get_mut(&id) {
                Some(loaded) => State::Matrix(loaded.start(matrix)),
                // There is nothing to draw on.
                None => {
                    self.stop(id);
                    State::Idle
                }
            },
            FunctionKind::Collection(members) => {
                let overrides = self.runs[&id].overrides;
                let level = self.level(id);
                for &member in members {
                    self.set_level(functions, member, level);
                    self.start_from(member, Source::Function(id), overrides);
                }
                State::Collection { active: members.iter().copied().collect(), young: 2 }
            }
            FunctionKind::Chaser(_) | FunctionKind::Sequence(_) => {
                let list = StepList::of(&functions[&id]).expect("has steps");
                State::Steps(Steps {
                    current: None,
                    last_index: None,
                    last_scene: None,
                    order: self.shuffled(list.len()),
                    backward: list.timing().backward,
                    position: None,
                    tapped: false,
                    new_speed: false,
                })
            }
        };
        self.events.push(RunEvent::Started(id));
        let run = self.run(id);
        run.state = state;
        run.keep_levels = false;
        run.least_fade_out = 0;
        for (parent, run) in &mut self.runs {
            if let State::Collection { active, young: 1.. } = &mut run.state
                && functions.get(parent).is_some_and(|parent| parent.children().contains(&id))
            {
                active.insert(id);
            }
        }
    }

    fn advance(&mut self, functions: &Functions, id: FunctionId, elapsed_ms: u32) {
        let run = self.runs.get_mut(&id).expect("running");
        let changes = self.changes.len();
        match &mut run.state {
            State::Scene => {}
            State::Idle if functions[&id].scene().is_none() => {}
            State::Matrix(progress) => {
                let function = &functions[&id];
                let (FunctionKind::Matrix(matrix), Some(loaded)) =
                    (&function.kind, self.matrices.get_mut(&id))
                else {
                    return self.stop(id);
                };
                let (pixels, goes_on) =
                    progress.advance(function, matrix, loaded, &self.beats, elapsed_ms);
                if let Some(pixels) = pixels {
                    let own = function.speed;
                    // QLC+ does not convert these from beats.
                    self.changes.push(FaderChange::Paint {
                        matrix: id,
                        pixels,
                        fade_in_ms: run.overrides.fade_in.unwrap_or(own.fade_in),
                        fade_out_ms: own.fade_out,
                    });
                }
                if !goes_on {
                    self.stop(id);
                }
            }
            State::Idle => {
                let (overrides, from) = (run.overrides, run.blend_from);
                let values = self.scene_values(functions, id).clone();
                let scene = functions[&id].scene().expect("checked above");
                if values.is_empty() && scene.palettes.is_empty() {
                    return self.stop(id);
                }
                let fade_in = overrides.fade_in.unwrap_or(functions[&id].speed.fade_in);
                self.changes.push(FaderChange::Start {
                    function: id,
                    fade_in_ms: self.beats.fade_in_ms(fade_in, functions[&id].tempo),
                    blend_from: from.map(|from| self.scene_values(functions, from).clone()),
                    values,
                });
                self.run(id).state = State::Scene;
            }
            State::Efx(progress) => {
                let Function { speed, kind: FunctionKind::Efx(efx), .. } = &functions[&id] else {
                    unreachable!()
                };
                let fade_in = run.overrides.fade_in.unwrap_or(speed.fade_in);
                match progress.advance(efx, fade_in, speed.duration, elapsed_ms) {
                    Some(moves) => self.changes.push(FaderChange::Move { efx: id, moves }),
                    None => self.stop(id),
                }
            }
            State::Collection { active, young } => {
                *young = young.saturating_sub(1);
                if active.is_empty() {
                    self.stop(id);
                }
            }
            State::Steps(_) => {
                let State::Steps(mut steps) = std::mem::take(&mut run.state) else {
                    unreachable!()
                };
                let goes_on = self.advance_steps(functions, id, &mut steps, elapsed_ms);
                self.run(id).state = State::Steps(steps);
                if !goes_on {
                    self.stop(id);
                }
            }
        }
        // It may have a new fader now, which does not know the level yet.
        let is_new = |change: &FaderChange| !matches!(change, FaderChange::Level { .. });
        if self.changes[changes..].iter().any(is_new) {
            self.pass_level_on(functions, id);
        }
    }

    fn finish(&mut self, functions: &Functions, id: FunctionId) {
        self.events.push(RunEvent::Ended(id));
        let run = self.run(id);
        let least_fade_out = std::mem::take(&mut run.least_fade_out);
        match std::mem::take(&mut run.state) {
            State::Idle => {}
            State::Scene | State::Matrix(_) => {
                let Function { speed, tempo, .. } = &functions[&id];
                let fade_out = run.overrides.fade_out.unwrap_or(speed.fade_out);
                self.changes.push(FaderChange::Stop {
                    function: id,
                    fade_out_ms: match self.beats.to_ms(fade_out, *tempo) {
                        0 => least_fade_out,
                        own => own,
                    },
                });
            }
            State::Efx(_) => {
                self.changes.push(FaderChange::Stop { function: id, fade_out_ms: least_fade_out });
            }
            State::Collection { active, .. } => {
                for member in active {
                    self.stop_from(member, Source::Function(id), false);
                }
            }
            State::Steps(steps) => {
                if let Some(step) = steps.current {
                    let list = StepList::of(&functions[&id]).expect("has steps");
                    let fade_out = list.speed(step.index, self.runs[&id].overrides).fade_out;
                    self.run(step.function).overrides.fade_out = fade_out;
                    // The step may have been started in this tick, and then it still begins. It has to
                    // do that at the level of the sequence.
                    let starts = self.queue.contains(&step.function);
                    let keep_levels = starts && matches!(list.kind, StepKind::Sequence(_));
                    self.stop_from(step.function, Source::Function(id), keep_levels);
                }
            }
        }
        let run = self.run(id);
        run.blend_from = None;
        if !run.keep_levels {
            (run.level, run.parent_level) = (None, None);
        }
        for run in self.runs.values_mut() {
            if let State::Collection { active, .. } = &mut run.state {
                active.remove(&id);
            }
        }
    }

    /// Returns false after the last step.
    fn advance_steps(
        &mut self,
        functions: &Functions,
        id: FunctionId,
        steps: &mut Steps,
        elapsed_ms: u32,
    ) -> bool {
        let list = StepList::of(&functions[&id]).expect("has steps");
        if list.len() == 0 {
            return false;
        }
        let is_first = steps.position.is_none();
        let position = match &mut steps.position {
            Some(position) => {
                position.tick(&self.beats, elapsed_ms);
                *position
            }
            None => *steps.position.insert(Position::start(&self.beats)),
        };
        let (mut late_ms, mut end) = (0, None);
        let tapped = std::mem::take(&mut steps.tapped);
        if let Some(step) = &mut steps.current {
            let is_done = match functions[&id].tempo {
                Tempo::Time => step.elapsed_ms >= step.duration,
                Tempo::Beats => position.now() - step.start >= i64::from(step.duration),
            };
            let speed = list.speed(step.index, self.runs[&id].overrides);
            if tapped {
                self.run(step.function).overrides.fade_out = speed.fade_out;
            } else if step.duration == FOREVER || !is_done {
                step.elapsed_ms = step.elapsed_ms.saturating_add(elapsed_ms);
                step.age_ms = step.age_ms.saturating_add(elapsed_ms);
                if std::mem::take(&mut steps.new_speed) {
                    let run = self.run(step.function);
                    (run.overrides.fade_in, run.overrides.fade_out) =
                        (speed.fade_in, speed.fade_out);
                }
                return true;
            } else {
                late_ms = step.elapsed_ms.checked_rem(step.duration).unwrap_or(0);
                end = Some(step.start + i64::from(step.duration));
            }
            let is_scene = functions[&step.function].scene().is_some();
            steps.last_scene = is_scene.then_some(step.function);
            let keep_levels = matches!(list.kind, StepKind::Sequence(_));
            self.stop_from(step.function, Source::Function(id), keep_levels);
            steps.current = None;
        }
        let Some(index) = self.next_index(&list, steps) else { return false };
        steps.last_index = Some(index);

        let function = list.function(index);
        if let Some(last) = steps.last_scene
            && functions[&function].scene().is_some()
        {
            self.run(function).blend_from = Some(last);
        }
        if let StepKind::Sequence(sequence) = list.kind {
            let mut values = self.scene_values(functions, function).clone();
            for (&fixture, step) in &sequence.steps[index].values {
                values.entry(fixture).or_default().extend(step);
            }
            self.replaced.insert(function, values);
        }
        let speed = list.speed(index, self.runs[&id].overrides);
        let duration = speed.duration.unwrap_or(0);
        steps.current = Some(Step {
            index,
            function,
            duration,
            start: position.step_start(duration, end, is_first),
            elapsed_ms: elapsed_ms.saturating_add(late_ms),
            age_ms: 0,
        });
        let level = self.level(id);
        if functions[&function].scene().is_some() {
            self.run(function).parent_level = Some(level);
            self.set_level(functions, function, 1.0);
        } else {
            self.set_level(functions, function, level);
        }
        let overrides = Overrides { duration: None, ..speed };
        self.start_from(function, Source::Function(id), overrides);
        true
    }

    fn next_index(&mut self, list: &StepList, steps: &mut Steps) -> Option<usize> {
        let count = list.len();
        let order = list.timing().order;
        // For random order, `at` is a position in the shuffled steps.
        let at = match order {
            RunOrder::Random => {
                steps.last_index.and_then(|last| steps.order.iter().position(|&step| step == last))
            }
            _ => steps.last_index,
        };
        let next = match (at, steps.backward) {
            (None, false) => Some(0),
            (None, true) => Some(count - 1),
            (Some(at), false) => Some(at + 1).filter(|&next| next < count),
            (Some(at), true) => at.checked_sub(1),
        };
        match (next, order) {
            (Some(next), RunOrder::Random) => Some(steps.order[next]),
            (Some(next), _) => Some(next),
            (None, RunOrder::Once) => None,
            (None, RunOrder::Loop) => Some(if steps.backward { count - 1 } else { 0 }),
            (None, RunOrder::PingPong) => {
                // The first and the last step do not run twice in a row.
                steps.backward = !steps.backward;
                Some(if steps.backward { count.saturating_sub(2) } else { 1.min(count - 1) })
            }
            (None, RunOrder::Random) => {
                steps.order = self.shuffled(count);
                let is_new = |step: &&usize| Some(**step) != steps.last_index;
                let first = if steps.backward {
                    steps.order.iter().rev().find(is_new)
                } else {
                    steps.order.iter().find(is_new)
                };
                first.copied().or(steps.last_index)
            }
        }
    }

    fn shuffled(&mut self, count: usize) -> Vec<usize> {
        let mut order: Vec<usize> = (0..count).collect();
        for last in (1..count).rev() {
            // SplitMix64
            self.random = self.random.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut random = self.random;
            random = (random ^ random >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            random = (random ^ random >> 27).wrapping_mul(0x94d0_49bb_1331_11eb);
            random ^= random >> 31;
            order.swap(last, (random % (last as u64 + 1)) as usize);
        }
        order
    }

    fn load_matrices(&mut self, old: &Functions, plan: &Plan, scripts: &mut dyn ScriptEngine) {
        self.matrices.retain(|id, _| plan.canvases.contains_key(id));
        for (id, canvas) in &plan.canvases {
            let FunctionKind::Matrix(matrix) = &plan.functions[id].kind else { continue };
            let same = old
                .get(id)
                .is_some_and(|old| matches!(&old.kind, FunctionKind::Matrix(old) if old == matrix));
            if same && self.matrices.get(id).is_some_and(|loaded| loaded.canvas() == canvas) {
                continue;
            }
            let loaded = LoadedMatrix::new(matrix, canvas.clone(), scripts);
            if let Some(Run { state: State::Matrix(progress), .. }) = self.runs.get_mut(id) {
                progress.adapt(matrix, &loaded);
            }
            self.matrices.insert(*id, loaded);
        }
    }

    /// Adapts everything that runs to an edited show.
    pub fn change_plan(&mut self, old: &Functions, plan: &Plan, scripts: &mut dyn ScriptEngine) {
        self.beats.set(plan.beats);
        self.load_matrices(old, plan, scripts);
        let new = &plan.functions;
        let same_kind = |id: &FunctionId| match (old.get(id), new.get(id)) {
            (Some(old), Some(new)) => {
                std::mem::discriminant(&old.kind) == std::mem::discriminant(&new.kind)
            }
            _ => false,
        };
        self.running.retain(same_kind);
        self.queue.retain(same_kind);
        self.runs.retain(|id, _| same_kind(id));
        self.replaced.retain(|id, _| {
            old.get(id).and_then(Function::scene) == new.get(id).and_then(Function::scene)
        });

        let mut orphans = Vec::new();
        let mut orders = Vec::new();
        for (&id, run) in &mut self.runs {
            run.sources.retain(|source| match source {
                Source::User => true,
                Source::Function(parent) => same_kind(parent),
            });
            run.stop |= run.sources.is_empty();
            run.blend_from = run.blend_from.filter(same_kind);
            match &mut run.state {
                State::Idle | State::Scene | State::Matrix(_) => {}
                State::Efx(progress) => {
                    let speed = new[&id].speed;
                    if let FunctionKind::Efx(efx) = &new[&id].kind {
                        progress.adapt(efx);
                        if old[&id].speed != speed {
                            let fade_in = run.overrides.fade_in.unwrap_or(speed.fade_in);
                            progress.change_duration(efx, fade_in, speed.duration);
                        }
                    }
                }
                State::Collection { active, .. } => {
                    let members = new[&id].children();
                    let (kept, gone) = active.iter().partition(|member| members.contains(member));
                    *active = kept;
                    orphans.extend(BTreeSet::into_iter(gone).map(|member| (member, id)));
                }
                State::Steps(steps) => {
                    let list = StepList::of(&new[&id]).expect("has steps");
                    steps.last_scene = steps.last_scene.filter(same_kind);
                    if let Some(step) = steps.current.take() {
                        if step.index < list.len() && list.function(step.index) == step.function {
                            let speed = list.speed(step.index, run.overrides);
                            let duration = speed.duration.unwrap_or(0);
                            steps.current = Some(Step { duration, ..step });
                        } else {
                            orphans.push((step.function, id));
                        }
                    }
                    if steps.order.len() != list.len() {
                        steps.last_index = steps.last_index.filter(|&last| last < list.len());
                        orders.push((id, list.len()));
                    }
                }
            }
        }
        for (function, parent) in orphans {
            self.stop_from(function, Source::Function(parent), false);
        }
        for (id, count) in orders {
            let order = self.shuffled(count);
            if let State::Steps(steps) = &mut self.run(id).state {
                steps.order = order;
            }
        }
    }

    fn run(&mut self, id: FunctionId) -> &mut Run {
        self.runs.entry(id).or_default()
    }
}

/// What chasers and sequences have in common.
struct StepList<'a> {
    speed: Speed,
    kind: StepKind<'a>,
}

enum StepKind<'a> {
    Chaser(&'a Chaser),
    Sequence(&'a Sequence),
}

impl<'a> StepList<'a> {
    fn of(function: &'a Function) -> Option<Self> {
        let kind = match &function.kind {
            FunctionKind::Chaser(chaser) => StepKind::Chaser(chaser),
            FunctionKind::Sequence(sequence) => StepKind::Sequence(sequence),
            _ => return None,
        };
        Some(Self { speed: function.speed, kind })
    }

    fn len(&self) -> usize {
        match self.kind {
            StepKind::Chaser(chaser) => chaser.steps.len(),
            StepKind::Sequence(sequence) => sequence.steps.len(),
        }
    }

    fn timing(&self) -> Timing {
        match self.kind {
            StepKind::Chaser(chaser) => chaser.timing,
            StepKind::Sequence(sequence) => sequence.timing,
        }
    }

    fn function(&self, index: usize) -> FunctionId {
        match self.kind {
            StepKind::Chaser(chaser) => chaser.steps[index].function,
            StepKind::Sequence(sequence) => sequence.scene,
        }
    }

    /// The speed of a step. `None` leaves it to the function of the step.
    fn speed(&self, index: usize, overrides: Overrides) -> Overrides {
        let step = match self.kind {
            StepKind::Chaser(chaser) => chaser.steps[index].speed,
            StepKind::Sequence(sequence) => sequence.steps[index].speed,
        };
        let timing = self.timing();
        let choose = |source, common: u32, step: u32| match source {
            SpeedSource::Function => None,
            SpeedSource::Common => Some(common),
            SpeedSource::Step => Some(step),
        };
        Overrides {
            fade_in: overrides
                .fade_in
                .or_else(|| choose(timing.fade_in, self.speed.fade_in, step.fade_in)),
            fade_out: overrides
                .fade_out
                .or_else(|| choose(timing.fade_out, self.speed.fade_out, step.fade_out)),
            duration: overrides
                .duration
                .or_else(|| choose(timing.duration, self.speed.duration, step.duration))
                .or(Some(self.speed.duration)),
        }
    }
}
