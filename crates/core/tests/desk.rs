mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use qlcrs_core::*;

const LOOK: FunctionId = FunctionId(1);
const OTHER: FunctionId = FunctionId(2);
const BOTH: FunctionId = FunctionId(3);

const DESK: WidgetId = WidgetId(0);
const A: WidgetId = WidgetId(1);
const B: WidgetId = WidgetId(2);
const C: WidgetId = WidgetId(3);

/// Address of the dimmer of each par, and of the colour wheel of the first.
const DIMMER: usize = 0;
const DIMMER_2: usize = 10;
const WHEEL: usize = 2;

struct Rig {
    history: History,
    playback: Playback,
}

impl Rig {
    /// Two scenes, one for each par, and a collection of both.
    fn new(widgets: Vec<(WidgetId, Widget)>) -> Self {
        let mut history = rig();
        let mut commands = vec![
            Command::PutFunction(LOOK, scene(&[(PAR, 0, 200), (PAR, 2, 50)])),
            Command::PutFunction(OTHER, scene(&[(PAR_2, 0, 100)])),
            Command::PutFunction(BOTH, function(FunctionKind::Collection(vec![LOOK, OTHER]))),
        ];
        commands.extend(widgets.into_iter().map(|(id, widget)| Command::PutWidget(id, widget)));
        history.apply("test", "Desk", commands).unwrap();
        let mut rig = Self { history, playback: Playback::default() };
        rig.playback.set_plan(Arc::new(Plan::new(rig.history.show())));
        rig
    }

    fn edit(&mut self, command: Command) {
        self.history.apply("test", "Edit", vec![command]).unwrap();
        self.playback.set_plan(Arc::new(Plan::new(self.history.show())));
    }

    /// Two ticks later, as sliders take one more to start a function.
    fn output(&mut self) -> [u8; UNIVERSE_SIZE] {
        self.playback.tick(Duration::from_millis(20));
        self.playback.tick(Duration::from_millis(20))[0]
    }

    fn after(&mut self, action: DeskAction) -> [u8; UNIVERSE_SIZE] {
        self.playback.operate(action);
        self.output()
    }

    fn button(&self, id: WidgetId) -> ButtonState {
        match self.playback.desk()[&id].clone() {
            WidgetState::Button(state) => state,
            other => panic!("{other:?}"),
        }
    }

    fn slider(&self, id: WidgetId) -> u8 {
        match self.playback.desk()[&id].clone() {
            WidgetState::Slider { value, .. } => value,
            other => panic!("{other:?}"),
        }
    }

    fn input(&mut self, channel: u32, value: u8) -> [u8; UNIVERSE_SIZE] {
        self.after(DeskAction::Input { universe: 0, channel, value })
    }

    /// The channels and values of all lights that changed.
    fn lights(&mut self) -> Vec<(u32, u8)> {
        let lights = self.playback.take_lights();
        lights.iter().map(|light| (light.channel, light.signal.value)).collect()
    }
}

fn control(channel: u32) -> Trigger {
    let signal = |value| Signal { value, variant: None };
    let feedback = Feedback { off: signal(1), on: signal(2), elsewhere: signal(3) };
    Trigger { control: Some(Control { universe: 0, channel, feedback }), key: None }
}

fn toggle(function: FunctionId) -> ButtonAction {
    ButtonAction::Toggle { function: Some(function), level: None }
}

fn flash(function: FunctionId) -> ButtonAction {
    ButtonAction::Flash { function: Some(function), level: None, force: false, on_top: false }
}

fn starts(function: FunctionId) -> SliderDrives {
    SliderDrives::Function { function: Some(function), flash: None }
}

fn solo(parent: Option<WidgetId>, mixing: bool) -> Widget {
    changed(frame(parent), |frame| frame.solo = Some(Solo { mixing, ..Solo::default() }))
}

fn changed(mut widget: Widget, change: impl FnOnce(&mut Frame)) -> Widget {
    let WidgetKind::Frame(frame) = &mut widget.kind else { panic!("not a frame") };
    change(frame);
    widget
}

fn on_page(page: u16, widget: Widget) -> Widget {
    Widget { page, ..widget }
}

fn level(slider: &mut Widget) -> &mut Level {
    match &mut slider.kind {
        WidgetKind::Slider(Slider { drives: SliderDrives::Level(level), .. }) => level,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_button_starts_and_stops_its_function() {
    let half = ButtonAction::Toggle { function: Some(LOOK), level: Some(50) };
    let mut rig =
        Rig::new(vec![(DESK, frame(None)), (A, button_for(DESK, half, Trigger::default()))]);
    assert_eq!(rig.after(DeskAction::Press(A))[DIMMER], 100);
    assert_eq!(rig.button(A), ButtonState::On);
    assert_eq!(rig.after(DeskAction::Release(A))[DIMMER], 100);
    assert_eq!(rig.after(DeskAction::Press(A))[DIMMER], 0);
    assert_eq!(rig.button(A), ButtonState::Off);
}

#[test]
fn a_controller_shows_who_started_a_function() {
    let mut rig = Rig::new(vec![
        (DESK, frame(None)),
        (A, button_for(DESK, toggle(LOOK), control(1))),
        (B, button_for(DESK, toggle(BOTH), control(2))),
    ]);
    assert_eq!(rig.lights(), [(1, 1), (2, 1)]);
    rig.input(2, 127);
    assert_eq!((rig.button(A), rig.button(B)), (ButtonState::Elsewhere, ButtonState::On));
    assert_eq!(rig.lights(), [(1, 3), (2, 2)]);
    rig.output();
    assert_eq!(rig.lights(), []);
    // The controller may have changed its light itself, so it gets it again.
    rig.input(2, 0);
    assert_eq!(rig.lights(), [(2, 2)]);
    rig.playback.forget_lights(0);
    assert_eq!(rig.lights(), [(1, 3), (2, 2)]);
    rig.input(2, 127);
    assert_eq!(rig.lights(), [(1, 1), (2, 1)]);
}

#[test]
fn a_flash_lasts_as_long_as_the_button_is_held() {
    let mut rig = Rig::new(vec![
        (DESK, frame(None)),
        (A, button_for(DESK, flash(LOOK), control(1))),
        (B, button_for(DESK, toggle(LOOK), Trigger::default())),
    ]);
    assert_eq!(rig.input(1, 127)[DIMMER], 200);
    assert_eq!((rig.button(A), rig.button(B)), (ButtonState::On, ButtonState::On));
    assert_eq!(rig.input(1, 0)[DIMMER], 0);
    assert_eq!((rig.button(A), rig.button(B)), (ButtonState::Off, ButtonState::Off));
}

#[test]
fn a_flash_after_a_blind_edit_has_the_new_values() {
    let mut rig = Rig::new(vec![
        (DESK, frame(None)),
        (A, button_for(DESK, flash(LOOK), control(1))),
        (B, button_for(DESK, toggle(LOOK), Trigger::default())),
    ]);
    assert_eq!(rig.after(DeskAction::Press(B))[DIMMER], 200);
    let set = Command::SetSceneChannel { scene: LOOK, fixture: PAR, channel: 0, value: Some(30) };
    rig.history.apply("test", "Edit", vec![set]).unwrap();
    rig.playback.set_plan_blind(Arc::new(Plan::new(rig.history.show())));
    assert_eq!(rig.output()[DIMMER], 200);
    rig.after(DeskAction::Release(B));
    assert_eq!(rig.after(DeskAction::Press(B))[DIMMER], 0);
    rig.after(DeskAction::Release(B));
    assert_eq!(rig.input(1, 127)[DIMMER], 30);
}

#[test]
fn a_forced_flash_beats_higher_values() {
    let dark = FunctionId(4);
    let forced =
        ButtonAction::Flash { function: Some(dark), level: None, force: true, on_top: true };
    let mut rig = Rig::new(vec![
        (DESK, frame(None)),
        (A, button_for(DESK, toggle(LOOK), Trigger::default())),
    ]);
    rig.edit(Command::PutFunction(dark, scene(&[(PAR, 0, 0)])));
    rig.edit(Command::PutWidget(B, button_for(DESK, forced, Trigger::default())));
    assert_eq!(rig.after(DeskAction::Press(B))[DIMMER], 0);
    assert_eq!(rig.after(DeskAction::Press(A))[DIMMER], 0);
    assert_eq!(rig.after(DeskAction::Release(B))[DIMMER], 200);
}

#[test]
fn only_one_function_runs_in_a_solo_frame() {
    let mut rig = Rig::new(vec![
        (DESK, solo(None, false)),
        (A, button(DESK, Some(LOOK))),
        (B, button(DESK, Some(OTHER))),
        (C, slider_for(DESK, starts(OTHER), Trigger::default())),
    ]);
    rig.after(DeskAction::Press(A));
    let output = rig.after(DeskAction::Press(B));
    assert_eq!((output[DIMMER], output[DIMMER_2]), (0, 100));
    assert_eq!(
        (rig.button(A), rig.button(B), rig.slider(C)),
        (ButtonState::Off, ButtonState::On, 255)
    );
    let output = rig.after(DeskAction::Press(A));
    assert_eq!((output[DIMMER], output[DIMMER_2]), (200, 0));
    assert_eq!((rig.button(B), rig.slider(C)), (ButtonState::Off, 0));
}

#[test]
fn a_solo_frame_can_stop_what_something_else_started() {
    for (elsewhere, startup, light) in [
        (Elsewhere::GoesOn, Some(LOOK), 200),
        (Elsewhere::OnlyStartupStops, Some(LOOK), 0),
        (Elsewhere::OnlyStartupStops, None, 200),
        (Elsewhere::Stops, None, 0),
    ] {
        let solo = changed(frame(None), |frame| {
            frame.solo = Some(Solo { elsewhere, ..Solo::default() });
        });
        let mut rig = Rig::new(vec![
            (DESK, solo),
            (A, button(DESK, Some(LOOK))),
            (B, button(DESK, Some(OTHER))),
        ]);
        rig.edit(Command::SetStartup(startup));
        rig.playback.act(LiveAction::Start(LOOK));
        rig.output();
        assert_eq!(rig.after(DeskAction::Press(B))[DIMMER], light, "{elsewhere:?} {startup:?}");
    }
}

#[test]
fn a_collection_starts_two_functions_of_a_solo_frame_like_in_qlc_5() {
    for (elsewhere, lights) in [
        (Elsewhere::GoesOn, (200, 100)),
        (Elsewhere::OnlyStartupStops, (200, 0)),
        (Elsewhere::Stops, (0, 0)),
    ] {
        let solo = changed(frame(None), |frame| {
            frame.solo = Some(Solo { elsewhere, ..Solo::default() });
        });
        let mut rig = Rig::new(vec![
            (DESK, solo),
            (A, button(DESK, Some(LOOK))),
            (B, button(DESK, Some(OTHER))),
        ]);
        rig.edit(Command::SetStartup(Some(OTHER)));
        rig.playback.act(LiveAction::Start(BOTH));
        rig.output();
        let output = rig.output();
        assert_eq!((output[DIMMER], output[DIMMER_2]), lights, "{elsewhere:?}");
    }
}

#[test]
fn the_last_of_two_buttons_pressed_at_once_wins_in_a_solo_frame() {
    let mut rig = Rig::new(vec![
        (DESK, solo(None, false)),
        (A, button(DESK, Some(LOOK))),
        (B, button(DESK, Some(OTHER))),
    ]);
    rig.playback.operate(DeskAction::Press(A));
    rig.after(DeskAction::Press(B));
    let output = rig.output();
    assert_eq!((output[DIMMER], output[DIMMER_2]), (0, 100));
    assert_eq!((rig.button(A), rig.button(B)), (ButtonState::Off, ButtonState::On));
}

#[test]
fn one_control_for_two_buttons_of_a_solo_frame_stops_both_like_in_qlc() {
    let mut rig = Rig::new(vec![
        (DESK, solo(None, false)),
        (A, button_for(DESK, toggle(LOOK), control(5))),
        (B, button_for(DESK, toggle(OTHER), control(5))),
    ]);
    rig.after(DeskAction::Input { universe: 0, channel: 5, value: 255 });
    let output = rig.output();
    assert_eq!((output[DIMMER], output[DIMMER_2]), (0, 0));
}

#[test]
fn a_button_in_a_solo_frame_takes_a_function_over() {
    let mut rig = Rig::new(vec![
        (DESK, frame(None)),
        (A, solo(Some(DESK), false)),
        (B, button(A, Some(LOOK))),
    ]);
    rig.playback.act(LiveAction::Start(BOTH));
    rig.output();
    assert_eq!(rig.button(B), ButtonState::Elsewhere);
    for _ in 0..2 {
        assert_eq!(rig.after(DeskAction::Press(B))[DIMMER], 200);
        assert_eq!(rig.button(B), ButtonState::On);
    }
}

#[test]
fn sliders_in_a_mixing_solo_frame_share_the_light() {
    let mut rig = Rig::new(vec![
        (DESK, solo(None, true)),
        (A, slider_for(DESK, starts(LOOK), Trigger::default())),
        (B, slider_for(DESK, starts(OTHER), Trigger::default())),
    ]);
    assert_eq!(rig.after(DeskAction::Move(A, 255))[DIMMER], 200);
    let output = rig.after(DeskAction::Move(B, 51));
    assert_eq!((output[DIMMER], output[DIMMER_2]), (160, 20));
    assert_eq!(rig.slider(A), 204);
    let output = rig.after(DeskAction::Move(B, 255));
    assert_eq!((output[DIMMER], output[DIMMER_2], rig.slider(A)), (0, 100, 0));
}

#[test]
fn a_slider_starts_its_function_and_follows_its_level() {
    let mut rig = Rig::new(vec![
        (DESK, frame(None)),
        (A, slider_for(DESK, starts(LOOK), control(1))),
        (B, button(DESK, Some(LOOK))),
    ]);
    rig.lights();
    assert_eq!(rig.input(1, 51)[DIMMER], 40);
    assert_eq!(rig.button(B), ButtonState::Elsewhere);
    assert_eq!(rig.lights(), [], "the fader of the controller is there already");
    let moved = rig.playback.take_moved_faders();
    let moved: Vec<_> = moved.iter().map(|it| (it.channel, it.signal.value)).collect();
    assert_eq!((moved, rig.playback.take_moved_faders()), (vec![(1, 51)], vec![]));
    rig.playback.act(LiveAction::Level(LOOK, 1.0));
    assert_eq!(rig.output()[DIMMER], 200);
    assert_eq!((rig.slider(A), rig.lights()), (255, vec![(1, 255)]));
    assert_eq!(rig.input(1, 0)[DIMMER], 0);
    assert_eq!(rig.button(B), ButtonState::Off);
    rig.after(DeskAction::Press(B));
    assert_eq!(rig.slider(A), 255);
}

#[test]
fn a_flashed_slider_goes_back() {
    let drives = SliderDrives::Function { function: Some(LOOK), flash: Some(control(1)) };
    let mut rig =
        Rig::new(vec![(DESK, frame(None)), (A, slider_for(DESK, drives, Trigger::default()))]);
    rig.after(DeskAction::Move(A, 51));
    assert_eq!(rig.input(1, 1)[DIMMER], 200);
    assert_eq!(rig.input(1, 0)[DIMMER], 40);
}

#[test]
fn a_level_slider_sets_channels() {
    let mut fader = slider(DESK, &[(PAR, 0), (PAR, 2)]);
    (level(&mut fader).low, level(&mut fader).high, level(&mut fader).value) = (100, 200, 150);
    let mut rig = Rig::new(vec![(DESK, frame(None)), (A, fader), (B, button(DESK, Some(LOOK)))]);
    let output = rig.output();
    assert_eq!((output[DIMMER], output[WHEEL]), (150, 150), "it starts with its saved value");
    let output = rig.after(DeskAction::Move(A, 255));
    assert_eq!((output[DIMMER], output[WHEEL]), (200, 200));
    // The latest value wins on the wheel, and the highest one on the dimmer.
    let output = rig.after(DeskAction::Press(B));
    assert_eq!((output[DIMMER], output[WHEEL]), (200, 50));
    let output = rig.after(DeskAction::Move(A, 120));
    assert_eq!((output[DIMMER], output[WHEEL]), (200, 50), "the scene holds the wheel");
    rig.edit(Command::PutFixture(PAR, fixture(100)));
    assert_eq!(rig.after(DeskAction::Press(B))[100], 120, "it goes along with its fixture");
    rig.edit(Command::RemoveWidget(A));
    assert_eq!(rig.output()[100], 0);
}

#[test]
fn a_slider_can_follow_its_channels_until_it_is_moved() {
    let mut fader = slider(DESK, &[(PAR, 0)]);
    level(&mut fader).follows = Some(control(1));
    let mut rig = Rig::new(vec![(DESK, frame(None)), (A, fader), (B, button(DESK, Some(LOOK)))]);
    rig.lights();
    assert_eq!(rig.after(DeskAction::Press(B))[DIMMER], 200);
    assert_eq!(rig.slider(A), 200);
    assert_eq!(rig.after(DeskAction::Move(A, 30))[DIMMER], 30, "it wins against higher values");
    assert_eq!(rig.lights(), [(1, 2)]);
    assert_eq!(rig.input(1, 127)[DIMMER], 200);
    assert_eq!((rig.slider(A), rig.lights()), (200, vec![(1, 1)]));
}

#[test]
fn a_colour_goes_to_the_channels_that_mix_it() {
    let mut fader = slider(DESK, &[(PAR, 0), (PAR, 1)]);
    level(&mut fader).colour = ClickAndGo::Rgb;
    let mut rig = Rig::new(vec![(DESK, frame(None)), (A, fader)]);
    let red = DIMMER + 1;
    let output = rig.after(DeskAction::Pick(A, 0x80_4000));
    assert_eq!((output[DIMMER], output[red]), (128, 128));
    assert_eq!(rig.after(DeskAction::Move(A, 64))[red], 64);
    assert_eq!(rig.after(DeskAction::Move(A, 255))[red], 255);
    assert_eq!(rig.after(DeskAction::Move(A, 0))[red], 0);
}

#[test]
fn a_submaster_dims_the_widgets_around_it() {
    let submaster = SliderDrives::Submaster { value: 255 };
    let mut rig = Rig::new(vec![
        (DESK, frame(None)),
        (A, slider_for(DESK, submaster, Trigger::default())),
        (B, button(DESK, Some(LOOK))),
        (C, frame(Some(DESK))),
        (WidgetId(4), slider(C, &[(PAR_2, 0)])),
        (WidgetId(5), slider_for(C, SliderDrives::Submaster { value: 128 }, Trigger::default())),
    ]);
    rig.playback.operate(DeskAction::Move(WidgetId(4), 200));
    let output = rig.after(DeskAction::Press(B));
    assert_eq!((output[DIMMER], output[DIMMER_2]), (200, 100));
    let output = rig.after(DeskAction::Move(A, 51));
    assert_eq!((output[DIMMER], output[DIMMER_2]), (40, 20));
    // A disabled frame catches up later.
    rig.after(DeskAction::Enable(C, false));
    assert_eq!(rig.after(DeskAction::Move(A, 255))[DIMMER_2], 20);
    assert_eq!(rig.after(DeskAction::Enable(C, true))[DIMMER_2], 100);
}

#[test]
fn only_the_open_page_reacts() {
    let pages = Pages {
        first: 0,
        wrap: true,
        next: control(8),
        previous: Trigger { key: Some("Left".into()), ..control(9) },
        pages: vec![
            Page { name: "1".into(), open: control(5) },
            Page { name: "2".into(), open: control(6) },
        ],
    };
    let mut rig = Rig::new(vec![
        (DESK, changed(frame(None), |frame| frame.pages = Some(pages))),
        (A, on_page(0, button_for(DESK, toggle(LOOK), control(1)))),
        (B, on_page(1, button_for(DESK, toggle(OTHER), control(1)))),
    ]);
    assert_eq!(rig.lights(), [(5, 2), (6, 1), (8, 0), (9, 0), (1, 1)]);
    let output = rig.input(1, 127);
    assert_eq!((output[DIMMER], output[DIMMER_2]), (200, 0));
    rig.lights();
    rig.input(8, 127);
    assert_eq!(rig.lights(), [(5, 1), (6, 2), (8, 1), (9, 1), (1, 1)]);
    assert_eq!(rig.input(1, 127)[DIMMER_2], 100);
    let page = |rig: &Rig| match rig.playback.desk()[&DESK].clone() {
        WidgetState::Frame { page, .. } => page,
        other => panic!("{other:?}"),
    };
    rig.input(8, 127);
    assert_eq!(page(&rig), 0, "after the last page comes the first");
    rig.after(DeskAction::Key { key: "Left".into(), down: true, page: None });
    assert_eq!(page(&rig), 1);
    rig.input(5, 127);
    assert_eq!(page(&rig), 0);
}

#[test]
fn a_key_only_counts_on_the_page_that_is_shown() {
    let on_f = || Trigger { control: None, key: Some("F".into()) };
    let flash =
        ButtonAction::Flash { function: Some(LOOK), level: None, force: false, on_top: false };
    let mut rig = Rig::new(vec![
        (DESK, frame(None)),
        (A, frame(Some(DESK))),
        (B, button_for(A, flash, on_f())),
        (C, frame(None)),
    ]);
    let mut key =
        |down, page| rig.after(DeskAction::Key { key: "F".into(), down, page })[DIMMER] > 0;
    assert!(!key(true, Some(C)));
    assert!(key(true, Some(DESK)));
    assert!(!key(false, Some(C)), "the page was changed while the key was held");
    assert!(key(true, None));
}

#[test]
fn letting_go_of_a_key_leaves_what_the_mouse_holds() {
    let flash = |function| ButtonAction::Flash {
        function: Some(function),
        level: None,
        force: false,
        on_top: false,
    };
    let on_f = Trigger { control: None, key: Some("F".into()) };
    let mut rig = Rig::new(vec![
        (DESK, frame(None)),
        (A, button_for(DESK, flash(LOOK), on_f.clone())),
        (B, frame(None)),
        (C, button_for(B, flash(OTHER), on_f)),
    ]);
    let key = |down| DeskAction::Key { key: "F".into(), down, page: Some(B) };
    rig.after(DeskAction::Press(A));
    let both = rig.after(key(true));
    assert_eq!((both[DIMMER], both[DIMMER_2]), (200, 100));
    let one = rig.after(key(false));
    assert_eq!((one[DIMMER], one[DIMMER_2]), (200, 0));
}

#[test]
fn nothing_works_in_a_disabled_frame() {
    let mut rig = Rig::new(vec![
        (DESK, frame(None)),
        (A, changed(frame(Some(DESK)), |frame| frame.enable = control(9))),
        (B, button_for(A, toggle(LOOK), control(1))),
    ]);
    rig.input(9, 127);
    rig.lights();
    assert_eq!(rig.input(1, 127)[DIMMER], 0);
    assert_eq!(rig.after(DeskAction::Press(B))[DIMMER], 0);
    rig.input(9, 127);
    assert_eq!(rig.lights(), [(9, 2), (1, 1)]);
    assert_eq!(rig.input(1, 127)[DIMMER], 200);
}

#[test]
fn a_fader_can_have_to_catch_the_slider_first() {
    let mut fader = slider_for(DESK, starts(LOOK), control(1));
    let WidgetKind::Slider(slider) = &mut fader.kind else { unreachable!() };
    (slider.catch, slider.inverted) = (true, false);
    let mut rig = Rig::new(vec![(DESK, frame(None)), (A, fader)]);
    rig.after(DeskAction::Move(A, 100));
    for (input, expected) in [(0, 100), (50, 100), (120, 120), (30, 30)] {
        rig.input(1, input);
        assert_eq!(rig.slider(A), expected);
    }
    // While the frame was off, nobody knew where the fader went.
    rig.after(DeskAction::Enable(DESK, false));
    rig.after(DeskAction::Enable(DESK, true));
    for (input, expected) in [(200, 30), (10, 10)] {
        rig.input(1, input);
        assert_eq!(rig.slider(A), expected);
    }
}

/// Somebody looked for a control, and what it was moved for is another console.
#[test]
fn a_fader_that_moved_without_the_show_has_to_come_back() {
    for (catch, inverted) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut fader = slider_for(DESK, starts(LOOK), control(1));
        let WidgetKind::Slider(slider) = &mut fader.kind else { unreachable!() };
        (slider.catch, slider.inverted) = (catch, inverted);
        let mut rig = Rig::new(vec![(DESK, frame(None)), (A, fader)]);
        let input = |value: u8| if inverted { 255 - value } else { value };
        rig.after(DeskAction::Move(A, 200));
        rig.playback.keep_out(0, 1, input(200));
        rig.playback.keep_out(0, 1, input(85));
        for (value, expected) in [(86, 200), (150, 200), (198, 198), (90, 90)] {
            rig.input(1, input(value));
            assert_eq!(rig.slider(A), expected, "{catch} {inverted}");
        }
    }
}

/// As long as its page is closed, nobody knows where the fader goes.
#[test]
fn a_fader_of_a_closed_page_has_to_catch_the_slider() {
    let mut fader = slider_for(DESK, starts(LOOK), control(1));
    let WidgetKind::Slider(slider) = &mut fader.kind else { unreachable!() };
    slider.catch = true;
    let pages = |frame: &mut Frame| {
        frame.pages = Some(Pages {
            pages: ["1", "2"]
                .map(|name| Page { name: name.into(), open: Trigger::default() })
                .into(),
            ..Pages::default()
        });
    };
    let mut rig = Rig::new(vec![(DESK, changed(frame(None), pages)), (A, on_page(0, fader))]);
    rig.after(DeskAction::Move(A, 200));
    rig.after(DeskAction::Turn(DESK, 1));
    rig.playback.keep_out(0, 1, 85);
    rig.input(1, 250);
    rig.after(DeskAction::Turn(DESK, 0));
    rig.input(1, 249);
    assert_eq!(rig.slider(A), 200);
}

#[test]
fn a_stick_that_is_let_go_while_somebody_looks_for_a_control_stops() {
    let mut rig = with_profile();
    rig.input(STICK, 255);
    rig.playback.keep_out(0, STICK, 127);
    let stopped = rig.slider(B);
    for _ in 0..10 {
        rig.output();
    }
    assert_eq!(rig.slider(B), stopped);
}

#[test]
fn an_encoder_knows_its_direction_after_somebody_looked_for_it() {
    let mut rig = with_profile();
    for _ in 0..3 {
        rig.input(WHEEL_KNOB, 65);
    }
    rig.playback.keep_out(0, WHEEL_KNOB, 1);
    assert_eq!(rig.slider(C), 30);
    rig.input(WHEEL_KNOB, 1);
    assert_eq!(rig.slider(C), 20);
}

/// A profile that came later says that its values are no places.
#[test]
fn an_encoder_does_not_have_to_come_back() {
    let mut rig = with_profile();
    let universe = rig.history.show().universes[&0].clone();
    rig.edit(Command::PutUniverse(0, Universe::default()));
    rig.after(DeskAction::Move(C, 200));
    rig.playback.keep_out(0, WHEEL_KNOB, 64);
    rig.edit(Command::PutUniverse(0, universe));
    rig.input(WHEEL_KNOB, 65);
    assert_eq!(rig.slider(C), 210);
}

#[test]
fn a_button_works_again_at_once_after_its_pad_was_looked_for() {
    let mut rig =
        Rig::new(vec![(DESK, frame(None)), (A, button_for(DESK, toggle(LOOK), control(1)))]);
    rig.playback.keep_out(0, 1, 127);
    rig.playback.keep_out(0, 1, 0);
    assert_eq!(rig.button(A), ButtonState::Off);
    assert_eq!(rig.input(1, 127)[DIMMER], 200);
}

#[test]
fn an_inverted_slider_lights_up_the_other_way_round() {
    let mut fader = slider(DESK, &[(PAR, 0)]);
    let WidgetKind::Slider(slider) = &mut fader.kind else { unreachable!() };
    (slider.inverted, slider.trigger) = (true, control(1));
    let SliderDrives::Level(level) = &mut slider.drives else { unreachable!() };
    (level.low, level.high, level.value) = (8, 134, 8);
    let mut rig = Rig::new(vec![(DESK, frame(None)), (A, fader)]);
    for (value, light) in [(134, 0), (8, 255), (95, 78)] {
        rig.after(DeskAction::Move(A, value));
        assert_eq!(rig.lights().last(), Some(&(1, light)));
    }
}

#[test]
fn an_inverted_slider_is_the_other_way_round_for_its_fader() {
    let mut fader = slider_for(DESK, starts(LOOK), control(1));
    let WidgetKind::Slider(slider) = &mut fader.kind else { unreachable!() };
    (slider.catch, slider.inverted) = (true, true);
    let mut rig = Rig::new(vec![(DESK, frame(None)), (A, fader)]);
    rig.lights();
    rig.after(DeskAction::Move(A, 100));
    assert_eq!(rig.lights(), [(1, 155)]);
    // It has to reach 155.
    for (input, expected) in [(0, 100), (100, 100), (160, 95), (255, 0)] {
        rig.input(1, input);
        assert_eq!(rig.slider(A), expected);
    }
}

#[test]
fn blackout_and_stop_all_have_buttons() {
    let stop = ButtonAction::StopAll { fade_out: 200 };
    let mut rig = Rig::new(vec![
        (DESK, frame(None)),
        (A, button_for(DESK, ButtonAction::Blackout, Trigger::default())),
        (B, button_for(DESK, stop, Trigger::default())),
    ]);
    rig.playback.act(LiveAction::Start(LOOK));
    assert_eq!(rig.after(DeskAction::Press(A))[DIMMER], 0);
    assert_eq!(rig.button(A), ButtonState::On);
    assert_eq!(rig.after(DeskAction::Press(A))[DIMMER], 200);
    assert_eq!(rig.after(DeskAction::Press(B))[DIMMER], 160);
    assert_eq!(rig.playback.state().active, []);
}

#[test]
fn an_edit_keeps_what_the_widgets_show() {
    let mut rig = Rig::new(vec![
        (DESK, frame(None)),
        (A, button(DESK, Some(LOOK))),
        (B, slider(DESK, &[(PAR_2, 0)])),
    ]);
    rig.after(DeskAction::Press(A));
    rig.after(DeskAction::Move(B, 77));
    rig.edit(Command::PutWidget(C, button(DESK, Some(OTHER))));
    assert_eq!(rig.output()[DIMMER_2], 77);
    assert_eq!((rig.button(A), rig.slider(B)), (ButtonState::On, 77));
    assert_eq!(rig.after(DeskAction::Press(A))[DIMMER], 0);
}

#[test]
fn changing_over_keeps_functions_and_what_both_consoles_have() {
    const ONLY_HERE: WidgetId = WidgetId(4);
    let mut rig = Rig::new(vec![
        (DESK, frame(None)),
        (A, button(DESK, Some(LOOK))),
        (B, slider(DESK, &[(PAR_2, 0)])),
        (ONLY_HERE, slider(DESK, &[(PAR_2, 1)])),
    ]);
    let mut spare =
        SpareConsole { widgets: rig.history.show().console.clone(), ..Default::default() };
    spare.widgets.remove(&ONLY_HERE);
    rig.edit(Command::SetSpare(Some(Box::new(spare))));
    rig.after(DeskAction::Press(A));
    rig.after(DeskAction::Move(B, 77));
    let before = rig.after(DeskAction::Move(ONLY_HERE, 88));
    let new = Command::PutWidget(C, button(DESK, Some(LOOK)));
    rig.edit(Command::InSpare(Box::new(new)));
    assert_eq!(rig.output(), before, "the spare console does not touch the light");
    assert!(!rig.playback.desk().contains_key(&C));

    rig.edit(Command::SwapConsoles);
    let output = rig.output();
    assert_eq!((output[DIMMER], output[DIMMER_2], output[DIMMER_2 + 1]), (200, 77, 0));
    assert_eq!((rig.button(A), rig.slider(B)), (ButtonState::On, 77));

    rig.edit(Command::SwapConsoles);
    assert_eq!(rig.output(), before, "going back brings back what was let go");
    assert_eq!(rig.slider(ONLY_HERE), 88);
    assert_eq!(rig.after(DeskAction::Press(A))[DIMMER], 0);
}

#[test]
fn what_the_other_console_will_show_is_known_before() {
    let look = button(DESK, Some(LOOK));
    let mut rig = Rig::new(vec![
        (DESK, frame(None)),
        (A, look.clone()),
        (B, slider(DESK, &[(PAR_2, 0)])),
        (C, slider(DESK, &[(PAR_2, 1)])),
    ]);
    let mut spare =
        SpareConsole { widgets: rig.history.show().console.clone(), ..Default::default() };
    spare.widgets.remove(&C);
    spare.widgets.insert(WidgetId(40), look);
    rig.edit(Command::SetSpare(Some(Box::new(spare))));
    rig.after(DeskAction::Press(A));
    rig.after(DeskAction::Move(B, 77));
    rig.after(DeskAction::Move(C, 88));
    let mut left = DeskState::new();
    for _ in 0..2 {
        let now = rig.playback.desk().clone();
        let show = rig.history.show();
        let mut other = show.clone();
        other.swap_consoles();
        let mut opened = Playback::default();
        opened.set_plan(Arc::new(Plan::new(&other)));
        let expected = desk_after_change_over(show, opened.desk(), &now, &left, |id| id == LOOK);
        left = now;
        rig.edit(Command::SwapConsoles);
        assert_eq!(*rig.playback.desk(), expected);
    }
}

#[test]
fn all_submasters_of_a_frame_count() {
    let half = SliderDrives::Submaster { value: 128 };
    let mut rig = Rig::new(vec![
        (DESK, frame(None)),
        (A, slider_for(DESK, half.clone(), Trigger::default())),
        (B, slider_for(DESK, half, Trigger::default())),
        (C, slider(DESK, &[(PAR, 0)])),
    ]);
    assert_eq!(rig.after(DeskAction::Move(C, 200))[DIMMER], 50);
    assert_eq!(rig.after(DeskAction::Move(A, 255))[DIMMER], 100);
}

#[test]
fn a_frame_that_is_off_keeps_the_level_it_had() {
    let off = |parent| changed(frame(Some(parent)), |frame| frame.enabled = false);
    let mut level_slider = slider(C, &[(PAR, 0)]);
    level(&mut level_slider).value = 200;
    let mut rig = Rig::new(vec![
        (DESK, frame(None)),
        (A, slider_for(DESK, SliderDrives::Submaster { value: 128 }, Trigger::default())),
        (B, off(DESK)),
        (C, off(B)),
        (WidgetId(4), level_slider),
    ]);
    // It was never on, so the submaster has not reached it.
    assert_eq!(rig.output()[DIMMER], 200);
    assert_eq!(rig.after(DeskAction::Enable(B, true))[DIMMER], 100);
}

#[test]
fn the_slider_on_top_sets_a_shared_channel() {
    let on_layer = |layer, value| {
        let mut widget = slider(DESK, &[(PAR, 2)]);
        level(&mut widget).value = value;
        Widget { layer, ..widget }
    };
    let mut rig = Rig::new(vec![(DESK, frame(None)), (A, on_layer(2, 80)), (B, on_layer(1, 30))]);
    assert_eq!(rig.output()[WHEEL], 80);
}

#[test]
fn a_blackout_is_dark_whatever_the_curves_say() {
    let mut rig = Rig::new(vec![]);
    let curve = Modifier { name: "Invert".into(), points: vec![(0, 255), (255, 0)] };
    let mut par = Fixture::clone(&rig.history.show().fixtures[&PAR]);
    par.modifiers.insert(0, curve.name.clone());
    par.modifiers.insert(2, curve.name.clone());
    rig.edit(Command::PutModifier(Arc::new(curve)));
    rig.edit(Command::PutFixture(PAR, par));
    rig.playback.act(LiveAction::Start(LOOK));
    let output = rig.output();
    assert_eq!((output[DIMMER], output[WHEEL]), (55, 205));
    rig.playback.act(LiveAction::Blackout(true));
    let output = rig.output();
    assert_eq!((output[DIMMER], output[WHEEL]), (0, 205));
}

/// A flash button that is held, in a frame of its own.
fn held_flash() -> Rig {
    let mut rig =
        Rig::new(vec![(DESK, frame(None)), (A, button_for(DESK, flash(LOOK), Trigger::default()))]);
    assert_eq!(rig.after(DeskAction::Press(A))[DIMMER], 200);
    rig
}

#[test]
fn a_flash_ends_when_its_button_is_removed() {
    let mut rig = held_flash();
    rig.edit(Command::RemoveWidget(A));
    assert_eq!(rig.output()[DIMMER], 0);

    let mut rig = held_flash();
    let commands = vec![Command::RemoveWidget(A), Command::RemoveFunction(BOTH)];
    let commands = commands.into_iter().chain([Command::RemoveFunction(LOOK)]).collect();
    rig.history.apply("test", "Remove both", commands).unwrap();
    rig.playback.set_plan(Arc::new(Plan::new(rig.history.show())));
    assert_eq!(rig.output()[DIMMER], 0);
}

#[test]
fn a_flash_ends_when_its_button_gets_another_function() {
    let mut rig = held_flash();
    rig.edit(Command::PutWidget(A, button_for(DESK, flash(OTHER), Trigger::default())));
    let output = rig.output();
    assert_eq!((output[DIMMER], output[DIMMER_2]), (0, 0));
    assert_eq!(rig.button(A), ButtonState::Off);
}

#[test]
fn a_flash_goes_on_when_its_button_only_looks_different() {
    let mut rig = held_flash();
    rig.edit(Command::PutWidget(A, button_for(DESK, flash(LOOK), control(1))));
    assert_eq!((rig.output()[DIMMER], rig.button(A)), (200, ButtonState::On));
    assert_eq!(rig.after(DeskAction::Release(A))[DIMMER], 0);
}

#[test]
fn a_flash_can_be_released_in_a_disabled_frame() {
    let mut rig = held_flash();
    rig.after(DeskAction::Enable(DESK, false));
    assert_eq!(rig.after(DeskAction::Release(A))[DIMMER], 0);
}

#[test]
fn a_flashed_slider_goes_back_when_it_is_removed() {
    let drives = SliderDrives::Function { function: Some(LOOK), flash: Some(control(1)) };
    let mut rig =
        Rig::new(vec![(DESK, frame(None)), (A, slider_for(DESK, drives, Trigger::default()))]);
    assert_eq!(rig.after(DeskAction::Press(A))[DIMMER], 200);
    rig.edit(Command::RemoveWidget(A));
    assert_eq!(rig.output()[DIMMER], 0);
}

#[test]
fn a_button_with_a_new_function_shows_the_state_of_that_one() {
    let mut rig = Rig::new(vec![(DESK, frame(None)), (A, button(DESK, Some(LOOK)))]);
    rig.after(DeskAction::Press(A));
    rig.edit(Command::PutWidget(A, button(DESK, Some(OTHER))));
    assert_eq!(rig.button(A), ButtonState::Off);
    rig.edit(Command::PutWidget(A, button(DESK, Some(LOOK))));
    assert_eq!(rig.button(A), ButtonState::Elsewhere);
}

#[test]
fn an_edited_submaster_counts_at_once() {
    let submaster = || slider_for(DESK, SliderDrives::Submaster { value: 0 }, Trigger::default());
    let mut rig = Rig::new(vec![
        (DESK, frame(None)),
        (A, submaster()),
        (B, button(DESK, Some(LOOK))),
        (C, slider(DESK, &[(PAR_2, 0)])),
    ]);
    rig.after(DeskAction::Press(B));
    let both = |rig: &mut Rig| {
        let output = rig.output();
        (output[DIMMER], output[DIMMER_2])
    };
    rig.after(DeskAction::Move(C, 100));
    assert_eq!(both(&mut rig), (0, 0));
    rig.edit(Command::RemoveWidget(A));
    assert_eq!(both(&mut rig), (200, 100));
    rig.edit(Command::PutWidget(A, submaster()));
    assert_eq!(both(&mut rig), (0, 0));
}

#[test]
fn impossible_limits_and_pages_are_refused() {
    let mut rig = Rig::new(vec![(DESK, frame(None))]);
    let mut refuse = |widget: Widget| {
        rig.history.apply("test", "Edit", vec![Command::PutWidget(A, widget)]).unwrap_err()
    };
    for (low, high, value) in [(200, 100, 150), (100, 200, 0)] {
        let mut widget = slider(DESK, &[(PAR, 0)]);
        *level(&mut widget) = Level { low, high, value, ..level(&mut widget).clone() };
        assert_eq!(refuse(widget), CommandError::SliderOutOfRange(A));
    }
    let pages = Pages {
        first: 1,
        wrap: true,
        next: Trigger::default(),
        previous: Trigger::default(),
        pages: vec![Page { name: "1".into(), open: Trigger::default() }],
    };
    let widget = changed(frame(Some(DESK)), |frame| frame.pages = Some(pages));
    assert_eq!(refuse(widget), CommandError::UnknownPage { frame: A, page: 1 });
}

#[test]
fn the_usual_pad_lights_change_for_all_buttons_but_the_exceptions() {
    let lights = |off, on, elsewhere| PadLights { off: Some(off), on: Some(on), elsewhere };
    let pad = |channel, lights| {
        let mut trigger = control(channel);
        trigger.control.as_mut().unwrap().feedback.set_lights(lights);
        trigger
    };
    let (dim, own) = (lights(1, 6, Some(10)), lights(0, 13, None));
    let widgets = vec![
        (DESK, frame(None)),
        (WidgetId(10), button_for(DESK, toggle(LOOK), pad(1, dim))),
        (WidgetId(11), button_for(DESK, toggle(OTHER), pad(2, dim))),
        (WidgetId(12), button_for(DESK, toggle(OTHER), pad(3, own))),
        // Most buttons count, not most widgets.
        (WidgetId(13), slider_for(DESK, SliderDrives::Submaster { value: 0 }, pad(4, own))),
        (WidgetId(14), slider_for(DESK, SliderDrives::Submaster { value: 0 }, pad(5, own))),
    ];
    let mut rig = Rig::new(widgets);
    rig.playback.take_lights();
    assert_eq!(PadLights::usual(rig.history.show(), false), Some(dim));
    let before = rig.history.show().clone();

    let new = lights(2, 5, Some(10));
    rig.history
        .apply(
            "test",
            "Lights",
            vec![Command::ChangePadLights { from: dim, to: new, by_layout: false }],
        )
        .unwrap();
    rig.playback.set_plan(Arc::new(Plan::new(rig.history.show())));
    let shown = rig.playback.take_lights();
    let of =
        |channel| shown.iter().find(|light| light.channel == channel).map(|light| light.signal);
    let signal = |value, variant| Some(Signal { value, variant: Some(variant) });
    assert_eq!((of(1), of(2)), (signal(1, 2), signal(1, 2)));
    let kept: Vec<_> = [12, 13, 14].map(WidgetId).into();
    let console = &rig.history.show().console;
    assert!(kept.iter().all(|id| console[id] == before.console[id]));

    rig.history.undo().unwrap();
    assert_eq!(rig.history.show(), &before);
}

#[test]
fn pad_lights_that_no_button_has_cannot_change() {
    let mut history = rig();
    let lights = PadLights { off: None, on: None, elsewhere: None };
    let error = history.apply(
        "test",
        "Lights",
        vec![Command::ChangePadLights { from: lights, to: lights, by_layout: false }],
    );
    assert_eq!(error, Err(CommandError::NoPads));
}

const PAD: u32 = 1;
const STICK: u32 = 2;
const WHEEL_KNOB: u32 = 3;

/// A button and two sliders for the dimmers, with a controller that has a profile.
fn with_profile() -> Rig {
    let own = Trigger {
        control: Some(Control { universe: 0, channel: PAD, feedback: Feedback::default() }),
        key: None,
    };
    let slides = |channel, fixture| {
        let mut slider = slider(DESK, &[(fixture, 0)]);
        let WidgetKind::Slider(kind) = &mut slider.kind else { panic!("not a slider") };
        kind.trigger = control(channel);
        slider
    };
    let mut rig = Rig::new(vec![
        (DESK, frame(None)),
        (A, button_for(DESK, toggle(LOOK), own)),
        (B, slides(STICK, PAR_2)),
        (C, slides(WHEEL_KNOB, PAR_2)),
    ]);
    let pad = ProfileControl {
        extra_press: true,
        off: 7,
        on: 9,
        variant: Some(6),
        ..ProfileControl::default()
    };
    let stick = ProfileControl {
        kind: ControlKind::Slider,
        relative: true,
        sensitivity: 16,
        ..ProfileControl::default()
    };
    let wheel =
        ProfileControl { kind: ControlKind::Encoder, sensitivity: 10, ..ProfileControl::default() };
    let profile = InputProfile {
        model: "Pad".into(),
        controls: [(PAD, pad), (STICK, stick), (WHEEL_KNOB, wheel)].into(),
        ..InputProfile::default()
    };
    let universe = Universe { profile: Some(profile.name()), ..Universe::default() };
    rig.edit(Command::PutProfile(Arc::new(profile)));
    rig.edit(Command::PutUniverse(0, universe));
    rig
}

#[test]
fn buttons_without_lights_of_their_own_get_those_of_the_profile() {
    let mut rig = with_profile();
    rig.output();
    rig.lights();
    rig.after(DeskAction::Press(A));
    let lights = rig.playback.take_lights();
    let signal = lights.iter().find(|light| light.channel == PAD).unwrap().signal;
    assert_eq!(signal, Signal { value: 9, variant: Some(6) });
}

#[test]
fn a_button_that_latches_presses_each_time() {
    let mut rig = with_profile();
    rig.input(PAD, 127);
    assert_eq!(rig.button(A), ButtonState::On);
    rig.input(PAD, 0);
    assert_eq!(rig.button(A), ButtonState::Off);
}

#[test]
fn an_encoder_steps_in_the_direction_it_is_turned() {
    let mut rig = with_profile();
    rig.input(WHEEL_KNOB, 65);
    rig.input(WHEEL_KNOB, 65);
    assert_eq!(rig.slider(C), 20);
    rig.input(WHEEL_KNOB, 1);
    assert_eq!(rig.slider(C), 10);
}

#[test]
fn an_encoder_that_repeats_its_value_goes_on_from_where_the_mouse_put_the_slider() {
    let mut rig = with_profile();
    for _ in 0..14 {
        rig.input(WHEEL_KNOB, 65);
    }
    assert_eq!(rig.slider(C), 140);
    rig.after(DeskAction::Move(C, 200));
    rig.input(WHEEL_KNOB, 65);
    assert_eq!(rig.slider(C), 210);
}

#[test]
fn a_slider_that_comes_back_does_not_move_by_itself() {
    let mut rig = with_profile();
    let slider = rig.history.show().console[&B].clone();
    rig.input(STICK, 255);
    rig.edit(Command::RemoveWidget(B));
    rig.edit(Command::PutWidget(B, slider));
    for _ in 0..5 {
        rig.output();
    }
    assert_eq!(rig.slider(B), 0);
}

#[test]
fn profiles_with_impossible_steps_do_no_harm() {
    for sensitivity in [i32::MIN, 0, i32::MAX] {
        let mut rig = with_profile();
        let name = rig.history.show().universes[&0].profile.clone().unwrap();
        let mut profile = InputProfile::clone(&rig.history.show().profiles[&name]);
        for control in profile.controls.values_mut() {
            control.sensitivity = sensitivity;
        }
        rig.edit(Command::PutProfile(Arc::new(profile)));
        for channel in [STICK, WHEEL_KNOB] {
            for value in [255, 255, 0, 0] {
                rig.input(channel, value);
                rig.output();
            }
        }
    }
}

#[test]
fn a_stick_moves_its_slider_until_it_is_let_go() {
    let mut rig = with_profile();
    let mut positions = Vec::new();
    // Full speed is 8 steps, every 50 ms.
    rig.input(STICK, 255);
    for _ in 0..4 {
        for _ in 0..5 {
            rig.output();
        }
        positions.push(rig.slider(B));
    }
    assert!(positions.is_sorted_by(|a, b| a < b), "{positions:?}");
    rig.input(STICK, 127);
    let stopped = rig.slider(B);
    for _ in 0..5 {
        rig.output();
    }
    assert_eq!(rig.slider(B), stopped);

    // From where the mouse put it.
    rig.after(DeskAction::Move(B, 100));
    rig.input(STICK, 0);
    for _ in 0..5 {
        rig.output();
    }
    assert!((50..100).contains(&rig.slider(B)), "{}", rig.slider(B));
}

#[test]
fn a_stick_does_not_move_a_slider_that_is_out_of_reach() {
    let mut rig = with_profile();
    rig.after(DeskAction::Enable(DESK, false));
    rig.input(STICK, 255);
    for _ in 0..5 {
        rig.output();
    }
    assert_eq!(rig.slider(B), 0);
    rig.after(DeskAction::Enable(DESK, true));
    rig.output();
    assert!(rig.slider(B) < 40, "it does not catch up: {}", rig.slider(B));
}

/// Two pages of a console that share control 1. Controls 8 and 9 and the key P open them.
fn two_pages() -> Rig {
    let opened_by = |channel, key: Option<&str>| {
        let enable = Trigger { key: key.map(Into::into), ..control(channel) };
        changed(frame(None), |frame| frame.enable = enable)
    };
    let flash =
        ButtonAction::Flash { function: Some(OTHER), level: None, force: false, on_top: false };
    Rig::new(vec![
        (DESK, opened_by(8, None)),
        (A, button_for(DESK, toggle(LOOK), control(1))),
        (B, opened_by(9, Some("P"))),
        (C, button_for(B, flash, control(1))),
    ])
}

fn is_open(rig: &Rig, id: WidgetId) -> bool {
    matches!(rig.playback.desk()[&id], WidgetState::Frame { open: true, enabled: true, .. })
}

#[test]
fn controls_only_count_on_the_page_that_is_open() {
    let mut rig = two_pages();
    assert!(is_open(&rig, DESK) && !is_open(&rig, B));
    assert_eq!(rig.lights(), [(8, 2), (1, 1), (9, 1)], "the pads that open pages are always lit");
    let both = rig.input(1, 127);
    assert_eq!((both[DIMMER], both[DIMMER_2]), (200, 0));
    rig.lights();

    rig.input(9, 127);
    rig.input(9, 0);
    assert!(is_open(&rig, B) && !is_open(&rig, DESK));
    assert_eq!(rig.lights(), [(8, 1), (9, 2), (1, 1)], "control 1 shows the button on this page");
    let both = rig.input(1, 127);
    assert_eq!((both[DIMMER], both[DIMMER_2]), (200, 100), "the look goes on");

    rig.after(DeskAction::OpenPage(DESK));
    assert!(is_open(&rig, DESK));
    let both = rig.input(1, 0);
    assert_eq!((both[DIMMER], both[DIMMER_2]), (200, 0), "letting go ends the flash");
    rig.after(DeskAction::Key { key: "P".into(), down: true, page: Some(DESK) });
    assert!(is_open(&rig, B));
    rig.after(DeskAction::OpenPage(A));
    assert!(is_open(&rig, B), "a button is no page");
    let mouse = rig.after(DeskAction::Press(A));
    assert_eq!(mouse[DIMMER], 0, "another window can show another page");
}

#[test]
fn the_open_page_stays_open_until_it_is_gone() {
    let mut rig = two_pages();
    rig.after(DeskAction::OpenPage(B));
    rig.edit(Command::PutWidget(WidgetId(20), frame(None)));
    assert!(is_open(&rig, B) && !is_open(&rig, WidgetId(20)));
    rig.edit(Command::RemoveWidget(B));
    assert!(is_open(&rig, DESK) && !is_open(&rig, WidgetId(20)));
}

#[test]
fn letting_go_only_ends_what_the_same_pad_holds() {
    let mut rig = two_pages();
    rig.edit(Command::PutWidget(A, button_for(DESK, flash(OTHER), control(2))));
    rig.after(DeskAction::OpenPage(B));
    assert_eq!(rig.input(1, 127)[DIMMER_2], 100);
    rig.input(2, 127);
    assert_eq!(rig.input(2, 0)[DIMMER_2], 100, "pad 2 belongs to the closed page");
    assert_eq!(rig.input(1, 0)[DIMMER_2], 0);
}

#[test]
fn a_stick_does_not_move_a_slider_on_a_closed_page() {
    let mut rig = with_profile();
    rig.edit(Command::PutWidget(WidgetId(20), frame(None)));
    rig.after(DeskAction::Move(B, 200));
    rig.input(STICK, 255);
    rig.after(DeskAction::OpenPage(WidgetId(20)));
    for _ in 0..5 {
        rig.output();
    }
    let before = rig.slider(B);
    assert!(before >= 200);
    rig.input(STICK, 127);
    rig.after(DeskAction::OpenPage(DESK));
    for _ in 0..5 {
        rig.output();
    }
    assert_eq!(rig.slider(B), before);
}

#[test]
fn a_frame_that_becomes_a_page_does_not_open() {
    let mut rig = two_pages();
    let id = WidgetId(0);
    let titled = changed(frame(None), |frame| frame.show_header = true);
    rig.edit(Command::PutWidget(id, titled));
    rig.after(DeskAction::OpenPage(B));
    rig.edit(Command::PutWidget(id, frame(None)));
    assert!(is_open(&rig, B) && !is_open(&rig, id));
}

#[test]
fn a_controller_and_a_slider_move_the_grand_master() {
    let slider = slider_for(DESK, SliderDrives::GrandMaster, control(1));
    let mut rig = Rig::new(vec![(DESK, frame(None)), (A, slider)]);
    let master = GrandMaster { control: Some((0, 7)), ..GrandMaster::default() };
    rig.edit(Command::SetGrandMaster(master));
    rig.playback.act(LiveAction::Start(LOOK));
    assert_eq!(rig.output()[DIMMER], 200);
    assert_eq!(rig.slider(A), 255);
    assert!(rig.lights().contains(&(7, 255)), "the fader gets its place at the start");

    assert_eq!(rig.input(7, 51)[DIMMER], 40);
    assert_eq!(rig.slider(A), 51);
    assert!(rig.lights().iter().all(|(channel, _)| *channel != 7), "that fader is there already");
    assert_eq!(rig.after(DeskAction::Move(A, 102))[DIMMER], 80);
    assert_eq!(rig.playback.state().grand_master, 102);
    assert!(rig.lights().contains(&(7, 102)));
    rig.playback.act(LiveAction::GrandMaster(255));
    rig.output();
    assert_eq!(rig.slider(A), 255);
    rig.lights();
    rig.playback.forget_lights(0);
    assert!(rig.lights().contains(&(7, 255)));

    rig.after(DeskAction::Move(A, 51));
    rig.edit(Command::PutWidget(
        A,
        slider_for(DESK, SliderDrives::Submaster { value: 255 }, control(1)),
    ));
    assert_eq!(
        rig.output()[DIMMER],
        40,
        "its place as the grand master is not that of a submaster"
    );
}
