//! The plan of the stage: read, edited and written.

use qlcrs_core::*;
use qlcrs_qlc::{Companion, Import, Library, Skipped, read_project, read_project_with};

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
    assert_eq!(told, ["stage: 1 places of fixtures that do not exist"]);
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
        let lines = file.lines().filter(|line| !line.contains(r#"<FxItem ID="0""#));
        // What QLCrs keeps for itself comes behind it.
        lines.take_while(|line| *line != "</Workspace>").map(Into::into).collect()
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
    assert_eq!(back.skipped, []);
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
    let other = read(&other);
    assert_eq!(other.show.places[&FixtureId(0)][0].position[2], 0.0);
    let what = "parts of the place of L0 on the stage".to_owned();
    assert!(other.skipped.contains(&Skipped::ChangedInQlc { what: what.clone() }));
    assert_eq!(companion.unknown_to_qlc(false), [what]);
    assert_eq!(companion.unknown_to_qlc(true), [""; 0]);
}

#[test]
fn a_selection_group_loses_what_is_another_fixture_now() {
    let import = read("");
    let group = |fixtures: &[u32]| SelectionGroup {
        name: "Odd".into(),
        fixtures: fixtures.iter().copied().map(FixtureId).collect(),
    };
    let show = edit(&import.show, Command::SetSelectionGroups(vec![group(&[0, 1])]));
    let companion = import.original.companion(&show);
    let what = "parts of the selection group Odd".to_owned();
    assert_eq!(companion.unknown_to_qlc(false), ["the selection group Odd"]);
    let file = import.original.write(&show);
    let read = |file: &str| read_project_with(file, &Library::default(), &companion).unwrap();
    let renamed = file.replace("<Name>L0</Name>", "<Name>New</Name>");
    for file in [&file, &renamed] {
        let back = read(file);
        assert_eq!((back.show.selection_groups, back.skipped), (vec![group(&[0, 1])], vec![]));
    }
    let other = read(&renamed.replacen("<Model>Generic</Model>", "<Model>Other</Model>", 1));
    assert_eq!(other.show.selection_groups, [group(&[1])]);
    assert!(other.skipped.contains(&Skipped::ChangedInQlc { what }));

    // Somebody deleted it.
    let (start, end) = (file.find("<Fixture>").unwrap(), file.find("</Fixture>").unwrap());
    let without = format!("{}{}", &file[..start], &file[end + "</Fixture>".len()..]);
    assert_eq!(read(&without).show.selection_groups, [group(&[1])]);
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

/// Every setting that QLC+ 4 writes, with pictures for two functions, one of which is gone.
const SETTINGS: &str = r#"<Function ID="4" Type="Collection" Name="Walk in"/>
    <Monitor DisplayMode="1" ShowLabels="1"><Font>Mono,20,-1,5,75,0,0,0,0,0</Font>
    <ChannelStyle>1</ChannelStyle><ValueStyle>1</ValueStyle>
    <BackgroundItem ID="4">door.png</BackgroundItem><BackgroundItem ID="5">gone.png</BackgroundItem>
    <Grid Width="5" Height="3" Depth="5" Units="0"/></Monitor>"#;

fn settings() -> Monitor {
    Monitor {
        shows_stage: true,
        shows_names: true,
        counts_in_fixture: true,
        is_in_percent: true,
        font: Some("Mono,20,-1,5,75,0,0,0,0,0".into()),
        backdrop: Backdrop::OfFunctions([(FunctionId(4), "door.png".into())].into()),
    }
}

#[test]
fn reads_how_values_and_the_stage_are_shown() {
    let import = read(SETTINGS);
    assert_eq!(import.show.monitor, settings());
    let told: Vec<_> = import.skipped.iter().map(ToString::to_string).collect();
    assert_eq!(told, ["stage: 1 pictures of functions that are not in the show"]);
    let none = r#"<Monitor DisplayMode="0" ShowLabels="0"><ChannelStyle>0</ChannelStyle>
        <ValueStyle>0</ValueStyle></Monitor>"#;
    assert_eq!(read(none).show.monitor, Monitor::default());
    assert_eq!(read("").show.monitor, Monitor::default());
    // QLC+ forgets those of functions when it saves this.
    let both = SETTINGS.replace("<Grid", "<Background>hall.png</Background><Grid");
    assert_eq!(read(&both).show.monitor.backdrop, Backdrop::Picture("hall.png".into()));
}

#[test]
fn writes_how_values_and_the_stage_are_shown() {
    let import = read(SETTINGS);
    let untouched = import.original.write(&import.show);
    let change = |change: fn(&mut Monitor)| {
        let mut monitor = settings();
        change(&mut monitor);
        let show = edit(&import.show, Command::SetMonitor(monitor));
        let file = import.original.write(&show);
        assert_eq!(read_project(&file, &Library::default()).unwrap().show, show);
        let known: Vec<_> = untouched.lines().collect();
        let new = file.lines().filter(|line| !known.contains(line));
        new.map(|line| line.trim().to_owned()).collect::<Vec<_>>()
    };
    let monitor = r#"<Monitor DisplayMode="0" ShowLabels="1">"#;
    assert_eq!(change(|monitor| monitor.shows_stage = false), [monitor]);
    let monitor = r#"<Monitor DisplayMode="1" ShowLabels="0">"#;
    assert_eq!(change(|monitor| monitor.shows_names = false), [monitor]);
    let style = "<ChannelStyle>0</ChannelStyle>";
    assert_eq!(change(|monitor| monitor.counts_in_fixture = false), [style]);
    assert_eq!(change(|monitor| monitor.is_in_percent = false), ["<ValueStyle>0</ValueStyle>"]);
    assert_eq!(change(|monitor| monitor.font = Some("Sans,9".into())), ["<Font>Sans,9</Font>"]);
    assert!(change(|monitor| monitor.font = None).is_empty());
    let hall = |monitor: &mut Monitor| monitor.backdrop = Backdrop::Picture("hall.png".into());
    assert_eq!(change(hall), ["<Background>hall.png</Background>"]);
    assert!(change(|monitor| monitor.backdrop = Backdrop::None).is_empty());

    // The picture of a function that is not in the show stays, unless there is one for all.
    let gone = r#"<BackgroundItem ID="5">gone.png</BackgroundItem>"#;
    for (backdrop, is_kept) in [
        (Backdrop::None, true),
        (Backdrop::OfFunctions([(FunctionId(4), "hall.png".into())].into()), true),
        (Backdrop::Picture("hall.png".into()), false),
    ] {
        let show = edit(&import.show, Command::SetMonitor(Monitor { backdrop, ..settings() }));
        let file = import.original.write(&show);
        assert_eq!(file.contains(gone), is_kept, "{file}");
        assert!(!file.contains("door.png"));
    }
    let show = edit(&import.show, Command::RemoveFunction(FunctionId(4)));
    assert!(import.original.write(&show).contains(gone));

    // A project without any gets all of them.
    let bare = read(r#"<Function ID="4" Type="Collection" Name="Walk in"/>"#);
    let show = edit(&bare.show, Command::SetMonitor(settings()));
    let file = bare.original.write(&show);
    assert_eq!(line(&file, "<Monitor"), r#"<Monitor DisplayMode="1" ShowLabels="1">"#);
    assert_eq!(read_project(&file, &Library::default()).unwrap().show, show);
}

#[test]
fn a_picture_follows_a_function_with_another_number() {
    // Number 9 is taken by a function that QLCrs cannot read.
    let import = read(r#"<Function ID="9" Type="Unknown" Name="Old"/>"#);
    let walk_in = Function {
        name: "Walk in".into(),
        kind: FunctionKind::Collection(Vec::new()),
        ..read(SETTINGS).show.functions[&FunctionId(4)].clone()
    };
    let show = edit(&import.show, Command::PutFunction(FunctionId(9), walk_in));
    let backdrop = Backdrop::OfFunctions([(FunctionId(9), "door.png".into())].into());
    let show = edit(&show, Command::SetMonitor(Monitor { backdrop, ..Monitor::default() }));
    let file = import.original.write(&show);
    let back = read_project(&file, &Library::default()).unwrap().show;
    let (&id, _) = back.functions.first_key_value().unwrap();
    assert_ne!(id, FunctionId(9));
    let expected = Backdrop::OfFunctions([(id, "door.png".into())].into());
    assert_eq!(back.monitor.backdrop, expected);
}

#[test]
fn a_project_in_another_folder_keeps_the_lens_of_moving_heads() {
    let import = read(
        r#"<Monitor DisplayMode="0"><LightEmitter Res="moving_head.dae" XPos="0.5" YPos="0.25" ZPos="-1"/>
        </Monitor>"#,
    );
    let mut original = import.original.clone();
    original.leave(std::path::Path::new("/shows"));
    let back = read_project(&original.write(&import.show), &Library::default()).unwrap();
    assert_eq!(back.show.stage.lens, Some([0.5, 0.25, -1.0]));
}

#[test]
fn a_project_in_another_folder_still_finds_its_pictures() {
    let import = read(SETTINGS);
    let mut original = import.original.clone();
    original.leave(std::path::Path::new("/shows"));
    let library = Library::default();
    let companion = original.companion(&import.show);
    let changed =
        |file: &str| original.read_back(&import.show, file, &library, &companion).unwrap().changed;
    let file = original.write(&import.show);
    assert!(file.contains(r#"<BackgroundItem ID="4">/shows/door.png</BackgroundItem>"#), "{file}");
    assert!(changed(&file).is_empty());
    assert_eq!(changed(&file.replace("door", "window")), ["pictures behind the stage"]);
    let style = "<ValueStyle>1</ValueStyle>";
    assert_eq!(changed(&file.replace(style, "")), ["settings of the monitor"]);
}

#[test]
fn what_is_locked_for_agents_stays_locked() {
    // Number 7 is taken by what is left of an old fixture.
    let import = read(PLAN);
    let lamp = Fixture { address: 50, ..import.show.fixtures[&FixtureId(0)].clone() };
    let show = edit(&import.show, Command::PutFixture(FixtureId(7), lamp));
    let folder = Scope::Folder("Hall".into());
    let fixture = |id| Scope::Item(Part::Fixture(id));
    let gone = fixture(FixtureId(99));
    let widget = Widget {
        parent: None,
        page: 0,
        layer: 0,
        caption: "Hall".into(),
        area: Area { x: 10, y: 10, width: 200, height: 100 },
        style: Style::default(),
        kind: WidgetKind::Frame(Frame::default()),
    };
    let frame = Scope::Frame(WidgetId(900));
    let widgets = [(WidgetId(900), widget)].into();
    let spare = SpareConsole { widgets, ..SpareConsole::default() };
    let show = edit(&show, Command::SetSpare(Some(Box::new(spare))));
    let no_frame = Scope::Frame(WidgetId(901));
    let fixtures = [FixtureId(0), FixtureId(7)].into();
    let group = SelectionGroup { name: "Odd".into(), fixtures };
    let show = edit(&show, Command::SetSelectionGroups(vec![group]));
    let locks = [folder.clone(), fixture(FixtureId(7)), gone, frame.clone(), no_frame].into();
    let show = edit(&show, Command::SetLocks(locks));
    let file = import.original.write(&show);
    let companion = Companion::read(&import.original.companion(&show).write()).unwrap();
    let back = read_project_with(&file, &Library::default(), &companion).unwrap().show;
    let (id, _) = back.fixtures.iter().find(|(_, fixture)| fixture.address == 50).unwrap();
    assert_ne!(*id, FixtureId(7));
    assert_eq!(back.locks, [folder, fixture(*id), frame].into());
    assert_eq!(back.selection_groups[0].name, "Odd");
    assert_eq!(back.selection_groups[0].fixtures, [FixtureId(0), *id].into());
}
