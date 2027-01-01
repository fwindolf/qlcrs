use std::env;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::thread;

use qlcrs_core::{VideoInfo, VideoPlace, is_address};
use qlcrs_device::SoundSettings;
use serde_json::{Value, json};

use crate::link::{self, Answers, Link, command};
use crate::player::{News, Screen, Tell};

const MISSING: &str = "The player mpv is not installed. Videos need it, see https://mpv.io.";
/// The kinds of addresses that are streams. mpv knows others that do more than that, and a project can come from
/// anybody.
const STREAMS: [&str; 14] = [
    "file", "ftp", "http", "https", "mms", "mmsh", "rtmp", "rtmps", "rtp", "rtsp", "rtsps", "srt",
    "tcp", "udp",
];
const ALONE: [&str; 5] =
    ["--no-config", "--load-scripts=no", "--ytdl=no", "--no-terminal", "--idle=once"];
/// More are not possible in mpv.
const MOST_SCREENS: u32 = 32;
/// The numbers of questions.
const LENGTH: u64 = 1;
const TRACKS: u64 = 2;

/// Starts a player for this video. What it does is told later.
pub fn open(settings: &SoundSettings, tell: Tell) -> Screen {
    let (commands, received) = mpsc::channel();
    let settings = settings.clone();
    let thread = thread::spawn(move || {
        if let Err(error) = show(&settings, &received, &tell) {
            tell(News::Failed(error));
        }
    });
    Screen { commands, thread: Some(thread) }
}

fn show(settings: &SoundSettings, commands: &Receiver<Value>, tell: &Tell) -> Result<(), String> {
    check(&settings.file)?;
    let (player, answers) = start(options(settings))?;
    let told = tell.clone();
    thread::spawn(move || {
        answers.filter_map(|answer| understand(&answer)).for_each(|news| told(news));
        told(News::Gone);
    });
    // Newer and older versions have another name for it. The window must not take the keys from QLCrs.
    player.send(&command(json!(["set_property", "focus-on", "never"])));
    player.send(&command(json!(["set_property", "focus-on-open", false])));
    player.send(&command(json!(["observe_property", 1, "time-pos"])));
    player.send(&command(json!(["observe_property", 2, "current-ao"])));
    player.send(&dim(1.0));
    player.send(&load(&settings.file));
    for request in commands {
        player.send(&request);
    }
    Ok(())
}

fn load(file: &Path) -> Value {
    command(json!(["loadfile", file.to_string_lossy()]))
}

/// The player waits for a file.
fn start(options: Vec<String>) -> Result<(Link, Answers), String> {
    let all: Vec<_> = ALONE.map(Into::into).into_iter().chain(options).collect();
    link::start(&program().ok_or(MISSING)?, &all)
}

fn check(file: &Path) -> Result<(), String> {
    let source = file.to_string_lossy();
    match source.split_once("://") {
        Some((kind, _)) if is_address(&source) => {
            let is_stream = STREAMS.iter().any(|stream| kind.eq_ignore_ascii_case(stream));
            is_stream
                .then_some(())
                .ok_or_else(|| format!("{source} is not the address of a stream."))
        }
        _ => match file.is_file() {
            true => Ok(()),
            false => Err(format!("{source} is missing.")),
        },
    }
}

fn understand(answer: &Value) -> Option<News> {
    if answer["request_id"] == LENGTH {
        // A stream has none.
        return Some(News::Shown { length_ms: answer["data"].as_f64().and_then(milliseconds) });
    }
    match answer["event"].as_str()? {
        "file-loaded" => Some(News::Loaded),
        "property-change" if answer["name"] == "time-pos" => {
            answer["data"].as_f64().map(|seconds| News::At((seconds.max(0.0) * 1000.0) as u32))
        }
        "property-change" if answer["name"] == "current-ao" => {
            (answer["data"] == "null").then_some(News::Silent)
        }
        "end-file" if answer["reason"] == "error" => {
            let error = answer["file_error"].as_str().unwrap_or("it cannot be read");
            Some(News::Failed(format!("The video cannot be shown: {error}.")))
        }
        // mpv would go on with the files in it, one after the other.
        "end-file" if answer["reason"] == "redirect" => {
            Some(News::Failed("It is a list of files and not a video.".into()))
        }
        // It is over, or somebody closed its window.
        "end-file" => Some(News::Ended),
        _ => None,
    }
}

/// Covers the picture with black, from 0 to 1. The brightness of the player depends on the graphics card, and a
/// picture that stands still does not follow it.
pub fn dim(cover: f64) -> Value {
    let transparency = ((1.0 - cover.clamp(0.0, 1.0)) * 255.0).round() as u8;
    let black = format!(
        "{{\\an7\\pos(0,0)\\bord0\\shad0\\1c&H000000&\\1a&H{transparency:02X}&\\p1}}m 0 0 l 1000 0 1000 1000 0 1000"
    );
    command(json!(["osd-overlay", 1, "ass-events", black, 1000, 1000]))
}

/// What to send after [`News::Loaded`], for [`News::Shown`].
pub fn ask_for_length() -> Value {
    json!({ "command": ["get_property", "duration"], "request_id": LENGTH })
}

/// Nothing for what has no length.
fn milliseconds(seconds: f64) -> Option<u32> {
    (seconds.is_finite() && seconds > 0.0).then(|| (seconds * 1000.0).round() as u32)
}

fn program() -> Option<PathBuf> {
    let name = if cfg!(windows) { "mpv.exe" } else { "mpv" };
    let own = env::current_exe().ok().map(|program| program.with_file_name(name));
    let path = env::var_os("PATH").unwrap_or_default();
    // A program that is started from the desktop of macOS does not know where Homebrew is.
    let usual = ["/opt/homebrew/bin", "/usr/local/bin", "/Applications/mpv.app/Contents/MacOS"];
    let usual = usual.iter().filter(|_| cfg!(target_os = "macos")).map(PathBuf::from);
    let others = env::split_paths(&path).chain(usual).map(|folder| folder.join(name));
    own.into_iter().chain(others).find(|program| program.is_file())
}

fn options(settings: &SoundSettings) -> Vec<String> {
    let view = settings.view.unwrap_or_default();
    let mut options: Vec<String> = [
        // It begins when it is where it should be.
        "--pause",
        "--ontop",
        "--no-osc",
        "--osd-level=0",
        "--no-input-default-bindings",
        "--input-vo-keyboard=no",
        "--cursor-autohide=always",
        // Without a sound device, the picture is still there.
        "--audio-fallback-to-null=yes",
        "--image-display-duration=inf",
        "--volume=0",
        "--title=QLCrs",
    ]
    .map(Into::into)
    .into();
    options.push(format!("--screen={}", view.screen.min(MOST_SCREENS)));
    if view.full_screen && view.place.is_none() {
        options.push("--fullscreen".into());
        options.push(format!("--fs-screen={}", view.screen.min(MOST_SCREENS)));
    } else if let Some(VideoPlace { x, y, width, height }) = view.place {
        options.push("--no-border".into());
        options.push("--no-keepaspect-window".into());
        // With a minus alone, the player would count from the other edge.
        options.push(format!("--geometry={width}x{height}+{x}+{y}"));
    } else {
        // As QLC+ does, so that the menu of the system stays free.
        options.push("--geometry=+0+50".into());
    }
    if settings.loops {
        options.push("--loop-file=inf".into());
    }
    let [x, y, z] = view.rotation.map(|angle| angle.rem_euclid(360));
    let mut filters = Vec::new();
    // Half a turn around these is a mirror.
    filters.extend((x == 180).then(|| "vflip".to_owned()));
    filters.extend((y == 180).then(|| "hflip".to_owned()));
    if z % 90 == 0 {
        options.push(format!("--video-rotate={z}"));
    } else {
        filters.push(format!("rotate={z}*PI/180:ow=rotw({z}*PI/180):oh=roth({z}*PI/180)"));
    }
    if !filters.is_empty() {
        options.push(format!("--vf=lavfi=[{}]", filters.join(",")));
    }
    options
}

/// What a file or stream is, without showing it.
pub fn info(source: &Path) -> Result<VideoInfo, String> {
    let failed = |error: String| format!("{}: {error}", source.display());
    check(source)?;
    let silent = ["--vo=null", "--ao=null", "--pause"].map(Into::into);
    let (player, answers) = start(silent.into()).map_err(failed)?;
    player.send(&load(source));
    let mut info = VideoInfo::default();
    for answer in answers {
        match understand(&answer) {
            Some(News::Loaded) => {
                player.send(&ask_for_length());
                player.send(
                    &json!({ "command": ["get_property", "track-list"], "request_id": TRACKS }),
                );
            }
            Some(News::Shown { length_ms }) => info.duration_ms = length_ms.unwrap_or(0),
            Some(News::Failed(error)) => return Err(failed(error)),
            Some(News::Ended) => break,
            _ => {}
        }
        if answer["request_id"] == TRACKS {
            read_tracks(&answer["data"], &mut info);
            return match info.video_codec.is_empty() {
                true => Err(failed("it has no picture".into())),
                false => Ok(info),
            };
        }
    }
    Err(failed("it cannot be read".into()))
}

fn read_tracks(tracks: &Value, info: &mut VideoInfo) {
    let tracks = tracks.as_array().map(Vec::as_slice).unwrap_or_default();
    let first = |kind: &str| tracks.iter().find(|track| track["type"] == kind);
    let codec = |track: &Value| track["codec"].as_str().unwrap_or("?").to_owned();
    let pixels = |size: &Value| size.as_u64().and_then(|size| size.try_into().ok()).unwrap_or(0);
    if let Some(video) = first("video") {
        info.video_codec = codec(video);
        (info.width, info.height) = (pixels(&video["demux-w"]), pixels(&video["demux-h"]));
    }
    if let Some(audio) = first("audio") {
        info.audio_codec = codec(audio);
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use qlcrs_core::VideoView;

    use super::*;

    fn told(line: &str) -> Option<News> {
        understand(&serde_json::from_str(line).unwrap())
    }

    /// Lines of mpv 0.37.
    #[test]
    fn understands_the_player() {
        let all = [
            (r#"{"event":"file-loaded"}"#, Some(News::Loaded)),
            (
                r#"{"event":"property-change","id":1,"name":"time-pos","data":1.48}"#,
                Some(News::At(1480)),
            ),
            (r#"{"event":"property-change","id":1,"name":"time-pos"}"#, None),
            (
                r#"{"event":"property-change","id":2,"name":"current-ao","data":"null"}"#,
                Some(News::Silent),
            ),
            (r#"{"event":"property-change","id":2,"name":"current-ao","data":"pulse"}"#, None),
            (
                r#"{"data":3.023,"request_id":1,"error":"success"}"#,
                Some(News::Shown { length_ms: Some(3023) }),
            ),
            (
                r#"{"request_id":1,"error":"property unavailable"}"#,
                Some(News::Shown { length_ms: None }),
            ),
            (r#"{"request_id":0,"error":"success"}"#, None),
            (
                r#"{"event":"end-file","reason":"redirect","playlist_entry_id":1}"#,
                Some(News::Failed("It is a list of files and not a video.".into())),
            ),
            (r#"{"event":"end-file","reason":"eof","playlist_entry_id":1}"#, Some(News::Ended)),
            (
                r#"{"event":"end-file","reason":"error","playlist_entry_id":1,"file_error":"loading failed"}"#,
                Some(News::Failed("The video cannot be shown: loading failed.".into())),
            ),
        ];
        for (line, expected) in all {
            assert_eq!(told(line), expected, "{line}");
        }
    }

    #[test]
    fn shows_it_in_the_right_place() {
        let settings = |loops, view| SoundSettings {
            file: "clip.mp4".into(),
            device: String::new(),
            loops,
            position_ms: 0,
            volume: 1.0,
            fade_in_ms: 0,
            fade_out_ms: 0,
            is_paused: false,
            view: Some(view),
        };
        let place = Some(VideoPlace { x: -10, y: 20, width: 640, height: 480 });
        let window =
            VideoView { screen: 1, place, rotation: [180, 0, -90], ..VideoView::default() };
        let all = options(&settings(true, window));
        for option in [
            "--screen=1",
            "--no-border",
            "--geometry=640x480+-10+20",
            "--loop-file=inf",
            "--video-rotate=270",
            "--vf=lavfi=[vflip]",
        ] {
            assert!(all.iter().any(|it| it == option), "{option} is not in {all:?}");
        }
        // QLC+ 5 also shows it at its place.
        let all = options(&settings(false, VideoView { full_screen: true, ..window }));
        assert!(
            all.iter().any(|it| it.contains("geometry"))
                && !all.iter().any(|it| it == "--fullscreen")
        );
        let all = options(&settings(false, VideoView { full_screen: true, place: None, ..window }));
        assert!(all.iter().any(|it| it == "--fs-screen=1"), "{all:?}");
        assert!(!all.iter().any(|it| it.contains("geometry") || it.contains("loop")), "{all:?}");
    }

    #[test]
    fn a_project_can_only_name_files_and_streams() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("clip.mp4");
        assert_eq!(check(&file), Err(format!("{} is missing.", file.display())));
        fs::write(&file, "").unwrap();
        assert_eq!(check(&file), Ok(()));
        assert_eq!(check(Path::new("HTTP://example.org/a.mp4")), Ok(()));
        for other in ["lavf://x", "edl://a.mp4", "memory://x", "://"] {
            assert!(check(Path::new(other)).is_err(), "{other}");
        }
    }

    #[test]
    fn reads_what_a_file_is() {
        let tracks = json!([
            { "type": "audio", "codec": "aac" },
            { "type": "video", "codec": "h264", "demux-w": 320, "demux-h": 240 },
        ]);
        let mut info = VideoInfo::default();
        read_tracks(&tracks, &mut info);
        let expected = VideoInfo {
            duration_ms: 0,
            width: 320,
            height: 240,
            video_codec: "h264".into(),
            audio_codec: "aac".into(),
        };
        assert_eq!(info, expected);
    }
}
