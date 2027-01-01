use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use qlcrs_core::Pattern;
use qlcrs_script::{Description, JavaScript, Property, PropertyKind};

/// Draws a column of the second colour. It counts its steps itself.
const COLUMN: &str = r#"
(function () {
    var algo = {
        apiVersion: 3, name: "Column", acceptColors: 3, size: 1, colours: [], drawn: 0,
        properties: ["name:size|type:range|display:Size|values:1,9|write:setSize|read:getSize"],
    };
    algo.setSize = function (size) { algo.size = parseInt(size); };
    algo.getSize = function () { return algo.size; };
    algo.rgbMapSetColors = function (colours) { algo.colours = colours; };
    algo.rgbMapGetColors = function () { return algo.colours; };
    algo.rgbMapStepCount = function (width, height) { return width * algo.size; };
    algo.rgbMap = function (width, height, rgb, step) {
        if (step === 99) { throw new Error("no such step"); }
        if (step === 98) { while (true) {} }
        algo.drawn++;
        var map = [];
        for (var y = 0; y < height; y++) {
            map[y] = [];
            for (var x = 0; x < width; x++) { map[y][x] = x === step ? algo.colours[1] : 0; }
        }
        map[0][1] = algo.drawn + 0.5;
        map[height - 1][1] = -1;
        return map;
    };
    return algo;
})()"#;

/// On a thread and in the program.
fn places() -> [JavaScript; 2] {
    [JavaScript::new(), JavaScript::in_program(env!("CARGO_BIN_EXE_qlcrs-script").into())]
}

#[test]
fn runs_a_script_that_keeps_its_state() {
    places().iter().for_each(keeps_its_state);
}

fn keeps_its_state(engine: &JavaScript) {
    let mut script = engine.load(COLUMN).unwrap();
    assert_eq!(script.colour_count(), 3);
    script.set_colours(&[1, 0xff00_ff00, 0]);
    assert_eq!(script.colours(), [1, 0x00_ff00, 0]);
    assert_eq!(script.property("size").as_deref(), Some("1"));
    assert!(script.set_property("size", "4"));
    assert_eq!(script.property("size").as_deref(), Some("4"));
    assert!(!script.set_property("unknown", "4"));
    assert_eq!(script.property("unknown"), None);
    assert_eq!(script.step_count(3, 2), 12);
    let first = script.draw(3, 2, 0, 0).unwrap();
    assert_eq!(first, [[0xff00_ff00, 2, 0], [0xff00_ff00, u32::MAX, 0]], "1.5 is rounded");
    let second = script.draw(3, 2, 0, 2).unwrap();
    assert_eq!(second, [[0, 3, 0xff00_ff00], [0, u32::MAX, 0xff00_ff00]]);
}

#[test]
fn survives_scripts_that_fail_or_hang() {
    for engine in places() {
        let mut script = engine.load(COLUMN).unwrap();
        assert_eq!(script.draw(2, 2, 0, 99), None);
        assert_eq!(script.draw(2, 2, 0, 98), None, "an endless loop is stopped");
        assert!(script.draw(2, 2, 0, 0).is_some());
        assert_eq!(script.problem(), None);
    }
}

/// How often the script has drawn, which it tells in its second column.
fn drawn(script: &mut dyn Pattern, step: i32) -> u32 {
    script.draw(3, 2, 0, step).unwrap()[0][1] - 1
}

#[test]
fn draws_what_was_begun_while_others_ask() {
    for engine in places() {
        // More than there are programs, so some of them share one.
        let mut scripts: Vec<_> = (0..10).map(|_| engine.load(COLUMN).unwrap()).collect();
        for (script, colour) in scripts.iter_mut().zip(1..) {
            script.set_colours(&[0, colour, 0]);
            script.begin(3, 2, 0, 2);
            // This only counts for the next picture.
            script.set_colours(&[0, 70, 0]);
        }
        assert_eq!(scripts[9].step_count(4, 2), 4);
        for (script, colour) in scripts.iter_mut().rev().zip((1..=10).rev()) {
            let picture = script.draw(3, 2, 0, 2).unwrap();
            assert_eq!(picture, [[0, 2, colour], [0, u32::MAX, colour]]);
            assert_eq!(script.draw(3, 2, 0, 2).unwrap()[1], [0, u32::MAX, 70]);
            assert_eq!(drawn(script.as_mut(), 0), 3, "nothing is drawn twice");
        }
        let (script, others) = scripts.split_first_mut().unwrap();
        script.begin(3, 2, 0, 2);
        assert_eq!(script.draw(3, 2, 0, 0).unwrap()[1], [70, u32::MAX, 0], "not what was begun");
        script.begin(2, 2, 0, 99);
        assert_eq!(script.draw(2, 2, 0, 99), None);
        // Nobody finishes these.
        others.iter_mut().for_each(|script| script.begin(3, 2, 0, 0));
        scripts.truncate(1);
        assert_eq!(drawn(scripts[0].as_mut(), 0), 6, "one of them has failed");
    }
}

const HOG: &str = r#"
(function () {
    var algo = { apiVersion: 1, name: "Hog" };
    algo.rgbMapStepCount = function (width, height) { return 2; };
    algo.rgbMap = function (width, height, rgb, step) {
        if (step === 1) { var text = "a"; while (true) { text += text; } }
        return [[rgb]];
    };
    return algo;
})()"#;

#[test]
fn a_script_that_uses_all_memory_only_ends_itself() {
    let [_, engine] = places();
    // At least one of them shares the program.
    let mut all: Vec<_> = (0..4).map(|_| engine.load(COLUMN).unwrap()).collect();
    for good in &mut all {
        good.set_colours(&[0, 7, 0]);
        assert!(good.set_property("size", "2"));
    }
    let problem = Some("The script needs more than 256 MB of memory.".to_owned());
    for ahead in [false, true] {
        let mut hog = engine.load(HOG).unwrap();
        assert_eq!(hog.draw(1, 1, 5, 0), Some(vec![vec![5]]));
        if ahead {
            hog.begin(1, 1, 5, 1);
            // Others may find out first.
            all.iter_mut().for_each(|good| good.begin(3, 2, 0, 2));
        }
        assert_eq!(hog.draw(1, 1, 5, 1), None);
        assert_eq!(hog.problem(), problem);
        assert_eq!(hog.draw(1, 1, 5, 0), None, "it is not started again");
        let start = Instant::now();
        for good in &mut all {
            // It goes on with its colours and settings, and doesn't wait for a picture that is lost.
            assert_eq!(good.step_count(3, 2), 6);
            assert_eq!(good.draw(3, 2, 0, 2).unwrap()[1], [0, u32::MAX, 7]);
            assert_eq!(good.problem(), None);
        }
        assert!(start.elapsed() < Duration::from_secs(2), "{:?}", start.elapsed());
    }
    let problem_of = |source: &str| engine.load(source).unwrap().problem();
    assert_eq!(problem_of("'a'.repeat(1000000000)"), problem);
    assert_eq!(engine.describe("'a'.repeat(1000000000)", &BTreeMap::new()), None);
    assert!(engine.describe(COLUMN, &BTreeMap::new()).is_some());
}

#[test]
fn a_missing_program_is_told() {
    let engine = JavaScript::in_program("no-such-program".into());
    let problem = engine.load(COLUMN).unwrap().problem().unwrap();
    assert!(problem.starts_with("The script program did not start: "), "{problem}");
}

#[test]
fn rejects_what_is_not_a_matrix_script() {
    for engine in places() {
        for source in ["", "1", "syntax error", "({ apiVersion: 1 })", "throw 1"] {
            assert!(engine.load(source).is_none(), "{source}");
        }
    }
}

#[test]
fn tells_what_can_be_set() {
    places().iter().for_each(tells_its_settings);
}

fn tells_its_settings(engine: &JavaScript) {
    let size = Property {
        name: "size".into(),
        label: "Size".into(),
        kind: PropertyKind::Range(1, 9),
        value: "1".into(),
    };
    let expected = Description { colours: 3, properties: vec![size] };
    assert_eq!(engine.describe(COLUMN, &BTreeMap::new()), Some(expected));
    assert_eq!(engine.describe("syntax error", &BTreeMap::new()), None);
    let list = "name:way|type:list|values:Up,Down|write:setWay|read:getWay";
    let more =
        COLUMN.replace("properties: [", &format!("way: 'Up', properties: ['{list}', 'broken', "));
    let more = more.replace(
        "return algo;\n",
        "algo.setWay = function (way) { algo.way = way; }; algo.getWay = function () { return algo.way; }; return algo;\n",
    );
    let properties = engine
        .describe(&more, &BTreeMap::from([("way".into(), "Down".into())]))
        .unwrap()
        .properties;
    let way = properties.iter().find(|property| property.name == "way").unwrap();
    assert_eq!(way.kind, PropertyKind::List(vec!["Up".into(), "Down".into()]));
    assert_eq!((way.label.as_str(), way.value.as_str()), ("way", "Down"));
    assert_eq!(properties.len(), 2);
}

#[test]
fn a_script_keeps_its_own_colours() {
    let own = COLUMN.replace("colours: []", "colours: [5, 6]");
    for engine in places() {
        let mut script = engine.load(&own).unwrap();
        assert_eq!(script.colours(), [5, 6]);
    }
}

#[test]
fn a_script_that_is_stuck_is_given_up() {
    // Each loop on its own is short enough.
    const LONG: &str = "function inner() { for (var j = 0; j < 900000; j++) {} } \
        for (var i = 0; i < 900000; i++) { inner(); }";
    let stuck = HOG.replace("var text = \"a\"; while (true) { text += text; }", LONG);
    assert!(stuck.contains(LONG));
    let [_, engine] = places();
    let mut all: Vec<_> = (0..4).map(|_| engine.load(COLUMN).unwrap()).collect();
    let mut scripts: Vec<_> = (0..4).map(|_| engine.load(&stuck).unwrap()).collect();
    let start = Instant::now();
    scripts.iter_mut().for_each(|script| script.begin(1, 1, 5, 1));
    all.iter_mut().for_each(|good| good.begin(3, 2, 0, 2));
    let problem = Some("The script calculates for too long.".to_owned());
    for script in &mut scripts {
        assert_eq!(script.draw(1, 1, 5, 1), None);
        assert_eq!(script.problem(), problem);
    }
    assert!(all.iter_mut().all(|good| good.draw(3, 2, 0, 2).is_some()));
    // Nobody waits for it in another matrix.
    assert_eq!(engine.load(&stuck).unwrap().problem(), problem);
    assert!(start.elapsed() < Duration::from_secs(6), "{:?}", start.elapsed());
}

#[test]
fn a_slow_start_is_no_mistake_of_a_script() {
    let engine = JavaScript::in_program(env!("CARGO_BIN_EXE_slow").into());
    engine.start_early();
    let mut script = engine.load(COLUMN).unwrap();
    assert_eq!(script.problem(), None);
    assert!(script.draw(3, 2, 0, 0).is_some());
}

#[test]
fn a_program_that_never_gets_ready_is_waited_for_once() {
    let engine = JavaScript::in_program(env!("CARGO_BIN_EXE_silent").into());
    let start = Instant::now();
    for _ in 0..8 {
        assert!(engine.load(COLUMN).unwrap().problem().unwrap().contains("did not start"));
    }
    assert!(start.elapsed() < Duration::from_secs(18), "{:?}", start.elapsed());
}
