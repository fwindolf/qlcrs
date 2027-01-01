//! The plan of the stage: read, edited and written.

use qlcrs_core::*;
use qlcrs_qlc::{Import, Library, read_project, read_project_with};

/// A project with two lamps and this plan.
fn project(monitor: &str) -> String {
    let lamp = |id: u32| {
        format!(
            "<Fixture><Manufacturer>Generic</Manufacturer><Model>Generic</Model><Mode>Generic</Mode>\
             <ID>{id}</ID><Name>L{id}</Name><Universe>0</Universe><Address>{id}</Address>\
             <Channels>1</Channels></Fixture>"
        )
    };
    format!("<Workspace><Engine>{}{}{monitor}</Engine></Workspace>", lamp(0), lamp(1))
}

fn read(monitor: &str) -> Import {
    read_project(&project(monitor), &Library::default()).unwrap()
}

fn edit(show: &Show, command: Command) -> Show {
    let mut history = History::new(show.clone());
    history.apply("Test", "Edit", vec![command]).unwrap();
    history.show().clone()
}

/// The line of the file with this in it.
fn line<'a>(file: &'a str, part: &str) -> &'a str {
    let mut lines = file.lines().filter(|line| line.contains(part));
    let line = lines.next().unwrap_or_else(|| panic!("no {part} in {file}"));
    assert_eq!(lines.next(), None);
    line.trim()
}

const PLAN: &str = r##"<Monitor DisplayMode="1" ShowLabels="0"><Font>Arial,12</Font>
    <Grid Width="8" Height="4" Units="1"/>
    <FxItem ID="0" XPos="1200.5" YPos="300" Rotation="90" GelColor="#ff8000"/>
    <FxItem ID="1" Head="2" Linked="1" Name="Copy" Hidden="True" InvertedPan="True" InvertedTilt="True"
        Locked="True" XPos="1" YPos="2" ZPos="3" XRot="4" YRot="5" ZRot="6" FixedZoom="25"/>
    <FxItem ID="7" XPos="0" YPos="0"/></Monitor>"##;

#[test]
fn reads_what_both_versions_write() {
    let Import { show, skipped, .. } = read(PLAN);
    let stage = StagePlan { size: [8, 4, 4], is_in_feet: true, view: StageView::Flat, lens: None };
    assert_eq!(show.stage, stage, "older files have no depth");
    let old = Place {
        position: [1200.5, 300.0, 0.0],
        rotation: [0.0, 90.0, 0.0],
        gel: Some(0xff8000),
        ..Place::default()
    };
    let new = Place {
        head: 2,
        copy: 1,
        name: "Copy".into(),
        position: [1.0, 2.0, 3.0],
        rotation: [4.0, 5.0, 6.0],
        gel: None,
        zoom: Some(25),
        is_hidden: true,
        is_pan_inverted: true,
        is_tilt_inverted: true,
        is_locked: true,
    };
    assert_eq!(
        show.places,
        [(FixtureId(0), vec![old]), (FixtureId(1), vec![Place::default(), new])].into()
    );
    let told: Vec<_> = skipped.iter().map(ToString::to_string).collect();
    assert_eq!(
        told,
        ["stage: 1 places of fixtures that do not exist", "not supported yet: Monitor (1)"]
    );
}

#[test]
fn strange_values_do_no_harm() {
    let places = r#"<Monitor DisplayMode="1"><Grid POV="99" Width="0" Height="3" Depth="5000"/><FxItem XPos="1"/>
        <FxItem ID="0" XPos="1e99" YPos="NaN" GelColor="none"/><FxItem ID="0" Linked="0" Name="Copy" XPos="5" YPos="6"/></Monitor>"#;
    let show = read(places).show;
    assert_eq!(show.stage, StagePlan { size: [1, 3, 1000], ..StagePlan::default() });
    // The last of the same place counts, as in QLC+.
    let last = Place { position: [5.0, 6.0, 0.0], ..Place::default() };
    assert_eq!(show.places, [(FixtureId(0), vec![last])].into());
}

#[test]
fn only_the_edited_place_changes_in_the_file() {
    // Like QLC+, an edit adds the fixture itself where only its head has a place.
    let both = r#"<FxItem ID="1" XPos="0" YPos="0"/><FxItem ID="7""#;
    let import = read(&PLAN.replace(r#"<FxItem ID="7""#, both));
    let untouched = import.original.write(&import.show);
    let mut places = import.show.places[&FixtureId(0)].clone();
    places[0].position[0] = 7.25;
    places[0].rotation[2] = 45.0;
    places[0].gel = None;
    let show = edit(&import.show, Command::PutPlaces(FixtureId(0), places));
    let file = import.original.write(&show);
    // `Rotation` would hide the others from QLC+.
    let expected = r#"<FxItem ID="0" XPos="7.25" YPos="300" ZPos="0" YRot="90" ZRot="45"/>"#;
    assert_eq!(line(&file, r#"<FxItem ID="0""#), expected);
    let others = |file: &str| -> Vec<String> {
        file.lines().filter(|line| !line.contains(r#"<FxItem ID="0""#)).map(Into::into).collect()
    };
    assert_eq!(others(&file), others(&untouched));
    assert_eq!(read_project(&file, &Library::default()).unwrap().show, show);

    let show = edit(&show, Command::PutPlaces(FixtureId(0), Vec::new()));
    assert!(!import.original.write(&show).contains(r#"<FxItem ID="0""#));
}

#[test]
fn a_project_without_a_plan_gets_one() {
    let import = read("");
    let places = vec![Place::default(), Place { head: 1, ..Place::default() }];
    let show = edit(&import.show, Command::PutPlaces(FixtureId(1), places));
    let stage =
        StagePlan { size: [10, 4, 6], is_in_feet: false, view: StageView::Front, lens: None };
    let show = edit(&show, Command::SetStagePlan(stage));
    let file = import.original.write(&show);
    // QLC+ ignores a plan without this.
    assert_eq!(line(&file, "<Monitor"), r#"<Monitor DisplayMode="0">"#);
    let grid = r#"<Grid Width="10" Height="4" Depth="6" Units="0" POV="2"/>"#;
    assert_eq!(line(&file, "<Grid"), grid);
    assert_eq!(read_project(&file, &Library::default()).unwrap().show, show);
}

/// What 4.14.3 makes of the file: it has only what its plan shows.
fn saved_by_qlc4(file: &str) -> String {
    let place = line(file, "<FxItem");
    file.replace(place, r#"<FxItem ID="0" XPos="100" YPos="250" Rotation="20"/>"#)
}

#[test]
fn what_qlc4_forgets_comes_back() {
    let import = read("");
    let place = Place {
        position: [100.0, 200.0, 3500.0],
        rotation: [10.0, 20.0, 30.0],
        zoom: Some(12),
        is_locked: true,
        ..Place::default()
    };
    let show = edit(&import.show, Command::PutPlaces(FixtureId(0), vec![place.clone()]));
    let companion = import.original.companion(&show);
    // Somebody moved the lamp in QLC+ 4.
    let file = saved_by_qlc4(&import.original.write(&show));
    let read = |file: &str| read_project_with(file, &Library::default(), &companion).unwrap();
    let back = read(&file);
    let moved = Place { position: [100.0, 250.0, 3500.0], ..place };
    assert_eq!(back.show.places[&FixtureId(0)], [moved]);
    // The next file has it again.
    let next = back.original.write(&back.show);
    assert!(line(&next, "<FxItem").contains(r#"ZPos="3500""#), "{next}");

    // Version 5 writes all three, so there it was changed on purpose.
    let lowered = next.replace("3500", "0").replace(r#" Locked="True""#, "");
    let place = &read(&lowered).show.places[&FixtureId(0)][0];
    assert_eq!((place.position[2], place.is_locked), (0.0, false));

    // QLC+ did not know the type, or somebody renamed the lamp.
    let retyped = file.replacen("<Model>Generic</Model>", "<Model>Other</Model>", 1);
    let renamed = file.replace("<Name>L0</Name>", "<Name>New</Name>");
    for file in [&retyped, &renamed] {
        assert_eq!(read(file).show.places[&FixtureId(0)][0].position[2], 3500.0);
    }
    // The number belongs to another fixture now.
    let other = retyped.replace("<Name>L0</Name>", "<Name>New</Name>");
    assert_eq!(read(&other).show.places[&FixtureId(0)][0].position[2], 0.0);
}

#[test]
fn a_fixture_with_another_number_in_the_file_keeps_its_place() {
    // Number 7 is taken by what is left of an old fixture.
    let import = read(PLAN);
    let lamp = Fixture { address: 50, ..import.show.fixtures[&FixtureId(0)].clone() };
    let show = edit(&import.show, Command::PutFixture(FixtureId(7), lamp));
    let place = Place { position: [1.0, 2.0, 3.0], ..Place::default() };
    let show = edit(&show, Command::PutPlaces(FixtureId(7), vec![place.clone()]));
    let file = import.original.write(&show);
    let companion = import.original.companion(&show);
    let library = Library::default();
    let read = import.original.read_back(&show, &file, &library, &companion).unwrap();
    assert_eq!((read.changed, read.is_renumbered), (vec![], true));
    let without = file.replace(r#" ZPos="3" "#, " ").replace(r#" ZPos="3"/>"#, "/>");
    let back = read_project_with(&without, &library, &companion).unwrap().show;
    let (id, _) = back.fixtures.iter().find(|(_, fixture)| fixture.address == 50).unwrap();
    assert_eq!(back.places[id], [place]);
}

/// Every value is written where QLC+ looks for it.
#[test]
fn writes_everything_like_qlc() {
    let import = read("");
    let copy = Place {
        head: 2,
        copy: 1,
        name: "Copy".into(),
        position: [1.5, -2.0, 3.0],
        rotation: [4.0, 5.0, 6.0],
        gel: Some(0x00ff80),
        zoom: Some(25),
        is_hidden: true,
        is_pan_inverted: true,
        is_tilt_inverted: false,
        is_locked: true,
    };
    let places = vec![Place { is_tilt_inverted: true, ..Place::default() }, copy];
    let show = edit(&import.show, Command::PutPlaces(FixtureId(1), places));
    let file = import.original.write(&show);
    assert_eq!(
        line(&file, "Linked"),
        "<FxItem ID=\"1\" Head=\"2\" Linked=\"1\" Name=\"Copy\" Hidden=\"True\" InvertedPan=\"True\" \
         Locked=\"True\" XPos=\"1.5\" YPos=\"-2\" ZPos=\"3\" XRot=\"4\" YRot=\"5\" ZRot=\"6\" \
         GelColor=\"#00ff80\" FixedZoom=\"25\"/>"
    );
    let first = r#"<FxItem ID="1" InvertedTilt="True" XPos="0" YPos="0" ZPos="0"/>"#;
    assert_eq!(line(&file, "InvertedTilt"), first);
    assert_eq!(read_project(&file, &Library::default()).unwrap().show, show);

    use StageView::*;
    for (view, is_in_feet, expected) in [
        (Flat, true, r#"Units="1"/>"#),
        (Top, false, r#"Units="0" POV="1"/>"#),
        (Front, true, r#"Units="1" POV="2"/>"#),
        (Right, false, r#"Units="0" POV="3"/>"#),
        (Left, false, r#"Units="0" POV="4"/>"#),
    ] {
        let plan = StagePlan { size: [6, 7, 8], view, is_in_feet, lens: None };
        let show = edit(&import.show, Command::SetStagePlan(plan));
        let file = import.original.write(&show);
        let expected = format!(r#"<Grid Width="6" Height="7" Depth="8" {expected}"#);
        assert_eq!(line(&file, "<Grid"), expected);
        assert_eq!(read_project(&file, &Library::default()).unwrap().show, show);
    }
}

#[test]
fn an_edit_does_not_bring_back_what_an_older_rotation_hid() {
    let import = read(
        r#"<Monitor DisplayMode="1"><FxItem ID="0" XPos="1" YPos="2" Rotation="90" XRot="45"/></Monitor>"#,
    );
    let mut places = import.show.places[&FixtureId(0)].clone();
    places[0].position[0] = 9.0;
    let show = edit(&import.show, Command::PutPlaces(FixtureId(0), places));
    let file = import.original.write(&show);
    assert_eq!(read_project(&file, &Library::default()).unwrap().show, show);
}

#[test]
fn tells_which_places_are_not_the_same_in_the_file() {
    let import = read(PLAN);
    let library = Library::default();
    let companion = import.original.companion(&import.show);
    let changed = |file: &str| {
        let read = import.original.read_back(&import.show, file, &library, &companion);
        read.unwrap().changed
    };
    let file = import.original.write(&import.show);
    assert!(changed(&file).is_empty());
    assert_eq!(changed(&file.replace("1200.5", "7")), ["place of L0 on the stage"]);
    assert_eq!(changed(&file.replace("Width=\"8\"", "")), ["size of the stage"]);
    let more = file.replace("<FxItem ID=\"7\"", "<FxItem ID=\"0\" Head=\"1\"");
    assert_eq!(changed(&more), ["place of L0 on the stage"]);
}

#[test]
fn the_lens_of_moving_heads_is_kept_and_changes_alone() {
    let import = read(
        r#"<Monitor DisplayMode="0"><LightEmitter Res="par.dae" XPos="1" YPos="1" ZPos="1"/>
        <LightEmitter Res="moving_head.dae" XPos="0.5" YPos="0.25" ZPos="-1"/>
        <LightEmitter Res="moving_head.dae" Head="1" XPos="2" YPos="2" ZPos="2"/></Monitor>"#,
    );
    assert_eq!(import.show.stage.lens, Some([0.5, 0.25, -1.0]));
    let plan = StagePlan { lens: Some([0.0, 2.5, 0.0]), ..import.show.stage.clone() };
    let show = edit(&import.show, Command::SetStagePlan(plan));
    let file = import.original.write(&show);
    assert_eq!(file.matches("<LightEmitter").count(), 3);
    let lens = r#"<LightEmitter Res="moving_head.dae" XPos="0" YPos="2.5" ZPos="0"/>"#;
    assert_eq!(line(&file, r#"YPos="2.5""#), lens);
    assert_eq!(read_project(&file, &Library::default()).unwrap().show, show);
}
