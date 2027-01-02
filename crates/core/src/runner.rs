use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::beat::{BeatClock, Position};
use crate::central::PlannedColours;
use crate::efx::EfxRun;
use crate::java_script::{
    FunctionAttribute, JavaScriptRun, MOST_QUEUED, MOST_REQUESTS, Queued, ScriptAnswer,
    ScriptRequest,
};
use crate::matrix::{Canvas, LoadedMatrix, MatrixRun};
use crate::playback::{FaderChange, Plan, RunEvent, Stage};
use crate::script::{Awaited, Instruction, Number, ScriptRun};
use crate::show::StepList;
use crate::sound::{AudioRun, Sound, SoundId};
use crate::timeline::{Slot, Slots, TimelineRun};
use crate::{
    Bpm, CentralColourId, CueProgress, FOREVER, FixtureId, Followers, Function, FunctionId,
    FunctionKind, Levels, Listener, ListenerId, Matrix, PadRange, PatternSource, Program, RunOrder,
    Script, ScriptLanguage, SpeedSource, Tempo, Timeline, Timing, UNIVERSE_SIZE, Values, WidgetId,
};

type Functions = BTreeMap<FunctionId, Function>;

/// How often a script can start in one tick. After that, it waits for the next one.
const MOST_STARTS: u32 = 10;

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
    /// Those that have ended in this tick and are still among the running ones.
    #[serde(skip)]
    ended: Vec<FunctionId>,
    /// What somebody has started since the last tick, also if it ran already.
    #[serde(skip)]
    asked_for: Vec<FunctionId>,
    runs: BTreeMap<FunctionId, Run>,
    /// Scenes whose values a sequence has replaced.
    replaced: BTreeMap<FunctionId, Values>,
    /// The fixtures that follow a central colour in these values.
    #[serde(default)]
    replaced_followers: BTreeMap<FunctionId, Followers>,
    /// What scenes that run go on with after a blind edit, until they start again or end.
    #[serde(default)]
    held: BTreeMap<FunctionId, Values>,
    /// The same for these values.
    #[serde(default)]
    held_followers: BTreeMap<FunctionId, Followers>,
    /// The areas that XY pads give to effects, until those end.
    #[serde(default)]
    windows: BTreeMap<FunctionId, PadRange>,
    /// Loaded again after a restart.
    #[serde(skip)]
    matrices: BTreeMap<FunctionId, LoadedMatrix>,
    /// Their patterns are still being loaded.
    #[serde(skip)]
    loading: BTreeSet<FunctionId>,
    #[serde(skip)]
    has_new_problems: bool,
    /// The matrices that draw in this tick, and where in `changes` their pixels belong.
    #[serde(skip)]
    drawing: Vec<(usize, FunctionId)>,
    beats: BeatClock,
    /// How long the tick before took.
    #[serde(default)]
    tick_ms: u32,
    random: u64,
    /// How many audio functions have started.
    #[serde(default)]
    sounds: u64,
    /// Sounds that ended in this tick, and how long they fade out.
    #[serde(skip)]
    ended_sounds: Vec<(SoundId, u32)>,
    #[serde(skip)]
    changes: Vec<FaderChange>,
    #[serde(skip)]
    events: Vec<RunEvent>,
    /// What scripts have started, and which.
    #[serde(skip)]
    programs: Vec<(FunctionId, Program)>,
    /// Why scripts in JavaScript ended early.
    #[serde(default)]
    script_mistakes: BTreeMap<FunctionId, String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
enum Source {
    User,
    Function(FunctionId),
    /// A widget that starts functions by itself.
    Widget(WidgetId),
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Run {
    /// Who wants the function to run. It stops when nobody does.
    sources: Vec<Source>,
    /// It starts as if it had started this long ago.
    #[serde(default)]
    start_ms: u32,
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
    /// Somebody set the level while the function was about to end, so it is for a start in the same tick.
    #[serde(default)]
    new_level: bool,
    /// For a function without a fade-out of its own that is stopped together with all others.
    least_fade_out: u32,
    #[serde(default)]
    paused: bool,
    /// Where a function with steps goes with the next tick.
    #[serde(default)]
    request: Option<StepRequest>,
}

/// Moves a function with steps to another step.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub(crate) struct StepRequest {
    pub to: StepTarget,
    /// The part of the level of the function that the step gets, and all steps after it.
    pub level: f64,
    /// The step does not fade by itself, because somebody fades by hand.
    pub instant: bool,
    /// How much of the step is over already, for a function that starts in the middle of it.
    #[serde(default)]
    pub begun_ms: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) enum StepTarget {
    Next,
    Previous,
    /// Counted in the order in which they play.
    Step(usize),
    /// Counted as they are in the show, also in random order.
    Exactly(usize),
}

/// Speeds imposed by the function that started this one.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
struct Overrides {
    fade_in: Option<u32>,
    fade_out: Option<u32>,
    duration: Option<u32>,
}

impl Overrides {
    /// What they leave open comes from the step, or from its function if that is still `None`.
    fn or_step(self, list: &StepList, index: usize) -> Self {
        let step = list.times(index);
        Self {
            fade_in: self.fade_in.or(step.fade_in),
            fade_out: self.fade_out.or(step.fade_out),
            duration: self.duration.or(Some(step.duration)),
        }
    }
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
    Timeline(TimelineRun),
    Audio(AudioRun),
    Script(ScriptRun),
    JavaScript(JavaScriptRun),
}

/// The position in a chaser or sequence.
#[derive(Debug, Serialize, Deserialize)]
struct Steps {
    /// One, or two while somebody fades between them by hand.
    running: Vec<Step>,
    last_index: Option<usize>,
    /// The scene of the step before, which the next one fades from.
    last_scene: Option<FunctionId>,
    /// Shuffled step numbers, for random order.
    order: Vec<usize>,
    backward: bool,
    /// `None` before the first tick.
    position: Option<Position>,
    /// No step has started yet.
    is_new: bool,
    /// For the steps that start from now on, see [`StepRequest::level`].
    level: f64,
    /// It was paused or goes on, which takes effect with the next tick.
    pausing: bool,
    /// The speed has changed, which the function of the step does not know yet.
    new_speed: bool,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Step {
    index: usize,
    function: FunctionId,
    is_scene: bool,
    /// See [`StepRequest::level`].
    level: f64,
    duration: u32,
    elapsed_ms: u32,
    /// Since the step began, without the time that the one before it was late.
    age_ms: u32,
    /// In beats, see [`Position`].
    start: i64,
}

/// A level on its way from a function to one inside it.
struct PassedLevel {
    to: FunctionId,
    level: f64,
    /// See [`Run::parent_level`].
    is_parent_level: bool,
}

impl PassedLevel {
    /// From a function with steps, which has this level itself.
    fn to_step(functions: &Functions, step: &Step, level: f64) -> Self {
        let is_parent_level = functions[&step.function].scene().is_some();
        let level = if is_parent_level { level } else { level * step.level };
        Self { to: step.function, level, is_parent_level }
    }
}

/// What a step starts with.
struct StepStart {
    index: usize,
    level: f64,
    instant: bool,
    late_ms: u32,
    /// The end of the step before, in beats.
    end: Option<i64>,
}

enum Neighbour {
    Step(usize),
    /// All steps had their turn, so they come in a new random order.
    Reshuffle {
        from_end: bool,
    },
}

impl Steps {
    /// The level of a function, which two steps can have.
    fn level_of(&self, function: FunctionId) -> f64 {
        let levels = self.running.iter().filter(|step| step.function == function);
        levels.map(|step| step.level).sum::<f64>().min(1.0)
    }

    /// The step after the given one, or before it, and whether it goes on backwards from there.
    /// `None` after the last step.
    fn neighbour(
        &self,
        list: &StepList,
        from: Option<usize>,
        back: bool,
    ) -> Option<(Neighbour, bool)> {
        let count = list.len();
        let Timing { order, backward: starts_backward, .. } = list.timing();
        let mut backward = self.backward;
        // For random order, this is a position in the shuffled steps.
        let at = match order {
            RunOrder::Random => {
                from.and_then(|from| self.order.iter().position(|&step| step == from))
            }
            _ => from,
        };
        if order == RunOrder::PingPong && back {
            if at == Some(0) {
                backward = true;
            } else if at == Some(count - 1) {
                backward = false;
            }
        }
        let goes_down = backward != back;
        let next = match at {
            None if starts_backward => count.checked_sub(1),
            None if goes_down => None,
            None => Some(0),
            Some(at) if goes_down => at.checked_sub(1),
            Some(at) => Some(at + 1),
        };
        if let Some(next) = next.filter(|&next| next < count) {
            let next = if order == RunOrder::Random { self.order[next] } else { next };
            return Some((Neighbour::Step(next), backward));
        }
        let next = match order {
            RunOrder::Once => return None,
            RunOrder::Loop => Neighbour::Step(if goes_down { count - 1 } else { 0 }),
            RunOrder::Random => Neighbour::Reshuffle { from_end: goes_down },
            RunOrder::PingPong => {
                // The first and the last step do not run twice in a row.
                backward = !backward;
                Neighbour::Step(if backward { count.saturating_sub(2) } else { 1.min(count - 1) })
            }
        };
        Some((next, backward))
    }
}

/// The functions that decide how long this one takes.
fn parts_with_length(function: &Function) -> impl Iterator<Item = FunctionId> {
    let (members, tracks) = match &function.kind {
        FunctionKind::Collection(members) => (&members[..], &[][..]),
        FunctionKind::Timeline(timeline) => (&[][..], &timeline.tracks[..]),
        _ => (&[][..], &[][..]),
    };
    let items = tracks.iter().flat_map(|track| &track.items);
    let items = items.filter(|item| item.duration.is_none()).map(|item| item.function);
    members.iter().copied().chain(items)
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
        self.start_at(id, 0);
    }

    pub fn start_at(&mut self, id: FunctionId, start_ms: u32) {
        self.start_from(id, Source::User, Overrides::default(), start_ms);
    }

    pub fn stop(&mut self, id: FunctionId) {
        self.stop_from(id, Source::User, false);
    }

    /// Runs until the widget takes this back, or the user stops it.
    pub fn start_for(&mut self, widget: WidgetId, id: FunctionId) {
        self.start_from(id, Source::Widget(widget), Overrides::default(), 0);
    }

    /// Leaves a function on that somebody else wants, too.
    pub fn stop_for(&mut self, widget: WidgetId, id: FunctionId) {
        let source = Source::Widget(widget);
        if self.runs.get(&id).is_some_and(|run| run.sources.contains(&source)) {
            self.stop_from(id, source, false);
        }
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
    pub fn restore(&mut self, plan: &Plan, patterns: &mut dyn PatternSource) {
        self.load_matrices(&Functions::new(), plan, patterns);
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

    fn start_from(&mut self, id: FunctionId, source: Source, overrides: Overrides, start_ms: u32) {
        let run = self.runs.entry(id).or_default();
        if run.sources.contains(&source) {
            return;
        }
        run.sources.push(source);
        self.asked_for.push(id);
        if run.sources.len() == 1 {
            run.overrides = overrides;
            run.start_ms = start_ms;
            run.stop = false;
            // A matrix that still runs draws its step again before it restarts. That matters for
            // patterns that remember their earlier steps.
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
            // Only a request for the next start counts, and that comes later.
            run.request = None;
        }
    }

    fn level(&self, id: FunctionId) -> f64 {
        self.runs.get(&id).and_then(|run| run.level).unwrap_or(1.0)
    }

    pub fn set_level(&mut self, functions: &Functions, id: FunctionId, level: f64) {
        let run = self.run(id);
        run.level = Some(level);
        run.new_level = run.stop;
        self.pass_level_on(functions, id);
    }

    fn pass_level_on(&mut self, functions: &Functions, id: FunctionId) {
        let inside = self.levels_inside(functions, id);
        self.pass_levels(functions, inside);
    }

    /// Gives a running step its part of the level of the chaser.
    fn dim_step(&mut self, functions: &Functions, step: Step, level: f64) {
        self.pass_levels(functions, vec![PassedLevel::to_step(functions, &step, level)]);
    }

    /// The last level that reaches a function counts. It is found first by going backwards, and each function passes
    /// on only that one: there can be endless ways to a function that many others share.
    fn pass_levels(&mut self, functions: &Functions, mut waiting: Vec<PassedLevel>) {
        let mut seen = BTreeSet::new();
        while let Some(PassedLevel { to, level, is_parent_level }) = waiting.pop() {
            let Some(run) = self.runs.get_mut(&to).filter(|_| seen.insert((to, is_parent_level)))
            else {
                continue;
            };
            let known = if is_parent_level { &mut run.parent_level } else { &mut run.level };
            // It has ended since its parent set its level.
            let Some(known) = known else { continue };
            *known = level;
            if !is_parent_level {
                run.new_level = run.stop;
            }
            waiting.extend(self.levels_inside(functions, to));
        }
    }

    /// What a function passes on of its level. One without others inside dims its own channels.
    fn levels_inside(&mut self, functions: &Functions, id: FunctionId) -> Vec<PassedLevel> {
        let level = self.level(id);
        let run = &self.runs[&id];
        let same = |to| PassedLevel { to, level, is_parent_level: false };
        match &run.state {
            State::Idle | State::Scene | State::Efx(_) | State::Matrix(_) => {
                let parent_level = run.parent_level.unwrap_or(1.0);
                self.changes.push(FaderChange::Level { function: id, level, parent_level });
                Vec::new()
            }
            State::Collection { .. } => functions[&id].children().into_iter().map(same).collect(),
            State::Timeline(run) => run.running().map(same).collect(),
            // Like in QLC+, a script gives its channels the level that it has when it sets the first.
            State::Audio(_) | State::Script(_) | State::JavaScript(_) => Vec::new(),
            State::Steps(steps) => {
                let running = steps.running.iter();
                running.map(|step| PassedLevel::to_step(functions, step, level)).collect()
            }
        }
    }

    pub fn set_window(&mut self, effect: FunctionId, area: Option<PadRange>) {
        match area {
            Some(area) => self.windows.insert(effect, area),
            None => self.windows.remove(&effect),
        };
    }

    pub fn has_window(&self, effect: FunctionId) -> bool {
        self.windows.contains_key(&effect)
    }

    /// Adapts a running function to its new speed.
    pub fn change_speed(&mut self, functions: &Functions, id: FunctionId, new_duration: bool) {
        let Some(run) = self.runs.get_mut(&id) else { return };
        let Function { speed, kind, .. } = &functions[&id];
        match &mut run.state {
            State::Steps(steps) => {
                let list = StepList::of(&functions[&id]).expect("has steps");
                steps.new_speed = true;
                for step in &mut steps.running {
                    let speed = run.overrides.or_step(&list, step.index);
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
                let counts = |step: &Step| step.age_ms >= step.duration / 4;
                if list.timing().duration == SpeedSource::Common
                    && steps.running.last().is_some_and(counts)
                {
                    let level = steps.level;
                    run.request = Some(StepRequest {
                        to: StepTarget::Next,
                        level,
                        instant: false,
                        begun_ms: None,
                    });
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

    /// Moves a function with steps to another step, also one that is about to start.
    pub fn go_to(&mut self, id: FunctionId, request: StepRequest) {
        self.run(id).request = Some(request);
    }

    pub fn is_paused(&self, id: FunctionId) -> bool {
        self.runs.get(&id).is_some_and(|run| run.paused)
    }

    /// Whether a paused function has steps with this one, whose fade-out it holds.
    pub fn holds(&self, functions: &Functions, id: FunctionId) -> bool {
        self.runs.iter().any(|(holder, run)| {
            run.paused
                && matches!(run.state, State::Steps(_))
                && functions.get(holder).is_some_and(|holder| holder.children().contains(&id))
        })
    }

    /// Holds a running function, and everything that it runs, or lets it go on.
    pub fn pause(&mut self, functions: &Functions, id: FunctionId, on: bool) {
        let mut waiting = vec![id];
        let mut seen = BTreeSet::new();
        while let Some(id) = waiting.pop() {
            let is_new = self.running.contains(&id) && seen.insert(id);
            let Some(run) = self.runs.get_mut(&id).filter(|_| is_new) else { continue };
            run.paused = on;
            match &mut run.state {
                State::Idle
                | State::Efx(_)
                | State::Matrix(_)
                | State::Audio(_)
                | State::Script(_)
                | State::JavaScript(_) => {}
                State::Timeline(run) => waiting.extend(run.running()),
                State::Scene => self.changes.push(FaderChange::Pause { function: id, on }),
                State::Collection { active, .. } => waiting.extend(active.iter().copied()),
                State::Steps(steps) => {
                    steps.pausing = true;
                    waiting.extend(steps.running.iter().map(|step| step.function));
                    let list = StepList::of(&functions[&id]).expect("has steps");
                    for function in (0..list.len()).map(|index| list.function(index)) {
                        self.changes.push(FaderChange::PauseEnd { function, on });
                    }
                    if let Some(function) = steps.last_scene {
                        self.changes.push(FaderChange::Pause { function, on });
                    }
                }
            }
        }
    }

    fn steps(&self, id: FunctionId) -> Option<&Steps> {
        match &self.runs.get(&id)?.state {
            State::Steps(steps) => Some(steps),
            _ => None,
        }
    }

    /// The step that a function with steps is at.
    pub fn current_step(&self, id: FunctionId) -> Option<usize> {
        self.steps(id)?.last_index
    }

    pub fn running_steps(&self, id: FunctionId) -> usize {
        self.steps(id).map_or(0, |steps| steps.running.len())
    }

    /// The step that comes after this one. `None` if it is the last.
    pub fn step_after(&self, functions: &Functions, id: FunctionId, index: usize) -> Option<usize> {
        let list = StepList::of(functions.get(&id)?)?;
        let steps = self.steps(id)?;
        let (next, _) = steps.neighbour(&list, Some(index), false)?;
        match next {
            Neighbour::Step(next) => Some(next),
            // The new order is not known yet.
            Neighbour::Reshuffle { .. } => steps.order.first().copied(),
        }
    }

    /// Sets the level of one step, which starts if it does not run yet.
    pub fn fade_step(
        &mut self,
        functions: &Functions,
        id: FunctionId,
        index: usize,
        level: f64,
        instant: bool,
    ) {
        let whole = self.level(id);
        let Some(run) = self.runs.get_mut(&id) else { return };
        let State::Steps(steps) = &mut run.state else {
            // It is about to start.
            if let Some(request) = &mut run.request
                && request.to == StepTarget::Step(index)
            {
                request.level = level;
            }
            return;
        };
        if let Some(step) = steps.running.iter_mut().find(|step| step.index == index) {
            step.level = level;
            let step = *step;
            let step = Step { level: steps.level_of(step.function), ..step };
            if functions[&step.function].scene().is_some() {
                self.set_level(functions, step.function, step.level);
            } else {
                self.dim_step(functions, step, whole);
            }
        } else if level > 0.0 {
            let State::Steps(mut steps) = std::mem::take(&mut run.state) else { unreachable!() };
            let list = StepList::of(&functions[&id]).expect("has steps");
            if index < list.len() {
                // The tick in which it is started counts, as it does for all other steps.
                let start = StepStart { index, level, instant, late_ms: self.tick_ms, end: None };
                self.start_step(functions, id, &list, &mut steps, start);
            }
            self.run(id).state = State::Steps(steps);
        }
    }

    /// Ends one of several running steps. Returns the one that is left.
    pub fn stop_step(
        &mut self,
        functions: &Functions,
        id: FunctionId,
        index: usize,
    ) -> Option<usize> {
        let State::Steps(steps) = &mut self.runs.get_mut(&id)?.state else { return None };
        let at = steps.running.iter().position(|step| step.index == index)?;
        let step = steps.running.remove(at);
        let left = steps.running.first().map(|step| step.index);
        steps.last_index = left.or(steps.last_index);
        steps.last_scene = step.is_scene.then_some(step.function);
        if let Some(index) = left {
            self.events.push(RunEvent::Step(id, index));
        }
        let State::Steps(mut steps) = std::mem::take(&mut self.run(id).state) else {
            unreachable!()
        };
        self.end_share(functions, id, &mut steps, step, at == 0);
        self.run(id).state = State::Steps(steps);
        left
    }

    /// Ends the function of a step that is gone, unless another step runs it, too.
    fn end_share(
        &mut self,
        functions: &Functions,
        id: FunctionId,
        steps: &mut Steps,
        gone: Step,
        was_first: bool,
    ) {
        let list = StepList::of(&functions[&id]).expect("has steps");
        let is_sequence = list.sequence().is_some();
        let Some(at) = steps.running.iter().position(|step| step.function == gone.function) else {
            self.stop_from(gone.function, Source::Function(id), false);
            return;
        };
        let other = steps.running[at];
        if was_first && is_sequence {
            // The scene still has the values of the step that ends.
            steps.running.remove(at);
            self.stop_from(gone.function, Source::Function(id), true);
            let Step { index, level, .. } = other;
            let start = StepStart { index, level, instant: true, late_ms: 0, end: None };
            self.start_step(functions, id, &list, steps, start);
        } else {
            let level = steps.level_of(other.function);
            if other.is_scene {
                self.set_level(functions, other.function, level);
            } else {
                self.dim_step(functions, Step { level, ..other }, self.level(id));
            }
        }
    }

    pub fn take_asked_for(&mut self) -> Vec<FunctionId> {
        std::mem::take(&mut self.asked_for)
    }

    pub fn fade_in_ms(&self, function: &Function) -> u32 {
        self.beats.fade_in_ms(function.speed.fade_in, function.tempo)
    }

    pub fn take_changes(&mut self) -> Vec<FaderChange> {
        std::mem::take(&mut self.changes)
    }

    pub fn scene_values<'a>(&'a self, functions: &'a Functions, id: FunctionId) -> &'a Values {
        static EMPTY: Values = Values::new();
        let own = || Some(&functions.get(&id)?.scene()?.values);
        self.held.get(&id).or(self.replaced.get(&id)).or_else(own).unwrap_or(&EMPTY)
    }

    pub fn running(&self) -> &[FunctionId] {
        &self.running
    }

    /// Who follows a central colour in the values of [`Self::scene_values`]. `None` if that is as in the show.
    pub fn followers(&self, id: FunctionId) -> Option<&Followers> {
        static NOBODY: Followers = Followers::new();
        if self.held.contains_key(&id) {
            return Some(self.held_followers.get(&id).unwrap_or(&NOBODY));
        }
        self.replaced_followers.get(&id)
    }

    /// Gives running steps, and scenes after a blind edit, these colours as they are now.
    pub fn paint(&mut self, colours: &PlannedColours, changed: &BTreeSet<CentralColourId>) {
        let replaced = (&mut self.replaced, &self.replaced_followers);
        for (values, followers) in [replaced, (&mut self.held, &self.held_followers)] {
            for (id, values) in values {
                let Some(followers) = followers.get(id) else { continue };
                let followers = followers.iter().filter(|(_, colour)| changed.contains(colour));
                colours.paint(values, &followers.map(|(id, colour)| (*id, *colour)).collect());
            }
        }
    }

    /// Moves everything on by one tick and returns what that means for the faders, in order.
    pub fn tick(&mut self, mut stage: Stage, elapsed_ms: u32) -> Vec<FaderChange> {
        let functions = &stage.plan.functions;
        self.beats.tick(elapsed_ms);
        self.tick_ms = elapsed_ms;
        self.ended_sounds.clear();
        self.finish_loading(functions);
        let mut first = true;
        loop {
            for id in self.running.clone() {
                if self.runs[&id].stop {
                    self.finish(functions, id);
                    self.run(id).request = None;
                    self.ended.push(id);
                } else if first {
                    self.advance(&mut stage, id, elapsed_ms);
                }
            }
            first = false;
            if self.ended.is_empty() {
                break;
            }
            let ended = std::mem::take(&mut self.ended);
            self.running.retain(|id| !ended.contains(id));
        }
        // Scripts can start each other without end, and QLC+ then hangs.
        let mut starts = BTreeMap::<_, u32>::new();
        let mut later = Vec::new();
        while !self.queue.is_empty() {
            for id in std::mem::take(&mut self.queue) {
                if matches!(functions[&id].kind, FunctionKind::Script(_)) {
                    let count = starts.entry(id).or_default();
                    *count += 1;
                    if *count > MOST_STARTS {
                        if !later.contains(&id) {
                            later.push(id);
                        }
                        continue;
                    }
                }
                if self.running.contains(&id) {
                    self.finish(functions, id);
                } else {
                    self.running.push(id);
                }
                self.begin(functions, id);
                self.advance(&mut stage, id, elapsed_ms);
            }
        }
        self.queue = later;
        // Not earlier, because the next step of a chaser fades from them.
        self.held.retain(|id, _| self.running.contains(id));
        self.held_followers.retain(|id, _| self.held.contains_key(id));
        self.finish_drawing();
        self.take_changes()
    }

    fn begin(&mut self, functions: &Functions, id: FunctionId) {
        // It can start again in the tick in which it has gone on, and that changes its pattern.
        if self.matrices.get(&id).is_some_and(LoadedMatrix::is_drawing) {
            self.finish_drawing();
        }
        let start_ms = std::mem::take(&mut self.run(id).start_ms);
        let state = match &functions[&id].kind {
            FunctionKind::Scene(_) => State::Idle,
            FunctionKind::Efx(efx) => State::Efx(EfxRun::new(efx, start_ms)),
            FunctionKind::Matrix(matrix) => match self.matrices.get_mut(&id) {
                Some(loaded) => State::Matrix(loaded.start(matrix, start_ms)),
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
                    self.start_from(member, Source::Function(id), overrides, 0);
                }
                State::Collection { active: members.iter().copied().collect(), young: 2 }
            }
            FunctionKind::Chaser(_) | FunctionKind::Sequence(_) => {
                let list = StepList::of(&functions[&id]).expect("has steps");
                let step = list.step_at(start_ms).filter(|_| start_ms > 0);
                let request = step.map(|(index, late_ms)| StepRequest {
                    to: StepTarget::Step(index),
                    level: 1.0,
                    instant: false,
                    begun_ms: Some(late_ms),
                });
                let run = self.run(id);
                run.request = run.request.or(request);
                State::Steps(Steps {
                    running: Vec::new(),
                    last_index: None,
                    last_scene: None,
                    order: self.shuffled(list.len()),
                    backward: list.timing().backward,
                    position: None,
                    is_new: true,
                    level: 1.0,
                    pausing: false,
                    new_speed: false,
                })
            }
            FunctionKind::Timeline(timeline) => {
                let slots = self.slots(functions, timeline);
                State::Timeline(TimelineRun::new(start_ms, self.beats.length_ms(), slots))
            }
            FunctionKind::Audio(_) => {
                self.sounds += 1;
                let leads = self.led_by(id);
                State::Audio(AudioRun::new(SoundId(self.sounds), start_ms, leads))
            }
            FunctionKind::Video(_) => {
                self.sounds += 1;
                State::Audio(AudioRun::new(SoundId(self.sounds), start_ms, None))
            }
            FunctionKind::Script(script) => {
                self.script_mistakes.remove(&id);
                match script.language() {
                    ScriptLanguage::Commands => State::Script(ScriptRun::new()),
                    ScriptLanguage::JavaScript => State::JavaScript(JavaScriptRun::new()),
                }
            }
        };
        self.events.push(RunEvent::Started(id));
        self.tell_scripts(Awaited::Start(id));
        let run = self.run(id);
        run.state = state;
        run.keep_levels = false;
        run.paused = false;
        run.least_fade_out = 0;
        for (parent, run) in &mut self.runs {
            if let State::Collection { active, young: 1.. } = &mut run.state
                && functions.get(parent).is_some_and(|parent| parent.children().contains(&id))
            {
                active.insert(id);
            }
        }
    }

    /// Waits for what the matrices have begun to draw.
    fn finish_drawing(&mut self) {
        for (at, id) in std::mem::take(&mut self.drawing) {
            let loaded = self.matrices.get_mut(&id).expect("it has begun in this tick");
            let FaderChange::Paint { pixels, .. } = &mut self.changes[at] else {
                unreachable!("added together with this")
            };
            pixels.clone_from(loaded.finish());
            self.has_new_problems |= loaded.has_new_problem();
        }
    }

    fn advance(&mut self, stage: &mut Stage, id: FunctionId, elapsed_ms: u32) {
        let functions = &stage.plan.functions;
        let run = self.runs.get_mut(&id).expect("running");
        // Like in QLC+, a chaser counts the tick in which it pauses.
        let is_pausing = match &mut run.state {
            State::Steps(steps) => std::mem::take(&mut steps.pausing),
            _ => false,
        };
        if run.paused && !is_pausing && !matches!(run.state, State::Idle) {
            return;
        }
        let changes = self.changes.len();
        let heard_ms = match &self.runs[&id].state {
            State::Timeline(progress) => self.heard_ms(id, progress),
            _ => None,
        };
        let run = self.runs.get_mut(&id).expect("running");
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
                let (draws, goes_on) =
                    progress.advance(function, matrix, loaded, &self.beats, elapsed_ms);
                if draws {
                    let own = function.speed;
                    self.drawing.push((self.changes.len(), id));
                    // QLC+ does not convert these from beats.
                    self.changes.push(FaderChange::Paint {
                        matrix: id,
                        // They come at the end of the tick.
                        pixels: Vec::new(),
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
                let blend_from = from.map(|from| self.scene_values(functions, from).clone());
                self.held.remove(&id);
                let values = self.scene_values(functions, id).clone();
                let scene = functions[&id].scene().expect("checked above");
                let is_empty = values.values().all(BTreeMap::is_empty)
                    && scene.palettes.is_empty()
                    && scene.sets_colours.is_empty();
                if is_empty {
                    return self.stop(id);
                }
                let fade_in = overrides.fade_in.unwrap_or(functions[&id].speed.fade_in);
                self.changes.push(FaderChange::Start {
                    function: id,
                    fade_in_ms: self.beats.fade_in_ms(fade_in, functions[&id].tempo),
                    blend_from,
                    values,
                });
                self.run(id).state = State::Scene;
            }
            State::Efx(progress) => {
                let Function { speed, kind: FunctionKind::Efx(efx), .. } = &functions[&id] else {
                    unreachable!()
                };
                let fade_in = run.overrides.fade_in.unwrap_or(speed.fade_in);
                let window = self.windows.get(&id).copied();
                match progress.advance(efx, window, fade_in, speed.duration, elapsed_ms) {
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
            // It is about to start again, and a request for a step is for that.
            State::Steps(_) | State::Timeline(_) | State::Audio(_) if self.queue.contains(&id) => {}
            State::Timeline(progress) => {
                let (moves, goes_on) = progress.advance(self.beats.is_beat(), elapsed_ms, heard_ms);
                for function in moves.stop {
                    self.stop_from(function, Source::Function(id), false);
                }
                let level = self.level(id);
                for (function, late_ms) in moves.start {
                    self.set_level(functions, function, level);
                    let overrides = Overrides::default();
                    self.start_from(function, Source::Function(id), overrides, late_ms);
                }
                if !goes_on {
                    self.stop(id);
                }
            }
            State::Audio(progress) => {
                progress.advance(elapsed_ms);
                let Function { speed, kind, .. } = &functions[&id];
                let goes_on = match kind {
                    FunctionKind::Audio(audio) => audio.loops,
                    FunctionKind::Video(video) => video.loops || video.is_picture(),
                    _ => unreachable!(),
                };
                // Otherwise whoever plays it knows better, because the file may have changed.
                let is_over = progress.position_ms >= speed.duration && !progress.is_heard();
                if !goes_on && speed.duration > 0 && is_over {
                    self.stop(id);
                }
            }
            State::Script(_) => {
                let (State::Script(mut progress), FunctionKind::Script(script)) =
                    (std::mem::take(&mut run.state), &functions[&id].kind)
                else {
                    unreachable!()
                };
                let goes_on = self.advance_script(functions, id, script, &mut progress, elapsed_ms);
                self.run(id).state = State::Script(progress);
                if !goes_on {
                    self.stop(id);
                }
            }
            State::JavaScript(_) => {
                let (State::JavaScript(mut progress), FunctionKind::Script(script)) =
                    (std::mem::take(&mut run.state), &functions[&id].kind)
                else {
                    unreachable!()
                };
                let goes_on =
                    self.advance_java_script(stage, id, script, &mut progress, elapsed_ms);
                self.run(id).state = State::JavaScript(progress);
                if !goes_on {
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
        if self.is_paused(id) {
            self.pause(functions, id, false);
        }
        self.events.push(RunEvent::Ended(id));
        self.tell_scripts(Awaited::Stop(id));
        let run = self.run(id);
        let least_fade_out = std::mem::take(&mut run.least_fade_out);
        match std::mem::take(&mut run.state) {
            State::Idle => {}
            State::Audio(progress) => {
                let own = run.overrides.fade_out.unwrap_or(functions[&id].speed.fade_out);
                let fade_out = if own == 0 { least_fade_out } else { own };
                self.ended_sounds.push((progress.id, fade_out));
            }
            State::Script(ScriptRun { started, .. })
            | State::JavaScript(JavaScriptRun { started, .. }) => {
                for function in started {
                    self.stop(function);
                }
                self.changes.push(FaderChange::LetGo { script: id });
            }
            State::Timeline(run) => {
                for function in run.running() {
                    self.stop_from(function, Source::Function(id), false);
                }
            }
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
                let list = StepList::of(&functions[&id]).expect("has steps");
                for step in steps.running {
                    let fade_out = self.runs[&id].overrides.or_step(&list, step.index).fade_out;
                    self.run(step.function).overrides.fade_out = fade_out;
                    // The step may have been started in this tick, and then it still begins. It has to
                    // do that at the level of the sequence.
                    let starts = self.queue.contains(&step.function);
                    let keep_levels = starts && list.sequence().is_some();
                    self.stop_from(step.function, Source::Function(id), keep_levels);
                }
            }
        }
        let run = self.run(id);
        let restarts = !run.stop;
        if !restarts {
            self.windows.remove(&id);
        }
        let run = self.run(id);
        run.blend_from = None;
        if !(run.keep_levels || std::mem::take(&mut run.new_level) && restarts) {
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
        match &mut steps.position {
            Some(position) => position.tick(&self.beats, elapsed_ms),
            None => steps.position = Some(Position::start(&self.beats)),
        }
        let request = self.run(id).request.take();
        if let Some(request) = request {
            steps.level = request.level;
            self.end_steps(id, &list, steps);
            if let StepTarget::Step(index) | StepTarget::Exactly(index) = request.to
                && index < list.len()
            {
                let index = match (request.to, list.timing().order) {
                    (StepTarget::Step(_), RunOrder::Random) => steps.order[index],
                    _ => index,
                };
                let start = StepStart {
                    index,
                    level: request.level,
                    instant: request.instant,
                    late_ms: request.begun_ms.unwrap_or(0),
                    end: None,
                };
                self.enter_step(functions, id, &list, steps, start, elapsed_ms);
                if request.begun_ms.is_some() {
                    return true;
                }
            }
        }

        let now = steps.position.expect("set above").now();
        let (mut late_ms, mut end) = (0, None);
        let mut done = Vec::new();
        for mut step in std::mem::take(&mut steps.running) {
            let is_done = match functions[&id].tempo {
                Tempo::Time => step.elapsed_ms >= step.duration,
                Tempo::Beats => now - step.start >= i64::from(step.duration),
            };
            if step.duration == FOREVER || !is_done {
                step.elapsed_ms = step.elapsed_ms.saturating_add(elapsed_ms);
                step.age_ms = step.age_ms.saturating_add(elapsed_ms);
                if std::mem::take(&mut steps.new_speed) {
                    let speed = self.runs[&id].overrides.or_step(&list, step.index);
                    let run = self.run(step.function);
                    (run.overrides.fade_in, run.overrides.fade_out) =
                        (speed.fade_in, speed.fade_out);
                }
                steps.running.push(step);
            } else {
                late_ms = step.elapsed_ms.checked_rem(step.duration).unwrap_or(0);
                end = Some(step.start + i64::from(step.duration));
                steps.last_scene = step.is_scene.then_some(step.function);
                done.push(step);
            }
        }
        for step in done {
            if steps.running.is_empty() {
                let keep_levels = list.sequence().is_some();
                self.stop_from(step.function, Source::Function(id), keep_levels);
            } else {
                self.end_share(functions, id, steps, step, true);
            }
        }
        if !steps.running.is_empty() {
            return true;
        }
        let back = request.is_some_and(|request| request.to == StepTarget::Previous);
        let instant = request.is_some_and(|request| request.instant);
        let Some(index) = self.next_index(&list, steps, back) else {
            // No other step of the sequence needs the levels of its scene any more.
            if let Some(scene) = steps.last_scene {
                self.run(scene).keep_levels = false;
            }
            return false;
        };
        let start = StepStart { index, level: steps.level, instant, late_ms, end };
        self.enter_step(functions, id, &list, steps, start, elapsed_ms);
        true
    }

    /// Ends all steps to make room for another one.
    fn end_steps(&mut self, id: FunctionId, list: &StepList, steps: &mut Steps) {
        for step in std::mem::take(&mut steps.running) {
            let fade_out = self.runs[&id].overrides.or_step(list, step.index).fade_out;
            self.run(step.function).overrides.fade_out = fade_out;
            let keep_levels = list.sequence().is_some();
            self.stop_from(step.function, Source::Function(id), keep_levels);
            steps.last_scene = step.is_scene.then_some(step.function);
        }
    }

    /// Starts a step as the one that the function is at.
    fn enter_step(
        &mut self,
        functions: &Functions,
        id: FunctionId,
        list: &StepList,
        steps: &mut Steps,
        start: StepStart,
        elapsed_ms: u32,
    ) {
        steps.last_index = Some(start.index);
        self.events.push(RunEvent::Step(id, start.index));
        self.start_step(functions, id, list, steps, start);
        let step = steps.running.last_mut().expect("just started");
        step.elapsed_ms = step.elapsed_ms.saturating_add(elapsed_ms);
    }

    fn start_step(
        &mut self,
        functions: &Functions,
        id: FunctionId,
        list: &StepList,
        steps: &mut Steps,
        StepStart { index, level, instant, late_ms, end }: StepStart,
    ) {
        let function = list.function(index);
        let is_scene = functions[&function].scene().is_some();
        // It runs already if somebody fades between two steps with the same function.
        let runs = steps.running.iter().any(|step| step.function == function);
        if is_scene && !runs {
            // While somebody fades by hand, the scene that is there already is below this one.
            let other = steps.running.last().filter(|step| step.is_scene).map(|step| step.function);
            if let Some(other) = other {
                self.run(other).blend_from = None;
                self.changes.push(FaderChange::Unblend(other));
            }
            if let Some(from) = other.or(steps.last_scene) {
                self.run(function).blend_from = Some(from);
            }
        }
        if let Some(sequence) = list.sequence()
            && !runs
        {
            self.held.remove(&function);
            let mut values = self.scene_values(functions, function).clone();
            for (&fixture, step) in &sequence.steps[index].values {
                values.entry(fixture).or_default().extend(step);
            }
            let own = || functions[&function].scene().map(|scene| &scene.followers);
            let followers = self.replaced_followers.get(&function).or_else(own);
            let mut followers = followers.cloned().unwrap_or_default();
            let step = &sequence.steps[index];
            followers.retain(|fixture, _| !step.values.contains_key(fixture));
            followers.extend(&step.followers);
            self.replaced_followers.insert(function, followers);
            self.replaced.insert(function, values);
        }
        let mut speed = self.runs[&id].overrides.or_step(list, index);
        if instant {
            (speed.fade_in, speed.fade_out) = (Some(0), Some(0));
        }
        let duration = speed.duration.unwrap_or(0);
        let position = steps.position.unwrap_or_else(|| Position::start(&self.beats));
        let is_first = steps.is_new;
        steps.is_new = false;
        steps.running.push(Step {
            index,
            function,
            is_scene,
            level,
            duration,
            start: position.step_start(duration, end, is_first),
            elapsed_ms: late_ms,
            age_ms: 0,
        });
        let whole = self.level(id);
        let level = steps.level_of(function);
        if is_scene {
            self.run(function).parent_level = Some(whole);
            self.set_level(functions, function, level);
        } else {
            self.set_level(functions, function, whole * level);
        }
        if runs {
            return;
        }
        let overrides = Overrides { duration: None, ..speed };
        self.start_from(function, Source::Function(id), overrides, 0);
        // The function of the step before may be the same one. QLC+ would show it at full now.
        self.run(function).keep_levels = true;
    }

    /// Returns `None` after the last step.
    fn next_index(&mut self, list: &StepList, steps: &mut Steps, back: bool) -> Option<usize> {
        let (next, backward) = steps.neighbour(list, steps.last_index, back)?;
        steps.backward = backward;
        match next {
            Neighbour::Step(next) => Some(next),
            Neighbour::Reshuffle { from_end } => {
                steps.order = self.shuffled(list.len());
                let is_new = |step: &&usize| Some(**step) != steps.last_index;
                let first = if from_end {
                    steps.order.iter().rev().find(is_new)
                } else {
                    steps.order.iter().find(is_new)
                };
                first.copied().or(steps.last_index)
            }
        }
    }

    fn tell_scripts(&mut self, event: Awaited) {
        for run in self.runs.values_mut() {
            match &mut run.state {
                State::Script(progress) => progress.notice(event),
                State::JavaScript(progress) => progress.notice(event),
                _ => {}
            }
        }
    }

    /// Runs the lines up to the next wait. Returns whether the script goes on after that.
    fn advance_script(
        &mut self,
        functions: &Functions,
        id: FunctionId,
        script: &Script,
        progress: &mut ScriptRun,
        elapsed_ms: u32,
    ) -> bool {
        if progress.waits(elapsed_ms) {
            return true;
        }
        let exists = |id: &FunctionId| functions.contains_key(id);
        while progress.next < script.len() && !self.is_stopped(id) {
            let instruction = script.instruction(progress.next);
            progress.next += 1;
            // Like in QLC+, whatever could make the script run without end also ends the tick.
            match instruction {
                None => {}
                Some(Instruction::StopOnExit(on)) => progress.stop_on_exit = *on,
                Some(Instruction::Start(function)) => {
                    if exists(function) {
                        self.start(*function);
                        if progress.stop_on_exit && !progress.started.contains(function) {
                            progress.started.push(*function);
                        }
                    }
                }
                Some(Instruction::Stop(function)) => {
                    self.stop(*function);
                    progress.started.retain(|other| other != function);
                }
                Some(Instruction::Blackout(on)) => {
                    self.changes.extend(on.map(FaderChange::Blackout));
                    break;
                }
                Some(Instruction::Wait(time)) => {
                    progress.wait_ms = Some(self.number(*time));
                    break;
                }
                Some(Instruction::WaitForKey) => break,
                Some(Instruction::WaitForStart(function)) => {
                    if exists(function) {
                        if !self.runs_now(*function) {
                            progress.waits_for = Some(Awaited::Start(*function));
                        }
                        break;
                    }
                }
                Some(Instruction::WaitForStop(function)) => {
                    if exists(function) {
                        if !self.is_stopped(*function) {
                            progress.waits_for = Some(Awaited::Stop(*function));
                        }
                        break;
                    }
                }
                Some(Instruction::SetChannel { fixture, channel, value }) => {
                    let [fixture, channel, value] =
                        [fixture, channel, value].map(|number| self.number(*number));
                    self.changes.push(FaderChange::Set {
                        script: id,
                        fixture: FixtureId(fixture),
                        channel,
                        value: value as u8,
                        fade_ms: 0,
                        level: self.level(id),
                    });
                }
                Some(Instruction::Run(program)) => self.programs.push((id, program.clone())),
                Some(Instruction::Look(_)) => unreachable!("only in JavaScript"),
                Some(Instruction::Jump(label)) => {
                    progress.next = label + 1;
                    // What was stopped in the meantime belongs to whoever starts it next.
                    progress.started.retain(|function| !self.is_stopped(*function));
                    break;
                }
            }
        }
        let waits = progress.wait_ms.is_some_and(|left| left >= elapsed_ms);
        progress.next < script.len() || waits || progress.waits_for.is_some()
    }

    /// Lets a script go on up to its next wait. Returns whether it goes on after that.
    fn advance_java_script(
        &mut self,
        stage: &mut Stage,
        id: FunctionId,
        script: &Script,
        progress: &mut JavaScriptRun,
        elapsed_ms: u32,
    ) -> bool {
        progress.wait_ms = progress.wait_ms.saturating_sub(elapsed_ms);
        // As in QLC+, a wait ends with the last tick that is not too late.
        if progress.wait_ms < elapsed_ms && !progress.has_ended {
            self.ask_java_script(stage, id, script, progress);
        }
        while progress.waits_for.is_none()
            && let Some(queued) = progress.queue.pop_front()
        {
            match queued {
                Queued::Start { id, stop_on_exit } => {
                    self.start(id);
                    if stop_on_exit && !progress.started.contains(&id) {
                        progress.started.push(id);
                    }
                }
                Queued::Stop(id) => {
                    self.stop(id);
                    progress.started.retain(|&other| other != id);
                }
                Queued::Wait(awaited) => {
                    let is_so = match awaited {
                        Awaited::Start(id) => self.runs_now(id),
                        Awaited::Stop(id) => self.is_stopped(id),
                    };
                    if !is_so {
                        progress.waits_for = Some(awaited);
                    }
                }
            }
        }
        let goes_on = !progress.has_ended || progress.waits_for.is_some();
        if !goes_on {
            // As in QLC+ 5, they only stop with a script that somebody stops.
            progress.started.clear();
        }
        // In QLC+ 5.4.0, a script that has ended keeps its channels as well, and nobody can take them away.
        goes_on || progress.holds_channels
    }

    fn ask_java_script(
        &mut self,
        stage: &mut Stage,
        id: FunctionId,
        script: &Script,
        progress: &mut JavaScriptRun,
    ) {
        if progress.script.is_none() {
            progress.script = stage.sources.run(script.text(), stage.plan.channel_counts());
        }
        let Some(running) = &mut progress.script else {
            progress.has_ended = true;
            return;
        };
        let functions = &stage.plan.functions;
        for _ in 0..MOST_REQUESTS {
            let queue = &mut progress.queue;
            if queue.len() >= MOST_QUEUED {
                return;
            }
            let mut enqueue = |queued: Queued| {
                let exists = functions.contains_key(&queued.function());
                if exists {
                    queue.push_back(queued);
                }
                ScriptAnswer::Bool(exists)
            };
            let answer = match running.next() {
                ScriptRequest::Nothing => return,
                ScriptRequest::End(problem) => {
                    self.script_mistakes.extend(problem.map(|problem| (id, problem)));
                    progress.script = None;
                    progress.has_ended = true;
                    return;
                }
                ScriptRequest::Wait { ms } => {
                    running.answer(ScriptAnswer::Bool(true));
                    progress.wait_ms = ms;
                    if ms > 0 {
                        return;
                    }
                    continue;
                }
                ScriptRequest::StopOnExit(on) => {
                    progress.stop_on_exit = on;
                    ScriptAnswer::Bool(true)
                }
                ScriptRequest::Start(id) => {
                    enqueue(Queued::Start { id, stop_on_exit: progress.stop_on_exit })
                }
                ScriptRequest::Stop(id) => enqueue(Queued::Stop(id)),
                ScriptRequest::WaitForStart(id) => enqueue(Queued::Wait(Awaited::Start(id))),
                ScriptRequest::WaitForStop(id) => enqueue(Queued::Wait(Awaited::Stop(id))),
                ScriptRequest::IsRunning(id) => ScriptAnswer::Bool(self.runs_now(id)),
                ScriptRequest::Attribute(id, attribute) => ScriptAnswer::Number(match attribute {
                    FunctionAttribute::Level if functions.contains_key(&id) => self.level(id),
                    FunctionAttribute::Level | FunctionAttribute::Other => 0.0,
                }),
                ScriptRequest::SetAttribute(id, attribute, value) => {
                    let can = attribute == FunctionAttribute::Level
                        && value.is_finite()
                        && functions.contains_key(&id);
                    if can {
                        self.set_level(functions, id, value.clamp(0.0, 1.0));
                    }
                    ScriptAnswer::Bool(can)
                }
                ScriptRequest::Channel { universe, channel } => {
                    let first = (universe as usize).checked_mul(UNIVERSE_SIZE);
                    let index = first
                        .filter(|_| (channel as usize) < UNIVERSE_SIZE)
                        .map(|first| first + channel as usize);
                    let value = index.and_then(|index| stage.values.get(index));
                    ScriptAnswer::Number(value.copied().unwrap_or(0).into())
                }
                ScriptRequest::SetChannel { fixture, channel, value, fade_ms } => {
                    let exists = stage.plan.has_channel(fixture, channel);
                    if exists {
                        progress.holds_channels = true;
                        let level = self.level(id);
                        self.changes.push(FaderChange::Set {
                            script: id,
                            fixture,
                            channel,
                            value,
                            fade_ms,
                            level,
                        });
                    }
                    ScriptAnswer::Bool(exists)
                }
                ScriptRequest::Blackout(on) => {
                    self.changes.push(FaderChange::Blackout(on));
                    ScriptAnswer::Bool(true)
                }
                ScriptRequest::Bpm(bpm) => {
                    let bpm = bpm.checked_mul(1000).and_then(Bpm::from_thousandths);
                    if let Some(bpm) = bpm {
                        self.beats.set_bpm(bpm);
                    }
                    ScriptAnswer::Bool(bpm.is_some())
                }
                ScriptRequest::Random(one, other) => {
                    let (min, max) = (i64::from(one.min(other)), i64::from(one.max(other)));
                    let count = (max - min + 1).unsigned_abs();
                    let above = self.next_random() % count;
                    ScriptAnswer::Number(min as f64 + above as f64)
                }
                ScriptRequest::Run(program) => {
                    // Whoever may edit a script was told about its programs by its text.
                    let may = script.hides_programs();
                    if may {
                        self.programs.push((id, program));
                    }
                    ScriptAnswer::Bool(may)
                }
            };
            running.answer(answer);
        }
    }

    fn runs_now(&self, id: FunctionId) -> bool {
        self.running.contains(&id) && !self.ended.contains(&id)
    }

    pub fn script_mistakes(&self) -> &BTreeMap<FunctionId, String> {
        &self.script_mistakes
    }

    /// Nobody wants it to run, though it may still do so until the next tick.
    fn is_stopped(&self, id: FunctionId) -> bool {
        self.runs.get(&id).is_none_or(|run| run.sources.is_empty())
    }

    fn number(&mut self, number: Number) -> u32 {
        match number {
            Number::Fixed(number) => number,
            Number::Random(min, max) => {
                let count = u64::from(max - min) + 1;
                min + (self.next_random() % count) as u32
            }
        }
    }

    /// The programs that scripts have started since the last call.
    pub fn take_programs(&mut self) -> Vec<(FunctionId, Program)> {
        std::mem::take(&mut self.programs)
    }

    /// SplitMix64
    fn next_random(&mut self) -> u64 {
        self.random = self.random.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut random = self.random;
        random = (random ^ random >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        random = (random ^ random >> 27).wrapping_mul(0x94d0_49bb_1331_11eb);
        random ^ random >> 31
    }

    fn shuffled(&mut self, count: usize) -> Vec<usize> {
        let mut order: Vec<usize> = (0..count).collect();
        for last in (1..count).rev() {
            order.swap(last, (self.next_random() % (last as u64 + 1)) as usize);
        }
        order
    }

    /// How far a timeline or a sound has come.
    pub fn position_ms(&self, id: FunctionId) -> Option<u32> {
        match &self.runs.get(&id)?.state {
            State::Timeline(run) => Some(run.now_ms()),
            State::Audio(run) => Some(run.position_ms),
            _ => None,
        }
    }

    /// How far the step of a chaser or sequence has come.
    pub fn step_progress(&self, functions: &Functions, id: FunctionId) -> Option<CueProgress> {
        let State::Steps(steps) = &self.runs.get(&id)?.state else { return None };
        let (step, function) = (steps.running.first()?, functions.get(&id)?);
        let elapsed = match function.tempo {
            Tempo::Time => step.elapsed_ms,
            Tempo::Beats => {
                let now = steps.position.map_or(step.start, |position| position.now());
                u32::try_from(now - step.start).unwrap_or(0)
            }
        };
        Some(CueProgress {
            elapsed: elapsed - elapsed % CueProgress::GRAIN,
            fade_in: self.runs[&id].overrides.or_step(&StepList::of(function)?, step.index).fade_in,
            duration: step.duration,
        })
    }

    /// Where a timeline has to be to fit the sound that it plays, if somebody hears one.
    fn heard_ms(&self, id: FunctionId, timeline: &TimelineRun) -> Option<u32> {
        timeline.running_in_time().find_map(|(function, start)| {
            let run = self.runs.get(&function).filter(|run| !run.paused)?;
            match &run.state {
                State::Audio(run) if run.is_heard() && run.leads == Some((id, start)) => {
                    start.checked_add(run.position_ms)
                }
                _ => None,
            }
        })
    }

    /// The timeline that starts a function now, and where its item is.
    fn led_by(&self, id: FunctionId) -> Option<(FunctionId, u32)> {
        self.runs[&id].sources.iter().find_map(|source| {
            let Source::Function(timeline) = source else { return None };
            let State::Timeline(progress) = &self.runs.get(timeline)?.state else { return None };
            let mut items = progress.running_in_time().filter(|(function, _)| *function == id);
            items.next_back().map(|(_, start)| (*timeline, start))
        })
    }

    pub fn sounds(&self, functions: &Functions) -> Vec<Sound> {
        let sound = |&id: &FunctionId| {
            let run = &self.runs[&id];
            let State::Audio(progress) = &run.state else { return None };
            let Function { speed, kind, .. } = &functions[&id];
            let (file, device, loops, volume, view) = match kind {
                FunctionKind::Audio(audio) => {
                    (&audio.file, audio.device.clone(), audio.loops, audio.volume, None)
                }
                FunctionKind::Video(video) => {
                    // A picture can move, and then begins again.
                    let loops = video.loops || video.is_picture();
                    (&video.source, String::new(), loops, 100, Some(video.view))
                }
                _ => return None,
            };
            // Like QLC+, a chaser decides whether a sound fades before its end, but not for how long.
            let fades = run.overrides.fade_out.unwrap_or(speed.fade_out) > 0;
            Some(Sound {
                id: progress.id,
                function: id,
                file: file.clone(),
                device,
                loops,
                position_ms: progress.before_ms,
                volume: f64::from(volume) / 100.0 * self.level(id),
                fade_in_ms: run.overrides.fade_in.unwrap_or(speed.fade_in),
                fade_out_ms: if fades { speed.fade_out } else { 0 },
                is_paused: run.paused,
                view,
            })
        };
        self.running.iter().filter_map(sound).collect()
    }

    pub fn ended_sounds(&self) -> &[(SoundId, u32)] {
        &self.ended_sounds
    }

    fn sound(&mut self, id: SoundId) -> Option<(FunctionId, &mut AudioRun)> {
        self.runs.iter_mut().find_map(|(&function, run)| match &mut run.state {
            State::Audio(progress) if progress.id == id => Some((function, progress)),
            _ => None,
        })
    }

    pub fn report_sound(&mut self, id: SoundId, position_ms: u32) {
        if let Some((_, run)) = self.sound(id) {
            run.report(position_ms);
        }
    }

    pub fn end_sound(&mut self, id: SoundId) {
        // It may be about to start again.
        if let Some((function, _)) = self.sound(id)
            && !self.queue.contains(&function)
        {
            self.stop(function);
        }
    }

    fn slots(&self, functions: &Functions, timeline: &Timeline) -> Slots {
        let mut lengths = BTreeMap::new();
        let mut slots = Slots::default();
        for item in timeline.tracks.iter().filter(|track| !track.is_muted).flat_map(|t| &t.items) {
            let function = item.function;
            let own = |lengths: &mut _| self.length(functions, function, lengths);
            let duration = item.duration.unwrap_or_else(|| own(&mut lengths));
            let slot =
                Slot { function, start: item.start, end: item.start.saturating_add(duration) };
            match functions[&function].tempo {
                Tempo::Time => slots.time.push(slot),
                Tempo::Beats => slots.beats.push(slot),
            }
        }
        slots
    }

    /// 0 for functions that are not there, and `None` for a matrix whose pattern is still loading.
    pub fn lengths(&self, functions: &Functions, ids: &[FunctionId]) -> Vec<Option<u32>> {
        let mut known = BTreeMap::new();
        let length = |&id: &FunctionId| {
            if self.matrices.get(&id).is_some_and(|loaded| !loaded.is_ready()) {
                return None;
            }
            let is_there = functions.contains_key(&id);
            Some(if is_there { self.length(functions, id, &mut known) } else { 0 })
        };
        ids.iter().map(length).collect()
    }

    /// How long a function takes to go through everything once.
    fn length(
        &self,
        functions: &Functions,
        id: FunctionId,
        known: &mut BTreeMap<FunctionId, u32>,
    ) -> u32 {
        // Without calling itself, because files can nest functions as deep as they like.
        let mut open = vec![id];
        while let Some(&next) = open.last() {
            let before = open.len();
            if !known.contains_key(&next) {
                let parts = parts_with_length(&functions[&next]);
                open.extend(parts.filter(|part| !known.contains_key(part)));
            }
            if open.len() == before {
                let length = self.length_of(functions, next, known);
                known.insert(next, length);
                open.pop();
            }
        }
        known[&id]
    }

    /// For a function whose parts are known.
    fn length_of(
        &self,
        functions: &Functions,
        id: FunctionId,
        known: &BTreeMap<FunctionId, u32>,
    ) -> u32 {
        let function = &functions[&id];
        let own = function.speed.duration;
        match &function.kind {
            FunctionKind::Scene(_)
            | FunctionKind::Efx(_)
            | FunctionKind::Audio(_)
            | FunctionKind::Video(_)
            | FunctionKind::Chaser(_)
            | FunctionKind::Sequence(_) => function.own_length().unwrap_or(0),
            FunctionKind::Script(script) => script.length_ms(),
            FunctionKind::Matrix(_) => {
                self.matrices.get(&id).map_or(0, |loaded| own.saturating_mul(loaded.steps()))
            }
            FunctionKind::Collection(members) => {
                members.iter().map(|member| known[member]).max().unwrap_or(0)
            }
            FunctionKind::Timeline(timeline) => {
                let items = timeline.tracks.iter().flat_map(|track| &track.items);
                let ends = items.map(|item| {
                    let duration = item.duration.unwrap_or_else(|| known[&item.function]);
                    item.start.saturating_add(duration)
                });
                ends.max().unwrap_or(0)
            }
        }
    }

    /// Gives a matrix the colours that it has now.
    pub fn recolour(&mut self, id: FunctionId, matrix: &Matrix) {
        if let Some(loaded) = self.matrices.get_mut(&id) {
            loaded.recolour(matrix);
        }
    }

    /// The same, and draws its step again.
    pub fn repaint(&mut self, id: FunctionId, matrix: &Matrix) {
        self.recolour(id, matrix);
        let Some(loaded) = self.matrices.get(&id).filter(|loaded| loaded.is_ready()) else {
            return;
        };
        if let Some(Run { state: State::Matrix(progress), .. }) = self.runs.get_mut(&id) {
            progress.adapt(matrix, loaded);
        }
    }

    /// Gives a matrix the pattern that it has now, see [`LoadedMatrix::switch`]. Returns false if the
    /// pattern cannot be loaded.
    pub fn switch_pattern(
        &mut self,
        id: FunctionId,
        matrix: &mut Matrix,
        canvas: Canvas,
        patterns: &mut dyn PatternSource,
    ) -> bool {
        let Some(loaded) = LoadedMatrix::switch(matrix, canvas, patterns) else { return false };
        if !loaded.is_ready() {
            self.loading.insert(id);
        } else if let Some(Run { state: State::Matrix(progress), .. }) = self.runs.get_mut(&id) {
            progress.switch(matrix, &loaded);
        }
        self.matrices.insert(id, loaded);
        true
    }

    /// Counts the rounds of a matrix. `None` if it does not go through its steps.
    pub fn matrix_round(&self, id: FunctionId) -> Option<u32> {
        let run = self.runs.get(&id)?;
        match &run.state {
            State::Matrix(progress) if !run.stop => {
                self.matrices.get(&id).filter(|loaded| loaded.is_playable())?;
                Some(progress.round())
            }
            _ => None,
        }
    }

    /// Lets the first step of a round look as the matrix does now.
    pub fn begin_round(&mut self, id: FunctionId, matrix: &Matrix) {
        if let (Some(Run { state: State::Matrix(progress), .. }), Some(loaded)) =
            (self.runs.get_mut(&id), self.matrices.get(&id))
            && loaded.is_ready()
        {
            progress.begin_round(matrix, loaded);
        }
    }

    /// What the pattern of a matrix has for one of its settings.
    pub fn matrix_property(&mut self, id: FunctionId, name: &str) -> Option<String> {
        self.matrices.get_mut(&id)?.property(name)
    }

    /// The colours that the pattern of a matrix has by itself.
    pub fn pattern_colours(&mut self, id: FunctionId) -> Vec<u32> {
        self.matrices.get_mut(&id).map(LoadedMatrix::own_colours).unwrap_or_default()
    }

    fn load_matrices(&mut self, old: &Functions, plan: &Plan, patterns: &mut dyn PatternSource) {
        self.matrices.retain(|id, _| plan.canvases.contains_key(id));
        for (id, canvas) in &plan.canvases {
            let FunctionKind::Matrix(matrix) = &plan.functions[id].kind else { continue };
            let same = old
                .get(id)
                .is_some_and(|old| matches!(&old.kind, FunctionKind::Matrix(old) if old == matrix));
            if same && self.matrices.get(id).is_some_and(|loaded| loaded.canvas() == canvas) {
                continue;
            }
            let loaded = LoadedMatrix::new(matrix, canvas.clone(), patterns);
            if !loaded.is_ready() {
                self.loading.insert(*id);
            } else if let Some(Run { state: State::Matrix(progress), .. }) = self.runs.get_mut(id) {
                progress.adapt(matrix, &loaded);
            }
            self.matrices.insert(*id, loaded);
        }
    }

    /// The matrices that run and show the sound.
    pub fn listeners(&self, plan: &Plan) -> impl Iterator<Item = (ListenerId, Listener)> {
        self.running.iter().filter_map(|id| {
            let FunctionKind::Matrix(matrix) = &plan.functions.get(id)?.kind else { return None };
            Some((ListenerId::Matrix(*id), plan.canvases.get(id)?.listener(matrix)?))
        })
    }

    pub fn hear(&mut self, id: FunctionId, levels: &Levels) {
        if let Some(loaded) = self.matrices.get_mut(&id) {
            loaded.hear(levels);
        }
    }

    /// Matrices whose patterns are ready go on.
    fn finish_loading(&mut self, functions: &Functions) {
        for id in std::mem::take(&mut self.loading) {
            let Some(loaded) = self.matrices.get_mut(&id).filter(|loaded| !loaded.is_ready())
            else {
                continue;
            };
            let FunctionKind::Matrix(matrix) = &functions[&id].kind else { continue };
            if !loaded.get_ready(matrix) {
                self.loading.insert(id);
                continue;
            }
            self.has_new_problems = true;
            if let Some(Run { state: State::Matrix(progress), .. }) = self.runs.get_mut(&id) {
                progress.go_on(matrix, loaded);
            }
        }
    }

    pub fn take_new_problems(&mut self) -> bool {
        std::mem::take(&mut self.has_new_problems)
    }

    pub fn matrix_problems(&self) -> BTreeMap<FunctionId, String> {
        self.matrices.iter().filter_map(|(id, loaded)| Some((*id, loaded.problem()?))).collect()
    }

    /// Adapts everything that runs to an edited show.
    pub fn change_plan(
        &mut self,
        old_plan: &Plan,
        plan: &Plan,
        blind: bool,
        patterns: &mut dyn PatternSource,
    ) {
        let old = &old_plan.functions;
        self.beats.set(plan.beats);
        self.load_matrices(old, plan, patterns);
        let new = &plan.functions;
        let same_kind = |id: &FunctionId| match (old.get(id), new.get(id)) {
            (Some(old), Some(new)) => old.goes_on_as(new),
            _ => false,
        };
        self.running.retain(same_kind);
        self.queue.retain(same_kind);
        self.runs.retain(|id, _| same_kind(id));
        self.windows.retain(|id, _| same_kind(id));
        let is_same = |id: &FunctionId| match (old.get(id), new.get(id)) {
            (Some(old), Some(new)) => old.kind == new.kind,
            _ => false,
        };
        self.script_mistakes.retain(|id, _| is_same(id));
        let is_changed = |id: &FunctionId| {
            old.get(id).and_then(Function::scene) != new.get(id).and_then(Function::scene)
        };
        if blind {
            let running = self.runs.iter().filter(|(_, run)| matches!(run.state, State::Scene));
            let changed: Vec<_> = running.map(|(&id, _)| id).filter(is_changed).collect();
            for id in changed {
                let values = self.scene_values(old, id).clone();
                let own = || old.get(&id)?.scene().map(|scene| &scene.followers);
                let followers = self.followers(id).or_else(own).cloned().unwrap_or_default();
                self.held.insert(id, values);
                self.held_followers.insert(id, followers);
            }
        }
        self.held.retain(|id, _| blind || !is_changed(id));
        // Another central colour does not end a step.
        let is_recoloured = |id: &FunctionId| {
            let scenes = [old, new].map(|all| all.get(id).and_then(Function::scene));
            let [Some(old), Some(new)] = scenes else { return false };
            let mut old = old.clone();
            plan.colours.paint(&mut old.values, &old.followers);
            old == *new
        };
        self.replaced.retain(|id, _| !is_changed(id) || is_recoloured(id));
        self.replaced_followers.retain(|id, _| self.replaced.contains_key(id));
        if !blind {
            let was = &old_plan.colours.now;
            let now = plan.colours.now.iter().filter(|(id, rgb)| was.get(id) != Some(rgb));
            self.paint(&plan.colours, &now.map(|(id, _)| *id).collect());
        }
        self.held.retain(|id, _| same_kind(id));

        let mut timelines = BTreeMap::new();
        for (&id, run) in &self.runs {
            if let (State::Timeline(_), FunctionKind::Timeline(timeline)) =
                (&run.state, &new[&id].kind)
            {
                timelines.insert(id, self.slots(new, timeline));
            }
        }
        let mut orphans = Vec::new();
        let mut ended = Vec::new();
        let mut orders = Vec::new();
        for (&id, run) in &mut self.runs {
            run.sources.retain(|source| match source {
                Source::User | Source::Widget(_) => true,
                Source::Function(parent) => same_kind(parent),
            });
            run.stop |= run.sources.is_empty();
            run.blend_from = run.blend_from.filter(same_kind);
            match &mut run.state {
                State::Idle | State::Scene | State::Matrix(_) | State::Audio(_) => {}
                State::Script(progress) => {
                    progress.started.retain(same_kind);
                    progress.waits_for =
                        progress.waits_for.filter(|awaited| same_kind(&awaited.function()));
                }
                State::JavaScript(progress) => progress.retain(same_kind),
                State::Timeline(progress) => {
                    let gone = progress.set(timelines.remove(&id).expect("made above"));
                    orphans.extend(gone.into_iter().map(|function| (function, id)));
                }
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
                    let last = steps.last_index;
                    let mut kept: Vec<(usize, usize)> = Vec::new();
                    let mut gone = Vec::new();
                    for step in std::mem::take(&mut steps.running) {
                        // Other steps may have come or gone before it, but the order stays.
                        let fits = |index: &usize| {
                            list.function(*index) == step.function
                                && kept
                                    .iter()
                                    .all(|(old, new)| index.cmp(new) == step.index.cmp(old))
                        };
                        let near = |index: &usize| index.abs_diff(step.index);
                        let Some(index) = (0..list.len()).filter(fits).min_by_key(near) else {
                            gone.push((step, kept.is_empty()));
                            continue;
                        };
                        kept.push((step.index, index));
                        let duration = run.overrides.or_step(&list, index).duration.unwrap_or(0);
                        steps.running.push(Step { index, duration, ..step });
                    }
                    let new = kept.iter().find(|(old, _)| last == Some(*old)).or(kept.first());
                    if let Some(&(_, index)) = new
                        && last != Some(index)
                    {
                        steps.last_index = Some(index);
                        self.events.push(RunEvent::Step(id, index));
                    }
                    ended.extend(gone.into_iter().map(|(step, was_first)| (id, step, was_first)));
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
        for (id, step, was_first) in ended {
            let State::Steps(mut steps) = std::mem::take(&mut self.run(id).state) else {
                unreachable!()
            };
            self.end_share(new, id, &mut steps, step, was_first);
            self.run(id).state = State::Steps(steps);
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
