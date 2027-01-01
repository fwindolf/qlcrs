mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use qlcrs_core::*;

const TICK: Duration = Duration::from_millis(20);
const RED: FunctionId = FunctionId(1);
const DIM: FunctionId = FunctionId(2);
const STEPS: FunctionId = FunctionId(3);

const DESK: WidgetId = WidgetId(0);
const DIAL: WidgetId = WidgetId(1);

fn steps(duration: u32) -> Function {
    let step = |function| ChaserStep { function, speed: Speed::default(), note: String::new() };
    let steps = Chaser { steps: vec![step(RED), step(DIM)], timing: Timing::default() };
    let speed = Speed { duration, ..Speed::default() };
    Function { speed, ..function(FunctionKind::Chaser(steps)) }
}

fn dial(tap: Trigger) -> SpeedDial {
    let function =
        DialFunction { function: STEPS, fade_in: None, fade_out: None, duration: Some(1000) };
    SpeedDial { time: 1000, functions: vec![function], tap, ..SpeedDial::default() }
}

/// A dial for a chaser of two scenes.
fn show(dial: SpeedDial) -> History {
    let mut history = rig();
    let commands = vec![
        Command::PutFunction(RED, scene(&[(PAR, 0, 200)])),
        Command::PutFunction(DIM, scene(&[(PAR, 0, 90)])),
        Command::PutFunction(STEPS, steps(1000)),
        Command::PutWidget(DESK, frame(None)),
        Command::PutWidget(DIAL, widget(Some(DESK), WidgetKind::SpeedDial(dial))),
    ];
    history.apply("test", "Show", commands).unwrap();
    history
}

fn plan(show: &History) -> Arc<Plan> {
    Arc::new(Plan::new(show.show()))
}

fn playing(show: &History) -> Playback {
    let mut playback = Playback::default();
    playback.set_plan(plan(show));
    playback
}

fn time(playback: &Playback) -> u32 {
    match &playback.desk()[&DIAL] {
        WidgetState::SpeedDial { time, .. } => *time,
        other => panic!("{other:?}"),
    }
}

fn run(playback: &mut Playback, ticks: usize) -> Vec<u8> {
    (0..ticks).map(|_| playback.tick(TICK)[0][0]).collect()
}

/// Taps after so many milliseconds each, and returns the time after the last one.
fn tapped(pauses: &[i64]) -> u32 {
    let mut playback = playing(&show(dial(Trigger::default())));
    let (mut now, mut ticks) = (0, 0);
    for pause in std::iter::once(&0).chain(pauses) {
        now += pause;
        run(&mut playback, (now / 20 - ticks) as usize);
        ticks = now / 20;
        playback.operate_at(None, DeskAction::Dial(DIAL, DialAction::Tap), now % 20);
    }
    time(&playback)
}

#[test]
fn taps_are_more_precise_than_ticks() {
    assert_eq!(tapped(&[487]), 487);
    assert_eq!(tapped(&[1733]), 1733);
}

#[test]
fn several_taps_are_averaged() {
    assert_eq!(tapped(&[500, 520, 480, 500]), 500);
    assert_eq!(tapped(&[500, 500, 1000, 500]), 500, "a missed tap");
    assert_eq!(tapped(&[500, 500, 1600]), 1600, "a new tempo");
    assert_eq!(tapped(&[500, 31_000]), 500, "a new start");
    assert_eq!(tapped(&[500, 31_000, 700]), 700);
}

#[test]
fn two_taps_at_once_do_no_harm() {
    assert_eq!(tapped(&[0]), 0);
    assert_eq!(tapped(&[0, 0, 0]), 0);
}

#[test]
fn an_edited_speed_wins_over_the_dial() {
    let mut show = show(dial(Trigger::default()));
    let mut playback = playing(&show);
    playback.operate(DeskAction::Dial(DIAL, DialAction::Time(40)));
    playback.act(LiveAction::Start(STEPS));
    assert_eq!(run(&mut playback, 6), [200, 200, 90, 90, 200, 200]);

    show.apply("test", "Colour", vec![Command::PutFunction(DIM, scene(&[(PAR, 0, 80)]))]).unwrap();
    playback.set_plan(plan(&show));
    assert_eq!(run(&mut playback, 4), [80, 80, 200, 200], "another edit keeps the dial");

    show.apply("test", "Speed", vec![Command::PutFunction(STEPS, steps(80))]).unwrap();
    playback.set_plan(plan(&show));
    run(&mut playback, 4);
    let values = run(&mut playback, 8);
    let first = values.iter().position(|value| *value != values[0]).unwrap();
    assert!(values[first..].iter().take(4).all(|value| *value == values[first]), "{values:?}");
}

#[test]
fn a_restart_keeps_the_speed() {
    let show = show(dial(Trigger::default()));
    let mut playback = playing(&show);
    playback.operate(DeskAction::Dial(DIAL, DialAction::Time(60)));
    playback.operate(DeskAction::Dial(DIAL, DialAction::Double));
    playback.act(LiveAction::Start(STEPS));
    run(&mut playback, 3);
    let file = serde_json::to_string(&playback.saved()).unwrap();
    let mut restored = Playback::default();
    assert!(restored.restore(plan(&show), serde_json::from_str(&file).unwrap(), Duration::ZERO));
    assert_eq!(restored.desk(), playback.desk());
    assert_eq!(run(&mut restored, 30), run(&mut playback, 30));

    // The show was edited, so its functions start again.
    let mut restored = playing(&show);
    restored.restore_desk(false, playback.desk());
    assert_eq!(restored.desk(), playback.desk());
    restored.act(LiveAction::Start(STEPS));
    assert_eq!(run(&mut restored, 7), [200, 200, 200, 200, 200, 200, 90]);
}

#[test]
fn a_restart_keeps_the_time_of_the_show_if_it_was_applied() {
    let show = show(SpeedDial { time: 40, ..dial(Trigger::default()) });
    for (action, expected) in [(None, 200), (Some(DialAction::Apply), 90)] {
        let mut playback = playing(&show);
        if let Some(action) = action {
            playback.operate(DeskAction::Dial(DIAL, action));
        }
        let mut restored = playing(&show);
        restored.restore_desk(false, playback.desk());
        restored.act(LiveAction::Start(STEPS));
        assert_eq!(run(&mut restored, 3)[2], expected, "{action:?}");
    }
}

#[test]
fn an_endless_dial_can_get_a_time() {
    let endless = DialPreset { name: "∞".into(), time: FOREVER, trigger: Trigger::default() };
    let presets = vec![endless];
    let mut playback =
        playing(&show(SpeedDial { time: FOREVER, presets, ..dial(Trigger::default()) }));
    playback.operate(DeskAction::Dial(DIAL, DialAction::Preset(0)));
    assert_eq!(time(&playback), 0);
}

#[test]
fn a_control_only_does_the_first_thing_that_it_is_for() {
    let pad = || Trigger {
        control: Some(Control { universe: 0, channel: 5, feedback: Feedback::default() }),
        key: Some("P".into()),
    };
    let preset = DialPreset { name: "Fast".into(), time: 250, trigger: pad() };
    let show = show(SpeedDial { presets: vec![preset], ..dial(pad()) });
    let mut playback = playing(&show);
    for value in [127, 0] {
        playback.operate(DeskAction::Input { universe: 0, channel: 5, value });
        assert_eq!(time(&playback), 1000, "it only taps");
    }
    playback.operate(DeskAction::Key { key: "P".into(), down: true, page: None });
    assert_eq!(time(&playback), 250, "a key does everything");
}

/// The values of a function on the second par that a dial makes four times as slow after a while.
fn slowed(kind: FunctionKind, ticks: usize, time: u32) -> Vec<u8> {
    let mut show = show(dial(Trigger::default()));
    let speed = Speed { duration: 1000, ..Speed::default() };
    let it = Function { speed, ..function(kind) };
    show.apply("test", "It", vec![Command::PutFunction(STEPS, it)]).unwrap();
    let mut playback = playing(&show);
    playback.act(LiveAction::Start(STEPS));
    let dimmer = |playback: &mut Playback| playback.tick(TICK)[0][10];
    let mut values: Vec<_> = (0..ticks).map(|_| dimmer(&mut playback)).collect();
    playback.operate(DeskAction::Dial(DIAL, DialAction::Time(time)));
    values.extend((0..20).map(|_| dimmer(&mut playback)));
    values
}

fn wave(spread: Spread) -> FunctionKind {
    let entry = |fixture| EfxFixture {
        fixture,
        head: 0,
        drives: Drives::Dimmer,
        backward: false,
        start_offset: 0,
    };
    FunctionKind::Efx(Efx {
        fixtures: [PAR, PAR, PAR_2].map(entry).into(),
        spread,
        ..Efx::default()
    })
}

#[test]
fn an_effect_goes_on_from_the_same_point() {
    for spread in [Spread::Parallel, Spread::Serial] {
        for ticks in [10, 30, 45, 60] {
            for time in [4000, FOREVER] {
                let values = slowed(wave(spread), ticks, time);
                let jumps = values[ticks - 1..].windows(2).map(|pair| pair[0].abs_diff(pair[1]));
                // Like in QLC+, fixtures that still wait for their turn start at once.
                let is_waiting = spread == Spread::Serial && ticks < 60;
                let jump = jumps.max().unwrap();
                assert!(jump <= 17 || is_waiting, "{spread:?} {ticks} {time}: {values:?}");
            }
        }
    }
}

#[test]
fn the_tap_button_blinks_in_the_beat() {
    let signal = |value| Signal { value, variant: None };
    let feedback = Feedback { off: signal(0), on: signal(127), elsewhere: signal(0) };
    let control = Some(Control { universe: 0, channel: 5, feedback });
    let mut playback = playing(&show(dial(Trigger { control, key: None })));
    playback.operate(DeskAction::Dial(DIAL, DialAction::Time(600)));
    playback.take_lights();
    let mut changes = Vec::new();
    for tick in 1..=100 {
        playback.tick(TICK);
        changes.extend(playback.take_lights().iter().map(|light| (tick, light.signal.value)));
    }
    assert_eq!(changes, [(30, 255), (40, 0), (60, 255), (70, 0), (90, 255), (100, 0)]);
}

/// A fader that moved without the show, as while somebody looks for a control, comes back before it counts.
#[test]
fn a_fader_that_was_away_does_not_jump() {
    let fader = Control { universe: 0, channel: 4, feedback: Feedback::default() };
    let fader = Trigger { control: Some(fader), key: None };
    let mut playback =
        playing(&show(SpeedDial { fader, range: (0, 5000), ..dial(Trigger::default()) }));
    let input = |playback: &mut Playback, channel, value| {
        playback.operate(DeskAction::Input { universe: 0, channel, value });
    };
    input(&mut playback, 4, 200);
    let before = playback.desk().clone();
    playback.keep_out(0, 4, 90);
    input(&mut playback, 4, 95);
    assert_eq!(*playback.desk(), before);
    input(&mut playback, 4, 210);
    assert_ne!(*playback.desk(), before);
}
