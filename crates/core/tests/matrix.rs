mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use qlcrs_core::LiveAction::*;
use qlcrs_core::*;

const MATRIX: FunctionId = FunctionId(1);
const SCENE: FunctionId = FunctionId(2);
const BAR: FixtureId = FixtureId(10);
const GROUP: GroupId = GroupId(1);
const TICK: Duration = Duration::from_millis(100);

/// A master dimmer, then two heads with a dimmer, red, green and blue each.
fn bar() -> FixtureDef {
    let channel = |name: String, colour| ChannelDef {
        name,
        group: ChannelGroup::Intensity,
        colour,
        fine: false,
        default: 0,
        ..ChannelDef::default()
    };
    let mut channels = vec![channel("Master".into(), None)];
    for head in 1..=2 {
        channels.push(channel(format!("Dimmer {head}"), None));
        channels.push(channel(format!("Red {head}"), Some(Colour::Red)));
        channels.push(channel(format!("Green {head}"), Some(Colour::Green)));
        channels.push(channel(format!("Blue {head}"), Some(Colour::Blue)));
    }
    FixtureDef {
        manufacturer: "Test".into(),
        model: "Bar".into(),
        kind: "LED Bar".into(),
        channels,
        modes: vec![FixtureMode {
            name: "9ch".into(),
            channels: (0..9).collect(),
            heads: vec![vec![1, 2, 3, 4], vec![5, 6, 7, 8]],
            ..FixtureMode::default()
        }],
        ..FixtureDef::default()
    }
}

/// Lights one column after the other in the colour of the step.
#[derive(Debug)]
struct Columns;

impl Pattern for Columns {
    fn colour_count(&mut self) -> usize {
        2
    }
    fn set_colours(&mut self, _colours: &[u32]) {}
    fn set_property(&mut self, _name: &str, _value: &str) {}
    fn step_count(&mut self, width: u32, _height: u32) -> i32 {
        width as i32
    }
    fn draw(&mut self, width: u32, height: u32, colour: u32, step: i32) -> Option<Pixels> {
        let row: Vec<u32> = (0..width as i32).map(|x| if x == step { colour } else { 0 }).collect();
        Some(vec![row; height as usize])
    }
}

#[derive(Debug)]
struct Scripts;

impl ScriptEngine for Scripts {
    fn load(&mut self, _source: &str) -> Option<Box<dyn Pattern>> {
        Some(Box::new(Columns))
    }
}

fn plain(colour: u32) -> Matrix {
    Matrix {
        group: Some(GROUP),
        pattern: PatternRef::Plain,
        properties: Default::default(),
        colours: vec![Some(colour)],
        drives: MatrixDrives::Colour,
        order: RunOrder::Loop,
        backward: false,
    }
}

fn columns() -> Matrix {
    Matrix {
        pattern: PatternRef::Script("Columns".into()),
        colours: vec![Some(0xff_0000), Some(0x00_00ff)],
        ..plain(0)
    }
}

/// One step per tick.
fn matrix(matrix: Matrix) -> Function {
    let speed = Speed { duration: 100, ..Speed::default() };
    Function { speed, ..function(FunctionKind::Matrix(matrix)) }
}

/// The two heads of a bar at address 100, next to each other, and a matrix on them.
fn stage(function: Function) -> History {
    let mut history = History::default();
    let head = |x| GroupHead { x, y: 0, fixture: BAR, head: x as u16 };
    let group =
        FixtureGroup { name: "Bar".into(), width: 2, height: 1, heads: vec![head(0), head(1)] };
    let bar_fixture = Fixture { def: DefKey::of(&bar()), mode: "9ch".into(), ..fixture(100) };
    let commands = vec![
        Command::PutDefinition(Arc::new(bar())),
        Command::PutFixture(BAR, bar_fixture),
        Command::PutGroup(GROUP, group),
        Command::PutScript("Columns".into(), "source".into()),
        Command::PutFunction(MATRIX, function),
    ];
    history.apply("test", "Set up", commands).unwrap();
    history
}

fn playback(history: &History) -> Playback {
    let mut playback = Playback::default().with_scripts(Box::new(Scripts));
    playback.set_plan(Arc::new(Plan::new(history.show())));
    playback
}

/// The bar in each tick.
fn play(playback: &mut Playback, ticks: usize) -> Vec<[u8; 9]> {
    let mut tick = || playback.tick(TICK)[0][100..109].try_into().unwrap();
    (0..ticks).map(|_| tick()).collect()
}

fn started(function: Function, ticks: usize) -> Vec<[u8; 9]> {
    let mut playback = playback(&stage(function));
    playback.act(Start(MATRIX));
    play(&mut playback, ticks)
}

#[test]
fn paints_colours_step_by_step() {
    let red = [0, 0, 255, 0, 0, 0, 0, 0, 0];
    let blue = [0, 0, 0, 0, 0, 0, 0, 0, 255];
    assert_eq!(started(matrix(columns()), 3), [red, blue, red], "the colour fades over the steps");
}

#[test]
fn runs_backward_and_once() {
    let once = Matrix { order: RunOrder::Once, backward: true, ..columns() };
    let frames = started(matrix(once), 4);
    assert_eq!(frames[0][8], 255, "starts with the last step and the last colour");
    assert_eq!(frames[1][2], 255);
    assert_eq!(frames[2..], [[0; 9]; 2]);
}

#[test]
fn turns_around_in_ping_pong() {
    let ping_pong = Matrix { order: RunOrder::PingPong, ..columns() };
    let first: Vec<bool> = started(matrix(ping_pong), 5).iter().map(|frame| frame[2] > 0).collect();
    assert_eq!(first, [true, false, true, false, true]);
}

#[test]
fn drives_dimmers_with_the_brightness() {
    let dimmer = Matrix { drives: MatrixDrives::Dimmer, ..plain(0x00_ff00) };
    let frame = started(matrix(dimmer), 1)[0];
    assert_eq!(frame, [150, 255, 0, 0, 0, 255, 0, 0, 0], "the master dims, the heads are open");
}

#[test]
fn fades_only_towards_new_values() {
    let mut slow = matrix(plain(0x64_0000));
    slow.speed.fade_in = 400;
    let red: Vec<u8> = started(slow, 5).iter().map(|frame| frame[2]).collect();
    assert_eq!(red, [25, 50, 75, 100, 100], "every step paints the same value again");
}

#[test]
fn blends_with_what_is_below() {
    let below = [(BAR, 2, 200), (BAR, 3, 100)];
    let blends = [
        (Blend::Normal, [200, 128]),
        (Blend::Mask, [100, 50]),
        (Blend::Add, [255, 228]),
        (Blend::Subtract, [72, 0]),
    ];
    for (blend, expected) in blends {
        let mut history = stage(Function { blend, ..matrix(plain(0x80_8000)) });
        history.apply("test", "Add", vec![Command::PutFunction(SCENE, scene(&below))]).unwrap();
        let mut playback = playback(&history);
        playback.act(Start(SCENE));
        playback.act(Start(MATRIX));
        assert_eq!(play(&mut playback, 1)[0][2..4], expected, "{blend:?}");
    }
}

#[test]
fn an_edit_changes_a_running_matrix() {
    let mut history = stage(Function {
        speed: Speed { duration: 10_000, ..Speed::default() },
        ..matrix(plain(0xff_0000))
    });
    let mut playback = playback(&history);
    playback.act(Start(MATRIX));
    assert_eq!(play(&mut playback, 1)[0][2..5], [255, 0, 0]);
    let mut edited = history.show().functions[&MATRIX].clone();
    edited.kind = FunctionKind::Matrix(plain(0x00_ff00));
    history.apply("test", "Edit", vec![Command::PutFunction(MATRIX, edited)]).unwrap();
    playback.set_plan(Arc::new(Plan::new(history.show())));
    assert_eq!(play(&mut playback, 1)[0][2..5], [0, 255, 0], "without waiting for the next step");
}

#[test]
fn nothing_that_a_matrix_needs_can_be_removed() {
    let mut history = stage(matrix(columns()));
    let before = history.show().clone();
    let error = history.apply("test", "", vec![Command::RemoveGroup(GROUP)]).unwrap_err();
    assert_eq!(error, CommandError::GroupInUse(GROUP));
    let error =
        history.apply("test", "", vec![Command::RemoveScript("Columns".into())]).unwrap_err();
    assert_eq!(error, CommandError::ScriptInUse("Columns".into()));

    history.apply("test", "Remove", vec![Command::RemoveFixture(BAR)]).unwrap();
    assert!(history.show().groups[&GROUP].heads.is_empty());
    let mut playback = playback(&history);
    playback.act(Start(MATRIX));
    playback.tick(TICK);
    history.undo().unwrap();
    assert_eq!(*history.show(), before);
}

#[test]
fn a_preview_draws_what_the_stage_plays() {
    let history = stage(matrix(Matrix { order: RunOrder::Once, ..columns() }));
    let show = history.show();
    let mut preview = MatrixPreview::new(show, &show.functions[&MATRIX], &mut Scripts).unwrap();
    let first = preview.advance(100).unwrap();
    assert_eq!(first, [[0xffff_0000, 0]]);
    let second = preview.advance(100).unwrap();
    assert_eq!(second, [[0, 0xff00_00ff]]);
    assert_eq!(preview.advance(100), None, "it is over");

    let nowhere = matrix(Matrix { group: None, ..columns() });
    assert!(MatrixPreview::new(show, &nowhere, &mut Scripts).is_none());
}

#[test]
fn the_steps_of_a_matrix_are_what_it_sends() {
    let history = stage(matrix(columns()));
    let steps = |matrix| matrix_steps(history.show(), &matrix, &mut Scripts);
    let sent = steps(columns()).unwrap();
    let step = |red, blue| {
        Values::from([(BAR, [(2, red), (3, 0), (4, 0), (6, 0), (7, 0), (8, blue)].into())])
    };
    assert_eq!(sent, [step(255, 0), step(0, 255)]);
    let backward = steps(Matrix { backward: true, ..columns() }).unwrap();
    assert_eq!(backward, [step(0, 255), step(255, 0)]);
    assert_eq!(steps(Matrix { group: None, ..columns() }), Err(NoSteps::DrawsNothing));
}

#[test]
fn the_steps_of_a_ping_pong_go_there_and_back_once() {
    let mut show = stage(matrix(columns())).show().clone();
    let mut count = |width, order| {
        show.groups.get_mut(&GROUP).unwrap().width = width;
        let steps = matrix_steps(&show, &Matrix { order, ..columns() }, &mut Scripts);
        steps.map(|steps| steps.len())
    };
    assert_eq!(count(4, RunOrder::Loop), Ok(4));
    assert_eq!(count(4, RunOrder::PingPong), Ok(6), "neither end comes twice");
    assert_eq!(count(1_000_000, RunOrder::Loop), Err(NoSteps::TooMany));
}
