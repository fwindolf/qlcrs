mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use qlcrs_core::*;

const TICK: Duration = Duration::from_millis(20);
const FIRST: FunctionId = FunctionId(1);
const SECOND: FunctionId = FunctionId(2);
const THIRD: FunctionId = FunctionId(3);
const CUES: FunctionId = FunctionId(4);

const DESK: WidgetId = WidgetId(0);
const LIST: WidgetId = WidgetId(1);
const OTHER: WidgetId = WidgetId(2);

/// Three dimmer levels that each stay until somebody goes on.
fn cues(timing: Timing) -> Function {
    let step = |function| ChaserStep { function, speed: Speed::default(), note: String::new() };
    let steps = [FIRST, SECOND, THIRD].map(step).to_vec();
    let speed = Speed { duration: FOREVER, ..Speed::default() };
    Function { speed, ..function(FunctionKind::Chaser(Chaser { steps, timing })) }
}

fn list() -> CueList {
    CueList { function: Some(CUES), ..CueList::default() }
}

fn show(list: CueList) -> History {
    let mut history = rig();
    let commands = vec![
        Command::PutFunction(FIRST, scene(&[(PAR, 0, 200)])),
        Command::PutFunction(SECOND, scene(&[(PAR, 0, 90)])),
        Command::PutFunction(THIRD, scene(&[(PAR, 0, 40)])),
        Command::PutFunction(CUES, cues(Timing::default())),
        Command::PutWidget(DESK, frame(None)),
        Command::PutWidget(LIST, widget(Some(DESK), WidgetKind::CueList(list))),
    ];
    history.apply("test", "Show", commands).unwrap();
    history
}

fn playing(show: &History) -> Playback {
    let mut playback = Playback::default();
    playback.set_plan(Arc::new(Plan::new(show.show())));
    playback
}

fn state(playback: &Playback) -> CueState {
    match playback.desk()[&LIST].clone() {
        WidgetState::CueList(state) => state,
        other => panic!("{other:?}"),
    }
}

/// Uses the list and returns the dimmer in the next tick.
fn after(playback: &mut Playback, action: CueAction) -> u8 {
    playback.operate(DeskAction::Cue(LIST, action));
    playback.tick(TICK)[0][0]
}

fn idle(playback: &mut Playback, ticks: usize) -> u8 {
    (0..ticks).map(|_| playback.tick(TICK)[0][0]).last().unwrap()
}

fn control(channel: u32) -> Trigger {
    let control = Control { universe: 0, channel, feedback: Feedback::default() };
    Trigger { control: Some(control), key: None }
}

fn input(playback: &mut Playback, channel: u32, value: u8) -> u8 {
    playback.operate(DeskAction::Input { universe: 0, channel, value });
    playback.tick(TICK)[0][0]
}

#[test]
fn next_and_previous_go_through_the_cues() {
    let mut playback = playing(&show(list()));
    assert_eq!(after(&mut playback, CueAction::Play), 200);
    assert_eq!(state(&playback).selected, Some(0));
    assert_eq!(after(&mut playback, CueAction::Next), 90);
    assert_eq!(after(&mut playback, CueAction::Next), 40);
    assert_eq!(after(&mut playback, CueAction::Next), 200);
    assert_eq!(after(&mut playback, CueAction::Previous), 40);
    assert_eq!(after(&mut playback, CueAction::Cue(1)), 90);
    let CueState { selected, current, playing, .. } = state(&playback);
    assert_eq!((selected, current, playing), (Some(1), 1, Playing::Running));
    assert_eq!(after(&mut playback, CueAction::Stop), 0);
    assert_eq!(state(&playback).playing, Playing::Stopped);
    // It goes on with the cue that it was at.
    assert_eq!(after(&mut playback, CueAction::Play), 90);
}

#[test]
fn a_backward_list_starts_at_its_end() {
    let mut history = show(list());
    let backward = Timing { backward: true, ..Timing::default() };
    history.apply("test", "Edit", vec![Command::PutFunction(CUES, cues(backward))]).unwrap();
    let mut playback = playing(&history);
    assert_eq!(after(&mut playback, CueAction::Next), 40);
    assert_eq!(after(&mut playback, CueAction::Next), 90);
    assert_eq!(after(&mut playback, CueAction::Previous), 40);
}

#[test]
fn what_next_does_while_nothing_runs_can_be_chosen() {
    let next = |skip| {
        let mut playback = playing(&show(CueList { skip, ..list() }));
        after(&mut playback, CueAction::Select(1));
        (after(&mut playback, CueAction::Next), state(&playback).selected)
    };
    assert_eq!(next(SkipWhenStopped::PlayFirst), (200, Some(0)));
    assert_eq!(next(SkipWhenStopped::PlayNext), (40, Some(2)));
    assert_eq!(next(SkipWhenStopped::Select), (0, Some(2)));
    assert_eq!(next(SkipWhenStopped::Nothing), (0, Some(1)));
}

#[test]
fn a_pause_holds_a_fade() {
    let mut history = show(list());
    let slow = with_fades(1000, 0, scene(&[(PAR, 0, 200)]));
    history.apply("test", "Edit", vec![Command::PutFunction(FIRST, slow)]).unwrap();
    let mut playback = playing(&history);
    after(&mut playback, CueAction::Play);
    let half = idle(&mut playback, 24);
    assert_eq!(half, 100);
    assert_eq!(after(&mut playback, CueAction::Play), half);
    assert_eq!(state(&playback).playing, Playing::Paused);
    assert_eq!(idle(&mut playback, 100), half);
    assert_eq!(after(&mut playback, CueAction::Play), 104);
    assert_eq!(idle(&mut playback, 24), 200);
}

#[test]
fn a_cue_chosen_during_a_pause_comes_after_it() {
    let mut playback = playing(&show(list()));
    after(&mut playback, CueAction::Play);
    after(&mut playback, CueAction::Play);
    assert_eq!(after(&mut playback, CueAction::Next), 200);
    assert_eq!(state(&playback).selected, Some(1));
    assert_eq!(after(&mut playback, CueAction::Play), 90);
    assert_eq!(state(&playback).playing, Playing::Running);
}

#[test]
fn the_second_button_can_be_the_one_that_pauses() {
    let mut playback = playing(&show(CueList { buttons: PlayButtons::PlayStop, ..list() }));
    after(&mut playback, CueAction::Play);
    after(&mut playback, CueAction::Stop);
    assert_eq!(state(&playback).playing, Playing::Paused);
    assert_eq!(after(&mut playback, CueAction::Play), 0);
    assert_eq!(state(&playback).playing, Playing::Stopped);
}

#[test]
fn a_paused_cue_still_fades_out_when_it_is_stopped() {
    let mut history = show(list());
    let slow = with_fades(0, 1000, scene(&[(PAR, 0, 200)]));
    history.apply("test", "Edit", vec![Command::PutFunction(FIRST, slow)]).unwrap();
    let mut playback = playing(&history);
    after(&mut playback, CueAction::Play);
    after(&mut playback, CueAction::Play);
    after(&mut playback, CueAction::Stop);
    assert_eq!(idle(&mut playback, 60), 0);
}

#[test]
fn a_pause_holds_every_cue_that_still_fades_out() {
    let mut history = show(list());
    let slow = with_fades(0, 1000, scene(&[(PAR, 0, 200)]));
    // Dark, so that only what is left of the first cue can be seen.
    let dark = [SECOND, THIRD].map(|id| Command::PutFunction(id, scene(&[(PAR, 0, 0)])));
    let commands = [vec![Command::PutFunction(FIRST, slow)], dark.to_vec()].concat();
    history.apply("test", "Edit", commands).unwrap();
    let mut playback = playing(&history);
    after(&mut playback, CueAction::Play);
    after(&mut playback, CueAction::Next);
    after(&mut playback, CueAction::Next);
    let held = after(&mut playback, CueAction::Play);
    assert!((150..200).contains(&held), "{held}");
    assert_eq!(idle(&mut playback, 100), held);
    after(&mut playback, CueAction::Play);
    assert_eq!(idle(&mut playback, 60), 0);
}

#[test]
fn a_cue_that_is_played_again_keeps_its_level() {
    let mut history = show(list());
    let submaster = slider_for(DESK, SliderDrives::Submaster { value: 255 }, Trigger::default());
    history.apply("test", "Edit", vec![Command::PutWidget(OTHER, submaster)]).unwrap();
    let mut playback = playing(&history);
    playback.operate(DeskAction::Move(OTHER, 51));
    assert_eq!(after(&mut playback, CueAction::Cue(0)), 40);
    assert_eq!(after(&mut playback, CueAction::Cue(0)), 40);
    assert_eq!(idle(&mut playback, 5), 40);
}

#[test]
fn the_crossfader_waits_for_the_cue_chosen_last() {
    let mut playback = playing(&show(CueList { side_fader: SideFader::Crossfade, ..list() }));
    after(&mut playback, CueAction::Play);
    playback.operate(DeskAction::Cue(LIST, CueAction::Cue(1)));
    assert_eq!((state(&playback).current, state(&playback).next), (1, Some(2)));
}

#[test]
fn a_crossfade_goes_from_cue_to_cue_and_back_up() {
    let mut playback = playing(&show(CueList { side_fader: SideFader::Crossfade, ..list() }));
    after(&mut playback, CueAction::Play);
    assert_eq!(state(&playback).next, Some(1));
    // 40% of the way from 200 to 90.
    assert_eq!(after(&mut playback, CueAction::Fade(60)), 156);
    assert_eq!(state(&playback).current, 0);
    assert_eq!(after(&mut playback, CueAction::Fade(0)), 90);
    let CueState { current, next, current_on_top, .. } = state(&playback);
    assert_eq!((current, next, current_on_top), (1, Some(2), false));
    // The fader is at the bottom, and the next cue comes when it goes up.
    assert_eq!(after(&mut playback, CueAction::Fade(100)), 40);
    assert_eq!(state(&playback).current, 2);
}

#[test]
fn a_crossfade_back_keeps_the_cue() {
    let mut playback = playing(&show(CueList { side_fader: SideFader::Crossfade, ..list() }));
    after(&mut playback, CueAction::Play);
    after(&mut playback, CueAction::Fade(30));
    assert_eq!(after(&mut playback, CueAction::Fade(100)), 200);
    assert_eq!(state(&playback).current, 0);
}

#[test]
fn a_cue_that_the_crossfader_starts_lasts_as_long_as_any_other() {
    let mut history = show(CueList { side_fader: SideFader::Crossfade, ..list() });
    let timed =
        Function { speed: Speed { duration: 200, ..Speed::default() }, ..cues(Timing::default()) };
    history.apply("test", "Edit", vec![Command::PutFunction(CUES, timed)]).unwrap();
    // How many ticks the second cue gives light for, alone.
    let ticks_of = |start: &dyn Fn(&mut Playback)| {
        let mut playback = playing(&history);
        start(&mut playback);
        (0..50).take_while(|_| idle(&mut playback, 1) == 90).count()
    };
    let pressed = ticks_of(&|playback| playback.operate(DeskAction::Cue(LIST, CueAction::Cue(1))));
    let faded = ticks_of(&|playback| {
        after(playback, CueAction::Play);
        playback.operate(DeskAction::Cue(LIST, CueAction::Fade(0)));
    });
    assert_eq!((pressed, faded), (9, 9));
}

#[test]
fn a_submaster_dims_both_cues_of_a_crossfade() {
    let mut history = show(CueList { side_fader: SideFader::Crossfade, ..list() });
    let submaster = slider_for(DESK, SliderDrives::Submaster { value: 255 }, Trigger::default());
    history.apply("test", "Edit", vec![Command::PutWidget(OTHER, submaster)]).unwrap();
    let mut playback = playing(&history);
    after(&mut playback, CueAction::Play);
    after(&mut playback, CueAction::Fade(10));
    assert_eq!(idle(&mut playback, 1), 101);
    playback.operate(DeskAction::Move(OTHER, 51));
    assert_eq!(idle(&mut playback, 1), 20);
}

#[test]
fn a_list_started_with_the_fader_down_starts_dark() {
    let mut playback = playing(&show(CueList { side_fader: SideFader::Crossfade, ..list() }));
    after(&mut playback, CueAction::Fade(3));
    assert_eq!(after(&mut playback, CueAction::Play), 6);
}

#[test]
fn each_place_of_a_step_fader_is_a_cue() {
    let mut playback = playing(&show(CueList { side_fader: SideFader::Steps, ..list() }));
    after(&mut playback, CueAction::Play);
    assert_eq!(state(&playback).fader, 255);
    assert_eq!(after(&mut playback, CueAction::Fade(150)), 90);
    // It stays where the hand is.
    assert_eq!(state(&playback).fader, 150);
    assert_eq!(after(&mut playback, CueAction::Fade(0)), 40);
    // The buttons take it along.
    after(&mut playback, CueAction::Next);
    assert_eq!(state(&playback).fader, 255);
}

#[test]
fn faders_of_a_controller_work_as_buttons() {
    let mut playback = playing(&show(CueList { next: control(1), play: control(2), ..list() }));
    playback.take_lights();
    assert_eq!(input(&mut playback, 2, 1), 200);
    let lights = playback.take_lights();
    assert_eq!(lights.iter().map(|light| light.signal.value).collect::<Vec<_>>(), [255]);
    assert_eq!(input(&mut playback, 1, 2), 90);
    // It trembles at the bottom, or goes on up.
    assert_eq!(input(&mut playback, 1, 0), 90);
    assert_eq!(input(&mut playback, 1, 90), 90);
    assert_eq!(input(&mut playback, 1, 0), 90);
    assert_eq!(input(&mut playback, 1, 90), 40);
}

#[test]
fn another_function_in_a_solo_frame_stops_the_list() {
    let mut history = show(list());
    let mut solo = frame(None);
    if let WidgetKind::Frame(frame) = &mut solo.kind {
        frame.solo = Some(Solo::default());
    }
    let commands = vec![
        Command::PutFunction(FunctionId(9), scene(&[(PAR_2, 0, 70)])),
        Command::PutWidget(DESK, solo),
        Command::PutWidget(OTHER, button(DESK, Some(FunctionId(9)))),
    ];
    history.apply("test", "Edit", commands).unwrap();
    let mut playback = playing(&history);
    after(&mut playback, CueAction::Play);
    playback.operate(DeskAction::Press(OTHER));
    assert_eq!(idle(&mut playback, 2), 0);
    assert_eq!(state(&playback).playing, Playing::Stopped);
    after(&mut playback, CueAction::Play);
    assert_eq!(playback.desk()[&OTHER], WidgetState::Button(ButtonState::Off));
}

fn edit(history: &mut History, playback: &mut Playback, command: Command) {
    history.apply("test", "Edit", vec![command]).unwrap();
    playback.set_plan(Arc::new(Plan::new(history.show())));
}

/// [`CUES`] with these functions.
fn cues_of(functions: &[FunctionId]) -> Command {
    let mut chaser = cues(Timing::default());
    let FunctionKind::Chaser(Chaser { steps, .. }) = &mut chaser.kind else { unreachable!() };
    let step = |&function| ChaserStep { function, speed: Speed::default(), note: String::new() };
    *steps = functions.iter().map(step).collect();
    Command::PutFunction(CUES, chaser)
}

#[test]
fn an_edit_during_a_pause_leaves_no_light_on() {
    let edits = [Command::RemoveFunction(CUES), cues_of(&[SECOND, THIRD])];
    for command in edits {
        let mut history = show(list());
        let slow = with_fades(0, 1000, scene(&[(PAR, 0, 200)]));
        history.apply("test", "Edit", vec![Command::PutFunction(FIRST, slow)]).unwrap();
        let mut playback = playing(&history);
        for action in [CueAction::Play, CueAction::Next, CueAction::Next, CueAction::Play] {
            after(&mut playback, action);
        }
        edit(&mut history, &mut playback, command);
        assert!(idle(&mut playback, 60) <= 40);
    }
}

#[test]
fn a_crossfade_between_equal_cues_stays_on() {
    let crossfade = CueList { side_fader: SideFader::Crossfade, ..list() };
    let mut history = show(crossfade);
    history.apply("test", "Edit", vec![cues_of(&[FIRST, FIRST, SECOND])]).unwrap();
    let mut playback = playing(&history);
    after(&mut playback, CueAction::Play);
    for position in [75, 50, 25, 0] {
        assert_eq!(after(&mut playback, CueAction::Fade(position)), 200, "{position}");
        assert_eq!(idle(&mut playback, 5), 200, "{position}");
    }
    assert_eq!(state(&playback).current, 1);
    assert_eq!(after(&mut playback, CueAction::Fade(100)), 90);
}

#[test]
fn a_sequence_changes_at_the_end_of_a_crossfade() {
    let mut history = show(CueList { side_fader: SideFader::Crossfade, ..list() });
    let step = |value| SequenceStep {
        values: Values::from([(PAR, [(0, value)].into())]),
        speed: Speed::default(),
        note: String::new(),
    };
    let steps = vec![step(100), step(60)];
    let sequence = Sequence { scene: FIRST, steps, timing: Timing::default() };
    let speed = Speed { duration: FOREVER, ..Speed::default() };
    let sequence = Function { speed, ..function(FunctionKind::Sequence(sequence)) };
    history.apply("test", "Edit", vec![Command::PutFunction(CUES, sequence)]).unwrap();
    let mut playback = playing(&history);
    for (action, dimmer) in [
        (CueAction::Play, 100),
        (CueAction::Fade(50), 100),
        (CueAction::Fade(100), 100),
        (CueAction::Fade(50), 100),
        (CueAction::Fade(0), 60),
    ] {
        after(&mut playback, action);
        assert_eq!(idle(&mut playback, 5), dimmer, "{action:?}");
    }
}

#[test]
fn a_crossfade_goes_to_the_next_cue_of_an_edited_list() {
    let mut history = show(CueList { side_fader: SideFader::Crossfade, ..list() });
    let mut playback = playing(&history);
    after(&mut playback, CueAction::Cue(1));
    edit(&mut history, &mut playback, cues_of(&[FIRST, SECOND]));
    assert_eq!(after(&mut playback, CueAction::Fade(0)), 200);
}

#[test]
fn a_crossfade_ends_after_a_cue_was_added_before_it() {
    let mut history = show(CueList { side_fader: SideFader::Crossfade, ..list() });
    let mut playback = playing(&history);
    after(&mut playback, CueAction::Play);
    after(&mut playback, CueAction::Fade(50));
    edit(&mut history, &mut playback, cues_of(&[THIRD, FIRST, SECOND, THIRD]));
    assert_eq!(state(&playback).current, 1);
    assert_eq!(after(&mut playback, CueAction::Fade(0)), 90);
    assert_eq!(idle(&mut playback, 5), 90);
}

#[test]
fn a_crossfade_goes_on_after_one_of_its_cues_was_deleted() {
    let mut history = show(CueList { side_fader: SideFader::Crossfade, ..list() });
    let mut playback = playing(&history);
    edit(&mut history, &mut playback, cues_of(&[FIRST, FIRST, SECOND]));
    after(&mut playback, CueAction::Play);
    assert_eq!(after(&mut playback, CueAction::Fade(50)), 200);
    edit(&mut history, &mut playback, cues_of(&[FIRST, SECOND]));
    assert_eq!(idle(&mut playback, 3), 100);
    after(&mut playback, CueAction::Fade(100));
    assert_eq!(after(&mut playback, CueAction::Fade(0)), 90);
}

#[test]
fn a_level_set_while_a_function_ends_is_forgotten() {
    let history = show(list());
    let mut playback = playing(&history);
    playback.act(LiveAction::Start(FIRST));
    assert_eq!(idle(&mut playback, 3), 200);
    playback.act(LiveAction::Stop(FIRST));
    playback.act(LiveAction::Level(FIRST, 0.2));
    idle(&mut playback, 3);
    playback.act(LiveAction::Start(FIRST));
    assert_eq!(idle(&mut playback, 3), 200);
}

#[test]
fn a_deleted_cue_does_not_change_the_one_that_runs() {
    let mut history = show(list());
    let mut playback = playing(&history);
    after(&mut playback, CueAction::Cue(2));
    edit(&mut history, &mut playback, cues_of(&[SECOND, THIRD]));
    assert_eq!(idle(&mut playback, 3), 40);
    assert_eq!(state(&playback).current, 1);
    assert_eq!(after(&mut playback, CueAction::Previous), 90);
}

#[test]
fn two_lists_of_a_chaser_follow_each_other() {
    let crossfade = CueList { side_fader: SideFader::Crossfade, ..list() };
    let mut history = show(crossfade.clone());
    let other = widget(Some(DESK), WidgetKind::CueList(crossfade));
    history.apply("test", "Edit", vec![Command::PutWidget(OTHER, other)]).unwrap();
    let mut playback = playing(&history);
    after(&mut playback, CueAction::Play);
    assert_eq!(after(&mut playback, CueAction::Fade(0)), 90);
    let WidgetState::CueList(other) = playback.desk()[&OTHER] else { panic!() };
    assert_eq!((other.current, other.next), (1, Some(2)));
}

#[test]
fn a_list_that_starts_again_at_once_keeps_its_level() {
    let mut history = show(list());
    let submaster = slider_for(DESK, SliderDrives::Submaster { value: 255 }, Trigger::default());
    history.apply("test", "Edit", vec![Command::PutWidget(OTHER, submaster)]).unwrap();
    let mut playback = playing(&history);
    playback.operate(DeskAction::Move(OTHER, 51));
    assert_eq!(after(&mut playback, CueAction::Play), 40);
    playback.operate(DeskAction::Cue(LIST, CueAction::Stop));
    after(&mut playback, CueAction::Play);
    assert_eq!(idle(&mut playback, 5), 40);
}

#[test]
fn a_button_held_during_a_restart_works_again() {
    let history = show(CueList { next: control(5), ..list() });
    let mut playback = playing(&history);
    assert_eq!(input(&mut playback, 5, 127), 200);
    let saved = serde_json::to_string(&playback.saved()).unwrap();
    let mut restored = Playback::default();
    let plan = Arc::new(Plan::new(history.show()));
    assert!(restored.restore(plan, serde_json::from_str(&saved).unwrap(), Duration::ZERO));
    assert_eq!(input(&mut restored, 5, 127), 90);
}

#[test]
fn an_edited_show_goes_on_with_the_cue_after_a_restart() {
    let history = show(list());
    let mut playback = playing(&history);
    after(&mut playback, CueAction::Cue(2));
    let mut restored = playing(&history);
    restored.restore_desk(true, playback.desk());
    restored.act(LiveAction::Start(CUES));
    restored.restore_cues(playback.desk());
    assert_eq!(idle(&mut restored, 3), 40);
    assert_eq!(state(&restored).current, 2);
}

#[test]
fn an_edit_and_a_deleted_chaser_are_survived() {
    let mut history = show(list());
    let mut playback = playing(&history);
    after(&mut playback, CueAction::Play);
    after(&mut playback, CueAction::Cue(2));
    let mut fewer = cues(Timing::default());
    if let FunctionKind::Chaser(chaser) = &mut fewer.kind {
        chaser.steps.pop();
    }
    history.apply("test", "Edit", vec![Command::PutFunction(CUES, fewer)]).unwrap();
    playback.set_plan(Arc::new(Plan::new(history.show())));
    assert!(state(&playback).selected.is_none_or(|cue| cue < 2));
    after(&mut playback, CueAction::Next);
    history.apply("test", "Delete", vec![Command::RemoveFunction(CUES)]).unwrap();
    playback.set_plan(Arc::new(Plan::new(history.show())));
    assert_eq!(after(&mut playback, CueAction::Play), 0);
    assert_eq!(state(&playback).playing, Playing::Stopped);
}

/// A fader that moved without the show, as while somebody looks for a control, comes back before it counts.
#[test]
fn a_fader_that_was_away_does_not_jump() {
    let list = CueList { side_fader: SideFader::Crossfade, fader: control(4), ..list() };
    let mut playback = playing(&show(list));
    after(&mut playback, CueAction::Play);
    input(&mut playback, 4, 200);
    let before = playback.desk().clone();
    playback.keep_out(0, 4, 90);
    input(&mut playback, 4, 95);
    assert_eq!(*playback.desk(), before);
    input(&mut playback, 4, 210);
    assert_ne!(*playback.desk(), before);
}
