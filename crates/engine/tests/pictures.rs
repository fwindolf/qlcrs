//! Pictures of matrices come from the folder of the project.

use std::path::PathBuf;
use std::time::{Duration, Instant};
use std::{env, fs, thread};

use qlcrs_core::{FunctionId, LiveAction, Show};
use qlcrs_engine::{Engine, Unsaved};
use qlcrs_qlc::{Library, read_project};

const FOUND: FunctionId = FunctionId(1);
const MISSING: FunctionId = FunctionId(2);

/// Two matrices of one lamp. The picture of the second one is missing.
fn show() -> String {
    let matrix = |id: u32, file: &str| {
        format!(
            "<Function ID=\"{id}\" Type=\"RGBMatrix\" Name=\"M\">\
             <Speed FadeIn=\"0\" FadeOut=\"0\" Duration=\"100\"/>\
             <Algorithm Type=\"Image\"><Filename>{file}</Filename></Algorithm>\
             <ControlMode>Dimmer</ControlMode><FixtureGroup>0</FixtureGroup></Function>"
        )
    };
    format!(
        "<Workspace><Engine><Fixture><Manufacturer>Generic</Manufacturer><Model>Generic</Model>\
         <Mode>Generic</Mode><ID>0</ID><Name>Lamp</Name><Universe>0</Universe>\
         <Address>0</Address><Channels>1</Channels></Fixture>\
         <FixtureGroup ID=\"0\"><Name>Lamp</Name><Size X=\"1\" Y=\"1\"/>\
         <Head X=\"0\" Y=\"0\" Fixture=\"0\">0</Head></FixtureGroup>{}{}</Engine></Workspace>",
        matrix(1, "logo.ppm"),
        matrix(2, "missing.png"),
    )
}

#[test]
fn a_matrix_shows_the_picture_beside_the_project() {
    let folder: PathBuf =
        env::temp_dir().join(format!("qlcrs-test-pictures-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("logo.ppm"), "P3 1 1 255 255 255 255\n").unwrap();
    let import = read_project(&show(), &Library::default()).unwrap();
    let mut engine = Engine::new(Show::default(), |_| None);
    let project = folder.join("show.qxw");
    engine.open(Some(project), import.show, import.original, Unsaved::default());
    assert_eq!(engine.snapshot().folder.as_ref(), Some(&folder));

    engine.act(LiveAction::Start(FOUND));
    let start = Instant::now();
    while engine.frames()[0][0] == 0 || engine.snapshot().devices.matrix_problems.is_empty() {
        assert!(start.elapsed() < Duration::from_secs(30), "the picture never comes");
        engine.tick(Duration::from_millis(20));
        thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(engine.frames()[0][0], 255);
    let problems = engine.snapshot().devices.matrix_problems;
    assert_eq!(problems.keys().collect::<Vec<_>>(), [&MISSING]);
    assert!(problems[&MISSING].contains("missing.png"));
    // The system cleans up what is left.
    let _ = fs::remove_dir_all(&folder);
}
