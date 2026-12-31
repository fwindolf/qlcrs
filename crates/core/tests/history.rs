mod common;

use std::sync::Arc;

use common::*;
use qlcrs_core::*;

const SCENE: FunctionId = FunctionId(1);

#[test]
fn every_edit_can_be_undone_and_repeated() {
    let mut history = rig();
    let edits: Vec<Vec<Command>> = vec![
        vec![Command::PutFunction(SCENE, scene(&[(PAR, 0, 255), (PAR_2, 1, 9)]))],
        vec![Command::SetSceneChannel { scene: SCENE, fixture: PAR, channel: 1, value: Some(0) }],
        vec![Command::SetSceneChannel { scene: SCENE, fixture: PAR_2, channel: 1, value: None }],
        vec![Command::PutFunction(SCENE, scene(&[(PAR, 0, 255)]))],
        // Brings a new fixture into the scene.
        vec![Command::SetSceneChannel { scene: SCENE, fixture: PAR_2, channel: 1, value: Some(3) }],
        vec![Command::PutFixture(PAR, fixture(100))],
        vec![Command::PutUniverse(0, Universe { name: "Stage".into(), ..Universe::default() })],
        vec![Command::RemoveUniverse(0)],
        vec![Command::PutMidiTemplate("Pads".into(), vec![0xf0, 0xf7])],
        vec![Command::RemoveMidiTemplate("Pads".into())],
        vec![Command::PutProfile(Arc::default())],
        vec![Command::PutProfile(Arc::new(InputProfile { note_off: true, ..Default::default() }))],
        vec![Command::RemoveProfile(" ".into())],
        vec![Command::SetStagePlan(StagePlan { size: [9, 9, 9], ..StagePlan::default() })],
        vec![Command::PutPlaces(PAR, vec![Place::default()])],
        vec![Command::PutPlaces(PAR, vec![Place { zoom: Some(9), ..Place::default() }])],
        vec![Command::RemoveFixture(PAR), Command::RemoveFixture(PAR_2)],
        vec![Command::RemoveDefinition(DefKey::of(&par())), Command::RemoveFunction(SCENE)],
    ];
    let mut states = vec![history.show().clone()];
    for edit in edits {
        history.apply("test", "Edit", edit).unwrap();
        states.push(history.show().clone());
    }
    for state in states.iter().rev().skip(1) {
        history.undo().unwrap();
        assert_eq!(history.show(), state);
    }
    for state in &states[1..] {
        history.redo().unwrap();
        assert_eq!(history.show(), state);
    }
    assert!(!history.can_redo());
}

#[test]
fn an_edit_that_fails_halfway_changes_nothing() {
    let mut history = rig();
    let before = history.show().clone();
    let result = history.apply(
        "test",
        "Edit",
        vec![Command::RemoveFixture(PAR), Command::PutFixture(FixtureId(3), fixture(11))],
    );
    assert_eq!(result, Err(CommandError::AddressTaken { fixture: FixtureId(3), by: PAR_2 }));
    assert_eq!(history.show(), &before);
    assert_eq!(history.done().len(), 1);
}

#[test]
fn a_new_edit_drops_what_was_undone() {
    let mut history = rig();
    history.apply("test", "Scene", vec![Command::PutFunction(SCENE, scene(&[]))]).unwrap();
    history.undo();
    history.apply("test", "Remove", vec![Command::RemoveFixture(PAR)]).unwrap();
    assert!(!history.can_redo());
}

#[test]
fn invalid_edits_are_refused() {
    let mut history = rig();
    history
        .apply("test", "Scene", vec![Command::PutFunction(SCENE, scene(&[(PAR, 2, 1)]))])
        .unwrap();
    let small = Fixture { mode: "1ch".into(), ..fixture(0) };
    let refused = [
        (
            Command::PutFixture(FixtureId(9), fixture(510)),
            CommandError::AddressOutOfRange(FixtureId(9)),
        ),
        // The scene still uses channel 2, which the smaller mode does not have.
        (
            Command::PutFixture(PAR, small),
            CommandError::UnknownChannel { fixture: PAR, channel: 2 },
        ),
        (
            Command::RemoveDefinition(DefKey::of(&par())),
            CommandError::DefinitionInUse(DefKey::of(&par())),
        ),
        (
            Command::PutFunction(SCENE, scene(&[(PAR, 3, 1)])),
            CommandError::UnknownChannel { fixture: PAR, channel: 3 },
        ),
        (Command::RemoveFunction(FunctionId(5)), CommandError::UnknownFunction(FunctionId(5))),
    ];
    let before = history.show().clone();
    for (command, error) in refused {
        assert_eq!(history.apply("test", "Edit", vec![command]), Err(error));
        assert_eq!(history.show(), &before);
    }
}

#[test]
fn free_address_uses_the_first_gap() {
    let history = rig();
    assert_eq!(history.show().free_address(7), Some((0, 3)));
    assert_eq!(history.show().free_address(8), Some((0, 13)));
    assert_eq!(history.show().free_address(500), Some((1, 0)));
    assert_eq!(history.show().free_address(513), None);
}

#[test]
fn a_show_survives_saving_and_loading() {
    let mut history = rig();
    history
        .apply(
            "test",
            "Scene",
            vec![Command::PutFunction(SCENE, scene(&[(PAR, 1, 0), (PAR, 2, 8)]))],
        )
        .unwrap();
    let json = serde_json::to_string(history.show()).unwrap();
    assert_eq!(&serde_json::from_str::<Show>(&json).unwrap(), history.show());
}

#[test]
fn a_curve_in_use_cannot_be_removed() {
    let mut history = rig();
    let before = history.show().clone();
    let curve = Modifier { name: "Invert".into(), points: vec![(0, 255), (255, 0)] };
    let mut par = before.fixtures[&PAR].clone();
    par.modifiers.insert(0, curve.name.clone());

    let unknown = history.apply("test", "Too early", vec![Command::PutFixture(PAR, par.clone())]);
    assert!(unknown.is_err());
    let commands = vec![Command::PutModifier(Arc::new(curve)), Command::PutFixture(PAR, par)];
    history.apply("test", "Invert", commands).unwrap();
    let remove = vec![Command::RemoveModifier("Invert".into())];
    assert!(history.apply("test", "Remove", remove).is_err());

    history.undo().unwrap();
    assert_eq!(*history.show(), before);
}
