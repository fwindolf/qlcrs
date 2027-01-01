//! Shows on their way back to QLC+. `tools/reference` checks that QLC+ plays them the same.

use std::path::Path;

use qlcrs_core::*;
use qlcrs_qlc::*;
use roxmltree::{Document, Node, ParsingOptions};

mod common;

use common::{SHOW, library};

fn open(file: &str) -> Import {
    read_project(file, &library()).unwrap()
}

fn with_document<T>(file: &str, look: impl FnOnce(&Document) -> T) -> T {
    let options = ParsingOptions { allow_dtd: true, ..ParsingOptions::default() };
    look(&Document::parse_with_options(file, options).unwrap())
}

/// Every element with its attributes and text, one per line.
fn outline(file: &str) -> Vec<String> {
    let line = |node: Node| {
        let depth = node.ancestors().count();
        let attributes: Vec<_> = node.attributes().map(|a| (a.name(), a.value())).collect();
        let text = node.text().unwrap_or_default().trim();
        format!("{:depth$}{} {attributes:?} {text}", "", node.tag_name().name())
    };
    with_document(file, |document| {
        document.descendants().filter(Node::is_element).map(line).collect()
    })
}

/// The lines that only one of the files has.
fn changes(before: &str, after: &str) -> (Vec<String>, Vec<String>) {
    let (mut removed, mut added) = (Vec::new(), outline(after));
    for line in outline(before) {
        match added.iter().position(|other| *other == line) {
            Some(at) => _ = added.remove(at),
            None => removed.push(line.trim().to_owned()),
        }
    }
    (removed, added.iter().map(|line| line.trim().to_owned()).collect())
}

fn project(engine: &str, console: &str) -> String {
    format!(
        "<Workspace><Creator><Version>4.14.3</Version></Creator><Engine>{engine}</Engine>\
         <VirtualConsole><Frame Caption=\"\">{console}</Frame></VirtualConsole></Workspace>"
    )
}

const DIMMERS: &str = "<Fixture><Manufacturer>Generic</Manufacturer><Model>Generic</Model>\
    <Mode>Generic</Mode><ID>0</ID><Name>Dimmers</Name><Universe>0</Universe><Address>0</Address>\
    <Channels>4</Channels></Fixture>";

const PLACE: &str = "<WindowState Visible=\"True\" X=\"0\" Y=\"0\" Width=\"50\" Height=\"50\"/>";

#[test]
fn keeps_everything_without_an_edit() {
    let import = open(SHOW);
    let file = import.original.write(&import.show);
    assert_eq!(outline(&file), outline(SHOW));
    assert!(file.contains("<Workspace xmlns=\"http://www.qlcplus.org/Workspace\" CurrentWindow="));
}

#[test]
fn changes_only_what_was_edited() {
    let mut import = open(SHOW);
    let show = &mut import.show;
    show.fixtures.get_mut(&FixtureId(2)).unwrap().address = 200;
    show.functions.get_mut(&FunctionId(20)).unwrap().speed.duration = 400;
    let FunctionKind::Scene(scene) = &mut show.functions.get_mut(&FunctionId(3)).unwrap().kind
    else {
        panic!("not a scene")
    };
    scene.values.get_mut(&FixtureId(0)).unwrap().insert(1, 9);
    show.console.get_mut(&WidgetId(10)).unwrap().caption = "Bye".into();
    let file = import.original.write(show);
    assert_eq!(open(&file).show, *show);
    let (removed, added) = changes(SHOW, &file);
    let changed = |address, duration, values, caption| {
        [
            format!("Address [] {address}"),
            format!("Speed [(\"FadeIn\", \"10\"), (\"FadeOut\", \"20\"), (\"Duration\", \"{duration}\")] "),
            format!("FixtureVal [(\"ID\", \"0\")] {values}"),
            format!("Label [(\"Caption\", \"{caption}\"), (\"ID\", \"10\")] "),
        ]
        .map(|line| line.trim().to_owned())
    };
    let sorted = |mut lines: Vec<String>| {
        lines.sort();
        lines
    };
    // Channel 9 does not exist, so it goes with the edit.
    let old = changed(100, 300, "0,255,1,0,4,200,9,50", "Hello");
    // With an edit of the console, widgets without a number of their own get it.
    let has_no_number = |line: &String| line.contains("\"Gone\"") || line.starts_with("Frame [");
    let (numbered, removed): (Vec<_>, Vec<_>) = removed.into_iter().partition(has_no_number);
    assert_eq!(numbered.len(), 2);
    assert_eq!(sorted(removed), sorted(old.to_vec()));
    let new = changed(200, 400, "0,255,1,9,4,200", "Bye");
    let (numbered, added): (Vec<_>, Vec<_>) = added.into_iter().partition(has_no_number);
    assert!(numbered.len() == 2 && numbered.iter().all(|line| line.contains("(\"ID\", ")));
    assert_eq!(sorted(added), sorted(new.to_vec()));
}

#[test]
fn a_panel_keeps_its_size() {
    let mut import = open(SHOW);
    let panel = NewPanel {
        name: "Wall".into(),
        universe: 3,
        address: 0,
        columns: 5,
        rows: 2,
        pixel: "GRB".into(),
        first: Corner::TopLeft,
        snake: false,
        vertical: false,
        size_mm: (900, 500),
    };
    let (_, commands) = panel.commands(&import.show).unwrap();
    import.show.apply(&commands).unwrap();
    let file = import.original.write(&import.show);
    assert_eq!(file.matches("<Width>900</Width>").count(), 2);
    assert_eq!(file.matches("<Height>250</Height>").count(), 2);
    assert_eq!(open(&file).show, import.show);
}

#[test]
fn writes_a_show_without_its_file() {
    let show = open(SHOW).show;
    let again = open(&Original::default().write(&show)).show;
    let mut fixtures = show.fixtures.clone();
    // The file has no other way to say how many channels a fixture without a definition has.
    fixtures.get_mut(&FixtureId(2)).unwrap().def = DefKey("Generic/Generic".into());
    assert_eq!(again.fixtures, fixtures);
    assert_eq!(again.groups, show.groups);
    assert_eq!(again.palettes, show.palettes);
    assert_eq!(again.beats, show.beats);
    assert_eq!(again.universes, show.universes);
    for (id, function) in &show.functions {
        assert_eq!(again.functions.get(id), Some(function));
    }
    for (id, widget) in &show.console {
        assert_eq!(again.console.get(id), Some(widget));
    }
}

#[test]
fn writes_any_text() {
    let mut show = open(SHOW).show;
    let name = "<\"A\" & 'B'>\nü\t\u{1f600}";
    show.functions.get_mut(&FunctionId(3)).unwrap().name = format!("{name}\u{1}");
    let again = open(&Original::default().write(&show)).show;
    assert_eq!(again.functions[&FunctionId(3)].name, name, "XML cannot hold the last letter");
}

#[test]
fn removes_what_was_deleted() {
    let mut import = open(SHOW);
    let mut history = History::new(import.show);
    let commands = vec![Command::RemoveWidget(WidgetId(2)), Command::RemoveFunction(FunctionId(9))];
    history.apply("test", "test", commands).unwrap();
    import.show = history.show().clone();
    let file = import.original.write(&import.show);
    let again = open(&file).show;
    assert!(!again.functions.contains_key(&FunctionId(9)));
    let captions: Vec<_> = again.console.values().map(|widget| widget.caption.as_str()).collect();
    assert!(!captions.contains(&"Songs") && !captions.contains(&"Warm Looks"), "{captions:?}");
    assert!(file.contains("<Clock "), "the widget that is not supported stays");
}

#[test]
fn new_functions_do_not_replace_what_is_not_supported() {
    let mut import = open(SHOW);
    let function = |kind| Function {
        name: "New".into(),
        folder: String::new(),
        hidden: false,
        speed: Speed::default(),
        tempo: Tempo::Time,
        blend: Blend::Normal,
        kind,
    };
    // In the file, 5 is of an unknown type and 4 is a scene of QLC+ 3.
    let functions = &mut import.show.functions;
    functions.insert(FunctionId(5), function(FunctionKind::Scene(Scene::default())));
    functions.insert(FunctionId(30), function(FunctionKind::Collection(vec![FunctionId(5)])));
    let file = import.original.write(&import.show);
    assert!(file.contains("<Function ID=\"5\" Type=\"Hologram\" Name=\"Rainbow\"/>"), "{file}");
    let show = open(&file).show;
    let FunctionKind::Collection(members) = &show.functions[&FunctionId(30)].kind else {
        panic!("not a collection")
    };
    assert_eq!(members.len(), 1);
    assert_eq!(show.functions[&members[0]].name, "New");
}

#[test]
fn a_fixture_in_the_show_comes_before_one_that_was_left_out() {
    let mut import = open(SHOW);
    // The file has another fixture at address 3, which was left out because of this one.
    let fixtures = &mut import.show.fixtures;
    let mut dimmers = fixtures[&FixtureId(1)].clone();
    dimmers.name = "Moved".into();
    fixtures.insert(FixtureId(9), dimmers);
    fixtures.get_mut(&FixtureId(1)).unwrap().address = 300;
    let again = open(&import.original.write(&import.show)).show;
    let names: Vec<_> = again.fixtures.values().map(|fixture| fixture.name.as_str()).collect();
    assert_eq!(names, ["Front", "Dimmers", "Laser", "Moved"]);

    // Without anything in its place, it would come into the show.
    import.show.fixtures.remove(&FixtureId(9));
    let again = open(&import.original.write(&import.show)).show;
    assert_eq!(again.fixtures, import.show.fixtures);
}

#[test]
fn a_widget_on_another_page_still_listens_to_its_controller() {
    let mut import = open(SHOW);
    import.show.console.get_mut(&WidgetId(4)).unwrap().page = 2;
    let file = import.original.write(&import.show);
    // QLC+ expects the page in the upper half.
    assert!(file.contains(&format!("Channel=\"{}\"", (2 << 16) | 10)), "{file}");
}

#[test]
fn a_slider_with_another_use_gets_its_own_limits() {
    let slider = format!(
        "<Slider Caption=\"\" ID=\"1\">{PLACE}<SliderMode>Submaster</SliderMode>\
         <Level LowLimit=\"20\" HighLimit=\"30\" Value=\"25\"/></Slider>"
    );
    let mut import = open(&project(DIMMERS, &slider));
    let widget = import.show.console.get_mut(&WidgetId(1)).unwrap();
    let WidgetKind::Slider(slider) = &mut widget.kind else { panic!("not a slider") };
    slider.drives = SliderDrives::Level(Level {
        channels: vec![(FixtureId(0), 1)],
        low: 0,
        high: 255,
        value: 25,
        follows: None,
        colour: ClickAndGo::Nothing,
    });
    let again = open(&import.original.write(&import.show)).show;
    assert_eq!(again.console[&WidgetId(1)], import.show.console[&WidgetId(1)]);
}

#[test]
fn a_zero_in_a_step_is_saved_where_the_scene_has_no_value() {
    let functions = "<Function ID=\"2\" Type=\"Scene\" Name=\"\"><FixtureVal ID=\"0\">0,0</FixtureVal></Function>\
        <Function ID=\"1\" Type=\"Sequence\" Name=\"\" BoundScene=\"2\">\
        <Step Number=\"0\" Values=\"1\">0:0,7</Step></Function>";
    let mut import = open(&project(&format!("{DIMMERS}{functions}"), ""));
    let function = import.show.functions.get_mut(&FunctionId(1)).unwrap();
    let FunctionKind::Sequence(sequence) = &mut function.kind else { panic!("not a sequence") };
    sequence.steps[0].values.insert(FixtureId(0), [(0, 0), (1, 0)].into());
    let file = import.original.write(&import.show);
    assert!(file.contains(">0:1,0</Step>"), "{file}");
}

#[test]
fn the_empty_scene_of_a_sequence_is_filled_when_its_steps_change() {
    let sequence = "<Function ID=\"1\" Type=\"Sequence\" Name=\"\" BoundScene=\"2\">\
        <Step Number=\"0\" Values=\"2\">0:0,7,1,8</Step><Step Number=\"1\" Values=\"2\"/></Function>\
        <Function ID=\"2\" Type=\"Scene\" Name=\"\"><FixtureVal ID=\"0\"/></Function>";
    let mut import = open(&project(&format!("{DIMMERS}{sequence}"), ""));
    let function = import.show.functions.get_mut(&FunctionId(1)).unwrap();
    let FunctionKind::Sequence(sequence) = &mut function.kind else { panic!("not a sequence") };
    sequence.steps[0].values.get_mut(&FixtureId(0)).unwrap().insert(1, 0);
    let again = open(&import.original.write(&import.show)).show;
    let FunctionKind::Sequence(sequence) = &again.functions[&FunctionId(1)].kind else {
        panic!("not a sequence")
    };
    assert_eq!(sequence.steps[0].values[&FixtureId(0)], [(0, 7), (1, 0)].into());
}

#[test]
fn pictures_are_found_from_another_folder() {
    let pictures = ["pads/a.png", "", ":/icon.png", "/pictures/a.png", "C:\\a.png"];
    let button = |icon| {
        format!(
            "<Button Caption=\"\" Icon=\"{icon}\">{PLACE}<Appearance><BackgroundImage>{icon}</BackgroundImage></Appearance></Button>"
        )
    };
    let mut import = open(&project("", &pictures.map(button).concat()));
    import.original.leave(Path::new("/shows"));
    let file = import.original.write(&import.show);
    let pictures = with_document(&file, |document| {
        let buttons = document.descendants().filter(|node| node.has_tag_name("Button"));
        buttons.map(|node| node.attribute("Icon").unwrap().to_owned()).collect::<Vec<_>>()
    });
    let expected = ["/shows/pads/a.png", "", ":/icon.png", "/pictures/a.png", "C:\\a.png"];
    assert_eq!(pictures, expected);
    assert_eq!(file.matches("<BackgroundImage>/shows/pads/a.png<").count(), 1);
}

/// What the file does not keep.
fn differences(import: &Import) -> Vec<String> {
    let file = import.original.write(&import.show);
    let read =
        import.original.read_back(&import.show, &file, &library(), &Companion::default()).unwrap();
    read.changed
}

#[test]
fn names_what_the_file_cannot_hold() {
    let mut import = open(SHOW);
    assert_eq!(differences(&import), [""; 0]);
    // In QLC+ a step lasts at least as long as its fade in.
    let function = import.show.functions.get_mut(&FunctionId(6)).unwrap();
    let FunctionKind::Chaser(chaser) = &mut function.kind else { panic!("not a chaser") };
    chaser.steps[0].speed = Speed { fade_in: 500, fade_out: 0, duration: 100 };
    assert_eq!(differences(&import), ["function Loop"]);
    // QLC+ has no tempo without a beat.
    let bpm = Bpm::whole(97).unwrap();
    import.show.beats = Beats { source: BeatSource::Off, bpm };
    assert_eq!(differences(&import), ["function Loop", "tempo"]);
    let group = ChannelsGroup { name: "\u{1}".into(), ..ChannelsGroup::default() };
    import.show.channels_groups.push((ChannelsGroupId(0), group));
    assert_eq!(differences(&import), ["function Loop", "channels groups", "tempo"]);
    let cue = Cue { name: "\u{1}".into(), ..Cue::default() };
    import
        .show
        .cue_stacks
        .insert(CueStackId(2), CueStack { cues: vec![cue], ..CueStack::default() });
    let expected = ["function Loop", "channels groups", "cues of playback 3", "tempo"];
    assert_eq!(differences(&import), expected);
}

#[test]
fn names_what_comes_back_from_the_file() {
    // Of two functions with one number, only the first is read.
    let twice = |name| format!("<Function ID=\"1\" Type=\"Collection\" Name=\"{name}\"/>");
    let mut import = open(&project(&[twice("One"), twice("Two")].concat(), ""));
    assert_eq!(import.show.functions[&FunctionId(1)].name, "One");
    import.show.functions.clear();
    let file = import.original.write(&import.show);
    let read =
        import.original.read_back(&import.show, &file, &library(), &Companion::default()).unwrap();
    assert_eq!(read.changed, ["function Two, which was not in the show"]);
}

#[test]
fn a_file_with_endless_levels_is_an_error() {
    let levels = |count| project(&format!("{}{}", "<A>".repeat(count), "</A>".repeat(count)), "");
    open(&levels(150));
    let read = read_project(&levels(100_000), &Library::default());
    assert_eq!(read.err(), Some(Error::TooDeep));
}

#[test]
fn a_level_that_was_not_in_use_does_not_come_back() {
    let button = format!(
        "<Button Caption=\"\" ID=\"1\">{PLACE}<Function ID=\"1\"/><Action>Toggle</Action>\
         <Intensity Adjust=\"False\">50</Intensity></Button>"
    );
    let mut import = open(&project("<Function ID=\"1\" Type=\"Scene\" Name=\"\"/>", &button));
    let widget = import.show.console.get_mut(&WidgetId(1)).unwrap();
    let WidgetKind::Button(button) = &mut widget.kind else { panic!("not a button") };
    button.action = ButtonAction::Toggle { function: Some(FunctionId(1)), level: Some(100) };
    let again = open(&import.original.write(&import.show)).show;
    assert_eq!(again.console, import.show.console);
}

#[test]
fn speed_dials_and_the_start_function_survive_an_edit() {
    let dial = format!(
        "<SpeedDial Caption=\"\" ID=\"1\" SpeedTypes=\"3\">{PLACE}<Visibility>131204</Visibility>\
         <Tap><Input Universe=\"0\" Channel=\"2\"/></Tap><Key>T</Key><Infinite/>\
         <InfiniteKey>I</InfiniteKey><Function>1</Function></SpeedDial>"
    );
    let functions = "<Function ID=\"1\" Type=\"Scene\" Name=\"A\"/>\
        <Function ID=\"2\" Type=\"Scene\" Name=\"B\"/>";
    let mut import = open(&project(functions, &dial));
    let dial = |show: &mut Show| match &show.console[&WidgetId(1)].kind {
        WidgetKind::SpeedDial(dial) => dial.clone(),
        other => panic!("{other:?}"),
    };
    let set = |show: &mut Show, dial| {
        show.console.get_mut(&WidgetId(1)).unwrap().kind = WidgetKind::SpeedDial(dial);
    };
    let known = dial(&mut import.show);
    assert_eq!((known.presets.len(), known.functions.len()), (1, 1));

    // One thing at a time, then nothing of the old elements is left.
    let parts = SpeedDial { parts: [DialPart::Dial].into(), ..known.clone() };
    let halved = DialFunction {
        function: FunctionId(2),
        fade_in: None,
        fade_out: Some(0),
        duration: Some(500),
    };
    let functions = SpeedDial { functions: vec![halved], ..known.clone() };
    let edited = SpeedDial {
        presets: Vec::new(),
        time: 900,
        range: (5, 50),
        resets_factor: true,
        double: known.tap.clone(),
        tap: Trigger::default(),
        ..known
    };
    for (dial, startup) in [(parts, Some(1)), (functions, Some(2)), (edited, None)] {
        set(&mut import.show, dial);
        import.show.startup = startup.map(FunctionId);
        for original in [&import.original, &Original::default()] {
            let again = open(&original.write(&import.show)).show;
            assert_eq!(again.console[&WidgetId(1)].kind, import.show.console[&WidgetId(1)].kind);
            assert_eq!(again.startup, import.show.startup);
        }
    }
}

#[test]
fn cue_lists_survive_an_edit() {
    let new = "<Chaser>2</Chaser><NextPrevBehavior>0</NextPrevBehavior><Next><Key>N</Key></Next>\
        <SlidersMode>Steps</SlidersMode><CrossLeft><Input Universe=\"0\" Channel=\"2\"/></CrossLeft>";
    let old = "<Key>N</Key><Function>1</Function><Function>1</Function>";
    let functions = "<Function ID=\"1\" Type=\"Scene\" Name=\"A\"/>\
        <Function ID=\"2\" Type=\"Chaser\" Name=\"B\"><Step Number=\"0\">1</Step></Function>";
    for list in [new, old] {
        let list = format!("<CueList Caption=\"\" ID=\"1\">{PLACE}{list}</CueList>");
        let mut import = open(&project(functions, &list));
        let known = import.show.clone();
        assert_eq!(open(&import.original.write(&known)).show, known);

        let widget = import.show.console.get_mut(&WidgetId(1)).unwrap();
        let WidgetKind::CueList(list) = &mut widget.kind else { panic!("not a cue list") };
        let next = std::mem::take(&mut list.next);
        let changed = CueList {
            buttons: PlayButtons::PlayStop,
            skip: SkipWhenStopped::Nothing,
            side_fader: SideFader::Crossfade,
            previous: next.clone(),
            play: next,
            fader: Trigger::default(),
            ..list.clone()
        };
        let without_function = CueList { function: None, ..changed.clone() };
        for list in [changed, without_function] {
            import.show.console.get_mut(&WidgetId(1)).unwrap().kind = WidgetKind::CueList(list);
            for original in [&import.original, &Original::default()] {
                let again = open(&original.write(&import.show)).show;
                assert_eq!(again.functions, import.show.functions);
                assert_eq!(
                    again.console[&WidgetId(1)].kind,
                    import.show.console[&WidgetId(1)].kind
                );
            }
        }
    }
}

#[test]
fn xy_pads_survive_an_edit() {
    let axis = "<Axis ID=\"X\" LowLimit=\"0.1\" HighLimit=\"1\" Reverse=\"True\"/>";
    let input = "<Input Universe=\"0\" Channel=\"2\"/>";
    let parts = format!(
        "<Fixture ID=\"0\" Head=\"1\">{axis}</Fixture>\
         <Window hMin=\"10\" hMax=\"20\" vMin=\"0\" vMax=\"256\"/>\
         <Pan Position=\"12\">{input}</Pan><Tilt Position=\"34\"/><Width>{input}</Width>\
         <Preset ID=\"20\"><Type>EFX</Type><Name>B</Name><FuncID>2</FuncID></Preset>\
         <Preset ID=\"18\"><Type>Position</Type><Name>A</Name><X>128.004</X><Y>1</Y>{input}</Preset>\
         <Preset ID=\"21\"><Type>Scene</Type><Name>C</Name><FuncID>1</FuncID><Key>K</Key></Preset>\
         <Preset ID=\"22\"><Type>FixtureGroup</Type><Name>D</Name><Fixture ID=\"0\" Head=\"1\"/></Preset>"
    );
    let old = "<Fixture ID=\"0\" Head=\"0\"/><Position X=\"12\" Y=\"34\"/>";
    let functions = "<Function ID=\"1\" Type=\"Scene\" Name=\"A\"/>\
        <Function ID=\"2\" Type=\"EFX\" Name=\"B\"/>";
    for (parts, presets) in [(&*parts, 4), (old, 0)] {
        let pad =
            format!("<XYPad Caption=\"\" ID=\"1\" InvertedAppearance=\"1\">{PLACE}{parts}</XYPad>");
        let mut import = open(&project(&format!("{DIMMERS}{functions}"), &pad));
        let known = import.show.clone();
        assert_eq!(open(&import.original.write(&known)).show, known);
        let widget = import.show.console.get_mut(&WidgetId(1)).unwrap();
        let WidgetKind::XyPad(pad) = &mut widget.kind else { panic!("not an XY pad") };
        assert_eq!(pad.position, PadPoint { x: 12.0, y: 34.0 });
        assert_eq!((pad.inverted, pad.presets.len()), (true, presets));
        assert_eq!(pad.heads.len(), 1);
        if presets > 0 {
            assert_eq!(pad.presets[0].name, "A");
            assert_eq!(pad.presets[1].action, PresetAction::Effect(Some(FunctionId(2))));
            assert_eq!(pad.range, PadRange { x: (10, 20), y: (0, 256) });
            assert_eq!(pad.heads[0].x, PadAxis { low: 0.1, high: 1.0, reverse: true });
        }
        pad.position = PadPoint { x: 200.0, y: 0.0 };
        pad.range = PadRange::default();
        pad.inverted = false;
        pad.presets.truncate(1);
        std::mem::swap(&mut pad.pan, &mut pad.tilt_fine);
        for original in [&import.original, &Original::default()] {
            let again = open(&original.write(&import.show)).show;
            assert_eq!(again.console[&WidgetId(1)].kind, import.show.console[&WidgetId(1)].kind);
        }
    }
}

#[test]
fn the_look_of_frames_and_the_size_of_the_console_survive_an_edit() {
    let frame = |properties: &str, inside: &str| {
        project("", &format!("<Frame Caption=\"\" ID=\"1\">{PLACE}{inside}</Frame>"))
            .replace("</VirtualConsole>", &format!("{properties}</VirtualConsole>"))
    };
    let set = "<Appearance><FrameStyle>Raised</FrameStyle></Appearance>\
        <AllowResize>False</AllowResize>";
    let size = r#"<Properties><Size Width="800" Height="600"/></Properties>"#;
    for (properties, inside, border, resizing, width) in
        [("", "", Border::Sunken, true, 1920), (size, set, Border::Raised, false, 800)]
    {
        let mut import = open(&frame(properties, inside));
        assert_eq!(import.show.console_size.width, width);
        let widget = import.show.console.get_mut(&WidgetId(1)).unwrap();
        assert_eq!(widget.style.border, border);
        widget.style.border = Border::None;
        let WidgetKind::Frame(frame) = &mut widget.kind else { panic!("not a frame") };
        assert_eq!((frame.allows_widgets, frame.allows_resizing), (true, resizing));
        frame.allows_widgets = false;
        frame.allows_resizing = true;
        import.show.console_size = ConsoleSize { width: 3000, height: 2000 };
        for original in [&import.original, &Original::default()] {
            let file = original.write(&import.show);
            let again = open(&file).show;
            assert_eq!(again.console[&WidgetId(1)], import.show.console[&WidgetId(1)]);
            assert_eq!(again.console_size, import.show.console_size, "{file}");
            assert!(file.rfind("</Frame>") < file.find("<Properties>"), "{file}");
        }
    }
}

#[test]
fn widgets_without_a_border_in_the_file_have_that_of_qlc_4() {
    use Border::{None, Sunken};
    for (name, expected) in [
        ("Frame", Sunken),
        ("Slider", Sunken),
        ("SpeedDial", Sunken),
        ("CueList", Sunken),
        ("XYPad", Sunken),
        ("Button", None),
        ("Label", None),
        ("Clock", None),
    ] {
        let show = open(&project("", &format!("<{name} ID=\"1\">{PLACE}</{name}>"))).show;
        assert_eq!(show.console[&WidgetId(1)].style.border, expected, "{name}");
    }
}

#[test]
fn the_size_of_an_old_console_becomes_that_of_the_first_page_of_qlc_5() {
    let file = format!(
        "<Workspace><Creator><Version>5.4.0</Version></Creator><Engine/><VirtualConsole>\
         <Frame Caption=\"\" ID=\"1\">{PLACE}</Frame><Frame Caption=\"\" ID=\"2\">{PLACE}</Frame>\
         <Properties><Size Width=\"800\" Height=\"600\"/></Properties></VirtualConsole></Workspace>"
    );
    let mut import = open(&file);
    let width = |show: &Show, id| show.console[&WidgetId(id)].area.width;
    assert_eq!((width(&import.show, 1), width(&import.show, 2)), (800, 50));
    import.show.console.get_mut(&WidgetId(1)).unwrap().area.width = 700;
    let again = open(&import.original.write(&import.show)).show;
    assert_eq!((width(&again, 1), width(&again, 2)), (700, 50));
}

#[test]
fn clocks_survive_an_edit() {
    let clock = |version: &str, clock: &str| {
        let function = r#"<Function ID="7" Type="Scene" Name="Look"/>"#;
        format!(
            "<Workspace><Creator><Version>{version}</Version></Creator><Engine>{function}</Engine>\
             <VirtualConsole><Frame Caption=\"\">{clock}</Frame></VirtualConsole></Workspace>"
        )
    };
    let read = |text: &str| {
        let import = read_project(text, &Library::default()).unwrap();
        assert!(import.skipped.is_empty(), "{:?}", import.skipped);
        import
    };
    let kind = |import: &Import| match &import.show.console[&WidgetId(1)].kind {
        WidgetKind::Clock(clock) => clock.clone(),
        other => panic!("{other:?}"),
    };
    let input = r#"<PlayPause><Key>P</Key><Input Universe="0" Channel="5"/></PlayPause><Reset/>"#;
    let plan = r#"<Schedule Function="7" Time="18:05:09"/>"#;
    let plan_5 =
        r#"<Schedule Function="7" StartTime="18:05:09" StopTime="19:00:00" WeekFlags="129"/>"#;
    let time = (18 * 60 + 5) * 60 + 9;
    for (version, attributes, inside, expected, enabled) in [
        ("4.14.3", r#"Type="Clock""#, plan, ClockKind::TimeOfDay, true),
        ("4.14.3", r#"Type="Stopwatch""#, input, ClockKind::Stopwatch, false),
        (
            "4.14.3",
            r#"Type="Countdown" Hours="30" Minutes="1" Seconds="2""#,
            input,
            ClockKind::Countdown(30 * 3600 + 62),
            false,
        ),
        ("5.4.0", r#"Type="Clock" Enable="False""#, plan_5, ClockKind::TimeOfDay, false),
        ("5.4.0", r#"Type="Countdown" Time="01:00:02""#, plan_5, ClockKind::Countdown(3602), true),
    ] {
        let text = clock(
            version,
            &format!("<Clock Caption=\"\" ID=\"1\" {attributes}>{PLACE}{inside}</Clock>"),
        );
        let mut import = read(&text);
        let mut own = kind(&import);
        assert_eq!((own.kind, own.enabled), (expected, enabled));
        if let Some(entry) = own.entries.first() {
            assert_eq!(entry.start, time);
            assert_eq!(entry.stop.is_some(), version == "5.4.0");
            assert_eq!((entry.days[0], entry.repeats), (version == "5.4.0", version == "5.4.0"));
        } else {
            assert_eq!(own.play.key.as_deref(), Some("P"));
            assert_eq!(own.play.control.unwrap().channel, 5);
        }
        own.enabled ^= true;
        own.entries.push(ClockEntry {
            function: FunctionId(7),
            start: 61,
            stop: Some(3600),
            days: [false, true, false, false, false, false, true],
            repeats: false,
        });
        import.show.console.get_mut(&WidgetId(1)).unwrap().kind = WidgetKind::Clock(own.clone());
        for original in [&import.original, &Original::default()] {
            let written = original.write(&import.show);
            assert_eq!(kind(&read(&written)), own, "{written}");
        }
    }
}

#[test]
fn xy_pads_of_qlc_5_keep_limits_between_whole_ones() {
    let file = format!(
        "<Workspace><Creator><Version>5.4.0</Version></Creator><VirtualConsole><Frame>{PLACE}\
         <XYPad ID=\"1\">{PLACE}<Window hMin=\"10.5\" hMax=\"100.4\" vMin=\"3\" vMax=\"255\"/>\
         <Preset ID=\"1\"><Type>FixtureGroup</Type><Name>A</Name><Fixture ID=\"9\" Head=\"0\"/></Preset>\
         <FloorPosition><Input Universe=\"0\" Channel=\"7\"/></FloorPosition>\
         </XYPad></Frame></VirtualConsole></Workspace>"
    );
    let import = open(&file);
    let WidgetKind::XyPad(pad) = &import.show.console[&WidgetId(1)].kind else {
        panic!("not an XY pad")
    };
    assert_eq!(pad.range, PadRange { x: (11, 100), y: (3, 256) });
    assert_eq!(import.skipped.len(), 2, "{:?}", import.skipped);
}

#[test]
fn an_edited_fader_of_qlc_5_keeps_the_other_controls() {
    let file = format!(
        "<Workspace><Creator><Version>5.4.0</Version></Creator><VirtualConsole><Frame>{PLACE}\
         <Slider ID=\"1\">{PLACE}<SliderMode Monitor=\"true\">Level</SliderMode>\
         <Input ID=\"0\" Universe=\"0\" Channel=\"7\"/><Input ID=\"1\" Universe=\"0\" Channel=\"8\"/>\
         </Slider></Frame></VirtualConsole></Workspace>"
    );
    let mut import = open(&file);
    let widget = import.show.console.get_mut(&WidgetId(1)).unwrap();
    let WidgetKind::Slider(slider) = &mut widget.kind else { panic!("not a slider") };
    slider.trigger.control.as_mut().unwrap().channel = 9;
    let again = open(&import.original.write(&import.show)).show;
    assert_eq!(again.console, import.show.console);
}

#[test]
fn nothing_new_takes_the_number_of_something_missing() {
    let scene = "<Function ID=\"1\" Type=\"Scene\" Name=\"\"><FixtureVal ID=\"9\">0,255</FixtureVal></Function>";
    let file = project(&format!("{DIMMERS}{scene}"), "");
    let mut import = open(&file.replacen("<Engine>", "<Engine Autostart=\"7\">", 1));
    let show = &mut import.show;
    let dimmers = Fixture { address: 100, ..show.fixtures[&FixtureId(0)].clone() };
    show.fixtures.insert(FixtureId(9), dimmers);
    let group = ChannelsGroup { channels: vec![(FixtureId(9), 1)], ..ChannelsGroup::default() };
    show.channels_groups.push((ChannelsGroupId(1), group));
    let look = Function { name: "New".into(), ..show.functions[&FunctionId(1)].clone() };
    show.functions.insert(FunctionId(7), look);
    let file = import.original.write(&import.show);
    let read =
        import.original.read_back(&import.show, &file, &library(), &Companion::default()).unwrap();
    assert_eq!(read.changed, [""; 0]);
    assert!(read.is_renumbered);
    assert_eq!((read.show.fixtures.len(), read.show.startup), (2, None));
    let added = *read.show.fixtures.keys().last().unwrap();
    assert_eq!(read.show.channels_groups[0].1.channels, [(added, 1)]);
    let FunctionKind::Scene(scene) = &read.show.functions[&FunctionId(1)].kind else {
        panic!("not a scene")
    };
    assert!(scene.values.is_empty(), "{scene:?}");
}

#[test]
fn widgets_keep_their_numbers() {
    let label = |name| format!("<Label Caption=\"{name}\">{PLACE}</Label>");
    let mut import = open(&project("", &["A", "B", "C"].map(label).concat()));
    let is_a = |widget: &Widget| widget.caption == "A";
    import.show.console.retain(|_, widget| !is_a(widget));
    let again = open(&import.original.write(&import.show)).show;
    assert!(again.console.keys().eq(import.show.console.keys()));
}

#[test]
fn says_that_an_edited_dial_of_qlc_5_is_not_complete() {
    let file = format!(
        "<Workspace><Creator><Version>5.4.0</Version></Creator><VirtualConsole><Frame>{PLACE}\
         <SpeedDial Caption=\"Speed\" ID=\"1\">{PLACE}<Visibility>1663</Visibility></SpeedDial>\
         </Frame></VirtualConsole></Workspace>"
    );
    let mut import = open(&file);
    let changed = |import: &Import| {
        let file = import.original.write(&import.show);
        import
            .original
            .read_back(&import.show, &file, &library(), &Companion::default())
            .unwrap()
            .changed
    };
    assert_eq!(changed(&import), [""; 0]);
    let widget = import.show.console.get_mut(&WidgetId(1)).unwrap();
    let WidgetKind::SpeedDial(dial) = &mut widget.kind else { panic!("not a dial") };
    dial.time = 900;
    assert_eq!(changed(&import), ["speeddial Speed"]);
}

#[test]
fn a_fixture_without_values_stays_in_its_scene() {
    let functions = "<Function ID=\"2\" Type=\"Scene\" Name=\"\"><FixtureVal ID=\"0\"/></Function>";
    let mut import = open(&project(&format!("{DIMMERS}{functions}"), ""));
    let values = |show: &Show| show.functions[&FunctionId(2)].scene().unwrap().values.clone();
    let empty = Values::from([(FixtureId(0), Default::default())]);
    assert_eq!(values(&import.show), empty);
    import.show.functions.get_mut(&FunctionId(2)).unwrap().name = "Changed".into();
    assert_eq!(values(&open(&import.original.write(&import.show)).show), empty);
}

const CHANNELS_GROUPS: &str = "\
    <ChannelsGroup ID=\"4\" Name=\"Both\" Value=\"100\" InputUniverse=\"1\" InputChannel=\"20\">0,0,0,1</ChannelsGroup>\
    <ChannelsGroup ID=\"0\" Name=\"Gone\" Value=\"0\">0,1,9,3</ChannelsGroup>\
    <ChannelsGroup ID=\"7\" Name=\"Empty\" Value=\"0\"/>";

#[test]
fn channels_groups_keep_their_order_and_change_alone() {
    let project = project(&format!("{DIMMERS}{CHANNELS_GROUPS}"), "");
    let mut import = open(&project);
    let (both, gone, empty) = (ChannelsGroupId(4), ChannelsGroupId(0), ChannelsGroupId(7));
    let group = ChannelsGroup {
        name: "Both".into(),
        channels: vec![(FixtureId(0), 0), (FixtureId(0), 1)],
        level: 100,
        input: Some(GroupInput { universe: 1, channel: 20 }),
    };
    assert_eq!(import.show.channels_groups[0], (both, group));
    assert_eq!(import.show.channels_groups[1].1.channels, [(FixtureId(0), 1)]);
    let skipped = Skipped::ChannelsGroup { name: "Gone".into(), count: 1 };
    assert_eq!(import.skipped, [skipped]);
    assert_eq!(outline(&import.original.write(&import.show)), outline(&project));

    import.show.channels_groups.rotate_left(1);
    import.show.channels_groups[2].1.name = "New".into();
    import.show.channels_groups[2].1.input = None;
    import.show.channels_groups[1].1.input = Some(GroupInput { universe: 2, channel: 131 });
    let new = ChannelsGroup { level: 7, ..import.show.channels_groups[1].1.clone() };
    import.show.channels_groups.push((ChannelsGroupId(8), new));
    let file = import.original.write(&import.show);
    let again = open(&file).show;
    assert_eq!(again.channels_groups, import.show.channels_groups);
    assert_eq!(
        again.channels_groups.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
        [gone, empty, both, ChannelsGroupId(8)]
    );
    assert!(file.contains(">0,1,9,3<"), "what was not edited stays: {file}");
}

const SIMPLE_DESK: &str = "<SimpleDesk><Engine><CueStack ID=\"3\">\
    <Speed FadeIn=\"1\" FadeOut=\"2\" Duration=\"4294967294\"/>\
    <Cue Name=\"First\"><Value Channel=\"0\">255</Value><Value Channel=\"513\">7</Value>\
    <Speed FadeIn=\"10\" FadeOut=\"20\" Duration=\"30\"/><Own/></Cue>\
    <Cue Name=\"Second\"/></CueStack></Engine></SimpleDesk>";

#[test]
fn cues_of_simple_desk_come_back() {
    let project = project("", "").replace("</Workspace>", &format!("{SIMPLE_DESK}</Workspace>"));
    let mut import = open(&project);
    assert_eq!(import.skipped, []);
    let stack = &import.show.cue_stacks[&CueStackId(3)];
    assert_eq!(stack.speed, Speed { fade_in: 1, fade_out: 2, duration: FOREVER });
    assert_eq!(stack.cues[0].speed, Speed { fade_in: 10, fade_out: 20, duration: 30 });
    assert_eq!(stack.cues[0].values, [(DmxChannel(0), 255), (DmxChannel(513), 7)].into());
    assert_eq!(stack.cues[1].name, "Second");
    assert_eq!(outline(&import.original.write(&import.show)), outline(&project));

    let stack = import.show.cue_stacks.get_mut(&CueStackId(3)).unwrap();
    stack.speed.fade_out = 9;
    stack.cues.swap(0, 1);
    stack.cues[1].values.insert(DmxChannel(1), 8);
    let copy = stack.clone();
    import.show.cue_stacks.insert(CueStackId(0), copy);
    let again = open(&import.original.write(&import.show)).show;
    assert_eq!(again.cue_stacks, import.show.cue_stacks);
    let new = open(&Original::default().write(&import.show)).show;
    assert_eq!(new.cue_stacks, import.show.cue_stacks);
    import.show.cue_stacks.clear();
    assert_eq!(open(&import.original.write(&import.show)).show.cue_stacks.len(), 0);
}

#[test]
fn of_channels_groups_with_one_number_the_last_counts() {
    let twice = "<ChannelsGroup ID=\"4\" Name=\"First\"/><ChannelsGroup ID=\"5\" Name=\"Other\"/>\
        <ChannelsGroup ID=\"4\" Name=\"Last\"/>";
    let mut import = open(&project(twice, ""));
    let names = |show: &Show| -> Vec<String> {
        show.channels_groups.iter().map(|(_, group)| group.name.clone()).collect()
    };
    assert_eq!(names(&import.show), ["Last", "Other"]);
    import.show.channels_groups.remove(0);
    assert_eq!(names(&open(&import.original.write(&import.show)).show), ["Other"]);
}

#[test]
fn scenes_keep_their_channels_groups() {
    let scenes = "<Function ID=\"1\" Type=\"Scene\" Name=\"\"><ChannelGroupsVal>7,200,9,1,4,0</ChannelGroupsVal></Function>\
        <Function ID=\"2\" Type=\"Scene\" Name=\"\"><ChannelGroups>4,7</ChannelGroups></Function>";
    let mut import = open(&project(&format!("{DIMMERS}{CHANNELS_GROUPS}{scenes}"), ""));
    let groups =
        |show: &Show, id| show.functions[&FunctionId(id)].scene().unwrap().channels_groups.clone();
    let (both, empty) = (ChannelsGroupId(4), ChannelsGroupId(7));
    assert_eq!(groups(&import.show, 1), [(empty, 200), (both, 0)], "9 does not exist");
    assert_eq!(groups(&import.show, 2), [(both, 0), (empty, 0)]);
    for id in [1, 2] {
        let function = import.show.functions.get_mut(&FunctionId(id)).unwrap();
        let FunctionKind::Scene(scene) = &mut function.kind else { panic!("not a scene") };
        scene.channels_groups = vec![(empty, 5)];
    }
    let again = open(&import.original.write(&import.show)).show;
    assert_eq!(again.functions, import.show.functions);
}

#[test]
fn a_copy_of_a_fixture_of_an_unknown_type_keeps_all_its_names() {
    let names = "<Manufacturer>Acme</Manufacturer><Model>Laser</Model><Mode>Small </Mode>";
    let fixture = format!(
        "<Fixture>{names}<ID>0</ID><Name>A</Name><Universe>0</Universe><Address>0</Address>\
         <Channels>4</Channels></Fixture>"
    );
    let mut import = read_project(&project(&fixture, ""), &Library::default()).unwrap();
    let copy = Fixture { address: 10, ..import.show.fixtures[&FixtureId(0)].clone() };
    import.show.fixtures.insert(FixtureId(1), copy);
    let file = import.original.write(&import.show);
    assert_eq!(file.matches("<Mode>Small </Mode>").count(), 2, "{file}");
}

#[test]
fn audio_triggers_survive_an_edit() {
    let project = |version: &str, inside: &str| {
        format!(
            "<Workspace><Creator><Version>{version}</Version></Creator><Engine>\
             <Fixture><Manufacturer>Generic</Manufacturer><Model>Generic</Model><Mode>Dimmer</Mode>\
             <ID>4</ID><Name>Lamps</Name><Universe>0</Universe><Address>0</Address>\
             <Channels>3</Channels></Fixture>\
             <Function ID=\"7\" Type=\"Scene\" Name=\"Look\"/></Engine><VirtualConsole>\
             <Frame Caption=\"\"><AudioTriggers Caption=\"Ears\" ID=\"1\" BarsNumber=\"5\">{PLACE}\
             {inside}</AudioTriggers><Button ID=\"2\" Caption=\"\">{PLACE}</Button></Frame>\
             </VirtualConsole></Workspace>"
        )
    };
    let read = |text: &str, skipped: &[Skipped]| {
        let import = read_project(text, &Library::default()).unwrap();
        assert_eq!(import.skipped, skipped);
        import
    };
    let kind = |import: &Import| match &import.show.console[&WidgetId(1)].kind {
        WidgetKind::AudioTriggers(triggers) => triggers.clone(),
        other => panic!("{other:?}"),
    };
    let bar = |name, index, rest: &str| {
        format!(
            "<{name} Name=\"{index}\" MinThreshold=\"10\" MaxThreshold=\"200\" Divisor=\"3\" \
             Index=\"{index}\" {rest}</{name}>"
        )
    };
    let channels = "Type=\"1\"><DMXChannels>4,0,4,2,4,3,9,1</DMXChannels>";
    let (function, widget) = ("Type=\"2\" FunctionID=\"7\">", "Type=\"3\" WidgetID=\"2\">");
    let lost = [Skipped::WidgetChannels { widget: "AudioTriggers Ears".into(), count: 2 }];
    let v4 = [
        "<Input Universe=\"0\" Channel=\"5\"/><Key>E</Key>".into(),
        bar("VolumeBar", 1000, channels),
        bar("SpectrumBar", 0, function),
        bar("SpectrumBar", 4, widget),
    ];
    let v5 = [
        "<Input ID=\"0\" Universe=\"0\" Channel=\"5\"/><Key ID=\"0\">E</Key>".into(),
        "<Input ID=\"1\" Universe=\"0\" Channel=\"6\"/>".into(),
        bar("Bar", 0, channels),
        bar("Bar", 1, function),
        bar("Bar", 5, widget),
    ];
    for (version, inside, scale, volume) in [
        ("4.14.3", v4.concat(), BandScale::Linear, None),
        ("5.4.0", v5.concat(), BandScale::Decibels, Some(6)),
    ] {
        let mut import = read(&project(version, &inside), &lost);
        let mut own = kind(&import);
        let channel = |trigger: &Trigger| trigger.control.map(|control| control.channel);
        assert_eq!((own.bands, own.scale), (5, scale));
        assert_eq!((channel(&own.toggle), channel(&own.volume)), (Some(5), volume));
        assert_eq!(own.toggle.key.as_deref(), Some("E"));
        assert_eq!(own.bars.keys().copied().collect::<Vec<_>>(), [0, 1, 5]);
        assert_eq!(
            own.bars[&0].drives,
            BarDrives::Channels(vec![(FixtureId(4), 0), (FixtureId(4), 2)])
        );
        assert_eq!(own.bars[&1].drives, BarDrives::Function(Some(FunctionId(7))));
        assert_eq!(own.bars[&5].drives, BarDrives::Widget(Some(WidgetId(2))));
        let bass = &own.bars[&1];
        assert_eq!((bass.low, bass.high, bass.divisor), (10, 200, 3));

        own.bars.get_mut(&1).unwrap().low = 11;
        own.bands = 6;
        import.show.console.get_mut(&WidgetId(1)).unwrap().kind =
            WidgetKind::AudioTriggers(own.clone());
        for original in [&import.original, &Original::default()] {
            let written = original.write(&import.show);
            assert_eq!(kind(&read(&written, &[])), own, "{written}");
        }
    }
}

#[test]
fn matrix_widgets_survive_an_edit() {
    let control = |id: u8, kind: &str, rest: &str| {
        format!("<Control ID=\"{id}\"><Type>{kind}</Type>{rest}</Control>")
    };
    let controls = [
        control(9, "Animation", "<Resource>Plain Color</Resource><Key>P</Key>"),
        control(2, "StartColor", "<Color>#ff8000</Color><Input Universe=\"0\" Channel=\"7\"/>"),
        control(3, "Color4Knob", "<Color>#00ff00</Color><Input Universe=\"0\" Channel=\"8\"/>"),
        control(4, "ResetColor5", "<Color>#000000</Color>"),
        control(5, "Animation", "<Resource>Dots</Resource><Property Name=\"size\">2</Property>"),
        control(6, "Text", "<Resource> Hello </Resource>"),
        control(7, "Animation", "<Resource>Audio Spectrum</Resource>"),
        // QLC+ does not save which picture, so its button does nothing.
        control(8, "Image", "<Resource>Logo</Resource>"),
    ];
    let text = format!(
        "<Workspace><Creator><Version>4.14.3</Version></Creator><Engine>\
         <Function ID=\"7\" Type=\"RGBMatrix\" Name=\"Look\"><Algorithm Type=\"Plain\"/></Function>\
         </Engine><VirtualConsole><Frame Caption=\"\"><Matrix Caption=\"Board\" ID=\"1\">{PLACE}\
         <Function ID=\"7\" InstantApply=\"true\"/><Visibility>9</Visibility>\
         <Input Universe=\"0\" Channel=\"5\"/>{}</Matrix></Frame></VirtualConsole></Workspace>",
        controls.concat()
    );
    let kind = |import: &Import| match &import.show.console[&WidgetId(1)].kind {
        WidgetKind::Matrix(matrix) => matrix.clone(),
        other => panic!("{other:?}"),
    };
    let mut library = Library::default();
    library.add_script("algo.name = \"Dots\";");
    let mut import = read_project(&text, &library).unwrap();
    let picture = Skipped::Unsupported { what: "VirtualConsole/Matrix/Image".into(), count: 1 };
    assert_eq!(import.skipped, [picture]);
    let mut own = kind(&import);
    assert_eq!(own.function, Some(FunctionId(7)));
    assert_eq!(own.fader.control.unwrap().channel, 5);
    assert_eq!(own.parts, [MatrixPart::Fader, MatrixPart::Colour(0)].into());
    let sets: Vec<_> = own.controls.iter().map(|control| control.sets.clone()).collect();
    let dots = PatternRef::Script("Dots".into());
    let hello = MatrixText {
        text: " Hello ".into(),
        motion: TextMotion::Horizontal,
        ..MatrixText::default()
    };
    let expected = [
        MatrixSetting::Colour(0, Some(0xff_8000)),
        MatrixSetting::Knob(3, Primary::Green),
        MatrixSetting::Colour(4, None),
        MatrixSetting::Pattern(dots, [("size".into(), "2".into())].into()),
        MatrixSetting::Pattern(PatternRef::Text(hello), Default::default()),
        MatrixSetting::Pattern(PatternRef::Sound, Default::default()),
        MatrixSetting::Pattern(PatternRef::Plain, Default::default()),
    ];
    assert_eq!(sets, expected, "in the order of their numbers");
    assert_eq!(own.controls[6].trigger.key.as_deref(), Some("P"));
    assert!(import.show.scripts.contains_key("Dots"), "so that the button works");

    own.controls.swap(0, 3);
    own.parts.insert(MatrixPart::Patterns);
    // QLC+ reads this as its own "true", because it only looks whether there is something.
    assert!(!own.waits);
    own.waits = true;
    import.show.console.get_mut(&WidgetId(1)).unwrap().kind = WidgetKind::Matrix(own.clone());
    let empty = Original::default();
    for original in [&import.original, &empty] {
        let written = original.write(&import.show);
        let again = read_project(&written, &library).unwrap();
        assert_eq!(kind(&again), own, "{written}");
        // Only the original has the picture.
        assert_eq!(again.skipped.is_empty(), std::ptr::eq(original, &empty), "{written}");
        assert_eq!(written.contains("<Resource>Logo</Resource>"), !again.skipped.is_empty());
    }
}

#[test]
fn a_matrix_button_without_its_script_stays_in_the_file() {
    let control = |id, name| {
        format!(
            "<Control ID=\"{id}\"><Type>Animation</Type><Color>#000000</Color>\
             <Resource>{name}</Resource></Control>"
        )
    };
    let text = format!(
        "<Workspace><Creator><Version>4.14.3</Version></Creator><VirtualConsole>\
         <Frame Caption=\"\"><Matrix Caption=\"Board\" ID=\"1\">{PLACE}{}{}</Matrix></Frame>\
         </VirtualConsole></Workspace>",
        control(1, "Waves"),
        control(2, "Dots")
    );
    let mut library = Library::default();
    library.add_script("algo.name = \"Dots\";");
    let mut import = read_project(&text, &library).unwrap();
    let waves = Skipped::Unsupported { what: "VirtualConsole/Matrix/Waves".into(), count: 1 };
    assert_eq!(import.skipped, [waves]);

    let board = import.show.console.get_mut(&WidgetId(1)).unwrap();
    let WidgetKind::Matrix(matrix) = &mut board.kind else { panic!("{board:?}") };
    let pattern = |name: &str| MatrixSetting::Pattern(PatternRef::Script(name.into()), [].into());
    let sets: Vec<_> = matrix.controls.iter().map(|control| control.sets.clone()).collect();
    assert_eq!(sets, [pattern("Dots")]);
    matrix.controls.clear();
    let written = import.original.write(&import.show);
    assert!(written.contains("<Resource>Waves</Resource>"), "{written}");
    assert!(!written.contains("<Resource>Dots</Resource>"), "{written}");
}

#[test]
fn texts_pictures_and_sound_of_matrices_survive_an_edit() {
    let matrix = |id: u32, algorithm: &str| {
        format!(
            "<Function ID=\"{id}\" Type=\"RGBMatrix\" Name=\"M\"><Speed FadeIn=\"0\" FadeOut=\"0\" \
             Duration=\"200\"/><Direction>Forward</Direction><RunOrder>Loop</RunOrder>{algorithm}\
             <Color Index=\"0\">4294901760</Color><ControlMode>RGB</ControlMode></Function>"
        )
    };
    let font = "Arial,6,-1,5,50,0,0,0,0,0";
    let text = MatrixText {
        text: " Hello ".into(),
        font: font.into(),
        motion: TextMotion::Vertical,
        shift: (0, -1),
    };
    let picture =
        MatrixPicture { file: "logo.png".into(), motion: PictureMotion::Pages, shift: (2, 0) };
    let new_text = " Q LIGHT CONTROLLER + ".to_owned();
    let new_text =
        MatrixText { text: new_text, motion: TextMotion::Horizontal, ..MatrixText::default() };
    let cases = [
        (
            format!(
                "<Algorithm Type=\"Text\"><Content> Hello </Content><Font>{font}</Font>\
                 <Animation>Vertical</Animation><Offset X=\"0\" Y=\"-1\"/></Algorithm>"
            ),
            PatternRef::Text(text),
        ),
        (
            "<Algorithm Type=\"Image\"><Filename>logo.png</Filename>\
             <Animation>Animation</Animation><Offset X=\"2\" Y=\"0\"/></Algorithm>"
                .into(),
            PatternRef::Picture(picture),
        ),
        ("<Algorithm Type=\"Audio\"/>".into(), PatternRef::Sound),
        ("<Algorithm Type=\"Text\"/>".into(), PatternRef::Text(new_text)),
    ];
    let file: String = (1..).zip(&cases).map(|(id, (file, _))| matrix(id, file)).collect();
    let mut import = open(&project(&file, ""));
    for (id, (_, expected)) in (1..).zip(&cases) {
        let function = import.show.functions.get_mut(&FunctionId(id)).unwrap();
        let FunctionKind::Matrix(matrix) = &mut function.kind else { panic!("no matrix") };
        assert_eq!(matrix.pattern, *expected);
        matrix.backward = true;
    }
    for original in [&import.original, &Original::default()] {
        let file = original.write(&import.show);
        assert_eq!(open(&file).show.functions, import.show.functions);
        for (algorithm, _) in &cases[..3] {
            let compact =
                |file: &str| file.split_inclusive('>').map(str::trim_start).collect::<String>();
            assert!(compact(&file).contains(&compact(algorithm)), "{algorithm} is not in {file}");
        }
    }
}

#[test]
fn the_grand_master_is_saved() {
    let file = project(DIMMERS, "").replace(
        "</VirtualConsole>",
        "<Properties><Size Width=\"800\" Height=\"600\"/><GrandMaster Visible=\"0\" ChannelMode=\"All\" \
         ValueMode=\"Limit\" SliderMode=\"Inverted\"><Input Universe=\"4\" Channel=\"56\"/></GrandMaster>\
         </Properties></VirtualConsole>",
    );
    let mut import = open(&file);
    let (all_channels, limits, inverted, hidden) = (true, true, true, true);
    let master = GrandMaster { all_channels, limits, inverted, hidden, control: Some((4, 56)) };
    assert_eq!(import.show.grand_master, master);
    for master in [
        GrandMaster::default(),
        GrandMaster { control: Some((1, 2)), ..master },
        GrandMaster { control: None, ..master },
    ] {
        import.show.grand_master = master;
        for original in [&import.original, &Original::default()] {
            let file = original.write(&import.show);
            assert_eq!(open(&file).show.grand_master, master, "{file}");
        }
    }
}

#[test]
fn solo_frames_of_qlc_5_keep_what_they_do_with_others() {
    let solo = |inside| format!("<SoloFrame Caption=\"\" ID=\"1\">{PLACE}{inside}</SoloFrame>");
    let elsewhere = |show: &Show| {
        let frame = show.console.values().find_map(|widget| widget.frame()?.solo);
        frame.unwrap().elsewhere
    };
    let excludes = "<ExcludeMonitored>True</ExcludeMonitored>";
    let version_4 = open(&project("", &solo(excludes)));
    assert_eq!(elsewhere(&version_4.show), Elsewhere::GoesOn);
    for (inside, read, wanted) in [
        ("", Elsewhere::Stops, Elsewhere::OnlyStartupStops),
        (excludes, Elsewhere::OnlyStartupStops, Elsewhere::Stops),
    ] {
        let file = project("", &solo(inside)).replace("4.14.3", "5.4.0");
        let mut import = open(&file);
        assert_eq!(elsewhere(&import.show), read);
        for widget in import.show.console.values_mut() {
            if let WidgetKind::Frame(Frame { solo: Some(solo), .. }) = &mut widget.kind {
                solo.elsewhere = wanted;
            }
        }
        let file = import.original.write(&import.show);
        assert_eq!(elsewhere(&open(&file).show), wanted, "{file}");
    }

    let mut import = open(&project("", &solo("")));
    for widget in import.show.console.values_mut() {
        if let WidgetKind::Frame(Frame { solo: Some(solo), .. }) = &mut widget.kind {
            solo.elsewhere = Elsewhere::Stops;
        }
    }
    assert_eq!(differences(&import).len(), 1, "version 4 cannot save it");
}

#[test]
fn a_universe_keeps_how_it_passes_on_its_input() {
    use Passthrough::{Highest, Input, Latest};
    let universe = |mode: &str| {
        let map = "<InputOutputMap><Universe Name=\"One\" ID=\"0\" Passthrough=\"MODE\"/>";
        project(&(map.replace("MODE", mode) + "</InputOutputMap>"), "")
    };
    let read = |file: &str| open(file).show.universes[&0].passthrough;
    for (text, mode) in [
        ("True", Some(Highest)),
        ("1", Some(Highest)),
        ("HTP", Some(Highest)),
        ("LTP", Some(Latest)),
        ("Overwrite", Some(Input)),
        ("False", None),
    ] {
        assert_eq!(read(&universe(text)), mode, "{text}");
    }
    let unknown = open(&universe("Other"));
    assert_eq!(unknown.show.universes[&0].passthrough, None);
    assert_eq!(unknown.skipped.len(), 1);
    for (version, mode, text) in [
        ("4.14.3", Some(Highest), Some("True")),
        ("5.4.0", Some(Highest), Some("HTP")),
        ("5.4.0", Some(Latest), Some("LTP")),
        ("5.4.0", Some(Input), Some("Overwrite")),
        ("4.14.3", Some(Latest), None),
        ("5.4.0", None, None),
    ] {
        let mut import = open(&universe("False").replace("4.14.3", version));
        import.show.universes.get_mut(&0).unwrap().passthrough = mode;
        let file = import.original.write(&import.show);
        let wanted = text.map(|text| format!("Passthrough=\"{text}\""));
        assert_eq!(wanted.is_some_and(|wanted| file.contains(&wanted)), text.is_some(), "{file}");
        let is_kept = mode.is_none() || text.is_some();
        assert_eq!(differences(&import).is_empty(), is_kept, "{version} {mode:?}");
    }
}

#[test]
fn sliders_of_qlc_5_stay_what_they_are() {
    let element = |id, inside| {
        format!(
            "<Slider Caption=\"\" ID=\"{id}\" InvertedAppearance=\"false\">{PLACE}{inside}</Slider>"
        )
    };
    let functions = "<Function ID=\"1\" Type=\"Collection\" Name=\"\"/>\
        <Function ID=\"2\" Type=\"Collection\" Name=\"\"/>";
    let function = "<SliderMode ValueDisplayStyle=\"Exact\">Adjust</SliderMode><Level LowLimit=\"0\" \
        HighLimit=\"255\" Value=\"0\"/><Adjust Attribute=\"0\" Function=\"1\"/><Flash>\
        <Input Universe=\"0\" Channel=\"3\"/></Flash>";
    let master = "<SliderMode ValueDisplayStyle=\"Exact\">GrandMaster</SliderMode>";
    let console = element(1, function) + &element(2, master);
    let file = project(functions, &console).replace("4.14.3", "5.4.0");
    let mut import = open(&file);
    let drives = |show: &Show, id| match &show.console[&WidgetId(id)].kind {
        WidgetKind::Slider(slider) => slider.drives.clone(),
        other => panic!("{other:?}"),
    };
    let SliderDrives::Function { function, flash } = drives(&import.show, 1) else {
        panic!("another kind")
    };
    assert_eq!(function, Some(FunctionId(1)));
    assert_eq!(flash.unwrap().control.unwrap().channel, 3);
    assert_eq!(drives(&import.show, 2), SliderDrives::GrandMaster);

    let WidgetKind::Slider(slider) = &mut import.show.console.get_mut(&WidgetId(1)).unwrap().kind
    else {
        panic!("not a slider")
    };
    slider.drives = SliderDrives::Function { function: Some(FunctionId(2)), flash: None };
    import.show.console.get_mut(&WidgetId(2)).unwrap().caption = "Master".into();
    let file = import.original.write(&import.show);
    assert_eq!(open(&file).show.console, import.show.console, "{file}");
    assert!(file.contains("Adjust Attribute=\"0\" Function=\"2\""), "{file}");

    // Older files of version 5 still have what version 4 writes, and other attributes are not read.
    let old = "<SliderMode>Playback</SliderMode><Playback><Function>1</Function></Playback>";
    let other = "<SliderMode>Adjust</SliderMode><Adjust Attribute=\"3\" Function=\"1\"/><Flash>\
        <Input Universe=\"0\" Channel=\"3\"/></Flash>";
    for (inside, kept) in [(old, "<Function>1</Function>"), (other, "Attribute=\"3\"")] {
        let file = project(functions, &element(1, inside)).replace("4.14.3", "5.4.0");
        let mut import = open(&file);
        let widget = import.show.console.get_mut(&WidgetId(1)).unwrap();
        widget.caption = "Name".into();
        let named = import.original.write(&import.show);
        assert!(named.contains(kept), "{named}");
        let widget = import.show.console.get_mut(&WidgetId(1)).unwrap();
        let WidgetKind::Slider(slider) = &mut widget.kind else { panic!("not a slider") };
        slider.drives = SliderDrives::Function { function: Some(FunctionId(2)), flash: None };
        let file = import.original.write(&import.show);
        assert_eq!(open(&file).show.console, import.show.console, "{file}");
    }
}

#[test]
fn a_show_without_widgets_keeps_its_console() {
    let file = format!("<Workspace><Engine>{DIMMERS}</Engine></Workspace>");
    let mut import = open(&file);
    assert!(!import.original.write(&import.show).contains("VirtualConsole"));
    import.show.grand_master = GrandMaster { control: Some((1, 2)), ..GrandMaster::default() };
    let master = import.show.grand_master;
    assert_eq!(open(&import.original.write(&import.show)).show.grand_master, master);
    import.show.grand_master = GrandMaster::default();
    import.show.console_size = ConsoleSize { width: 800, height: 600 };
    let again = open(&import.original.write(&import.show)).show;
    assert_eq!(again.console_size, import.show.console_size);
}

#[test]
fn names_a_script_that_is_another_one_in_the_library() {
    let mut import = open(SHOW);
    let (name, source) = import.show.scripts.first_key_value().unwrap();
    let (name, other) = (name.clone(), format!("{source}// changed"));
    import.show.scripts.insert(name.clone(), other.into());
    let expected = format!("matrix script {name}, which is another one in the library");
    assert_eq!(differences(&import), [expected]);
}
