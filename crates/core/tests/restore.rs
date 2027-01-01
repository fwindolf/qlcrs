mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use qlcrs_core::*;

const TICK: Duration = Duration::from_millis(20);
const RED: FunctionId = FunctionId(1);
const DIM: FunctionId = FunctionId(2);
const STEPS: FunctionId = FunctionId(3);
const WAVE: FunctionId = FunctionId(4);

const DESK: WidgetId = WidgetId(0);
const FADER: WidgetId = WidgetId(1);
const BUTTON: WidgetId = WidgetId(2);
const FLASH: WidgetId = WidgetId(3);

/// Two scenes with fades, a chaser of them, an effect, and a console.
fn show() -> History {
    let mut history = rig();
    let step = |function| ChaserStep { function, speed: Speed::default(), note: String::new() };
    let steps = Chaser { steps: vec![step(RED), step(DIM)], timing: Timing::default() };
    let steps = Function {
        speed: Speed { duration: 300, ..Speed::default() },
        ..function(FunctionKind::Chaser(steps))
    };
    let entry = EfxFixture {
        fixture: PAR_2,
        head: 0,
        drives: Drives::Dimmer,
        backward: false,
        start_offset: 0,
    };
    let wave = Function {
        speed: Speed { duration: 2_000, ..Speed::default() },
        ..function(FunctionKind::Efx(Efx { fixtures: vec![entry], ..Efx::default() }))
    };
    let flash = ButtonAction::Flash { function: Some(DIM), level: None, force: true, on_top: true };
    let commands = vec![
        Command::PutFunction(RED, with_fades(500, 500, scene(&[(PAR, 0, 200), (PAR, 2, 50)]))),
        Command::PutFunction(DIM, with_fades(200, 100, scene(&[(PAR, 0, 90), (PAR, 2, 9)]))),
        Command::PutFunction(STEPS, steps),
        Command::PutFunction(WAVE, wave),
        Command::PutWidget(DESK, frame(None)),
        Command::PutWidget(FADER, slider(DESK, &[(PAR_2, 2)])),
        Command::PutWidget(BUTTON, button(DESK, Some(STEPS))),
        Command::PutWidget(FLASH, button_for(DESK, flash, Trigger::default())),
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
    playback.operate(DeskAction::Press(BUTTON));
    playback.operate(DeskAction::Move(FADER, 77));
    playback.act(LiveAction::Start(WAVE));
    playback.act(LiveAction::GrandMaster(200));
    playback
}

#[test]
fn a_restart_goes_on_after_a_universe_was_removed() {
    let mut show = show();
    for universe in [0, 1] {
        let add = Command::PutUniverse(universe, Universe::default());
        show.apply("test", "Universe", vec![add]).unwrap();
    }
    let mut playback = playing(&show);
    let desk = [(DmxChannel::new(1, 5), 40)].into();
    playback.act_simple_desk(None, SimpleDeskAction::Set(desk));
    playback.tick(TICK * 10);
    show.apply("test", "Remove", vec![Command::RemoveUniverse(1)]).unwrap();
    playback.set_plan(plan(&show));
    playback.tick(TICK);
    let mut restored = restarted(&playback, &show, Duration::ZERO);
    for tick in 0..50 {
        assert_eq!(restored.tick(TICK)[0], playback.tick(TICK)[0], "tick {tick}");
    }
}

/// Goes through a file, like after a crash.
fn restarted(playback: &Playback, show: &History, later: Duration) -> Playback {
    let file = serde_json::to_string(&playback.saved()).unwrap();
    let mut restored = Playback::default();
    assert!(restored.restore(plan(show), serde_json::from_str(&file).unwrap(), later));
    restored
}

#[test]
fn a_restart_changes_nothing() {
    let show = show();
    // In the middle of fades and of steps.
    for ticks in [1, 7, 20, 33, 90] {
        let mut playback = playing(&show);
        for _ in 0..ticks {
            playback.tick(TICK);
        }
        let mut restored = restarted(&playback, &show, Duration::ZERO);
        assert_eq!((restored.state(), restored.desk()), (playback.state(), playback.desk()));
        for tick in 0..100 {
            assert_eq!(restored.tick(TICK), playback.tick(TICK), "tick {tick} after {ticks}");
        }
    }
}

#[test]
fn the_show_catches_up() {
    let show = show();
    let mut playback = playing(&show);
    playback.tick(TICK);
    let mut restored = restarted(&playback, &show, TICK * 40);
    for _ in 0..40 {
        playback.tick(TICK);
    }
    assert_eq!(restored.tick(TICK), playback.tick(TICK));
}

#[test]
fn controllers_get_all_their_lights_again() {
    let mut show = show();
    let signal = |value| Signal { value, variant: None };
    let feedback = Feedback { off: signal(1), on: signal(2), elsewhere: signal(3) };
    let control = Some(Control { universe: 0, channel: 5, feedback });
    let toggle = ButtonAction::Toggle { function: Some(STEPS), level: None };
    let pad = button_for(DESK, toggle, Trigger { control, key: None });
    show.apply("test", "Pad", vec![Command::PutWidget(BUTTON, pad)]).unwrap();
    let mut playback = playing(&show);
    playback.tick(TICK);
    let lights = playback.take_lights();
    assert!(!lights.is_empty());
    let mut restored = restarted(&playback, &show, Duration::ZERO);
    assert_eq!(restored.take_lights(), lights);
}

#[test]
fn nobody_holds_a_flash_after_a_restart() {
    let show = show();
    let mut playback = Playback::default();
    playback.set_plan(plan(&show));
    playback.operate(DeskAction::Press(FLASH));
    assert_eq!(playback.tick(TICK)[0][0], 90);
    let mut restored = restarted(&playback, &show, Duration::from_secs(1));
    assert_eq!(restored.tick(TICK)[0][0], 0);
    assert_eq!(restored.desk()[&FLASH], WidgetState::Button(ButtonState::Off));
}

#[test]
fn only_what_the_user_started_counts_as_started() {
    let show = show();
    let mut playback = playing(&show);
    playback.act(LiveAction::Level(WAVE, 0.5));
    playback.tick(TICK);
    assert!(playback.state().active.contains(&RED), "the chaser started it");
    let started = playback.started();
    assert_eq!(started.iter().map(|(id, _)| *id).collect::<Vec<_>>(), [STEPS, WAVE]);
    assert_eq!(started[1].1, Some(0.5));
}

#[test]
fn an_edited_show_keeps_frames_and_sliders() {
    const MASTER: WidgetId = WidgetId(4);
    const SECOND: WidgetId = WidgetId(5);
    let mut show = show();
    let page = || Page { name: String::new(), open: Trigger::default() };
    let pages = Pages {
        first: 0,
        wrap: false,
        next: Trigger::default(),
        previous: Trigger::default(),
        pages: vec![page(), page()],
    };
    let mut desk = frame(None);
    let WidgetKind::Frame(kind) = &mut desk.kind else { unreachable!() };
    (kind.enabled, kind.pages) = (false, Some(pages));
    let on_page_2 = |widget| Widget { page: 1, ..widget };
    let fader = on_page_2(slider(DESK, &[(PAR_2, 2)]));
    let master = SliderDrives::Submaster { value: 255 };
    let master = on_page_2(slider_for(DESK, master, Trigger::default()));
    let commands = vec![
        Command::PutWidget(DESK, desk),
        Command::PutWidget(SECOND, frame(None)),
        Command::PutWidget(FADER, fader),
        Command::PutWidget(MASTER, master),
    ];
    show.apply("test", "Pages", commands).unwrap();

    let mut playback = Playback::default();
    playback.set_plan(plan(&show));
    playback.operate(DeskAction::Enable(DESK, true));
    playback.operate(DeskAction::Turn(DESK, 1));
    playback.operate(DeskAction::Move(FADER, 200));
    playback.operate(DeskAction::Move(MASTER, 128));
    playback.operate(DeskAction::OpenPage(SECOND));
    // The levels count on a closed page too.
    playback.operate(DeskAction::Turn(DESK, 0));
    let lit = playback.tick(TICK).to_vec();
    assert!(lit.iter().flatten().any(|value| *value > 0));

    let mut restored = Playback::default();
    restored.set_plan(plan(&show));
    restored.restore_desk(false, playback.desk());
    assert_eq!(restored.tick(TICK).to_vec(), lit);
    assert_eq!(restored.desk(), playback.desk());

    // Older versions did not save which page is open.
    let mut older = playback.desk().clone();
    for state in older.values_mut() {
        if let WidgetState::Frame { open, .. } = state {
            *open = false;
        }
    }
    let mut restored = Playback::default();
    restored.set_plan(plan(&show));
    restored.restore_desk(false, &older);
    let is_open = |id| matches!(restored.desk()[&id], WidgetState::Frame { open: true, .. });
    assert!(is_open(DESK) && !is_open(SECOND));
}

#[test]
fn a_stick_does_not_go_on_by_itself() {
    let mut show = show();
    let stick = ProfileControl { relative: true, sensitivity: 16, ..ProfileControl::default() };
    let profile = InputProfile { controls: [(1, stick)].into(), ..InputProfile::default() };
    let universe = Universe { profile: Some(profile.name()), ..Universe::default() };
    let mut fader = show.show().console[&FADER].clone();
    let WidgetKind::Slider(slider) = &mut fader.kind else { panic!("not a slider") };
    let control = Control { universe: 0, channel: 1, feedback: Feedback::default() };
    slider.trigger = Trigger { control: Some(control), key: None };
    let commands = vec![
        Command::PutProfile(Arc::new(profile)),
        Command::PutUniverse(0, universe),
        Command::PutWidget(FADER, fader),
    ];
    show.apply("test", "Profile", commands).unwrap();
    let mut playback = Playback::default();
    playback.set_plan(plan(&show));
    playback.operate(DeskAction::Input { universe: 0, channel: 1, value: 255 });
    for _ in 0..10 {
        playback.tick(TICK);
    }
    let place = playback.desk()[&FADER].clone();
    // Nobody hears that it is let go while the engine is away.
    let mut restored = restarted(&playback, &show, Duration::from_secs(1));
    for _ in 0..10 {
        restored.tick(TICK);
    }
    assert_eq!(restored.desk()[&FADER], place);
    assert!(matches!(place, WidgetState::Slider { value: 1.., .. }), "{place:?}");
}

#[test]
fn a_universe_that_was_removed_does_not_keep_the_light_from_coming_back() {
    let mut show = show();
    let put = |id| Command::PutUniverse(id, Universe::default());
    show.apply("test", "Add", (0..6).map(put).collect()).unwrap();
    let mut playback = playing(&show);
    playback.tick(TICK);
    show.apply("test", "Remove", vec![Command::RemoveUniverse(5)]).unwrap();
    playback.set_plan(plan(&show));
    let mut restored = restarted(&playback, &show, Duration::ZERO);
    assert_eq!(restored.tick(TICK), playback.tick(TICK));
}
