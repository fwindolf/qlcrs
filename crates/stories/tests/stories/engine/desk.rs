//! Stories of `stories/desk.md`.

use qlcrs_core::*;

use super::stage::{IT, PAR, PAR_2, Stage, TEN, TWENTY, chaser, scene, slider, values, widget};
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
        dump_to_new_scene,
        dump_to_existing_scene,
        dump_some_channels,
        dump_to_widget,
    ]
}

const FIRST: CueStackId = CueStackId(0);
const SECOND: CueStackId = CueStackId(1);

/// The dimmer of the first par.
const DIMMER: DmxChannel = DmxChannel(0);

fn act(stage: &mut Stage, action: SimpleDeskAction) {
    stage.engine.act_simple_desk(None, action);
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

/// Keeps all that is on stage in a new scene.
fn all() -> Dump {
    Dump {
        scene: IT,
        name: Some("Kept".into()),
        channels: None,
        only_lit: false,
        chasers: Default::default(),
        widgets: Default::default(),
    }
}

fn dump(stage: &mut Stage, dump: &Dump) {
    let commands = dump.commands(stage.engine.show(), &stage.engine.stage_values());
    stage.edit(commands.unwrap());
}

/// A stage with 10 on the dimmer of the first par, from a function, and 70 on its red, from the desk.
fn lit() -> Stage {
    let mut stage = Stage::new();
    stage.start(TEN);
    set(&mut stage, DmxChannel(1), 70);
    stage.play(0, 1);
    stage
}

fn kept(stage: &Stage) -> Values {
    stage.engine.show().functions[&IT].scene().unwrap().values.clone()
}

fn dump_to_new_scene() {
    let mut stage = lit();
    let before = stage.engine.frames()[0];
    stage.engine.act(LiveAction::GrandMaster(100));
    stage.play(0, 1);
    assert_ne!(stage.engine.frames()[0], before);
    dump(&mut stage, &all());
    stage.stop(TEN);
    act(&mut stage, SimpleDeskAction::ResetUniverse(0));
    assert_eq!(stage.look(0), [0, 0]);
    stage.engine.act(LiveAction::GrandMaster(255));
    stage.start(IT);
    stage.play(0, 1);
    assert_eq!(stage.engine.frames()[0], before, "the grand master does not count twice");
}

fn dump_to_existing_scene() {
    let mut stage = lit();
    stage.put(scene(&[(PAR, 0, 200), (PAR, 2, 30)]));
    let over = Dump { name: None, ..all() };
    dump(&mut stage, &Dump { only_lit: true, ..over.clone() });
    assert_eq!(kept(&stage), values(&[(PAR, 0, 10), (PAR, 1, 70), (PAR, 2, 30)]));
    dump(&mut stage, &over);
    assert_eq!(kept(&stage)[&PAR], [(0, 10), (1, 70), (2, 0), (3, 0), (4, 0)].into());
    let missing = Dump { scene: FunctionId(99), ..over };
    assert_eq!(missing.commands(stage.engine.show(), &Values::new()), None);
}

fn dump_some_channels() {
    let mut stage = lit();
    let channels = Some([(PAR, 1), (PAR, 2), (PAR_2, 0)].into());
    let some = Dump { channels, ..all() };
    dump(&mut stage, &some);
    assert_eq!(kept(&stage), values(&[(PAR, 1, 70), (PAR, 2, 0), (PAR_2, 0, 0)]));
    stage.edit(vec![Command::RemoveFunction(IT)]);
    dump(&mut stage, &Dump { only_lit: true, ..some });
    assert_eq!(kept(&stage), values(&[(PAR, 1, 70)]));

    // Somebody else edits the show before the values are used.
    let seen = stage.engine.stage_values();
    stage.edit(vec![Command::RemoveFunction(IT), Command::RemoveFixture(PAR_2)]);
    stage.change_fixture(PAR, |par| par.mode = "Small".into());
    let lit = Dump { only_lit: true, ..all() };
    stage.edit(lit.commands(stage.engine.show(), &seen).unwrap());
    assert_eq!(kept(&stage), values(&[(PAR, 0, 10)]));
}

fn dump_to_widget() {
    const STEPS: FunctionId = FunctionId(20);
    const FRAME: WidgetId = WidgetId(1);
    const BUTTON: WidgetId = WidgetId(2);
    const SLIDER: WidgetId = WidgetId(3);
    const DARK: WidgetId = WidgetId(4);
    const FLASH: WidgetId = WidgetId(5);
    let button = |action| {
        let trigger = Trigger::default();
        widget(Some(FRAME), WidgetKind::Button(Button { action, trigger, icon: None }))
    };
    let empty = ButtonAction::Toggle { function: None, level: None };
    let flash =
        |function| ButtonAction::Flash { function, level: Some(50), force: true, on_top: true };
    let starts = SliderDrives::Function { function: Some(TEN), flash: None };
    let mut stage = lit();
    stage.edit(vec![
        Command::PutFunction(STEPS, chaser(&[TEN, TWENTY], RunOrder::Loop, false)),
        Command::PutWidget(FRAME, widget(None, WidgetKind::Frame(Frame::default()))),
        Command::PutWidget(BUTTON, button(empty)),
        Command::PutWidget(SLIDER, slider(Some(FRAME), starts)),
        Command::PutWidget(FLASH, button(flash(Some(TWENTY)))),
        Command::PutWidget(DARK, button(ButtonAction::Blackout)),
    ]);
    let chasers = [STEPS].into();
    dump(&mut stage, &Dump { chasers, widgets: [BUTTON, SLIDER, DARK, FLASH].into(), ..all() });
    let show = stage.engine.show();
    assert_eq!(show.functions[&STEPS].children(), [TEN, TWENTY, IT]);
    for id in [BUTTON, SLIDER, FLASH] {
        assert_eq!(show.console[&id].function(), Some(IT));
        assert_eq!(show.console[&id].caption, "Kept");
    }
    let WidgetKind::Button(button) = &show.console[&FLASH].kind else { unreachable!() };
    assert_eq!(button.action, flash(Some(IT)));
    assert_ne!(show.console[&DARK].caption, "Kept");
}
