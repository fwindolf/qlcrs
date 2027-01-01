//! Stories in the editors of sounds and videos.

use std::panic::RefUnwindSafe;
use std::path::PathBuf;

use gpui_kit::TestAppContext;
use qlcrs_api::Devices;
use qlcrs_core::{
    Audio, Chaser, Command, Function, FunctionId, FunctionKind, Speed, Timing, Video, VideoView,
};
use qlcrs_ui::session::Session;
use qlcrs_ui::testing::Screen;

use crate::editors::{EDITED, choose, key, open_editor, pick, type_into, wait_for};
use crate::window::{LOOP, apply, in_window_with, is_there, row, until_there};
use crate::{Test, tests};

pub fn tests() -> Vec<Test> {
    tests![
        audio_add_files,
        audio_in_chaser,
        audio_change_file,
        audio_fades,
        audio_volume,
        audio_loop,
        audio_device,
        video_add_files,
        video_address,
        video_screen,
        video_loop,
        video_picture,
    ]
}

/// The program in `adapter/sounds.rs`, which also tells what plays.
pub fn player(name: &str) -> Option<PathBuf> {
    matches!(name, "Audio" | "Video").then(|| env!("CARGO_BIN_EXE_sounds").into())
}

fn with_player(name: &str, story: impl Fn(&Screen, &mut TestAppContext) + RefUnwindSafe) {
    in_window_with(player, name, story);
}

fn song() -> Audio {
    Audio { file: "song.ogg".into(), device: String::new(), volume: 100, loops: false }
}

fn clip() -> Video {
    Video { source: "clip.mp4".into(), loops: false, view: VideoView::default() }
}

fn in_audio(name: &str, story: fn(&Screen, &mut TestAppContext)) {
    with_player(name, move |screen, cx| {
        open_editor(screen, Vec::new(), FunctionKind::Audio(song()), cx);
        story(screen, cx);
    });
}

fn in_video(name: &str, story: fn(&Screen, &mut TestAppContext)) {
    with_player(name, move |screen, cx| {
        open_editor(screen, Vec::new(), FunctionKind::Video(clip()), cx);
        story(screen, cx);
    });
}

fn wait_for_audio(screen: &Screen, wanted: impl Fn(&Audio) -> bool, cx: &mut TestAppContext) {
    let is =
        |function: &Function| matches!(&function.kind, FunctionKind::Audio(audio) if wanted(audio));
    wait_for(screen, is, cx);
}

fn wait_for_video(screen: &Screen, wanted: impl Fn(&Video) -> bool, cx: &mut TestAppContext) {
    let is =
        |function: &Function| matches!(&function.kind, FunctionKind::Video(video) if wanted(video));
    wait_for(screen, is, cx);
}

/// Starts the function, and waits until its program was told this.
fn plays(screen: &Screen, told: &str, cx: &mut TestAppContext) {
    screen.click("test", cx);
    screen.wait(cx, |session| {
        let all = &session.now().devices.sound_problems;
        all.get(&EDITED).is_some_and(|all| all.contains(told))
    });
    screen.click("test", cx);
    screen.wait(cx, |session| session.now().live.active.is_empty());
}

fn open_files(screen: &Screen, button: &'static str, files: &[PathBuf], cx: &mut TestAppContext) {
    screen.click(button, cx);
    let files = files.to_vec();
    cx.simulate_path_prompt_response(move |_| Some(files));
    cx.run_until_parked();
}

/// A file next to the project, and one in another folder.
fn files(screen: &Screen, names: [&str; 2], cx: &mut TestAppContext) -> [PathBuf; 2] {
    let folder = screen.session.read_with(cx, |session, _| session.now().folder.clone());
    [
        folder.expect("the project is a file").join(names[0]),
        PathBuf::from(format!("/music/{}", names[1])),
    ]
}

fn named<'a>(session: &'a Session, name: &str) -> Option<&'a Function> {
    session.now().show.functions.values().find(|function| function.name == name)
}

fn amount(screen: &Screen, cx: &mut TestAppContext) -> usize {
    screen.session.read_with(cx, |session, _| session.now().show.functions.len())
}

fn audio_add_files() {
    with_player("story-audio-add", |screen, cx| {
        let [near, far] = files(screen, ["near.ogg", "far.ogg"], cx);
        let before = amount(screen, cx);
        open_files(screen, "new-audio", &[near, "/music/broken.ogg".into(), far], cx);
        screen.wait(cx, |session| named(session, "far.ogg").is_some());
        screen.session.read_with(cx, |session, _| {
            for (name, file) in [("near.ogg", "near.ogg"), ("far.ogg", "/music/far.ogg")] {
                let function = named(session, name).unwrap();
                let wanted = Audio { file: file.into(), ..song() };
                assert_eq!(function.kind, FunctionKind::Audio(wanted));
                assert_eq!(function.speed.duration, 61_500);
            }
        });
        // The broken one was refused with a message.
        assert_eq!(amount(screen, cx), before + 2);
        screen.click("take", cx);
        assert!(is_there(screen, "media-file", cx));
        // All of them are one step.
        screen.click("undo", cx);
        screen.wait(cx, |session| session.now().show.functions.len() == before);
    });
}

fn audio_in_chaser() {
    const SONG: FunctionId = FunctionId(901);
    const SHOW: FunctionId = FunctionId(902);
    with_player("story-audio-chaser", |screen, cx| {
        let steps = Chaser { steps: Vec::new(), timing: Timing::default() };
        open_editor(screen, Vec::new(), FunctionKind::Audio(song()), cx);
        let put = screen.session.read_with(cx, |session, _| {
            let audio = session.now().show.functions[&EDITED].clone();
            let speed = Speed { duration: 60_000, ..Speed::default() };
            let chaser = Function {
                name: "Steps".into(),
                kind: FunctionKind::Chaser(steps),
                ..audio.clone()
            };
            let audio = Function { name: "Song of the step".into(), speed, ..audio };
            vec![Command::PutFunction(SONG, audio), Command::PutFunction(SHOW, chaser)]
        });
        apply(screen, put, cx);
        screen.wait(cx, |session| session.now().show.functions.contains_key(&SHOW));
        screen.click(row(SHOW), cx);
        screen.click("add-steps", cx);
        pick(screen, "Song of the step", cx);
        screen.wait(cx, |session| !session.now().show.functions[&SHOW].children().is_empty());
        screen.click("test", cx);
        screen.wait(cx, |session| {
            session.is_active(SONG) && session.now().devices.sound_problems.contains_key(&SONG)
        });
    });
}

fn audio_change_file() {
    in_audio("story-audio-file", |screen, cx| {
        for fact in ["Channels: 2", "Sample rate: 44100 Hz", "Bitrate: 320 kb/s"] {
            until_there(screen, key(fact), cx);
        }
        let [near, _] = files(screen, ["other.ogg", ""], cx);
        open_files(screen, "open-media", &[near], cx);
        wait_for_audio(screen, |audio| audio.file == "other.ogg", cx);
        // A name that the user gave it stays.
        wait_for(screen, |function| function.name == "Edited", cx);
        until_there(screen, key("Duration: 1m01s500ms"), cx);

        open_files(screen, "open-media", &["/music/broken.ogg".into()], cx);
        until_there(screen, "take", cx);
        screen.click("take", cx);
        screen.settle(cx);
        wait_for_audio(screen, |audio| audio.file == "other.ogg", cx);

        type_into(screen, "name", "other.ogg", cx);
        wait_for(screen, |function| function.name == "other.ogg", cx);
        // The last choice counts, also if the one before takes longer to read.
        open_files(screen, "open-media", &["/music/slow.ogg".into()], cx);
        open_files(screen, "open-media", &["/music/quick.ogg".into()], cx);
        screen.settle(cx);
        wait_for(screen, |function| function.name == "quick.ogg", cx);
        wait_for_audio(screen, |audio| audio.file == "/music/quick.ogg", cx);
        // It also counts after the user has gone on.
        open_files(screen, "open-media", &["/music/slow.ogg".into()], cx);
        screen.click(row(LOOP), cx);
        assert!(!is_there(screen, "media-file", cx));
        wait_for_audio(screen, |audio| audio.file == "/music/slow.ogg", cx);
    });
}

fn audio_fades() {
    in_audio("story-audio-fades", |screen, cx| {
        type_into(screen, "fade-in", "2s", cx);
        wait_for(screen, |function| function.speed.fade_in == 2000, cx);
        type_into(screen, "fade-out", "1s500", cx);
        // How long it plays stays as it is.
        wait_for(screen, |function| function.speed.fade_out == 1500, cx);
        wait_for(screen, |function| function.speed.duration == 1000, cx);
        // What is no time changes nothing.
        type_into(screen, "fade-in", "soon", cx);
        screen.settle(cx);
        wait_for(screen, |function| function.speed.fade_in == 2000, cx);
        plays(screen, "fade_in_ms: 2000, fade_out_ms: 1500", cx);
    });
}

fn audio_volume() {
    in_audio("story-audio-volume", |screen, cx| {
        type_into(screen, "volume", "50", cx);
        wait_for_audio(screen, |audio| audio.volume == 50, cx);
        plays(screen, "volume: 0.5,", cx);

        // What is typed right before something else is not lost, and undo takes back just that.
        let type_only = |text: &str, cx: &mut TestAppContext| {
            screen.click("volume", cx);
            screen.press(&["main-a"], cx);
            screen.write(text, cx);
        };
        type_only("20", cx);
        screen.click("undo", cx);
        screen.settle(cx);
        wait_for_audio(screen, |audio| audio.volume == 50, cx);
        assert!(screen.session.read_with(cx, |session, _| session.now().history.redo.is_some()));
        type_only("30", cx);
        screen.click(row(LOOP), cx);
        wait_for_audio(screen, |audio| audio.volume == 30, cx);
    });
}

fn audio_loop() {
    in_audio("story-audio-loop", |screen, cx| {
        screen.click("Loop", cx);
        wait_for_audio(screen, |audio| audio.loops, cx);
        plays(screen, "loops: true", cx);
        screen.click("Single shot", cx);
        wait_for_audio(screen, |audio| !audio.loops, cx);
    });
}

fn audio_device() {
    in_audio("story-audio-device", |screen, cx| {
        let is_known = |session: &Session| session.now().devices.known.contains_key("Audio");
        screen.wait(cx, is_known);
        choose(screen, "audio-device", 1, cx);
        wait_for_audio(screen, |audio| audio.device == "Hall", cx);
        plays(screen, "device: \"Hall\"", cx);

        // A device that is gone stays chosen, and the default is offered above it.
        let devices = screen.session.read_with(cx, |session, _| session.now().devices.clone());
        let gone = Devices { known: Default::default(), ..devices };
        screen.plug_in(gone, cx);
        wait_for_audio(screen, |audio| audio.device == "Hall", cx);
        screen.click(key("audio-device"), cx);
        screen.press(&["up", "enter"], cx);
        wait_for_audio(screen, |audio| audio.device.is_empty(), cx);
    });
}

fn video_add_files() {
    with_player("story-video-add", |screen, cx| {
        let [near, far] = files(screen, ["near.mp4", "broken.mp4"], cx);
        open_files(screen, "new-video", &[far, near], cx);
        // One that cannot be read now may be there, or its player, when the show is.
        screen.wait(cx, |session| named(session, "broken.mp4").is_some());
        screen.session.read_with(cx, |session, _| {
            let function = named(session, "near.mp4").unwrap();
            let wanted = Video { source: "near.mp4".into(), ..clip() };
            assert_eq!(function.kind, FunctionKind::Video(wanted));
            assert_eq!(function.speed.duration, 61_500);
        });
        let facts = [
            "Duration: 1m01s500ms",
            "Resolution: 1920x1080",
            "Video codec: h264",
            "Audio codec: None",
        ];
        for fact in facts {
            until_there(screen, key(fact), cx);
        }
    });
    with_player("story-video-broken", |screen, cx| {
        let broken = Video { source: "/broken.mp4".into(), ..clip() };
        open_editor(screen, Vec::new(), FunctionKind::Video(broken), cx);
        until_there(screen, "problem", cx);
    });
    // QLC+ 4 does not save how long a video plays.
    with_player("story-video-length", |screen, cx| {
        open_editor(screen, Vec::new(), FunctionKind::Video(clip()), cx);
        until_there(screen, key("Duration: 1m01s500ms"), cx);
    });
}

fn video_address() {
    in_video("story-video-address", |screen, cx| {
        const ADDRESS: &str = "http://example.org/live.m3u8";
        screen.click("open-address", cx);
        // Without a place it is no address, so the window stays.
        screen.click("take", cx);
        assert!(is_there(screen, "field", cx));
        type_into(screen, "field", ADDRESS, cx);
        wait_for_video(screen, |video| video.source == ADDRESS, cx);
        wait_for(screen, |function| function.speed.duration == 0, cx);
        plays(screen, ADDRESS, cx);
    });
}

fn video_screen() {
    in_video("story-video-screen", |screen, cx| {
        screen.click("Fullscreen", cx);
        wait_for_video(screen, |video| video.view.full_screen, cx);
        plays(screen, "full_screen: true", cx);
        screen.click("Windowed", cx);
        wait_for_video(screen, |video| !video.view.full_screen, cx);
    });
    // The second screen is not there, but chosen until the user takes another.
    with_player("story-video-unplugged", |screen, cx| {
        let view = VideoView { screen: 1, ..VideoView::default() };
        let video = Video { view, ..clip() };
        open_editor(screen, Vec::new(), FunctionKind::Video(video), cx);
        screen.click(key("video-screen"), cx);
        screen.press(&["up", "enter"], cx);
        wait_for_video(screen, |video| video.view.screen == 0, cx);
    });
}

fn video_loop() {
    in_video("story-video-loop", |screen, cx| {
        screen.click("Loop", cx);
        wait_for_video(screen, |video| video.loops, cx);
        plays(screen, "loops: true", cx);
    });
}

fn video_picture() {
    in_video("story-video-picture", |screen, cx| {
        open_files(screen, "open-media", &["/pictures/logo.png".into()], cx);
        wait_for_video(screen, |video| video.source == "/pictures/logo.png", cx);
        // It is shown until it is stopped.
        wait_for(screen, |function| function.speed.duration == 0, cx);
        until_there(screen, key("Duration: None"), cx);
        until_there(screen, key("Resolution: 1920x1080"), cx);
    });
}
