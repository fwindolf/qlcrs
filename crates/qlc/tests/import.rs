use std::collections::BTreeMap;
use std::num::NonZeroU16;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use qlcrs_core::*;
use qlcrs_qlc::*;

const SHOW: &str = include_str!("show.qxw");
const CURVE: &str = r#"<ChannelModifier><Name>Half</Name>
    <Handler Original="0" Modified="0"/><Handler Original="255" Modified="127"/></ChannelModifier>"#;

const TEMPLATE: &str =
    "<MidiTemplate><Name>Pad mode</Name><InitMessage>F0 47 F7</InitMessage></MidiTemplate>";

const SCRIPT: &str = "algo.name = \"Test pattern\";\n";

fn library() -> Library {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/fixtures");
    let (mut library, failed) = Library::read_folder(&folder).unwrap();
    assert!(failed.is_empty(), "{failed:?}");
    library.add_modifier(read_modifier(CURVE).unwrap());
    library.add_script(SCRIPT);
    let (name, message) = read_midi_template(TEMPLATE).unwrap();
    library.add_midi_template(name, message);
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

    let scene = &show.functions[&FunctionId(3)];
    assert_eq!(
        (scene.name.as_str(), scene.speed.fade_in, scene.speed.fade_out),
        ("Warm", 500, 1000)
    );
    let values: Vec<_> =
        scene.scene().unwrap().values[&FixtureId(0)].iter().map(|(c, v)| (*c, *v)).collect();
    assert_eq!(values, [(0, 255), (1, 0), (4, 200)], "0 is kept, and channel 9 does not exist");
}

#[test]
fn reads_chasers() {
    let show = read_project(SHOW, &library()).unwrap().show;
    let function = &show.functions[&FunctionId(6)];
    let FunctionKind::Chaser(chaser) = &function.kind else { panic!("not a chaser") };
    assert_eq!(function.speed, Speed { fade_in: 100, fade_out: 0, duration: 900 });
    assert_eq!(function.tempo, Tempo::Beats);
    let bpm = NonZeroU16::new(97).unwrap();
    assert_eq!(show.beats, Beats { source: BeatSource::Internal, bpm });
    let timing = Timing {
        order: RunOrder::PingPong,
        backward: true,
        fade_in: SpeedSource::Common,
        fade_out: SpeedSource::Function,
        duration: SpeedSource::Step,
    };
    assert_eq!(chaser.timing, timing);
    let durations: Vec<_> = chaser.steps.iter().map(|step| step.speed.duration).collect();
    assert_eq!(durations, [250, FOREVER], "the step with a missing function is gone");
    assert_eq!(chaser.steps[1].note, "wait");
}

#[test]
fn reads_matrices() {
    let show = read_project(SHOW, &library()).unwrap().show;
    let head = |x, y, head| GroupHead { x, y, fixture: FixtureId(0), head };
    let group = FixtureGroup {
        name: "Front".into(),
        width: 3,
        height: 2,
        heads: vec![head(2, 0, 1), head(0, 1, 0)],
    };
    assert_eq!(show.groups, [(GroupId(4), group)].into(), "without the missing fixture");
    assert_eq!(show.scripts, [("Test pattern".to_owned(), SCRIPT.into())].into());

    let function = &show.functions[&FunctionId(20)];
    let matrix = Matrix {
        group: Some(GroupId(4)),
        pattern: PatternRef::Script("Test pattern".into()),
        properties: [("orientation".into(), "Vertical".into())].into(),
        colours: vec![Some(0xff_0000), None, Some(0xff)],
        drives: MatrixDrives::Dimmer,
        order: RunOrder::Once,
        backward: true,
    };
    assert_eq!(function.kind, FunctionKind::Matrix(matrix));
    assert_eq!(function.blend, Blend::Mask);
    assert_eq!(function.speed, Speed { fade_in: 10, fade_out: 20, duration: 300 });
}

#[test]
fn reads_palettes_and_their_scenes() {
    let show = read_project(SHOW, &library()).unwrap().show;
    let looks: Vec<_> = show.palettes.values().map(|palette| palette.look.clone()).collect();
    let expected = [
        Look::Dimmer(127),
        Look::Colour { rgb: 0xff_8000, white_amber_uv: Some(0x10_2030) },
        Look::Position { pan: Some(180), tilt: Some(-20) },
        Look::Shutter { preset: "StrobeSlowToFast".into(), percent: 50 },
    ];
    assert_eq!(looks, expected);
    let scene = show.functions[&FunctionId(23)].scene().unwrap();
    assert_eq!(scene.palettes, [PaletteId(2), PaletteId(1)], "in the order of the file");
    assert_eq!(scene.palette_fixtures, [FixtureId(0), FixtureId(1)]);
    assert_eq!(scene.palette_groups, [GroupId(4)]);
    let scene = show.functions[&FunctionId(3)].scene().unwrap();
    assert!(scene.palette_fixtures.is_empty(), "only scenes with palettes need them");
}

#[test]
fn reads_sequences_that_come_before_their_scene() {
    let show = read_project(SHOW, &library()).unwrap().show;
    let FunctionKind::Sequence(sequence) = &show.functions[&FunctionId(9)].kind else {
        panic!("not a sequence")
    };
    assert_eq!(sequence.scene, FunctionId(10));
    let channels = |step: usize| {
        let values = &sequence.steps[step].values[&FixtureId(0)];
        values.iter().map(|(&channel, &value)| (channel, value)).collect::<Vec<_>>()
    };
    assert_eq!(channels(0), [(0, 7), (1, 8)]);
    assert_eq!(channels(1), [(0, 1), (1, 9)], "the scene fills in what the step leaves out");
}

#[test]
fn reads_effects() {
    let show = read_project(SHOW, &library()).unwrap().show;
    let function = &show.functions[&FunctionId(11)];
    assert_eq!(function.speed.duration, 3000);
    let entry = |drives, backward, start_offset| EfxFixture {
        fixture: FixtureId(0),
        head: 0,
        drives,
        backward,
        start_offset,
    };
    let expected = Efx {
        shape: Shape::Lissajous,
        width: 127,
        height: 60,
        rotation: 45,
        x: Axis { offset: 100, frequency: 3, phase: 180 },
        y: Axis { offset: 127, frequency: 3, phase: 0 },
        start_offset: 10,
        order: RunOrder::Once,
        backward: false,
        spread: Spread::Serial,
        relative: true,
        dimmer_follows: false,
        // The fixture cannot move, so its first entry falls back to the dimmer.
        fixtures: vec![entry(Drives::Colour, false, 0), entry(Drives::Dimmer, true, 90)],
    };
    assert_eq!(function.kind, FunctionKind::Efx(expected));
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
    let left_out = |id, name: &str| Skipped::Function {
        id: FunctionId(id),
        name: name.into(),
        uses: "Show".into(),
    };
    let expected = [
        Skipped::UnknownModifier { fixture: "Dimmers".into(), modifier: "Not installed".into() },
        Skipped::UnknownFixtureType { fixture: "Laser".into(), def: DefKey("Acme/Laser".into()) },
        Skipped::Overlapping { fixture: "On top".into() },
        Skipped::UnknownMidiTemplate { template: "Not installed".into() },
        Skipped::Function { id: FunctionId(4), name: "Old".into(), uses: "Bus".into() },
        left_out(7, "All"),
        left_out(8, "Moving"),
        Skipped::UnknownScript {
            id: FunctionId(21),
            name: "Missing".into(),
            script: "Not installed".into(),
        },
        Skipped::Function {
            id: FunctionId(22),
            name: "Letters".into(),
            uses: "text matrix".into(),
        },
        Skipped::Function {
            id: FunctionId(24),
            name: "Zoomed".into(),
            uses: "zoom palette".into(),
        },
        Skipped::Values { id: FunctionId(3), name: "Warm".into(), count: 2 },
        Skipped::Values { id: FunctionId(11), name: "Sweep".into(), count: 1 },
        unsupported("Function/Show", 1),
        unsupported("Palette/Dimmer", 1),
        unsupported("Palette/Zoom", 1),
        unsupported("VirtualConsole", 1),
    ];
    assert_eq!(import.skipped, expected);
}

#[test]
fn controllers_keep_their_template() {
    let show = read_project(SHOW, &library()).unwrap().show;
    let device = |line| DeviceRef { id: Some("Pad".into()), name: None, line: Some(line) };
    let stage = &show.universes[&1];
    assert_eq!(stage.input.as_ref().unwrap().device, device(2));
    assert_eq!(stage.profile.as_deref(), Some("Test Pad"));
    let feedback = stage.feedback.as_ref().unwrap();
    assert_eq!(feedback.device, device(3));
    assert_eq!(show.midi_templates[&feedback.options["initmessage"]], [0xf0, 0x47, 0xf7]);
    assert_eq!((&show.universes[&2].input, &show.universes[&2].profile), (&None, &None));
}

#[test]
fn outputs_keep_the_device_and_its_settings() {
    let show = read_project(SHOW, &library()).unwrap().show;
    let option = |name: &str, value: &str| (name.to_owned(), value.to_owned());
    let art_net = |id: Option<&str>, line| Patch {
        adapter: "ArtNet".into(),
        device: DeviceRef { id: id.map(Into::into), name: None, line: Some(line) },
        options: BTreeMap::new(),
    };
    let stage = Patch {
        options: BTreeMap::from([
            option("outputIP", "192.0.2.9"),
            option("outputUni", "3"),
            option("transmitMode", "Partial"),
        ]),
        ..art_net(Some("192.0.2.7"), 4)
    };
    assert_eq!(
        (show.universes[&1].name.as_str(), &show.universes[&1].outputs),
        ("Stage", &vec![stage])
    );
    assert_eq!(show.universes[&2].outputs, [art_net(None, 5)]);
}

#[test]
fn an_imported_scene_plays_through_its_curve() {
    let show = read_project(SHOW, &library()).unwrap().show;
    let mut playback = Playback::default();
    playback.set_plan(Arc::new(Plan::new(&show)));
    playback.act(LiveAction::Start(FunctionId(3)));
    let frame = playback.tick(Duration::from_millis(500))[1];
    assert_eq!(frame[10..15], [255, 0, 0, 0, 99]);
}

#[test]
fn rejects_files_of_another_kind() {
    assert!(read_project(CURVE, &library()).is_err());
    assert!(read_modifier(SHOW).is_err());
    assert!(read_fixture("not xml").is_err());
}
