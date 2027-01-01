//! Using the virtual console.

use std::collections::BTreeSet;
use std::thread;
use std::time::{Duration, Instant};

use qlcrs_core::DeskAction::*;
use qlcrs_core::*;

use super::stage::*;
use crate::{Test, tests};

pub fn tests() -> Vec<Test> {
    tests![
        input_key,
        input_pages,
        console_page_open,
        button_toggle,
        button_flash,
        button_flash_options,
        button_blackout,
        button_stop_all,
        button_start_level,
        button_started_elsewhere,
        button_takes_over,
        button_no_function,
        frame_disable,
        frame_pages,
        frame_pages_wrap,
        frame_page_names,
        solo_one_at_a_time,
        solo_started_by_chaser,
        solo_mix_sliders,
        solo_ignore_monitored,
        slider_level,
        slider_level_range,
        slider_playback,
        slider_playback_flash,
        slider_submaster,
        slider_grand_master,
        slider_catch_up,
        slider_click_and_go,
        slider_monitor,
        slider_override,
        dial_functions,
        dial_turn_type,
        dial_tap,
        dial_factor,
        dial_presets,
        dial_apply,
        dial_endless,
        dial_by_controller,
        cue_play_stop,
        cue_pause,
        cue_progress,
        cue_button_layout,
        cue_next_previous,
        cue_next_when_stopped,
        cue_jump,
        cue_crossfade,
        cue_steps_fader,
        pad_fixtures,
        pad_move,
        pad_by_controller,
        pad_window,
        pad_position_preset,
        pad_effect_preset,
        pad_scene_preset,
        pad_group_preset,
        pad_inverted,
        animation_level,
        animation_colours,
        animation_pattern,
        animation_presets,
    ]
}

/// Red of the first par at 200, and red of the second one at 100.
const LEFT: FunctionId = FunctionId(11);
const RIGHT: FunctionId = FunctionId(12);

const FRAME: WidgetId = WidgetId(1);
const INNER: WidgetId = WidgetId(2);
const A: WidgetId = WidgetId(3);
const B: WidgetId = WidgetId(4);

/// The widgets in [`FRAME`].
fn console(frame: Frame, widgets: Vec<(WidgetId, Widget)>) -> Stage {
    let mut stage = Stage::new();
    let mut commands = vec![
        Command::PutFunction(LEFT, scene(&[(PAR, 1, 200)])),
        Command::PutFunction(RIGHT, scene(&[(PAR_2, 1, 100)])),
        Command::PutWidget(FRAME, widget(None, WidgetKind::Frame(frame))),
    ];
    commands.extend(widgets.into_iter().map(|(id, widget)| Command::PutWidget(id, widget)));
    stage.edit(commands);
    stage
}

fn plain() -> Frame {
    Frame::default()
}

fn solo(mixing: bool) -> Frame {
    Frame { solo: Some(Solo { mixing, ..Solo::default() }), ..plain() }
}

fn button(action: ButtonAction, trigger: Trigger) -> Widget {
    widget(Some(FRAME), WidgetKind::Button(Button { action, trigger, icon: None }))
}

fn toggle(function: FunctionId) -> Widget {
    toggle_by(function, Trigger::default())
}

fn toggle_by(function: FunctionId, trigger: Trigger) -> Widget {
    button(ButtonAction::Toggle { function: Some(function), level: None }, trigger)
}

fn flash(function: FunctionId, force: bool, on_top: bool) -> Widget {
    let action = ButtonAction::Flash { function: Some(function), level: None, force, on_top };
    button(action, Trigger::default())
}

fn starts(function: FunctionId) -> Widget {
    slider(Some(FRAME), SliderDrives::Function { function: Some(function), flash: None })
}

fn key(key: &str) -> Trigger {
    Trigger { key: Some(key.into()), control: None }
}

/// A pad or fader of a controller in the first universe.
fn control(channel: u32) -> Trigger {
    let control = Control { universe: 0, channel, feedback: Feedback::default() };
    Trigger { control: Some(control), key: None }
}

fn input(channel: u32, value: u8) -> DeskAction {
    Input { universe: 0, channel, value }
}

/// Red of both pars.
fn reds(stage: &mut Stage) -> [u8; 2] {
    stage.play(0, 1);
    [1, 11].map(|channel| stage.engine.frames()[0][channel])
}

#[track_caller]
fn assert_slider(stage: &mut Stage, id: WidgetId, expected: u8) {
    let state = stage.state(id);
    assert!(matches!(state, WidgetState::Slider { value, .. } if value == expected), "{state:?}");
}

const OFF: WidgetState = WidgetState::Button(ButtonState::Off);
const ON: WidgetState = WidgetState::Button(ButtonState::On);
const ELSEWHERE: WidgetState = WidgetState::Button(ButtonState::Elsewhere);

fn input_key() {
    let mut stage = console(plain(), vec![(A, toggle_by(LEFT, key("Ctrl+A")))]);
    for (pressed, expected) in [("A", 0), ("Ctrl+A", 200)] {
        for down in [true, false] {
            stage.operate(Key { key: pressed.into(), down, page: None });
        }
        assert_eq!(reds(&mut stage), [expected, 0], "{pressed}");
    }
}

/// Two pages with a button each, for [`LEFT`] and [`RIGHT`], on the same pad. Pad 20 opens the
/// second page, and 21 and 22 go to the next and the previous one.
fn pages(wrap: bool) -> Stage {
    let pages = Pages {
        first: 0,
        wrap,
        next: control(21),
        previous: control(22),
        pages: vec![
            Page { name: "Verse".into(), open: Trigger::default() },
            Page { name: "Chorus".into(), open: control(20) },
        ],
    };
    let second = Widget { page: 1, ..toggle_by(RIGHT, control(1)) };
    let frame = Frame { pages: Some(pages), ..plain() };
    console(frame, vec![(A, toggle_by(LEFT, control(1))), (B, second)])
}

fn page(stage: &mut Stage) -> u16 {
    match stage.state(FRAME) {
        WidgetState::Frame { page, .. } => page,
        other => panic!("{other:?}"),
    }
}

fn input_pages() {
    let mut stage = pages(true);
    stage.operate(Turn(FRAME, 1));
    stage.operate(input(1, 127));
    assert_eq!(reds(&mut stage), [0, 100]);
}

fn slider_grand_master() {
    let master = slider(Some(FRAME), SliderDrives::GrandMaster);
    let mut stage = console(plain(), vec![(A, master), (B, toggle(LEFT))]);
    stage.operate(Press(B));
    stage.operate(Move(A, 51));
    assert_eq!(reds(&mut stage), [40, 0]);
    stage.engine.events();
    assert_eq!(stage.engine.snapshot().live.grand_master, 51);
}

fn console_page_open() {
    const SECOND: WidgetId = WidgetId(90);
    let second = WidgetKind::Frame(Frame { enable: control(9), ..plain() });
    let on_second = Widget { parent: Some(SECOND), ..toggle_by(RIGHT, control(1)) };
    let widgets =
        vec![(SECOND, widget(None, second)), (A, toggle_by(LEFT, control(1))), (B, on_second)];
    let mut stage = console(plain(), widgets);
    for (channel, expected) in [(1, [200, 0]), (9, [200, 0]), (1, [200, 100])] {
        stage.operate(input(channel, 127));
        assert_eq!(reds(&mut stage), expected);
    }
}

fn button_toggle() {
    let mut stage = console(plain(), vec![(A, toggle(LEFT))]);
    for expected in [200, 0] {
        stage.operate(Press(A));
        stage.operate(Release(A));
        assert_eq!(reds(&mut stage), [expected, 0]);
    }
}

fn button_flash() {
    let mut stage = console(plain(), vec![(A, flash(LEFT, false, false))]);
    stage.operate(Press(A));
    assert_eq!(reds(&mut stage), [200, 0]);
    stage.operate(Release(A));
    assert_eq!(reds(&mut stage), [0, 0]);
}

fn button_flash_options() {
    // Dimmer at 10 against one at 30 that starts later.
    for (force, on_top, expected) in [(false, false, 30), (true, true, 10)] {
        let mut stage = console(plain(), vec![(A, flash(TEN, force, on_top))]);
        stage.operate(Press(A));
        stage.start(THIRTY);
        assert_eq!(stage.play(0, 2)[1], expected, "force: {force}");
    }
}

fn button_blackout() {
    let blackout = button(ButtonAction::Blackout, Trigger::default());
    let mut stage = console(plain(), vec![(A, blackout)]);
    stage.start(LEFT);
    for (state, red) in [(ON, 0), (OFF, 200)] {
        stage.operate(Press(A));
        assert_eq!((stage.state(A), reds(&mut stage)), (state, [red, 0]));
    }
}

fn button_stop_all() {
    for (fade_out, expected) in [(0, [0, 0]), (400, [150, 100])] {
        let stop = button(ButtonAction::StopAll { fade_out }, Trigger::default());
        let mut stage = console(plain(), vec![(A, stop)]);
        stage.start(LEFT);
        stage.play(1, 1);
        stage.engine.operate(None, Press(A));
        assert_eq!(stage.play(1, 2), expected, "{fade_out} ms");
        stage.play(1, 2);
        assert_eq!(stage.running(), []);
    }
}

fn button_start_level() {
    let half = ButtonAction::Toggle { function: Some(LEFT), level: Some(50) };
    let mut stage = console(plain(), vec![(A, button(half, Trigger::default()))]);
    stage.operate(Press(A));
    assert_eq!(reds(&mut stage), [100, 0]);
}

/// A button for [`LEFT`], which a collection has started.
fn started_by_collection(frame: Frame) -> Stage {
    let mut stage = console(frame, vec![(A, toggle(LEFT)), (B, toggle(RIGHT))]);
    stage.put(collection(&[LEFT, RIGHT]));
    stage.start(IT);
    stage.play(0, 1);
    stage
}

fn button_started_elsewhere() {
    let mut stage = started_by_collection(plain());
    assert_eq!(stage.state(A), ELSEWHERE);
    let mut stage = console(plain(), vec![(A, toggle(LEFT))]);
    stage.operate(Press(A));
    assert_eq!(stage.state(A), ON);
}

fn button_takes_over() {
    let mut stage = started_by_collection(plain());
    stage.operate(Press(A));
    assert_eq!((stage.state(A), reds(&mut stage)), (ON, [200, 100]));
    stage.operate(Press(A));
    assert_eq!((stage.state(A), reds(&mut stage)), (OFF, [0, 100]));
}

fn button_no_function() {
    let nothing = ButtonAction::Toggle { function: None, level: None };
    let mut stage = console(plain(), vec![(A, button(nothing, Trigger::default()))]);
    stage.operate(Press(A));
    assert_eq!((stage.state(A), stage.running()), (OFF, vec![]));
}

fn frame_disable() {
    let frame = WidgetKind::Frame(Frame { enable: control(9), ..plain() });
    let inside = Widget { parent: Some(INNER), ..toggle_by(LEFT, control(1)) };
    let mut stage = console(plain(), vec![(INNER, widget(Some(FRAME), frame)), (A, inside)]);
    stage.operate(input(9, 127));
    // One at a time, because the second would undo the first.
    for used in [input(1, 127), Press(A)] {
        stage.operate(used.clone());
        assert_eq!(reds(&mut stage), [0, 0], "{used:?}");
    }
    stage.operate(Enable(INNER, true));
    stage.operate(Press(A));
    assert_eq!(reds(&mut stage), [200, 0]);
}

fn frame_pages() {
    let mut stage = pages(false);
    for (pad, expected) in [(21, 1), (22, 0)] {
        stage.operate(input(pad, 127));
        assert_eq!(page(&mut stage), expected);
    }
    stage.operate(input(1, 127));
    assert_eq!(reds(&mut stage), [200, 0], "the other page does not react");
}

fn frame_pages_wrap() {
    // Next on the last page, and previous on the first one.
    for (wrap, first, pad, expected) in
        [(true, 1, 21, 0), (false, 1, 21, 1), (true, 0, 22, 1), (false, 0, 22, 0)]
    {
        let mut stage = pages(wrap);
        stage.operate(Turn(FRAME, first));
        stage.operate(input(pad, 127));
        assert_eq!(page(&mut stage), expected, "wrap: {wrap}, from page {first}");
    }
}

fn frame_page_names() {
    let mut stage = pages(false);
    stage.operate(input(20, 127));
    assert_eq!(page(&mut stage), 1);
}

fn solo_one_at_a_time() {
    // The second button is in a frame of its own, inside of the solo frame.
    let inner = widget(Some(FRAME), WidgetKind::Frame(plain()));
    let second = Widget { parent: Some(INNER), ..toggle(RIGHT) };
    let mut stage = console(solo(false), vec![(INNER, inner), (A, toggle(LEFT)), (B, second)]);
    for (pressed, expected) in [(A, [200, 0]), (B, [0, 100]), (A, [200, 0])] {
        stage.operate(Press(pressed));
        assert_eq!(reds(&mut stage), expected);
    }
}

fn solo_started_by_chaser() {
    let mut stage = console(solo(false), vec![(A, toggle(LEFT)), (B, toggle(RIGHT))]);
    stage.put(collection(&[LEFT]));
    stage.operate(Press(B));
    stage.start(IT);
    assert_eq!(reds(&mut stage), [200, 100], "only buttons stop each other");
    stage.operate(Press(A));
    assert_eq!((stage.state(A), reds(&mut stage)), (ON, [200, 0]));
    stage.stop(IT);
    assert_eq!(reds(&mut stage), [200, 0], "it no longer belongs to the collection");
}

fn solo_ignore_monitored() {
    for (elsewhere, running) in
        [(Elsewhere::OnlyStartupStops, vec![LEFT, RIGHT]), (Elsewhere::Stops, vec![RIGHT])]
    {
        let solo = Frame { solo: Some(Solo { elsewhere, ..Solo::default() }), ..plain() };
        let mut stage = console(solo, vec![(A, toggle(LEFT)), (B, toggle(RIGHT))]);
        stage.start(LEFT);
        reds(&mut stage);
        stage.operate(Press(B));
        assert_eq!(stage.running(), running, "{elsewhere:?}");
    }
}

fn solo_mix_sliders() {
    let mut stage = console(solo(true), vec![(A, starts(LEFT)), (B, starts(RIGHT))]);
    // One fifth of the second takes one fifth from the first.
    for (moved, value, expected) in [(A, 255, [200, 0]), (B, 51, [160, 20]), (B, 255, [0, 100])] {
        stage.operate(Move(moved, value));
        assert_eq!(reds(&mut stage), expected);
    }
}

fn slider_level() {
    let both = level_slider(Some(FRAME), &[(PAR, 1), (PAR_2, 1)]);
    let mut stage = console(plain(), vec![(A, both)]);
    stage.operate(Move(A, 77));
    assert_eq!(reds(&mut stage), [77, 77]);
}

/// A slider for red of the first par with other settings.
fn red_slider(change: impl FnOnce(&mut Level)) -> Widget {
    let mut red = level_slider(Some(FRAME), &[(PAR, 1)]);
    match &mut red.kind {
        WidgetKind::Slider(Slider { drives: SliderDrives::Level(level), .. }) => change(level),
        other => panic!("{other:?}"),
    }
    red
}

fn slider_level_range() {
    let limited = red_slider(|level| (level.low, level.high, level.value) = (50, 100, 50));
    let mut stage = console(plain(), vec![(A, limited)]);
    for (value, expected) in [(0, 50), (70, 70), (255, 100)] {
        stage.operate(Move(A, value));
        assert_eq!(reds(&mut stage), [expected, 0]);
    }
}

fn slider_playback() {
    let mut stage = console(plain(), vec![(A, starts(LEFT))]);
    stage.operate(Move(A, 51));
    assert_eq!((reds(&mut stage), stage.running()), ([40, 0], vec![LEFT]));
    stage.operate(Move(A, 0));
    assert_eq!((reds(&mut stage), stage.running()), ([0, 0], vec![]));
}

fn slider_playback_flash() {
    let flash = Some(control(5));
    let drives = SliderDrives::Function { function: Some(LEFT), flash };
    let mut stage = console(plain(), vec![(A, slider(Some(FRAME), drives))]);
    stage.operate(Move(A, 51));
    for (value, expected) in [(127, 200), (0, 40)] {
        stage.operate(input(5, value));
        assert_eq!(reds(&mut stage), [expected, 0]);
    }
}

fn slider_submaster() {
    let submaster = slider(Some(FRAME), SliderDrives::Submaster { value: 255 });
    let widgets = vec![(A, submaster), (B, toggle(LEFT)), (INNER, toggle(RIGHT))];
    let mut stage = console(plain(), widgets);
    stage.operate(Press(B));
    stage.operate(Move(A, 51));
    assert_eq!(reds(&mut stage), [40, 0]);
    stage.operate(Press(INNER));
    assert_eq!(reds(&mut stage), [40, 20], "also what starts later");
}

fn slider_catch_up() {
    let mut fader = level_slider(Some(FRAME), &[(PAR, 1)]);
    let WidgetKind::Slider(slider) = &mut fader.kind else { panic!() };
    (slider.catch, slider.trigger) = (true, control(1));
    let mut stage = console(plain(), vec![(A, fader)]);
    stage.operate(Move(A, 100));
    // The fader comes from below and passes 100 on the way to 120.
    for (value, expected) in [(0, 100), (50, 100), (120, 120), (30, 30)] {
        stage.operate(input(1, value));
        assert_eq!(reds(&mut stage), [expected, 0], "{value}");
    }
}

fn slider_click_and_go() {
    let mut colour = level_slider(Some(FRAME), &[(PAR, 1), (PAR, 2), (PAR, 3)]);
    let WidgetKind::Slider(Slider { drives: SliderDrives::Level(level), .. }) = &mut colour.kind
    else {
        panic!()
    };
    level.colour = ClickAndGo::Rgb;
    let mut stage = console(plain(), vec![(A, colour)]);
    stage.operate(Pick(A, 0xff_8000));
    assert_eq!(stage.look(1), [255, 128, 0]);
    stage.operate(Move(A, 0));
    assert_eq!(stage.look(1), [0, 0, 0]);
    stage.operate(Move(A, 255));
    assert_eq!(stage.look(1), [255, 255, 255]);
}

/// The slider follows red, on which [`LEFT`] is.
fn following() -> Stage {
    let follows = red_slider(|level| level.follows = Some(control(1)));
    let mut stage = console(plain(), vec![(A, follows)]);
    stage.start(LEFT);
    stage.play(0, 2);
    stage
}

fn slider_monitor() {
    assert_slider(&mut following(), A, 200);
}

fn slider_override() {
    let mut stage = following();
    for reset in [LetGo(A), input(1, 127)] {
        stage.operate(Move(A, 30));
        assert_eq!(reds(&mut stage), [30, 0], "lower than the scene, but it wins");
        stage.operate(reset.clone());
        assert_eq!(reds(&mut stage), [200, 0], "{reset:?}");
        assert_slider(&mut stage, A, 200);
    }
}

/// A dial for a running chaser that goes from 10 to 20 to 30, with steps of 1 s.
fn dial(change: impl FnOnce(&mut SpeedDial)) -> Stage {
    let function =
        DialFunction { function: IT, fade_in: None, fade_out: None, duration: Some(1000) };
    let mut dial = SpeedDial { time: 1000, functions: vec![function], ..SpeedDial::default() };
    change(&mut dial);
    let mut stage = console(plain(), vec![]);
    let steps = chaser(&[TEN, TWENTY, THIRTY], RunOrder::Loop, false);
    stage.put(timed(0, 0, 1000, steps));
    stage.edit(vec![Command::PutWidget(A, widget(Some(FRAME), WidgetKind::SpeedDial(dial)))]);
    stage.start(IT);
    stage
}

/// How many ticks of 100 ms the second step takes from now on, after the first one has ended.
fn step_length(stage: &mut Stage) -> usize {
    let dimmer = stage.play(0, 100);
    dimmer.iter().skip_while(|value| **value != 20).take_while(|value| **value == 20).count()
}

fn assert_dial(stage: &mut Stage, time: u32, doublings: i8) {
    let state = stage.state(A);
    let WidgetState::SpeedDial { time: now, doublings: factor, .. } = state else {
        panic!("{state:?}")
    };
    assert_eq!((now, factor), (time, doublings));
}

fn dial_functions() {
    let mut stage = dial(|dial| dial.functions[0].duration = Some(500));
    stage.operate(Dial(A, DialAction::Time(800)));
    assert_eq!(step_length(&mut stage), 4);
    let mut stage = dial(|dial| dial.functions[0].duration = None);
    stage.operate(Dial(A, DialAction::Time(800)));
    assert_eq!(step_length(&mut stage), 10);
}

fn dial_turn_type() {
    let mut stage = dial(|_| {});
    assert_dial(&mut stage, 1000, 0);
    stage.operate(Dial(A, DialAction::Time(300)));
    assert_dial(&mut stage, 300, 0);
    assert_eq!(step_length(&mut stage), 3);
}

fn dial_tap() {
    let taps: [(Trigger, DeskAction); 3] = [
        (Trigger::default(), Dial(A, DialAction::Tap)),
        (key("T"), Key { key: "T".into(), down: true, page: None }),
        (control(5), input(5, 127)),
    ];
    for (tap, action) in taps {
        let mut stage = dial(|dial| dial.tap = tap);
        stage.operate(action.clone());
        assert_dial(&mut stage, 1000, 0);
        assert_eq!(stage.play(0, 3), [10; 3]);
        // 5 ticks after the first tap.
        stage.engine.operate(None, action);
        assert_eq!(stage.play(0, 5), [20; 5], "the tap starts the next step");
        assert_dial(&mut stage, 500, 0);
        assert_eq!(stage.play(0, 1), [30]);
    }
}

fn dial_factor() {
    let mut stage = dial(|_| {});
    let steps = [
        (DialAction::Halve, -1, 5),
        (DialAction::Double, 0, 10),
        (DialAction::Double, 1, 20),
        (DialAction::Reset, 0, 10),
    ];
    for (action, doublings, ticks) in steps {
        stage.operate(Dial(A, action));
        assert_dial(&mut stage, 1000, doublings);
        stage.stop(IT);
        stage.play(0, 1);
        stage.start(IT);
        assert_eq!(step_length(&mut stage), ticks, "{action:?}");
    }
    let mut stage = dial(|dial| dial.resets_factor = true);
    stage.operate(Dial(A, DialAction::Double));
    stage.operate(Dial(A, DialAction::Time(700)));
    assert_dial(&mut stage, 700, 0);
}

fn dial_presets() {
    let preset = |time, trigger| DialPreset { name: "Fast".into(), time, trigger };
    let presets = vec![preset(200, key("F")), preset(600, control(5))];
    let actions = [
        (Dial(A, DialAction::Preset(0)), 200),
        (input(5, 127), 600),
        (Key { key: "F".into(), down: true, page: None }, 200),
    ];
    let mut stage = dial(|dial| dial.presets = presets);
    for (action, time) in actions {
        stage.operate(action);
        assert_dial(&mut stage, time, 0);
    }
    assert_eq!(step_length(&mut stage), 2);
}

fn dial_apply() {
    let mut stage = dial(|dial| dial.time = 400);
    // The dial only shows its time until then.
    assert_eq!(step_length(&mut stage), 10);
    stage.operate(Dial(A, DialAction::Apply));
    assert_eq!(step_length(&mut stage), 4);
}

fn dial_endless() {
    let endless = DialPreset { name: "∞".into(), time: FOREVER, trigger: Trigger::default() };
    let mut stage = dial(|dial| dial.presets = vec![endless]);
    stage.operate(Dial(A, DialAction::Preset(0)));
    assert_dial(&mut stage, FOREVER, 0);
    assert_eq!(stage.play(0, 100), [10; 100]);
    // Pressing it again brings the time back.
    stage.operate(Dial(A, DialAction::Preset(0)));
    assert_dial(&mut stage, 1000, 0);
    assert_eq!(stage.play(0, 1), [20]);
}

fn dial_by_controller() {
    let mut stage = dial(|dial| (dial.fader, dial.range) = (control(5), (500, 3050)));
    for (value, time) in [(255, 3050), (0, 500), (30, 800)] {
        stage.operate(input(5, value));
        assert_dial(&mut stage, time, 0);
    }
    assert_eq!(step_length(&mut stage), 8);
}

/// A list with the cues 10, 20 and 30, which stay until somebody goes on.
fn cues(change: impl FnOnce(&mut CueList)) -> Stage {
    let mut list = CueList { function: Some(IT), ..CueList::default() };
    change(&mut list);
    let mut stage = console(plain(), vec![]);
    let steps = chaser(&[TEN, TWENTY, THIRTY], RunOrder::Loop, false);
    stage.put(timed(0, 0, FOREVER, steps));
    stage.edit(vec![Command::PutWidget(A, widget(Some(FRAME), WidgetKind::CueList(list)))]);
    stage
}

/// The dimmer after each of these.
fn use_cues(stage: &mut Stage, actions: &[(CueAction, u8)]) {
    for &(action, dimmer) in actions {
        stage.operate(Cue(A, action));
        assert_eq!(stage.play(0, 2), [dimmer; 2], "{action:?}");
    }
}

fn cue_play_stop() {
    let mut stage = cues(|_| {});
    let actions = [(CueAction::Select(1), 0), (CueAction::Play, 20), (CueAction::Stop, 0)];
    use_cues(&mut stage, &actions);
    let ways: [(Trigger, DeskAction); 2] =
        [(key("P"), Key { key: "P".into(), down: true, page: None }), (control(5), input(5, 127))];
    for (play, action) in ways {
        let mut stage = cues(|list| list.play = play);
        stage.operate(action);
        assert_eq!(stage.play(0, 1), [10]);
    }
}

fn cue_pause() {
    let mut stage = cues(|_| {});
    stage.put(timed(0, 0, 1000, chaser(&[TEN, TWENTY, THIRTY], RunOrder::Loop, false)));
    stage.operate(Cue(A, CueAction::Play));
    stage.play(0, 4);
    stage.operate(Cue(A, CueAction::Play));
    assert_eq!(stage.play(0, 30), [10; 30]);
    stage.operate(Cue(A, CueAction::Play));
    let dimmer = stage.play(0, 10);
    assert!(dimmer.starts_with(&[10]) && dimmer.ends_with(&[20]), "{dimmer:?}");
}

fn cue_progress() {
    let mut stage = cues(|_| {});
    let progress = |stage: &mut Stage| {
        stage.engine.events();
        stage.engine.snapshot().cues.get(&IT).copied()
    };
    let mut steps = chaser(&[TEN, TWENTY, THIRTY], RunOrder::Loop, false);
    if let FunctionKind::Chaser(chaser) = &mut steps.kind {
        chaser.timing.fade_in = SpeedSource::Common;
    }
    stage.put(timed(300, 0, 1000, steps));
    assert_eq!(progress(&mut stage), None);
    stage.operate(Cue(A, CueAction::Play));
    stage.play(0, 22);
    let at = |elapsed| Some(CueProgress { elapsed, fade_in: Some(300), duration: 1000 });
    assert_eq!(progress(&mut stage), at(400));
    stage.operate(Cue(A, CueAction::Play));
    stage.play(0, 2);
    let paused = progress(&mut stage);
    stage.play(0, 20);
    assert_eq!(progress(&mut stage), paused);
    stage.operate(Cue(A, CueAction::Stop));
    stage.play(0, 2);
    assert_eq!(progress(&mut stage), None);
    // In beats it counts thousandths of a beat. Two beats a second, and a tick takes 20 ms.
    let beats = Beats { source: BeatSource::Internal, bpm: Bpm::whole(120).unwrap() };
    stage.edit(vec![Command::SetBeats(beats)]);
    let steps = chaser(&[TEN, TWENTY, THIRTY], RunOrder::Loop, false);
    stage.put(Function { tempo: Tempo::Beats, ..timed(0, 0, 8000, steps) });
    stage.operate(Cue(A, CueAction::Play));
    stage.play(0, 50);
    let before = progress(&mut stage).unwrap();
    stage.play(0, 50);
    let after = progress(&mut stage).unwrap();
    assert_eq!((after.elapsed - before.elapsed, after.duration), (2000, 8000));
}

fn cue_button_layout() {
    let mut stage = cues(|list| list.buttons = PlayButtons::PlayStop);
    let actions = [
        (CueAction::Play, 10),
        (CueAction::Stop, 10),
        (CueAction::Stop, 10),
        (CueAction::Next, 20),
        (CueAction::Play, 0),
    ];
    use_cues(&mut stage, &actions);
}

fn cue_next_previous() {
    let actions = [
        (CueAction::Play, 10),
        (CueAction::Next, 20),
        (CueAction::Next, 30),
        (CueAction::Next, 10),
        (CueAction::Previous, 30),
    ];
    use_cues(&mut cues(|_| {}), &actions);
}

fn cue_next_when_stopped() {
    for (skip, next, previous) in [
        (SkipWhenStopped::PlayFirst, 10, 30),
        (SkipWhenStopped::PlayNext, 30, 10),
        (SkipWhenStopped::Select, 0, 0),
        (SkipWhenStopped::Nothing, 0, 0),
    ] {
        for (action, dimmer) in [(CueAction::Next, next), (CueAction::Previous, previous)] {
            let mut stage = cues(|list| list.skip = skip);
            use_cues(&mut stage, &[(CueAction::Select(1), 0), (action, dimmer)]);
        }
    }
    let mut stage = cues(|list| list.skip = SkipWhenStopped::Select);
    use_cues(&mut stage, &[(CueAction::Next, 0), (CueAction::Play, 20)]);
}

fn cue_jump() {
    use_cues(&mut cues(|_| {}), &[(CueAction::Cue(2), 30), (CueAction::Cue(1), 20)]);
}

fn cue_crossfade() {
    let mut stage = cues(|list| list.side_fader = SideFader::Crossfade);
    let actions = [
        (CueAction::Play, 10),
        (CueAction::Fade(50), 15),
        (CueAction::Fade(0), 20),
        (CueAction::Fade(50), 25),
        (CueAction::Fade(100), 30),
    ];
    use_cues(&mut stage, &actions);
}

fn cue_steps_fader() {
    let mut stage = cues(|list| list.side_fader = SideFader::Steps);
    let actions = [(CueAction::Play, 10), (CueAction::Fade(0), 30), (CueAction::Fade(128), 20)];
    use_cues(&mut stage, &actions);
}

/// A pad for both moving heads, with a control for each part.
fn pad(presets: Vec<PresetAction>, change: impl FnOnce(&mut XyPad)) -> Stage {
    let head = |fixture| PadHead { fixture, head: 0, x: PadAxis::default(), y: PadAxis::default() };
    let preset =
        |(at, action)| PadPreset { name: String::new(), action, trigger: control(10 + at) };
    let mut pad = XyPad {
        heads: vec![head(HEAD), head(HEAD_2)],
        presets: (0u32..).zip(presets).map(preset).collect(),
        pan: control(1),
        tilt: control(2),
        ..XyPad::default()
    };
    change(&mut pad);
    let mut stage = console(plain(), vec![]);
    let head = EfxFixture {
        fixture: HEAD,
        head: 0,
        drives: Drives::Position,
        backward: false,
        start_offset: 0,
    };
    let efx = Efx { shape: Shape::SquareJump, fixtures: vec![head], ..Efx::default() };
    stage.edit(vec![
        Command::PutFunction(EFFECT, timed(0, 0, 400, function(FunctionKind::Efx(efx)))),
        Command::PutFunction(LOOK, scene(&[(HEAD, 0, 100), (HEAD, 2, 50)])),
        Command::PutWidget(A, widget(Some(FRAME), WidgetKind::XyPad(pad))),
    ]);
    stage
}

const EFFECT: FunctionId = FunctionId(20);
const LOOK: FunctionId = FunctionId(21);

/// Pan and tilt of both heads.
fn aims(stage: &mut Stage) -> [[u8; 2]; 2] {
    [20, 30].map(|address| {
        let [pan, _, tilt] = stage.look(address);
        [pan, tilt]
    })
}

fn move_to(x: f64, y: f64) -> DeskAction {
    Pad(A, PadAction::Move(PadPoint { x, y }))
}

fn pad_fixtures() {
    let mut stage = pad(vec![], |pad| {
        pad.heads[1].x = PadAxis { low: 0.0, high: 0.5, reverse: true };
    });
    stage.operate(move_to(64.0, 32.0));
    assert_eq!(aims(&mut stage), [[64, 32], [96, 32]]);
}

fn pad_move() {
    let mut stage = pad(vec![], |_| {});
    stage.operate(move_to(64.0, 32.0));
    assert_eq!(aims(&mut stage), [[64, 32]; 2]);
    stage.operate(move_to(65.0, 32.0));
    assert_eq!(aims(&mut stage), [[65, 32]; 2]);
}

fn pad_by_controller() {
    let mut stage = pad(vec![], |_| {});
    stage.operate(input(1, 40));
    stage.operate(input(2, 90));
    assert_eq!(aims(&mut stage), [[40, 90]; 2]);
}

fn pad_window() {
    let mut stage = pad(vec![], |_| {});
    stage.operate(Pad(A, PadAction::Narrow(PadRange { x: (100, 150), y: (20, 30) })));
    for (value, pan) in [(255, 149), (0, 100)] {
        stage.operate(input(1, value));
        assert_eq!(aims(&mut stage)[0][0], pan);
    }
}

fn pad_position_preset() {
    let place = PresetAction::Position(PadPoint { x: 200.0, y: 10.0 });
    let mut stage = pad(vec![place], |_| {});
    stage.operate(input(10, 255));
    assert_eq!(aims(&mut stage), [[199, 10]; 2]);
}

fn pad_effect_preset() {
    let mut stage = pad(vec![PresetAction::Effect(Some(EFFECT))], |_| {});
    stage.operate(Pad(A, PadAction::Narrow(PadRange { x: (100, 120), y: (0, 256) })));
    stage.operate(input(10, 255));
    let pans: BTreeSet<u8> = stage.play(20, 12).into_iter().skip(1).collect();
    assert_eq!(pans, [100, 120].into());
    stage.operate(input(10, 255));
    assert_eq!(stage.running(), []);
}

fn pad_scene_preset() {
    let mut stage = pad(vec![PresetAction::Scene(Some(LOOK))], |_| {});
    stage.operate(input(10, 255));
    let [start, _] = aims(&mut stage);
    stage.operate(move_to(138.0, 118.0));
    assert_eq!(aims(&mut stage)[0], [start[0] + 10, start[1] - 10]);
}

fn pad_group_preset() {
    let mut stage = pad(vec![PresetAction::Heads(vec![(HEAD, 0)])], |_| {});
    stage.operate(input(10, 255));
    stage.operate(move_to(64.0, 32.0));
    assert_eq!(aims(&mut stage), [[64, 32], [0, 0]]);
}

fn pad_inverted() {
    let mut stage = pad(vec![], |pad| pad.inverted = true);
    stage.operate(move_to(10.0, 0.0));
    assert_eq!(aims(&mut stage)[0], [10, 255]);
}

/// A matrix widget in use. Its matrix paints both pars red.
fn animation(controls: Vec<MatrixControl>) -> Stage {
    let mut stage = Stage::new();
    stage.put(timed(0, 0, TICK_MS, plain_matrix(0xff_0000)));
    let matrix = MatrixWidget {
        function: Some(IT),
        fader: control(9),
        parts: MatrixPart::all().collect(),
        controls,
        waits: false,
    };
    stage.edit(vec![
        Command::PutWidget(FRAME, widget(None, WidgetKind::Frame(Frame::default()))),
        Command::PutWidget(A, widget(Some(FRAME), WidgetKind::Matrix(matrix))),
    ]);
    stage.engine.act(LiveAction::Operate(true));
    stage
}

/// Red and green of the first par.
fn paint(stage: &mut Stage) -> [u8; 2] {
    stage.play(0, 2);
    stage.look(1)
}

fn animation_level() {
    let mut stage = animation(vec![]);
    stage.operate(Move(A, 255));
    assert_eq!(paint(&mut stage), [255, 0]);
    stage.operate(input(9, 51));
    assert_eq!(paint(&mut stage), [51, 0]);
    stage.operate(Move(A, 0));
    assert!(stage.running().is_empty());
}

fn animation_colours() {
    let mut stage = animation(vec![]);
    stage.operate(Move(A, 255));
    stage.operate(Matrix(A, MatrixAction::Colour(0, Some(0x00_ff00))));
    assert_eq!(paint(&mut stage), [0, 255]);
}

fn animation_pattern() {
    let mut stage = animation(vec![]);
    stage.operate(Move(A, 255));
    let columns = PatternRef::Script("Columns".into());
    stage.operate(Matrix(A, MatrixAction::Pattern(columns)));
    paint(&mut stage);
    let red = stage.play(1, 4);
    assert!([[255, 0, 255, 0], [0, 255, 0, 255]].iter().any(|it| *it == red[..]), "{red:?}");
}

fn animation_presets() {
    let green = MatrixSetting::Colour(0, Some(0x00_ff00));
    let knob = MatrixSetting::Knob(0, Primary::Red);
    let right = [("side".to_string(), "Right".to_string())].into();
    let columns = MatrixSetting::Pattern(PatternRef::Script("Columns".into()), right);
    let gap = MatrixText { text: " ".into(), ..MatrixText::default() };
    let gap = MatrixSetting::Pattern(PatternRef::Text(gap), Default::default());
    let settings =
        [(green, key("G")), (knob, control(5)), (columns, control(6)), (gap, control(7))];
    let controls = settings.map(|(sets, trigger)| MatrixControl { sets, trigger });
    let mut stage = animation(controls.into());
    stage.operate(Move(A, 255));
    stage.operate(Key { key: "G".into(), down: true, page: None });
    assert_eq!(paint(&mut stage), [0, 255]);
    stage.operate(input(5, 40));
    assert_eq!(paint(&mut stage), [40, 255]);
    stage.operate(input(7, 127));
    let start = Instant::now();
    while paint(&mut stage) != [0, 0] {
        assert!(start.elapsed() < Duration::from_secs(30), "the text never comes");
        thread::sleep(Duration::from_millis(1));
    }
    stage.operate(input(6, 127));
    let WidgetState::Matrix(state) = stage.state(A) else { panic!("not a matrix") };
    assert_eq!(state.on, [2].into(), "the colour is no longer the one of the button");
}
