//! Stories of `stories/desk.md`.

use qlcrs_core::*;

use super::stage::{PAR, PAR_2, Stage, TEN};
use crate::{Test, tests};

pub fn tests() -> Vec<Test> {
    tests![
        desk_channel,
        desk_reset_channel,
        desk_reset_universe,
        desk_channel_groups,
        stack_record_cue,
        stack_edit_cue,
        stack_order,
        stack_play,
        stack_playback_fader,
        stack_flash,
        stack_clone,
    ]
}

const FIRST: CueStackId = CueStackId(0);
const SECOND: CueStackId = CueStackId(1);

/// The dimmer of the first par.
const DIMMER: DmxChannel = DmxChannel(0);

fn act(stage: &mut Stage, action: SimpleDeskAction) {
    stage.engine.act_simple_desk(action);
}

fn set(stage: &mut Stage, channel: DmxChannel, value: u8) {
    act(stage, SimpleDeskAction::Set([(channel, value)].into()));
}

fn desk_channel() {
    let mut stage = Stage::new();
    stage.start(TEN);
    set(&mut stage, DIMMER, 5);
    assert_eq!(stage.play(0, 2), [5, 5]);
    stage.engine.events();
    assert_eq!(stage.engine.snapshot().simple_desk.values, [(DIMMER, 5)].into());
}

fn desk_reset_channel() {
    let mut stage = Stage::new();
    stage.start(TEN);
    set(&mut stage, DIMMER, 5);
    set(&mut stage, DmxChannel(1), 5);
    assert_eq!(stage.look(0), [5, 5]);
    act(&mut stage, SimpleDeskAction::Reset(DIMMER));
    assert_eq!(stage.look(0), [10, 5]);
}

fn desk_reset_universe() {
    let mut stage = Stage::new();
    stage.start(TEN);
    set(&mut stage, DIMMER, 5);
    set(&mut stage, DmxChannel(1), 5);
    stage.play(0, 1);
    act(&mut stage, SimpleDeskAction::ResetUniverse(0));
    assert_eq!(stage.look(0), [10, 0]);
}

fn desk_channel_groups() {
    let mut stage = Stage::new();
    let channels = vec![(PAR, 1), (PAR_2, 1)];
    let group = ChannelsGroup { channels, ..ChannelsGroup::default() };
    stage.edit(vec![Command::PutChannelsGroup(ChannelsGroupId(1), group)]);
    act(&mut stage, SimpleDeskAction::MoveGroup(ChannelsGroupId(1), 70));
    assert_eq!(stage.look::<12>(0)[1..], [70, 0, 0, 0, 0, 0, 0, 0, 0, 0, 70]);
}

/// Puts what the desk holds into a new cue at the end.
fn record(stage: &mut Stage) {
    stage.engine.events();
    let values = stage.engine.snapshot().simple_desk.values;
    let mut stack = stage.engine.show().cue_stacks.get(&FIRST).cloned().unwrap_or_default();
    stack.cues.push(Cue { values, ..Cue::default() });
    stage.edit(vec![Command::PutCueStack(FIRST, stack)]);
}

/// Two cues, with the dimmer at 100 and at 200.
fn with_cues() -> Stage {
    let mut stage = Stage::new();
    for value in [100, 200] {
        set(&mut stage, DIMMER, value);
        record(&mut stage);
    }
    act(&mut stage, SimpleDeskAction::ResetUniverse(0));
    assert_eq!(stage.play(0, 1), [0]);
    stage
}

fn edit(stage: &mut Stage, change: impl FnOnce(&mut Vec<Cue>)) {
    let mut stack = stage.engine.show().cue_stacks[&FIRST].clone();
    change(&mut stack.cues);
    stage.edit(vec![Command::PutCueStack(FIRST, stack)]);
}

fn stack_record_cue() {
    let mut stage = with_cues();
    act(&mut stage, SimpleDeskAction::NextCue(FIRST));
    assert_eq!(stage.play(0, 1), [100]);
}

fn stack_edit_cue() {
    let mut stage = with_cues();
    edit(&mut stage, |cues| {
        for cue in cues {
            cue.speed.fade_in = 200;
            cue.values.insert(DIMMER, 60);
        }
    });
    act(&mut stage, SimpleDeskAction::NextCue(FIRST));
    assert_eq!(stage.play(0, 3), [30, 60, 60]);
}

fn stack_order() {
    let mut stage = with_cues();
    edit(&mut stage, |cues| cues.reverse());
    act(&mut stage, SimpleDeskAction::NextCue(FIRST));
    assert_eq!(stage.play(0, 1), [200]);
    edit(&mut stage, |cues| drop(cues.remove(0)));
    act(&mut stage, SimpleDeskAction::NextCue(FIRST));
    assert_eq!(stage.play(0, 1), [100]);
}

fn stack_play() {
    let mut stage = with_cues();
    for (action, value) in [
        (SimpleDeskAction::NextCue(FIRST), 100),
        (SimpleDeskAction::NextCue(FIRST), 200),
        (SimpleDeskAction::PreviousCue(FIRST), 100),
        (SimpleDeskAction::StopCues(FIRST), 0),
    ] {
        act(&mut stage, action);
        assert_eq!(stage.play(0, 1), [value]);
    }
}

fn stack_playback_fader() {
    let mut stage = with_cues();
    for (level, value) in [(51, 20), (255, 100), (0, 0)] {
        act(&mut stage, SimpleDeskAction::MovePlayback(FIRST, level));
        assert_eq!(stage.play(0, 1), [value]);
    }
}

fn stack_flash() {
    let mut stage = with_cues();
    act(&mut stage, SimpleDeskAction::Flash(FIRST, true));
    assert_eq!(stage.play(0, 2), [100, 100]);
    act(&mut stage, SimpleDeskAction::Flash(FIRST, false));
    assert_eq!(stage.play(0, 1), [0]);
}

fn stack_clone() {
    let mut stage = with_cues();
    let stack = stage.engine.show().cue_stacks[&FIRST].clone();
    stage.edit(vec![Command::PutCueStack(SECOND, stack)]);
    edit(&mut stage, |cues| cues.clear());
    act(&mut stage, SimpleDeskAction::NextCue(SECOND));
    assert_eq!(stage.play(0, 1), [100]);
}
