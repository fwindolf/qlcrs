//! The file beside a project, which keeps what a file of QLC+ has no place for.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;
use std::{env, fs};

use qlcrs_core::{
    Bpm, Command, ControlGrid, ControlKind, ControlShape, ControllerCase, ControllerLayout, DefKey,
    DeviceRef, Fixture, FixtureDef, FixtureId, FixtureLook, Function, FunctionId, FunctionKind,
    InputProfile, InputProtocol, Modifier, Patch, Place, ProfileControl, RoomScan, Show, Surface,
    Timeline, Universe,
};
use qlcrs_engine::{Engine, Saved, Unsaved, open_project};
use qlcrs_qlc::{
    Companion, Import, Library, Original, Skipped, read_fixture, read_look, read_modifier,
    read_profile, read_project, write_profile,
};

const PROJECT: &str = r#"<Workspace xmlns="http://www.qlcplus.org/Workspace"><Engine>
 <Fixture><Manufacturer>Acme</Manufacturer><Model>Spot</Model><Mode>Small</Mode>
  <ID>0</ID><Name>Left</Name><Universe>0</Universe><Address>0</Address><Channels>1</Channels>
 </Fixture>
 <Fixture><Manufacturer>Generic</Manufacturer><Model>Generic</Model><Mode>Generic</Mode>
  <ID>1</ID><Name>Lamp</Name><Universe>0</Universe><Address>9</Address><Channels>1</Channels>
 </Fixture>
</Engine></Workspace>"#;

/// Has the project in `old.qxw`, and is gone after the test.
struct Folder(PathBuf);

impl Folder {
    fn new(test: &str) -> Self {
        let name = format!("qlcrs-test-companion-{test}-{}", std::process::id());
        let folder = Self(env::temp_dir().join(name));
        fs::create_dir_all(&folder.0).unwrap();
        folder.write("old.qxw", PROJECT);
        folder
    }

    fn write(&self, file: &str, content: &str) {
        fs::write(self.0.join(file), content).unwrap();
    }

    fn read(&self, file: &str) -> String {
        fs::read_to_string(self.0.join(file)).unwrap()
    }

    fn open(&self, file: &str, library: &Library) -> Import {
        open_project(&self.0.join(file), library).unwrap()
    }

    fn engine(&self, file: &str, library: &Library) -> Running<'_> {
        let mut engine = Engine::new(Show::default(), |_| None);
        let (state, path) = (self.0.join("running.json"), self.0.join(file));
        let unsaved = Unsaved::read(&state, Some(&path));
        engine.keep_state_in(state);
        let import = self.open(file, library);
        engine.open(Some(path), import.show, import.original, unsaved);
        Running { engine, folder: self }
    }

    /// Opens `old.qxw` and saves it as `new.qxw`.
    fn save(&self, library: &Library) -> Saved {
        self.engine("old.qxw", library).save("new.qxw", library).unwrap()
    }
}

struct Running<'a> {
    engine: Engine,
    folder: &'a Folder,
}

impl Running<'_> {
    fn save(&mut self, file: &str, library: &Library) -> Result<Saved, String> {
        let saved = self.engine.start_saving(self.folder.0.join(file))?.write(library);
        self.engine.end_saving(saved.as_ref().ok());
        saved
    }

    /// Patches a fixture of a type that the show does not have yet.
    fn add_type(&mut self, model: &str) {
        let show = self.engine.show();
        let spot = &show.fixtures[&FixtureId(0)];
        let def = FixtureDef { model: model.into(), ..(*show.definitions[&spot.def]).clone() };
        let fixture = Fixture { def: DefKey::of(&def), address: 100, ..spot.clone() };
        let commands =
            vec![Command::PutDefinition(def.into()), Command::PutFixture(FixtureId(7), fixture)];
        self.engine.apply("Test", "Add", commands).unwrap();
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Knows the spot, with this channel and these modes.
fn library(channel: &str, modes: &[&str]) -> Library {
    // Attributes can follow the name.
    let name = channel.split('"').next().unwrap();
    let modes: String = modes
        .iter()
        .map(|mode| format!(r#"<Mode Name="{mode}"><Channel Number="0">{name}</Channel></Mode>"#))
        .collect();
    let file = format!(
        r#"<FixtureDefinition><Manufacturer>Acme</Manufacturer><Model>Spot</Model>
        <Channel Name="{channel}"/>{modes}</FixtureDefinition>"#
    );
    let mut library = Library::default();
    library.add(read_fixture(&file).unwrap());
    library
}

/// The first channel of the first fixture.
fn channel(import: &Import) -> &str {
    let show = &import.show;
    &show.channels(&show.fixtures[&FixtureId(0)]).unwrap()[0].name
}

#[test]
fn a_show_keeps_its_fixture_types_when_the_library_changes() {
    let folder = Folder::new("keeps");
    let old = library("Dimmer", &["Small"]);
    assert!(folder.save(&old).changed.is_empty());
    assert_eq!(folder.open("new.qxw", &old).skipped, []);

    let new = library("Strobe", &["Small"]);
    let import = folder.open("new.qxw", &new);
    assert_eq!(channel(&import), "Dimmer");
    let told: Vec<_> = import.skipped.iter().map(ToString::to_string).collect();
    assert_eq!(told, ["Acme/Spot: the show keeps its own definition, the library has another"]);
    // It also opens where nobody has the definition.
    let import = folder.open("new.qxw", &Library::default());
    assert_eq!((channel(&import), import.skipped.len()), ("Dimmer", 0));
    // Without a companion there is only the library.
    assert_eq!(channel(&folder.open("old.qxw", &new)), "Strobe");
}

#[test]
fn only_has_types_that_come_from_a_file() {
    let folder = Folder::new("types");
    let show = folder.open("old.qxw", &library("Dimmer", &["Small"])).show;
    let companion = Original::default().companion(&show);
    assert_eq!(companion.definitions.keys().collect::<Vec<_>>(), [&DefKey("Acme/Spot".into())]);
    assert_eq!(Companion::read(&companion.write()), Ok(companion));
    // Nobody knows the spot here.
    folder.save(&Library::default());
    assert!(!folder.0.join("new.qxw.qlcrs").exists());
}

#[test]
fn a_fixture_added_in_qlc_does_not_change_the_others() {
    let folder = Folder::new("mode");
    folder.save(&library("Dimmer", &["Small"]));
    let added = r#"<Fixture><Manufacturer>Acme</Manufacturer><Model>Spot</Model><Mode>Large</Mode>
        <ID>5</ID><Name>New</Name><Universe>0</Universe><Address>50</Address><Channels>1</Channels>
        </Fixture></Engine>"#;
    folder.write("new.qxw", &folder.read("new.qxw").replace("</Engine>", added));
    let own = "Acme/Spot: the show keeps its own definition, the library has another";
    let unknown = "New: no definition for Acme/Spot, so it works as plain dimmers";
    for (library, new, expected) in [
        (Library::default(), "Dimmer 1", vec![unknown]),
        (library("Strobe", &["Small"]), "Dimmer 1", vec![unknown, own]),
        (library("Strobe", &["Small", "Large"]), "Strobe", vec![own]),
        (library("Strobe", &["Large"]), "Strobe", vec![own]),
        // Nothing is different, there is only one more mode.
        (library("Dimmer", &["Small", "Large"]), "Dimmer", vec![]),
        // The same name for something else.
        (library(r#"Dimmer" Default="9"#, &["Large"]), "Dimmer (2)", vec![own]),
    ] {
        let import = folder.open("new.qxw", &library);
        let show = &import.show;
        assert_eq!(channel(&import), "Dimmer");
        assert_eq!(show.channels(&show.fixtures[&FixtureId(5)]).unwrap()[0].name, new);
        let told: Vec<_> = import.skipped.iter().map(ToString::to_string).collect();
        assert_eq!(told, expected);
        let companion = Original::default().companion(show);
        assert_eq!(Companion::read(&companion.write()), Ok(companion));
    }
}

#[test]
fn a_file_that_cannot_be_read_is_reported() {
    let folder = Folder::new("unreadable");
    let library = library("Dimmer", &["Small"]);
    let newer = r#"{"version": 99, "fixtures": 5}"#;
    for (file, reason) in [(newer, "needs a newer QLCrs"), ("not even JSON", "is damaged")] {
        folder.write("old.qxw.qlcrs", file);
        let import = folder.open("old.qxw", &library);
        assert_eq!(channel(&import), "Dimmer");
        let [told] = import.skipped.as_slice() else { panic!("{:?}", import.skipped) };
        let told = told.to_string();
        assert!(told.contains("old.qxw.qlcrs") && told.contains(reason), "{told}");
    }
}

#[test]
fn leaves_the_companion_of_another_show_alone() {
    let folder = Folder::new("another");
    let library = library("Dimmer", &["Small"]);
    folder.write("new.qxw.qlcrs", "somebody's");
    // With a type for the companion, and without.
    for library in [&library, &Library::default()] {
        let error = folder.engine("old.qxw", library).save("new.qxw", library).err().unwrap();
        assert!(error.contains("new.qxw.qlcrs exists already"), "{error}");
        assert_eq!(folder.read("new.qxw.qlcrs"), "somebody's");
        assert!(!folder.0.join("new.qxw").exists());
    }
}

#[test]
fn a_save_that_fails_leaves_both_files_as_they_were() {
    let folder = Folder::new("fails");
    let library = library("Dimmer", &["Small"]);
    let mut engine = folder.engine("old.qxw", &library);
    folder.write("taken.qxw", "somebody's");
    assert!(engine.save("taken.qxw", &library).is_err());
    assert!(!folder.0.join("taken.qxw.qlcrs").exists());

    engine.save("new.qxw", &library).unwrap();
    let before = folder.read("new.qxw.qlcrs");
    folder.write("new.qxw", "changed in QLC+");
    engine.add_type("Wash");
    assert!(engine.save("new.qxw", &library).is_err());
    assert_eq!(folder.read("new.qxw.qlcrs"), before);
}

#[test]
fn saving_again_adds_new_types() {
    let folder = Folder::new("again");
    let library = library("Dimmer", &["Small"]);
    let mut engine = folder.engine("old.qxw", &library);
    engine.save("new.qxw", &library).unwrap();
    engine.add_type("Wash");
    engine.save("new.qxw", &library).unwrap();
    let companion = Companion::read(&folder.read("new.qxw.qlcrs")).unwrap();
    let names: Vec<_> = companion.definitions.keys().map(|key| key.0.as_str()).collect();
    assert_eq!(names, ["Acme/Spot", "Acme/Wash"]);
}

/// The next day, when QLC+ was not used in between, and when it was.
#[test]
fn saves_into_the_project_that_was_opened() {
    let folder = Folder::new("opened");
    let small = library("Dimmer", &["Small"]);
    folder.save(&small);
    let mut engine = folder.engine("new.qxw", &small);
    engine.add_type("Wash");
    engine.save("new.qxw", &small).unwrap();
    let companion = folder.read("new.qxw.qlcrs");
    assert_eq!(Companion::read(&companion).unwrap().definitions.len(), 2);
    assert!(!folder.0.join("new before QLCrs.qxw").exists());

    let project = folder.read("new.qxw");
    let from_qlc = saved_in_qlc(&project);
    assert_ne!(from_qlc, project);
    folder.write("new.qxw", &from_qlc);
    // Somebody else's, so both files get the next number.
    folder.write("new before QLCrs.qxw.qlcrs", "somebody's");
    // The copy still has its own type, although the library has another one.
    let strobe = library("Strobe", &["Small"]);
    let mut engine = folder.engine("new.qxw", &strobe);
    engine.add_type("Beam");
    engine.save("new.qxw", &strobe).unwrap();
    assert_eq!(folder.read("new before QLCrs 2.qxw"), from_qlc);
    assert_eq!(folder.read("new before QLCrs 2.qxw.qlcrs"), companion);
    assert_eq!(channel(&folder.open("new before QLCrs 2.qxw", &strobe)), "Dimmer");
    assert!(!folder.0.join("new before QLCrs.qxw").exists());
}

#[test]
fn a_damaged_companion_is_not_replaced() {
    let folder = Folder::new("damaged");
    let library = library("Dimmer", &["Small"]);
    folder.write("old.qxw.qlcrs", "damaged");
    let error = folder.engine("old.qxw", &library).save("old.qxw", &library).err().unwrap();
    assert!(error.contains("old.qxw.qlcrs cannot be read"), "{error}");
    assert_eq!(folder.read("old.qxw"), PROJECT);
    assert!(!folder.0.join("old before QLCrs.qxw").exists());

    // The project has everything itself, and saving would still replace the other file.
    folder.save(&library);
    folder.write("new.qxw.qlcrs", "damaged");
    let told: Vec<_> =
        folder.open("new.qxw", &library).skipped.iter().map(ToString::to_string).collect();
    assert!(told.len() == 1 && told[0].contains("new.qxw.qlcrs: it is damaged"), "{told:?}");
}

/// Unsaved edits only fit to the show they were made in.
#[test]
fn edits_come_back_although_the_library_is_another() {
    let folder = Folder::new("edits");
    folder.save(&library("Dimmer", &["Small"]));
    let other = library("Strobe", &["Small"]);
    let mut engine = folder.engine("new.qxw", &other);
    engine.save("again.qxw", &other).unwrap();
    engine.add_type("Wash");
    engine.engine.tick(Duration::from_millis(20));
    engine.engine.end();
    let engine = folder.engine("again.qxw", &other);
    assert!(engine.engine.snapshot().recovery.has_unsaved);
    assert_eq!(engine.engine.show().fixtures.len(), 3);
}

/// QLC+ 4 saved the show in between, and what it forgot came from the companion.
#[test]
fn edits_of_a_completed_place_come_back() {
    let folder = Folder::new("places");
    let library = library("Dimmer", &["Small"]);
    let place = |x| Place { position: [x, 2.0, 3500.0], is_locked: true, ..Place::default() };
    let put = |x| vec![Command::PutPlaces(FixtureId(0), vec![place(x)])];
    let mut running = folder.engine("old.qxw", &library);
    running.engine.apply("Test", "Place", put(1.0)).unwrap();
    running.save("new.qxw", &library).unwrap();
    let file = folder.read("new.qxw");
    assert!(file.contains(r#" ZPos="3500""#) && file.contains(r#" Locked="True""#), "{file}");
    let file = file.replace(r#" ZPos="3500""#, "").replace(r#" Locked="True""#, "");
    folder.write("new.qxw", &file);

    let mut running = folder.engine("new.qxw", &library);
    assert_eq!(running.engine.show().places[&FixtureId(0)], [place(1.0)]);
    running.engine.apply("Test", "Move", put(9.0)).unwrap();
    running.engine.tick(Duration::from_millis(20));
    running.engine.end();
    let mut running = folder.engine("new.qxw", &library);
    assert_eq!(running.engine.show().places[&FixtureId(0)], [place(9.0)]);
    assert!(running.save("last.qxw", &library).unwrap().changed.is_empty());
    assert_eq!(folder.open("last.qxw", &library).show.places[&FixtureId(0)], [place(9.0)]);
}

/// New fixtures can have other numbers in the file, and the companion belongs to the file.
#[test]
fn the_companion_has_the_numbers_of_the_file() {
    let folder = Folder::new("numbers");
    let library = library("Dimmer", &["Small"]);
    // The place of a fixture that is gone has the number.
    let plan = r#"<Monitor DisplayMode="1"><FxItem ID="7" XPos="0" YPos="0"/></Monitor></Engine>"#;
    folder.write("old.qxw", &PROJECT.replace("</Engine>", plan));
    let mut running = folder.engine("old.qxw", &library);
    running.add_type("Wash");
    let place = Place { position: [1.0, 2.0, 3500.0], ..Place::default() };
    let command = Command::PutPlaces(FixtureId(7), vec![place]);
    running.engine.apply("Test", "Place", vec![command]).unwrap();
    running.save("new.qxw", &library).unwrap();
    folder.write("new.qxw", &folder.read("new.qxw").replace(r#" ZPos="3500""#, ""));
    let show = folder.open("new.qxw", &library).show;
    let (id, _) = show.fixtures.iter().find(|(_, lamp)| lamp.address == 100).unwrap();
    assert_ne!(*id, FixtureId(7));
    assert_eq!(show.places[id][0].position[2], 3500.0);
}

/// As QLC+ leaves it when it saves.
fn saved_in_qlc(project: &str) -> String {
    format!("{}</Workspace>\n", project.split_once("</Workspace>").unwrap().0)
}

/// Adds a show whose tempo QLC+ cannot save.
fn add_timeline(running: &mut Running, name: &str) {
    let mut timeline = Timeline::default();
    timeline.tempo.first.bpm = Bpm::from_thousandths(127_500).unwrap();
    let kind = FunctionKind::Timeline(timeline);
    let function = Function {
        name: name.into(),
        folder: String::new(),
        hidden: false,
        speed: Default::default(),
        tempo: Default::default(),
        blend: Default::default(),
        kind,
    };
    let command = Command::PutFunction(FunctionId(3), function);
    running.engine.apply("Test", "Add", vec![command]).unwrap();
}

/// In thousandths of a beat per minute.
fn tempo(import: &Import) -> u32 {
    let FunctionKind::Timeline(timeline) = &import.show.functions[&FunctionId(3)].kind else {
        panic!("it is another function");
    };
    timeline.tempo.first.bpm.thousandths()
}

#[test]
fn a_copy_of_the_project_alone_has_everything() {
    let folder = Folder::new("alone");
    let old = library("Dimmer", &["Small"]);
    let mut running = folder.engine("old.qxw", &old);
    add_timeline(&mut running, "Song -->?>");
    let saved = running.save("new.qxw", &old).unwrap();
    assert_eq!(saved.changed, [""; 0]);
    assert_eq!(saved.unknown, ["exact tempo of Song -->?>"]);
    folder.write("copy.qxw", &folder.read("new.qxw"));
    // An older one, which the project does not need.
    folder.write("copy.qxw.qlcrs", r#"{"version": 1}"#);

    let other = library("Strobe", &["Small"]);
    for file in ["new.qxw", "copy.qxw"] {
        let import = folder.open(file, &other);
        assert_eq!((channel(&import), tempo(&import)), ("Dimmer", 127_500));
    }
    folder.engine("copy.qxw", &other).save("copy.qxw", &other).unwrap();
    assert_eq!(folder.read("copy.qxw.qlcrs"), folder.read("new.qxw.qlcrs"));
}

/// No XML file can have the letter in this name.
#[test]
fn a_name_that_loses_a_letter_keeps_the_rest() {
    let folder = Folder::new("letter");
    let library = library("Dimmer", &["Small"]);
    let mut running = folder.engine("old.qxw", &library);
    add_timeline(&mut running, "So\u{ffff}ng");
    let saved = running.save("new.qxw", &library).unwrap();
    assert_eq!(saved.changed, ["function So\u{ffff}ng"]);
    assert_eq!(tempo(&folder.open("new.qxw", &library)), 127_500);
}

#[test]
fn what_qlc_forgets_comes_from_the_file_beside_the_project() {
    let folder = Folder::new("forgets");
    let library = library("Dimmer", &["Small"]);
    let mut running = folder.engine("old.qxw", &library);
    add_timeline(&mut running, "Song -->?>");
    running.save("new.qxw", &library).unwrap();
    let project = saved_in_qlc(&folder.read("new.qxw"));
    folder.write("new.qxw", &project);
    let import = folder.open("new.qxw", &library);
    assert_eq!((tempo(&import), import.skipped), (127_500, vec![]));

    // Renamed in QLC+.
    folder.write("new.qxw", &project.replace("Song ", "Dance "));
    let import = folder.open("new.qxw", &library);
    assert_ne!(tempo(&import), 127_500);
    let told: Vec<_> = import.skipped.iter().map(ToString::to_string).collect();
    let lost = "exact tempo of Song -->?>: lost, because QLC+ has changed the project";
    assert_eq!(told, [lost]);
}

#[test]
fn a_project_from_a_newer_version_is_not_replaced() {
    let folder = Folder::new("newer");
    let library = library("Dimmer", &["Small"]);
    let newer = format!("{PROJECT}\n<?qlcrs {{\"version\": 999}}?>\n");
    folder.write("old.qxw", &newer);
    let mut running = folder.engine("old.qxw", &library);
    let error = running.save("old.qxw", &library).err().unwrap();
    assert!(error.contains("a part of it cannot be read"), "{error}");
    assert_eq!(folder.read("old.qxw"), newer);
    running.save("new.qxw", &library).unwrap();
    running.save("new.qxw", &library).unwrap();
}

/// Files of these versions exist. When this fails, raise the version and keep reading them.
#[test]
fn reads_all_versions() {
    let fixtures = r#""fixtures": ["<FixtureDefinition><Manufacturer>Acme</Manufacturer><Model>Spot</Model></FixtureDefinition>"]"#;
    let places = r#""places": [{"fixture": 0, "def": "Acme/Spot", "name": "Left", "head": 0, "copy": 0, "z": 1.5,
        "rotation_x": 0.0, "rotation_z": 9.0, "zoom": 20, "is_locked": true}]"#;
    let beats = r#""beats": {"source": "Internal", "bpm": 120500}"#;
    let curves = r#""modifiers": [{"name": "Mine", "points": [[0, 0], [255, 9]]}]"#;
    let profiles = r#""profiles": ["<InputProfile><Manufacturer>Maker</Manufacturer><Model>Pads</Model></InputProfile>"]"#;
    let notes = r#""notes": [{"function": 4, "name": "Song", "notes": {"1500": "Chorus"}}]"#;
    let locks = r#""locks": [{"Folder": "Hall"}, {"Frame": 3}, {"Item": {"Fixture": 0}}]"#;
    let layouts = r##""layouts": [{"profile": "Other Pads", "size": [50, 50], "case": {"colour": "#102030"}, "controls": [
        {"first": 7, "at": [25, 25], "shape": "round", "size": [20, 20], "lights": []}]}]"##;
    for file in [
        format!(r#"{{"version": 1, {fixtures}}}"#),
        format!(r#"{{"version": 2, {fixtures}, {places}}}"#),
        format!(r#"{{"version": 3, {fixtures}, {places}, {beats}}}"#),
        format!(r#"{{"version": 4, {fixtures}, {places}, {beats}, {curves}}}"#),
        format!(r#"{{"version": 5, {fixtures}, {places}, {beats}, {curves}, {profiles}}}"#),
        format!(
            r#"{{"version": 6, {fixtures}, {places}, {beats}, {curves}, {profiles}, {notes}}}"#
        ),
        format!(
            r#"{{"version": 8, {fixtures}, {places}, {beats}, {curves}, {profiles}, {notes}, {locks}}}"#
        ),
        format!(
            r#"{{"version": 9, {fixtures}, {places}, {beats}, {curves}, {profiles}, {notes}, {locks}, {layouts}}}"#
        ),
    ] {
        let companion = Companion::read(&file).unwrap();
        assert!(companion.definitions.contains_key(&DefKey("Acme/Spot".into())));
        let as_json = |file: &str| serde_json::from_str::<serde_json::Value>(file).unwrap();
        assert_eq!(
            as_json(&companion.write())["places"].as_array().unwrap().len(),
            file.matches("rotation_x").count()
        );
        assert_eq!(companion.modifiers.len(), file.matches("Mine").count());
        assert_eq!(companion.profiles.len(), file.matches("Maker").count());
        assert_eq!(
            as_json(&companion.write())["layouts"].as_array().unwrap().len(),
            file.matches("layouts").count()
        );
        assert_eq!(as_json(&companion.write())["beats"].is_object(), file.contains("beats"));
        let notes = as_json(&companion.write())["notes"].as_array().unwrap().len();
        assert_eq!(notes, file.matches("Chorus").count());
        let locks = as_json(&companion.write())["locks"].as_array().unwrap().len();
        assert_eq!(locks, if file.contains("locks") { 3 } else { 0 });
    }
}

#[test]
fn an_own_curve_goes_along_with_the_show() {
    let folder = Folder::new("curve");
    let mut mine = library("Dimmer", &["Small"]);
    let curve = |end| Modifier { name: "Mine".into(), points: vec![(0, 0), (255, end)] };
    mine.put_own_modifier(curve(200).into(), "unused".into());
    let mut running = folder.engine("old.qxw", &mine);
    let use_curve = |running: &mut Running, end| {
        let mut lamp = running.engine.show().fixtures[&FixtureId(1)].clone();
        lamp.modifiers.insert(0, "Mine".into());
        let commands =
            vec![Command::PutModifier(curve(end).into()), Command::PutFixture(FixtureId(1), lamp)];
        running.engine.apply("Test", "Bend", commands).unwrap();
    };
    use_curve(&mut running, 200);
    let told = running.save("new.qxw", &mine).unwrap().changed;
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].contains("Mine.qxmt"), "{told:?}");
    assert_eq!(read_modifier(&folder.read("Mine.qxmt")), Ok(curve(200)));

    // Another computer has neither the file nor the curve.
    let import = folder.open("new.qxw", &library("Dimmer", &["Small"]));
    assert_eq!(import.skipped, []);
    assert_eq!(*import.show.modifiers["Mine"], curve(200));

    // The file follows the curve, but one of somebody else stays.
    use_curve(&mut running, 100);
    running.save("new.qxw", &mine).unwrap();
    assert_eq!(read_modifier(&folder.read("Mine.qxmt")), Ok(curve(100)));
    folder.write("Mine.qxmt", "other");
    for _ in 0..2 {
        let told = running.save("new.qxw", &mine).unwrap().changed;
        assert!(told[0].contains("Mine 2.qxmt"), "{told:?}");
    }
    assert_eq!(folder.read("Mine.qxmt"), "other");
    assert_eq!(read_modifier(&folder.read("Mine 2.qxmt")), Ok(curve(100)));

    // Nobody has to copy what QLC+ has.
    let mut known = library("Dimmer", &["Small"]);
    known.add_modifier(curve(100));
    assert_eq!(running.save("new.qxw", &known).unwrap().changed, [""; 0]);
}

#[test]
fn a_layout_of_qlcrs_does_not_go_along_with_the_show() {
    let folder = Folder::new("shipped");
    let mut library = library("Dimmer", &["Small"]);
    library.add_shipped_layouts();
    let name = "Akai APC Mini mk2";
    let layout = library.layout(name).unwrap().clone();
    let control = |kind| ProfileControl { kind, ..ProfileControl::default() };
    let controls = layout.placed().map(|place| match place.shape {
        ControlShape::Fader => (place.channel, control(ControlKind::Slider)),
        _ => (place.channel, control(ControlKind::Button)),
    });
    library.add_profile(InputProfile {
        manufacturer: "Akai".into(),
        model: "APC Mini mk2".into(),
        controls: controls.collect(),
        ..InputProfile::default()
    });
    let mut running = folder.engine("old.qxw", &library);
    let profile = library.profile(name).unwrap().clone();
    // QLC+ keeps the profile with the input.
    let patch = Patch {
        adapter: "OSC".into(),
        device: DeviceRef { id: None, name: None, line: Some(0) },
        options: BTreeMap::new(),
    };
    let universe =
        Universe { input: Some(patch), profile: Some(name.into()), ..Universe::default() };
    let commands = vec![
        Command::PutProfile(profile),
        Command::PutLayout(layout.clone()),
        Command::PutUniverse(0, universe),
    ];
    running.engine.apply("Test", "Choose", commands).unwrap();
    assert_eq!(running.save("new.qxw", &library).unwrap().changed, [""; 0]);
    // So the show gets the next version of it.
    for file in ["new.qxw", "new.qxw.qlcrs"] {
        assert!(!folder.read(file).contains("every"), "{file}");
    }
    assert_eq!(folder.open("new.qxw", &library).show.layouts[name], layout);

    // One that the user changed goes along, wherever it is from.
    let mine = ControllerLayout { size: [260.0, 220.0], ..(*layout).clone() };
    running.engine.apply("Test", "Draw", vec![Command::PutLayout(mine.clone().into())]).unwrap();
    running.save("new.qxw", &library).unwrap();
    assert!(folder.read("new.qxw").contains("every"));
    assert_eq!(*folder.open("new.qxw", &library).show.layouts[name], mine);
}

#[test]
fn an_own_profile_goes_along_with_the_show() {
    let folder = Folder::new("profile");
    let own = library("Dimmer", &["Small"]);
    let mut running = folder.engine("old.qxw", &own);
    let pad = ProfileControl { name: "Pad".into(), ..ProfileControl::default() };
    let profile = InputProfile {
        manufacturer: "Maker".into(),
        model: "My Pads".into(),
        protocol: InputProtocol::Osc,
        controls: [(3, pad)].into(),
        ..InputProfile::default()
    };
    let patch = Patch {
        adapter: "OSC".into(),
        device: DeviceRef { id: None, name: None, line: Some(0) },
        options: BTreeMap::new(),
    };
    let universe =
        Universe { input: Some(patch), profile: Some(profile.name()), ..Universe::default() };
    let commands =
        vec![Command::PutProfile(profile.clone().into()), Command::PutUniverse(0, universe)];
    running.engine.apply("Test", "Choose", commands).unwrap();
    let layout = |size| ControllerLayout {
        profile: "Maker My Pads".into(),
        size: [100.0, 50.0],
        controls: vec![ControlGrid {
            first: 3,
            grid: [1, 1],
            next: [1, 0],
            at: [20.0, 20.0],
            every: [0.0; 2],
            shape: ControlShape::Round,
            size,
            colour: None,
            line: None,
            rim: None,
            on: Vec::new(),
            below: Vec::new(),
            lights: None,
        }],
        case: ControllerCase::default(),
        text: Vec::new(),
        parts: Vec::new(),
    };
    let wrong = Command::PutLayout(layout([90.0; 2]).into());
    let error = running.engine.apply("Test", "Draw", vec![wrong]).unwrap_err();
    assert!(error.to_string().contains("Channel 3 is outside the controller"), "{error}");
    let layout = layout([10.0; 2]);
    running.engine.apply("Test", "Draw", vec![Command::PutLayout(layout.clone().into())]).unwrap();
    // QLC+ finds it there, so nobody has to copy it.
    assert_eq!(running.save("new.qxw", &own).unwrap().changed, [""; 0]);
    assert_eq!(read_profile(&folder.read("Maker-MyPads.qxi")), Ok(profile.clone()));

    // Another computer has neither the file nor the profile.
    let import = folder.open("new.qxw", &own);
    assert_eq!(import.skipped, []);
    assert_eq!(*import.show.profiles["Maker My Pads"], profile);
    assert_eq!(*import.show.layouts["Maker My Pads"], layout);

    // The layout of the project counts more than that of the library, which comes along with the profile otherwise.
    let usual = ControllerLayout { size: [200.0, 50.0], ..layout.clone() };
    let mut others = library("Dimmer", &["Small"]);
    others.add_layout(usual.clone());
    let shown = |library| folder.open("new.qxw", library).show.layouts["Maker My Pads"].clone();
    assert_eq!(*shown(&others), layout);
    let mut changed = profile.clone();
    changed.controls.insert(99, ProfileControl::default());
    let mut third = library("Dimmer", &["Small"]);
    third.add_profile(changed);
    let skipped = folder.open("new.qxw", &third).skipped;
    let misfit = Skipped::Layout { profile: "Maker My Pads".into() };
    assert!(skipped.contains(&misfit), "{skipped:?}");

    // Nobody has to copy what QLC+ has.
    let mut known = library("Dimmer", &["Small"]);
    known.add_profile(profile.clone());
    assert_eq!(running.save("new.qxw", &known).unwrap().changed, [""; 0]);

    // It describes the controller, so the one of the library counts, and the user hears about it.
    let newer = InputProfile { note_off: !profile.note_off, ..profile };
    let mut other = library("Dimmer", &["Small"]);
    other.add_profile(newer.clone());
    let told = running.save("new.qxw", &other).unwrap().changed;
    assert!(told.iter().any(|it| it.contains("another one in the library")), "{told:?}");
    assert_eq!(*folder.open("new.qxw", &other).show.profiles["Maker My Pads"], newer);
}

#[test]
fn what_a_fixture_looks_like_goes_along_with_the_show() {
    let folder = Folder::new("look");
    let own = library("Dimmer", &["Small"]);
    let mut running = folder.engine("old.qxw", &own);
    let key = running.engine.show().fixtures.values().next().unwrap().def.clone();
    let (maker, model) = key.0.split_once('/').unwrap();
    let look = |width: u16| {
        let file = format!(
            r#"{{"maker":"{maker}","model":"{model}","case":[{{"box":[{width},100,100]}}]}}"#
        );
        read_look(&file).unwrap()
    };
    let wrong = Command::PutLook(FixtureLook { case: Vec::new(), ..look(200) }.into());
    let error = running.engine.apply("Test", "Describe", vec![wrong]).unwrap_err().to_string();
    assert!(error.contains("it needs either a case"), "{error}");
    let put = |width| vec![Command::PutLook(look(width).into())];
    running.engine.apply("Test", "Describe", put(200)).unwrap();
    running.save("new.qxw", &own).unwrap();

    // Another computer does not have it. If it has one, that counts.
    let shown = |library| folder.open("new.qxw", library).show.looks[&key].clone();
    assert_eq!(*shown(&own), look(200));
    let mut others = library("Dimmer", &["Small"]);
    others.add_look(look(300));
    assert_eq!(*shown(&others), look(300));
    // One that the library has goes along, too.
    running.engine.apply("Test", "Describe", put(300)).unwrap();
    running.save("new.qxw", &others).unwrap();
    assert_eq!(*shown(&own), look(300));
    // Here it will be another one when the show is opened again.
    running.engine.apply("Test", "Describe", put(400)).unwrap();
    let saved = running.save("new.qxw", &others).unwrap();
    let name = format!("the look of {}, which is another one in the library", key.0);
    assert_eq!(saved.changed, [name]);
}

#[test]
fn the_scan_of_the_room_goes_along_and_is_found_from_another_folder() {
    let folder = Folder::new("scan");
    let own = library("Dimmer", &["Small"]);
    let mut running = folder.engine("old.qxw", &own);
    let turn = [0.0, 0.0, 0.0, 1.0];
    let scan = RoomScan { file: "scans/room.ply".into(), scale: 1.5, turn, at: [1.0, 0.0, 2.0] };
    running.engine.apply("Test", "Room", vec![Command::SetScan(Some(scan.clone()))]).unwrap();
    let saved = running.save("new.qxw", &own).unwrap();
    assert!(saved.unknown.contains(&"the scan of the room".to_owned()), "{:?}", saved.unknown);
    assert_eq!(folder.open("new.qxw", &own).show.scan.as_ref(), Some(&scan));
    let damaged = folder.read("new.qxw").replace("1.5", "0.0");
    folder.write("damaged.qxw", &damaged);
    let import = folder.open("damaged.qxw", &own);
    assert_eq!((import.show.scan.clone(), import.skipped), (None, vec![Skipped::Scan]));

    fs::create_dir(folder.0.join("other")).unwrap();
    running.save("other/new.qxw", &own).unwrap();
    // As QLC+ writes it, on Windows too.
    let file = format!("{}/scans/room.ply", folder.0.display());
    let opened = folder.open("other/new.qxw", &own).show.scan.clone();
    assert_eq!(opened, Some(RoomScan { file, ..scan }));
}

#[test]
fn surfaces_of_the_room_go_along_and_damaged_ones_are_left_out() {
    let folder = Folder::new("surfaces");
    let own = library("Dimmer", &["Small"]);
    let mut running = folder.engine("old.qxw", &own);
    let turn = [0.0, 0.0, 0.0, 1.0];
    let scan = RoomScan { file: "room.ply".into(), scale: 1.0, turn, at: [0.0; 3] };
    let wall = |far: f32| Surface { corners: vec![[0.0; 3], [4.0, 0.0, 0.0], [4.0, 3.0, far]] };
    let put = |name: &str, far| Command::PutSurface {
        name: name.into(),
        scan: "room.ply".into(),
        surface: wall(far),
    };
    let edit = vec![Command::SetScan(Some(scan)), put("back", 0.25), put("floor", 0.5)];
    running.engine.apply("Test", "Room", edit).unwrap();
    let saved = running.save("new.qxw", &own).unwrap();
    let name = "the surfaces of the room".to_owned();
    assert!(saved.unknown.contains(&name), "{:?}", saved.unknown);
    let all = running.engine.show().surfaces.clone();
    assert_eq!((all.len(), &folder.open("new.qxw", &own).show.surfaces), (2, &all));

    let whole = folder.read("new.qxw");
    // Its third corner goes where the second one is.
    let damaged = whole.replace("3.0,\n          0.25", "0.0,\n          0.0");
    assert_ne!(damaged, whole);
    folder.write("damaged.qxw", &damaged);
    let import = folder.open("damaged.qxw", &own);
    assert_eq!(import.show.surfaces.keys().collect::<Vec<_>>(), ["floor"]);
    assert_eq!(import.skipped, [Skipped::Surface { name: "back".into() }]);
}

#[test]
fn a_profile_beside_the_project_is_found() {
    let folder = Folder::new("neighbour");
    let own = library("Dimmer", &["Small"]);
    let profile = |note_off| {
        let (manufacturer, model) = ("Maker".into(), "Pads".into());
        InputProfile { manufacturer, model, note_off, ..InputProfile::default() }
    };
    folder.write("Mine.qxi", &write_profile(&profile(true)));
    folder.write("Broken.qxi", "nothing");
    // It can be chosen, although the project does not use it yet.
    let mut running = folder.engine("old.qxw", &own);
    assert_eq!(*running.engine.show().profiles["Maker Pads"], profile(true));
    let input = Some(Patch {
        adapter: "OSC".into(),
        device: DeviceRef { id: None, name: None, line: Some(0) },
        options: BTreeMap::new(),
    });
    let universe = Universe { input, profile: Some("Maker Pads".into()), ..Universe::default() };
    running.engine.apply("Test", "Choose", vec![Command::PutUniverse(0, universe)]).unwrap();

    // QLC+ finds it, so there is no second file.
    assert_eq!(running.save("new.qxw", &own).unwrap().changed, [""; 0]);
    assert!(!folder.0.join("Maker-Pads.qxi").exists());

    // What the project brings counts more than a neighbour, and the library more than both. QLC+ would take the
    // neighbour, so the user hears about it.
    folder.write("Mine.qxi", &write_profile(&profile(false)));
    assert_eq!(*folder.open("new.qxw", &own).show.profiles["Maker Pads"], profile(true));
    folder.write("A.qxi", &write_profile(&profile(false)));
    let told = running.save("new.qxw", &own).unwrap().changed;
    assert!(told.len() == 1 && told[0].contains("Maker-Pads.qxi"), "{told:?}");
    let mut known = library("Dimmer", &["Small"]);
    known.add_profile(profile(false));
    assert_eq!(*folder.open("new.qxw", &known).show.profiles["Maker Pads"], profile(false));
}

#[test]
fn unsaved_changes_come_back_beside_a_profile() {
    let folder = Folder::new("neighbour-unsaved");
    let own = library("Dimmer", &["Small"]);
    let profile = InputProfile { model: "Pads".into(), ..InputProfile::default() };
    folder.write("Mine.qxi", &write_profile(&profile));
    let mut running = folder.engine("old.qxw", &own);
    running.save("new.qxw", &own).unwrap();
    running.add_type("Wash");
    running.engine.tick(Duration::from_millis(20));
    running.engine.end();
    let again = folder.engine("new.qxw", &own);
    assert!(again.engine.show().fixtures.contains_key(&FixtureId(7)));
}

#[test]
fn a_fixture_type_that_qlc_does_not_have_goes_along_with_the_show() {
    let folder = Folder::new("type");
    let known = library("Dimmer", &["Small"]);
    let mut running = folder.engine("old.qxw", &known);
    running.add_type("Wash");
    let told = running.save("new.qxw", &known).unwrap().changed;
    assert_eq!(told.len(), 1, "only the one that is missing: {told:?}");
    assert!(told[0].contains("Acme-Wash.qxf"), "{told:?}");

    // Once it is where QLC+ looks for it, the show is the same there.
    let mut qlc = library("Dimmer", &["Small"]);
    qlc.add(read_fixture(&folder.read("Acme-Wash.qxf")).unwrap());
    let in_qlc = read_project(&folder.read("new.qxw"), &qlc).unwrap();
    assert_eq!(in_qlc.show.definitions, running.engine.show().definitions);
    assert_eq!(running.save("new.qxw", &qlc).unwrap().changed, [""; 0]);
}
