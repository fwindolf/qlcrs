//! Colours that are chosen in one place and used by many scenes.

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use qlcrs_core::LiveAction::*;
use qlcrs_core::*;

const LAMP: FixtureId = FixtureId(10);
const FILTERS: FixtureId = FixtureId(11);
const ONE: CentralColourId = CentralColourId(1);
const TWO: CentralColourId = CentralColourId(2);
const WASH: FunctionId = FunctionId(1);
const STEPS: FunctionId = FunctionId(2);
const BOUND: FunctionId = FunctionId(3);
const BLUE: FunctionId = FunctionId(4);
const GREEN: FunctionId = FunctionId(5);
const ORANGE: u32 = 0xff8000;

fn lamp(model: &str, colours: [Colour; 3]) -> FixtureDef {
    let dimmer = ChannelDef { group: ChannelGroup::Intensity, ..ChannelDef::default() };
    let mut channels = vec![dimmer.clone()];
    let of = |colour| ChannelDef { colour: Some(colour), ..dimmer.clone() };
    channels.extend(colours.map(of));
    channels.push(of(Colour::White));
    let modes = vec![FixtureMode {
        name: "3ch".into(),
        channels: (0..channels.len()).collect(),
        ..FixtureMode::default()
    }];
    FixtureDef { manufacturer: "Test".into(), model: model.into(), channels, modes, ..par() }
}

fn central(name: &str, rgb: u32) -> CentralColour {
    CentralColour { name: name.into(), rgb, ..CentralColour::default() }
}

fn setter(colour: CentralColourId, rgb: u32) -> Function {
    function(FunctionKind::Scene(Scene {
        sets_colours: [(colour, rgb)].into(),
        ..Scene::default()
    }))
}

/// Red, green and blue at address 100, filters at 120. The scene and the first step of the sequence follow.
fn stage() -> History {
    let rgb = lamp("RGB", [Colour::Red, Colour::Green, Colour::Blue]);
    let cmy = lamp("CMY", [Colour::Cyan, Colour::Magenta, Colour::Yellow]);
    let at = |def: &FixtureDef, address| Fixture { def: DefKey::of(def), ..fixture(address) };
    let mut history = rig();
    history
        .apply(
            "test",
            "Set up",
            vec![
                Command::PutDefinition(Arc::new(rgb.clone())),
                Command::PutDefinition(Arc::new(cmy.clone())),
                Command::PutFixture(LAMP, at(&rgb, 100)),
                Command::PutFixture(FILTERS, at(&cmy, 120)),
                Command::PutCentralColour(ONE, central("Colour 1", ORANGE)),
                Command::PutCentralColour(TWO, central("Colour 2", 0xffffff)),
            ],
        )
        .unwrap();
    let mut wash = Scene { values: values(&[(LAMP, 0, 200), (LAMP, 4, 9)]), ..Scene::default() };
    wash.follow(history.show(), [LAMP, FILTERS, PAR], ONE);
    let mut first = SequenceStep { speed: long(), ..SequenceStep::default() };
    follow(history.show(), (&mut first.values, &mut first.followers), [LAMP], ONE);
    let second = SequenceStep {
        values: values(&[(LAMP, 1, 1), (LAMP, 2, 2), (LAMP, 3, 3)]),
        ..first.clone()
    };
    let second = SequenceStep { followers: Followers::new(), ..second };
    let timing = Timing { duration: SpeedSource::Step, ..Timing::default() };
    let steps = Sequence { scene: BOUND, steps: vec![first, second], timing };
    let bound =
        Scene { values: values(&[(LAMP, 1, 0), (LAMP, 2, 0), (LAMP, 3, 0)]), ..Scene::default() };
    let put = |id, kind| Command::PutFunction(id, function(kind));
    history
        .apply(
            "test",
            "Functions",
            vec![
                put(WASH, FunctionKind::Scene(wash)),
                put(BOUND, FunctionKind::Scene(bound)),
                put(STEPS, FunctionKind::Sequence(steps)),
                Command::PutFunction(BLUE, setter(ONE, 0x0000ff)),
                Command::PutFunction(GREEN, with_fades(1000, 1000, setter(ONE, 0x00ff00))),
            ],
        )
        .unwrap();
    history
}

fn long() -> Speed {
    Speed { duration: 1000, ..Speed::default() }
}

fn playing(history: &History) -> Playback {
    let mut playback = Playback::default();
    playback.set_plan(Arc::new(Plan::new(history.show())));
    playback
}

/// Red, green and blue of the first lamp, and the filters of the other one.
fn light(playback: &mut Playback, ms: u64) -> ([u8; 3], [u8; 3]) {
    let frame = playback.tick(Duration::from_millis(ms))[0];
    (frame[101..104].try_into().unwrap(), frame[121..124].try_into().unwrap())
}

fn edit(history: &mut History, command: Command) {
    history.apply("test", "Edit", vec![command]).unwrap();
}

fn followers(history: &History) -> Vec<FixtureId> {
    history.show().functions[&WASH].scene().unwrap().followers.keys().copied().collect()
}

#[test]
fn a_scene_has_the_values_of_its_colour_in_the_way_of_each_fixture() {
    let history = stage();
    let scene = history.show().functions[&WASH].scene().unwrap();
    assert_eq!(scene.values[&LAMP], [(0, 200), (1, 255), (2, 128), (3, 0), (4, 9)].into());
    assert_eq!(scene.values[&FILTERS], [(1, 0), (2, 127), (3, 255)].into());
    assert_eq!(followers(&history), [LAMP, FILTERS], "the par cannot mix colours");
}

#[test]
fn another_colour_changes_all_that_follow_and_what_runs() {
    let mut history = stage();
    let before = history.show().clone();
    let mut playback = playing(&history);
    playback.act(Start(WASH));
    assert_eq!(light(&mut playback, 20).0, [255, 128, 0]);

    edit(&mut history, Command::PutCentralColour(ONE, central("Colour 1", 0xff)));
    playback.set_plan(Arc::new(Plan::new(history.show())));
    assert_eq!(light(&mut playback, 20), ([0, 0, 255], [255, 255, 0]));
    let FunctionKind::Sequence(steps) = &history.show().functions[&STEPS].kind else { panic!() };
    assert_eq!(steps.steps[0].values[&LAMP], [(1, 0), (2, 0), (3, 255)].into());
    assert_eq!(steps.steps[1].values[&LAMP], [(1, 1), (2, 2), (3, 3)].into(), "it does not follow");

    history.undo().unwrap();
    assert_eq!(*history.show(), before);
}

#[test]
fn a_colour_set_by_hand_ends_following_until_undo() {
    let mut history = stage();
    let before = history.show().clone();
    let set =
        |channel, value| Command::SetSceneChannel { scene: WASH, fixture: LAMP, channel, value };
    for command in [set(0, Some(3)), set(4, None), set(1, Some(255))] {
        edit(&mut history, command);
        assert_eq!(followers(&history), [LAMP, FILTERS], "the colour is the same");
    }
    for command in [set(2, Some(7)), set(3, None)] {
        edit(&mut history, command);
        assert_eq!(followers(&history), [FILTERS]);
        history.undo().unwrap();
        assert_eq!(followers(&history), [LAMP, FILTERS]);
    }
    let mut other = before.functions[&WASH].clone();
    let FunctionKind::Scene(scene) = &mut other.kind else { panic!() };
    scene.values.get_mut(&LAMP).unwrap().insert(1, 9);
    edit(&mut history, Command::PutFunction(WASH, other));
    assert_eq!(followers(&history), [FILTERS]);
}

#[test]
fn deleting_a_colour_leaves_its_values() {
    let mut history = stage();
    let before = history.show().clone();
    edit(&mut history, Command::RemoveCentralColour(ONE));
    let show = history.show();
    assert_eq!(
        show.functions[&WASH].scene().unwrap().values,
        before.functions[&WASH].scene().unwrap().values
    );
    assert!(show.users_of_colour(ONE).is_empty());
    history.undo().unwrap();
    assert_eq!(*history.show(), before);
    assert_eq!(before.users_of_colour(ONE), [WASH, STEPS, BLUE, GREEN]);

    let unknown = Command::PutFunction(WASH, setter(CentralColourId(9), 0));
    let error = history.apply("test", "", vec![unknown]).unwrap_err();
    assert_eq!(error, CommandError::UnknownCentralColour(CentralColourId(9)));
}

#[test]
fn a_fixture_with_other_channels_does_not_follow() {
    let mut history = stage();
    let before = history.show().clone();
    let Fixture { def, .. } = before.fixtures[&FILTERS].clone();
    edit(
        &mut history,
        Command::PutFixture(LAMP, Fixture { def, ..before.fixtures[&LAMP].clone() }),
    );
    assert_eq!(followers(&history), [FILTERS]);
    history.undo().unwrap();
    assert_eq!(*history.show(), before);
    edit(&mut history, Command::RemoveFixture(LAMP));
    assert_eq!(followers(&history), [FILTERS]);
    history.undo().unwrap();
    assert_eq!(*history.show(), before);
}

#[test]
fn a_running_scene_sets_a_colour_until_it_ends() {
    let history = stage();
    let mut playback = playing(&history);
    playback.act(Start(WASH));
    light(&mut playback, 20);
    playback.act(Start(BLUE));
    assert_eq!(light(&mut playback, 20), ([0, 0, 255], [255, 255, 0]));
    assert!(playback.state().active.contains(&BLUE), "although it has no channels");
    assert_eq!(playback.state().colours, [(ONE, BLUE)].into());
    // The one that started last counts, and it fades.
    playback.act(Start(GREEN));
    light(&mut playback, 500);
    let (half, _) = light(&mut playback, 0);
    assert_eq!(half, [0, 127, 128]);
    assert_eq!(light(&mut playback, 500).0, [0, 255, 0]);
    playback.act(Stop(GREEN));
    light(&mut playback, 500);
    assert_eq!(light(&mut playback, 500).0, [0, 0, 255]);
    playback.act(Stop(BLUE));
    assert_eq!(light(&mut playback, 20).0, [255, 128, 0]);
    assert!(playback.state().colours.is_empty());
}

#[test]
fn what_starts_later_has_the_colour_too() {
    let history = stage();
    let mut playback = playing(&history);
    playback.act(Start(BLUE));
    light(&mut playback, 20);
    playback.act(Start(WASH));
    assert_eq!(light(&mut playback, 20).0, [0, 0, 255]);
    playback.act(Stop(WASH));
    playback.act(Stop(BLUE));
    light(&mut playback, 20);
    // Both in the same tick.
    playback.act(Start(WASH));
    playback.act(Start(BLUE));
    assert_eq!(light(&mut playback, 20).0, [0, 0, 255]);
}

#[test]
fn a_step_that_runs_follows_and_the_others_do_not() {
    let mut history = stage();
    let mut playback = playing(&history);
    playback.act(Start(STEPS));
    assert_eq!(light(&mut playback, 100).0, [255, 128, 0]);
    playback.act(Start(BLUE));
    assert_eq!(light(&mut playback, 100).0, [0, 0, 255]);
    playback.act(Stop(BLUE));
    assert_eq!(light(&mut playback, 100).0, [255, 128, 0]);
    edit(&mut history, Command::PutCentralColour(ONE, central("Colour 1", 0xff00)));
    playback.set_plan(Arc::new(Plan::new(history.show())));
    assert_eq!(light(&mut playback, 100).0, [0, 255, 0]);
    playback.act(Start(BLUE));
    light(&mut playback, 100);
    light(&mut playback, 500);
    assert_eq!(light(&mut playback, 100).0, [1, 2, 3]);
}

#[test]
fn an_edit_or_a_restart_does_not_end_a_colour_that_is_set() {
    let mut history = stage();
    let mut playback = playing(&history);
    playback.act(Start(WASH));
    playback.act(Start(BLUE));
    light(&mut playback, 20);
    edit(&mut history, Command::PutCentralColour(ONE, central("Colour 1", 0xff0000)));
    playback.set_plan(Arc::new(Plan::new(history.show())));
    assert_eq!(light(&mut playback, 20).0, [0, 0, 255]);

    let saved = serde_json::to_string(&playback.saved()).unwrap();
    let mut again = Playback::default();
    let plan = Arc::new(Plan::new(history.show()));
    assert!(again.restore(plan, serde_json::from_str(&saved).unwrap(), Duration::ZERO));
    assert_eq!(light(&mut again, 20).0, [0, 0, 255]);
    again.act(Stop(BLUE));
    assert_eq!(light(&mut again, 20).0, [255, 0, 0]);
}

#[test]
fn a_held_flash_button_sets_the_colour() {
    let mut history = stage();
    let (page, flash) = (WidgetId(1), WidgetId(2));
    let action =
        ButtonAction::Flash { function: Some(BLUE), level: None, force: false, on_top: false };
    edit(&mut history, Command::PutWidget(page, frame(None)));
    edit(&mut history, Command::PutWidget(flash, button_for(page, action, Trigger::default())));
    let mut playback = playing(&history);
    playback.act(Operate(true));
    playback.act(Start(WASH));
    light(&mut playback, 20);
    playback.operate(DeskAction::Press(flash));
    assert_eq!(light(&mut playback, 20).0, [0, 0, 255]);
    playback.operate(DeskAction::Release(flash));
    light(&mut playback, 20);
    assert_eq!(light(&mut playback, 20).0, [255, 128, 0]);
}

#[test]
fn a_fixture_that_mixes_in_another_way_follows_after_remapping() {
    let history = stage();
    let show = history.show();
    let mut remap = Remap::of(show);
    let other = Fixture { address: 300, ..show.fixtures[&FILTERS].clone() };
    let def = show.definitions[&other.def].clone();
    remap.rig.apply(&[Command::PutDefinition(def), Command::PutFixture(LAMP, other)]).unwrap();
    remap.connect_fixtures(show, LAMP, LAMP);
    let mut after = show.clone();
    after.apply(&remap.commands(show)).unwrap();
    let scene = after.functions[&WASH].scene().unwrap();
    assert_eq!(scene.followers, [(LAMP, ONE)].into());
    assert_eq!(scene.values[&LAMP], [(0, 200), (1, 0), (2, 127), (3, 255), (4, 9)].into());
}

/// Another dimmer, while the lights stay as they are.
fn dim_blind(history: &mut History, playback: &mut Playback) {
    let mut wash = history.show().functions[&WASH].clone();
    let FunctionKind::Scene(scene) = &mut wash.kind else { unreachable!() };
    scene.values.get_mut(&LAMP).unwrap().insert(0, 50);
    edit(history, Command::PutFunction(WASH, wash));
    playback.set_plan_blind(Arc::new(Plan::new(history.show())));
}

#[test]
fn a_scene_still_follows_after_a_blind_edit() {
    for is_set_before in [false, true] {
        let mut history = stage();
        let mut playback = playing(&history);
        playback.act(Start(WASH));
        light(&mut playback, 20);
        if is_set_before {
            playback.act(Start(BLUE));
            light(&mut playback, 20);
        }
        dim_blind(&mut history, &mut playback);
        playback.act(Start(BLUE));
        assert_eq!(light(&mut playback, 20).0, [0, 0, 255]);
        playback.act(Stop(BLUE));
        light(&mut playback, 20);
        assert_eq!(light(&mut playback, 20).0, [255, 128, 0]);
        assert_eq!(playback.tick(Duration::ZERO)[0][100], 200, "the edit was blind");
    }
}

#[test]
fn a_blind_edit_of_a_colour_does_not_show() {
    let mut history = stage();
    let mut playback = playing(&history);
    playback.act(Start(WASH));
    light(&mut playback, 20);
    edit(&mut history, Command::PutCentralColour(ONE, central("Colour 1", 0xff)));
    playback.set_plan_blind(Arc::new(Plan::new(history.show())));
    assert_eq!(light(&mut playback, 20).0, [255, 128, 0]);
    edit(&mut history, Command::PutCentralColour(TWO, central("Colour 2", 0xff)));
    playback.set_plan(Arc::new(Plan::new(history.show())));
    assert_eq!(light(&mut playback, 20).0, [255, 128, 0]);
}

#[test]
fn a_scene_that_starts_again_sets_its_colour_again() {
    let mut history = stage();
    let again = FunctionId(6);
    let step = ChaserStep { function: BLUE, speed: long(), note: String::new() };
    let chaser = Chaser { steps: vec![step], ..Chaser::default() };
    edit(&mut history, Command::PutFunction(again, function(FunctionKind::Chaser(chaser))));
    let mut playback = playing(&history);
    playback.act(Start(WASH));
    playback.act(Start(BLUE));
    light(&mut playback, 20);
    playback.act(Start(GREEN));
    light(&mut playback, 1000);
    assert_eq!(light(&mut playback, 20).0, [0, 255, 0]);
    playback.act(Start(again));
    light(&mut playback, 20);
    assert_eq!(light(&mut playback, 20).0, [0, 0, 255]);

    let saved = serde_json::to_string(&playback.saved()).unwrap();
    let mut restarted = Playback::default();
    let plan = Arc::new(Plan::new(history.show()));
    assert!(restarted.restore(plan, serde_json::from_str(&saved).unwrap(), Duration::ZERO));
    assert_eq!(light(&mut restarted, 20).0, [0, 0, 255]);
}

#[test]
fn a_new_colour_does_not_cut_off_a_fade_in() {
    let mut history = stage();
    let wash = history.show().functions[&WASH].clone();
    edit(&mut history, Command::PutFunction(WASH, with_fades(1000, 0, wash)));
    let mut playback = playing(&history);
    playback.act(Start(WASH));
    light(&mut playback, 500);
    playback.act(Start(BLUE));
    let (soon, _) = light(&mut playback, 20);
    assert!(soon[2] < 20, "{soon:?}");
    assert_eq!(light(&mut playback, 500).0, [0, 0, 255]);
    playback.act(Stop(BLUE));
    assert_eq!(light(&mut playback, 20).0, [255, 128, 0], "the fade in is over");
}

#[test]
fn another_colour_counts_as_an_edit_of_what_follows() {
    let mut history = stage();
    let mut wash = history.show().functions[&WASH].clone();
    wash.name = "Wash".into();
    edit(&mut history, Command::PutFunction(WASH, wash));
    let before = history.show().clone();
    let blue = Command::PutCentralColour(ONE, central("Colour 1", 0xff));
    history.apply("agent", "Blue", vec![blue]).unwrap();
    let changed = history.done().last().unwrap().parts();
    let changed: Vec<_> = changed.into_iter().collect();
    for part in [Part::Function(WASH), Part::Function(STEPS), Part::CentralColour(ONE)] {
        assert!(changed.contains(&part), "{changed:?}");
    }
    assert!(!changed.contains(&Part::Function(BOUND)));
    let edit = history.done().iter().rev().nth(1).unwrap().id;
    let error = history.undo_alone(edit).unwrap_err();
    assert!(matches!(&error, UndoError::BuiltOn { by, .. } if by == "Blue"), "{error}");
    history.undo().unwrap();
    assert_eq!(*history.show(), before);
}

const HEAD: FixtureId = FixtureId(12);
const PAINT: FunctionId = FunctionId(7);

/// A head at address 140 with a dimmer and a wheel: open, red, a half colour, green, blue and orange.
fn with_wheel(history: &mut History) -> DefKey {
    let shows = |at: u8, first: u32, second: Option<u32>| Capability {
        min: at * 10,
        max: at * 10 + 9,
        name: format!("Slot {at}"),
        shows: Some(Shows::Colour(first, second)),
        ..Capability::default()
    };
    let wheel = ChannelDef {
        group: ChannelGroup::Colour,
        capabilities: vec![
            shows(0, 0xffffff, None),
            shows(1, 0xe00010, None),
            shows(2, 0xff0000, Some(0x00ff00)),
            shows(3, 0x10c020, None),
            shows(4, 0x2030ff, None),
            shows(5, 0xffa040, None),
            Capability { min: 60, max: 69, ..shows(1, 0xe00010, None) },
        ],
        ..ChannelDef::default()
    };
    let dimmer = ChannelDef { group: ChannelGroup::Intensity, ..ChannelDef::default() };
    let modes =
        vec![FixtureMode { name: "3ch".into(), channels: vec![0, 1], ..FixtureMode::default() }];
    let head = FixtureDef { model: "Head".into(), channels: vec![dimmer, wheel], modes, ..par() };
    let key = DefKey::of(&head);
    let fixture = Fixture { def: key.clone(), ..fixture(140) };
    let mut wash = history.show().functions[&WASH].clone();
    edit(history, Command::PutDefinition(Arc::new(head)));
    edit(history, Command::PutFixture(HEAD, fixture));
    let FunctionKind::Scene(scene) = &mut wash.kind else { unreachable!() };
    scene.follow(history.show(), [HEAD], ONE);
    edit(history, Command::PutFunction(WASH, wash));
    key
}

fn wheel_of(history: &History) -> u8 {
    history.show().functions[&WASH].scene().unwrap().values[&HEAD][&1]
}

#[test]
fn a_wheel_takes_the_colour_that_looks_most_alike() {
    let mut history = stage();
    with_wheel(&mut history);
    let wheel = history.show().wheel(HEAD).unwrap();
    for (rgb, slot) in [
        (ORANGE, 5),
        (0xff0000, 1),
        (0x300000, 1),
        (0x0000ff, 4),
        (0x008000, 3),
        (0xffffff, 0),
        (0x000000, 0),
        (0xfff8e8, 0),
        (0x0060ff, 4),
    ] {
        assert_eq!(wheel.slot(rgb, &[]).name, format!("Slot {slot}"), "for {rgb:06x}");
    }
    assert_eq!(wheel_of(&history), 54);
    assert_eq!(wheel.slots.len(), 5, "each colour once");
    assert!(history.show().wheel(LAMP).is_none(), "it mixes");
    assert!(!history.show().can_follow(PAR));
}

#[test]
fn somebody_can_pick_another_colour_of_a_wheel() {
    let mut history = stage();
    let def = with_wheel(&mut history);
    let pick = WheelPick { def, rgb: ORANGE, value: 14 };
    let colour = CentralColour { wheel_picks: vec![pick], ..central("Colour 1", ORANGE) };
    edit(&mut history, Command::PutCentralColour(ONE, colour.clone()));
    assert_eq!(wheel_of(&history), 14);
    assert!(followers(&history).contains(&HEAD));
    // It is only for this colour.
    edit(&mut history, Command::PutCentralColour(ONE, CentralColour { rgb: 0xff, ..colour }));
    assert_eq!(wheel_of(&history), 44);
    history.undo().unwrap();
    history.undo().unwrap();
    assert_eq!(wheel_of(&history), 54);
}

#[test]
fn a_wheel_turns_at_once_while_others_fade() {
    let mut history = stage();
    with_wheel(&mut history);
    let mut playback = playing(&history);
    playback.act(Start(WASH));
    light(&mut playback, 20);
    playback.act(Start(GREEN));
    let frame = playback.tick(Duration::from_millis(500))[0];
    assert_eq!(frame[141], 34);
    assert_eq!(frame[101..104], [128, 191, 0]);
    playback.act(Stop(GREEN));
    assert_eq!(playback.tick(Duration::from_millis(20))[0][141], 54);
}

fn with_matrix(history: &mut History, duration: u32) {
    let group = GroupId(1);
    let heads = vec![GroupHead { x: 0, y: 0, fixture: LAMP, head: 0 }];
    let of_lamp = FixtureGroup { name: "Lamp".into(), width: 1, height: 1, heads };
    edit(history, Command::PutGroup(group, of_lamp));
    let mut matrix = Matrix {
        group: Some(group),
        pattern: PatternRef::Plain,
        properties: Default::default(),
        colours: vec![Some(0x010203)],
        followed: Default::default(),
        drives: MatrixDrives::Colour,
        order: RunOrder::Loop,
        backward: false,
    };
    matrix.follow(history.show(), 0, ONE);
    let speed = Speed { duration, ..Speed::default() };
    let paint = Function { speed, ..function(FunctionKind::Matrix(matrix)) };
    edit(history, Command::PutFunction(PAINT, paint));
}

fn painted(history: &History) -> Option<u32> {
    history.show().functions[&PAINT].matrix().unwrap().colours[0]
}

#[test]
fn a_matrix_paints_with_a_central_colour() {
    let mut history = stage();
    with_matrix(&mut history, 1_000_000);
    assert_eq!(painted(&history), Some(ORANGE));
    assert!(history.show().users_of_colour(ONE).contains(&PAINT));
    let mut playback = playing(&history);
    playback.act(Start(PAINT));
    assert_eq!(light(&mut playback, 20).0, [255, 128, 0]);
    // Although its step lasts much longer.
    playback.act(Start(BLUE));
    light(&mut playback, 20);
    assert_eq!(light(&mut playback, 20).0, [0, 0, 255]);

    let saved = serde_json::to_string(&playback.saved()).unwrap();
    let mut again = Playback::default();
    let plan = Arc::new(Plan::new(history.show()));
    assert!(again.restore(plan, serde_json::from_str(&saved).unwrap(), Duration::ZERO));
    light(&mut again, 20);
    assert_eq!(light(&mut again, 20).0, [0, 0, 255]);
    again.act(Stop(BLUE));
    light(&mut again, 20);
    assert_eq!(light(&mut again, 20).0, [255, 128, 0]);

    edit(&mut history, Command::PutCentralColour(ONE, central("Colour 1", 0xff0000)));
    assert_eq!(painted(&history), Some(0xff0000));
    again.set_plan(Arc::new(Plan::new(history.show())));
    light(&mut again, 20);
    assert_eq!(light(&mut again, 20).0, [255, 0, 0]);
    history.undo().unwrap();
    assert_eq!(painted(&history), Some(ORANGE));
}

#[test]
fn a_matrix_without_colours_does_not_follow() {
    let white = Command::PutCentralColour(ONE, central("Colour 1", 0xff_ffff));
    let without: [fn(&mut Function); 2] = [
        |paint| paint.blend = Blend::Mask,
        |paint| {
            let FunctionKind::Matrix(matrix) = &mut paint.kind else { unreachable!() };
            matrix.drives = MatrixDrives::Dimmer;
        },
    ];
    for change in without {
        let mut history = stage();
        with_matrix(&mut history, 100);
        edit(&mut history, white.clone());
        let mut paint = history.show().functions[&PAINT].clone();
        change(&mut paint);
        edit(&mut history, Command::PutFunction(PAINT, paint));
        edit(&mut history, Command::PutCentralColour(ONE, central("Colour 1", 0x0000ff)));
        assert_eq!(painted(&history), Some(0xff_ffff));
    }
}

#[test]
fn a_matrix_with_another_colour_does_not_follow() {
    let mut history = stage();
    with_matrix(&mut history, 100);
    let mut paint = history.show().functions[&PAINT].clone();
    let FunctionKind::Matrix(matrix) = &mut paint.kind else { unreachable!() };
    matrix.colours[0] = Some(0x123456);
    edit(&mut history, Command::PutFunction(PAINT, paint));
    assert!(history.show().functions[&PAINT].matrix().unwrap().followed.is_empty());
    history.undo().unwrap();
    assert_eq!(history.show().functions[&PAINT].matrix().unwrap().followed, [(0, ONE)].into());
    edit(&mut history, Command::RemoveCentralColour(ONE));
    assert!(history.show().functions[&PAINT].matrix().unwrap().followed.is_empty());
    assert_eq!(painted(&history), Some(ORANGE));
}
