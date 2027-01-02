mod common;

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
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

/// Lights one column after the other in the colour of the step. Each stays for `size` steps.
#[derive(Debug)]
struct Columns {
    size: i32,
}

impl Pattern for Columns {
    fn colour_count(&mut self) -> usize {
        2
    }
    fn set_colours(&mut self, _colours: &[u32]) {}
    fn set_property(&mut self, name: &str, value: &str) -> bool {
        if name == "size" {
            self.size = value.parse().unwrap();
        }
        name == "size"
    }
    fn property(&mut self, name: &str) -> Option<String> {
        (name == "size").then(|| self.size.to_string())
    }
    fn colours(&mut self) -> Vec<u32> {
        Vec::new()
    }
    fn step_count(&mut self, width: u32, _height: u32) -> i32 {
        width as i32 * self.size
    }
    fn draw(&mut self, width: u32, height: u32, colour: u32, step: i32) -> Option<Pixels> {
        let lit = step / self.size;
        let row: Vec<u32> = (0..width as i32).map(|x| if x == lit { colour } else { 0 }).collect();
        Some(vec![row; height as usize])
    }
}

#[derive(Debug)]
struct Scripts;

/// A picture that turns out to be missing after somebody asked that many times.
#[derive(Debug)]
struct Missing {
    asks: u32,
}

impl Pattern for Missing {
    fn colour_count(&mut self) -> usize {
        0
    }
    fn set_colours(&mut self, _colours: &[u32]) {}
    fn set_property(&mut self, _name: &str, _value: &str) -> bool {
        false
    }
    fn property(&mut self, _name: &str) -> Option<String> {
        None
    }
    fn colours(&mut self) -> Vec<u32> {
        Vec::new()
    }
    fn step_count(&mut self, _width: u32, _height: u32) -> i32 {
        1
    }
    fn draw(&mut self, width: u32, height: u32, _colour: u32, _step: i32) -> Option<Pixels> {
        Some(vec![vec![0; width as usize]; height as usize])
    }
    fn is_ready(&mut self) -> bool {
        self.asks = self.asks.saturating_sub(1);
        self.asks == 0
    }
    fn problem(&self) -> Option<String> {
        Some("no such file".into())
    }
}

impl PatternSource for Scripts {
    fn script(&mut self, _source: &str) -> Option<Box<dyn Pattern>> {
        Some(Box::new(Columns { size: 1 }))
    }
    fn text(&mut self, _text: &MatrixText) -> Box<dyn Pattern> {
        Box::new(Columns { size: 1 })
    }
    fn picture(&mut self, picture: &MatrixPicture) -> Box<dyn Pattern> {
        Box::new(Missing { asks: if picture.file == "slow.png" { 4 } else { 2 } })
    }
    fn run(
        &mut self,
        _source: &str,
        _channels: BTreeMap<FixtureId, u32>,
    ) -> Option<Box<dyn RunningScript>> {
        None
    }
    fn begin_tick(&mut self) {}
}

fn plain(colour: u32) -> Matrix {
    Matrix {
        group: Some(GROUP),
        pattern: PatternRef::Plain,
        properties: Default::default(),
        colours: vec![Some(colour)],
        followed: BTreeMap::new(),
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
    let mut playback = Playback::default().with_patterns(Box::new(Scripts));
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
    let mut count = |width, size: &str, order| {
        show.groups.get_mut(&GROUP).unwrap().width = width;
        let properties = [("size".into(), size.into())].into();
        let steps = matrix_steps(&show, &Matrix { order, properties, ..columns() }, &mut Scripts);
        steps.map(|steps| steps.len())
    };
    assert_eq!(count(4, "1", RunOrder::Loop), Ok(4));
    assert_eq!(count(4, "1", RunOrder::PingPong), Ok(6), "neither end comes twice");
    assert_eq!(count(999, "100", RunOrder::Loop), Err(NoSteps::TooMany));
}

const DESK: WidgetId = WidgetId(0);
const BOARD: WidgetId = WidgetId(1);
const OTHER: WidgetId = WidgetId(2);
const RED: u32 = 0xff_0000;
const GREEN: u32 = 0x00_ff00;

fn control(channel: u32) -> Trigger {
    let control = Control { universe: 0, channel, feedback: Feedback::default() };
    Trigger { control: Some(control), key: None }
}

fn sized(size: &str) -> MatrixSetting {
    let settings = [("size".to_string(), size.to_string())].into();
    MatrixSetting::Pattern(PatternRef::Script("Columns".into()), settings)
}

/// The fader is control 0. The others are: green, red part of the first colour, wide columns, plain, and no
/// second colour.
fn board() -> MatrixWidget {
    let settings = [
        MatrixSetting::Colour(0, Some(GREEN)),
        MatrixSetting::Knob(0, Primary::Red),
        sized("2"),
        MatrixSetting::Pattern(PatternRef::Plain, Default::default()),
        MatrixSetting::Colour(1, None),
    ];
    let controls = (1..).zip(settings);
    let controls =
        controls.map(|(channel, sets)| MatrixControl { sets, trigger: control(channel) }).collect();
    let mut board = MatrixWidget {
        function: Some(MATRIX),
        fader: control(0),
        parts: MatrixPart::all().collect(),
        controls,
        waits: false,
    };
    board.controls[0].trigger.key = Some("G".into());
    board
}

/// A console with a widget for the matrix, in use.
fn console(function: Function) -> (History, Playback) {
    let mut history = stage(function);
    let commands = vec![
        Command::PutWidget(DESK, frame(None)),
        Command::PutWidget(BOARD, widget(Some(DESK), WidgetKind::Matrix(board()))),
    ];
    history.apply("test", "Console", commands).unwrap();
    let mut playback = playback(&history);
    playback.act(Operate(true));
    (history, playback)
}

fn input(playback: &mut Playback, channel: u32, value: u8) {
    playback.operate(DeskAction::Input { universe: 0, channel, value });
}

fn board_state(playback: &Playback) -> MatrixState {
    match &playback.desk()[&BOARD] {
        WidgetState::Matrix(state) => state.clone(),
        other => panic!("{other:?}"),
    }
}

/// Red and green of the first head. A change counts from the next step on, and that begins at the end of a tick.
fn head(playback: &mut Playback) -> [u8; 2] {
    play(playback, 2)[1][2..4].try_into().unwrap()
}

#[test]
fn the_fader_of_a_widget_starts_and_stops_the_matrix() {
    let mut slow = matrix(plain(RED));
    slow.speed.fade_out = 1000;
    let (_, mut playback) = console(slow);
    playback.operate(DeskAction::Move(BOARD, 255));
    assert_eq!(head(&mut playback), [255, 0]);
    input(&mut playback, 0, 51);
    assert_eq!(head(&mut playback), [51, 0]);
    playback.operate(DeskAction::Move(BOARD, 0));
    assert_eq!(head(&mut playback), [0, 0], "without the fade-out");
    assert!(!playback.state().active.contains(&MATRIX));
    playback.act(Start(MATRIX));
    input(&mut playback, 0, 0);
    play(&mut playback, 1);
    assert!(playback.state().active.contains(&MATRIX), "the fader was at 0 already");
    playback.act(Stop(MATRIX));
    play(&mut playback, 2);

    playback.operate(DeskAction::Move(BOARD, 200));
    playback.act(Stop(MATRIX));
    play(&mut playback, 2);
    assert_eq!(board_state(&playback).value, 0, "the fader follows");
}

#[test]
fn a_widget_changes_colours_without_an_edit() {
    let (mut history, mut playback) = console(matrix(plain(RED)));
    playback.act(Start(MATRIX));
    assert_eq!(head(&mut playback), [255, 0]);
    playback.operate(DeskAction::Matrix(BOARD, MatrixAction::Press(0)));
    assert_eq!(head(&mut playback), [0, 255]);
    assert_eq!(board_state(&playback).on, [0, 3].into(), "green and plain");
    playback.operate(DeskAction::Matrix(BOARD, MatrixAction::Turn(1, 100)));
    assert_eq!(head(&mut playback), [100, 255], "a knob leaves the other parts");
    assert_eq!(board_state(&playback).knob(0, Primary::Red), 100);
    playback.operate(DeskAction::Matrix(BOARD, MatrixAction::Colour(0, Some(RED))));
    assert_eq!(head(&mut playback), [255, 0]);
    playback.operate(DeskAction::Matrix(BOARD, MatrixAction::Colour(9, Some(GREEN))));
    playback.operate(DeskAction::Matrix(BOARD, MatrixAction::Press(99)));
    assert_eq!(head(&mut playback), [255, 0], "there is no such colour or button");

    playback.operate(DeskAction::Key { key: "G".into(), down: true, page: None });
    assert_eq!(head(&mut playback), [0, 255]);
    let rename = Command::PutFunction(SCENE, scene(&[]));
    history.apply("test", "Something else", vec![rename]).unwrap();
    playback.set_plan(Arc::new(Plan::new(history.show())));
    assert_eq!(head(&mut playback), [0, 255], "other edits leave it");
    history.apply("test", "Blue", vec![Command::PutFunction(MATRIX, matrix(plain(0xff)))]).unwrap();
    playback.set_plan(Arc::new(Plan::new(history.show())));
    assert_eq!(head(&mut playback), [0, 0], "an edit of the matrix wins");
    assert_eq!(board_state(&playback).colours[0], Some(0xff));
}

#[test]
fn a_widget_changes_the_pattern_from_the_next_step_on() {
    let (_, mut playback) = console(matrix(Matrix { colours: vec![Some(RED)], ..columns() }));
    playback.act(Start(MATRIX));
    let lit = |playback: &mut Playback, ticks| {
        play(playback, ticks).iter().map(|frame| (frame[2] > 0, frame[6] > 0)).collect::<Vec<_>>()
    };
    let (left, right) = ((true, false), (false, true));
    assert_eq!(lit(&mut playback, 2), [left, right]);
    assert!(board_state(&playback).on.is_empty(), "the columns are not wide");
    playback.operate(DeskAction::Matrix(BOARD, MatrixAction::Press(2)));
    assert_eq!(board_state(&playback).on, [2].into());
    assert_eq!(lit(&mut playback, 5).windows(2).filter(|two| two[0] != two[1]).count(), 2);
    playback.operate(DeskAction::Matrix(BOARD, MatrixAction::Pattern(PatternRef::Plain)));
    assert_eq!(lit(&mut playback, 2)[1], (true, true));
    let unknown = MatrixAction::Pattern(PatternRef::Script("Gone".into()));
    playback.operate(DeskAction::Matrix(BOARD, unknown));
    assert_eq!(board_state(&playback).pattern, PatternRef::Plain);
}

#[test]
fn controllers_use_a_matrix_widget_and_get_its_lights() {
    let (_, mut playback) = console(matrix(plain(RED)));
    let lights = |playback: &mut Playback| -> Vec<u8> {
        let mut shown = [None; 6];
        for light in playback.take_lights() {
            shown[light.channel as usize] = Some(light.signal.value);
        }
        shown.into_iter().map(|value| value.unwrap_or(1)).collect()
    };
    assert_eq!(lights(&mut playback), [0, 0, 255, 0, 255, 0], "red, and plain is on");
    input(&mut playback, 1, 0);
    assert_eq!(board_state(&playback).colours[0], Some(RED), "letting go does nothing");
    input(&mut playback, 1, 127);
    assert_eq!(board_state(&playback).colours[0], Some(GREEN));
    input(&mut playback, 2, 0);
    input(&mut playback, 2, 30);
    assert_eq!(board_state(&playback).colours[0], Some(0x1e_ff00));
}

#[test]
fn a_matrix_keeps_its_live_looks_after_a_restart() {
    let (mut history, mut playback) = console(matrix(plain(RED)));
    playback.operate(DeskAction::Move(BOARD, 255));
    playback.operate(DeskAction::Matrix(BOARD, MatrixAction::Press(0)));
    play(&mut playback, 1);
    let saved = serde_json::to_string(&playback.saved()).unwrap();
    let mut again = Playback::default().with_patterns(Box::new(Scripts));
    let plan = Arc::new(Plan::new(history.show()));
    assert!(again.restore(plan, serde_json::from_str(&saved).unwrap(), Duration::ZERO));
    assert_eq!(head(&mut again), [0, 255]);
    assert_eq!(board_state(&again).value, 255);

    // The file has changed since then, but the engine cannot tell what.
    let reopened = |history: &History| {
        let mut playback = Playback::default().with_patterns(Box::new(Scripts));
        playback.restore_looks(&serde_json::from_str(&saved).unwrap());
        playback.set_plan(Arc::new(Plan::new(history.show())));
        playback.restore_desk(true, again.desk());
        playback.act(Start(MATRIX));
        playback.restore_cues(again.desk());
        assert_eq!(board_state(&playback).value, 255, "the fader is where it was");
        board_state(&playback).colours[0]
    };
    assert_eq!(reopened(&history), Some(GREEN));
    history.apply("test", "Blue", vec![Command::PutFunction(MATRIX, matrix(plain(0xff)))]).unwrap();
    assert_eq!(reopened(&history), Some(0xff), "an edit of the matrix wins");
}

const CENTRAL: CentralColourId = CentralColourId(1);
const OTHER_CENTRAL: CentralColourId = CentralColourId(2);
const SETTER: FunctionId = FunctionId(3);

/// The columns follow a red central colour and a blue one, and a scene makes the first green. The matrix runs.
fn following() -> (History, Playback) {
    let (mut history, mut playback) = console(matrix(columns()));
    let central = |rgb| CentralColour { rgb, ..CentralColour::default() };
    let colours = vec![
        Command::PutCentralColour(CENTRAL, central(RED)),
        Command::PutCentralColour(OTHER_CENTRAL, central(0xff)),
    ];
    history.apply("test", "Colours", colours).unwrap();
    let mut columns = columns();
    columns.follow(history.show(), 0, CENTRAL);
    columns.follow(history.show(), 1, OTHER_CENTRAL);
    let setter = Scene { sets_colours: [(CENTRAL, GREEN)].into(), ..Scene::default() };
    let functions = vec![
        Command::PutFunction(MATRIX, matrix(columns)),
        Command::PutFunction(SETTER, function(FunctionKind::Scene(setter))),
    ];
    history.apply("test", "Follow", functions).unwrap();
    playback.set_plan(Arc::new(Plan::new(history.show())));
    playback.act(Start(MATRIX));
    play(&mut playback, 2);
    (history, playback)
}

fn is_plain(playback: &Playback) -> bool {
    board_state(playback).on.contains(&3)
}

#[test]
fn live_looks_stay_while_a_scene_sets_their_colour() {
    let (mut history, mut playback) = following();
    playback.act(Start(SETTER));
    play(&mut playback, 2);
    playback.operate(DeskAction::Matrix(BOARD, MatrixAction::Press(3)));
    play(&mut playback, 2);
    assert!(is_plain(&playback));
    assert_eq!(board_state(&playback).colours[0], Some(GREEN));

    let saved = serde_json::to_string(&playback.saved()).unwrap();
    let plan = |history: &History| Arc::new(Plan::new(history.show()));
    let mut again = Playback::default().with_patterns(Box::new(Scripts));
    assert!(again.restore(plan(&history), serde_json::from_str(&saved).unwrap(), Duration::ZERO));
    play(&mut again, 2);
    assert!(is_plain(&again));
    assert_eq!(head(&mut again), [0, 255]);

    // The scene does not run any more.
    let mut reopened = Playback::default().with_patterns(Box::new(Scripts));
    reopened.restore_looks(&serde_json::from_str(&saved).unwrap());
    reopened.set_plan(plan(&history));
    reopened.restore_desk(true, again.desk());
    reopened.act(Start(MATRIX));
    play(&mut reopened, 2);
    assert!(is_plain(&reopened));
    assert_eq!(head(&mut reopened), [255, 0]);

    let rename = Command::PutFunction(SCENE, scene(&[]));
    history.apply("test", "Something else", vec![rename]).unwrap();
    playback.set_plan(plan(&history));
    play(&mut playback, 2);
    assert!(is_plain(&playback), "other edits leave it");
    playback.act(Stop(SETTER));
    play(&mut playback, 2);
    assert_eq!(head(&mut playback), [255, 0]);
}

#[test]
fn a_colour_from_the_console_does_not_follow_any_more() {
    let (_, mut playback) = following();
    playback.operate(DeskAction::Matrix(BOARD, MatrixAction::Colour(1, Some(0x11))));
    play(&mut playback, 2);
    playback.act(Start(SETTER));
    play(&mut playback, 2);
    assert_eq!(board_state(&playback).colours[..2], [Some(GREEN), Some(0x11)]);
    playback.operate(DeskAction::Matrix(BOARD, MatrixAction::Colour(0, Some(0x22))));
    playback.act(Stop(SETTER));
    play(&mut playback, 2);
    assert_eq!(board_state(&playback).colours[..2], [Some(0x22), Some(0x11)]);
}

#[test]
fn a_matrix_without_colours_stays_red_when_the_second_one_follows() {
    let (history, _) = following();
    let mut empty = Matrix { colours: Vec::new(), ..columns() };
    empty.follow(history.show(), 1, OTHER_CENTRAL);
    assert_eq!(empty.colours, [Some(RED), Some(0xff)]);
}

#[test]
fn a_widget_only_shows_scripts_of_the_show() {
    let (mut history, _) = console(matrix(plain(RED)));
    let mut board = board();
    let missing = MatrixSetting::Pattern(PatternRef::Script("Waves".into()), BTreeMap::new());
    board.controls[0].sets = missing;
    let put = Command::PutWidget(BOARD, widget(Some(DESK), WidgetKind::Matrix(board)));
    let script = Command::PutScript("Waves".into(), "source".into());
    let too_early = [put.clone(), script.clone()];
    assert_eq!(history.check(&too_early), Err(CommandError::UnknownScript("Waves".into())));
    history.check(&[script, put]).unwrap();
}

#[test]
fn a_widget_checks_its_colours_and_keeps_its_scripts() {
    let (mut history, _) = console(matrix(plain(RED)));
    let error =
        history.apply("test", "", vec![Command::RemoveScript("Columns".into())]).unwrap_err();
    assert_eq!(error, CommandError::ScriptInUse("Columns".into()));
    let mut wrong = board();
    for colour in
        [MatrixSetting::Colour(MATRIX_COLOURS, None), MatrixSetting::Colour(0, Some(1 << 24))]
    {
        wrong.controls[0].sets = colour;
        let wrong = widget(Some(DESK), WidgetKind::Matrix(wrong.clone()));
        let error = history.apply("test", "", vec![Command::PutWidget(BOARD, wrong)]).unwrap_err();
        assert_eq!(error, CommandError::TooManyColours(BOARD));
    }
    history.apply("test", "", vec![Command::RemoveFunction(MATRIX)]).unwrap();
    assert_eq!(history.show().console[&BOARD].function(), None);
}

fn sound(colours: Vec<Option<u32>>) -> Matrix {
    Matrix { pattern: PatternRef::Sound, colours, ..plain(0) }
}

/// A matrix with that many columns and rows, and what is on it: red, green and blue of each head.
fn hears(size: (u32, u32), heads: [(u32, u32); 2], colours: Vec<Option<u32>>) -> [[u8; 3]; 2] {
    let mut history = stage(matrix(sound(colours)));
    let mut group = history.show().groups[&GROUP].clone();
    (group.width, group.height) = size;
    for (head, (x, y)) in group.heads.iter_mut().zip(heads) {
        (head.x, head.y) = (x as _, y as _);
    }
    history.apply("test", "Change the grid", vec![Command::PutGroup(GROUP, group)]).unwrap();
    let mut playback = playback(&history);
    playback.act(Start(MATRIX));
    playback.tick(TICK);
    let listeners = playback.listeners();
    let [(id, Listener { bands, .. })] = listeners[..] else { panic!("{listeners:?}") };
    assert_eq!(id, ListenerId::Matrix(MATRIX));
    // Each band is half as loud as the one before it.
    let bands = (0..bands).map(|band| 200_u8.checked_shr(band.into()).unwrap_or(0)).collect();
    playback.hear(id, Levels { volume: 200, bands });
    let bar = playback.tick(TICK)[0][100..109].to_vec();
    [2, 6].map(|red| [bar[red], bar[red + 1], bar[red + 2]])
}

#[test]
fn shows_the_sound_in_bars() {
    const DARK: [u8; 3] = [0; 3];
    const RED: [u8; 3] = [255, 0, 0];
    let red = || vec![Some(0xff_0000)];
    // Of 10 rows, the volume is 200 / 255 * 10 = 7 high, and the second band 7 / 2 = 3.
    assert_eq!(hears((2, 10), [(0, 3), (0, 2)], red()), [RED, DARK]);
    assert_eq!(hears((2, 10), [(1, 7), (1, 6)], red()), [RED, DARK]);
    assert_eq!(hears((2, 10), [(1, 7), (1, 6)], vec![]), [RED, DARK], "red without a colour");
    // (0 - 255) / 9 = -28 for each row.
    let two = vec![Some(0xff_0000), Some(0x00_00ff)];
    assert_eq!(hears((2, 10), [(0, 3), (0, 9)], two), [[171, 0, 84], [3, 0, 252]]);
    // QLC+ stays dark if there are more columns than the 32 bands it can hear.
    assert_eq!(hears((64, 1), [(1, 0), (2, 0)], red()), [DARK, DARK], "200 / 255 is no row");
    assert_eq!(hears((64, 10), [(1, 3), (2, 7)], red()), [RED, RED]);
}

#[test]
fn only_listens_while_it_runs() {
    let mut playback = playback(&stage(matrix(sound(vec![Some(0xff_0000)]))));
    assert_eq!(playback.listeners(), []);
    playback.act(Start(MATRIX));
    playback.tick(TICK);
    let [(id, _)] = playback.listeners()[..] else { panic!("it does not listen") };
    playback.hear(id, Levels { volume: 255, bands: vec![255, 255] });
    assert_eq!(playback.tick(TICK)[0][102], 255);
    playback.act(Stop(MATRIX));
    playback.tick(TICK);
    playback.tick(TICK);
    assert_eq!(playback.listeners(), []);
    playback.act(Start(MATRIX));
    assert_eq!(playback.tick(TICK)[0][102], 0, "what it heard before is over");
}

#[test]
fn tells_why_a_picture_is_missing() {
    let picture = |file: &str| {
        let picture = MatrixPicture { file: file.into(), ..MatrixPicture::default() };
        stage(matrix(Matrix { pattern: PatternRef::Picture(picture), ..plain(0) }))
    };
    let playback_of = |file| playback(&picture(file));
    let mut playback = playback_of("logo.png");
    assert!(
        playback.matrix_problems().is_empty() && !playback.take_new_problems(),
        "not known yet"
    );
    playback.tick(TICK);
    assert!(playback.take_new_problems() && !playback.take_new_problems());
    assert_eq!(playback.matrix_problems(), [(MATRIX, "no such file".into())].into());
    playback.set_plan(Arc::new(Plan::new(stage(matrix(plain(0))).show())));
    assert!(playback.matrix_problems().is_empty());
    assert!(playback_of("").matrix_problems().is_empty(), "nobody chose one yet");
}

#[test]
fn an_edit_leaves_the_light_until_the_new_pattern_is_there() {
    let mut history = stage(matrix(plain(RED)));
    let mut playback = playback(&history);
    playback.act(Start(MATRIX));
    let lit = playback.tick(TICK).to_vec();
    assert_eq!(lit[0][102], 255);
    let picture = MatrixPicture { file: "slow.png".into(), ..MatrixPicture::default() };
    let edited = matrix(Matrix { pattern: PatternRef::Picture(picture), ..plain(0) });
    history.apply("test", "Show a picture", vec![Command::PutFunction(MATRIX, edited)]).unwrap();
    // It is asked at once, and then in each tick.
    playback.set_plan(Arc::new(Plan::new(history.show())));
    assert_eq!(playback.tick(TICK), lit);
    assert_eq!(playback.tick(TICK), lit);
    assert_eq!(playback.tick(TICK)[0][102], 0, "now the new pattern draws");
}

type Picture = (u32, u32, u32, i32);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Seen {
    Begun(Picture),
    Drawn(Picture),
    Rewound,
}

/// Keeps what it has begun and drawn.
#[derive(Clone, Debug, Default)]
struct Recorder {
    seen: Arc<Mutex<Vec<Seen>>>,
    late: Arc<Mutex<Option<Pixels>>>,
    problem: Arc<Mutex<Option<String>>>,
}

impl Pattern for Recorder {
    fn colour_count(&mut self) -> usize {
        2
    }
    fn set_colours(&mut self, _colours: &[u32]) {}
    fn set_property(&mut self, _name: &str, _value: &str) -> bool {
        false
    }
    fn property(&mut self, _name: &str) -> Option<String> {
        None
    }
    fn colours(&mut self) -> Vec<u32> {
        Vec::new()
    }
    fn step_count(&mut self, _width: u32, _height: u32) -> i32 {
        3
    }
    fn draw(&mut self, width: u32, height: u32, colour: u32, step: i32) -> Option<Pixels> {
        self.seen.lock().unwrap().push(Seen::Drawn((width, height, colour, step)));
        None
    }
    fn begin(&mut self, width: u32, height: u32, colour: u32, step: i32) {
        self.seen.lock().unwrap().push(Seen::Begun((width, height, colour, step)));
    }
    fn rewind(&mut self) {
        self.seen.lock().unwrap().push(Seen::Rewound);
    }
    fn late(&mut self) -> Option<Pixels> {
        self.late.lock().unwrap().take()
    }
    fn problem(&self) -> Option<String> {
        self.problem.lock().unwrap().clone()
    }
}

impl PatternSource for Recorder {
    fn script(&mut self, _source: &str) -> Option<Box<dyn Pattern>> {
        Some(Box::new(self.clone()))
    }
    fn text(&mut self, _text: &MatrixText) -> Box<dyn Pattern> {
        unreachable!()
    }
    fn picture(&mut self, _picture: &MatrixPicture) -> Box<dyn Pattern> {
        unreachable!()
    }
    fn run(
        &mut self,
        _source: &str,
        _channels: BTreeMap<FixtureId, u32>,
    ) -> Option<Box<dyn RunningScript>> {
        None
    }
    fn begin_tick(&mut self) {}
}

#[test]
fn all_matrices_begin_to_draw_before_one_has_to_finish() {
    let mut history = stage(matrix(columns()));
    let other = FunctionId(MATRIX.0 + 1);
    let both = vec![Command::PutFunction(other, matrix(Matrix { backward: true, ..columns() }))];
    history.apply("Test", "Another", both).unwrap();
    let patterns = Recorder::default();
    let mut playback = Playback::default().with_patterns(Box::new(patterns.clone()));
    playback.set_plan(Plan::new(history.show()).into());
    playback.act(Start(MATRIX));
    playback.act(Start(other));
    play(&mut playback, 1);
    let pictures = [(2, 1, 0xffff_0000, 0), (2, 1, 0xff00_00ff, 2)];
    let wanted = pictures.map(Seen::Begun).into_iter().chain(pictures.map(Seen::Drawn));
    let mut seen = patterns.seen.lock().unwrap().clone();
    seen.retain(|seen| *seen != Seen::Rewound);
    assert_eq!(seen, Vec::from_iter(wanted));
}

#[test]
fn a_picture_is_drawn_before_the_matrix_starts_again() {
    let mut history = stage(matrix(columns()));
    let script = FunctionId(MATRIX.0 + 1);
    let text = "wait:100\nstopfunction:1\nstartfunction:1\nwait:1h";
    let kind = FunctionKind::Script(Script::new(text));
    history.apply("Test", "Script", vec![Command::PutFunction(script, function(kind))]).unwrap();
    let patterns = Recorder::default();
    let mut playback = Playback::default().with_patterns(Box::new(patterns.clone()));
    playback.set_plan(Plan::new(history.show()).into());
    playback.act(Start(MATRIX));
    playback.act(Start(script));
    play(&mut playback, 4);
    let seen = patterns.seen.lock().unwrap().clone();
    assert_eq!(seen.iter().filter(|seen| **seen == Seen::Rewound).count(), 2, "{seen:?}");
    assert_ne!(seen.last(), Some(&Seen::Rewound));
    for two in seen.windows(2) {
        assert!(!matches!(two, [Seen::Begun(_), Seen::Rewound]), "{seen:?}");
    }
}

#[test]
fn a_late_picture_is_shown_and_a_late_problem_is_told() {
    // It only has to draw once.
    let speed = Speed { duration: 60_000, ..Speed::default() };
    let history = stage(Function { speed, ..matrix(columns()) });
    let patterns = Recorder::default();
    let mut playback = Playback::default().with_patterns(Box::new(patterns.clone()));
    playback.set_plan(Plan::new(history.show()).into());
    playback.act(Start(MATRIX));
    let before = play(&mut playback, 3)[2];
    *patterns.late.lock().unwrap() = Some(vec![vec![0xff_0000, 0]]);
    let after = play(&mut playback, 3);
    assert_ne!(after[0], before);
    assert_eq!(after[2], after[0]);
    assert!(!playback.take_new_problems());
    *patterns.problem.lock().unwrap() = Some("broken".into());
    play(&mut playback, 1);
    assert!(playback.take_new_problems() && !playback.take_new_problems());
    assert_eq!(playback.matrix_problems(), [(MATRIX, "broken".into())].into());
    play(&mut playback, 3);
    assert!(!playback.take_new_problems());
}

#[test]
fn a_matrix_that_starts_again_does_not_show_its_last_picture() {
    let history = stage(matrix(columns()));
    let patterns = Recorder::default();
    let mut playback = Playback::default().with_patterns(Box::new(patterns.clone()));
    playback.set_plan(Plan::new(history.show()).into());
    playback.act(Start(MATRIX));
    play(&mut playback, 1);
    *patterns.late.lock().unwrap() = Some(vec![vec![0xff_0000, 0]]);
    assert_ne!(play(&mut playback, 2)[1], [0; 9]);
    playback.act(Stop(MATRIX));
    play(&mut playback, 2);
    playback.act(Start(MATRIX));
    // Its first picture is not there yet.
    assert_eq!(play(&mut playback, 3), [[0; 9]; 3]);
}

#[test]
fn tells_when_a_pattern_breaks_while_it_draws() {
    let history = stage(matrix(columns()));
    let patterns = Recorder::default();
    let mut playback = Playback::default().with_patterns(Box::new(patterns.clone()));
    playback.set_plan(Plan::new(history.show()).into());
    playback.act(Start(MATRIX));
    play(&mut playback, 2);
    assert!(!playback.take_new_problems());
    *patterns.problem.lock().unwrap() = Some("broken".into());
    play(&mut playback, 1);
    assert!(playback.take_new_problems() && !playback.take_new_problems());
}

#[test]
fn a_broken_pattern_has_no_steps_and_is_not_shown_again() {
    let speed = Speed { duration: 60_000, ..Speed::default() };
    let function = Function { speed, ..matrix(columns()) };
    let history = stage(function.clone());
    let mut patterns = Recorder::default();
    *patterns.problem.lock().unwrap() = Some("broken".into());
    assert_eq!(matrix_steps(history.show(), &columns(), &mut patterns), Err(NoSteps::Fails));
    let mut preview = MatrixPreview::new(history.show(), &function, &mut patterns).unwrap();
    assert!(preview.advance(20).is_some());
    assert!((0..5).all(|_| preview.advance(20).is_none()));
}

#[test]
fn changes_can_wait_for_the_next_round() {
    // Two steps of a tick each, so the second one ends a round.
    let red = Matrix { colours: vec![Some(RED)], ..columns() };
    let (mut history, mut playback) = console(matrix(red));
    let waiting = MatrixWidget { waits: true, ..board() };
    let waiting = widget(Some(DESK), WidgetKind::Matrix(waiting));
    history.apply("test", "Wait", vec![Command::PutWidget(BOARD, waiting)]).unwrap();
    playback.set_plan(Arc::new(Plan::new(history.show())));
    // Red and green of both heads.
    let next = |playback: &mut Playback| {
        let sent = play(playback, 1).remove(0);
        [sent[2], sent[3], sent[6], sent[7]]
    };
    playback.operate(DeskAction::Move(BOARD, 255));
    assert_eq!(next(&mut playback), [255, 0, 0, 0]);
    input(&mut playback, 1, 255);
    assert!(board_state(&playback).on.contains(&0), "the button shows what was asked for");
    input(&mut playback, 2, 51);
    assert_eq!(board_state(&playback).colours[0], Some(0x33_ff00), "a knob goes on from there");
    assert_eq!(next(&mut playback), [0, 0, 255, 0], "the round is not over");
    assert_eq!(next(&mut playback), [51, 255, 0, 0]);
    input(&mut playback, 4, 255);
    assert_eq!(next(&mut playback), [0, 0, 51, 255]);
    assert_eq!(next(&mut playback), [51, 255, 51, 255]);
    assert_eq!(board_state(&playback).pattern, PatternRef::Plain);

    playback.operate(DeskAction::Move(BOARD, 0));
    play(&mut playback, 1);
    input(&mut playback, 2, 0);
    playback.operate(DeskAction::Move(BOARD, 255));
    assert_eq!(next(&mut playback), [0, 255, 0, 255], "what does not run does not wait");
}

/// Two widgets for one matrix, of which only the first waits.
fn waiting_console(matrix: Function) -> Playback {
    let (mut history, mut playback) = console(matrix);
    let waiting = MatrixWidget { waits: true, ..board() };
    let waiting = widget(Some(DESK), WidgetKind::Matrix(waiting));
    let other = MatrixWidget { controls: Vec::new(), fader: Trigger::default(), ..board() };
    let other = widget(Some(DESK), WidgetKind::Matrix(other));
    let commands = vec![Command::PutWidget(BOARD, waiting), Command::PutWidget(OTHER, other)];
    history.apply("test", "Wait", commands).unwrap();
    playback.set_plan(Arc::new(Plan::new(history.show())));
    playback.operate(DeskAction::Move(BOARD, 255));
    playback
}

#[test]
fn a_matrix_with_one_step_has_rounds_in_ping_pong_too() {
    let plain = Matrix { pattern: PatternRef::Plain, order: RunOrder::PingPong, ..columns() };
    for ticks in [1, 2, 3, 4, 5] {
        let mut playback = waiting_console(matrix(plain.clone()));
        play(&mut playback, ticks);
        let green = MatrixAction::Colour(0, Some(GREEN));
        playback.operate(DeskAction::Matrix(BOARD, green));
        let sent = play(&mut playback, 4).remove(3);
        assert_eq!(sent[2..4], [0, 255], "after {ticks} ticks");
    }
}

#[test]
fn the_latest_change_wins_whether_it_waits_or_not() {
    let red = Matrix { colours: vec![Some(RED)], ..columns() };
    let mut playback = waiting_console(matrix(red));
    play(&mut playback, 1);
    let colour = |widget, colour| DeskAction::Matrix(widget, MatrixAction::Colour(0, Some(colour)));
    playback.operate(colour(BOARD, GREEN));
    playback.operate(colour(OTHER, RED));
    for _ in 0..6 {
        let sent = play(&mut playback, 1).remove(0);
        assert_eq!([sent[3], sent[7]], [0, 0], "nothing is green any more");
    }
}

#[test]
fn a_tap_begins_the_round_with_what_waited() {
    let speed = Speed { duration: 1000, ..Speed::default() };
    let red = Matrix { colours: vec![Some(RED)], ..columns() };
    let slow = Function { speed, ..matrix(red) };
    let (mut history, mut playback) = console(slow);
    let waiting = MatrixWidget { waits: true, ..board() };
    let taps =
        DialFunction { function: MATRIX, fade_in: None, fade_out: None, duration: Some(1000) };
    let dial = SpeedDial { time: 1000, functions: vec![taps], ..SpeedDial::default() };
    let commands = vec![
        Command::PutWidget(BOARD, widget(Some(DESK), WidgetKind::Matrix(waiting))),
        Command::PutWidget(OTHER, widget(Some(DESK), WidgetKind::SpeedDial(dial))),
    ];
    history.apply("test", "Tap", commands).unwrap();
    playback.set_plan(Arc::new(Plan::new(history.show())));
    playback.operate(DeskAction::Move(BOARD, 255));
    play(&mut playback, 5);
    // Only the second tap has a time.
    playback.operate(DeskAction::Dial(OTHER, DialAction::Tap));
    let sent = play(&mut playback, 10).remove(9);
    assert_eq!([sent[2], sent[6]], [0, 255], "the last step");
    input(&mut playback, 1, 255);
    playback.operate(DeskAction::Dial(OTHER, DialAction::Tap));
    let sent = play(&mut playback, 1).remove(0);
    assert_eq!([sent[2], sent[3]], [0, 255]);
}

#[test]
fn a_matrix_on_a_group_that_is_too_large_does_nothing() {
    for (width, height, plays) in [
        (999, 999, true),
        (3000, 1, true),
        (1, 3000, true),
        (1000, 999, false),
        (u32::MAX, 0, false),
    ] {
        let mut history = stage(matrix(plain(0xff0000)));
        let (&id, group) = history.show().groups.first_key_value().unwrap();
        let group = FixtureGroup { width, height, ..group.clone() };
        history.apply("test", "Resize", vec![Command::PutGroup(id, group)]).unwrap();
        let mut playback = playback(&history);
        let (&id, function) = history.show().functions.first_key_value().unwrap();
        playback.act(LiveAction::Start(id));
        let lit = play(&mut playback, 2)[1].iter().any(|value| *value > 0);
        assert_eq!(lit, plays, "{width} x {height}");
        assert_eq!(MatrixPreview::new(history.show(), function, &mut Scripts).is_some(), plays);
    }
}

/// Says that it accepts any number of colours.
#[derive(Debug)]
struct Greedy {
    got: Arc<AtomicUsize>,
}

impl Pattern for Greedy {
    fn colour_count(&mut self) -> usize {
        i32::MAX as usize
    }
    fn set_colours(&mut self, colours: &[u32]) {
        self.got.store(colours.len(), Ordering::Relaxed);
    }
    fn set_property(&mut self, _name: &str, _value: &str) -> bool {
        false
    }
    fn property(&mut self, _name: &str) -> Option<String> {
        None
    }
    fn colours(&mut self) -> Vec<u32> {
        Vec::new()
    }
    fn step_count(&mut self, _width: u32, _height: u32) -> i32 {
        1
    }
    fn draw(&mut self, width: u32, height: u32, _colour: u32, _step: i32) -> Option<Pixels> {
        Some(vec![vec![0; width as usize]; height as usize])
    }
}

#[derive(Debug)]
struct GreedySource {
    got: Arc<AtomicUsize>,
}

impl PatternSource for GreedySource {
    fn script(&mut self, _source: &str) -> Option<Box<dyn Pattern>> {
        Some(Box::new(Greedy { got: self.got.clone() }))
    }
    fn text(&mut self, _text: &MatrixText) -> Box<dyn Pattern> {
        unreachable!("the matrix has a script")
    }
    fn picture(&mut self, _picture: &MatrixPicture) -> Box<dyn Pattern> {
        unreachable!("the matrix has a script")
    }
    fn run(
        &mut self,
        _source: &str,
        _channels: BTreeMap<FixtureId, u32>,
    ) -> Option<Box<dyn RunningScript>> {
        None
    }
    fn begin_tick(&mut self) {}
}

#[test]
fn a_script_that_wants_endless_colours_gets_enough() {
    let history = stage(matrix(columns()));
    let got = Arc::new(AtomicUsize::new(0));
    let function = history.show().functions.first_key_value().unwrap().1;
    let mut source = GreedySource { got: got.clone() };
    assert!(MatrixPreview::new(history.show(), function, &mut source).is_some());
    let count = got.load(Ordering::Relaxed);
    assert!((5..=1000).contains(&count), "{count}");
}

/// A fader that moved without the show, as while somebody looks for a control, comes back before it counts.
#[test]
fn a_fader_that_was_away_does_not_jump() {
    // The one for the level, and the one for a colour.
    for channel in [0, 2] {
        let (_, mut playback) = console(matrix(plain(RED)));
        input(&mut playback, channel, 200);
        let before = playback.desk().clone();
        playback.keep_out(0, channel, 90);
        input(&mut playback, channel, 95);
        assert_eq!(*playback.desk(), before);
        input(&mut playback, channel, 210);
        assert_ne!(*playback.desk(), before);
    }
}
