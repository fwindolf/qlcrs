use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use qlcrs_core::*;
use qlcrs_qlc::*;

const SHOW: &str = include_str!("show.qxw");
const CURVE: &str = r#"<ChannelModifier><Name>Half</Name>
    <Handler Original="0" Modified="0"/><Handler Original="255" Modified="127"/></ChannelModifier>"#;

fn library() -> Library {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/fixtures");
    let (mut library, failed) = Library::read_folder(&folder).unwrap();
    assert!(failed.is_empty(), "{failed:?}");
    library.add_modifier(read_modifier(CURVE).unwrap());
    library
}

#[test]
fn reads_fixtures_and_scenes() {
    let show = read_project(SHOW, &library()).unwrap().show;
    let fixture = &show.fixtures[&FixtureId(0)];
    assert_eq!((fixture.name.as_str(), fixture.universe, fixture.address), ("Front", 1, 10));
    assert_eq!(fixture.modifiers[&4], "Half");
    let channels = show.channels(fixture).unwrap();
    assert_eq!((channels[1].name.as_str(), channels[1].colour), ("Green", Some(Colour::Green)));

    let scene = &show.scenes[&SceneId(3)];
    assert_eq!((scene.name.as_str(), scene.fade_in_ms, scene.fade_out_ms), ("Warm", 500, 1000));
    let values: Vec<_> = scene.values[&FixtureId(0)].iter().map(|(c, v)| (*c, *v)).collect();
    assert_eq!(values, [(0, 255), (1, 0), (4, 200)], "0 is kept, and channel 9 does not exist");
}

#[test]
fn a_forced_list_with_too_many_entries_is_ignored() {
    let show = read_project(SHOW, &library()).unwrap().show;
    assert_eq!(Vec::from_iter(&show.fixtures[&FixtureId(0)].merge), [(&0, &Merge::Ltp)]);
    assert!(show.fixtures[&FixtureId(1)].merge.is_empty());
}

#[test]
fn reports_everything_it_leaves_out() {
    let import = read_project(SHOW, &library()).unwrap();
    let unsupported = |what: &str, count| Skipped::Unsupported { what: what.into(), count };
    let expected = [
        Skipped::UnknownModifier { fixture: "Dimmers".into(), modifier: "Not installed".into() },
        Skipped::UnknownFixtureType { fixture: "Laser".into(), def: DefKey("Acme/Laser".into()) },
        Skipped::Overlapping { fixture: "On top".into() },
        Skipped::Scene { id: SceneId(4), name: "Old".into(), uses: "Bus".into() },
        unsupported("Function/Chaser", 2),
        unsupported("VirtualConsole", 1),
    ];
    assert_eq!(import.skipped, expected);
}

#[test]
fn an_imported_scene_plays_through_its_curve() {
    let show = read_project(SHOW, &library()).unwrap().show;
    let mut playback = Playback::default();
    playback.set_plan(Arc::new(Plan::new(&show)));
    playback.act(LiveAction::StartScene(SceneId(3)));
    let frame = playback.tick(Duration::from_millis(500))[1];
    assert_eq!(frame[10..15], [255, 0, 0, 0, 99]);
}

#[test]
fn rejects_files_of_another_kind() {
    assert!(read_project(CURVE, &library()).is_err());
    assert!(read_modifier(SHOW).is_err());
    assert!(read_fixture("not xml").is_err());
}
