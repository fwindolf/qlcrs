//! Layouts of controllers.

mod common;

use common::*;
use qlcrs_core::*;

fn grid() -> ControlGrid {
    ControlGrid {
        first: 2,
        grid: [2, 2],
        next: [1, -2],
        at: [10.0, 10.0],
        every: [20.0, 15.0],
        shape: ControlShape::Rectangle,
        size: [10.0, 10.0],
        colour: None,
        line: None,
        rim: None,
        on: Vec::new(),
        below: Vec::new(),
        lights: None,
    }
}

fn layout(controls: Vec<ControlGrid>) -> ControllerLayout {
    ControllerLayout {
        profile: "Maker Pads".into(),
        size: [50.0, 40.0],
        case: ControllerCase::default(),
        text: Vec::new(),
        parts: Vec::new(),
        controls,
    }
}

fn problems(change: impl Fn(&mut ControllerLayout)) -> Vec<LayoutProblem> {
    let mut layout = layout(vec![grid()]);
    change(&mut layout);
    layout.problems()
}

#[test]
fn a_grid_can_count_from_the_bottom() {
    let layout = layout(vec![grid()]);
    assert_eq!(layout.problems(), []);
    let placed: Vec<_> = layout.placed().map(|it| (it.channel, it.at)).collect();
    assert_eq!(placed, [(2, [5.0, 5.0]), (3, [25.0, 5.0]), (0, [5.0, 20.0]), (1, [25.0, 20.0])]);
}

#[test]
fn mistakes_are_named() {
    use LayoutProblem::*;
    assert_eq!(problems(|it| it.profile = " ".into()), [NoProfile]);
    assert_eq!(problems(|it| it.size[0] = f32::NAN), [Size]);
    assert_eq!(problems(|it| it.controls.clear()), [Empty]);
    assert_eq!(problems(|it| it.controls[0].grid = [u32::MAX, 2]), [TooMany]);
    assert_eq!(problems(|it| it.controls[0].grid = [0, 2]), [Grid { entry: 1 }]);
    assert_eq!(problems(|it| it.controls[0].size = [0.0, 1.0]), [Length { entry: 1 }]);
    assert_eq!(problems(|it| it.controls[0].every[1] = f32::INFINITY), [Length { entry: 1 }]);
    assert_eq!(problems(|it| it.controls[0].next = [1, -3]), [Number { entry: 1 }]);
    let moved = problems(|it| it.controls[0].at = [22.0, 10.0]);
    assert_eq!(moved, []);
    let outside = problems(|it| it.controls[0].at = [30.0, 10.0]);
    assert_eq!(outside, [Outside { channel: 3 }, Outside { channel: 1 }]);
    assert_eq!(problems(|it| it.controls[0].next = [1, 1]), [Twice { channel: 3 }]);
    let close = problems(|it| it.controls[0].every = [20.0, 9.0]);
    assert_eq!(close, [Overlap { channel: 0, other: 2 }, Overlap { channel: 1, other: 3 }]);
    let label = |text: &str| vec![text.to_owned(); 5];
    assert_eq!(problems(|it| it.controls[0].on = label("A")), [Labels { entry: 1 }]);
    assert_eq!(problems(|it| it.controls[0].below = vec!["A\nB".into()]), [Labels { entry: 1 }]);
    let light = |value| KeyLight { value, name: "On".into(), colour: Paint(0xff0000) };
    let lights = problems(|it| it.controls[0].lights = Some(vec![light(3), light(5), light(3)]));
    assert_eq!(lights, [Light { entry: 1, value: 3 }]);
    assert_eq!(problems(|it| it.case.corner = 21.0), [Corner]);
    let nameless = KeyLight { name: String::new(), ..light(3) };
    let lights = problems(|it| it.controls[0].lights = Some(vec![nameless.clone()]));
    assert_eq!(lights, [LightName { entry: 1 }]);
    let part = |at| DeadPart { at, size: [4.0, 4.0], colour: None, round: false };
    let parts = problems(|it| it.parts = vec![part([5.0, 5.0]), part([49.0, 5.0])]);
    assert_eq!(parts, [Part { entry: 2 }]);
    let text = |at| PrintedText {
        text: "Pads".into(),
        at,
        height: 5.0,
        weight: TextWeight::Bold,
        align: TextSide::Left,
    };
    let texts = problems(|it| it.text = vec![text([5.0, 5.0]), text([51.0, 5.0])]);
    assert_eq!(texts, [Text { entry: 2 }]);
    // Neighbours may touch.
    assert_eq!(problems(|it| it.controls[0].every = [10.0, 10.0]), []);
}

#[test]
fn a_wheel_can_have_a_button_in_it() {
    let single = |first, shape, size| ControlGrid {
        first,
        grid: [1, 1],
        at: [20.0, 20.0],
        shape,
        size: [size; 2],
        ..grid()
    };
    let wheel = single(1, ControlShape::Knob, 20.0);
    let button = single(2, ControlShape::Round, 10.0);
    assert_eq!(layout(vec![wheel.clone(), button.clone()]).problems(), []);
    // The wheel would cover it.
    let covered = [LayoutProblem::Overlap { channel: 1, other: 2 }];
    assert_eq!(layout(vec![button, wheel.clone()]).problems(), covered);
    let larger = single(2, ControlShape::Round, 20.0);
    let overlap = [LayoutProblem::Overlap { channel: 2, other: 1 }];
    assert_eq!(layout(vec![wheel, larger]).problems(), overlap);
}

#[test]
fn every_control_of_the_profile_needs_its_place() {
    let control = |kind| ProfileControl { kind, ..ProfileControl::default() };
    let kinds = [ControlKind::Button, ControlKind::Slider, ControlKind::Knob];
    let controls = (1..).zip(kinds.map(control)).collect();
    let profile = InputProfile { controls, ..InputProfile::default() };
    let single = |first, shape| ControlGrid { first, grid: [1, 1], shape, ..grid() };
    let fitting = layout(vec![
        single(1, ControlShape::Round),
        ControlGrid { at: [30.0, 10.0], ..single(2, ControlShape::Fader) },
        ControlGrid { at: [30.0, 30.0], ..single(3, ControlShape::Knob) },
    ]);
    assert_eq!(fitting.misfits(&profile), []);
    let mut wrong = fitting;
    wrong.controls[0].shape = ControlShape::Fader;
    wrong.controls[2].first = 9;
    let expected = [
        LayoutProblem::Shape { channel: 1, kind: ControlKind::Button },
        LayoutProblem::Unknown { channel: 9 },
        LayoutProblem::Missing { channel: 3 },
    ];
    assert_eq!(wrong.misfits(&profile), expected);
}

#[test]
fn colours_are_written_as_on_the_web() {
    assert_eq!(serde_json::to_string(&Paint(0x00_ab_cd)).unwrap(), "\"#00abcd\"");
    assert_eq!(serde_json::from_str::<Paint>("\"#00ABcd\"").unwrap(), Paint(0x00_ab_cd));
    for wrong in ["red", "#12345", "#+12345", "123456", "#1234567"] {
        let error = serde_json::from_str::<Paint>(&format!("\"{wrong}\"")).unwrap_err();
        assert!(error.to_string().contains("such as \"#ff8800\""), "{error}");
    }
}

#[test]
fn pads_have_the_colours_of_their_buttons() {
    let button = |channel, value| {
        let on = Signal { value, variant: None };
        let feedback = Feedback { on, ..Feedback::default() };
        let control = Some(Control { universe: 1, channel, feedback });
        let trigger = Trigger { control, ..Trigger::default() };
        let action = ButtonAction::StopAll { fade_out: 0 };
        widget(None, WidgetKind::Button(Button { action, trigger, icon: None }))
    };
    let pad = ProfileControl::default();
    let profile = InputProfile {
        manufacturer: "Maker".into(),
        model: "Pads".into(),
        controls: (0..4).map(|channel| (channel, pad.clone())).collect(),
        colours: [(0, ("Off".into(), 0)), (3, ("Blue".into(), 0x0000ff))].into(),
        ..InputProfile::default()
    };
    let mut pads = layout(vec![grid(), ControlGrid { first: 1, at: [30.0, 25.0], ..grid() }]);
    for (entry, it) in pads.controls.iter_mut().enumerate() {
        it.grid = [1 + u32::from(entry == 0), 1];
    }
    let light = |value, colour| KeyLight { value, name: "On".into(), colour: Paint(colour) };
    pads.controls[1].lights = Some(vec![light(3, 0xff0000), light(5, 0x00ff00)]);
    pads.controls[1].first = 1;
    let mut show = Show::default();
    let universe = Universe { profile: Some(profile.name()), ..Universe::default() };
    show.universes.insert(1, universe);
    show.profiles.insert(profile.name(), profile.into());
    show.layouts.insert(pads.profile.clone(), pads.into());
    for (id, widget) in (1..).zip([button(2, 3), button(1, 3), button(3, 0), button(0, 77)]) {
        show.console.insert(WidgetId(id), widget);
    }
    assert_eq!(show.pad_colours(1), [(1, 0xff0000), (2, 0x0000ff)].into());
    assert_eq!(show.pad_colours(0), [].into());
    // The first one counts for other values, such as the usual 255.
    show.console.insert(WidgetId(2), button(1, 255));
    assert_eq!(show.pad_colours(1)[&1], 0xff0000);

    // Dim or blinking is not for a key with lights of its own.
    assert_eq!(show.pads_with_kinds(true), [1, 3, 4].map(WidgetId));
    assert_eq!(show.pads_with_kinds(false).len(), 4);
    let to = PadLights { on: Some(4), ..PadLights::default() };
    show.apply(&[Command::ChangePadLights { from: PadLights::default(), to, by_layout: true }])
        .unwrap();
    let lights = |id| show.console[&WidgetId(id)].pad().unwrap().lights();
    assert_eq!([1, 2, 3, 4].map(lights), [to, PadLights::default(), to, to]);
    assert_eq!(PadLights::usual(&show, true), Some(to));
}
