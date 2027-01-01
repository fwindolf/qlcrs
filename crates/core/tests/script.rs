mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use qlcrs_core::*;

const TICK: Duration = Duration::from_millis(20);
const ONE: FunctionId = FunctionId(1);
const OTHER: FunctionId = FunctionId(2);

fn show(scripts: [&str; 2]) -> History {
    let mut history = rig();
    let put =
        |(id, text)| Command::PutFunction(id, function(FunctionKind::Script(Script::new(text))));
    let commands = [ONE, OTHER].into_iter().zip(scripts).map(put).collect();
    history.apply("test", "Scripts", commands).unwrap();
    history
}

fn playing(show: &History) -> Playback {
    let mut playback = Playback::default();
    playback.set_plan(Plan::new(show.show()).into());
    playback.act(LiveAction::Start(ONE));
    playback
}

fn dimmer(playback: &mut Playback) -> u8 {
    playback.tick(TICK)[0][0]
}

/// Goes through a file, like after a crash.
fn restarted(playback: &Playback, show: &History, later: Duration) -> Playback {
    let saved = serde_json::to_string(&playback.saved()).unwrap();
    let mut playback = Playback::default();
    let plan = Arc::new(Plan::new(show.show()));
    assert!(playback.restore(plan, serde_json::from_str(&saved).unwrap(), later));
    playback
}

#[test]
fn scripts_that_start_each_other_do_not_stop_the_show() {
    // QLC+ never gets to the end of the tick.
    let mut playback = playing(&show(["startfunction:2", "startfunction:1"]));
    for _ in 0..3 {
        playback.tick(TICK);
    }
    playback.act(LiveAction::StopAll { fade_out: 0 });
    playback.tick(TICK);
    playback.tick(TICK);
    assert!(playback.state().active.is_empty());
}

#[test]
fn a_script_without_its_functions_goes_on() {
    let text = "startfunction:9\nwaitfunctionstart:9\nwaitfunctionstop:9\nsetfixture:9 val:1\n\
                setfixture:1 ch:99 val:1\nsetfixture:1 ch:0 val:80\nwait:1s";
    assert_eq!(dimmer(&mut playing(&show([text, ""]))), 80);
}

#[test]
fn a_script_stops_to_wait_for_a_function_that_is_removed() {
    let text = "startfunction:2\nwaitfunctionstop:2\nsetfixture:1 ch:0 val:80\nwait:1s";
    let mut show = show([text, "wait:1h"]);
    let mut playback = playing(&show);
    assert_eq!((dimmer(&mut playback), dimmer(&mut playback)), (0, 0));
    show.apply("test", "Remove", vec![Command::RemoveFunction(OTHER)]).unwrap();
    playback.set_plan(Plan::new(show.show()).into());
    assert_eq!(dimmer(&mut playback), 80);
}

#[test]
fn a_script_goes_on_after_a_restart() {
    let text = "setfixture:1 ch:0 val:80\nwait:100\nsystemcommand:early\nsetfixture:1 ch:0 val:40\n\
                wait:100\nsystemcommand:late\nwait:1s";
    let show = show([text, ""]);
    let mut playback = playing(&show);
    assert_eq!(dimmer(&mut playback), 80);
    // The program may have started before the crash, so it does not start again.
    let mut restarted = restarted(&playback, &show, 6 * TICK);
    assert!(restarted.take_programs().is_empty());
    assert_eq!(dimmer(&mut restarted), 40);
    for _ in 0..6 {
        restarted.tick(TICK);
    }
    let late = Program { name: "late".into(), arguments: Vec::new() };
    assert_eq!(restarted.take_programs(), [(ONE, late)]);
}

#[test]
fn a_script_lets_go_of_a_function_that_somebody_stopped() {
    // From the reference program with QLC+ 4.14.3.
    let mut show = show(["startfunction:2\nlabel:loop\nwait:100\njump:loop", ""]);
    let commands = vec![Command::PutFunction(OTHER, scene(&[(PAR, 0, 90)]))];
    show.apply("test", "Scene", commands).unwrap();
    let mut playback = playing(&show);
    let mut lit = Vec::new();
    for tick in 0..80 {
        match tick {
            10 | 79 => playback.act(LiveAction::Stop(OTHER)),
            40 => playback.act(LiveAction::Start(OTHER)),
            60 => playback.act(LiveAction::Stop(ONE)),
            _ => {}
        }
        lit.push(dimmer(&mut playback) == 90);
    }
    let expected = Vec::from_iter((0..80).map(|tick| matches!(tick, 0..10 | 40..79)));
    assert_eq!(lit, expected);
}

#[test]
fn nothing_new_gets_a_number_that_a_script_names() {
    let text = "startfunction:300\nsetfixture:40 ch:0 val:1\nstopfunction:4294967295";
    let show = show([text, ""]);
    assert_eq!(show.show().next_function_id(), FunctionId(301));
    assert_eq!(show.show().next_fixture_id(), FixtureId(41));
}
