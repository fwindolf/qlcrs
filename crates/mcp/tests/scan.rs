mod common;

use std::io::Cursor;
use std::path::PathBuf;

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use common::*;
use image::{ImageFormat, RgbImage};
use qlcrs_api::{Request, WaitingChange};
use qlcrs_core::{
    ChannelDef, ChannelGroup, Command, FixtureDef, FixtureMode, Place, RoomScan, Surface,
};
use qlcrs_qlc::Library;
use qlcrs_stage::Vector;
use serde_json::{Value, json};

/// From the left, up and to the audience, in metres.
const LAMP: [f32; 3] = [2.0, 3.0, 1.0];

/// A red lamp in front of a green wall, as bright as this.
fn scan_file(test: &str, light: f32) -> PathBuf {
    let wall = (0..600).map(|it| [(it % 30) as f32 * 0.2, (it / 30) as f32 * 0.2, 0.0]);
    let spots: Vec<_> =
        wall.map(|at| (at, [-1.7, 1.7, -1.7])).chain([(LAMP, [1.7, -1.7, -1.7])]).collect();
    let mut file =
        format!("ply\nformat binary_little_endian 1.0\nelement vertex {}\n", spots.len());
    let names =
        "x y z scale_0 scale_1 scale_2 rot_0 rot_1 rot_2 rot_3 f_dc_0 f_dc_1 f_dc_2 opacity";
    names.split(' ').for_each(|name| file += &format!("property float {name}\n"));
    let mut file = (file + "end_header\n").into_bytes();
    for ([x, y, z], colour) in spots {
        // 0 is a grey in the middle.
        let [red, green, blue] = colour.map(|it: f32| (it + 1.7) * light - 1.7);
        let size = 0.12_f32.ln();
        let row = [x, y, z, size, size, size, 1.0, 0.0, 0.0, 0.0, red, green, blue, 9.0];
        row.iter().for_each(|value| file.extend(value.to_le_bytes()));
    }
    let path = std::env::temp_dir().join(format!("qlcrs-{test}-{}.ply", std::process::id()));
    std::fs::write(&path, file).unwrap();
    path
}

fn open_scan(user: &mut User, agent: &mut Agent, file: &str, scale: f32) {
    let turn = [0.0, 0.0, 0.0, 1.0];
    let scan = RoomScan { file: file.into(), scale, turn, at: [0.0; 3] };
    user.edit(vec![Command::SetScan(Some(scan))]);
    agent.catch_up();
}

fn look(agent: &mut Agent, arguments: Value) -> (Value, RgbImage) {
    agent.send_call("look_at_scan", arguments);
    let answer = agent.read();
    let (about, is_error) = Agent::result(&answer);
    assert!(!is_error, "{about}");
    let picture = &answer["result"]["content"][1];
    assert_eq!((&picture["type"], &picture["mimeType"]), (&json!("image"), &json!("image/jpeg")));
    let file = BASE64_STANDARD.decode(picture["data"].as_str().unwrap()).unwrap();
    let picture = image::load(Cursor::new(file), ImageFormat::Jpeg).unwrap().into_rgb8();
    assert_eq!(about["size"], json!([picture.width(), picture.height()]));
    (about, picture)
}

/// The middle of what is red.
fn red(picture: &RgbImage) -> [f64; 2] {
    let found = picture.enumerate_pixels().filter(|(.., it)| it.0[0] > 150 && it.0[1] < 90);
    let found: Vec<_> = found.map(|(x, y, _)| [f64::from(x) + 0.5, f64::from(y) + 0.5]).collect();
    assert!(!found.is_empty());
    [0, 1].map(|side| found.iter().map(|it| it[side]).sum::<f64>() / found.len() as f64)
}

fn mark(about: &Value, [x, y]: [f64; 2]) -> Value {
    json!({ "picture": about["picture"], "x": x, "y": y })
}

fn point([from_left, height, from_back]: [f32; 3]) -> Value {
    json!({ "from_left": from_left, "from_back": from_back, "height": height })
}

fn is_near(found: &Value, [from_left, height, from_back]: [f32; 3]) {
    for (name, wanted) in [("from_left", from_left), ("height", height), ("from_back", from_back)] {
        let found = found[name].as_f64().unwrap();
        assert!((found - f64::from(wanted)).abs() < 0.03, "{name}: {found} for {wanted}");
    }
}

#[test]
fn a_lamp_is_located_in_the_scan_and_put_there() {
    let (mut user, mut agent) = start("scan");
    assert_eq!(agent.call("show_overview", json!({}))["has_scan_of_the_room"], false);
    assert!(agent.fail("look_at_scan", json!({})).contains("no scan"));
    let path = scan_file("scan", 1.0);
    open_scan(&mut user, &mut agent, path.to_str().unwrap(), 1.0);
    assert_eq!(agent.call("show_overview", json!({}))["has_scan_of_the_room"], true);

    let (one, picture) = look(&mut agent, json!({}));
    // The lamp is the only thing in front of the wall.
    let corners = [point([0.0; 3]), point([5.8, 3.8, 0.0])];
    for (corner, wanted) in one["room"].as_array().unwrap().iter().zip(corners) {
        for side in ["from_left", "height", "from_back"] {
            let off = corner[side].as_f64().unwrap() - wanted[side].as_f64().unwrap();
            assert!(off.abs() < 0.25, "{corner} for {wanted}");
        }
    }
    let one = mark(&one, red(&picture));
    let there = json!({ "from": point([5.0, 2.0, 4.0]), "at": point([2.5, 2.0, 0.5]) });
    let (two, picture) = look(&mut agent, there.clone());
    let two = mark(&two, red(&picture));
    let found = agent.call("locate", json!({ "marks": [one, two] }));
    is_near(&found["at"], LAMP);
    assert!(found["missed_by"].as_f64().unwrap() < 0.03, "{found}");

    // The answer puts the middle of a fixture there, with its light where it should be.
    let fixture = *user.now().show.fixtures.keys().next().unwrap();
    let rolled = Place { rotation: [0.0, 0.0, 90.0], ..Place::default() };
    user.edit(vec![Command::PutPlaces(fixture, vec![rolled])]);
    agent.catch_up();
    let name = format!("fixture:{}", fixture.0);
    let asked =
        json!({ "marks": [one, two], "fixture": name, "points_at": point([2.0, 0.0, 4.0]) });
    let place = agent.call("locate", asked)["place"].clone();
    let change = json!({ "change": name, "to": { "place": place } });
    agent.call("edit", json!({ "new_task": "Places", "operations": [change] }));
    let WaitingChange { id: change, parts, .. } = user.waiting();
    user.ask(Request::AcceptChange { change, parts, always: false }).unwrap();
    agent.catch_up();
    let places = &user.now().show.places[&fixture];
    let [tilt, turn, roll] = places[0].rotation;
    // Half of the way down and to the audience.
    assert!((tilt - 45.0).abs() < 1.0 && turn.abs() < 1.0 && roll == 0.0, "{tilt} {turn} {roll}");
    let (about, picture) = look(&mut agent, there);
    let [x, y] = red(&picture);
    let seen = about["fixtures"].as_object().unwrap().values().next().unwrap();
    let off = (seen[0].as_f64().unwrap() - x).hypot(seen[1].as_f64().unwrap() - y);
    assert!(off < 6.0, "{seen} for {x} {y}");

    // What cannot be right.
    let fail = |agent: &mut Agent, marks: Value| agent.fail("locate", json!({ "marks": marks }));
    assert!(fail(&mut agent, json!([one])).contains("two or more"));
    assert!(fail(&mut agent, json!([one, one])).contains("two or more"));
    let other = json!({ "picture": two["picture"], "x": 10, "y": 700 });
    assert!(fail(&mut agent, json!([one, other])).contains("the same thing"));
    // Who only turns the camera sees nothing of how far away things are.
    let turned = json!({ "from": point([5.0, 2.0, 4.0]), "at": point([1.5, 2.0, 0.5]) });
    let (turned, _) = look(&mut agent, turned);
    let marks = json!([two, mark(&turned, [500.0, 300.0])]);
    assert!(fail(&mut agent, marks).contains("clearly different"));
    let outside = json!({ "picture": two["picture"], "x": 2000, "y": 0 });
    assert!(fail(&mut agent, json!([one, outside])).contains("outside"));
    assert!(fail(&mut agent, json!([one, { "picture": 99, "x": 1, "y": 1 }])).contains("99"));
    assert!(agent.fail("look_at_scan", json!({ "from": point(LAMP) })).contains("both"));
    let same = json!({ "from": point(LAMP), "at": point(LAMP) });
    assert!(agent.fail("look_at_scan", same).contains("different places"));

    // The pictures of before show other places now.
    open_scan(&mut user, &mut agent, path.to_str().unwrap(), 2.0);
    assert!(fail(&mut agent, json!([one, two])).contains("changed"));

    // The file, too, can be another one by now.
    open_scan(&mut user, &mut agent, path.to_str().unwrap(), 1.0);
    let (dark, _) = look(&mut agent, json!({}));
    scan_file("scan", 0.3);
    let marks = json!([one, mark(&dark, [500.0, 300.0])]);
    assert!(fail(&mut agent, marks).contains("changed"));
    let folder = std::env::temp_dir();
    open_scan(&mut user, &mut agent, folder.to_str().unwrap(), 1.0);
    assert!(agent.fail("look_at_scan", json!({})).contains("is no file"));
    open_scan(&mut user, &mut agent, path.to_str().unwrap(), 1.0);
    std::fs::remove_file(path).unwrap();
    assert!(agent.fail("look_at_scan", json!({})).contains("is not there"));
}

#[test]
fn a_dark_scan_is_shown_brighter_and_read_again_when_it_changes() {
    let (mut user, mut agent) = start("dark-scan");
    let path = scan_file("dark-scan", 0.3);
    open_scan(&mut user, &mut agent, path.to_str().unwrap(), 1.0);
    // The wall is behind nearly all of the picture.
    let brightest = |picture: &RgbImage| picture.pixels().map(|it| it.0[1]).max().unwrap();
    let (_, picture) = look(&mut agent, json!({}));
    assert!(brightest(&picture) > 180, "{}", brightest(&picture));
    // No light at all cannot be made brighter.
    scan_file("dark-scan", 0.0);
    let (_, picture) = look(&mut agent, json!({}));
    assert!(brightest(&picture) < 60, "{}", brightest(&picture));
    std::fs::remove_file(path).unwrap();
}

/// A moving head that hangs by its base, and whose pan is exact to 16 bits.
fn head() -> FixtureDef {
    let channel = |name: &str, group, fine| ChannelDef {
        name: name.into(),
        group,
        fine,
        ..ChannelDef::default()
    };
    FixtureDef {
        manufacturer: "Maker".into(),
        model: "Head".into(),
        kind: "Moving Head".into(),
        channels: vec![
            channel("Pan", ChannelGroup::Pan, false),
            channel("Pan fine", ChannelGroup::Pan, true),
            channel("Tilt", ChannelGroup::Tilt, false),
        ],
        modes: vec![FixtureMode {
            name: "One".into(),
            channels: vec![0, 1, 2],
            ..FixtureMode::default()
        }],
        ..FixtureDef::default()
    }
}

#[test]
fn a_surface_is_measured_and_heads_aim_at_it() {
    let mut library = Library::default();
    library.add(head());
    let (mut user, mut agent) = start_with("surface", library);
    let rough = [[0.2, 0.2, 0.1], [5.5, 0.2, -0.1], [5.5, 3.5, 0.1], [0.2, 3.5, 0.05]];
    let rough = json!({ "corners": rough.map(point) });
    assert!(agent.fail("measure_surface", rough.clone()).contains("no scan"));
    let path = scan_file("surface", 1.0);
    open_scan(&mut user, &mut agent, path.to_str().unwrap(), 1.0);

    let measured = agent.call("measure_surface", rough);
    for corner in measured["corners"].as_array().unwrap() {
        assert!(corner["from_back"].as_f64().unwrap().abs() < 0.05, "{measured}");
    }
    assert!(measured["covered"].as_f64().unwrap() > 0.8, "{measured}");
    let nowhere = [[0.0, 0.0, 3.0], [4.0, 0.0, 3.0], [4.0, 3.0, 3.0]].map(point);
    let nowhere = json!({ "corners": nowhere });
    assert!(agent.fail("measure_surface", nowhere).contains("Hardly anything"));

    let place = json!({ "from_left": 3, "from_back": 4, "height": 3 });
    let lamp = |name: &str| json!({ "add": { "kind": "fixture", "name": name, "type": "Maker/Head", "mode": "One" } });
    let mut placed = lamp("Hung");
    placed["add"]["place"] = place;
    let aim = |lamps: &[&str], at: Value| json!({ "aim": { "lamps": lamps, "at": at, "scene": "Altar" } });
    let operations = json!([
        { "add": { "kind": "surface", "name": "Wall: back", "corners": measured["corners"] } },
        placed,
        lamp("Lost"),
        { "add": { "kind": "scene", "name": "Altar" } },
        aim(&["Hung", "Lost", "Dimmers"], json!("Wall: back")),
    ]);
    let answer = agent.call("edit", json!({ "new_task": "Light", "operations": operations }));
    assert_eq!(answer["waiting"], 0, "{answer}");
    let notes = texts(&answer["notes"]).join(" ");
    assert!(notes.contains("(Lost) has no place") && notes.contains("no pan or tilt"), "{notes}");
    assert!(!notes.contains("Hung"), "{notes}");

    // The light of the head meets the wall in its middle.
    user.until(|now| !now.show.surfaces.is_empty());
    let show = user.now().show.clone();
    let id = *show.fixtures.iter().find(|(_, it)| it.name == "Hung").unwrap().0;
    let scene = show.functions.values().find(|it| it.name == "Altar").unwrap();
    let values = &scene.scene().unwrap().values;
    assert_eq!(values.len(), 1);
    let middle = agent.call("get", json!({ "items": ["surface:Wall: back"] }));
    let place = &middle["items"][0]["info"]["middle"];
    is_near(place, [2.85, 1.85, 0.0]);
    let middle = ["from_left", "height", "from_back"].map(|it| place[it].as_f64().unwrap() as f32);
    let now = [0.5; 2];
    let [pan, tilt] = qlcrs_stage::aim(&show, id, 0, now, Vector::from(middle)).unwrap();
    let own = &values[&id];
    let found = f32::from(u16::from_be_bytes([own[&0], own[&1]])) / 65536.0;
    assert!((found - pan).abs() < 1e-3, "{found} {pan}");
    assert!((f32::from(own[&2]) / 256.0 - tilt).abs() < 3e-3, "{own:?} {tilt}");

    let edit = |operation: Value| json!({ "task": answer["task"], "operations": [operation] });
    let refused = agent.fail("edit", edit(aim(&["Dimmers"], json!("Wall: back"))));
    assert!(refused.contains("no pan or tilt"), "{refused}");
    let refused = agent.fail("edit", edit(aim(&["Hung"], json!("Ceiling"))));
    assert!(refused.contains("no surface called \"Ceiling\""), "{refused}");
    let refused = agent.fail("edit", edit(aim(&["Hung"], json!(7))));
    assert!(refused.contains("name of a surface"), "{refused}");
    let up = json!({ "from_left": 3, "from_back": 4, "height": 9 });
    let refused = agent.fail("edit", edit(aim(&["Hung"], up)));
    assert!(refused.contains("cannot turn there"), "{refused}");
    let (about, picture) = look(&mut agent, json!({}));
    let seen = about["surfaces"]["surface:Wall: back"].as_array().unwrap();
    assert_eq!(seen.len(), 4, "{about}");

    // A lamp that does not move can point at it, too.
    let one = mark(&about, red(&picture));
    let there = json!({ "from": point([5.0, 2.0, 4.0]), "at": point([2.5, 2.0, 0.5]) });
    let (two, picture) = look(&mut agent, there);
    let two = mark(&two, red(&picture));
    let mut locate = |at: &Value| {
        let asked = json!({ "marks": [one, two], "fixture": "Dimmers", "points_at": at });
        agent.call("locate", asked)["place"].clone()
    };
    let to_surface = locate(&json!("Wall: back"));
    // `place` is rounded to millimetres.
    let is_same = |other: &Value| {
        ["turned", "tilted"].iter().all(|side| {
            let [a, b] = [&to_surface, other].map(|it| it[side].as_f64().unwrap());
            (a - b).abs() < 0.05
        })
    };
    assert!(is_same(&locate(place)) && !is_same(&locate(&point([0.0; 3]))), "{to_surface}");
    let gone = agent.call("edit", edit(json!({ "delete": "surface:Wall: back" })));
    assert_eq!(gone["applied"], 1, "{gone}");
    std::fs::remove_file(path).unwrap();
}

/// A surface of the user waits for them, and one cannot be taken to another room.
#[test]
fn a_surface_of_the_user_waits() {
    let (mut user, mut agent) = start("own-surface");
    open_scan(&mut user, &mut agent, "room.ply", 2.0);
    let corners = vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 1.0, 0.0]];
    let surface = Surface { corners };
    let scan = "room.ply".into();
    user.edit(vec![Command::PutSurface { name: "Wall".into(), scan, surface }]);
    agent.catch_up();
    let to =
        json!({ "corners": [point([0.0; 3]), point([2.0, 0.0, 0.0]), point([2.0, 1.0, 0.0])] });
    let change = json!([{ "change": "Wall", "to": to }]);
    let answer = agent.call("edit", json!({ "new_task": "Smaller", "operations": change }));
    assert_eq!(answer["waiting"], 1, "{answer}");
    let Command::PutSurface { surface, .. } = &user.waiting().commands[0] else { panic!() };
    assert_eq!(surface.corners[2], [1.0, 0.5, 0.0]);
    open_scan(&mut user, &mut agent, "other.ply", 2.0);
    user.until(|now| now.agents.waiting.is_empty());
}
