//! A small rig with an engine, and short ways to write functions for it.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use qlcrs_core::*;
use qlcrs_engine::Engine;

/// Channels: 0 dimmer, 1 red, 2 green, 3 blue, 4 colour wheel. At address 0 and 10.
pub const PAR: FixtureId = FixtureId(1);
pub const PAR_2: FixtureId = FixtureId(2);
/// Channels: 0 pan, 1 pan fine, 2 tilt, 3 dimmer. At address 20 and 30.
pub const HEAD: FixtureId = FixtureId(3);
pub const HEAD_2: FixtureId = FixtureId(4);
/// Both pars next to each other.
pub const PARS: GroupId = GroupId(1);

/// Set the dimmer of the first par to 10, 20 and 30.
pub const TEN: FunctionId = FunctionId(1);
pub const TWENTY: FunctionId = FunctionId(2);
pub const THIRTY: FunctionId = FunctionId(3);
/// The function that a story is about.
pub const IT: FunctionId = FunctionId(10);

/// How much time passes between two values of [`Stage::play`].
pub const TICK_MS: u32 = 100;

pub struct Stage {
    pub engine: Engine,
}

impl Stage {
    pub fn new() -> Self {
        Self::with(Engine::new(Show::default(), |_| None))
    }

    /// An engine with the devices that a story needs.
    pub fn with(engine: Engine) -> Self {
        let mut stage = Self { engine };
        let group = FixtureGroup {
            name: "Pars".into(),
            width: 2,
            height: 1,
            heads: vec![cell(0, PAR), cell(1, PAR_2)],
        };
        let dimmer = |value| scene(&[(PAR, 0, value)]);
        stage.edit(vec![
            Command::PutDefinition(Arc::new(par())),
            Command::PutDefinition(Arc::new(moving_head())),
            Command::PutFixture(PAR, fixture(&par(), 0)),
            Command::PutFixture(PAR_2, fixture(&par(), 10)),
            Command::PutFixture(HEAD, fixture(&moving_head(), 20)),
            Command::PutFixture(HEAD_2, fixture(&moving_head(), 30)),
            Command::PutGroup(PARS, group),
            Command::PutScript("Columns".into(), COLUMNS.into()),
            Command::PutFunction(TEN, dimmer(10)),
            Command::PutFunction(TWENTY, dimmer(20)),
            Command::PutFunction(THIRTY, dimmer(30)),
        ]);
        stage
    }

    /// A stage on which [`IT`] is already started.
    pub fn playing(it: Function) -> Self {
        let mut stage = Self::new();
        stage.put(it);
        stage.start(IT);
        stage
    }

    pub fn edit(&mut self, commands: Vec<Command>) {
        self.engine.apply("Test", "Edit", commands).unwrap();
    }

    pub fn refuses(&mut self, command: Command) -> CommandError {
        self.engine.apply("Test", "Edit", vec![command]).unwrap_err()
    }

    /// Adds or replaces [`IT`].
    pub fn put(&mut self, it: Function) {
        self.edit(vec![Command::PutFunction(IT, it)]);
    }

    pub fn change_fixture(&mut self, id: FixtureId, change: impl FnOnce(&mut Fixture)) {
        let mut fixture = self.engine.show().fixtures[&id].clone();
        change(&mut fixture);
        self.edit(vec![Command::PutFixture(id, fixture)]);
    }

    pub fn start(&mut self, id: FunctionId) {
        self.engine.act(LiveAction::Start(id));
    }

    pub fn stop(&mut self, id: FunctionId) {
        self.engine.act(LiveAction::Stop(id));
    }

    /// The values of a channel, counted from 0, in the next ticks.
    pub fn play(&mut self, channel: usize, ticks: usize) -> Vec<u8> {
        let tick = |_| {
            self.engine.tick(Duration::from_millis(TICK_MS.into()));
            self.engine.frames()[0][channel]
        };
        (0..ticks).map(tick).collect()
    }

    /// Lets time pass until this is so, for what devices do on their own.
    pub fn until(&mut self, what: &str, mut is_so: impl FnMut(&Stage) -> bool) {
        let start = Instant::now();
        while !is_so(self) {
            let known = self.engine.snapshot().devices;
            assert!(start.elapsed() < Duration::from_secs(30), "{what}, but: {known:?}");
            thread::sleep(Duration::from_millis(5));
            self.engine.tick(Duration::from_millis(5));
            self.engine.events();
        }
    }

    /// The first channels of the universe after the next tick.
    pub fn look<const N: usize>(&mut self, first: usize) -> [u8; N] {
        self.play(0, 1);
        self.engine.frames()[0][first..first + N].try_into().unwrap()
    }

    /// Uses the console. A slider takes one more tick to start a function, so this takes two.
    pub fn operate(&mut self, action: DeskAction) {
        self.engine.operate(None, action);
        self.play(0, 2);
    }

    pub fn state(&mut self, widget: WidgetId) -> WidgetState {
        self.engine.events();
        self.engine.snapshot().desk[&widget].clone()
    }

    pub fn running(&mut self) -> Vec<FunctionId> {
        self.engine.events();
        self.engine.snapshot().live.active
    }
}

fn channel(name: &str, group: ChannelGroup, colour: Option<Colour>) -> ChannelDef {
    ChannelDef {
        name: name.into(),
        group,
        colour,
        fine: name.ends_with("fine"),
        default: 0,
        ..ChannelDef::default()
    }
}

fn definition(model: &str, channels: Vec<ChannelDef>) -> FixtureDef {
    let mode = FixtureMode {
        name: "Standard".into(),
        channels: (0..channels.len()).collect(),
        physical: Some(Physical { pan_degrees: 540, tilt_degrees: 270, ..Physical::default() }),
        ..FixtureMode::default()
    };
    let small = FixtureMode { name: "Small".into(), channels: vec![0], ..FixtureMode::default() };
    FixtureDef {
        manufacturer: "Test".into(),
        model: model.into(),
        kind: "Other".into(),
        channels,
        modes: vec![mode, small],
        ..FixtureDef::default()
    }
}

pub fn par() -> FixtureDef {
    let light = |name, colour| channel(name, ChannelGroup::Intensity, colour);
    definition(
        "Par",
        vec![
            light("Dimmer", None),
            light("Red", Some(Colour::Red)),
            light("Green", Some(Colour::Green)),
            light("Blue", Some(Colour::Blue)),
            channel("Wheel", ChannelGroup::Colour, None),
        ],
    )
}

/// Channels: 0 white, 1 amber, 2 UV, 3 shutter with a strobe from 10 to 110.
pub fn strobe() -> FixtureDef {
    let light = |name, colour| channel(name, ChannelGroup::Intensity, Some(colour));
    let strobe = Capability {
        min: 10,
        max: 110,
        name: "Strobe".into(),
        preset: "StrobeSlowToFast".into(),
        ..Capability::default()
    };
    let shutter = ChannelDef {
        capabilities: vec![strobe],
        ..channel("Shutter", ChannelGroup::Shutter, None)
    };
    let lights = [("White", Colour::White), ("Amber", Colour::Amber), ("UV", Colour::Uv)];
    let mut channels: Vec<_> = lights.map(|(name, colour)| light(name, colour)).into();
    channels.push(shutter);
    definition("Strobe", channels)
}

pub fn moving_head() -> FixtureDef {
    definition(
        "Head",
        vec![
            channel("Pan", ChannelGroup::Pan, None),
            channel("Pan fine", ChannelGroup::Pan, None),
            channel("Tilt", ChannelGroup::Tilt, None),
            channel("Dimmer", ChannelGroup::Intensity, None),
        ],
    )
}

pub fn fixture(def: &FixtureDef, address: u16) -> Fixture {
    Fixture {
        name: format!("{} at {address}", def.model),
        def: DefKey::of(def),
        mode: "Standard".into(),
        universe: 0,
        address,
        merge: BTreeMap::new(),
        no_fade: BTreeSet::new(),
        modifiers: BTreeMap::new(),
    }
}

/// The only head of a fixture, in the first row of a group.
pub fn cell(x: u32, fixture: FixtureId) -> GroupHead {
    GroupHead { x, y: 0, fixture, head: 0 }
}

pub fn values(list: &[(FixtureId, u16, u8)]) -> Values {
    let mut values = Values::new();
    for &(fixture, channel, value) in list {
        values.entry(fixture).or_default().insert(channel, value);
    }
    values
}

pub fn function(kind: FunctionKind) -> Function {
    Function {
        name: "It".into(),
        folder: String::new(),
        hidden: false,
        speed: Speed::default(),
        tempo: Tempo::Time,
        blend: Blend::Normal,
        kind,
    }
}

pub fn timed(fade_in: u32, fade_out: u32, duration: u32, function: Function) -> Function {
    Function { speed: Speed { fade_in, fade_out, duration }, ..function }
}

pub fn scene(list: &[(FixtureId, u16, u8)]) -> Function {
    function(FunctionKind::Scene(Scene { values: values(list), ..Scene::default() }))
}

pub fn collection(members: &[FunctionId]) -> Function {
    function(FunctionKind::Collection(members.to_vec()))
}

/// Goes to the next function in every tick.
pub fn chaser(functions: &[FunctionId], order: RunOrder, backward: bool) -> Function {
    let step = |&function| ChaserStep { function, speed: Speed::default(), note: String::new() };
    let timing = Timing { order, backward, duration: SpeedSource::Common, ..Timing::default() };
    let chaser = Chaser { steps: functions.iter().map(step).collect(), timing };
    timed(0, 0, TICK_MS, function(FunctionKind::Chaser(chaser)))
}

/// Lights one column after the other, from the side that its setting says.
const COLUMNS: &str = r#"(function () {
    var algo = {
        apiVersion: 2, name: "Columns", acceptColors: 2, side: "Left",
        properties: ["name:side|type:list|display:Side|values:Left,Right|write:setSide|read:getSide"],
    };
    algo.setSide = function (side) { algo.side = side; };
    algo.getSide = function () { return algo.side; };
    algo.rgbMapStepCount = function (width, height) { return width; };
    algo.rgbMap = function (width, height, rgb, step) {
        var lit = algo.side === "Left" ? step : width - 1 - step;
        var map = [];
        for (var y = 0; y < height; y++) {
            map[y] = [];
            for (var x = 0; x < width; x++) { map[y][x] = x === lit ? rgb : 0; }
        }
        return map;
    };
    return algo;
})()"#;

fn matrix(pattern: PatternRef, colour: u32, order: RunOrder, backward: bool) -> Function {
    let matrix = Matrix {
        followed: BTreeMap::new(),
        group: Some(PARS),
        pattern,
        properties: BTreeMap::new(),
        colours: vec![Some(colour)],
        drives: MatrixDrives::Colour,
        order,
        backward,
    };
    timed(0, 0, TICK_MS, function(FunctionKind::Matrix(matrix)))
}

/// All pixels in one colour.
pub fn plain_matrix(colour: u32) -> Function {
    matrix(PatternRef::Plain, colour, RunOrder::Loop, false)
}

/// One red column after the other, one in each tick.
pub fn columns_matrix(order: RunOrder, backward: bool) -> Function {
    matrix(PatternRef::Script("Columns".into()), 0xff_0000, order, backward)
}

pub fn widget(parent: Option<WidgetId>, kind: WidgetKind) -> Widget {
    Widget {
        parent,
        page: 0,
        layer: 0,
        caption: String::new(),
        area: Area::default(),
        style: Style::default(),
        kind,
    }
}

pub fn slider(parent: Option<WidgetId>, drives: SliderDrives) -> Widget {
    let trigger = Trigger::default();
    let slider =
        Slider { drives, trigger, knob: false, inverted: false, percent: false, catch: false };
    widget(parent, WidgetKind::Slider(slider))
}

pub fn level_slider(parent: Option<WidgetId>, channels: &[(FixtureId, u16)]) -> Widget {
    let level = Level {
        channels: channels.to_vec(),
        low: 0,
        high: 255,
        value: 0,
        follows: None,
        colour: ClickAndGo::Nothing,
    };
    slider(parent, SliderDrives::Level(level))
}
