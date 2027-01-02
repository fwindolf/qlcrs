mod common;

use std::io::Cursor;
use std::path::PathBuf;

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use common::*;
use image::{ImageFormat, RgbImage};
use qlcrs_api::{Request, WaitingChange};
use qlcrs_core::{Command, Place, RoomScan};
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
