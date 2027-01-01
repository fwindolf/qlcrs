mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use qlcrs_core::*;

const LOOK: FunctionId = FunctionId(1);
const DESK: WidgetId = WidgetId(0);
const CLOCK: WidgetId = WidgetId(1);
const EVENING: u32 = 18 * 3600;
const DAY: u32 = 24 * 3600;
const MONDAY: u8 = 0;

fn control(channel: u32) -> Trigger {
    let control = Control { universe: 0, channel, feedback: Feedback::default() };
    Trigger { control: Some(control), key: None }
}

fn clock(kind: ClockKind, entries: Vec<ClockEntry>) -> Clock {
    Clock { kind, enabled: true, entries, play: control(1), reset: control(2) }
}

fn entry() -> ClockEntry {
    ClockEntry { function: LOOK, start: EVENING, stop: None, days: [false; 7], repeats: false }
}

fn show(clock: Clock) -> History {
    let mut history = rig();
    let commands = vec![
        Command::PutFunction(LOOK, scene(&[(PAR, 0, 200)])),
        Command::PutWidget(DESK, frame(None)),
        put(clock),
    ];
    history.apply("test", "Show", commands).unwrap();
    history
}

fn put(clock: Clock) -> Command {
    Command::PutWidget(CLOCK, widget(Some(DESK), WidgetKind::Clock(clock)))
}

fn update(playback: &mut Playback, show: &History) {
    playback.set_plan(Arc::new(Plan::new(show.show())));
}

fn playing(show: &History) -> Playback {
    let mut playback = Playback::default();
    update(&mut playback, show);
    playback.act(LiveAction::Operate(true));
    playback
}

fn planned(entry: ClockEntry) -> Playback {
    playing(&show(clock(ClockKind::TimeOfDay, vec![entry])))
}

/// Whether the function is on at that time.
fn at(playback: &mut Playback, seconds: u32, weekday: u8) -> bool {
    playback.set_time(DayTime { seconds, weekday });
    playback.tick(Duration::from_millis(20));
    playback.tick(Duration::from_millis(20))[0][0] > 0
}

fn pass(playback: &mut Playback, seconds: u64) -> ClockState {
    playback.tick(Duration::from_secs(seconds));
    state(playback)
}

fn runs(playback: &Playback) -> bool {
    playback.state().active.contains(&LOOK)
}

fn state(playback: &Playback) -> ClockState {
    match playback.desk()[&CLOCK].clone() {
        WidgetState::Clock(state) => state,
        other => panic!("{other:?}"),
    }
}

fn act(playback: &mut Playback, action: ClockAction) {
    playback.operate(DeskAction::Clock(CLOCK, action));
}

fn lights(playback: &mut Playback) -> Vec<(u32, u8)> {
    playback.take_lights().iter().map(|light| (light.channel, light.signal.value)).collect()
}

#[test]
fn a_stopwatch_runs_and_pauses() {
    let mut playback = playing(&show(clock(ClockKind::Stopwatch, vec![])));
    assert_eq!(pass(&mut playback, 5).seconds, 0);
    act(&mut playback, ClockAction::Toggle);
    assert_eq!(pass(&mut playback, 5), ClockState { seconds: 5, running: true, enabled: true });
    act(&mut playback, ClockAction::Reset);
    assert_eq!(pass(&mut playback, 2).seconds, 2, "a reset does not stop it");
    act(&mut playback, ClockAction::Toggle);
    assert_eq!(pass(&mut playback, 5).seconds, 2);
}

#[test]
fn it_stands_still_while_the_show_is_designed() {
    let mut playback = playing(&show(clock(ClockKind::Stopwatch, vec![])));
    act(&mut playback, ClockAction::Toggle);
    playback.act(LiveAction::Operate(false));
    assert_eq!(pass(&mut playback, 5).seconds, 0);
}

#[test]
fn a_countdown_starts_its_functions_once_at_the_end() {
    let mut playback = playing(&show(clock(ClockKind::Countdown(3), vec![entry()])));
    assert_eq!(state(&playback).seconds, 3);
    act(&mut playback, ClockAction::Toggle);
    assert_eq!(pass(&mut playback, 2).seconds, 1);
    assert!(!runs(&playback));
    assert_eq!(pass(&mut playback, 2).seconds, 0);
    playback.tick(Duration::from_millis(20));
    assert!(runs(&playback));
    playback.act(LiveAction::Stop(LOOK));
    pass(&mut playback, 1);
    pass(&mut playback, 1);
    assert!(!runs(&playback));
}

#[test]
fn controls_and_their_lights() {
    let mut playback = playing(&show(clock(ClockKind::Stopwatch, vec![])));
    let press = |playback: &mut Playback, channel, value| {
        playback.operate(DeskAction::Input { universe: 0, channel, value });
    };
    assert_eq!(lights(&mut playback), [(1, 0), (2, 255)]);
    press(&mut playback, 1, 100);
    press(&mut playback, 1, 127);
    assert!(state(&playback).running, "a fader that goes on is no second press");
    pass(&mut playback, 1);
    assert_eq!(lights(&mut playback), [(1, 255), (2, 0)]);
    press(&mut playback, 2, 127);
    assert_eq!(state(&playback).seconds, 0);
    press(&mut playback, 1, 0);
    press(&mut playback, 1, 127);
    assert!(!state(&playback).running);
}

#[test]
fn starts_a_function_at_its_time_every_day() {
    let mut playback = planned(entry());
    assert!(!at(&mut playback, EVENING + 1, MONDAY), "opened too late");
    assert!(!at(&mut playback, EVENING - 1, MONDAY + 1));
    // A second can be left out.
    assert!(at(&mut playback, EVENING + 1, MONDAY + 1));
    playback.act(LiveAction::Stop(LOOK));
    assert!(!at(&mut playback, EVENING + 2, MONDAY + 1));
    assert!(!at(&mut playback, EVENING - 1, MONDAY + 2));
    assert!(!at(&mut playback, EVENING + 3600, MONDAY + 2), "the computer slept");
}

#[test]
fn starts_a_function_at_midnight() {
    let mut playback = planned(ClockEntry { start: 0, ..entry() });
    assert!(!at(&mut playback, DAY - 1, MONDAY));
    assert!(at(&mut playback, 0, MONDAY + 1));
}

#[test]
fn midnight_is_no_end() {
    let mut playback = planned(ClockEntry { stop: Some(0), ..entry() });
    assert!(!at(&mut playback, EVENING - 1, MONDAY));
    assert!(at(&mut playback, EVENING, MONDAY));
    assert!(at(&mut playback, 0, MONDAY + 1));
}

#[test]
fn a_function_with_an_end_also_starts_late() {
    let stop = Some(EVENING + 100);
    let days = [true, false, false, false, false, false, false];
    let mut playback = planned(ClockEntry { stop, days, ..entry() });
    assert!(!at(&mut playback, EVENING + 40, MONDAY + 1), "not on this day");
    assert!(at(&mut playback, EVENING + 50, MONDAY));
    playback.act(LiveAction::Stop(LOOK));
    assert!(!at(&mut playback, EVENING + 51, MONDAY), "stopped by hand, it stays off");
    assert!(!at(&mut playback, EVENING + 100, MONDAY));
    assert!(at(&mut playback, EVENING, MONDAY), "a week later");
}

#[test]
fn repeats_until_the_end() {
    let mut playback = planned(ClockEntry { stop: Some(EVENING + 100), repeats: true, ..entry() });
    assert!(at(&mut playback, EVENING, MONDAY));
    playback.act(LiveAction::Stop(LOOK));
    playback.tick(Duration::from_millis(20));
    assert!(at(&mut playback, EVENING + 1, MONDAY));
    assert!(!at(&mut playback, EVENING + 100, MONDAY));
}

#[test]
fn turning_the_plan_off_stops_only_what_it_started() {
    let plan = ClockEntry { stop: Some(EVENING + 100), ..entry() };
    let mut playback = planned(plan);
    assert!(at(&mut playback, EVENING, MONDAY));
    act(&mut playback, ClockAction::Toggle);
    assert!(!at(&mut playback, EVENING + 1, MONDAY));
    playback.act(LiveAction::Start(LOOK));
    act(&mut playback, ClockAction::Toggle);
    assert!(at(&mut playback, EVENING + 2, MONDAY));
    act(&mut playback, ClockAction::Toggle);
    assert!(at(&mut playback, EVENING + 3, MONDAY));
}

#[test]
fn edits_keep_what_they_do_not_change() {
    let plan = ClockEntry { stop: Some(EVENING + 100), ..entry() };
    let mut show = show(clock(ClockKind::TimeOfDay, vec![plan]));
    let mut playback = playing(&show);
    assert!(at(&mut playback, EVENING, MONDAY));
    show.apply("test", "Add", vec![put(clock(ClockKind::TimeOfDay, vec![entry(), plan]))]).unwrap();
    update(&mut playback, &show);
    assert!(at(&mut playback, EVENING + 1, MONDAY));
    show.apply("test", "Remove", vec![put(clock(ClockKind::TimeOfDay, vec![entry()]))]).unwrap();
    update(&mut playback, &show);
    assert!(!at(&mut playback, EVENING + 2, MONDAY));

    show.apply("test", "Count", vec![put(clock(ClockKind::Countdown(9), vec![]))]).unwrap();
    update(&mut playback, &show);
    assert_eq!(state(&playback).seconds, 9);
    show.apply("test", "Delete", vec![Command::RemoveFunction(LOOK)]).unwrap();
}

#[test]
fn moving_the_end_of_a_running_function_leaves_it_on() {
    let until = |stop| ClockEntry { stop: Some(EVENING + stop), ..entry() };
    let mut show = show(clock(ClockKind::TimeOfDay, vec![until(100)]));
    let mut playback = playing(&show);
    assert!(at(&mut playback, EVENING, MONDAY));
    let edit = vec![put(clock(ClockKind::TimeOfDay, vec![until(200)]))];
    show.apply("test", "Move", edit).unwrap();
    update(&mut playback, &show);
    playback.tick(Duration::from_millis(20));
    assert!(runs(&playback));
    assert!(at(&mut playback, EVENING + 150, MONDAY));
    assert!(!at(&mut playback, EVENING + 200, MONDAY));
}

#[test]
fn a_function_started_by_hand_belongs_to_the_user() {
    let mut playback = planned(entry());
    at(&mut playback, EVENING - 1, MONDAY);
    assert!(at(&mut playback, EVENING, MONDAY));
    playback.act(LiveAction::Stop(LOOK));
    at(&mut playback, EVENING + 1, MONDAY);
    playback.act(LiveAction::Start(LOOK));
    act(&mut playback, ClockAction::Toggle);
    assert!(at(&mut playback, EVENING + 2, MONDAY));
}

#[test]
fn a_planned_function_ends_after_a_restart_in_between() {
    let show = show(clock(
        ClockKind::TimeOfDay,
        vec![ClockEntry { stop: Some(EVENING + 100), ..entry() }],
    ));
    let mut before = playing(&show);
    assert!(at(&mut before, EVENING, MONDAY));
    let mut playback = Playback::default();
    update(&mut playback, &show);
    playback.restore_desk(true, before.desk());
    playback.act(LiveAction::Start(LOOK));
    assert!(at(&mut playback, EVENING + 50, MONDAY));
    assert!(!at(&mut playback, EVENING + 100, MONDAY));
}

#[test]
fn starts_a_function_after_a_jump_to_summer_time() {
    let mut playback = planned(ClockEntry { start: 3 * 3600, ..entry() });
    assert!(!at(&mut playback, 2 * 3600 - 1, MONDAY));
    assert!(at(&mut playback, 3 * 3600, MONDAY));
}

#[test]
fn a_step_back_of_the_clock_starts_nothing_again() {
    let mut playback = planned(entry());
    at(&mut playback, EVENING - 1, MONDAY);
    assert!(at(&mut playback, EVENING + 5, MONDAY));
    playback.act(LiveAction::Stop(LOOK));
    assert!(!at(&mut playback, EVENING + 4, MONDAY));
}

#[test]
fn a_function_that_runs_already_stays_with_the_user() {
    let mut playback = planned(entry());
    playback.act(LiveAction::Start(LOOK));
    at(&mut playback, EVENING - 1, MONDAY);
    at(&mut playback, EVENING, MONDAY);
    act(&mut playback, ClockAction::Toggle);
    assert!(at(&mut playback, EVENING + 1, MONDAY));
}

#[test]
fn refuses_a_time_that_no_day_has() {
    let mut show = show(clock(ClockKind::TimeOfDay, vec![]));
    let late = ClockEntry { start: DAY, ..entry() };
    let edit = vec![put(clock(ClockKind::TimeOfDay, vec![late]))];
    assert!(show.apply("test", "Late", edit).is_err());
}
