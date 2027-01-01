//! Fixture definitions, there and back.

use std::path::Path;

use qlcrs_core::*;
use qlcrs_qlc::*;

/// Everything that a definition can have.
const LAMP: &str = r##"<FixtureDefinition>
    <Creator><Name>Q Light Controller Plus</Name><Version>4.14.3</Version><Author>Anna</Author></Creator>
    <Manufacturer>Test</Manufacturer><Model>Lamp &amp; more </Model><Type>Moving Head</Type>
    <Channel Name="Dimmer" Default="7" Preset="IntensityMasterDimmer"/>
    <Channel Name="Zoom" Preset="BeamZoomSmallBig"/>
    <Channel Name="Wheel"><Group Byte="0">Gobo</Group>
        <Capability Min="0" Max="9" Preset="GoboMacro" Res1="Others/open.svg">Open</Capability>
        <Capability Min="10" Max="19" Res="Test/star.png">Star</Capability>
        <Capability Min="20" Max="29" Preset="ColorDoubleMacro" Res1="#ff0000" Res2="#00ff80">Two</Capability>
        <Capability Min="30" Max="39" Color="#0000ff">Blue</Capability>
        <Capability Min="40" Max="49" Preset="StrobeFreqRange" Res1="0.5" Res2="20">Strobe</Capability>
        <Capability Min="50" Max="255" Preset="Alias">Other
            <Alias Mode="Big" Channel="Dimmer" With="Zoom"/></Capability></Channel>
    <Mode Name="Small"><Channel Number="0">Dimmer</Channel></Mode>
    <Mode Name="Big"><Physical><Focus Type="Head" PanMax="630" TiltMax="230"/></Physical>
        <Channel Number="0">Zoom</Channel><Channel Number="1" ActsOn="0">Dimmer</Channel>
        <Head><Channel>0</Channel></Head><Head><Channel>1</Channel></Head></Mode>
    <Physical><Bulb Type="LED" Lumens="900" ColourTemperature="6500"/>
        <Dimensions Weight="12.75" Width="300" Height="400" Depth="200"/>
        <Lens Name="PC" DegreesMin="4.5" DegreesMax="50"/><Focus Type="Head" PanMax="540" TiltMax="270"/>
        <Layout Width="2" Height="3"/><Technical PowerConsumption="250" DmxConnector="5-pin"/></Physical>
</FixtureDefinition>"##;

#[test]
fn reads_what_the_device_is_like() {
    let def = read_fixture(LAMP).unwrap();
    let physical = Physical {
        bulb: "LED".into(),
        lumens: 900,
        colour_temperature: 6500,
        weight_kg: 12.75,
        width_mm: 300,
        height_mm: 400,
        depth_mm: 200,
        lens: "PC".into(),
        beam_degrees: (4.5, 50.0),
        movement: "Head".into(),
        pan_degrees: 540,
        tilt_degrees: 270,
        layout: Some((2, 3)),
        watts: 250,
        connector: "5-pin".into(),
    };
    assert_eq!(def.physical("Small"), &physical);
    assert_eq!(def.physical("Big").pan_degrees, 630, "a mode can have its own");
    assert_eq!((def.model.as_str(), def.author.as_str()), ("Lamp & more ", "Anna"));
    assert_eq!(def.mode("Big").unwrap().acts_on, [(1, 0)].into());
    assert_eq!(def.channels[1].preset, "BeamZoomSmallBig");
}

#[test]
fn reads_what_the_ranges_show() {
    let def = read_fixture(LAMP).unwrap();
    let ranges = &def.channels[2].capabilities;
    let shows: Vec<_> = ranges.iter().map(|it| (it.preset.as_str(), it.shows.clone())).collect();
    let picture = |path: &str| Some(Shows::Picture(path.into()));
    let expected = [
        ("GoboMacro", picture("Others/open.svg")),
        ("GoboMacro", picture("Test/star.png")),
        ("ColorDoubleMacro", Some(Shows::Colour(0xff0000, Some(0x00ff80)))),
        ("ColorMacro", Some(Shows::Colour(0x0000ff, None))),
        ("StrobeFreqRange", Some(Shows::Value(0.5, Some(20.0)))),
        ("Alias", None),
    ];
    assert_eq!(shows, expected);
    let alias = Alias { mode: "Big".into(), channel: "Dimmer".into(), becomes: "Zoom".into() };
    assert_eq!(ranges[5].aliases, [alias]);
}

#[test]
fn a_written_definition_is_the_same() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/fixtures");
    let (library, failed) = Library::read_folder(&folder).unwrap();
    assert!(failed.is_empty(), "{failed:?}");
    let lamp = read_fixture(LAMP).unwrap();
    let definitions = library.definitions().map(|def| FixtureDef::clone(def)).chain([lamp]);
    for def in definitions {
        assert_eq!(read_fixture(&write_fixture(&def)).as_ref(), Ok(&def), "{}", def.model);
    }
}

#[test]
fn a_channel_that_differs_from_its_preset_keeps_that() {
    let mut def = read_fixture(LAMP).unwrap();
    def.channels[0].group = ChannelGroup::Shutter;
    assert_eq!(read_fixture(&write_fixture(&def)).as_ref(), Ok(&def));
}

#[test]
fn what_is_not_known_is_as_in_qlc() {
    let file = |physical: &str| {
        format!(
            r#"<FixtureDefinition><Manufacturer>Test</Manufacturer><Model>Old</Model>{physical}</FixtureDefinition>"#
        )
    };
    let usual = Physical::default();
    let names = (usual.lens.as_str(), usual.movement.as_str(), usual.connector.as_str());
    assert_eq!(names, ("Other", "Fixed", "5-pin"));
    assert_eq!(read_fixture(&file("")).unwrap().physical, usual);
    let bulb = file(r#"<Physical><Bulb Type="LED"/></Physical>"#);
    let expected = Physical { bulb: "LED".into(), ..Physical::default() };
    assert_eq!(read_fixture(&bulb).unwrap().physical, expected);
}

#[test]
fn old_and_strange_ranges() {
    let shows = |attributes: &str| {
        let file = format!(
            r#"<FixtureDefinition><Manufacturer>Test</Manufacturer><Model>Old</Model><Channel Name="A">
            <Capability Min="0" Max="9" {attributes}>A</Capability></Channel></FixtureDefinition>"#
        );
        let range = read_fixture(&file).unwrap().channels.remove(0).capabilities.remove(0);
        (range.preset, range.shows)
    };
    let picture = |path: &str| Some(Shows::Picture(path.into()));
    for path in ["/home/a.png", "C:/a.png"] {
        let expected = ("GenericPicture".into(), picture(path));
        assert_eq!(shows(&format!(r#"Res="{path}""#)), expected);
    }
    let red = Some(Shows::Colour(0xff8800, None));
    assert_eq!(shows(r##"Color="#f80""##), ("ColorMacro".into(), red));
    // JSON has no infinity, so clients could not read the show.
    let huge = Some(Shows::Value(0.0, None));
    assert_eq!(shows(r#"Preset="StrobeFrequency" Res1="1e39""#), ("StrobeFrequency".into(), huge));
}

#[test]
fn a_model_whose_name_ends_with_a_space_is_found_and_saved() {
    let mut library = Library::default();
    library.add(read_fixture(LAMP).unwrap());
    for (model, is_known) in [("Lamp &amp; more ", true), ("Unknown ", false)] {
        let file = format!(
            r#"<Workspace><Creator><Version>4.14.3</Version></Creator><Engine><Fixture>
            <Manufacturer>Test</Manufacturer><Model>{model}</Model><Mode>Small</Mode><ID>0</ID><Name>A</Name>
            <Universe>0</Universe><Address>0</Address><Channels>1</Channels></Fixture></Engine></Workspace>"#
        );
        let import = read_project(&file, &library).unwrap();
        let mut show = import.show.clone();
        let fixture = show.fixtures.get_mut(&FixtureId(0)).unwrap();
        assert_eq!(fixture.def == DefKey("Test/Lamp & more ".into()), is_known, "{model}");
        fixture.address = 5;
        let kept = format!("<Model>{model}</Model>");
        assert!(import.original.write(&show).contains(&kept), "{model}");
        // Without the original, nobody knows the name of an unknown one any more.
        if is_known {
            assert!(Original::default().write(&show).contains(&kept));
        }
    }
}

#[test]
fn unusual_files_stay_the_same_when_they_are_written() {
    let file = r#"<FixtureDefinition><Manufacturer>Test</Manufacturer><Model>Odd</Model>
        <Channel Name="A" Preset="IntensityRed"><Group Byte="0">Intensity</Group><Colour>Generic</Colour></Channel>
        <Channel Name="B"/>
        <Mode Name="M"><Channel Number="0">Missing</Channel><Channel Number="1">A</Channel>
        <Channel Number="2" ActsOn="0">B</Channel></Mode></FixtureDefinition>"#;
    let def = read_fixture(file).unwrap();
    assert_eq!((def.channels[0].colour, def.modes[0].acts_on.len()), (None, 1));
    assert_eq!(read_fixture(&write_fixture(&def)).unwrap(), def);
}

#[test]
fn what_the_user_adds_counts_as_in_qlc() {
    let folder = std::env::temp_dir().join(format!("qlcrs-own-library-{}", std::process::id()));
    let put = |path: String, content: String| {
        let path = folder.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    };
    let [fixtures, curves] = match cfg!(any(windows, target_os = "macos")) {
        true => ["Fixtures", "ModifiersTemplates"],
        false => ["fixtures", "modifierstemplates"],
    };
    let mut lamp = read_fixture(LAMP).unwrap();
    let mut library = Library::default();
    library.add(lamp.clone());
    let curve = |name: &str, end| Modifier { name: name.into(), points: vec![(0, 0), (255, end)] };
    library.add_modifier(curve("Linear", 255));
    lamp.author = "Me".into();
    put(format!("{fixtures}/lamp.qxf"), write_fixture(&lamp));
    put(format!("{curves}/a.qxmt"), write_modifier(&curve("Linear", 1)));
    put(format!("{curves}/b.qxmt"), write_modifier(&curve("A/B", 2)));
    put(format!("{curves}/c.qxmt"), "no curve".into());
    let failed = library.read_own_of_qlc(&folder);
    assert_eq!(failed.len(), 1, "{failed:?}");
    assert_eq!(library.get(&DefKey::of(&lamp)).unwrap().author, "Me", "own types win");
    assert_eq!(**library.modifier("Linear").unwrap(), curve("Linear", 255), "own curves do not");
    assert_eq!(**library.modifier("A/B").unwrap(), curve("A/B", 2));
    assert!(library.own_modifiers().eq(["A/B"]) && !library.can_change_modifier("Linear"));

    // The same in the folder of QLCrs, which goes before that of QLC+.
    assert_eq!(library.file_of_modifier("A/B"), None);
    let below = folder.join("qlcrs");
    put(format!("qlcrs/{curves}/b.qxmt"), write_modifier(&curve("A/B", 3)));
    put(format!("qlcrs/{curves}/d.qxmt"), write_modifier(&curve("Linear", 3)));
    assert_eq!(library.keep_own_in(below.clone()), []);
    assert_eq!(**library.modifier("Linear").unwrap(), curve("Linear", 255));
    assert_eq!(**library.modifier("A/B").unwrap(), curve("A/B", 3));
    assert!(library.qlc_has(&curve("A/B", 2)) && !library.qlc_has(&curve("A/B", 3)));
    // A new one never replaces the file of another one, or leaves the folder.
    let file = |name| library.file_of_modifier(name).unwrap();
    let below = below.join(curves);
    assert_eq!(file("A/B"), below.join("b.qxmt"));
    assert_eq!(file("b"), below.join("b 2.qxmt"));
    // Without a name in front of it, ".qxmt" would be no extension, and nobody would read the file.
    assert_eq!(file("..."), below.join("_.qxmt"));
    assert_eq!(file("../C:x"), below.join("_C_x.qxmt"));
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_mode_whose_name_ends_with_a_space_is_found() {
    let mut library = Library::default();
    library.add(read_fixture(&LAMP.replace("\"Small\"", "\"Small \"")).unwrap());
    let file = r#"<Workspace><Engine><Fixture><Manufacturer>Test</Manufacturer>
        <Model>Lamp &amp; more </Model><Mode>Small </Mode><ID>0</ID><Name>A</Name>
        <Universe>0</Universe><Address>0</Address><Channels>1</Channels></Fixture></Engine></Workspace>"#;
    let import = read_project(file, &library).unwrap();
    assert_eq!(import.skipped, []);
    assert_eq!(import.show.fixtures[&FixtureId(0)].mode, "Small ");
}

#[test]
fn edges_of_ranges_outside_of_dmx_move_to_the_nearest_value() {
    // `CLAMP(str.toInt(), 0, UCHAR_MAX)` in QLC+.
    for (edge, value) in [("-5", 0), ("0", 0), ("255", 255), ("256", 255), ("300", 255), ("x", 0)] {
        let file = LAMP.replace(r#"Min="50" Max="255""#, &format!(r#"Min="{edge}" Max="{edge}""#));
        let range = read_fixture(&file).unwrap().channels.remove(2).capabilities.pop().unwrap();
        assert_eq!((range.min, range.max), (value, value), "{edge}");
    }
}
