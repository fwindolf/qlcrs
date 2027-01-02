//! The engine with the real program. Computers that run tests often have no sound device, so what
//! is heard is tested in the program itself.

use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use qlcrs_api::*;
use qlcrs_core::*;
use qlcrs_engine::{Engine, Server, Unsaved, serve};
use qlcrs_qlc::{Library, read_project};

const SONG: FunctionId = FunctionId(1);
const MISSING: FunctionId = FunctionId(2);
const RATE: u32 = 8000;

fn find(name: &str) -> Option<PathBuf> {
    (name == "Audio").then(|| env!("CARGO_BIN_EXE_qlcrs-audio").into())
}

/// One second of silence, and a project that plays it.
fn write_project(folder: &Path) -> PathBuf {
    let data = vec![0; RATE as usize * 2];
    let length = data.len() as u32;
    let parts: [&[u8]; 10] = [
        b"RIFF",
        &(36 + length).to_le_bytes(),
        b"WAVEfmt ",
        &16u32.to_le_bytes(),
        &[1, 0, 1, 0],
        &RATE.to_le_bytes(),
        &(RATE * 2).to_le_bytes(),
        &[2, 0, 16, 0],
        b"data",
        &length.to_le_bytes(),
    ];
    fs::write(folder.join("song.wav"), [parts.concat(), data].concat()).unwrap();
    let audio = |id, file, duration| {
        format!(
            "<Function ID=\"{id}\" Type=\"Audio\" Name=\"{file}\">\
             <Speed FadeIn=\"0\" FadeOut=\"0\" Duration=\"{duration}\"/><RunOrder>SingleShot</RunOrder>\
             <Source>{file}</Source></Function>"
        )
    };
    // Opening a sound device can take seconds. Only then the program looks for the file.
    let functions = audio(1, "song.wav", 1000) + &audio(2, "missing.wav", 60_000);
    let project = folder.join("show.qxw");
    fs::write(&project, format!("<Workspace><Engine>{functions}</Engine></Workspace>")).unwrap();
    project
}

#[test]
fn plays_the_files_beside_the_project() {
    let folder = tempfile::tempdir().unwrap();
    let project = write_project(folder.path());
    let text = fs::read_to_string(&project).unwrap();
    let import = read_project(&text, &Library::default()).unwrap();
    let mut engine = Engine::new(Show::default(), find);
    engine.open(Some(project), import.show, import.original, Unsaved::default());
    engine.act(LiveAction::Start(SONG));
    engine.act(LiveAction::Start(MISSING));

    let mut mirror = Mirror::new(engine.snapshot());
    let start = Instant::now();
    let mut last = start;
    let mut seen = Vec::new();
    // Without a sound device, the song has a problem, too.
    while !mirror.now.live.active.is_empty() || seen.is_empty() {
        if mirror.now.devices.sound_problems.contains_key(&MISSING) {
            engine.act(LiveAction::Stop(MISSING));
        }
        assert!(start.elapsed() < Duration::from_secs(30), "{:?}", mirror.now);
        thread::sleep(Duration::from_millis(20));
        let elapsed = Duration::from_millis(last.elapsed().as_millis() as u64);
        last += elapsed;
        engine.tick(elapsed);
        for event in engine.events() {
            mirror.take(event).unwrap();
            let song = mirror.now.positions.iter().find(|position| position.function == SONG);
            seen.extend(song.map(|song| song.position_ms));
        }
    }
    // A sound device can need half a second to begin. Until then the engine can only guess, and it
    // goes back once when it hears where the sound really is.
    let went_back = seen.windows(2).filter(|pair| pair[1] < pair[0]).count();
    assert!(seen.len() > 3 && went_back <= 1 && seen.last() > Some(&700), "{seen:?}");
    assert_eq!(mirror.now.positions, []);
}

#[test]
fn tells_what_a_file_is() {
    let folder = tempfile::tempdir().unwrap();
    write_project(folder.path());
    let socket = format!("qlcrs-test-sound-{}", std::process::id());
    let server = Server::listen(&socket, Library::default(), None).unwrap();
    let engine = thread::spawn(move || serve(&mut Engine::new(Show::default(), find), &server));
    let (mut client, _, messages) = Client::connect(&socket, "Test", Right::ALL.into()).unwrap();
    let mut ask = |request| {
        let asked = client.ask(request).unwrap();
        loop {
            match messages.recv_timeout(Duration::from_secs(30)).unwrap() {
                FromEngine::Answer { id, result } if id == asked => return result,
                _ => {}
            }
        }
    };
    let info = SoundInfo {
        duration_ms: 1000,
        channels: 1,
        sample_rate: RATE,
        // 16 bits for each of them, and the head of the file.
        bitrate: RATE * 16 / 1000,
    };
    let song = folder.path().join("song.wav");
    assert_eq!(ask(Request::SoundInfo(song.clone())), Ok(Answer::SoundInfo(info)));
    let silence = Waveform {
        step_ms: 20,
        left: vec![0; 50],
        right: None,
        loudness: vec![0; 50],
        spectrum: SoundSpectrum { step_ms: 40, levels: vec![0; 25 * SoundSpectrum::BANDS] },
        changes: Vec::new(),
    };
    assert_eq!(ask(Request::Waveform(song)), Ok(Answer::Waveform(silence)));
    let project = folder.path().join("show.qxw");
    let error = ask(Request::SoundInfo(project.clone())).unwrap_err();
    assert!(error.contains(&project.display().to_string()), "{error}");
    ask(Request::Shutdown).unwrap();
    engine.join().unwrap();
}

/// The sounds of every show count from the beginning, and the program knows them by these numbers.
#[test]
fn plays_again_when_the_show_is_opened_again() {
    let folder = tempfile::tempdir().unwrap();
    let project = write_project(folder.path());
    let text = fs::read_to_string(&project).unwrap();
    let mut engine = Engine::new(Show::default(), find);
    for _ in 0..2 {
        let import = read_project(&text, &Library::default()).unwrap();
        engine.open(Some(project.clone()), import.show, import.original, Unsaved::default());
        engine.act(LiveAction::Start(MISSING));
        let start = Instant::now();
        while engine.snapshot().devices.sound_problems.is_empty() {
            assert!(start.elapsed() < Duration::from_secs(30));
            thread::sleep(Duration::from_millis(10));
            engine.tick(Duration::ZERO);
            engine.events();
        }
    }
}

#[test]
fn listens_to_the_chosen_device_and_tells_which_there_are() {
    let socket = format!("qlcrs-test-sound-devices-{}", std::process::id());
    let server = Server::listen(&socket, Library::default(), None).unwrap();
    let engine = thread::spawn(move || serve(&mut Engine::new(Show::default(), find), &server));
    let (mut client, snapshot, messages) =
        Client::connect(&socket, "Test", Right::ALL.into()).unwrap();
    let mut mirror = Mirror::new(snapshot);
    client.ask(Request::WatchDevices(true)).unwrap();
    let named = |name: &str| Some(DeviceRef { name: Some(name.into()), ..DeviceRef::default() });
    let chosen = SoundDevices { input: named("No desk"), output: named("No hall") };
    client.ask(Request::SetSoundDevices(chosen)).unwrap();
    let folder = tempfile::tempdir().unwrap();
    let project = folder.path().join("ears.qxw");
    let place = "<WindowState Visible=\"True\" X=\"0\" Y=\"0\" Width=\"200\" Height=\"100\"/>";
    let console = format!(
        "<Frame Caption=\"\"><AudioTriggers Caption=\"\" ID=\"1\" BarsNumber=\"5\">{place}\
         <Key>E</Key></AudioTriggers></Frame>"
    );
    let text =
        format!("<Workspace><Engine/><VirtualConsole>{console}</VirtualConsole></Workspace>");
    fs::write(&project, text).unwrap();
    let opens = client.ask(Request::Open(project)).unwrap();
    loop {
        match messages.recv_timeout(Duration::from_secs(30)).unwrap() {
            FromEngine::Event(event) => mirror.take(event).unwrap(),
            FromEngine::Answer { id, result } if id == opens => {
                result.unwrap();
                break;
            }
            _ => {}
        }
    }
    client.ask(Request::Act(LiveAction::Operate(true))).unwrap();
    let key = DeskAction::Key { key: "E".into(), down: true, page: None };
    client.ask(Request::Operate(key)).unwrap();
    let start = Instant::now();
    loop {
        let devices = &mirror.now.devices;
        let problem = devices.input_problem.as_deref().unwrap_or_default();
        if problem.contains("No desk") && devices.known.contains_key("Audio") {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(30), "{devices:?}");
        if let FromEngine::Event(event) = messages.recv_timeout(Duration::from_secs(30)).unwrap() {
            mirror.take(event).unwrap();
        }
    }
    client.ask(Request::Shutdown).unwrap();
    engine.join().unwrap();
}
