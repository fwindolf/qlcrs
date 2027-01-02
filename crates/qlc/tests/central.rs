//! Central colours, which QLC+ does not have. It gets the values that they have, and who follows them stands beside.

mod common;

use std::collections::BTreeMap;

use common::{SHOW, library};
use qlcrs_core::*;
use qlcrs_qlc::{Companion, Import, Skipped, read_project_with};

const FRONT: FixtureId = FixtureId(0);
const WARM: FunctionId = FunctionId(3);
const STEPS: FunctionId = FunctionId(9);
const BOUND: FunctionId = FunctionId(10);
const LETTERS: FunctionId = FunctionId(22);
const BLUE: FunctionId = FunctionId(90);
const ONE: CentralColourId = CentralColourId(1);

fn read(file: &str, companion: &Companion) -> Import {
    read_project_with(file, &library(), companion).unwrap()
}

/// As QLC+ leaves it when it saves.
fn in_qlc(file: &str) -> &str {
    file.split_inclusive("</Workspace>").next().unwrap()
}

/// The lamp follows in a scene and in the second step of a sequence, and a new scene sets the colour.
fn with_colour(import: &Import) -> Show {
    let mut show = import.show.clone();
    let def = show.fixtures[&FRONT].def.clone();
    let pick = WheelPick { def, rgb: 0x0102fd, value: 12 };
    let colour = CentralColour { name: "Colour 1".into(), rgb: 0x0102fd, wheel_picks: vec![pick] };
    show.apply(&[Command::PutCentralColour(ONE, colour)]).unwrap();
    let mut warm = show.functions[&WARM].clone();
    let FunctionKind::Scene(scene) = &mut warm.kind else { panic!("not a scene") };
    scene.follow(&show, [FRONT], ONE);
    let mut steps = show.functions[&STEPS].clone();
    let FunctionKind::Sequence(sequence) = &mut steps.kind else { panic!("not a sequence") };
    let channels: BTreeMap<_, _> = (0..5).map(|channel| (channel, 7)).collect();
    for step in &mut sequence.steps {
        step.values.insert(FRONT, channels.clone());
    }
    let step = &mut sequence.steps[1];
    follow(&show, (&mut step.values, &mut step.followers), [FRONT], ONE);
    let mut bound = show.functions[&BOUND].clone();
    let FunctionKind::Scene(scene) = &mut bound.kind else { panic!("not a scene") };
    scene.values.insert(FRONT, channels);
    let blue = Scene { sets_colours: [(ONE, 0xff)].into(), ..Scene::default() };
    let blue = Function {
        name: "Blue".into(),
        kind: FunctionKind::Scene(blue),
        ..show.functions[&BOUND].clone()
    };
    let functions = [(WARM, warm), (BOUND, bound), (STEPS, steps), (BLUE, blue)];
    show.apply(&functions.map(|(id, function)| Command::PutFunction(id, function))).unwrap();
    let mut letters = show.functions[&LETTERS].clone();
    let FunctionKind::Matrix(matrix) = &mut letters.kind else { panic!("not a matrix") };
    matrix.follow(&show, 0, ONE);
    show.apply(&[Command::PutFunction(LETTERS, letters)]).unwrap();
    show
}

fn followers(show: &Show, id: FunctionId) -> Vec<usize> {
    show.functions[&id].followers().into_iter().map(|(_, all)| all.len()).collect()
}

#[test]
fn qlc_gets_the_values_and_the_rest_comes_back() {
    let import = read(SHOW, &Companion::default());
    let show = with_colour(&import);
    assert_eq!((followers(&show, WARM), followers(&show, STEPS)), (vec![1], vec![0, 1]));
    let file = import.original.write(&show);
    let companion = Companion::read(&import.original.companion(&show).write()).unwrap();
    let unknown = companion.unknown_to_qlc(false);
    assert!(unknown.contains(&"the central colors".to_owned()), "{unknown:?}");
    let back = import.original.read_back(&show, &file, &library(), &companion).unwrap();
    assert_eq!(back.changed, Vec::<String>::new());
    assert_eq!(back.show, show);

    let plain = read(in_qlc(&file), &Companion::default()).show;
    assert!(plain.central_colours.is_empty());
    for id in [WARM, STEPS] {
        let values = |show: &Show| -> Vec<_> {
            let all = show.functions[&id].followers();
            all.into_iter().map(|(values, _)| values[&FRONT].clone()).collect()
        };
        assert_eq!(values(&plain), values(&show));
    }
    let painted = |show: &Show| show.functions[&LETTERS].matrix().unwrap().clone();
    assert_eq!(painted(&plain).colours[0], Some(0x0102fd));
    assert!(painted(&plain).followed.is_empty() && !painted(&show).followed.is_empty());
    let back = read(in_qlc(&file), &companion);
    assert_eq!(back.show, show);
}

#[test]
fn what_somebody_changed_in_qlc_does_not_follow_any_more() {
    let import = read(SHOW, &Companion::default());
    let show = with_colour(&import);
    let file = import.original.write(&show);
    let companion = import.original.companion(&show);
    let lost = |name: &str| Skipped::ChangedInQlc { what: format!("central colors of {name}") };

    let mut other = show.clone();
    let red = show.mixed(FRONT, 0xff0000).into_iter().find(|(_, value)| *value == 255).unwrap().0;
    let change =
        Command::SetSceneChannel { scene: WARM, fixture: FRONT, channel: red, value: Some(77) };
    other.apply(&[change]).unwrap();
    let back = read(in_qlc(&import.original.write(&other)), &companion);
    assert_eq!(back.show, other);
    assert!(back.skipped.contains(&lost("Warm")), "{:?}", back.skipped);
    assert!(!back.skipped.contains(&lost("Steps")), "{:?}", back.skipped);

    let mut other = show.clone();
    let mut letters = show.functions[&LETTERS].clone();
    let FunctionKind::Matrix(matrix) = &mut letters.kind else { panic!("not a matrix") };
    matrix.colours[0] = Some(0xff0000);
    other.apply(&[Command::PutFunction(LETTERS, letters)]).unwrap();
    let back = read(in_qlc(&import.original.write(&other)), &companion);
    assert_eq!(back.show, other);
    assert!(back.skipped.contains(&lost("Letters")), "{:?}", back.skipped);

    // Another function has the number by now.
    let renamed = in_qlc(&file).replace("Name=\"Blue\"", "Name=\"Green\"");
    let back = read(&renamed, &companion);
    assert!(back.skipped.contains(&lost("Blue")), "{:?}", back.skipped);
    assert!(back.show.functions[&BLUE].scene().unwrap().sets_colours.is_empty());

    // Who deletes a function or a lamp does not miss it.
    let mut without = show.clone();
    without.apply(&[Command::RemoveFunction(BLUE)]).unwrap();
    let back = read(in_qlc(&import.original.write(&without)), &companion);
    assert!(!back.skipped.contains(&lost("Blue")), "{:?}", back.skipped);
    assert_eq!(back.show, without);
}
