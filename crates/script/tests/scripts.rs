use std::collections::BTreeMap;

use qlcrs_core::ScriptEngine;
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

#[test]
fn runs_a_script_that_keeps_its_state() {
    let mut script = JavaScript::new().load(COLUMN).unwrap();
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
    let mut engine = JavaScript::new();
    let mut script = engine.load(COLUMN).unwrap();
    assert_eq!(script.draw(2, 2, 0, 99), None);
    assert_eq!(script.draw(2, 2, 0, 98), None, "an endless loop is stopped");
    assert!(script.draw(2, 2, 0, 0).is_some());
}

#[test]
fn rejects_what_is_not_a_matrix_script() {
    let mut engine = JavaScript::new();
    for source in ["", "1", "syntax error", "({ apiVersion: 1 })", "throw 1"] {
        assert!(engine.load(source).is_none(), "{source}");
    }
}

#[test]
fn tells_what_can_be_set() {
    let engine = JavaScript::new();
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
