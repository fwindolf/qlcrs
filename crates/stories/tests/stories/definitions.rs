//! Stories about types of fixtures: where they come from, and the window that makes and changes them.

use std::panic::RefUnwindSafe;
use std::path::PathBuf;
use std::{env, fs, process};

use gpui_kit::TestAppContext;
use qlcrs_core::{
    Alias, Capability, ChannelDef, ChannelGroup, Colour, FixtureDef, FixtureMode, Shows,
};
use qlcrs_qlc::{read_fixture, write_fixture};
use qlcrs_ui::testing::{Screen, beam, have_old_beam, own_library};

use crate::window::{
    add, choose, choose_type, click, in_fixtures, is_there, sees, turn_to, type_into, until_there,
};
use crate::{Test, tests};

pub fn tests() -> Vec<Test> {
    tests![
        library_of_user,
        library_types_win,
        import_fixture_type,
        library_offline,
        library_update,
        library_update_keeps_shows,
        library_search_online,
        library_back_to_qlc4,
        new_fixture_type,
        new_type_while_adding,
        offer_fixture_type,
        open_fixture_type,
        edit_physical,
        add_type_channel,
        channel_presets,
        edit_capabilities but "the scene editor does not offer them yet",
        capabilities_overlap,
        capability_wizard,
        copy_type_channel,
        edit_mode,
        clone_mode,
        edit_heads,
        channel_acts_on,
        alias_channel but "the scene editor does not show the other channel yet",
        mode_physical,
    ]
}

const PHYSICAL: usize = 1;
const CHANNELS: usize = 2;
const MODES: usize = 3;
const ALIASES: usize = 4;

/// The folder for own fixtures of a story, which is gone after it.
struct Own(PathBuf);

impl Own {
    fn of(story: &str) -> Self {
        Self(own_library(&format!("qlcrs-ui-{story}-{}", process::id())))
    }

    fn types(&self) -> Vec<FixtureDef> {
        let Ok(files) = fs::read_dir(self.folder()) else { return Vec::new() };
        let read = |path| read_fixture(&fs::read_to_string(path).unwrap()).unwrap();
        files.map(|file| read(file.unwrap().path())).collect()
    }

    fn folder(&self) -> PathBuf {
        self.0.join(if cfg!(any(windows, target_os = "macos")) { "Fixtures" } else { "fixtures" })
    }

    fn put(&self, def: &FixtureDef) {
        fs::create_dir_all(self.folder()).unwrap();
        fs::write(self.folder().join("own.qxf"), write_fixture(def)).unwrap();
    }
}

impl Drop for Own {
    fn drop(&mut self) {
        // Not every story saves something.
        _ = fs::remove_dir_all(&self.0);
    }
}

fn lamp(model: &str, channels: &[&str]) -> FixtureDef {
    let channels =
        channels.iter().map(|name| ChannelDef { name: (*name).into(), ..ChannelDef::default() });
    let channels: Vec<_> = channels.collect();
    FixtureDef {
        manufacturer: "Maker".into(),
        model: model.into(),
        kind: "Other".into(),
        modes: vec![FixtureMode {
            name: "All".into(),
            channels: (0..channels.len()).collect(),
            ..FixtureMode::default()
        }],
        channels,
        ..FixtureDef::default()
    }
}

/// Edits this type, and gives what "Save" put into the library.
fn edited(
    name: &str,
    def: &FixtureDef,
    story: impl Fn(&Screen, &mut TestAppContext) + RefUnwindSafe,
) -> FixtureDef {
    let own = Own::of(name);
    own.put(def);
    in_fixtures(name, |screen, cx| {
        choose_type(screen, "mine", "type Maker/Mine", cx);
        screen.click("edit-type", cx);
        until_there(screen, "save-definition", cx);
        story(screen, cx);
        save(screen, cx);
    });
    own.types().remove(0)
}

fn save(screen: &Screen, cx: &mut TestAppContext) {
    screen.click("save-definition", cx);
    screen.settle(cx);
    assert!(!is_there(screen, "save-definition", cx), "it is not saved");
}

/// Chooses by typing a part of the name.
fn search(screen: &Screen, field: &'static str, text: &str, cx: &mut TestAppContext) {
    screen.click(field, cx);
    screen.write(text, cx);
    screen.settle(cx);
    choose(screen, 1, cx);
}

fn names(def: &FixtureDef, mode: usize) -> Vec<&str> {
    def.modes[mode].channels.iter().map(|&at| def.channels[at].name.as_str()).collect()
}

fn library_of_user() {
    let name = "story-own-type";
    let own = Own::of(name);
    own.put(&lamp("Mine", &["Glow"]));
    in_fixtures(name, |screen, cx| {
        choose_type(screen, "mine", "type Maker/Mine", cx);
        assert_eq!(add(screen, 1, cx)[0].name, "Mine");
    });
}

fn library_types_win() {
    let name = "story-own-wins";
    let own = Own::of(name);
    own.put(&lamp("Spot", &["Glow"]));
    in_fixtures(name, |screen, cx| {
        choose_type(screen, "spot", "type Maker/Spot", cx);
        assert_eq!(add(screen, 1, cx)[0].mode, "All");
    });
}

fn import_fixture_type() {
    let name = "story-import-type";
    let (own, file) =
        (Own::of(name), env::temp_dir().join(format!("{name}-{}.qxf", process::id())));
    fs::write(&file, write_fixture(&lamp("From a friend", &["Glow"]))).unwrap();
    let chosen = file.clone();
    in_fixtures(name, move |screen, cx| {
        screen.click("add-fixture", cx);
        screen.settle(cx);
        screen.click("open-type", cx);
        let chosen = chosen.clone();
        cx.simulate_path_prompt_response(move |_| Some(vec![chosen]));
        until_there(screen, "save-definition", cx);
        save(screen, cx);
        assert_eq!(add(screen, 1, cx)[0].name, "From a friend");
    });
    assert_eq!(own.types(), [lamp("From a friend", &["Glow"])]);
    fs::remove_file(file).unwrap();
}

/// Makes a type with one channel in one mode.
fn make(screen: &Screen, cx: &mut TestAppContext) {
    screen.click("add-fixture", cx);
    screen.settle(cx);
    screen.click("new-type", cx);
    until_there(screen, "save-definition", cx);
    for (field, text) in
        [("def-manufacturer", "Acme"), ("def-model", "Lamp"), ("def-author", "Anna")]
    {
        type_into(screen, field, text, cx);
    }
    screen.click("def-type", cx);
    choose(screen, 1, cx);
    turn_to(screen, "def-tabs", CHANNELS, cx);
    screen.click("add-channel", cx);
    screen.write("Glow", cx);
    turn_to(screen, "def-tabs", MODES, cx);
    screen.click("add-mode", cx);
    screen.write("Short", cx);
    screen.click("add-to-mode", cx);
    choose(screen, 1, cx);
}

fn new_fixture_type() {
    let name = "story-new-type";
    let own = Own::of(name);
    in_fixtures(name, |screen, cx| {
        screen.click("add-fixture", cx);
        screen.settle(cx);
        screen.click("new-type", cx);
        until_there(screen, "save-definition", cx);
        // It says what is missing, and stays open.
        screen.click("save-definition", cx);
        screen.settle(cx);
        assert!(is_there(screen, "def-note", cx));
        screen.press(&["escape"], cx);
        assert!(!is_there(screen, "save-definition", cx), "nothing was entered yet");
        screen.press(&["escape"], cx);
        make(screen, cx);
        screen.press(&["escape"], cx);
        assert!(sees(screen, "Don't save", cx), "asks first");
        click(screen, "Save", cx);
        screen.settle(cx);
        assert!(!is_there(screen, "save-definition", cx));
    });
    let def = own.types().remove(0);
    let about = (def.manufacturer.as_str(), def.model.as_str(), def.kind.as_str());
    assert_eq!((about, def.author.as_str()), (("Acme", "Lamp", "Scanner"), "Anna"));
    assert_eq!(names(&def, 0), ["Glow"]);
}

fn new_type_while_adding() {
    let name = "story-type-adding";
    let _own = Own::of(name);
    in_fixtures(name, |screen, cx| {
        make(screen, cx);
        save(screen, cx);
        let new = add(screen, 1, cx).remove(0);
        assert_eq!((new.name.as_str(), new.mode.as_str()), ("Lamp", "Short"));
    });
}

/// The version of the type "Beam" that the show has.
fn of_show(screen: &Screen, cx: &mut TestAppContext) -> FixtureDef {
    screen.session.read_with(cx, |session, _| {
        let mut all = session.now().show.definitions.values();
        (**all.find(|def| def.model == "Beam").unwrap()).clone()
    })
}

fn library_offline() {
    let name = "story-offline";
    let _own = Own::of(name);
    have_old_beam(name);
    in_fixtures(name, |screen, cx| {
        // Without a word to the repository.
        choose_type(screen, "beam", "type Maker/Beam", cx);
        add(screen, 1, cx);
        assert_eq!(of_show(screen, cx), beam("Beam", false));
    });
}

fn library_update() {
    let name = "story-update";
    let _own = Own::of(name);
    have_old_beam(name);
    in_fixtures(name, |screen, cx| {
        screen.click("add-fixture", cx);
        screen.settle(cx);
        screen.click("update-library", cx);
        screen.settle(cx);
        assert!(sees(screen, "online Maker/Maker-Beam.qxf", cx), "it changed");
        turn_to(screen, "update-tabs", 1, cx);
        assert!(sees(screen, "online Maker/Maker-Blinder.qxf", cx), "it is new");
        // Nothing has changed so far.
        screen.press(&["escape"], cx);
        screen.press(&["escape"], cx);
        choose_type(screen, "beam", "type Maker/Beam", cx);
        screen.click("update-library", cx);
        screen.settle(cx);
        screen.press(&["enter"], cx);
        screen.settle(cx);
        screen.press(&["escape"], cx);
        choose_type(screen, "blin", "type Maker/Blinder", cx);
        screen.press(&["escape"], cx);
        choose_type(screen, "beam", "type Maker/Beam", cx);
        add(screen, 1, cx);
        assert_eq!(of_show(screen, cx), beam("Beam", true));
    });
}

fn library_update_keeps_shows() {
    let name = "story-update-keeps";
    let _own = Own::of(name);
    have_old_beam(name);
    in_fixtures(name, |screen, cx| {
        choose_type(screen, "beam", "type Maker/Beam", cx);
        add(screen, 1, cx);
        for (agrees, version) in [(false, false), (true, true)] {
            screen.click("add-fixture", cx);
            screen.settle(cx);
            screen.click("update-library", cx);
            screen.settle(cx);
            assert!(is_there(screen, ("moves", 0_usize), cx), "it says what moves");
            if agrees {
                screen.click("new-version", cx);
            }
            screen.press(&["enter"], cx);
            screen.settle(cx);
            screen.press(&["escape"], cx);
            assert_eq!(of_show(screen, cx), beam("Beam", version));
        }
    });
}

fn library_search_online() {
    let name = "story-search-online";
    let own = Own::of(name);
    have_old_beam(name);
    in_fixtures(name, |screen, cx| {
        screen.click("add-fixture", cx);
        screen.settle(cx);
        screen.write("blinder", cx);
        screen.click("search-online", cx);
        screen.settle(cx);
        click(screen, "download Maker/Maker-Blinder.qxf", cx);
        screen.settle(cx);
        assert_eq!(add(screen, 1, cx)[0].name, "Blinder");
    });
    let loaded = fs::read_dir(own.0.join("loaded")).unwrap();
    assert_eq!(loaded.count(), 2, "only this one came to the older one");
}

fn offer_fixture_type() {
    let name = "story-offer-type";
    let own = Own::of(name);
    let mut def = lamp("Mine", &["Glow"]);
    def.channels[0].capabilities =
        vec![Capability { max: 255, name: "Dark to bright".into(), ..Capability::default() }];
    def.physical.watts = 50;
    (def.physical.width_mm, def.physical.height_mm, def.physical.depth_mm) = (100, 100, 100);
    own.put(&def);
    in_fixtures(name, |screen, cx| {
        choose_type(screen, "mine", "type Maker/Mine", cx);
        screen.click("edit-type", cx);
        until_there(screen, "save-definition", cx);
        screen.click("offer-definition", cx);
        screen.settle(cx);
        assert!(sees(screen, "The author is missing.", cx));
        screen.press(&["enter"], cx);
        screen.settle(cx);
        assert_eq!(cx.opened_url(), None, "not before it is complete");
        screen.press(&["escape"], cx);
        type_into(screen, "def-author", "Anna", cx);
        screen.click("offer-definition", cx);
        screen.settle(cx);
        screen.press(&["enter"], cx);
        screen.settle(cx);
        // The rest happens there, with the account of the user.
        let page = cx.opened_url().unwrap();
        assert!(page.ends_with("resources/fixtures?filename=Maker/Maker-Mine.qxf"), "{page}");
        let copied = cx.read_from_clipboard().and_then(|it| it.text()).unwrap();
        let expected = FixtureDef { author: "Anna".into(), ..def.clone() };
        assert_eq!(read_fixture(&copied).unwrap(), expected);
    });
}

fn library_back_to_qlc4() {
    let name = "story-type-beside";
    let _own = Own::of(name);
    let folder = env::temp_dir().join(format!("{name}-{}", process::id()));
    fs::create_dir_all(&folder).unwrap();
    let project = folder.join("show.qxw");
    let chosen = project.clone();
    in_fixtures(name, move |screen, cx| {
        make(screen, cx);
        save(screen, cx);
        add(screen, 1, cx);
        screen.click("save-as", cx);
        cx.run_until_parked();
        let chosen = chosen.clone();
        cx.simulate_new_path_selection(move |_| Some(chosen));
        screen.wait(cx, |session| session.own_project().is_some());
    });
    let files = fs::read_dir(&folder).unwrap().map(|file| file.unwrap().path());
    let types: Vec<_> =
        files.filter(|file| file.extension().is_some_and(|it| it == "qxf")).collect();
    let def = read_fixture(&fs::read_to_string(&types[0]).unwrap()).unwrap();
    assert_eq!((types.len(), def.model.as_str()), (1, "Lamp"));
    fs::remove_dir_all(folder).unwrap();
}

fn open_fixture_type() {
    let mut def = lamp("Mine", &["Glow", "Spin"]);
    def.physical.lumens = 1200;
    def.channels[1].capabilities =
        vec![Capability { min: 3, max: 9, name: "Slow".into(), ..Capability::default() }];
    let new = edited("story-open-type", &def, |screen, cx| {
        turn_to(screen, "def-tabs", CHANNELS, cx);
        type_into(screen, "channel-name", "Light", cx);
    });
    def.channels[0].name = "Light".into();
    assert_eq!(new, def);
}

fn edit_physical() {
    let def = edited("story-physical", &lamp("Mine", &["Glow"]), |screen, cx| {
        turn_to(screen, "def-tabs", PHYSICAL, cx);
        for (field, text) in [
            ("bulb", "LED"),
            ("lumens", "800"),
            ("most-degrees", "25.5"),
            ("pan-degrees", "540"),
            ("tilt-degrees", "1200"),
            ("weight", "3,75"),
            ("width", "300"),
            ("watts", "60"),
        ] {
            type_into(screen, field, text, cx);
        }
        screen.click("connector-list", cx);
        choose(screen, 1, cx);
    });
    let physical = &def.physical;
    assert_eq!((physical.bulb.as_str(), physical.lumens, physical.watts), ("LED", 800, 60));
    assert_eq!((physical.pan_degrees, physical.tilt_degrees), (540, 999), "no head turns further");
    assert_eq!((physical.beam_degrees.1, physical.weight_kg), (25.5, 3.75));
    assert_eq!((physical.width_mm, physical.connector.as_str()), (300, "3-pin"));
}

fn add_type_channel() {
    let def = edited("story-type-channel", &lamp("Mine", &["Glow"]), |screen, cx| {
        turn_to(screen, "def-tabs", CHANNELS, cx);
        screen.click("add-channel", cx);
        screen.write("Warm", cx);
        screen.click("channel-type", cx);
        // From "Intensity", over "Red", "Green", "Blue", "Cyan", "Magenta" and "Yellow".
        choose(screen, 7, cx);
        screen.click("channel-role", cx);
        choose(screen, 1, cx);
        type_into(screen, "channel-default", "12", cx);
        turn_to(screen, "def-tabs", MODES, cx);
        screen.click("add-to-mode", cx);
        choose(screen, 1, cx);
    });
    let new = &def.channels[1];
    assert_eq!((new.name.as_str(), new.group), ("Warm", ChannelGroup::Intensity));
    assert_eq!((new.colour, new.fine, new.default), (Some(Colour::Amber), true, 12));
    assert_eq!(names(&def, 0), ["Glow", "Warm"]);
}

fn channel_presets() {
    let def = edited("story-presets", &lamp("Mine", &["Glow"]), |screen, cx| {
        turn_to(screen, "def-tabs", CHANNELS, cx);
        search(screen, "channel-preset", "PositionPanFine", cx);
    });
    let channel = &def.channels[0];
    assert_eq!((channel.name.as_str(), channel.preset.as_str()), ("Glow", "PositionPanFine"));
    assert_eq!((channel.group, channel.fine), (ChannelGroup::Pan, true));
    let all = channel.all_capabilities();
    assert_eq!((all.len(), all[0].min, all[0].max), (1, 0, 255));
}

fn edit_capabilities() {
    let def = edited("story-ranges", &lamp("Mine", &["Wheel"]), |screen, cx| {
        turn_to(screen, "def-tabs", CHANNELS, cx);
        screen.click("add-capability", cx);
        screen.write("9", cx);
        type_into(screen, "capability-name", "Red", cx);
        search(screen, "capability-preset", "ColorMacro", cx);
        screen.click("first-colour", cx);
        type_into(screen, "colour-code", "#ff0000", cx);
        screen.press(&["enter"], cx);
        screen.click("add-capability", cx);
        screen.write("19", cx);
        type_into(screen, "capability-name", "Flash", cx);
        search(screen, "capability-preset", "StrobeFrequency", cx);
        type_into(screen, "first-value", "2,5", cx);
        screen.click("add-capability", cx);
        type_into(screen, "capability-name", "Star", cx);
        search(screen, "capability-preset", "GoboMacro", cx);
        screen.click("gobo-picture", cx);
        cx.simulate_path_prompt_response(|_| Some(vec!["/pictures/star.png".into()]));
        cx.run_until_parked();
    });
    let ranges = &def.channels[0].capabilities;
    let places: Vec<_> = ranges.iter().map(|it| (it.min, it.max, it.name.as_str())).collect();
    assert_eq!(places, [(0, 9, "Red"), (10, 19, "Flash"), (20, 255, "Star")]);
    let shows: Vec<_> = ranges.iter().map(|it| it.shows.clone().unwrap()).collect();
    let picture = Shows::Picture("/pictures/star.png".into());
    assert_eq!(shows, [Shows::Colour(0xff_00_00, None), Shows::Value(2.5, None), picture]);
}

fn capabilities_overlap() {
    let mut def = lamp("Mine", &["Wheel"]);
    let range = |min, max| Capability { min, max, name: "Range".into(), ..Capability::default() };
    def.channels[0].capabilities = vec![range(0, 9), range(10, 19)];
    let new = edited("story-overlap", &def, |screen, cx| {
        turn_to(screen, "def-tabs", CHANNELS, cx);
        type_into(screen, "capability-max", "12", cx);
        assert!(is_there(screen, "capabilities-overlap", cx));
        screen.click("save-definition", cx);
        screen.settle(cx);
        assert!(is_there(screen, "save-definition", cx), "it is not accepted");
        type_into(screen, "capability-max", "8", cx);
        assert!(!is_there(screen, "capabilities-overlap", cx));
    });
    assert_eq!(new.channels[0].capabilities, [range(0, 8), range(10, 19)]);
}

fn capability_wizard() {
    let def = edited("story-wizard", &lamp("Mine", &["Wheel"]), |screen, cx| {
        turn_to(screen, "def-tabs", CHANNELS, cx);
        screen.click("capability-wizard", cx);
        type_into(screen, "row-start", "16", cx);
        type_into(screen, "row-width", "8", cx);
        type_into(screen, "row-amount", "3", cx);
        type_into(screen, "row-name", "Gobo #", cx);
        screen.press(&["enter"], cx);
    });
    let ranges = def.channels[0].capabilities.iter();
    let ranges: Vec<_> = ranges.map(|it| (it.min, it.max, it.name.as_str())).collect();
    assert_eq!(ranges, [(16, 23, "Gobo 1"), (24, 31, "Gobo 2"), (32, 39, "Gobo 3")]);
}

fn copy_type_channel() {
    let mut def = lamp("Other", &["Wheel"]);
    let all = Capability { min: 0, max: 255, name: "All".into(), ..Capability::default() };
    def.channels[0].capabilities = vec![all.clone()];
    let name = "story-copy-channel";
    let own = Own::of(name);
    own.put(&def);
    in_fixtures(name, |screen, cx| {
        choose_type(screen, "other", "type Maker/Other", cx);
        screen.click("edit-type", cx);
        until_there(screen, "save-definition", cx);
        turn_to(screen, "def-tabs", CHANNELS, cx);
        screen.click("copy-channel", cx);
        screen.click("paste-channel", cx);
        save(screen, cx);
        // Also into another type.
        screen.press(&["escape"], cx);
        make(screen, cx);
        turn_to(screen, "def-tabs", CHANNELS, cx);
        screen.click("paste-channel", cx);
        save(screen, cx);
    });
    let mut types = own.types();
    types.sort_by_key(|def| def.channels.len() + usize::from(def.model == "Other"));
    for (def, known) in types.iter().zip(["Glow", "Wheel"]) {
        let name = if known == "Wheel" { "Wheel 1" } else { "Wheel" };
        assert_eq!([&def.channels[0].name, &def.channels[1].name], [known, name]);
        assert_eq!(def.channels[1].capabilities, std::slice::from_ref(&all));
    }
}

fn edit_mode() {
    let mut def = lamp("Mine", &["A", "B", "C"]);
    def.modes[0].channels = vec![0];
    let new = edited("story-edit-mode", &def, |screen, cx| {
        turn_to(screen, "def-tabs", MODES, cx);
        type_into(screen, "mode-name", "Long", cx);
        screen.click("add-to-mode", cx);
        choose(screen, 1, cx);
        screen.click(("mode-channel", 2usize), cx);
        screen.click("raise-channel", cx);
        screen.click(("mode-channel", 0usize), cx);
        screen.click("remove-from-mode", cx);
    });
    assert_eq!((new.modes[0].name.as_str(), names(&new, 0)), ("Long", vec!["C", "B"]));
}

fn clone_mode() {
    let new = edited("story-clone-mode", &lamp("Mine", &["A", "B"]), |screen, cx| {
        turn_to(screen, "def-tabs", MODES, cx);
        screen.click("clone-mode", cx);
        assert!(is_there(screen, ("def-mode", 1usize), cx));
        screen.write("Second", cx);
    });
    let modes: Vec<_> = new.modes.iter().map(|it| it.name.as_str()).collect();
    assert_eq!((modes, names(&new, 1)), (vec!["All", "Second"], vec!["A", "B"]));
}

fn edit_heads() {
    let mut def = lamp("Mine", &["Dimmer", "A", "B"]);
    def.channels[0].group = ChannelGroup::Intensity;
    let new = edited("story-heads", &def, |screen, cx| {
        turn_to(screen, "def-tabs", MODES, cx);
        turn_to(screen, "mode-tabs", 1, cx);
        for channel in [1, 2_usize] {
            screen.click("add-head", cx);
            screen.click(("head-channel", 0usize), cx);
            screen.click(("head-channel", channel), cx);
        }
        // The other head has it.
        screen.click(("head-channel", 1usize), cx);
        screen.click("raise-head", cx);
    });
    assert_eq!(new.modes[0].heads, [vec![0, 2], vec![0, 1]]);
}

fn channel_acts_on() {
    let new = edited("story-acts-on", &lamp("Mine", &["Dimmer", "A"]), |screen, cx| {
        turn_to(screen, "def-tabs", MODES, cx);
        screen.click(("acts-on", 0usize), cx);
        // The menu begins at the current one.
        choose(screen, 2, cx);
    });
    assert_eq!(new.modes[0].acts_on, [(0, 1)].into());
}

fn mode_physical() {
    let mut def = lamp("Mine", &["A"]);
    def.physical.watts = 50;
    let new = edited("story-mode-physical", &def, |screen, cx| {
        turn_to(screen, "def-tabs", MODES, cx);
        turn_to(screen, "mode-tabs", 2, cx);
        screen.click("own-physical", cx);
        type_into(screen, "pan-degrees", "360", cx);
    });
    assert_eq!(new.physical, def.physical);
    let own = new.modes[0].physical.as_ref().unwrap();
    assert_eq!((own.watts, own.pan_degrees), (50, 360), "the others stay as they were");
}

fn alias_channel() {
    let new = edited("story-alias", &lamp("Mine", &["Mode", "A", "B"]), |screen, cx| {
        turn_to(screen, "def-tabs", ALIASES, cx);
        assert!(!is_there(screen, "alias-ranges", cx));
        turn_to(screen, "def-tabs", CHANNELS, cx);
        screen.click("add-capability", cx);
        type_into(screen, "capability-name", "Other", cx);
        search(screen, "capability-preset", "Alias", cx);
        turn_to(screen, "def-tabs", ALIASES, cx);
        for (field, entry) in [("alias-channel", 2), ("alias-becomes", 3)] {
            screen.click(field, cx);
            choose(screen, entry, cx);
        }
        screen.click("add-alias", cx);
    });
    let alias = Alias { mode: "All".into(), channel: "A".into(), becomes: "B".into() };
    assert_eq!(new.channels[0].capabilities[0].aliases, [alias]);
}
