use std::collections::BTreeMap;

use std::sync::Arc;
use std::time::Duration;

use qlcrs_core::*;
use qlcrs_qlc::*;

mod common;

use common::{CURVE, SCRIPT, SHOW, library};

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
    assert_eq!((scene.folder.as_str(), scene.hidden), ("Big Left", true));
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
    let bpm = Bpm::whole(97).unwrap();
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
        followed: BTreeMap::new(),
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
        Look::Zoom(30.0),
        Look::Dimmer(0),
        Look::Colour { rgb: 0xff_0000, white_amber_uv: None },
        Look::Target([2.5, 1.75, -3.0]),
    ];
    assert_eq!(looks, expected);
    let linear = Fan {
        shape: FanShape::Linear,
        axis: FanAxis::X,
        order: FanOrder::Ascending,
        amount: 100,
        to: 255,
    };
    let sine = Fan {
        shape: FanShape::Sine,
        axis: FanAxis::Z,
        order: FanOrder::Centred,
        amount: 50,
        to: 0xff,
    };
    let fans: Vec<_> = show.palettes.values().filter_map(|palette| palette.fan).collect();
    assert_eq!(fans, [linear, sine]);
    let scene = show.functions[&FunctionId(23)].scene().unwrap();
    assert_eq!(scene.palettes, [PaletteId(2), PaletteId(1)], "in the order of the file");
    assert_eq!(scene.palette_fixtures, [FixtureId(0), FixtureId(1)]);
    assert_eq!(scene.palette_groups, [GroupId(4)]);
    let scene = show.functions[&FunctionId(24)].scene().unwrap();
    assert_eq!(scene.palettes, [PaletteId(1)], "the one for a gobo does nothing in QLC+");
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
fn names_fixtures_that_do_not_fit() {
    let name = "<Name>On top</Name>\n   <Universe>0</Universe>\n   <Address>3</Address>";
    for (address, told) in [(510, None), (511, None), (512, Some(513)), (u32::MAX, Some(u32::MAX))]
    {
        let other = name.replace("<Address>3<", &format!("<Address>{address}<"));
        let file = SHOW.replace("\r", "").replace(name, &other);
        assert!(file.contains(&other));
        let skipped = read_project(&file, &library()).unwrap().skipped;
        let moved = skipped.iter().find(|it| matches!(it, Skipped::Moved { .. }));
        let text = |at| format!("On top: starts at address 1, because it does not fit at {at}");
        assert_eq!(moved.map(ToString::to_string), told.map(text));
    }
}

#[test]
fn what_has_the_number_for_none_is_left_out() {
    let of = |id: u32| {
        format!(
            r#"<Workspace><Engine>
            <Fixture><Manufacturer>Generic</Manufacturer><Model>Generic</Model><Mode>Generic</Mode>
            <ID>{id}</ID><Name>Dimmers</Name><Universe>0</Universe><Address>0</Address>
            <Channels>4</Channels></Fixture>
            <FixtureGroup ID="{id}"><Name>Row</Name></FixtureGroup>
            <Palette ID="{id}" Type="Dimmer" Name="Half" Value="127"/>
            <Function ID="{id}" Type="Scene" Name="Warm"/>
            <Function ID="1" Type="Collection" Name="All"><Step Number="0">{id}</Step></Function>
            </Engine></Workspace>"#
        )
    };
    let import = read_project(&of(7), &library()).unwrap();
    let show = &import.show;
    let counts = (show.fixtures.len(), show.groups.len(), show.palettes.len());
    assert_eq!((counts, show.functions.len()), ((1, 1, 1), 2));
    assert_eq!(import.skipped, []);

    let import = read_project(&of(u32::MAX), &library()).unwrap();
    let names = ["Dimmers", "Row", "Half", "Warm"];
    assert_eq!(import.skipped, names.map(|name| Skipped::NoNumber { name: name.into() }));
    let show = import.show;
    assert_eq!((show.next_fixture_id(), show.next_function_id()), (FixtureId(1), FunctionId(2)));
    assert_eq!((show.next_group_id(), show.palettes.len()), (GroupId(0), 0));
    assert!(show.functions[&FunctionId(1)].children().is_empty());
}

#[test]
fn reports_everything_it_leaves_out() {
    let import = read_project(SHOW, &library()).unwrap();
    let unsupported = |what: &str, count| Skipped::Unsupported { what: what.into(), count };
    let left_out = |id, name: &str| Skipped::Function {
        id: FunctionId(id),
        name: name.into(),
        uses: "Hologram".into(),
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
        Skipped::Values { id: FunctionId(3), name: "Warm".into(), count: 2 },
        Skipped::Values { id: FunctionId(11), name: "Sweep".into(), count: 1 },
        Skipped::WidgetFunction { widget: "Button Gone".into(), id: FunctionId(999) },
        Skipped::WidgetChannels { widget: "Slider Front".into(), count: 2 },
        unsupported("Function/Hologram", 1),
        unsupported("Palette/Gobo", 1),
        unsupported("VirtualConsole/Hologram", 1),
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
fn controllers_get_their_profile() {
    let show = read_project(SHOW, &library()).unwrap().show;
    let profile = &show.profiles["Test Pad"];
    assert_eq!((profile.protocol, profile.note_off), (InputProtocol::Midi, false));
    let control = |name: &str, kind, sensitivity| ProfileControl {
        name: name.into(),
        kind,
        sensitivity,
        ..ProfileControl::default()
    };
    let pad = control("Pad", ControlKind::Button, 20);
    let pad = ProfileControl { extra_press: true, off: 2, variant: Some(6), ..pad };
    let stick = ProfileControl { relative: true, ..control("Stick", ControlKind::Slider, 40) };
    let controls = [(10, pad), (11, stick), (12, control("Wheel", ControlKind::Encoder, 1))];
    assert_eq!(profile.controls, BTreeMap::from(controls));
    assert_eq!(profile.colours, BTreeMap::from([(5, ("Red".into(), 0xff0000))]));
    assert_eq!(profile.variants, BTreeMap::from([(6, "Full".into())]));
}

#[test]
fn says_which_profile_is_missing() {
    let import = read_project(SHOW, &Library::default()).unwrap();
    assert!(import.show.profiles.is_empty());
    let missing = Skipped::UnknownProfile { profile: "Test Pad".into() };
    assert!(import.skipped.contains(&missing), "{:?}", import.skipped);
    let universe = &import.show.universes[&1];
    assert_eq!(universe.profile.as_deref(), Some("Test Pad"), "it is saved again");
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

#[test]
fn pages_without_a_name_have_the_one_of_their_version() {
    let of_5 = ["Page 1", "Page 2"];
    for (version, expected) in
        [("4.14.3", ["Page: 1", "Page: 2"]), ("5.4.0", of_5), ("5", of_5), ("6.0.0", of_5)]
    {
        let file = format!(
            r#"<Workspace><Creator><Version>{version}</Version></Creator><VirtualConsole>
            <Frame ID="1"><Multipage PagesNum="2" CurrentPage="0"/></Frame>
            </VirtualConsole></Workspace>"#
        );
        let import = read_project(&file, &library()).unwrap();
        // It is saved as what it was read as.
        assert_eq!(import.original.is_qlc5(), expected == of_5, "{version}");
        let show = import.show;
        let pages = show.console[&WidgetId(1)].frame().unwrap().pages.as_ref().unwrap();
        let names: Vec<_> = pages.pages.iter().map(|page| page.name.as_str()).collect();
        assert_eq!(names, expected, "{version}");
    }
}

#[test]
fn reads_frames_with_pages() {
    let show = read_project(SHOW, &library()).unwrap().show;
    // The outer frame has no ID, so it gets a new one.
    let console = WidgetId(0);
    assert_eq!((show.console[&console].parent, show.console.len()), (None, 11));
    let songs = &show.console[&WidgetId(2)];
    assert_eq!((songs.parent, songs.caption.as_str()), (Some(console), "Songs"));
    assert_eq!(songs.area, Area { x: 10, y: 20, width: 400, height: 300 });
    let frame = songs.frame().unwrap();
    assert_eq!((frame.enabled, frame.show_enable_button, frame.solo), (false, false, None));
    assert_eq!(frame.enable, Trigger { key: Some("F5".into()), control: None });
    let pages = frame.pages.as_ref().unwrap();
    assert_eq!((pages.first, pages.wrap), (1, true));
    let control = |channel| Control { universe: 0, channel, feedback: Feedback::default() };
    assert_eq!(pages.next.control, Some(control(40)));
    let names: Vec<_> = pages.pages.iter().map(|page| page.name.as_str()).collect();
    assert_eq!(names, ["Page: 1", "Encore"]);
    let feedback = pages.pages[1].open.control.unwrap().feedback;
    assert_eq!((feedback.off.value, feedback.on.value), (1, 5));

    let looks = &show.console[&WidgetId(3)];
    assert_eq!((looks.parent, looks.page), (Some(WidgetId(2)), 1));
    assert_eq!(looks.frame().unwrap().solo, Some(Solo { mixing: true, ..Solo::default() }));
}

#[test]
fn reads_buttons() {
    let show = read_project(SHOW, &library()).unwrap().show;
    let widget = &show.console[&WidgetId(4)];
    let style = Style {
        background: Some(0xff_0000),
        font: Some("Arial,12,-1,5,50,0,0,0,0,0".into()),
        ..Style::default()
    };
    assert_eq!((widget.parent, &widget.style), (Some(WidgetId(3)), &style));
    let signal = |value, variant| Signal { value, variant: Some(variant) };
    let feedback = Feedback { off: signal(3, 1), on: signal(4, 6), elsewhere: signal(5, 10) };
    let button = |id| match &show.console[&WidgetId(id)].kind {
        WidgetKind::Button(button) => button.clone(),
        other => panic!("{other:?}"),
    };
    let expected = Button {
        action: ButtonAction::Toggle { function: Some(FunctionId(3)), level: Some(60) },
        trigger: Trigger {
            control: Some(Control { universe: 0, channel: 10, feedback }),
            key: Some("Ctrl+A".into()),
        },
        icon: None,
    };
    assert_eq!(button(4), expected);
    assert_eq!(button(6).action, ButtonAction::StopAll { fade_out: 2000 });
    // It has the ID of another button, and its function does not exist.
    let gone = button(1);
    assert_eq!(gone.icon.as_deref(), Some("gone.png"));
    let flash = ButtonAction::Flash { function: None, level: None, force: false, on_top: true };
    assert_eq!(gone.action, flash);
}

#[test]
fn reads_sliders() {
    let show = read_project(SHOW, &library()).unwrap().show;
    let slider = |id| match &show.console[&WidgetId(id)].kind {
        WidgetKind::Slider(slider) => slider.clone(),
        other => panic!("{other:?}"),
    };
    let key = |key: &str| Trigger { control: None, key: Some(key.into()) };
    let front = Slider {
        drives: SliderDrives::Level(Level {
            channels: vec![(FixtureId(0), 0), (FixtureId(0), 4)],
            low: 10,
            high: 200,
            value: 200,
            follows: Some(key("R")),
            colour: ClickAndGo::Single,
        }),
        trigger: Trigger::default(),
        knob: true,
        inverted: false,
        percent: true,
        catch: true,
    };
    assert_eq!(slider(7), front);
    let warm = SliderDrives::Function { function: Some(FunctionId(3)), flash: Some(key("F")) };
    assert_eq!(slider(8).drives, warm);
    assert_eq!(slider(9).drives, SliderDrives::Submaster { value: 100 });
}

/// The only widget in a project with the function 3.
fn speed_dial(attributes: &str, content: &str) -> SpeedDial {
    let file = format!(
        r#"<Workspace><Creator><Version>4.14.3</Version></Creator><Engine><Function ID="3" Type="Scene" Name="Look"/></Engine>
        <VirtualConsole><Frame><WindowState/><SpeedDial ID="1" {attributes}><WindowState/>{content}
        </SpeedDial></Frame></VirtualConsole></Workspace>"#
    );
    let mut console = read_project(&file, &library()).unwrap().show.console;
    match console.remove(&WidgetId(1)).unwrap().kind {
        WidgetKind::SpeedDial(dial) => dial,
        other => panic!("{other:?}"),
    }
}

#[test]
fn reads_speed_dials() {
    let dial = speed_dial(
        "",
        r#"<Visibility>131076</Visibility><AbsoluteValue Minimum="500" Maximum="3000">
        <Input Universe="0" Channel="1"/></AbsoluteValue><Tap><Input Universe="0" Channel="2"/></Tap>
        <Key>T</Key><MultKey>M</MultKey><DivKey>D</DivKey><MultDivResetKey>R</MultDivResetKey>
        <ApplyKey>A</ApplyKey><Time>1200</Time>
        <ResetFactorOnDialChange>True</ResetFactorOnDialChange>
        <Function FadeIn="0" FadeOut="1" Duration="5">3</Function><Function>9</Function>
        <Preset ID="17"><Name>Hold</Name><Value>-2</Value></Preset>
        <Preset ID="16"><Name>Fast</Name><Value>250</Value><Key>F</Key></Preset>"#,
    );
    let key = |key: &str| Trigger { control: None, key: Some(key.into()) };
    let preset = |name: &str, time, trigger| DialPreset { name: name.into(), time, trigger };
    let function = DialFunction {
        function: FunctionId(3),
        fade_in: None,
        fade_out: Some(0),
        duration: Some(500),
    };
    let channel = |trigger: &Trigger| trigger.control.unwrap().channel;
    assert_eq!((channel(&dial.fader), channel(&dial.tap)), (1, 2));
    let expected = SpeedDial {
        time: 1200,
        functions: vec![function],
        presets: vec![preset("Fast", 250, key("F")), preset("Hold", FOREVER, Trigger::default())],
        range: (500, 3000),
        fader: dial.fader.clone(),
        tap: Trigger { control: dial.tap.control, ..key("T") },
        double: key("M"),
        halve: key("D"),
        reset: key("R"),
        apply: key("A"),
        resets_factor: true,
        parts: [DialPart::Tap, DialPart::Apply].into(),
    };
    assert_eq!(dial, expected);
}

#[test]
fn reads_speed_dials_of_old_files() {
    let dial = speed_dial(
        r#"SpeedTypes="3""#,
        "<Infinite/><InfiniteKey>I</InfiniteKey><Function>3</Function>",
    );
    let function = DialFunction {
        function: FunctionId(3),
        fade_in: Some(1000),
        fade_out: Some(1000),
        duration: None,
    };
    assert_eq!(dial.functions, [function]);
    assert_eq!((dial.time, dial.range), (0, (0, 10_000)));
    let [endless] = &dial.presets[..] else { panic!("{:?}", dial.presets) };
    assert_eq!((endless.time, endless.trigger.key.as_deref()), (FOREVER, Some("I")));
}

/// Widget 1 of a project with the scene 3 and the chaser 4.
fn cue_list(version: &str, content: &str) -> (CueList, Show) {
    let file = format!(
        r#"<Workspace><Creator><Version>{version}</Version></Creator><Engine>
        <Function ID="3" Type="Scene" Name="Look"/><Function ID="4" Type="Chaser" Name="Cues"/>
        </Engine><VirtualConsole><Frame><WindowState/><CueList ID="1" Caption="Play"><WindowState/>
        {content}</CueList></Frame></VirtualConsole></Workspace>"#
    );
    let show = read_project(&file, &library()).unwrap().show;
    let WidgetKind::CueList(list) = &show.console[&WidgetId(1)].kind else { panic!() };
    (list.clone(), show)
}

#[test]
fn reads_cue_lists() {
    let (list, _) = cue_list(
        "4.14.3",
        r#"<Chaser>4</Chaser><PlaybackLayout>1</PlaybackLayout>
        <NextPrevBehavior>2</NextPrevBehavior><SlidersMode>Crossfade</SlidersMode>
        <Next><Key>N</Key></Next><Previous><Key>P</Key></Previous>
        <Playback><Key>Space</Key></Playback><Stop><Key>S</Key></Stop>
        <CrossLeft><Input Universe="0" Channel="7"/></CrossLeft>"#,
    );
    let key = |key: &str| Trigger { control: None, key: Some(key.into()) };
    assert_eq!(list.fader.control.map(|control| control.channel), Some(7));
    let expected = CueList {
        function: Some(FunctionId(4)),
        buttons: PlayButtons::PlayStop,
        skip: SkipWhenStopped::Select,
        side_fader: SideFader::Crossfade,
        play: key("Space"),
        stop: key("S"),
        next: key("N"),
        previous: key("P"),
        fader: list.fader.clone(),
    };
    assert_eq!(list, expected);
    let (list, _) = cue_list("4.14.3", "<Chaser>3</Chaser>");
    assert_eq!(list.function, None, "a scene has no cues");
}

#[test]
fn reads_cue_lists_of_qlc_5() {
    let (list, _) = cue_list(
        "5.4.0",
        r#"<Chaser>4</Chaser><Input ID="0" Universe="0" Channel="5" Key="N"/>
        <Input ID="4" Universe="0" Channel="6"/>"#,
    );
    let channel = |trigger: &Trigger| trigger.control.unwrap().channel;
    assert_eq!((channel(&list.next), channel(&list.fader)), (5, 6));
    assert_eq!(list.next.key.as_deref(), Some("N"));
}

#[test]
fn makes_a_chaser_of_the_cues_of_old_files() {
    let (list, show) =
        cue_list("3.1.0", "<Key>N</Key><Function>3</Function><Function>3</Function>");
    assert_eq!((list.function, list.next.key.as_deref()), (Some(FunctionId(5)), Some("N")));
    let function = &show.functions[&FunctionId(5)];
    assert_eq!((function.name.as_str(), function.speed.duration), ("Play", FOREVER));
    assert_eq!(function.children(), [FunctionId(3), FunctionId(3)]);
}

#[test]
fn reads_dials_and_sliders_of_qlc_5() {
    let file = r#"<Workspace><Creator><Version>5.4.0</Version></Creator>
        <VirtualConsole><Frame><WindowState/><SpeedDial ID="1"><WindowState/>
        <Visibility>900</Visibility><Input ID="1" Universe="0" Channel="4" Key="T"/>
        <Input ID="2" Universe="0" Channel="5"/><Input ID="9" Universe="0" Channel="6"/>
        </SpeedDial><Slider ID="2"><WindowState/><SliderMode Monitor="true">Level</SliderMode>
        <Input ID="0" Universe="0" Channel="7"/><Input ID="1" Universe="0" Channel="8"/>
        </Slider></Frame></VirtualConsole></Workspace>"#;
    let import = read_project(file, &library()).unwrap();
    let channel = |trigger: &Trigger| trigger.control.unwrap().channel;
    let WidgetKind::SpeedDial(dial) = &import.show.console[&WidgetId(1)].kind else { panic!() };
    assert_eq!((channel(&dial.tap), channel(&dial.double)), (4, 5));
    assert_eq!(dial.tap.key.as_deref(), Some("T"));
    assert_eq!(dial.parts, [DialPart::Tap, DialPart::Factor, DialPart::Apply].into());
    assert!(dial.presets.is_empty());
    let unsupported = |what: &str| Skipped::Unsupported { what: what.into(), count: 1 };
    let expected = ["Beats", "Factor"].map(|part| format!("VirtualConsole/SpeedDial/{part}"));
    assert_eq!(import.skipped, expected.map(|what| unsupported(&what)));

    let WidgetKind::Slider(slider) = &import.show.console[&WidgetId(2)].kind else { panic!() };
    let SliderDrives::Level(level) = &slider.drives else { panic!("{slider:?}") };
    let reset = level.follows.as_ref().unwrap();
    assert_eq!((channel(&slider.trigger), channel(reset)), (7, 8));
}

#[test]
fn widgets_without_a_usable_id_get_a_free_one() {
    let button = |id: &str| format!(r#"<Button {id}><WindowState/></Button>"#);
    let buttons: Vec<_> =
        ["ID=\"4294967294\"", "", "ID=\"0\"", "ID=\"4294967295\"", "ID=\"0\""].map(button).into();
    let file = format!(
        "<Workspace><VirtualConsole><Frame><WindowState/>{}</Frame></VirtualConsole></Workspace>",
        buttons.concat()
    );
    let console = read_project(&file, &library()).unwrap().show.console;
    let ids: Vec<u32> = console.keys().map(|id| id.0).collect();
    assert_eq!(ids, [0, 1, 2, 3, 4, 4294967294]);
}

#[test]
fn slider_limits_that_are_left_out_are_zero() {
    let slider = |level: &str| {
        format!(r#"<Slider><WindowState/><SliderMode>Level</SliderMode>{level}</Slider>"#)
    };
    let file = format!(
        "<Workspace><VirtualConsole><Frame><WindowState/>{}{}</Frame></VirtualConsole></Workspace>",
        slider(r#"<Level Value="7"/>"#),
        slider("")
    );
    let console = read_project(&file, &library()).unwrap().show.console;
    let limits = |id| match &console[&WidgetId(id)].kind {
        WidgetKind::Slider(Slider { drives: SliderDrives::Level(level), .. }) => {
            (level.low, level.high)
        }
        other => panic!("{other:?}"),
    };
    assert_eq!((limits(1), limits(2)), ((0, 0), (0, 255)));
}

#[test]
fn a_widget_listens_to_its_last_input() {
    let file = r#"<Workspace><VirtualConsole><Frame><WindowState/><Button><WindowState/>
        <Input Universe="0" Channel="1"/><Input Universe="0" Channel="2"/>
        </Button></Frame></VirtualConsole></Workspace>"#;
    let console = read_project(file, &library()).unwrap().show.console;
    let WidgetKind::Button(button) = &console[&WidgetId(1)].kind else { panic!("no button") };
    assert_eq!(button.trigger.control.unwrap().channel, 2);
}

#[test]
fn reads_the_function_that_starts_with_the_show() {
    let read = |id: &str| {
        let function = r#"<Function ID="3" Type="Scene" Name="Look"/>"#;
        let file =
            format!(r#"<Workspace><Engine Autostart="{id}">{function}</Engine></Workspace>"#);
        let import = read_project(&file, &library()).unwrap();
        (import.show.startup, import.skipped)
    };
    assert_eq!(read("3"), (Some(FunctionId(3)), vec![]));
    assert_eq!(read("4"), (None, vec![Skipped::Startup { id: FunctionId(4) }]));
    assert_eq!(read("4294967295"), (None, vec![]));
}

#[test]
fn a_sequence_needs_a_scene() {
    let of = |kind: &str| {
        let file = format!(
            r#"<Workspace><Engine><Function ID="0" Type="{kind}" Name="Below"/>
            <Function ID="2" Type="Sequence" Name="Steps" BoundScene="0"/>
            <Function ID="3" Type="Sequence" Name="Itself" BoundScene="3"/>
            <Function ID="4" Type="Sequence" Name="Alone"/></Engine></Workspace>"#
        );
        let import = read_project(&file, &library()).unwrap();
        let skipped: Vec<_> = import.skipped.iter().map(ToString::to_string).collect();
        (import.show.functions.into_keys().map(|id| id.0).collect::<Vec<_>>(), skipped)
    };
    let left_out = |name| format!("{name}: left out, because a missing scene is not supported yet");
    assert_eq!(of("Scene"), (vec![0, 2], ["Itself", "Alone"].map(left_out).into()));
    let all = ["Steps", "Itself", "Alone"].map(left_out).into();
    assert_eq!(of("Collection"), (vec![0], all));
}

#[test]
fn names_what_is_larger_than_any_device() {
    let of = |[manufacturer, model]: [&str; 2], channels: u32| {
        let file = format!(
            "<Workspace><Engine><Fixture><Manufacturer>{manufacturer}</Manufacturer><Model>{model}</Model>\
             <Mode>RGB</Mode><ID>0</ID><Name>Wall</Name><Universe>0</Universe><Address>0</Address>\
             <Channels>{channels}</Channels></Fixture></Engine></Workspace>"
        );
        read_project(&file, &library()).unwrap()
    };
    for kind in [["Generic", "Generic"], ["Generic", "RGBPanel"], ["Acme", "Laser"]] {
        assert_eq!(of(kind, 512).show.fixtures.len(), 1, "{kind:?}");
        for channels in [513, u32::MAX] {
            let import = of(kind, channels);
            assert_eq!(import.skipped, [Skipped::TooManyChannels { fixture: "Wall".into() }]);
            assert!(import.show.fixtures.is_empty());
        }
    }
    for (size, is_told) in [(3000, false), (1_000_000, true), (u32::MAX, true)] {
        let file = format!(
            r#"<Workspace><Engine><FixtureGroup ID="0"><Name>Wall</Name><Size X="{size}" Y="2"/>
            </FixtureGroup></Engine></Workspace>"#
        );
        let import = read_project(&file, &library()).unwrap();
        let told = [Skipped::LargeGroup { name: "Wall".into() }];
        assert_eq!(import.skipped, told[..usize::from(is_told)]);
        assert_eq!(import.show.groups[&GroupId(0)].width, size, "it is saved again");
    }
}
