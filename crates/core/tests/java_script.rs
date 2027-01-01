//! What the playback does for scripts in JavaScript. The scripts are lists of requests here, because this
//! crate cannot run JavaScript.

mod common;

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::*;
use qlcrs_core::ScriptRequest::*;
use qlcrs_core::*;

const TICK: Duration = Duration::from_millis(20);
const IT: FunctionId = FunctionId(1);
const LAMP: FunctionId = FunctionId(2);
const WHEEL: FunctionId = FunctionId(3);

type Answers = Arc<Mutex<Vec<ScriptAnswer>>>;

#[derive(Clone, Debug)]
struct Listed {
    requests: VecDeque<ScriptRequest>,
    /// Starts again at the end.
    repeats: bool,
    answers: Answers,
}

impl RunningScript for Listed {
    fn next(&mut self) -> ScriptRequest {
        let Some(request) = self.requests.pop_front() else { return End(None) };
        if self.repeats {
            self.requests.push_back(request.clone());
        }
        request
    }
    fn answer(&mut self, answer: ScriptAnswer) {
        self.answers.lock().unwrap().push(answer);
    }
}

#[derive(Debug)]
struct Source(Listed);

impl PatternSource for Source {
    fn script(&mut self, _source: &str) -> Option<Box<dyn Pattern>> {
        None
    }
    fn text(&mut self, _text: &MatrixText) -> Box<dyn Pattern> {
        unreachable!("no matrices here")
    }
    fn picture(&mut self, _picture: &MatrixPicture) -> Box<dyn Pattern> {
        unreachable!("no matrices here")
    }
    fn run(
        &mut self,
        _source: &str,
        _channels: BTreeMap<FixtureId, u32>,
    ) -> Option<Box<dyn RunningScript>> {
        Some(Box::new(self.0.clone()))
    }
    fn begin_tick(&mut self) {}
}

fn show(text: &str) -> History {
    let mut history = rig();
    let commands = vec![
        Command::PutFunction(IT, function(FunctionKind::Script(Script::java_script(text)))),
        Command::PutFunction(LAMP, scene(&[(PAR, 0, 90)])),
        Command::PutFunction(WHEEL, scene(&[(PAR, 2, 50)])),
    ];
    history.apply("test", "Script", commands).unwrap();
    history
}

fn listed(requests: &[ScriptRequest]) -> Listed {
    let requests = requests.iter().cloned().collect();
    Listed { requests, repeats: false, answers: Answers::default() }
}

fn playing(show: &History, script: Listed) -> Playback {
    let mut playback = Playback::default().with_patterns(Box::new(Source(script)));
    playback.set_plan(Plan::new(show.show()).into());
    playback.act(LiveAction::Start(IT));
    playback
}

/// The first channels of the lamp after each tick.
fn play(playback: &mut Playback, ticks: usize) -> Vec<[u8; 3]> {
    let mut tick = || playback.tick(TICK)[0][..3].try_into().unwrap();
    (0..ticks).map(|_| tick()).collect()
}

fn set(channel: u32, value: u8, fade_ms: u32) -> ScriptRequest {
    SetChannel { fixture: PAR, channel, value, fade_ms }
}

fn is_active(playback: &Playback, id: FunctionId) -> bool {
    playback.state().active.contains(&id)
}

#[test]
fn a_script_waits_and_fades() {
    let script = listed(&[set(0, 80, 0), Wait { ms: 60 }, set(0, 0, 80), Wait { ms: 100 }]);
    let mut playback = playing(&show(""), script);
    let dimmer = Vec::from_iter(play(&mut playback, 10).into_iter().map(|[dimmer, ..]| dimmer));
    assert_eq!(dimmer, [80, 80, 80, 60, 40, 20, 0, 0, 0, 0]);
    // From ScriptRunner::waitTime of QLC+ 5.4.0: whole ticks, rounded down.
    let script = listed(&[set(0, 80, 0), Wait { ms: 59 }, set(0, 0, 0), Wait { ms: 100 }]);
    let mut playback = playing(&show(""), script);
    assert_eq!(play(&mut playback, 3), [[80, 0, 7], [80, 0, 7], [0, 0, 7]]);
}

#[test]
fn only_functions_wait_for_functions() {
    // As in QLC+, the script itself goes on.
    let script = [
        Start(LAMP),
        WaitForStop(LAMP),
        Start(WHEEL),
        set(1, 7, 0),
        Wait { ms: 20 },
        set(1, 8, 0),
        Wait { ms: 2000 },
    ];
    let mut playback = playing(&show(""), listed(&script));
    assert_eq!(play(&mut playback, 3), [[90, 7, 7], [90, 8, 7], [90, 8, 7]]);
    playback.act(LiveAction::Stop(LAMP));
    assert_eq!(play(&mut playback, 3).last(), Some(&[0, 8, 50]));
}

#[test]
fn a_script_stays_until_its_last_command_is_done() {
    let script = listed(&[Start(LAMP), WaitForStop(LAMP), StopOnExit(false), Start(WHEEL)]);
    let mut playback = playing(&show(""), script);
    play(&mut playback, 5);
    assert!(is_active(&playback, IT));
    playback.act(LiveAction::Stop(LAMP));
    assert_eq!(play(&mut playback, 5).last(), Some(&[0, 0, 50]));
    assert!(!is_active(&playback, IT) && is_active(&playback, WHEEL));
}

#[test]
fn a_script_that_ends_leaves_the_light_on() {
    // From ScriptRunner::stop of QLC+ 5.4.0, which does nothing once the script has ended by itself.
    let mut playback = playing(&show(""), listed(&[Start(LAMP)]));
    assert_eq!(play(&mut playback, 5), [[90, 0, 7]; 5]);
    assert!(!is_active(&playback, IT) && is_active(&playback, LAMP));

    // One that somebody stops takes all with it.
    let mut playback = playing(&show(""), listed(&[Start(LAMP), Wait { ms: 1000 }]));
    play(&mut playback, 5);
    playback.act(LiveAction::Stop(IT));
    assert_eq!(play(&mut playback, 3).last(), Some(&[0, 0, 7]));

    // Channels need a script that can be stopped.
    let mut playback = playing(&show(""), listed(&[set(1, 200, 0)]));
    assert_eq!(play(&mut playback, 5), [[0, 200, 7]; 5]);
    playback.act(LiveAction::Stop(IT));
    assert_eq!(play(&mut playback, 2).last(), Some(&[0, 0, 7]));
}

#[test]
fn a_script_in_another_language_stops_the_one_that_runs() {
    let mut show = rig();
    let put = |script| vec![Command::PutFunction(IT, function(FunctionKind::Script(script)))];
    show.apply("test", "Old", put(Script::new("wait:40\nwait:40\nwait:40"))).unwrap();
    let mut playback = playing(&show, listed(&[]));
    play(&mut playback, 1);
    let calls = "Engine.isFunctionRunning(2);\n".repeat(3);
    show.apply("test", "New", put(Script::java_script(&calls))).unwrap();
    playback.set_plan(Plan::new(show.show()).into());
    play(&mut playback, 5);
    assert!(!is_active(&playback, IT));
}

#[test]
fn only_calls_name_functions() {
    let script = Script::java_script(
        "// Engine.startFunction(2)\n/* Engine.startFunction(3)\n */ let a = 'Engine.startFunction(4)';\n\
         let b = \"ä\\\"Engine.startFunction(5)\", c = `\nEngine.startFunction(6)`;\n\
         Engine.startFunction(7); Engine.systemCommand('run //x');",
    );
    assert_eq!(Vec::from_iter(script.functions()), [FunctionId(7)]);
    let run = Program { name: "run".into(), arguments: vec!["//x".into()] };
    assert_eq!(Vec::from_iter(script.programs()), [&run]);
}

#[test]
fn a_script_learns_about_the_show() {
    let script = listed(&[
        Start(LAMP),
        Start(FunctionId(99)),
        IsRunning(LAMP),
        Wait { ms: 40 },
        IsRunning(LAMP),
        Channel { universe: 0, channel: 0 },
        Channel { universe: 9, channel: 0 },
        set(9, 1, 0),
        SetAttribute(LAMP, FunctionAttribute::Level, 0.5),
        SetAttribute(LAMP, FunctionAttribute::Level, f64::NAN),
        Attribute(LAMP, FunctionAttribute::Level),
        Random(-3, -3),
        Random(5, 4),
        Wait { ms: 1000 },
    ]);
    let answers = script.answers.clone();
    let mut playback = playing(&show(""), script);
    assert_eq!(play(&mut playback, 4).last(), Some(&[45, 0, 7]));
    let answers = answers.lock().unwrap();
    let (yes, no) = (ScriptAnswer::Bool(true), ScriptAnswer::Bool(false));
    let number = ScriptAnswer::Number;
    // The scene starts once the script waits.
    assert_eq!(answers[..5], [yes, no, no, yes, yes]);
    assert_eq!(answers[5..12], [number(90.0), number(0.0), no, yes, no, number(0.5), number(-3.0)]);
    assert!([number(4.0), number(5.0)].contains(&answers[12]));
}

#[test]
fn a_script_that_never_waits_does_not_stop_the_show() {
    let script = Listed { repeats: true, ..listed(&[IsRunning(LAMP), Wait { ms: 0 }]) };
    let mut playback = playing(&show(""), script);
    playback.act(LiveAction::Start(LAMP));
    assert_eq!(play(&mut playback, 2), [[90, 0, 7]; 2]);
}

#[test]
fn a_script_starts_only_programs_that_its_text_shows() {
    let program = Program { name: "true".into(), arguments: Vec::new() };
    for (text, expected) in [
        ("Engine.systemCommand(name)", vec![(IT, program.clone())]),
        (r#"Engine["system" + "Command"](name)"#, vec![]),
    ] {
        let mut playback = playing(&show(text), listed(&[Run(program.clone())]));
        play(&mut playback, 1);
        assert_eq!(playback.take_programs(), expected, "{text}");
    }
}

#[test]
fn a_mistake_is_known_until_the_script_starts_again_or_changes() {
    let mut show = show("nothing()");
    let mistake = || listed(&[End(Some("no".into()))]);
    let mut playback = playing(&show, mistake());
    play(&mut playback, 3);
    assert_eq!(*playback.script_mistakes(), [(IT, "no".into())].into());
    assert!(!is_active(&playback, IT));
    let better = function(FunctionKind::Script(Script::java_script("")));
    show.apply("test", "Edit", vec![Command::PutFunction(IT, better)]).unwrap();
    playback.set_plan(Plan::new(show.show()).into());
    assert!(playback.script_mistakes().is_empty());
}

#[test]
fn a_script_starts_again_after_a_restart() {
    let show = show("");
    let script =
        listed(&[Start(LAMP), set(1, 5, 0), Wait { ms: 200 }, set(1, 6, 0), Wait { ms: 60 }]);
    let mut playback = playing(&show, script.clone());
    play(&mut playback, 12);
    let saved = serde_json::to_string(&playback.saved()).unwrap();
    let mut playback = Playback::default().with_patterns(Box::new(Source(script)));
    let plan = Arc::new(Plan::new(show.show()));
    assert!(playback.restore(plan, serde_json::from_str(&saved).unwrap(), TICK));
    assert_eq!(play(&mut playback, 1), [[90, 5, 7]]);
    // What it had started before belongs to it still.
    playback.act(LiveAction::Stop(IT));
    assert_eq!(play(&mut playback, 3).last(), Some(&[0, 0, 7]));
}

#[test]
fn a_script_sets_the_tempo() {
    let mut show = show("");
    let steps = [LAMP, WHEEL].map(|function| ChaserStep {
        function,
        speed: Speed { duration: 1000, ..Speed::default() },
        note: String::new(),
    });
    let timing = Timing { duration: SpeedSource::Step, ..Timing::default() };
    let chaser = FunctionKind::Chaser(Chaser { steps: steps.into(), timing });
    let chaser = Function { tempo: Tempo::Beats, ..function(chaser) };
    let id = FunctionId(4);
    show.apply(
        "test",
        "Chaser",
        vec![
            Command::PutFunction(id, chaser),
            Command::SetBeats(Beats { source: BeatSource::Internal, ..Beats::default() }),
        ],
    )
    .unwrap();
    // A beat is 100 ms.
    let mut playback = playing(&show, listed(&[Bpm(600), Start(id), Wait { ms: 5000 }]));
    let lit = play(&mut playback, 40).iter().filter(|values| values[0] == 90).count();
    assert!((15..25).contains(&lit), "{lit} of 40 ticks");
}
