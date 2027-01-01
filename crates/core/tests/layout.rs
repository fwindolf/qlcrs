//! Layouts of controllers.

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
    }
}

fn layout(controls: Vec<ControlGrid>) -> ControllerLayout {
    ControllerLayout { profile: "Maker Pads".into(), size: [50.0, 40.0], controls }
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
    // Neighbours may touch.
    assert_eq!(problems(|it| it.controls[0].every = [10.0, 10.0]), []);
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
