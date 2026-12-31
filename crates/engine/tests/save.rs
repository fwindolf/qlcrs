//! What happens around saving, without a clock and without clients.

use std::path::PathBuf;
use std::time::Duration;
use std::{env, fs};

use qlcrs_core::*;
use qlcrs_engine::{Engine, Saved, Saving};
use qlcrs_qlc::{Library, read_project};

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

    fn open(&self, engine: &mut Engine, file: &str) {
        let path = self.0.join(file);
        let import =
            read_project(&fs::read_to_string(&path).unwrap(), &Library::default()).unwrap();
        engine.open(Some(path), import.show, import.original);
    }

    /// An engine that opened the show.
    fn engine(&self) -> Engine {
        let mut engine = Engine::new(Show::default(), |_| None);
        self.open(&mut engine, "old/show.qxw");
        engine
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
    engine.operate(DeskAction::Move(second, 200));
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
