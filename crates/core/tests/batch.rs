mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use common::*;
use qlcrs_core::*;

const LEFT: FixtureId = FixtureId(1);
const RIGHT: FixtureId = FixtureId(2);
/// Of another type.
const SPOT: FixtureId = FixtureId(3);

/// Channels: 0 red, 1 green, 2 blue, 3 white, 4 pan, 5 tilt, 6 gobo, 7 dimmer.
fn head(model: &str) -> FixtureDef {
    let channel = |name: &str, group, colour| ChannelDef {
        name: name.into(),
        group,
        colour,
        ..ChannelDef::default()
    };
    let light = |name, colour| channel(name, ChannelGroup::Intensity, colour);
    let channels = vec![
        light("Red", Some(Colour::Red)),
        light("Green", Some(Colour::Green)),
        light("Blue", Some(Colour::Blue)),
        light("White", Some(Colour::White)),
        channel("Pan", ChannelGroup::Pan, None),
        channel("Tilt", ChannelGroup::Tilt, None),
        channel("Gobo", ChannelGroup::Gobo, None),
        light("Dimmer", None),
    ];
    let mode = FixtureMode {
        name: "All".into(),
        channels: (0..channels.len()).collect(),
        ..FixtureMode::default()
    };
    FixtureDef {
        manufacturer: "Test".into(),
        model: model.into(),
        kind: "Moving Head".into(),
        channels,
        modes: vec![mode],
        ..FixtureDef::default()
    }
}

fn show(functions: Vec<Function>) -> History {
    let mut edit = Vec::new();
    for (id, model) in [(LEFT, "Head"), (RIGHT, "Head"), (SPOT, "Spot")] {
        let def = head(model);
        let key = DefKey::of(&def);
        let address = id.0 as u16 * 10;
        edit.push(Command::PutDefinition(Arc::new(def)));
        let fixture = Fixture { def: key, mode: "All".into(), ..fixture(address) };
        edit.push(Command::PutFixture(id, fixture));
    }
    edit.extend((1..).map(FunctionId).zip(functions).map(|(id, it)| Command::PutFunction(id, it)));
    let mut history = History::default();
    history.apply("test", "Patch", edit).unwrap();
    history
}

fn mix(lamp: FixtureId, [red, green, blue, white]: [u8; 4]) -> Function {
    scene(&[(lamp, 0, red), (lamp, 1, green), (lamp, 2, blue), (lamp, 3, white)])
}

fn aimed(lamp: FixtureId, pan: u8) -> Function {
    scene(&[(lamp, 4, pan), (lamp, 5, 100)])
}

fn chaser(steps: &[u32]) -> Function {
    let step = |&id: &u32| ChaserStep {
        function: FunctionId(id),
        speed: Speed::default(),
        note: String::new(),
    };
    let steps = steps.iter().map(step).collect();
    function(FunctionKind::Chaser(Chaser { steps, timing: Timing::default() }))
}

#[test]
fn a_function_means_what_it_does_to_the_lamps() {
    let efx = Efx {
        fixtures: vec![EfxFixture {
            fixture: LEFT,
            head: 0,
            drives: Drives::Position,
            backward: false,
            start_offset: 0,
        }],
        ..Efx::default()
    };
    let history = show(vec![
        mix(LEFT, [100, 0, 0, 0]),
        mix(RIGHT, [0, 0, 0, 255]),
        aimed(LEFT, 10),
        aimed(LEFT, 90),
        function(FunctionKind::Efx(efx)),
        chaser(&[3, 4]),
        chaser(&[1, 2]),
        function(FunctionKind::Collection(vec![FunctionId(1), FunctionId(3)])),
        scene(&[(SPOT, 6, 40), (SPOT, 7, 255)]),
        // All channels at 0 take the light away. That is no colour, and no gobo.
        scene(&[(SPOT, 0, 0), (SPOT, 1, 0), (SPOT, 6, 0), (SPOT, 7, 0)]),
    ]);
    let meanings = Meanings::of(history.show());
    use Aspect::{Beam, Colour, Dimmer, Movement, Position};
    type Case<'a> = (u32, &'a [FixtureId], &'a [Aspect], &'a [u32]);
    let cases: [Case; 10] = [
        (1, &[LEFT], &[Colour], &[0xff0000]),
        (2, &[RIGHT], &[Colour], &[0xffffff]),
        (3, &[LEFT], &[Position], &[]),
        (4, &[LEFT], &[Position], &[]),
        (5, &[LEFT], &[Movement], &[]),
        (6, &[LEFT], &[Movement], &[]),
        (7, &[LEFT, RIGHT], &[Colour], &[0xff0000, 0xffffff]),
        (8, &[LEFT], &[Colour, Position], &[0xff0000]),
        (9, &[SPOT], &[Beam, Dimmer], &[]),
        (10, &[SPOT], &[Dimmer], &[]),
    ];
    for (id, lamps, aspects, colours) in cases {
        let expected = Meaning {
            lamps: lamps.iter().copied().collect(),
            aspects: aspects.iter().copied().collect(),
            colours: colours.iter().copied().collect(),
        };
        assert_eq!(meanings.function(FunctionId(id)), Some(&expected), "function {id}");
    }
}

fn steps_of(places: &[u8]) -> Function {
    let step = |&pan: &u8| SequenceStep {
        values: values(&[(LEFT, 4, pan), (LEFT, 0, pan)]),
        ..SequenceStep::default()
    };
    let steps = places.iter().map(step).collect();
    let scene = FunctionId(1);
    function(FunctionKind::Sequence(Sequence { scene, steps, timing: Timing::default() }))
}

#[test]
fn a_sequence_moves_only_if_its_steps_turn_the_lamps() {
    for (places, expected) in [([10, 20], Aspect::Movement), ([10, 10], Aspect::Position)] {
        let history = show(vec![aimed(LEFT, 0), steps_of(&places)]);
        let meanings = Meanings::of(history.show());
        let aspects = &meanings.function(FunctionId(2)).unwrap().aspects;
        assert_eq!(*aspects, [Aspect::Colour, expected].into(), "{places:?}");
    }
}

const PAGE: WidgetId = WidgetId(1);

fn put(history: &mut History, widgets: impl IntoIterator<Item = (u32, Widget)>) {
    let page = Widget { area: Area::default(), ..frame(None) };
    let page = Command::PutWidget(PAGE, page);
    let widgets = widgets.into_iter().map(|(id, it)| Command::PutWidget(WidgetId(id), it));
    history.apply("test", "Console", [page].into_iter().chain(widgets).collect()).unwrap();
}

fn at(x: i32, y: i32, caption: &str, widget: Widget) -> Widget {
    Widget { area: Area { x, y, width: 50, height: 50 }, caption: caption.into(), ..widget }
}

fn pad(parent: WidgetId, function: u32, channel: u32, colour: u8) -> Widget {
    let signal = |value| Signal { value, variant: None };
    let feedback = Feedback { off: signal(0), on: signal(colour), elsewhere: signal(colour) };
    let control = Some(Control { universe: 0, channel, feedback });
    let trigger = Trigger { control, key: Some(format!("F{channel}")) };
    let function = Some(FunctionId(function));
    button_for(parent, ButtonAction::Toggle { function, level: None }, trigger)
}

#[test]
fn what_is_like_a_button_is_found_by_lamps_type_and_colour() {
    let mut history = show(vec![
        mix(LEFT, [255, 0, 0, 0]),
        mix(LEFT, [0, 0, 255, 0]),
        mix(RIGHT, [200, 10, 0, 0]),
        mix(SPOT, [255, 0, 0, 0]),
    ]);
    put(&mut history, (2..=5).map(|id| (id, button(PAGE, Some(FunctionId(id - 1))))));
    let like = |id| {
        let meanings = Meanings::of(history.show());
        let found = meanings.like(history.show(), WidgetId(id));
        let ids = |ids: BTreeSet<WidgetId>| ids.iter().map(|id| id.0).collect::<Vec<_>>();
        found.into_iter().map(|(why, widgets)| (why, ids(widgets))).collect::<Vec<_>>()
    };
    assert_eq!(
        like(2),
        [
            (Likeness::Lamps, vec![2, 3]),
            (Likeness::LampType, vec![2, 3, 4]),
            (Likeness::Colour, vec![2, 4, 5]),
        ]
    );
    // Alone with its lamps and their type.
    assert_eq!(like(5), [(Likeness::Colour, vec![2, 4, 5])]);
    assert_eq!(like(PAGE.0), []);
}

/// Caption, function, and how it is operated: control, key and colour of the pad.
type Seen = (String, Option<u32>, Option<(u32, String, u8)>);

/// What can be seen of each widget.
fn seen(show: &Show) -> BTreeMap<u32, Seen> {
    let one = |(id, widget): (&WidgetId, &Widget)| {
        let trigger = widget.triggers().into_iter().next().cloned().unwrap_or_default();
        let operated = trigger.control.zip(trigger.key);
        let operated = operated.map(|(it, key)| (it.channel, key, it.feedback.on.value));
        (id.0, (widget.caption.clone(), widget.function().map(|id| id.0), operated))
    };
    show.console.iter().map(one).collect()
}

/// Two frames that look alike, one for each head, and in the second one a button more.
fn two_columns() -> History {
    let mut history = show(vec![
        mix(LEFT, [255, 0, 0, 0]),
        aimed(LEFT, 10),
        mix(RIGHT, [0, 255, 0, 0]),
        aimed(RIGHT, 10),
        aimed(RIGHT, 90),
        mix(SPOT, [255, 0, 0, 0]),
    ]);
    let (left, right) = (WidgetId(2), WidgetId(3));
    let label = |parent| widget(Some(parent), WidgetKind::Label);
    put(
        &mut history,
        [
            (2, at(0, 0, "Left", frame(Some(PAGE)))),
            (3, at(300, 0, "Right", frame(Some(PAGE)))),
            (4, at(0, 0, "Outer", label(left))),
            (5, at(0, 0, "Inner", label(right))),
            (6, at(0, 60, "Red", pad(left, 1, 10, 5))),
            (7, at(0, 120, "Aisle", pad(left, 2, 11, 6))),
            // Not exactly at the same height.
            (8, at(0, 63, "Green", pad(right, 3, 20, 7))),
            (9, at(0, 120, "Door", pad(right, 4, 21, 8))),
            (10, at(0, 180, "Wall", pad(right, 5, 22, 9))),
            (11, at(600, 0, "Spot", pad(PAGE, 6, 30, 1))),
        ],
    );
    history
}

#[test]
fn lamps_change_places_with_everything_but_the_controls() {
    let mut history = two_columns();
    let before = history.show().clone();
    let meanings = Meanings::of(&before);
    let swap = Swap::between(&before, &meanings, &[LEFT].into(), &[RIGHT].into());
    assert_eq!(swap.count(&meanings), 2);
    assert_eq!(swap.alone, [[].into(), [WidgetId(10)].into()]);

    history.apply("test", "Swap", swap.commands(&before)).unwrap();
    let pad = |caption: &str, function, channel, colour| {
        (caption.to_owned(), Some(function), Some((channel, format!("F{channel}"), colour)))
    };
    let other = |caption: &str| (caption.to_owned(), None, None);
    let expected = [
        (1, other("")),
        (2, other("Right")),
        (3, other("Left")),
        (4, other("Inner")),
        (5, other("Outer")),
        (6, pad("Green", 3, 10, 7)),
        (7, pad("Door", 4, 11, 8)),
        (8, pad("Red", 1, 20, 5)),
        (9, pad("Aisle", 2, 21, 6)),
        (10, pad("Wall", 5, 22, 9)),
        (11, pad("Spot", 6, 30, 1)),
    ];
    assert_eq!(seen(history.show()), expected.into());
    let places = |show: &Show| show.console.values().map(|it| it.area).collect::<Vec<_>>();
    assert_eq!(places(history.show()), places(&before));

    // Twice is back where it began.
    let now = history.show().clone();
    let back = Swap::between(&now, &Meanings::of(&now), &[LEFT].into(), &[RIGHT].into());
    history.apply("test", "Swap", back.commands(&now)).unwrap();
    assert_eq!(history.show().console, before.console);
}

#[test]
fn rows_with_other_gaps_are_paired_by_colour() {
    const COLOURS: [[u8; 4]; 5] =
        [[255, 0, 0, 0], [0, 255, 0, 0], [0, 0, 255, 0], [255, 120, 0, 0], [255, 0, 255, 0]];
    let functions = [LEFT, RIGHT].into_iter().flat_map(|lamp| COLOURS.map(|it| mix(lamp, it)));
    // A list of colours with their places for each lamp, and a second row of the same kind below.
    let pairs_of = |rows: [&[(u32, i32)]; 4]| {
        let mut history = show(functions.clone().collect());
        let widgets = (0..).zip(rows).flat_map(|(row, all)| {
            all.iter().map(move |&(colour, x)| {
                let (id, y) = (10 * (row + 1) + colour, [0, 400, 60, 460][row as usize]);
                (id, at(x, y, "", pad(PAGE, 5 * (row % 2) + colour + 1, id, 1)))
            })
        });
        put(&mut history, widgets);
        let show = history.show();
        let swap = Swap::between(show, &Meanings::of(show), &[LEFT].into(), &[RIGHT].into());
        swap.pairs.iter().map(|(a, b)| (a.0, b.0)).collect::<BTreeSet<_>>()
    };
    let pairs = |[one, two]: [&[(u32, i32)]; 2]| pairs_of([one, two, &[], &[]]);
    let row = |gap: i32| [0, 1, 2, 3, 4].map(|at| (at as u32, at * gap));
    let all: BTreeSet<_> = (0..5).map(|at| (10 + at, 20 + at)).collect();
    assert_eq!(pairs([&row(70), &row(80)]), all);
    assert_eq!(pairs([&row(60), &row(90)]), all);
    // A gap in the row is a place, too.
    let (mut one, mut two) = (row(70).to_vec(), row(70).to_vec());
    (_, _) = (one.remove(1), two.remove(3));
    assert_eq!(pairs([&one, &two]), [(10, 20), (12, 22), (14, 24)].into());
    // Each row is looked at by itself.
    let below = [(30, 40), (32, 42), (34, 44)];
    let both = all.iter().copied().chain(below).collect::<BTreeSet<_>>();
    assert_eq!(pairs_of([&row(60), &row(90), &one, &two]), both);
    // A row that only one of them has, or that is shorter, leaves the others as they are.
    assert_eq!(pairs_of([&row(60), &row(80), &[(0, 0)], &[]]), all);
    assert_eq!(pairs_of([&row(60), &row(80), &[], &[(0, 0)]]), all);
    let both = all.iter().copied().chain([(30, 40)]).collect::<BTreeSet<_>>();
    assert_eq!(pairs_of([&row(60), &row(80), &[(0, 0), (1, 70)], &[(0, 0)]]), both);
}

#[test]
fn rows_in_one_frame_change_places() {
    let mut history = show(vec![
        mix(LEFT, [255, 0, 0, 0]),
        mix(LEFT, [0, 255, 0, 0]),
        mix(RIGHT, [255, 0, 0, 0]),
        mix(RIGHT, [0, 255, 0, 0]),
    ]);
    let pads = [(0, 0), (60, 0), (0, 200), (60, 200)];
    put(
        &mut history,
        (2..).zip(pads).map(|(id, (x, y))| (id, at(x, y, "", pad(PAGE, id - 1, id, 0)))),
    );
    let show = history.show().clone();
    let swap = Swap::between(&show, &Meanings::of(&show), &[LEFT].into(), &[RIGHT].into());
    history.apply("test", "Swap", swap.commands(&show)).unwrap();
    let functions: Vec<_> = seen(history.show()).into_values().filter_map(|it| it.1).collect();
    assert_eq!(functions, [3, 4, 1, 2]);
}

#[test]
fn only_lamps_that_most_buttons_fit_are_partners() {
    let history = two_columns();
    let show = history.show();
    let meanings = Meanings::of(show);
    let partners = |lamp| -> Vec<_> {
        let partners = Swap::partners(show, &meanings, &[lamp].into());
        partners.into_iter().map(|(lamps, _)| Vec::from_iter(lamps)).collect()
    };
    assert_eq!(partners(LEFT), [[RIGHT]]);
    // Its only button is alone on the page, and none of the others is.
    assert_eq!(partners(SPOT), [[FixtureId(0); 1]; 0]);
}

#[test]
fn a_script_does_what_its_channels_do() {
    let script = Script::new("setfixture:1 ch:4 val:9\nsetfixture:99 ch:4 val:9");
    let history = show(vec![function(FunctionKind::Script(script))]);
    let meaning = Meanings::of(history.show()).function(FunctionId(1)).unwrap().clone();
    assert_eq!((meaning.lamps, meaning.aspects), ([LEFT].into(), [Aspect::Position].into()));
}

#[test]
fn functions_that_start_each_other_have_a_meaning() {
    let starts = |id: u32| {
        let script = Script::new(&format!("startfunction:{id}"));
        function(FunctionKind::Script(script))
    };
    let history = show(vec![starts(2), starts(1), mix(LEFT, [255, 0, 0, 0]), starts(3)]);
    let meanings = Meanings::of(history.show());
    assert_eq!(meanings.function(FunctionId(1)), Some(&Meaning::default()));
    assert_eq!(meanings.function(FunctionId(4)).unwrap().lamps, [LEFT].into());
}

#[test]
fn rows_and_frames_change_places() {
    let mut history = show(vec![mix(LEFT, [255, 0, 0, 0])]);
    let (one, other) = (WidgetId(20), WidgetId(30));
    let mut widgets = vec![
        (20, at(0, 200, "One", frame(Some(PAGE)))),
        (30, at(300, 200, "Other", frame(Some(PAGE)))),
    ];
    // Two rows of two, and two frames with a column of two. The second frame has one more.
    for (id, parent, x, y) in [
        (2, PAGE, 0, 0),
        (3, PAGE, 60, 0),
        (4, PAGE, 0, 60),
        (5, PAGE, 60, 60),
        (6, PAGE, 120, 0),
        (7, PAGE, 180, 0),
        (8, PAGE, 120, 60),
        (9, PAGE, 180, 60),
        (21, one, 0, 0),
        (22, one, 0, 60),
        (31, other, 5, 0),
        (32, other, 5, 60),
        (33, other, 5, 120),
    ] {
        widgets.push((id, at(x, y, &format!("No. {id}"), pad(parent, 1, id, id as u8))));
    }
    put(&mut history, widgets);
    let halves = |ids: &[u32]| {
        let ids = ids.iter().copied().map(WidgetId).collect();
        let found = Swap::halves(history.show(), &ids).into_iter();
        let plain = |(id, other): (WidgetId, WidgetId)| (id.0, other.0);
        found
            .map(|(how, swap)| (how, Vec::from_iter(swap.pairs.into_iter().map(plain)), swap.alone))
            .collect::<Vec<_>>()
    };
    use Halves::{LeftAndRight, TopAndBottom};
    let none = <[BTreeSet<WidgetId>; 2]>::default();
    assert_eq!(halves(&[2, 3]), [(LeftAndRight, vec![(2, 3)], none.clone())]);
    assert_eq!(
        halves(&[2, 3, 4, 5]),
        [
            (LeftAndRight, vec![(2, 3), (4, 5)], none.clone()),
            (TopAndBottom, vec![(2, 4), (3, 5)], none.clone())
        ]
    );
    // Two rows of four are rather that than four of two.
    let ways = halves(&[2, 3, 4, 5, 6, 7, 8, 9]).into_iter().map(|(how, ..)| how);
    assert_eq!(Vec::from_iter(ways), [TopAndBottom, LeftAndRight]);
    // One of them has no partner, or there is none at all.
    assert!(halves(&[2, 3, 4]).is_empty());
    assert!(halves(&[]).is_empty());
    // A frame comes with what is in it, also if that is selected as well.
    let frames = vec![(20, 30), (21, 31), (22, 32)];
    assert_eq!(halves(&[20, 21, 30]), [(LeftAndRight, frames, [[].into(), [WidgetId(33)].into()])]);
    // Columns in two frames: between the frames first, though what is selected is wider than high.
    let [first, second] = &halves(&[21, 22, 31, 32])[..] else { panic!("two ways") };
    assert_eq!(*first, (LeftAndRight, vec![(21, 31), (22, 32)], none));
    assert_eq!(second.0, TopAndBottom);

    let ids = |ids: &[u32]| ids.iter().copied().map(WidgetId).collect::<BTreeSet<_>>();
    assert_eq!(Swap::blocks(history.show(), &ids(&[20]), &ids(&[21])), None);
    // The pad stays at its place, and gets the name and the light of the other one.
    let swap = Swap::blocks(history.show(), &ids(&[2, 3]), &ids(&[4, 5])).unwrap();
    let commands = swap.commands(history.show());
    history.apply("test", "Swap", commands).unwrap();
    let widget = &history.show().console[&WidgetId(2)];
    let control = widget.triggers()[0].control.unwrap();
    assert_eq!(
        (widget.caption.as_str(), control.channel, control.feedback.on.value),
        ("No. 4", 2, 4)
    );
    assert_eq!((widget.area.x, widget.area.y), (0, 0));
}

#[test]
fn many_widgets_get_one_value() {
    let with_fade = |time| Function {
        speed: Speed { fade_in: time, duration: time, ..Speed::default() },
        ..mix(LEFT, [255, 0, 0, 0])
    };
    let mut history = show(vec![with_fade(0), with_fade(2000)]);
    let mut flash = pad(PAGE, 2, 7, 9);
    let WidgetKind::Button(button) = &mut flash.kind else { unreachable!() };
    button.action = ButtonAction::Flash {
        function: Some(FunctionId(2)),
        level: None,
        force: true,
        on_top: false,
    };
    let text = Widget { kind: WidgetKind::Label, ..frame(Some(PAGE)) };
    // The second and the third button are for the same function.
    put(&mut history, [(2, pad(PAGE, 1, 5, 9)), (3, pad(PAGE, 2, 6, 9)), (4, flash), (5, text)]);
    let ids = |ids: &[u32]| ids.iter().copied().map(WidgetId).collect::<BTreeSet<_>>();
    let shared = Setting::shared(history.show(), &ids(&[2, 3, 4]));
    assert!(shared.contains(&vec![Setting::FadeIn(0), Setting::FadeIn(2000)]), "{shared:?}");
    let presses = vec![Setting::Press(Press::Toggle), Setting::Press(Press::Flash)];
    assert!(shared.contains(&presses), "{shared:?}");
    // A label only has a look.
    let looks = Setting::shared(history.show(), &ids(&[2, 5]));
    assert_eq!(looks.len(), 3, "{looks:?}");

    // What changed at one of them is repeated.
    let before = history.show().clone();
    let settings =
        [Setting::FadeIn(1000), Setting::Press(Press::Toggle), Setting::Background(Some(7))];
    history.apply("test", "One", Setting::set(&before, &ids(&[4]), &settings)).unwrap();
    let id = WidgetId(4);
    let after = history.show().clone();
    let changed = Setting::changed((&before, &before.console[&id]), (&after, &after.console[&id]));
    assert_eq!(changed.len(), 3, "{changed:?}");
    let commands = Setting::set(&after, &ids(&[2, 3, 5]), &changed);
    history.apply("test", "All", commands).unwrap();
    let show = history.show();
    for id in [1, 2] {
        assert_eq!(show.functions[&FunctionId(id)].speed.fade_in, 1000);
    }
    // The hold stays.
    assert_eq!(show.functions[&FunctionId(1)].speed.duration, 1000);
    assert!((2..=5).all(|id| show.console[&WidgetId(id)].style.background == Some(7)));
    assert!(Setting::set(show, &ids(&[2, 3, 4, 5]), &changed).is_empty());
}

#[test]
fn a_new_lamp_does_what_its_neighbours_do() {
    let lamp = |id: u32| FixtureId(id);
    let both = |a: [u8; 2], b: [u8; 2]| {
        scene(&[(LEFT, 0, a[0]), (LEFT, 4, a[1]), (RIGHT, 0, b[0]), (RIGHT, 4, b[1])])
    };
    let fixtures = [(LEFT, false), (RIGHT, true)]
        .map(|(fixture, backward)| EfxFixture {
            fixture,
            head: 0,
            drives: Drives::Position,
            backward,
            start_offset: 0,
        })
        .into();
    let efx = Efx { fixtures, ..Efx::default() };
    let mut history = show(vec![
        both([255, 7], [255, 7]),
        both([255, 10], [255, 200]),
        mix(LEFT, [1, 2, 3, 4]),
        function(FunctionKind::Efx(efx)),
        mix(SPOT, [1, 2, 3, 4]),
    ]);
    let new = lamp(4);
    let fixture = Fixture { address: 200, ..history.show().fixtures[&LEFT].clone() };
    let head = |fixture, x| GroupHead { x, y: 0, fixture, head: 0 };
    let group = FixtureGroup {
        name: "Row".into(),
        width: 3,
        height: 1,
        heads: vec![head(LEFT, 0), head(RIGHT, 2)],
    };
    let commands = vec![Command::PutFixture(new, fixture), Command::PutGroup(GroupId(1), group)];
    history.apply("test", "New", commands).unwrap();

    let show = history.show().clone();
    let like = Join::neighbours(&show, new);
    assert_eq!(like, [LEFT, RIGHT].into());
    let join = Join::of(&show, new, &like);
    let functions =
        |ids: &[u32]| -> Vec<_> { ids.iter().map(|id| Part::Function(FunctionId(*id))).collect() };
    assert_eq!(join.agreed, [vec![Part::Group(GroupId(1))], functions(&[1])].concat());
    // All that divides them in the same way is one question.
    let question =
        Question { sides: vec![[LEFT].into(), [RIGHT].into()], parts: functions(&[2, 3, 4]) };
    assert_eq!(join.questions, [question]);

    // Without an answer, only what is clear comes.
    history.apply("test", "Join", join.commands(&show, &BTreeMap::new())).unwrap();
    let after = history.show();
    let values = |show: &Show, id: u32, lamp| {
        show.functions[&FunctionId(id)].scene().unwrap().values.get(&lamp).cloned()
    };
    assert_eq!(values(after, 1, new), values(after, 1, LEFT));
    assert!([2, 3].iter().all(|id| values(after, *id, new).is_none()));
    // It goes on in the row, with the same distance.
    let row = &after.groups[&GroupId(1)];
    assert_eq!((row.width, row.heads.last()), (5, Some(&head(new, 4))));

    let show = history.show().clone();
    let join = Join::of(&show, new, &like);
    history.apply("test", "Answer", join.commands(&show, &[(0, RIGHT)].into())).unwrap();
    let after = history.show();
    assert_eq!(values(after, 2, new), values(after, 2, RIGHT));
    // The one that it follows has nothing to do there.
    assert!(values(after, 3, new).is_none());
    let FunctionKind::Efx(efx) = &after.functions[&FunctionId(4)].kind else { unreachable!() };
    assert!(efx.fixtures[2].fixture == new && efx.fixtures[2].backward);
    let join = Join::of(after, new, &like);
    assert!(join.commands(after, &[(0, RIGHT)].into()).is_empty());
}

/// Another lamp like the left one, in a show where both heads are in all of this.
fn with_new_lamp(edit: Vec<Command>, new: FixtureId) -> History {
    let mut history = show(Vec::new());
    let fixture = Fixture { address: 200, ..history.show().fixtures[&LEFT].clone() };
    history.apply("test", "New", [vec![Command::PutFixture(new, fixture)], edit].concat()).unwrap();
    history
}

#[test]
fn a_new_lamp_gets_the_heads_of_the_one_it_follows() {
    let new = FixtureId(4);
    let head = |fixture, x, head| GroupHead { x, y: 0, fixture, head };
    let heads = vec![head(LEFT, 0, 0), head(RIGHT, 2, 0), head(RIGHT, 3, 1)];
    let group = FixtureGroup { name: "Row".into(), width: 4, height: 1, heads };
    let history = with_new_lamp(vec![Command::PutGroup(GroupId(1), group)], new);
    let like = Join::neighbours(history.show(), new);
    for (follow, expected) in [(LEFT, vec![(4, 0)]), (RIGHT, vec![(4, 0), (5, 1)])] {
        let mut history = history.clone();
        let show = history.show().clone();
        let join = Join::of(&show, new, &like);
        history.apply("test", "Join", join.commands(&show, &[(0, follow)].into())).unwrap();
        let group = &history.show().groups[&GroupId(1)];
        let own = group.heads.iter().filter(|head| head.fixture == new);
        assert_eq!(own.map(|it| (it.x, it.head)).collect::<Vec<_>>(), expected, "{follow:?}");
    }
}

#[test]
fn a_new_lamp_joins_wherever_its_neighbours_are() {
    let new = FixtureId(4);
    let pair = |at: u16| vec![(LEFT, at), (RIGHT, at)];
    let level = Level {
        channels: pair(7),
        low: 0,
        high: 255,
        value: 0,
        follows: None,
        colour: ClickAndGo::Nothing,
    };
    let slider = Slider {
        drives: SliderDrives::Level(level),
        trigger: Trigger::default(),
        knob: false,
        inverted: false,
        percent: false,
        catch: false,
    };
    let axis = PadAxis { low: 0.2, high: 0.6, reverse: true };
    let heads = [LEFT, RIGHT].map(|fixture| PadHead { fixture, head: 0, x: axis, y: axis });
    let preset = PadPreset {
        name: "Both".into(),
        action: PresetAction::Heads(pair(0)),
        trigger: Trigger::default(),
    };
    let pad = XyPad { heads: heads.into(), presets: vec![preset], ..XyPad::default() };
    let page = Widget { area: Area::default(), ..frame(None) };
    let slider = widget(Some(PAGE), WidgetKind::Slider(slider));
    let pad = widget(Some(PAGE), WidgetKind::XyPad(pad));
    let widgets: Console =
        [(PAGE, page.clone()), (WidgetId(2), slider.clone())].into_iter().collect();
    let aimed = Scene {
        palettes: vec![PaletteId(1)],
        palette_fixtures: vec![LEFT, RIGHT],
        ..Scene::default()
    };
    let look = Look::Position { pan: Some(10), tilt: None };
    let channels =
        ChannelsGroup { name: "Dimmers".into(), channels: pair(7), ..Default::default() };
    let mut edit = vec![
        Command::PutPalette(PaletteId(1), Palette { name: "Up".into(), look, fan: None }),
        Command::PutFunction(FunctionId(1), function(FunctionKind::Scene(aimed))),
        Command::PutChannelsGroup(ChannelsGroupId(1), channels),
        Command::PutWidget(PAGE, page),
        Command::PutWidget(WidgetId(2), slider),
        Command::PutWidget(WidgetId(3), pad),
        Command::SetSpare(Some(Box::new(SpareConsole { widgets, ..SpareConsole::default() }))),
    ];
    for id in [LEFT, RIGHT] {
        let mut fixture = show(Vec::new()).show().fixtures[&id].clone();
        fixture.merge = [(7, Merge::Ltp)].into();
        fixture.no_fade = [4].into();
        edit.push(Command::PutFixture(id, fixture));
    }
    let mut history = with_new_lamp(edit, new);
    let show = history.show().clone();
    let join = Join::of(&show, new, &Join::neighbours(&show, new));
    assert!(join.questions.is_empty(), "{join:?}");
    history.apply("test", "Join", join.commands(&show, &BTreeMap::new())).unwrap();

    let after = history.show();
    assert_eq!(after.functions[&FunctionId(1)].scene().unwrap().palette_fixtures[2], new);
    let (_, channels) = after.channels_groups.first().unwrap();
    assert_eq!(channels.channels[2], (new, 7));
    let lamp = &after.fixtures[&new];
    assert_eq!((&lamp.merge, &lamp.no_fade), (&[(7, Merge::Ltp)].into(), &[4].into()));
    let spare = &after.spare.as_ref().unwrap().widgets;
    for console in [&after.console, spare] {
        assert!(console[&WidgetId(2)].channels().any(|it| it == (new, 7)));
    }
    let WidgetKind::XyPad(pad) = &after.console[&WidgetId(3)].kind else { unreachable!() };
    assert_eq!(pad.heads[2], PadHead { fixture: new, head: 0, x: axis, y: axis });
    assert_eq!(pad.presets[0].action, PresetAction::Heads([pair(0), vec![(new, 0)]].concat()));
}

#[test]
fn filters_mix_the_colour_that_they_leave() {
    let filter = |name: &str, colour| ChannelDef {
        name: name.into(),
        group: ChannelGroup::Intensity,
        colour: Some(colour),
        ..ChannelDef::default()
    };
    let mut def = head("Wash");
    def.channels = vec![
        filter("Cyan", Colour::Cyan),
        filter("Magenta", Colour::Magenta),
        filter("Yellow", Colour::Yellow),
    ];
    def.modes[0].channels = vec![0, 1, 2];
    let fixture = Fixture { def: DefKey::of(&def), ..fixture(300) };
    let fixture = Fixture { mode: "All".into(), ..fixture };
    let wash = FixtureId(5);
    let cases = [([0, 255, 255], Some(0xff0000)), ([0, 0, 0], Some(0xffffff)), ([255; 3], None)];
    for (filters, colour) in cases {
        let mut history = show(Vec::new());
        let [cyan, magenta, yellow] = filters;
        let scene = scene(&[(wash, 0, cyan), (wash, 1, magenta), (wash, 2, yellow)]);
        let commands = vec![
            Command::PutDefinition(Arc::new(def.clone())),
            Command::PutFixture(wash, fixture.clone()),
            Command::PutFunction(FunctionId(1), scene),
        ];
        history.apply("test", "Wash", commands).unwrap();
        let meanings = Meanings::of(history.show());
        assert_eq!(meanings.function(FunctionId(1)).unwrap().colour(), colour, "{filters:?}");
    }
}

#[test]
fn buttons_on_two_pages_of_a_frame_change_places() {
    let mut history = show(vec![mix(LEFT, [255, 0, 0, 0]), mix(RIGHT, [0, 255, 0, 0])]);
    let pages = Frame {
        pages: Some(Pages { pages: vec![Page::default(); 2], ..Pages::default() }),
        ..Frame::default()
    };
    let both = WidgetId(2);
    let on = |page, widget| Widget { page, ..widget };
    put(
        &mut history,
        [
            (2, at(0, 0, "Heads", widget(Some(PAGE), WidgetKind::Frame(pages)))),
            (3, on(0, at(0, 60, "Left", pad(both, 1, 10, 5)))),
            (4, on(1, at(0, 60, "Right", pad(both, 2, 20, 6)))),
        ],
    );
    let show = history.show().clone();
    let swap = Swap::between(&show, &Meanings::of(&show), &[LEFT].into(), &[RIGHT].into());
    assert_eq!(swap.pairs, [(WidgetId(3), WidgetId(4))]);
    history.apply("test", "Swap", swap.commands(&show)).unwrap();
    let after = history.show();
    for (id, function) in [(3, 2), (4, 1)] {
        let widget = &after.console[&WidgetId(id)];
        assert_eq!(widget.function(), Some(FunctionId(function)));
        // The place and the page stay, and so does the key.
        assert_eq!(widget.page, show.console[&WidgetId(id)].page);
    }
}
