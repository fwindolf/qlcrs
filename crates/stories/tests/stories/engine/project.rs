use std::fs;
use std::path::PathBuf;

use qlcrs_core::*;
use qlcrs_engine::{Engine, Unsaved};
use qlcrs_qlc::{Library, Original, read_project};

use super::stage::*;
use crate::{Test, tests};

pub fn tests() -> Vec<Test> {
    tests![
        new_project,
        choose_startup_function,
        startup_function_runs,
        save_project but "only into a new file, not over the one that was opened",
        save_project_as,
        unknown_content_survives,
        undo_redo,
        stop_all,
        stop_all_fading,
        blackout,
        grand_master,
        grand_master_limit,
        grand_master_all_channels,
        grand_master_by_controller,
        live_edit_function,
        feedback_defaults,
    ]
}

fn new_project() {
    let mut stage = Stage::playing(scene(&[(PAR, 1, 200)]));
    assert_eq!(stage.look(1), [200]);
    stage.engine.open(None, Show::default(), Original::default(), Unsaved::default());
    assert_eq!(*stage.engine.show(), Show::default());
    assert_eq!(stage.running(), []);
}

fn choose_startup_function() {
    let mut stage = Stage::new();
    stage.edit(vec![Command::SetStartup(Some(TEN))]);
    assert_eq!(stage.engine.show().startup, Some(TEN));
    let missing = CommandError::UnknownFunction(IT);
    assert_eq!(stage.refuses(Command::SetStartup(Some(IT))), missing);

    stage.edit(vec![Command::RemoveFunction(TEN)]);
    assert_eq!(stage.engine.show().startup, None);
    stage.engine.undo(None).unwrap();
    assert_eq!(stage.engine.show().startup, Some(TEN));
    stage.edit(vec![Command::SetStartup(None)]);
    assert_eq!(stage.engine.show().startup, None);
}

fn startup_function_runs() {
    let mut stage = Stage::new();
    stage.edit(vec![Command::SetStartup(Some(TEN))]);
    stage.start(TWENTY);
    assert_eq!(stage.running(), [TWENTY], "not while designing");
    stage.engine.act(LiveAction::Operate(true));
    assert_eq!(stage.play(0, 1), [20]);
    assert_eq!(stage.running(), [TWENTY, TEN]);

    // Somebody else switches there too.
    stage.engine.act(LiveAction::Stop(TEN));
    stage.engine.act(LiveAction::Operate(true));
    stage.play(0, 1);
    assert_eq!(stage.running(), [TWENTY]);

    stage.engine.act(LiveAction::Operate(false));
    assert_eq!(stage.play(0, 1), [0]);
    assert_eq!(stage.running(), []);
}

/// A project file from QLC+ in a folder of its own, opened in an engine.
struct OpenFile {
    folder: PathBuf,
    engine: Engine,
}

const FILE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE Workspace>
<Workspace xmlns="http://www.qlcplus.org/Workspace" CurrentWindow="FunctionManager">
 <Creator><Name>Q Light Controller Plus</Name><Version>4.14.3</Version></Creator>
 <Engine>
  <Function ID="10" Type="Collection" Name="Before"/>
  <Function ID="11" Type="Audio" Name="Intro"><Source>intro.mp3</Source></Function>
 </Engine>
 <Extra Note="From a later version"/>
</Workspace>
"#;

impl OpenFile {
    fn new(story: &str) -> Self {
        let name = format!("qlcrs-story-{story}-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("old.qxw"), FILE).unwrap();
        let import = read_project(FILE, &Library::default()).unwrap();
        let mut engine = Engine::new(Show::default(), |_| None);
        engine.open(Some(folder.join("old.qxw")), import.show, import.original, Unsaved::default());
        Self { folder, engine }
    }

    fn rename(&mut self, name: &str) {
        let function = Function { name: name.into(), ..self.engine.show().functions[&IT].clone() };
        self.engine.apply("Test", "Rename", vec![Command::PutFunction(IT, function)]).unwrap();
    }

    /// Returns the text of the new file.
    fn save(&mut self, file: &str) -> Result<String, String> {
        let path = self.folder.join(file);
        let saved = self.engine.start_saving(path.clone())?.write(&Library::default());
        self.engine.end_saving(saved.as_ref().ok());
        assert_eq!(saved?.changed, [""; 0]);
        Ok(fs::read_to_string(path).unwrap())
    }
}

impl Drop for OpenFile {
    fn drop(&mut self) {
        // The folder is a temporary one.
        let _ = fs::remove_dir_all(&self.folder);
    }
}

fn save_project() {
    let mut file = OpenFile::new("save");
    for name in ["First", "Second"] {
        file.rename(name);
        let saved = read_project(&file.save("new.qxw").unwrap(), &Library::default()).unwrap();
        assert_eq!(saved.show, *file.engine.show());
        assert_eq!(saved.show.functions[&IT].name, name);
    }
}

fn save_project_as() {
    let mut file = OpenFile::new("save-as");
    file.rename("After");
    assert!(file.save("new.qxw").unwrap().contains("After"));
    file.save("old.qxw").unwrap_err();
    assert_eq!(fs::read_to_string(file.folder.join("old.qxw")).unwrap(), FILE);
}

fn unknown_content_survives() {
    let mut file = OpenFile::new("unknown");
    file.rename("After");
    let saved = file.save("new.qxw").unwrap();
    for kept in ["Name=\"Intro\"", "<Source>intro.mp3</Source>", "Note=\"From a later version\""] {
        assert!(saved.contains(kept), "{kept} is gone: {saved}");
    }
}

fn undo_redo() {
    let mut stage = Stage::new();
    let before = stage.engine.show().clone();
    stage.edit(vec![
        Command::PutFunction(IT, collection(&[TEN])),
        Command::RemoveFixture(PAR),
        Command::RemoveFixture(PAR_2),
    ]);
    let after = stage.engine.show().clone();
    stage.engine.undo(None).unwrap();
    assert_eq!(*stage.engine.show(), before, "the whole edit is gone");
    stage.engine.redo(None).unwrap();
    assert_eq!(*stage.engine.show(), after);
}

fn stop_all() {
    let mut stage = Stage::playing(chaser(&[TEN, TWENTY], RunOrder::Loop, false));
    stage.start(THIRTY);
    assert_eq!(stage.play(0, 1), [30]);
    stage.engine.act(LiveAction::StopAll { fade_out: 0 });
    assert_eq!(stage.play(0, 1), [0]);
    assert_eq!(stage.running(), []);
}

fn stop_all_fading() {
    let mut stage = Stage::playing(scene(&[(PAR, 1, 200)]));
    stage.play(1, 1);
    stage.engine.act(LiveAction::StopAll { fade_out: 1000 });
    let light = stage.play(1, 10);
    assert!(light.is_sorted_by(|a, b| a > b), "{light:?}");
    assert_eq!((light[4], light[9]), (100, 0));
    assert_eq!(stage.running(), []);
}

/// Red at 200, and the wheel, which is no light, at 70.
fn red_with_wheel() -> Stage {
    Stage::playing(scene(&[(PAR, 1, 200), (PAR, 4, 70)]))
}

fn blackout() {
    let mut stage = red_with_wheel();
    assert_eq!(stage.look(0), [0, 200, 0, 0, 70]);
    stage.engine.act(LiveAction::Blackout(true));
    assert_eq!(stage.look(0), [0, 0, 0, 0, 70]);
    stage.engine.act(LiveAction::Blackout(false));
    assert_eq!(stage.look(0), [0, 200, 0, 0, 70]);
}

fn grand_master() {
    let mut stage = red_with_wheel();
    // A fifth of 255.
    stage.engine.act(LiveAction::GrandMaster(51));
    assert_eq!(stage.look(0), [0, 40, 0, 0, 70]);
}

fn with_master(master: GrandMaster) -> Stage {
    let mut stage = red_with_wheel();
    stage.edit(vec![Command::SetGrandMaster(master)]);
    stage
}

fn grand_master_limit() {
    let mut stage = with_master(GrandMaster { limits: true, ..GrandMaster::default() });
    for (value, expected) in [(51, 51), (210, 200)] {
        stage.engine.act(LiveAction::GrandMaster(value));
        assert_eq!(stage.look(0), [0, expected, 0, 0, 70]);
    }
}

fn grand_master_all_channels() {
    let mut stage = with_master(GrandMaster { all_channels: true, ..GrandMaster::default() });
    stage.engine.act(LiveAction::GrandMaster(51));
    assert_eq!(stage.look(0), [0, 40, 0, 0, 14]);
}

fn grand_master_by_controller() {
    let mut stage = with_master(GrandMaster { control: Some((0, 7)), ..GrandMaster::default() });
    stage.operate(DeskAction::Input { universe: 0, channel: 7, value: 51 });
    assert_eq!(stage.look(0), [0, 40, 0, 0, 70]);
}

fn live_edit_function() {
    let mut stage = Stage::playing(scene(&[(PAR, 1, 100)]));
    stage.start(TEN);
    assert_eq!(stage.look(0), [10, 100]);
    stage.put(scene(&[(PAR, 1, 150)]));
    assert_eq!(stage.look(0), [10, 150], "everything else goes on");
}

fn feedback_defaults() {
    let mut file = OpenFile::new("feedback");
    let lights = |off, on, elsewhere| PadLights { off, on, elsewhere };
    let pad = |channel, lights| {
        let mut feedback = Feedback::default();
        feedback.set_lights(lights);
        let control = Some(Control { universe: 0, channel, feedback });
        let action = ButtonAction::Toggle { function: Some(IT), level: None };
        let trigger = Trigger { control, key: None };
        widget(None, WidgetKind::Button(Button { action, trigger, icon: None }))
    };
    let (dim, own) = (lights(Some(1), Some(6), Some(10)), lights(Some(0), Some(13), None));
    let pads = [(1, dim), (2, dim), (3, own)];
    let commands = pads.map(|(id, lights)| Command::PutWidget(WidgetId(id), pad(id, lights)));
    file.engine.apply("Test", "Pads", commands.into()).unwrap();

    let new = lights(Some(2), Some(5), Some(10));
    file.engine
        .apply("Test", "Lights", vec![Command::ChangePadLights { from: dim, to: new }])
        .unwrap();
    let saved = read_project(&file.save("new.qxw").unwrap(), &Library::default()).unwrap().show;
    assert_eq!(PadLights::usual(&saved.console), Some(new));
    let lights = [1, 2, 3].map(|id| saved.console[&WidgetId(id)].pad().unwrap().lights());
    assert_eq!(lights, [new, new, own]);
}
