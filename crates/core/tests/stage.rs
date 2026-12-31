//! Where fixtures stand.

mod common;

use common::*;
use qlcrs_core::*;

fn place(history: &mut History, fixture: FixtureId, places: &[Place]) -> Result<(), CommandError> {
    history.apply("test", "Edit", vec![Command::PutPlaces(fixture, places.to_vec())])
}

#[test]
fn places_have_an_order_and_leave_with_the_fixture() {
    let mut history = rig();
    let at = |head, copy| Place { head, copy, ..Place::default() };
    place(&mut history, PAR, &[at(1, 0), at(0, 1), at(0, 0)]).unwrap();
    assert_eq!(history.show().places[&PAR], [at(0, 0), at(0, 1), at(1, 0)]);
    history.apply("test", "Edit", vec![Command::RemoveFixture(PAR)]).unwrap();
    assert!(history.show().places.is_empty());
    history.undo().unwrap();
    assert_eq!(history.show().places[&PAR].len(), 3);
    place(&mut history, PAR, &[]).unwrap();
    assert!(history.show().places.is_empty());
}

#[test]
fn refuses_places_that_cannot_be() {
    let mut history = rig();
    let usual = Place::default();
    for places in [
        vec![usual.clone(), usual.clone()],
        vec![Place { position: [0.0, f32::INFINITY, 0.0], ..usual.clone() }],
        vec![Place { rotation: [f32::NAN, 0.0, 0.0], ..usual.clone() }],
        vec![Place { gel: Some(0x100_0000), ..usual.clone() }],
        vec![Place { zoom: Some(0), ..usual.clone() }],
        vec![Place { name: "Not a copy".into(), ..usual.clone() }],
        // The fixture itself is missing.
        vec![Place { head: 1, ..usual.clone() }],
    ] {
        assert_eq!(place(&mut history, PAR, &places), Err(CommandError::InvalidPlace(PAR)));
    }
    let missing = FixtureId(99);
    let expected = Err(CommandError::UnknownFixture(missing));
    assert_eq!(place(&mut history, missing, &[usual]), expected);
    assert!(history.show().places.is_empty());
}

#[test]
fn refuses_a_stage_without_a_size() {
    let mut history = rig();
    for size in [[0, 3, 5], [5, 3, 0], [5, 1001, 5]] {
        let plan = StagePlan { size, ..StagePlan::default() };
        let result = history.apply("test", "Edit", vec![Command::SetStagePlan(plan)]);
        assert_eq!(result, Err(CommandError::InvalidStage));
    }
}

/// `MonitorProperties::setPointOfView` of QLC+ 5.4.0.
#[test]
fn choosing_a_view_moves_places_like_qlc() {
    for (view, is_in_feet, expected) in [
        (StageView::Top, false, [100.0, 1000.0, 200.0]),
        (StageView::Front, false, [100.0, 2800.0, 1000.0]),
        (StageView::Right, false, [0.0, 200.0, 4900.0]),
        (StageView::Left, false, [0.0, 200.0, 100.0]),
        (StageView::Right, true, [0.0, 200.0, 1424.0]),
    ] {
        let mut history = rig();
        let flat = Place { position: [100.0, 200.0, 0.0], ..Place::default() };
        place(&mut history, PAR, &[flat]).unwrap();
        let before = history.show().clone();
        let plan =
            |view| Command::SetStagePlan(StagePlan { view, is_in_feet, ..StagePlan::default() });
        history.apply("test", "Edit", vec![plan(view)]).unwrap();
        let after = history.show().clone();
        assert_eq!(after.places[&PAR][0].position, expected);
        history.undo().unwrap();
        assert_eq!(*history.show(), before);
        history.redo().unwrap();
        assert_eq!(*history.show(), after);
        // Only the first choice says what the plan means.
        history.apply("test", "Edit", vec![plan(StageView::Top)]).unwrap();
        assert_eq!(history.show().places, after.places);
    }
}
