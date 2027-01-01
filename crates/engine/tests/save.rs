//! What happens to edits, saved and not saved, without a clock and without clients.

use std::path::PathBuf;
use std::time::{Duration, Instant};
use std::{env, fs, thread};

use qlcrs_api::Recovery;
use qlcrs_core::*;
use qlcrs_engine::{Engine, Saved, Saving, Unsaved};
use qlcrs_qlc::{Library, Original, read_project};

const CHASER: FunctionId = FunctionId(3);

/// A chaser that changes between two looks every second, and three labels.
const SHOW: &str = r#"<Workspace xmlns="http://www.qlcplus.org/Workspace">
<Engine>
 <Fixture><Manufacturer>Generic</Manufacturer><Model>Generic</Model><Mode>Generic</Mode>
  <ID>0</ID><Name>Lamp</Name><Universe>0</Universe><Address>0</Address><Channels>1</Channels>
 </Fixture>
 <Function ID="1" Type="Scene" Name="Low"><FixtureVal ID="0">0,50</FixtureVal></Function>
 <Function ID="2" Type="Scene" Name="High"><FixtureVal ID="0">0,200</FixtureVal></Function>
 <Function ID="3" Type="Chaser" Name="Both">
  <Speed FadeIn="0" FadeOut="0" Duration="1000"/>
  <Direction>Forward</Direction><RunOrder>Loop</RunOrder>
  <SpeedModes FadeIn="Default" FadeOut="Default" Duration="Common"/>
  <Step Number="0" FadeIn="0" Hold="0" FadeOut="0">1</Step>
  <Step Number="1" FadeIn="0" Hold="0" FadeOut="0">2</Step>
 </Function>
</Engine>
<VirtualConsole><Frame Caption="">
 <Label Caption="A" ID="11"><WindowState Width="50" Height="50"/></Label>
 <Label Caption="B" ID="12"><WindowState Width="50" Height="50"/><Appearance><BackgroundImage>pads/b.png</BackgroundImage></Appearance></Label>
 <Label Caption="C" ID="13"><WindowState Width="50" Height="50"/></Label>
</Frame></VirtualConsole>
</Workspace>"#;

/// Has the show in `old/show.qxw`, and is gone after the test.
struct Folder(PathBuf);

impl Folder {
    fn new(test: &str) -> Self {
        let folder =
            env::temp_dir().join(format!("qlcrs-test-saving-{test}-{}", std::process::id()));
        fs::create_dir_all(folder.join("old")).unwrap();
        fs::write(folder.join("old/show.qxw"), SHOW).unwrap();
        Self(folder)
    }

    fn open(&self, engine: &mut Engine, file: &str) -> Recovery {
        let path = self.0.join(file);
        let import =
            read_project(&fs::read_to_string(&path).unwrap(), &Library::default()).unwrap();
        let unsaved = Unsaved::read(&self.state(), Some(&path));
        engine.open(Some(path), import.show, import.original, unsaved);
        engine.snapshot().recovery
    }

    /// An engine that opened the show.
    fn engine(&self) -> Engine {
        let mut engine = Engine::new(Show::default(), |_| None);
        self.open(&mut engine, "old/show.qxw");
        engine
    }

    fn state(&self) -> PathBuf {
        self.0.join("running.json")
    }

    /// The engine that is started after one that ended. It has no show yet.
    fn next_engine(&self) -> Engine {
        let mut engine = Engine::new(Show::default(), |_| None);
        engine.keep_state_in(self.state());
        engine
    }

    /// What is kept of edits, once it is not the same any more.
    fn wait_for_edits(&self, before: &[u8]) -> Vec<u8> {
        let limit = Instant::now() + Duration::from_secs(20);
        while Instant::now() < limit {
            let kept = self.edits().and_then(|path| fs::read(path).ok()).unwrap_or_default();
            if kept != before {
                return kept;
            }
            thread::sleep(Duration::from_millis(5));
        }
        panic!("no edit was written");
    }

    fn edits(&self) -> Option<PathBuf> {
        let mut files = fs::read_dir(&self.0).unwrap().map(|file| file.unwrap().path());
        files.find(|path| path.extension().is_some_and(|extension| extension == "edits"))
    }

    fn start(&self, engine: &mut Engine, file: &str) -> Result<Saving, String> {
        engine.start_saving(self.0.join(file))
    }

    fn save(&self, engine: &mut Engine, file: &str) -> Result<Saved, String> {
        let saved = self.start(engine, file)?.write(&Library::default());
        engine.end_saving(saved.as_ref().ok());
        saved
    }

    fn read(&self, file: &str) -> String {
        fs::read_to_string(self.0.join(file)).unwrap()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn rename(engine: &mut Engine, name: &str) {
    let chaser = Function { name: name.into(), ..engine.show().functions[&CHASER].clone() };
    engine.apply("Test", "Rename", vec![Command::PutFunction(CHASER, chaser)]).unwrap();
}

fn is_saved(engine: &Engine) -> bool {
    let snapshot = engine.snapshot();
    snapshot.saved == snapshot.number
}

#[test]
fn keeps_what_another_program_saved_in_between() {
    let folder = Folder::new("between");
    let mut engine = folder.engine();
    folder.save(&mut engine, "new.qxw").unwrap();
    let changed = folder.read("new.qxw").replace("Both", "Changed in QLC+");
    fs::write(folder.0.join("new.qxw"), &changed).unwrap();
    rename(&mut engine, "Edited");
    let error = folder.save(&mut engine, "new.qxw").err().unwrap();
    assert!(error.contains("Another program changed"), "{error}");
    assert_eq!(folder.read("new.qxw"), changed);
    assert!(!is_saved(&engine));
}

/// What is in the folder of the show, apart from the show itself.
fn copies(folder: &Folder) -> Vec<String> {
    let files = fs::read_dir(folder.0.join("old")).unwrap();
    let names = files.map(|file| file.unwrap().file_name().into_string().unwrap());
    let mut names: Vec<_> = names.filter(|name| name != "show.qxw").collect();
    names.sort();
    names
}

#[test]
fn keeps_each_version_of_qlc_once() {
    let folder = Folder::new("versions");
    for name in ["First", "Second"] {
        // The second engine opens what the first one saved.
        let mut engine = folder.engine();
        rename(&mut engine, name);
        folder.save(&mut engine, "old/show.qxw").unwrap();
        assert!(folder.read("old/show.qxw").contains(name) && is_saved(&engine));
        assert_eq!(copies(&folder), ["show before QLCrs.qxw"]);
        assert_eq!(folder.read("old/show before QLCrs.qxw"), SHOW);
    }

    let from_qlc = SHOW.replace("Both", "Changed in QLC+");
    fs::write(folder.0.join("old/show.qxw"), &from_qlc).unwrap();
    let mut engine = folder.engine();
    folder.save(&mut engine, "old/show.qxw").unwrap();
    assert_eq!(copies(&folder), ["show before QLCrs 2.qxw", "show before QLCrs.qxw"]);
    assert_eq!(folder.read("old/show before QLCrs 2.qxw"), from_qlc);
    assert_eq!(folder.read("old/show before QLCrs.qxw"), SHOW);
}

#[test]
fn what_qlc_saved_since_it_was_opened_is_not_replaced() {
    let folder = Folder::new("since");
    let mut engine = folder.engine();
    let from_qlc = SHOW.replace("Both", "Changed in QLC+");
    fs::write(folder.0.join("old/show.qxw"), &from_qlc).unwrap();
    let error = folder.save(&mut engine, "old/show.qxw").err().unwrap();
    assert!(error.contains("Another program changed"), "{error}");
    assert_eq!(folder.read("old/show.qxw"), from_qlc);
    assert_eq!(copies(&folder), [""; 0]);
}

#[test]
fn keeps_the_version_of_qlc_although_its_file_is_gone() {
    let folder = Folder::new("removed");
    let mut engine = folder.engine();
    fs::remove_file(folder.0.join("old/show.qxw")).unwrap();
    folder.save(&mut engine, "old/show.qxw").unwrap();
    assert_eq!(folder.read("old/show before QLCrs.qxw"), SHOW);
}

#[test]
fn replaces_nothing_without_a_copy() {
    let folder = Folder::new("copy");
    let mut engine = folder.engine();
    // Every name is taken.
    for number in 1..=100 {
        let number = if number == 1 { String::new() } else { format!(" {number}") };
        fs::write(folder.0.join(format!("old/show before QLCrs{number}.qxw")), "mine").unwrap();
    }
    let error = folder.save(&mut engine, "old/show.qxw").err().unwrap();
    assert!(error.contains("too many copies"), "{error}");
    assert_eq!(folder.read("old/show.qxw"), SHOW);
    assert_eq!(copies(&folder).len(), 100);
}

#[test]
fn leaves_files_beside_it_alone() {
    let folder = Folder::new("beside");
    let mut engine = folder.engine();
    fs::write(folder.0.join("new.qxw.new1"), "mine").unwrap();
    folder.save(&mut engine, "new.qxw").unwrap();
    assert_eq!(folder.read("new.qxw.new1"), "mine");
    assert!(!folder.0.join("new.qxw.new2").exists());
}

#[test]
fn saves_one_at_a_time() {
    let folder = Folder::new("twice");
    let mut engine = folder.engine();
    let first = folder.start(&mut engine, "one.qxw").unwrap();
    assert!(folder.start(&mut engine, "two.qxw").is_err());
    let saved = first.write(&Library::default()).unwrap();
    engine.end_saving(Some(&saved));
    folder.save(&mut engine, "two.qxw").unwrap();
    // After a failure, too.
    folder.save(&mut engine, "old/show.qxw").err().unwrap();
    folder.save(&mut engine, "two.qxw").unwrap();
}

#[test]
fn edits_during_a_save_are_not_saved() {
    let folder = Folder::new("during");
    let mut engine = folder.engine();
    let saving = folder.start(&mut engine, "new.qxw").unwrap();
    rename(&mut engine, "Later");
    let saved = saving.write(&Library::default()).unwrap();
    engine.end_saving(Some(&saved));
    assert!(!is_saved(&engine));
    assert!(!folder.read("new.qxw").contains("Later"));
}

#[test]
fn a_save_that_ends_late_does_not_count_for_the_next_project() {
    let folder = Folder::new("late");
    let mut engine = folder.engine();
    let saving = folder.start(&mut engine, "new.qxw").unwrap();
    folder.open(&mut engine, "old/show.qxw");
    let saved = saving.write(&Library::default()).unwrap();
    engine.end_saving(Some(&saved));
    assert_eq!(engine.snapshot().project, Some(folder.0.join("old/show.qxw")));
    rename(&mut engine, "Edited");
    assert!(folder.save(&mut engine, "new.qxw").is_err(), "it belongs to the first show");
}

#[test]
fn pictures_stay_where_they_are() {
    let folder = Folder::new("pictures");
    let mut engine = folder.engine();
    assert_eq!(folder.save(&mut engine, "new.qxw").unwrap().changed, [""; 0]);
    let picture = format!("{}/pads/b.png", folder.0.join("old").display());
    let read = read_project(&folder.read("new.qxw"), &Library::default()).unwrap().show;
    assert_eq!(read.console[&WidgetId(12)].style.picture.as_ref(), Some(&picture));
}

#[test]
fn a_saved_show_goes_on_after_a_restart() {
    let folder = Folder::new("restart");
    let state = folder.0.join("running.json");
    let mut engine = Engine::new(Show::default(), |_| None);
    engine.keep_state_in(state.clone());
    folder.open(&mut engine, "old/show.qxw");
    engine.act(LiveAction::Start(CHASER));
    engine.apply("Test", "Delete", vec![Command::RemoveWidget(WidgetId(12))]).unwrap();
    folder.save(&mut engine, "new.qxw").unwrap();
    for _ in 0..75 {
        engine.tick(Duration::from_millis(20));
    }
    assert_eq!(engine.frames()[0][0], 200, "the second look");
    engine.end();

    let mut engine = Engine::new(Show::default(), |_| None);
    engine.keep_state_in(state);
    folder.open(&mut engine, "new.qxw");
    engine.tick(Duration::from_millis(20));
    assert_eq!(engine.frames()[0][0], 200, "not from the start");
}

#[test]
fn sliders_without_numbers_keep_their_places_after_a_restart() {
    let folder = Folder::new("numbers");
    let state = folder.0.join("running.json");
    let slider = |channel| {
        format!(
            "<Slider Caption=\"{channel}\"><WindowState Width=\"9\" Height=\"9\"/><SliderMode>Level</SliderMode>\
             <Level LowLimit=\"0\" HighLimit=\"255\" Value=\"0\"><Channel Fixture=\"0\">{channel}</Channel></Level></Slider>"
        )
    };
    let file = SHOW.replace("<Channels>1<", "<Channels>3<");
    let file = file.replace("</Frame>", &format!("{}</Frame>", [0, 1, 2].map(slider).concat()));
    fs::write(folder.0.join("old/show.qxw"), file).unwrap();
    let mut engine = Engine::new(Show::default(), |_| None);
    engine.keep_state_in(state.clone());
    folder.open(&mut engine, "old/show.qxw");
    let slider = |caption: &str| {
        let mut console = engine.show().console.iter();
        *console.find(|(_, widget)| widget.caption == caption).unwrap().0
    };
    let (first, second) = (slider("0"), slider("1"));
    engine.apply("Test", "Delete", vec![Command::RemoveWidget(first)]).unwrap();
    engine.operate(None, DeskAction::Move(second, 200));
    folder.save(&mut engine, "new.qxw").unwrap();
    engine.tick(Duration::from_millis(20));
    assert_eq!(engine.frames()[0][..3], [0, 200, 0]);
    engine.end();

    let mut engine = Engine::new(Show::default(), |_| None);
    engine.keep_state_in(state);
    folder.open(&mut engine, "new.qxw");
    engine.tick(Duration::from_millis(20));
    assert_eq!(engine.frames()[0][..3], [0, 200, 0]);
}

/// Saves a console with one of each after it was used, and returns what it opens with.
fn console_as_left(test: &str, creator: &str) -> [WidgetState; 8] {
    let folder = Folder::new(test);
    let level = |more: &str| {
        format!(
            "{more}Level</SliderMode><Level LowLimit=\"10\" HighLimit=\"220\" Value=\"20\"><Channel Fixture=\"0\">0</Channel></Level></Slider>"
        )
    };
    let widgets = [
        level("<Slider Caption=\"Level\">PLACE<SliderMode>"),
        level("<Slider Caption=\"Follows\">PLACE<SliderMode Monitor=\"true\">"),
        "<Slider Caption=\"Submaster\">PLACE<SliderMode>Submaster</SliderMode><Level Value=\"255\"/></Slider>".into(),
        "<XYPad Caption=\"Pad\">PLACE<Pan Position=\"0\"/><Tilt Position=\"0\"/></XYPad>".into(),
        "<Frame Caption=\"Pages\">PLACE<Multipage PagesNum=\"3\" CurrentPage=\"0\"/></Frame>".into(),
        "<Frame Caption=\"Off\">PLACE<Disabled>False</Disabled></Frame>".into(),
        "<SpeedDial Caption=\"Dial\">PLACE<Time>500</Time></SpeedDial>".into(),
        "<Clock Caption=\"Clock\" Type=\"Clock\" Enable=\"True\">PLACE</Clock>".into(),
    ];
    let widgets = widgets.concat().replace("PLACE", "<WindowState Width=\"9\" Height=\"9\"/>");
    let file = SHOW.replacen("</Frame>", &format!("{widgets}</Frame>"), 1);
    let file = file.replacen("<Engine>", &format!("{creator}<Engine>"), 1);
    fs::write(folder.0.join("old/show.qxw"), file).unwrap();
    let mut engine = folder.engine();
    let ids = |engine: &Engine| {
        let console = engine.show().console.clone();
        ["Level", "Follows", "Submaster", "Pad", "Pages", "Off", "Dial", "Clock"]
            .map(|caption| *console.iter().find(|(_, widget)| widget.caption == caption).unwrap().0)
    };
    let [level, follows, submaster, pad, pages, off, dial, clock] = ids(&engine);
    for action in [
        DeskAction::Move(level, 150),
        DeskAction::Move(follows, 150),
        DeskAction::Move(submaster, 90),
        DeskAction::Pad(pad, PadAction::Move(PadPoint { x: 100.75, y: 30.25 })),
        DeskAction::Pad(pad, PadAction::Narrow(PadRange { x: (10, 60), y: (20, 70) })),
        DeskAction::Turn(pages, 2),
        DeskAction::Enable(off, false),
        DeskAction::Dial(dial, DialAction::Time(1200)),
        DeskAction::Clock(clock, ClockAction::Toggle),
    ] {
        engine.operate(None, action);
    }
    let before = engine.show().clone();
    let saved = folder.save(&mut engine, "new.qxw").unwrap();
    assert_eq!(saved.changed, Vec::<String>::new(), "{test}");
    assert!(is_saved(&engine));
    assert!(*engine.show() == before, "saving is no edit");
    folder.open(&mut engine, "new.qxw");
    let desk = engine.snapshot().desk;
    ids(&engine).map(|id| desk[&id].clone())
}

#[test]
fn the_console_opens_as_it_was_left() {
    let qlc5 = "<Creator><Name>Q Light Controller Plus</Name><Version>5.4.0</Version></Creator>";
    // Of pads and dials, QLCrs does not know all that QLC+ 5 writes.
    let whole = PadRange::default();
    let narrow = PadRange { x: (10, 60), y: (20, 70) };
    for (test, creator, place, range, time) in [
        ("left-4", "", PadPoint { x: 100.0, y: 30.0 }, narrow, 1200),
        ("left-5", qlc5, PadPoint::default(), whole, 500),
    ] {
        let [level, follows, submaster, pad, pages, off, dial, clock] =
            console_as_left(test, creator);
        let value = |state| match state {
            WidgetState::Slider { value, .. } => value,
            other => panic!("{other:?}"),
        };
        // QLC+ 5 would hold the channels of the second one.
        assert_eq!([level, follows, submaster].map(value), [150, 20, 90], "{test}");
        let WidgetState::XyPad(pad) = pad else { panic!("{pad:?}") };
        assert_eq!((pad.position, pad.range), (place, range), "{test}");
        assert!(matches!(pages, WidgetState::Frame { page: 2, enabled: true, .. }), "{test}");
        assert!(matches!(off, WidgetState::Frame { enabled: false, .. }), "{test}");
        assert!(matches!(dial, WidgetState::SpeedDial { time: it, .. } if it == time), "{test}");
        assert!(matches!(clock, WidgetState::Clock(clock) if !clock.enabled), "{test}");
    }
}

fn name(engine: &Engine) -> &str {
    &engine.show().functions[&CHASER].name
}

fn run(engine: &mut Engine, ticks: u32) {
    for _ in 0..ticks {
        engine.tick(Duration::from_millis(20));
    }
}

#[test]
fn edits_and_the_running_show_come_back_after_a_crash() {
    let folder = Folder::new("crash");
    let mut engine = folder.next_engine();
    assert!(!folder.open(&mut engine, "old/show.qxw").has_unsaved);
    let original = folder.read("old/show.qxw");
    engine.act(LiveAction::Start(CHASER));
    rename(&mut engine, "One");
    rename(&mut engine, "Two");
    rename(&mut engine, "Three");
    engine.undo(None).unwrap();
    run(&mut engine, 75);
    assert_eq!(engine.frames()[0][0], 200, "the second look");
    // Ends like any other, but without saving.
    engine.end();

    let mut engine = folder.next_engine();
    let opened = folder.open(&mut engine, "old/show.qxw");
    assert!(opened.has_unsaved && opened.problem.is_none(), "{:?}", opened.problem);
    assert!(!is_saved(&engine));
    assert_eq!(folder.read("old/show.qxw"), original);
    assert_eq!(name(&engine), "Two");
    run(&mut engine, 1);
    assert_eq!(engine.frames()[0][0], 200, "not from the start");
    engine.redo(None).unwrap();
    assert_eq!(name(&engine), "Three");
    for _ in 0..3 {
        engine.undo(None).unwrap();
    }
    assert_eq!(name(&engine), "Both");
}

/// The lights stand still while the engine opens a show.
#[cfg(unix)]
#[test]
fn a_disk_that_hangs_does_not_hold_up_a_show_with_edits() {
    let folder = Folder::new("hanging-disk");
    let mut engine = folder.next_engine();
    folder.open(&mut engine, "old/show.qxw");
    rename(&mut engine, "Edited");
    engine.end();

    let path = folder.0.join("old/show.qxw");
    let import = read_project(SHOW, &Library::default()).unwrap();
    let mut engine = folder.next_engine();
    let unsaved = Unsaved::read(&folder.state(), Some(&path));
    // Whoever opens a pipe to write waits until somebody reads it.
    let edits = folder.edits().unwrap();
    fs::remove_file(&edits).unwrap();
    assert!(std::process::Command::new("mkfifo").arg(&edits).status().unwrap().success());
    let reader = thread::spawn(move || {
        thread::sleep(Duration::from_secs(3));
        fs::File::open(edits)
    });
    let start = Instant::now();
    engine.open(Some(path), import.show, import.original, unsaved);
    assert!(start.elapsed() < Duration::from_secs(1), "{:?}", start.elapsed());
    assert_eq!(name(&engine), "Edited");
    reader.join().unwrap().unwrap();
}

#[test]
fn a_crash_loses_at_most_the_last_line() {
    let folder = Folder::new("torn");
    let mut engine = folder.next_engine();
    folder.open(&mut engine, "old/show.qxw");
    rename(&mut engine, "One");
    run(&mut engine, 1);
    let first = folder.wait_for_edits(b"");
    rename(&mut engine, "Two");
    run(&mut engine, 60);
    let both = folder.wait_for_edits(&first);
    assert!(both.starts_with(&first), "an edit adds a line, and writes nothing again");
    drop(engine);
    fs::write(folder.edits().unwrap(), &both[..both.len() - 5]).unwrap();

    let mut engine = folder.next_engine();
    assert!(folder.open(&mut engine, "old/show.qxw").problem.is_none());
    assert_eq!(name(&engine), "One");
    // What comes next is behind a complete line again.
    rename(&mut engine, "Next");
    engine.end();
    let mut engine = folder.next_engine();
    assert!(folder.open(&mut engine, "old/show.qxw").problem.is_none());
    assert_eq!(name(&engine), "Next");
}

#[test]
fn saving_and_opening_end_what_is_kept() {
    let folder = Folder::new("ended");
    let mut engine = folder.next_engine();
    folder.open(&mut engine, "old/show.qxw");
    rename(&mut engine, "Dropped");
    run(&mut engine, 1);
    folder.wait_for_edits(b"");
    // On purpose, so the file counts.
    assert!(!folder.open(&mut engine, "old/show.qxw").has_unsaved);
    assert_eq!(name(&engine), "Both");
    rename(&mut engine, "Saved");
    folder.save(&mut engine, "new.qxw").unwrap();
    engine.end();
    assert_eq!(folder.edits(), None);
    let mut engine = folder.next_engine();
    assert!(!folder.open(&mut engine, "new.qxw").has_unsaved);
    assert_eq!(name(&engine), "Saved");
}

#[test]
fn edits_during_and_after_a_save_come_back() {
    let folder = Folder::new("later");
    let mut engine = folder.next_engine();
    folder.open(&mut engine, "old/show.qxw");
    rename(&mut engine, "Before");
    let saving = folder.start(&mut engine, "new.qxw").unwrap();
    rename(&mut engine, "During");
    let saved = saving.write(&Library::default()).unwrap();
    engine.end_saving(Some(&saved));
    run(&mut engine, 1);
    engine.end();
    let mut engine = folder.next_engine();
    assert!(folder.open(&mut engine, "new.qxw").has_unsaved);
    assert_eq!(name(&engine), "During");

    folder.save(&mut engine, "newer.qxw").unwrap();
    engine.apply("Test", "Delete", vec![Command::RemoveWidget(WidgetId(12))]).unwrap();
    engine.undo(None).unwrap();
    rename(&mut engine, "After");
    engine.undo(None).unwrap();
    engine.end();
    let mut engine = folder.next_engine();
    // The show is what the file holds, but the edit can be repeated.
    assert!(!folder.open(&mut engine, "newer.qxw").has_unsaved);
    assert_eq!(name(&engine), "During");
    engine.redo(None).unwrap();
    assert_eq!(name(&engine), "After");
}

#[test]
fn undoing_what_was_saved_comes_back() {
    let folder = Folder::new("undo-saved");
    let mut engine = folder.next_engine();
    folder.open(&mut engine, "old/show.qxw");
    rename(&mut engine, "Saved");
    folder.save(&mut engine, "new.qxw").unwrap();
    engine.undo(None).unwrap();
    engine.end();
    let mut engine = folder.next_engine();
    assert!(folder.open(&mut engine, "new.qxw").has_unsaved);
    assert_eq!(name(&engine), "Both");
}

#[test]
fn edits_do_not_go_into_a_file_that_changed() {
    let folder = Folder::new("changed");
    let mut engine = folder.next_engine();
    folder.open(&mut engine, "old/show.qxw");
    rename(&mut engine, "Edited");
    engine.end();
    let file = folder.0.join("old/show.qxw");
    fs::write(&file, SHOW.replace("Both", "QLC+")).unwrap();
    let mut engine = folder.next_engine();
    let opened = folder.open(&mut engine, "old/show.qxw");
    assert!(!opened.has_unsaved);
    assert!(opened.problem.unwrap().contains("show.qxw has changed since"));
    assert_eq!(name(&engine), "QLC+");
    engine.end();
    // The earlier version is still good for them.
    fs::write(&file, SHOW).unwrap();
    let mut engine = folder.next_engine();
    assert!(folder.open(&mut engine, "old/show.qxw").has_unsaved);
    assert_eq!(name(&engine), "Edited");
}

#[test]
fn edits_that_end_the_engine_do_so_twice_at_most() {
    let folder = Folder::new("loop");
    let mut engine = folder.next_engine();
    folder.open(&mut engine, "old/show.qxw");
    rename(&mut engine, "Fatal");
    engine.end();
    let mut kept = folder.wait_for_edits(b"");
    for _ in 0..2 {
        assert!(folder.open(&mut folder.next_engine(), "old/show.qxw").has_unsaved);
        // A busy disk gets the attempt a little later.
        kept = folder.wait_for_edits(&kept);
    }
    let opened = folder.open(&mut folder.next_engine(), "old/show.qxw");
    folder.wait_for_edits(&kept);
    assert!(!opened.has_unsaved);
    let problem = opened.problem.unwrap();
    let path = problem.split("They are in ").nth(1).unwrap().trim_end_matches('.');
    assert!(fs::read_to_string(path).unwrap().contains("Fatal"));
    assert!(folder.open(&mut folder.next_engine(), "old/show.qxw").problem.is_none());
}

#[test]
fn a_restart_that_went_well_does_not_count_as_a_try() {
    let folder = Folder::new("proven");
    let mut engine = folder.next_engine();
    folder.open(&mut engine, "old/show.qxw");
    rename(&mut engine, "Fine");
    engine.end();
    for ends in [true, true, true, false, false, false] {
        let mut engine = folder.next_engine();
        assert!(folder.open(&mut engine, "old/show.qxw").has_unsaved);
        if ends {
            engine.end();
        } else {
            let before = fs::read(folder.edits().unwrap()).unwrap();
            run(&mut engine, 11 * 50);
            folder.wait_for_edits(&before);
        }
    }
}

#[test]
fn edits_survive_a_file_that_disappears() {
    let folder = Folder::new("gone");
    let mut engine = folder.next_engine();
    folder.open(&mut engine, "old/show.qxw");
    rename(&mut engine, "One");
    run(&mut engine, 1);
    folder.wait_for_edits(b"");
    fs::remove_file(folder.edits().unwrap()).unwrap();
    rename(&mut engine, "Two");
    let limit = Instant::now() + Duration::from_secs(20);
    while folder.edits().is_none() {
        assert!(Instant::now() < limit, "nothing is written any more");
        run(&mut engine, 10);
        thread::sleep(Duration::from_millis(1));
    }
    engine.act(LiveAction::GrandMaster(77));
    engine.end();
    let mut engine = folder.next_engine();
    assert!(folder.open(&mut engine, "old/show.qxw").has_unsaved);
    assert_eq!(name(&engine), "Two");
    assert_eq!(engine.snapshot().live.grand_master, 77);
}

#[test]
fn dragging_a_large_thing_writes_little() {
    let folder = Folder::new("large");
    let mut engine = folder.next_engine();
    folder.open(&mut engine, "old/show.qxw");
    let text = "x".repeat(200_000);
    let mut kept = Vec::new();
    // Two minutes of dragging something of 200 kB.
    for step in 0..2 * 60 * 50 {
        if step % 5 == 0 {
            rename(&mut engine, &format!("{text}{step}"));
        }
        run(&mut engine, 1);
        if step == 0 {
            kept = folder.wait_for_edits(b"");
        }
    }
    drop(engine);
    assert!(kept.len() < 1_000_000);
    let size = fs::metadata(folder.edits().unwrap()).unwrap().len();
    assert!(size < 20_000_000, "{size} bytes");
}

#[test]
fn edits_after_a_save_with_other_numbers_come_back() {
    let folder = Folder::new("renumbered");
    // Widgets without numbers get them when the show is opened, by their order.
    let file = [" ID=\"11\"", " ID=\"12\"", " ID=\"13\""];
    let file = file.iter().fold(SHOW.to_owned(), |file, id| file.replace(id, ""));
    fs::write(folder.0.join("old/show.qxw"), file).unwrap();
    let mut engine = folder.next_engine();
    folder.open(&mut engine, "old/show.qxw");
    let find = |engine: &Engine, caption: &str| {
        let console = &engine.show().console;
        console.iter().find(|(_, widget)| widget.caption == caption).map(|(&id, _)| id)
    };
    let first = find(&engine, "A").unwrap();
    engine.apply("Test", "Delete", vec![Command::RemoveWidget(first)]).unwrap();
    folder.save(&mut engine, "new.qxw").unwrap();
    let second = find(&engine, "B").unwrap();
    engine.apply("Test", "Delete", vec![Command::RemoveWidget(second)]).unwrap();
    engine.end();
    let mut engine = folder.next_engine();
    assert!(folder.open(&mut engine, "new.qxw").problem.is_none());
    assert!(find(&engine, "A").is_none() && find(&engine, "B").is_none());
    assert!(find(&engine, "C").is_some());
}

fn add(engine: &mut Engine) {
    let command = Command::PutMidiTemplate("Pad".into(), vec![1]);
    engine.apply("Test", "Add", vec![command]).unwrap();
}

#[test]
fn a_new_show_comes_back_until_it_is_dropped_or_saved() {
    let folder = Folder::new("new-show");
    let has_edit = |engine: &Engine| engine.show().midi_templates.contains_key("Pad");
    let bring_back = || {
        let mut engine = folder.next_engine();
        engine.bring_back_new_show(Unsaved::read(&folder.state(), None));
        engine
    };
    let mut engine = bring_back();
    // Nobody asked for a new show, and it is one anyway.
    add(&mut engine);
    engine.act(LiveAction::GrandMaster(77));
    engine.end();

    let mut engine = bring_back();
    assert!(has_edit(&engine) && engine.snapshot().recovery.has_unsaved);
    assert!(!is_saved(&engine));
    assert_eq!((engine.snapshot().project, engine.snapshot().live.grand_master), (None, 77));
    // Nobody saw it yet, so another project does not drop it, however often that happens.
    for _ in 0..3 {
        folder.open(&mut engine, "old/show.qxw");
        assert!(!has_edit(&engine));
        engine.end();
        // Later than anybody expects the lights to go on.
        fs::remove_file(folder.state()).unwrap();
        engine = bring_back();
        assert!(has_edit(&engine));
    }

    folder.save(&mut engine, "new.qxw").unwrap();
    engine.end();
    let mut engine = bring_back();
    assert!(!has_edit(&engine), "it has a file now");
    add(&mut engine);
    engine.end();
    let mut engine = bring_back();
    // On purpose.
    engine.open(None, Show::default(), Original::default(), Unsaved::default());
    engine.end();
    assert!(!has_edit(&bring_back()));
}

#[test]
fn a_new_show_waits_while_another_project_was_running() {
    let folder = Folder::new("both");
    let mut engine = folder.next_engine();
    add(&mut engine);
    engine.end();
    let mut engine = folder.next_engine();
    folder.open(&mut engine, "old/show.qxw");
    engine.act(LiveAction::Start(CHASER));
    run(&mut engine, 75);
    engine.end();

    // The second one ends before the project is open again.
    for _ in 0..2 {
        let mut engine = folder.next_engine();
        engine.bring_back_new_show(Unsaved::read(&folder.state(), None));
        assert!(engine.show().midi_templates.is_empty(), "its outputs would go dark");
        assert!(engine.snapshot().recovery.problem.is_some());
        run(&mut engine, 60);
        engine.end();
    }
    let mut engine = folder.next_engine();
    folder.open(&mut engine, "old/show.qxw");
    assert_eq!(engine.snapshot().recovery, Recovery::default());
    run(&mut engine, 1);
    assert_eq!(engine.frames()[0][0], 200, "the second look goes on");
    engine.end();

    fs::remove_file(folder.state()).unwrap();
    let mut engine = folder.next_engine();
    engine.bring_back_new_show(Unsaved::read(&folder.state(), None));
    assert!(!engine.show().midi_templates.is_empty(), "it is still kept");
}

#[test]
fn a_new_show_that_ran_well_is_not_given_up() {
    let folder = Folder::new("new-proven");
    let mut engine = folder.next_engine();
    add(&mut engine);
    engine.end();
    for _ in 0..4 {
        fs::remove_file(folder.state()).unwrap();
        let mut engine = folder.next_engine();
        engine.bring_back_new_show(Unsaved::read(&folder.state(), None));
        assert_eq!(engine.snapshot().recovery, Recovery { has_unsaved: true, problem: None });
        // Long enough, but between two writes, which are a second apart.
        engine.tick(Duration::from_millis(1_700));
        run(&mut engine, 420);
        folder.open(&mut engine, "old/show.qxw");
        engine.end();
    }
}
