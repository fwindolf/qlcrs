mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use qlcrs_core::*;

const LOOK: FunctionId = FunctionId(1);
const STEPS: FunctionId = FunctionId(2);
const DESK: WidgetId = WidgetId(0);
const EAR: WidgetId = WidgetId(1);
const OTHER: WidgetId = WidgetId(2);
const ID: ListenerId = ListenerId::Widget(EAR);

fn trigger(channel: u32, key: Option<&str>) -> Trigger {
    let control = Control { universe: 0, channel, feedback: Feedback::default() };
    Trigger { control: Some(control), key: key.map(Into::into) }
}

/// Triggers whose first band drives something.
fn ear(divisor: u16, drives: BarDrives) -> AudioTriggers {
    let bar = AudioBar { name: "Bass".into(), low: 50, high: 200, divisor, drives };
    AudioTriggers {
        bands: 2,
        toggle: trigger(1, Some("E")),
        volume: trigger(2, None),
        bars: [(1, bar)].into(),
        ..AudioTriggers::default()
    }
}

fn put(triggers: AudioTriggers) -> Command {
    Command::PutWidget(EAR, widget(Some(DESK), WidgetKind::AudioTriggers(triggers)))
}

fn show(triggers: AudioTriggers, more: Vec<Command>) -> History {
    let mut history = rig();
    let commands = vec![
        Command::PutFunction(LOOK, scene(&[(PAR, 0, 200)])),
        Command::PutWidget(DESK, frame(None)),
    ];
    history.apply("test", "Show", commands).unwrap();
    history.apply("test", "More", more).unwrap();
    history.apply("test", "Triggers", vec![put(triggers)]).unwrap();
    history
}

/// The console is in use, but nothing is on.
fn quiet(show: &History) -> Playback {
    let mut playback = Playback::default();
    update(&mut playback, show);
    playback.act(LiveAction::Operate(true));
    playback
}

fn listening(show: &History) -> Playback {
    let mut playback = quiet(show);
    playback.operate(DeskAction::Enable(EAR, true));
    playback
}

fn update(playback: &mut Playback, show: &History) {
    playback.set_plan(Arc::new(Plan::new(show.show())));
}

/// The first band is that loud.
fn hear(playback: &mut Playback, value: u8) {
    playback.hear(ID, Levels { volume: value, bands: vec![value, 0] });
}

fn input(playback: &mut Playback, channel: u32, value: u8) {
    playback.operate(DeskAction::Input { universe: 0, channel, value });
}

fn tick(playback: &mut Playback) -> [u8; UNIVERSE_SIZE] {
    playback.tick(Duration::from_millis(20))[0]
}

fn runs(playback: &Playback) -> bool {
    playback.state().active.contains(&LOOK)
}

fn state(playback: &Playback) -> (bool, u8) {
    match playback.desk()[&EAR].clone() {
        WidgetState::AudioTriggers(state) => (state.enabled, state.volume),
        other => panic!("{other:?}"),
    }
}

#[test]
fn it_listens_only_while_it_is_on() {
    let mut playback = quiet(&show(ear(1, BarDrives::Function(Some(LOOK))), vec![]));
    assert_eq!(playback.listeners(), []);
    hear(&mut playback, 255);
    assert!(!runs(&playback));

    playback.operate(DeskAction::Enable(EAR, true));
    let listener = Listener { bands: 2, scale: BandScale::Linear, volume: 1.0 };
    assert_eq!(playback.listeners(), [(ID, listener)]);
    playback.operate(DeskAction::Move(EAR, 50));
    assert_eq!(playback.listeners(), [(ID, Listener { volume: 0.5, ..listener })]);

    playback.operate(DeskAction::Enable(DESK, false));
    assert_eq!(playback.listeners(), []);
    playback.operate(DeskAction::Enable(DESK, true));
    playback.act(LiveAction::Operate(false));
    playback.operate(DeskAction::Enable(EAR, true));
    assert_eq!((playback.listeners(), state(&playback)), (vec![], (false, 50)));
}

#[test]
fn clients_see_the_levels() {
    let mut playback = listening(&show(ear(1, BarDrives::Function(None)), vec![]));
    playback.take_levels();
    hear(&mut playback, 70);
    let levels = Levels { volume: 70, bands: vec![70, 0] };
    assert_eq!(playback.take_levels(), [(EAR, levels)].into());
    assert!(playback.take_levels().is_empty());
    // From before an edit.
    playback.hear(ID, Levels { volume: 1, bands: vec![1; 5] });
    assert!(playback.take_levels().is_empty());
    playback.operate(DeskAction::Enable(EAR, false));
    assert_eq!(playback.take_levels(), [(EAR, Levels::default())].into());
}

#[test]
fn a_function_runs_from_loud_to_quiet() {
    let mut playback = listening(&show(ear(1, BarDrives::Function(Some(LOOK))), vec![]));
    for (value, expected) in [(199, false), (200, true), (50, true), (49, false), (100, false)] {
        hear(&mut playback, value);
        assert_eq!(runs(&playback), expected, "{value}");
    }
    // It is not the function of the bar when somebody else started it.
    playback.act(LiveAction::Start(LOOK));
    hear(&mut playback, 255);
    hear(&mut playback, 0);
    assert!(runs(&playback));
}

#[test]
fn a_bar_stops_its_function_after_an_edit_and_a_pause() {
    let mut history = show(ear(1, BarDrives::Function(Some(LOOK))), vec![]);
    let mut playback = listening(&history);
    hear(&mut playback, 255);
    let mut other = ear(1, BarDrives::Function(Some(LOOK)));
    other.bars.get_mut(&1).unwrap().low = 60;
    history.apply("test", "Threshold", vec![put(other)]).unwrap();
    update(&mut playback, &history);
    playback.operate(DeskAction::Enable(EAR, false));
    playback.operate(DeskAction::Enable(EAR, true));
    assert!(runs(&playback));
    hear(&mut playback, 0);
    assert!(!runs(&playback));
}

#[test]
fn what_somebody_else_wants_stays_on() {
    let members = function(FunctionKind::Collection(vec![LOOK]));
    let more = vec![
        Command::PutFunction(STEPS, members),
        Command::PutWidget(OTHER, button(DESK, Some(LOOK))),
    ];
    let mut playback = listening(&show(ear(1, BarDrives::Function(Some(LOOK))), more));
    hear(&mut playback, 255);
    tick(&mut playback);
    playback.act(LiveAction::Start(STEPS));
    tick(&mut playback);
    hear(&mut playback, 0);
    assert_eq!(tick(&mut playback)[0], 200, "the collection needs it");
    playback.act(LiveAction::Stop(STEPS));
    tick(&mut playback);
    assert!(!runs(&playback));

    hear(&mut playback, 255);
    tick(&mut playback);
    playback.operate(DeskAction::Press(OTHER));
    hear(&mut playback, 0);
    tick(&mut playback);
    assert!(runs(&playback), "the user wants to keep it");
}

#[test]
fn levels_are_new_after_its_frame_was_off() {
    let mut playback = listening(&show(ear(1, BarDrives::Channels(vec![(PAR, 0)])), vec![]));
    hear(&mut playback, 230);
    tick(&mut playback);
    assert_eq!(playback.levels()[&EAR].volume, 230);
    for on in [false, true] {
        playback.operate(DeskAction::Enable(DESK, on));
        assert_eq!(tick(&mut playback)[0], 0);
    }
    assert_eq!(playback.take_levels()[&EAR], Levels::default());
}

#[test]
fn a_button_is_pressed_and_pressed_again() {
    let more = vec![Command::PutWidget(OTHER, button(DESK, Some(LOOK)))];
    let mut playback = listening(&show(ear(1, BarDrives::Widget(Some(OTHER))), more));
    for (value, expected) in [(200, true), (255, true), (50, true), (49, false), (0, false)] {
        hear(&mut playback, value);
        assert_eq!(runs(&playback), expected, "{value}");
    }
}

#[test]
fn a_flash_lasts_as_long_as_it_is_loud() {
    let flash =
        ButtonAction::Flash { function: Some(LOOK), level: None, force: false, on_top: false };
    let more = vec![Command::PutWidget(OTHER, button_for(DESK, flash, Trigger::default()))];
    let mut playback = listening(&show(ear(1, BarDrives::Widget(Some(OTHER))), more));
    hear(&mut playback, 200);
    assert_eq!(tick(&mut playback)[0], 200);
    hear(&mut playback, 10);
    assert_eq!(tick(&mut playback)[0], 0);
}

#[test]
fn a_slider_follows() {
    let more = vec![Command::PutWidget(OTHER, slider(DESK, &[(PAR, 0)]))];
    let mut playback = listening(&show(ear(1, BarDrives::Widget(Some(OTHER))), more));
    for value in [30, 230] {
        hear(&mut playback, value);
        assert_eq!(tick(&mut playback)[0], value);
    }
}

#[test]
fn only_every_second_beat_counts() {
    let step = |function| ChaserStep { function, speed: Speed::default(), note: String::new() };
    let steps = Chaser { steps: vec![step(LOOK), step(FunctionId(3))], timing: Timing::default() };
    let steps = Function {
        speed: Speed { duration: FOREVER, ..Speed::default() },
        ..function(FunctionKind::Chaser(steps))
    };
    let list = CueList { function: Some(STEPS), ..CueList::default() };
    let more = vec![
        Command::PutFunction(FunctionId(3), scene(&[(PAR, 0, 30)])),
        Command::PutFunction(STEPS, steps),
        Command::PutWidget(OTHER, widget(Some(DESK), WidgetKind::CueList(list))),
    ];
    let mut playback = listening(&show(ear(2, BarDrives::Widget(Some(OTHER))), more));
    let mut values = Vec::new();
    for _ in 0..4 {
        hear(&mut playback, 255);
        // It stays loud, which is no other beat.
        hear(&mut playback, 255);
        hear(&mut playback, 0);
        tick(&mut playback);
        values.push(tick(&mut playback)[0]);
    }
    assert_eq!(values, [200, 200, 30, 30]);
}

#[test]
fn channels_follow_and_are_free_again() {
    let channels = vec![(PAR, 0), (PAR_2, 0)];
    let mut history = show(ear(1, BarDrives::Channels(channels)), vec![]);
    let mut playback = listening(&history);
    hear(&mut playback, 90);
    let frame = tick(&mut playback);
    assert_eq!((frame[0], frame[10]), (90, 90));

    history.apply("test", "Fewer", vec![put(ear(1, BarDrives::Channels(vec![(PAR, 0)])))]).unwrap();
    update(&mut playback, &history);
    hear(&mut playback, 80);
    let frame = tick(&mut playback);
    assert_eq!((frame[0], frame[10]), (80, 0));

    playback.operate(DeskAction::Enable(EAR, false));
    assert_eq!(tick(&mut playback)[0], 0);
}

#[test]
fn a_solo_frame_allows_one() {
    let solo = Frame { solo: Some(Solo::default()), ..Frame::default() };
    let more = vec![
        Command::PutWidget(DESK, widget(None, WidgetKind::Frame(solo))),
        Command::PutWidget(OTHER, button(DESK, Some(LOOK))),
    ];
    let mut playback = quiet(&show(ear(1, BarDrives::Function(None)), more));
    playback.operate(DeskAction::Press(OTHER));
    playback.operate(DeskAction::Release(OTHER));
    tick(&mut playback);
    assert!(runs(&playback));
    playback.operate(DeskAction::Enable(EAR, true));
    assert_eq!((runs(&playback), state(&playback).0), (false, true));
    tick(&mut playback);
    playback.operate(DeskAction::Press(OTHER));
    assert_eq!((runs(&playback), state(&playback).0), (true, false));
}

#[test]
fn a_submaster_dims_the_input() {
    let master = slider_for(DESK, SliderDrives::Submaster { value: 255 }, Trigger::default());
    let more = vec![Command::PutWidget(OTHER, master)];
    let mut playback = listening(&show(ear(1, BarDrives::Function(None)), more));
    playback.operate(DeskAction::Move(OTHER, 0));
    assert_eq!(playback.listeners()[0].1.volume, 0.0);
}

#[test]
fn a_controller_and_a_key_operate_it() {
    let mut playback = quiet(&show(ear(1, BarDrives::Function(None)), vec![]));
    playback.take_lights();
    input(&mut playback, 1, 127);
    input(&mut playback, 2, 255);
    assert_eq!(state(&playback), (true, 100));
    input(&mut playback, 1, 0);
    input(&mut playback, 2, 128);
    assert_eq!(state(&playback), (true, 50), "letting go does nothing");
    let lights = playback.take_lights();
    assert!(lights.iter().any(|light| (light.channel, light.signal.value) == (1, 255)));
    playback.operate(DeskAction::Key { key: "E".into(), down: true, page: None });
    assert_eq!(state(&playback), (false, 50));
}

#[test]
fn without_its_widget_a_bar_does_nothing() {
    let more = vec![Command::PutWidget(OTHER, button(DESK, Some(LOOK)))];
    let mut history = show(ear(1, BarDrives::Widget(Some(OTHER))), more);
    let drives = |history: &History| match &history.show().console[&EAR].kind {
        WidgetKind::AudioTriggers(triggers) => triggers.bars[&1].drives.clone(),
        other => panic!("{other:?}"),
    };
    history.apply("test", "Remove", vec![Command::RemoveWidget(OTHER)]).unwrap();
    assert_eq!(drives(&history), BarDrives::Widget(None));
    history.undo().unwrap();
    assert_eq!(drives(&history), BarDrives::Widget(Some(OTHER)));
}

#[test]
fn it_goes_on_after_a_restart() {
    let history = show(ear(1, BarDrives::Channels(vec![(PAR, 0)])), vec![]);
    let mut playback = listening(&history);
    hear(&mut playback, 90);
    tick(&mut playback);
    let saved = serde_json::to_string(&playback.saved()).unwrap();
    let mut playback = Playback::default();
    let plan = Arc::new(Plan::new(history.show()));
    assert!(playback.restore(plan, serde_json::from_str(&saved).unwrap(), Duration::ZERO));
    assert_eq!(tick(&mut playback)[0], 90);
    assert_eq!(playback.listeners().len(), 1);
}

#[test]
fn a_press_counts_again_after_its_page_was_closed() {
    const SECOND: WidgetId = WidgetId(70);
    let show = show(ear(1, BarDrives::Widget(None)), vec![Command::PutWidget(SECOND, frame(None))]);
    let mut playback = quiet(&show);
    input(&mut playback, 1, 127);
    playback.operate(DeskAction::OpenPage(SECOND));
    input(&mut playback, 1, 0);
    playback.operate(DeskAction::OpenPage(DESK));
    let before = playback.desk()[&EAR].clone();
    input(&mut playback, 1, 127);
    assert_ne!(playback.desk()[&EAR], before);
}

/// A fader that moved without the show, as while somebody looks for a control, comes back before it counts.
#[test]
fn a_fader_that_was_away_does_not_jump() {
    let mut playback = quiet(&show(ear(1, BarDrives::Function(None)), vec![]));
    input(&mut playback, 2, 200);
    let before = playback.desk().clone();
    playback.keep_out(0, 2, 90);
    input(&mut playback, 2, 95);
    assert_eq!(*playback.desk(), before);
    input(&mut playback, 2, 210);
    assert_ne!(*playback.desk(), before);
}
