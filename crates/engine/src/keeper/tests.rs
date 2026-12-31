use qlcrs_core::{DeskAction, WidgetId};
use qlcrs_qlc::{Library, read_project};

use super::*;

const TICK: Duration = Duration::from_millis(20);
const LOOK: FunctionId = FunctionId(3);
/// It starts the look. Its frame is off in the file.
const FADER: WidgetId = WidgetId(8);
/// The submaster.
const MASTER: WidgetId = WidgetId(9);

fn show() -> Show {
    let file = include_str!("../../../qlc/tests/show.qxw");
    let mut show = read_project(file, &Library::default()).unwrap().show;
    for widget in show.console.values_mut() {
        if let qlcrs_core::WidgetKind::Frame(frame) = &mut widget.kind {
            frame.enabled = true;
        }
    }
    show
}

/// An hour of a show. Returns the size of everything that would be written.
fn an_hour(mut each_tick: impl FnMut(u32, &mut Playback) -> bool) -> Vec<usize> {
    let mut playback = Playback::default();
    playback.set_plan(Plan::new(&show()).into());
    let mut memory =
        Memory { project: Some("show.qxw".into()), touched: true, ..Memory::default() };
    let mut written = Vec::new();
    for tick in 0..60 * 60 * 50 {
        memory.touched |= each_tick(tick, &mut playback);
        playback.tick(TICK);
        written.extend(memory.after(TICK, &playback).map(|content| content.len()));
    }
    written
}

#[test]
fn a_show_that_runs_by_itself_is_written_twice_a_minute() {
    let written = an_hour(|tick, playback| {
        if tick == 0 {
            playback.act(LiveAction::Start(LOOK));
        }
        false
    });
    assert!((110..=125).contains(&written.len()), "{} times", written.len());
}

#[test]
fn a_controller_that_changes_nothing_writes_nothing_more() {
    let written = an_hour(|_, playback| {
        playback.operate(DeskAction::Input { universe: 0, channel: 7, value: 1 });
        true
    });
    assert!((110..=125).contains(&written.len()), "{} times", written.len());
}

#[test]
fn a_fader_that_never_rests_has_a_limit() {
    let written = an_hour(|tick, playback| {
        playback.operate(DeskAction::Move(FADER, (tick % 200) as u8 + 1));
        true
    });
    assert!((100..=3_600).contains(&written.len()), "{} times", written.len());
    let bytes: usize = written.iter().sum();
    assert!(bytes < 200_000_000, "{bytes} bytes");
}

#[test]
fn a_large_state_is_written_less_often() {
    let mut playback = Playback::default();
    playback.set_plan(Plan::new(&show()).into());
    let project = PathBuf::from("x".repeat(500_000));
    let mut memory = Memory { project: Some(project), touched: true, ..Memory::default() };
    assert!(memory.after(TICK, &playback).is_some());
    assert!(memory.pause >= Duration::from_secs(10), "{:?}", memory.pause);
}

#[test]
fn an_old_state_is_forgotten() {
    let folder = std::env::temp_dir().join(format!("qlcrs-keeper-{}", std::process::id()));
    let path = folder.join("running.json");
    let mut keeper = Keeper::new(path.clone());
    let show = show();
    assert!(keeper.opened(Some(Path::new("show.qxw")), &show).is_none());
    let mut playback = Playback::default();
    playback.set_plan(Plan::new(&show).into());
    playback.act(LiveAction::Start(LOOK));
    playback.tick(TICK);
    keeper.end(&playback);

    let now = SystemTime::now();
    assert!(find(&path, now + FORGET * 2).is_none());
    // Another project starts dark, and so does this one when it is opened again later.
    let open = |name: &str| {
        let mut keeper = Keeper::new(path.clone());
        let found = keeper.opened(Some(Path::new(name)), &show);
        (keeper, found)
    };
    let content = fs::read(&path).unwrap();
    assert!(open("other.qxw").1.is_none());
    fs::write(&path, content).unwrap();
    let (mut keeper, found) = open("show.qxw");
    assert_eq!(found.expect("it is a moment old").started, [(LOOK, None)]);
    assert!(!path.exists(), "a state that ends the engine must not do it twice");
    assert!(keeper.opened(Some(Path::new("show.qxw")), &show).is_none());
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn an_edited_show_starts_its_functions_again() {
    let show = show();
    let mut playback = Playback::default();
    playback.set_plan(Plan::new(&show).into());
    playback.act(LiveAction::Level(LOOK, 0.5));
    playback.act(LiveAction::Start(LOOK));
    playback.act(LiveAction::Operate(true));
    playback.act(LiveAction::GrandMaster(99));
    playback.operate(DeskAction::Move(MASTER, 42));
    playback.tick(TICK);
    for fingerprint in [None, Some(1)] {
        let memory =
            Memory { project: Some("show.qxw".into()), show: fingerprint, ..Memory::default() };
        let content = memory.content(&playback, false).unwrap();
        let found: Found = serde_json::from_slice(&content).unwrap();
        let mut restored = Playback::default();
        found.restore(&show, &mut restored);
        restored.tick(TICK);
        assert_eq!(restored.started(), [(LOOK, Some(0.5))]);
        assert_eq!(restored.state(), playback.state());
        let master = |playback: &Playback| playback.desk()[&MASTER];
        assert_eq!(master(&restored), master(&playback));

        // Functions that are gone stay away.
        let found: Found = serde_json::from_slice(&content).unwrap();
        let mut restored = Playback::default();
        found.restore(&Show::default(), &mut restored);
        assert!(restored.started().is_empty());
    }
}

#[test]
fn a_state_from_before_the_startup_function_is_read() {
    let mut playback = Playback::default();
    playback.set_plan(Plan::new(&show()).into());
    let content = Memory { project: Some("show.qxw".into()), ..Memory::default() };
    let content = content.content(&playback, false).unwrap();
    let mut old: Value = serde_json::from_slice(&content).unwrap();
    old.as_object_mut().unwrap().remove("operating").unwrap();
    assert!(!Found::deserialize(&old).unwrap().operating);
}

#[test]
fn edits_count_as_the_project_once_they_are_saved() {
    let show = show();
    let path = std::env::temp_dir().join(format!("qlcrs-saved-{}.json", std::process::id()));
    let mut keeper = Keeper::new(path);
    keeper.opened(Some(Path::new("show.qxw")), &show);
    assert_eq!(keeper.memory.show, fingerprint(&show));
    keeper.edited();
    assert_eq!(keeper.memory.show, None);
    keeper.saved(Path::new("copy.qxw"), fingerprint(&show));
    assert_eq!(keeper.memory.show, fingerprint(&show));
    assert_eq!(keeper.memory.project.as_deref(), Some(Path::new("copy.qxw")));
}

#[test]
fn a_failed_write_is_repeated() {
    let folder = std::env::temp_dir().join(format!("qlcrs-retry-{}", std::process::id()));
    let path = folder.join("running.json");
    // A folder in its place.
    fs::create_dir_all(path.join("in the way")).unwrap();
    let outbox = Arc::<Outbox>::default();
    let (contents, target) = (outbox.clone(), path.clone());
    let writer = thread::spawn(move || contents.write_all(&target));
    outbox.put(Some(b"state".into()), false);
    thread::sleep(Duration::from_millis(100));
    fs::remove_dir_all(&path).unwrap();
    let until = std::time::Instant::now() + Duration::from_secs(10);
    while fs::read(&path).is_err() {
        assert!(std::time::Instant::now() < until, "nothing is written");
        thread::sleep(Duration::from_millis(20));
    }
    outbox.put(None, true);
    writer.join().unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"state");
    fs::remove_dir_all(folder).unwrap();
}
