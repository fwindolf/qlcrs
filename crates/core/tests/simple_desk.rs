mod common;

use std::sync::Arc;
use std::time::Duration;

use common::{PAR, PAR_2, rig, scene};
use qlcrs_core::*;

const TICK: Duration = Duration::from_millis(20);
const SCENE: FunctionId = FunctionId(1);
const STACK: CueStackId = CueStackId(0);
const REDS: ChannelsGroupId = ChannelsGroupId(1);

/// The dimmer, red and wheel of the first par.
const DIMMER: DmxChannel = DmxChannel(0);
const RED: DmxChannel = DmxChannel(1);
const WHEEL: DmxChannel = DmxChannel(2);

fn cue(values: &[(DmxChannel, u8)]) -> Cue {
    Cue { values: values.iter().copied().collect(), ..Cue::default() }
}

fn stack(cues: Vec<Cue>) -> CueStack {
    CueStack { cues, ..CueStack::default() }
}

fn show(cues: Vec<Cue>) -> History {
    let mut history = rig();
    let reds = ChannelsGroup {
        channels: vec![(PAR, 1), (PAR_2, 1)],
        input: Some(GroupInput { universe: 0, channel: 5 }),
        ..ChannelsGroup::default()
    };
    let commands = vec![
        Command::PutFunction(SCENE, scene(&[(PAR, 0, 100), (PAR, 2, 30)])),
        Command::PutChannelsGroup(REDS, reds),
        Command::PutCueStack(STACK, stack(cues)),
    ];
    history.apply("test", "Add", commands).unwrap();
    history
}

fn playing(history: &History) -> Playback {
    let mut playback = Playback::default();
    playback.set_plan(Arc::new(Plan::new(history.show())));
    playback.tick(TICK);
    playback
}

/// The first par and the red of the second one in the tick after the action.
fn after(playback: &mut Playback, action: SimpleDeskAction) -> [u8; 4] {
    playback.act_simple_desk(None, action);
    look(playback)
}

fn look(playback: &mut Playback) -> [u8; 4] {
    let frame = playback.tick(TICK)[0];
    [frame[0], frame[1], frame[2], frame[11]]
}

fn set(values: &[(DmxChannel, u8)]) -> SimpleDeskAction {
    SimpleDeskAction::Set(values.iter().copied().collect())
}

fn playback_state(playback: &Playback) -> CuePlayback {
    playback.simple_desk().playbacks.get(&STACK).copied().unwrap_or_default()
}

#[test]
fn wins_over_everything_that_plays() {
    let mut playback = playing(&show(vec![]));
    playback.act(LiveAction::Start(SCENE));
    assert_eq!(look(&mut playback), [100, 0, 30, 0]);
    assert_eq!(after(&mut playback, set(&[(DIMMER, 20), (WHEEL, 40)])), [20, 0, 40, 0]);
    assert_eq!(after(&mut playback, SimpleDeskAction::Reset(DIMMER)), [100, 0, 40, 0]);
    let replace = SimpleDeskAction::Replace([(RED, 50)].into());
    assert_eq!(after(&mut playback, replace), [100, 50, 30, 0]);
    playback.act(LiveAction::Stop(SCENE));
    look(&mut playback);
    assert_eq!(playback.simple_desk().values, [(RED, 50)].into());
}

#[test]
fn a_reset_goes_back_to_the_defaults() {
    let mut playback = playing(&show(vec![]));
    after(&mut playback, set(&[(DIMMER, 20), (WHEEL, 40)]));
    assert_eq!(after(&mut playback, SimpleDeskAction::Reset(WHEEL)), [20, 0, 7, 0]);
    after(&mut playback, set(&[(WHEEL, 40)]));
    assert_eq!(after(&mut playback, SimpleDeskAction::ResetUniverse(0)), [0, 0, 7, 0]);
    // Nothing held it, so it had better stay as it is than go dark.
    playback.act(LiveAction::Start(SCENE));
    look(&mut playback);
    assert_eq!(after(&mut playback, SimpleDeskAction::Reset(DIMMER)), [100, 0, 30, 0]);
}

#[test]
fn sends_channels_that_have_no_fixture() {
    let mut playback = playing(&show(vec![]));
    let used = playback.used_channels(0);
    playback.act_simple_desk(None, set(&[(DmxChannel(300), 9), (DmxChannel(4 * 512), 9)]));
    assert_eq!(playback.tick(TICK)[0][300], 9);
    assert_eq!(playback.simple_desk().values.len(), 1, "there is no fifth universe");
    assert!(used < 300);
    assert_eq!(playback.used_channels(0), 301);
    assert_eq!(playback.patched_channels(0), used);
    playback.act_simple_desk(None, SimpleDeskAction::Reset(DmxChannel(300)));
    assert_eq!(playback.tick(TICK)[0][300], 0);
    assert_eq!(playback.used_channels(0), 301, "the device has to hear about the 0");
}

#[test]
fn a_controller_moves_groups_while_the_show_is_designed() {
    let mut playback = playing(&show(vec![]));
    let input = |playback: &mut Playback, value| {
        playback.operate(DeskAction::Input { universe: 0, channel: 5, value });
        look(playback)
    };
    assert_eq!(input(&mut playback, 80), [0, 80, 7, 80]);
    assert_eq!(after(&mut playback, SimpleDeskAction::MoveGroup(REDS, 60)), [0, 60, 7, 60]);
    playback.act(LiveAction::Operate(true));
    assert_eq!(input(&mut playback, 10), [0, 60, 7, 60]);
}

#[test]
fn the_fader_of_a_group_goes_back_once_its_channels_are_let_go() {
    let mut playback = playing(&show(vec![]));
    let level = |playback: &Playback| playback.simple_desk().groups.get(&REDS).copied();
    for (reset, left) in [
        (SimpleDeskAction::Reset(RED), Some(90)),
        (SimpleDeskAction::ResetUniverse(0), None),
        (SimpleDeskAction::Replace([(DIMMER, 1)].into()), None),
    ] {
        after(&mut playback, SimpleDeskAction::MoveGroup(REDS, 90));
        assert_eq!(level(&playback), Some(90));
        after(&mut playback, reset);
        assert_eq!(level(&playback), left);
    }
}

#[test]
fn cues_fade_into_each_other() {
    let speed = Speed { fade_in: 40, fade_out: 80, duration: 0 };
    let first = Cue { speed, ..cue(&[(DIMMER, 80), (WHEEL, 90)]) };
    let mut playback = playing(&show(vec![first, cue(&[(RED, 200)])]));
    assert_eq!(after(&mut playback, SimpleDeskAction::NextCue(STACK)), [40, 0, 48, 0]);
    assert_eq!(look(&mut playback), [80, 0, 90, 0]);
    let expected = CuePlayback { level: 255, cue: Some(0), is_flashing: false };
    assert_eq!(playback_state(&playback), expected);
    // The wheel stays, and the dimmer takes the fade out of its cue.
    assert_eq!(after(&mut playback, SimpleDeskAction::NextCue(STACK)), [60, 200, 90, 0]);
    assert_eq!(look(&mut playback), [40, 200, 90, 0]);
    after(&mut playback, SimpleDeskAction::NextCue(STACK));
    assert_eq!(playback_state(&playback).cue, Some(0), "it starts again after the last cue");
    after(&mut playback, SimpleDeskAction::StopCues(STACK));
    assert_eq!(look(&mut playback), [0, 0, 90, 0]);
    assert_eq!(playback_state(&playback), CuePlayback::default());
    after(&mut playback, SimpleDeskAction::PreviousCue(STACK));
    assert_eq!(playback_state(&playback).cue, Some(1), "the last one");
}

#[test]
fn the_fader_starts_dims_and_stops_a_stack() {
    let mut playback = playing(&show(vec![cue(&[(DIMMER, 200)]), cue(&[(DIMMER, 100)])]));
    let level = |level| SimpleDeskAction::MovePlayback(STACK, level);
    assert_eq!(after(&mut playback, level(51)), [40, 0, 7, 0]);
    assert_eq!(after(&mut playback, level(102)), [80, 0, 7, 0]);
    assert_eq!(after(&mut playback, SimpleDeskAction::NextCue(STACK)), [40, 0, 7, 0]);
    assert_eq!(after(&mut playback, level(0)), [0, 0, 7, 0]);
    assert_eq!(playback_state(&playback), CuePlayback::default());
    let without_cues = SimpleDeskAction::NextCue(CueStackId(9));
    assert_eq!(after(&mut playback, without_cues), [0, 0, 7, 0]);
}

#[test]
fn a_flash_shows_the_first_cue() {
    let mut playback = playing(&show(vec![cue(&[(DIMMER, 200)]), cue(&[(RED, 100)])]));
    let flash = |on| SimpleDeskAction::Flash(STACK, on);
    assert_eq!(after(&mut playback, flash(true)), [200, 0, 7, 0]);
    assert_eq!(after(&mut playback, flash(false)), [0, 0, 7, 0]);
    // What runs is still there afterwards.
    after(&mut playback, SimpleDeskAction::PreviousCue(STACK));
    assert_eq!(after(&mut playback, flash(true)), [200, 100, 7, 0]);
    assert_eq!(after(&mut playback, flash(false)), [0, 100, 7, 0]);
}

#[test]
fn an_edit_does_not_disturb_what_runs() {
    let (first, second) = (cue(&[(DIMMER, 200)]), cue(&[(RED, 100)]));
    let mut history = show(vec![first.clone(), second.clone()]);
    let mut playback = playing(&history);
    after(&mut playback, set(&[(WHEEL, 50)]));
    after(&mut playback, SimpleDeskAction::PreviousCue(STACK));
    let mut edit = |playback: &mut Playback, command| {
        history.apply("test", "Edit", vec![command]).unwrap();
        playback.set_plan(Arc::new(Plan::new(history.show())));
        look(playback)
    };
    let longer = stack(vec![first.clone(), cue(&[(DIMMER, 1)]), second]);
    assert_eq!(edit(&mut playback, Command::PutCueStack(STACK, longer)), [0, 100, 50, 0]);
    assert_eq!(playback_state(&playback).cue, Some(2), "it follows its cue");
    edit(&mut playback, Command::PutCueStack(STACK, stack(vec![first])));
    assert_eq!(playback_state(&playback).cue, Some(0));
    assert_eq!(edit(&mut playback, Command::RemoveCueStack(STACK)), [0, 0, 50, 0]);
    assert_eq!(playback_state(&playback), CuePlayback::default());
}

#[test]
fn goes_on_after_a_restart() {
    let speed = Speed { fade_in: 100, ..Speed::default() };
    let history = show(vec![cue(&[(RED, 9)]), Cue { speed, ..cue(&[(DIMMER, 200)]) }]);
    let mut playback = playing(&history);
    after(&mut playback, set(&[(WHEEL, 50), (DmxChannel(300), 9)]));
    after(&mut playback, SimpleDeskAction::PreviousCue(STACK));
    after(&mut playback, SimpleDeskAction::Flash(STACK, true));

    let saved = serde_json::to_string(&playback.saved()).unwrap();
    let mut same = Playback::default();
    let plan = Arc::new(Plan::new(history.show()));
    assert!(same.restore(plan, serde_json::from_str(&saved).unwrap(), Duration::ZERO));
    let was = after(&mut playback, SimpleDeskAction::Flash(STACK, false));
    assert_eq!(look(&mut same), was, "nobody holds the button any more");
    assert_eq!(same.used_channels(0), 301);

    // In a changed show, its values and the cue come back.
    let mut other = playing(&history);
    other.restore_simple_desk(playback.simple_desk());
    for _ in 0..5 {
        look(&mut other);
    }
    assert_eq!(look(&mut other), [200, 0, 50, 0]);
    assert_eq!(playback_state(&other), playback_state(&playback));
}

#[test]
fn wins_over_a_flash() {
    let mut history = show(vec![]);
    let action =
        ButtonAction::Flash { function: Some(SCENE), level: None, force: true, on_top: true };
    let (desk, button) = (WidgetId(0), WidgetId(1));
    let put = vec![
        Command::PutWidget(desk, common::frame(None)),
        Command::PutWidget(button, common::button_for(desk, action, Trigger::default())),
    ];
    history.apply("test", "Add", put).unwrap();
    let mut playback = playing(&history);
    playback.operate(DeskAction::Press(button));
    assert_eq!(look(&mut playback), [100, 0, 30, 0]);
    assert_eq!(after(&mut playback, set(&[(DIMMER, 20), (WHEEL, 40)])), [20, 0, 40, 0]);
}

#[test]
fn a_stack_fades_out_after_its_end_and_after_a_flash() {
    let speed = Speed { fade_out: 40, ..Speed::default() };
    let mut history = show(vec![]);
    let slow = CueStack { speed, ..stack(vec![cue(&[(DIMMER, 200)])]) };
    history.apply("test", "Edit", vec![Command::PutCueStack(STACK, slow)]).unwrap();
    let flash = |on| SimpleDeskAction::Flash(STACK, on);
    for (start, end) in [
        (SimpleDeskAction::NextCue(STACK), SimpleDeskAction::StopCues(STACK)),
        (flash(true), flash(false)),
    ] {
        let mut playback = playing(&history);
        assert_eq!(after(&mut playback, start.clone())[0], 200);
        assert_eq!(after(&mut playback, end)[0], 100);
        assert_eq!(after(&mut playback, start.clone())[0], 200, "{start:?} again");
    }
}

#[test]
fn a_flash_ends_with_its_stack() {
    let mut history = show(vec![cue(&[(DIMMER, 200)])]);
    let mut playback = playing(&history);
    after(&mut playback, SimpleDeskAction::Flash(STACK, true));
    history.apply("test", "Remove", vec![Command::RemoveCueStack(STACK)]).unwrap();
    playback.set_plan(Arc::new(Plan::new(history.show())));
    assert_eq!(after(&mut playback, SimpleDeskAction::Flash(STACK, false))[0], 0);
    history.undo().unwrap();
    playback.set_plan(Arc::new(Plan::new(history.show())));
    assert_eq!(look(&mut playback)[0], 0);
}

#[test]
fn a_running_cue_follows_the_fixture() {
    let mut history = show(vec![cue(&[(RED, 200)])]);
    let mut playback = playing(&history);
    after(&mut playback, SimpleDeskAction::MovePlayback(STACK, 51));
    assert_eq!(look(&mut playback)[1], 40);
    let mut wheel = common::par();
    wheel.channels[1].group = ChannelGroup::Colour;
    wheel.channels[1].colour = None;
    let put = Command::PutDefinition(Arc::new(wheel));
    history.apply("test", "Edit", vec![put]).unwrap();
    playback.set_plan(Arc::new(Plan::new(history.show())));
    assert_eq!(look(&mut playback)[1], 200, "the level only dims intensities");
}

#[test]
fn a_reset_of_the_universe_also_clears_what_others_left() {
    let mut playback = playing(&show(vec![]));
    playback.act(LiveAction::Start(SCENE));
    look(&mut playback);
    playback.act(LiveAction::Stop(SCENE));
    assert_eq!(look(&mut playback), [0, 0, 30, 0]);
    assert_eq!(after(&mut playback, SimpleDeskAction::ResetUniverse(0)), [0; 4]);
}

#[test]
fn a_new_show_has_four_universes() {
    let mut playback = playing(&History::default());
    let values = [(DmxChannel(0), 9), (DmxChannel(4 * 512 - 1), 8), (DmxChannel(4 * 512), 7)];
    playback.act_simple_desk(None, set(&values));
    let frames = playback.tick(TICK);
    assert_eq!((frames.len(), frames[0][0], frames[3][511]), (4, 9, 8));
}
