//! The shows, with the mouse and the keys.

use gpui_kit::{
    InputEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, px,
};
use qlcrs_core::{
    Chaser, ChaserStep, Speed, SpeedSource, Tempo, Timeline, TimelineItem, Timing, Track,
};

use super::project::{double_click, other_windows};
use super::*;

pub fn tests() -> Vec<Test> {
    tests![
        show_create,
        show_choose,
        show_rename,
        show_add_track,
        show_rename_track,
        show_move_track,
        show_delete_track,
        show_add_function,
        show_add_new_sequence,
        show_no_overlap,
        show_move_item,
        show_item_times,
        show_stretch_or_loop,
        show_align_to_cursor,
        show_copy_paste_item,
        show_delete_item,
        show_lock_item,
        show_item_colour,
        show_snap,
        show_grid_division,
        show_zoom,
        show_waveform,
        show_steps_on_item,
        show_edit_item,
        show_play,
        show_pause,
        show_stop_rewind,
        show_move_cursor,
        show_mute_track,
        show_solo_track,
    ]
}

/// On the page. Only tests that open it with [`on_timeline`] have it and the others.
const EVENING: FunctionId = FunctionId(200);
const MORNING: FunctionId = FunctionId(201);
/// A chaser with a step of 6 seconds and one of 12.
const STEPS: FunctionId = FunctionId(202);
/// An effect of 6 seconds.
const CIRCLE: FunctionId = FunctionId(203);

fn item(function: FunctionId, start: u32, duration: Option<u32>) -> TimelineItem {
    TimelineItem { function, start, duration, colour: None, is_locked: false }
}

fn prepare(session: &Session) -> Vec<Command> {
    let functions = &session.now().show.functions;
    let step = |duration, note: &str| ChaserStep {
        function: PALETTES,
        speed: Speed { fade_in: 1000, fade_out: 0, duration },
        note: note.into(),
    };
    let timing = Timing {
        fade_in: SpeedSource::Step,
        fade_out: SpeedSource::Step,
        duration: SpeedSource::Step,
        ..Timing::default()
    };
    let chaser = Chaser { steps: vec![step(6000, "verse"), step(12_000, "chorus")], timing };
    let like = |id: FunctionId, name: &str, kind: FunctionKind| Function {
        name: name.into(),
        kind,
        tempo: Tempo::Time,
        ..functions[&id].clone()
    };
    let track = |name: &str, items| Track { name: name.into(), items, ..Track::default() };
    let tracks = vec![
        track("Wash", vec![item(STEPS, 6000, None)]),
        track("Spots", vec![item(CIRCLE, 0, Some(12_000))]),
    ];
    let timeline = FunctionKind::Timeline(Timeline { tracks, ..Timeline::default() });
    let empty = FunctionKind::Timeline(Timeline::default());
    let mut circle = functions[&EFFECT].clone();
    circle.name = "Circle".into();
    circle.speed.duration = 6000;
    vec![
        Command::PutFunction(STEPS, like(LOOP, "Steps", FunctionKind::Chaser(chaser))),
        Command::PutFunction(CIRCLE, circle),
        Command::PutFunction(EVENING, like(LOOP, "Evening", timeline)),
        Command::PutFunction(MORNING, like(LOOP, "Morning", empty)),
    ]
}

/// "Steps" from second 6 to 24 on the first track, and "Circle" twice from the start on the second one.
fn on_timeline(name: &str, story: impl Fn(&Screen, &mut TestAppContext) + RefUnwindSafe) {
    let find = |name: &str| {
        ["Audio", "Video"].contains(&name).then(|| env!("CARGO_BIN_EXE_sounds").into())
    };
    in_window_with(find, name, |screen, cx| {
        let commands = screen.session.read_with(cx, |session, _| prepare(session));
        apply(screen, commands, cx);
        screen.wait(cx, |session| session.now().show.functions.contains_key(&MORNING));
        screen.click("Shows", cx);
        assert!(is_there(screen, on(0, 0), cx), "the first show is open");
        story(screen, cx);
    });
}

fn on(track: usize, item: usize) -> SharedString {
    format!("show-item-{track}-{item}").into()
}

fn header(track: usize) -> SharedString {
    format!("track-{track}").into()
}

fn timeline(session: &Session, id: FunctionId) -> &Timeline {
    match &session.now().show.functions[&id].kind {
        FunctionKind::Timeline(timeline) => timeline,
        _ => panic!("it is a show"),
    }
}

fn tracks(session: &Session) -> &[Track] {
    &timeline(session, EVENING).tracks
}

fn names(session: &Session) -> Vec<&str> {
    tracks(session).iter().map(|track| track.name.as_str()).collect()
}

/// The functions and start times of a track.
fn starts(session: &Session, track: usize) -> Vec<(FunctionId, u32)> {
    tracks(session)[track].items.iter().map(|item| (item.function, item.start)).collect()
}

/// A time on a track, at the zoom that the page opens with: 3 seconds are 50 pixels.
fn at(screen: &Screen, track: usize, ms: u32, cx: &mut TestAppContext) -> Point<Pixels> {
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        let origin = window.find("show-lanes").bounds().origin;
        let part = window.rem_size() / 16.0;
        origin + gpui_kit::point(part * (ms as f32 / 60.0), part * (64.0 * track as f32 + 40.0))
    })
    .unwrap()
}

fn drag(screen: &Screen, from: (usize, u32), to: (usize, u32), cx: &mut TestAppContext) {
    let (from, to) = (at(screen, from.0, from.1, cx), at(screen, to.0, to.1, cx));
    cx.update_window(screen.window, |_, window, cx| window.drag(from, to, cx)).unwrap();
    cx.run_until_parked();
}

fn mouse(screen: &Screen, event: impl InputEvent, cx: &mut TestAppContext) {
    let event = event.to_platform_input();
    cx.update_window(screen.window, |_, window, cx| _ = window.dispatch_event(event, cx)).unwrap();
    cx.run_until_parked();
}

fn operate(screen: &Screen, cx: &mut TestAppContext) {
    screen.session.update(cx, |session, cx| session.act(LiveAction::Operate(true), cx));
    screen.wait(cx, |session| session.now().live.operating);
}

/// Clicks there.
fn point_at(screen: &Screen, track: usize, ms: u32, cx: &mut TestAppContext) {
    drag(screen, (track, ms), (track, ms), cx);
}

/// The engine only looks at files whose whole path it knows, which has a drive on Windows.
fn whole(file: &str) -> PathBuf {
    std::env::temp_dir().join(file)
}

fn says(screen: &Screen, id: &'static str, cx: &mut TestAppContext) -> String {
    cx.run_until_parked();
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.find(id).label().unwrap_or_default().to_string()
    })
    .unwrap()
}

fn type_into(screen: &Screen, field: &'static str, text: &str, cx: &mut TestAppContext) {
    screen.click(field, cx);
    screen.press(&["main-a"], cx);
    screen.write(text, cx);
}

fn show_create() {
    on_timeline("story-show-create", |screen, cx| {
        screen.click("new-show", cx);
        type_into(screen, "asked-name", "Gala", cx);
        screen.click("take", cx);
        screen.wait(cx, |session| {
            session.now().show.functions.values().any(|function| function.name == "Gala")
        });
        assert!(!is_there(screen, header(0), cx), "it is open and empty");
        assert!(is_there(screen, "show-timeline", cx));
    });
}

fn show_choose() {
    on_timeline("story-show-choose", |screen, cx| {
        screen.click("show", cx);
        screen.press(&["down", "enter"], cx);
        assert!(!is_there(screen, header(0), cx), "the other one has no tracks");
        screen.click("show", cx);
        screen.press(&["up", "enter"], cx);
        assert!(is_there(screen, header(1), cx));

        // The show goes along into a window of its own and back.
        screen.click("show", cx);
        screen.press(&["down", "enter"], cx);
        double_click(screen, "Shows", cx);
        let [window] = other_windows(screen, cx)[..] else { panic!("there is one") };
        let (app, session) = (screen.app.clone(), screen.session.clone());
        let beside = Screen { window, app, session };
        until_there(&beside, "add-track", cx);
        assert!(!is_there(&beside, header(0), cx));
        beside.click("show", cx);
        beside.press(&["up", "enter"], cx);
        until_there(&beside, header(1), cx);
        assert!(VisualTestContext::from_window(window, cx).simulate_close());
        cx.update_window(window, |_, window, _| window.remove_window()).unwrap();
        until_there(screen, "Shows", cx);
        screen.click("Shows", cx);
        assert!(is_there(screen, header(1), cx));
    });
}

/// In the list of functions, as in QLC+ 4.
fn show_rename() {
    on_timeline("story-show-rename", |screen, cx| {
        screen.click("Functions", cx);
        screen.click(row(EVENING), cx);
        screen.press(&["f2"], cx);
        screen.press(&["main-a"], cx);
        screen.write("Zenith", cx);
        screen.press(&["enter"], cx);
        screen.wait(cx, |session| session.now().show.functions[&EVENING].name == "Zenith");
        screen.click("Shows", cx);
        assert!(is_there(screen, on(0, 0), cx), "it stays open, although another one is first now");
    });
}

fn show_add_track() {
    on_timeline("story-show-add-track", |screen, cx| {
        screen.click("add-track", cx);
        screen.wait(cx, |session| names(session) == ["Wash", "Spots", "Track 3"]);
        assert!(is_there(screen, header(2), cx));
    });
}

fn show_rename_track() {
    on_timeline("story-show-rename-track", |screen, cx| {
        screen.click(header(1), cx);
        screen.press(&["f2"], cx);
        type_into(screen, "asked-name", "Beams", cx);
        screen.press(&["enter"], cx);
        screen.wait(cx, |session| names(session) == ["Wash", "Beams"]);
    });
}

fn show_move_track() {
    on_timeline("story-show-move-track", |screen, cx| {
        screen.click(header(1), cx);
        screen.press(&["alt-up"], cx);
        screen.wait(cx, |session| names(session) == ["Spots", "Wash"]);
        // Nothing is above it.
        screen.press(&["alt-up"], cx);
        screen.press(&["alt-down"], cx);
        screen.wait(cx, |session| names(session) == ["Wash", "Spots"]);
    });
}

fn show_delete_track() {
    on_timeline("story-show-delete-track", |screen, cx| {
        screen.click(header(0), cx);
        screen.click("delete-item", cx);
        screen.wait(cx, |session| names(session) == ["Spots"]);
        screen.session.read_with(cx, |session, _| {
            assert!(session.now().show.functions.contains_key(&STEPS));
        });
        screen.press(&["main-z"], cx);
        screen.wait(cx, |session| names(session) == ["Wash", "Spots"]);
    });
}

fn show_add_function() {
    on_timeline("story-show-add", |screen, cx| {
        for start in [30_000, 60_000] {
            point_at(screen, 1, start, cx);
            screen.click("add-function", cx);
            screen.click(row(STEPS), cx);
            screen.click("take", cx);
            screen.settle(cx);
        }
        let all = [(CIRCLE, 0), (STEPS, 30_000), (STEPS, 60_000)];
        screen.wait(cx, |session| starts(session, 1) == all);
        // A scene becomes a sequence with a track of its own.
        screen.click("add-function", cx);
        screen.click(row(PALETTES), cx);
        screen.click("take", cx);
        screen.wait(cx, |session| tracks(session).len() == 3);
        screen.session.read_with(cx, |session, _| {
            let id = tracks(session)[2].items[0].function;
            let kind = &session.now().show.functions[&id].kind;
            assert!(matches!(kind, FunctionKind::Sequence(sequence) if sequence.steps.len() == 1));
        });
    });
}

fn show_add_new_sequence() {
    on_timeline("story-show-new", |screen, cx| {
        point_at(screen, 1, 30_000, cx);
        screen.click("new-sequence", cx);
        screen.wait(cx, |session| starts(session, 1).len() == 2);
        assert!(is_there(screen, "name", cx), "its editor is open");

        // Its values leave the stage with everything else.
        operate(screen, cx);
        let is_lit = |cx: &TestAppContext| {
            screen.session.read_with(cx, |session, _| session.is_previewing())
        };
        screen.click("blind", cx);
        assert!(is_lit(cx));
        screen.press(&["main-shift-escape"], cx);
        assert!(!is_lit(cx));
        screen.session.update(cx, |session, cx| session.act(LiveAction::Operate(false), cx));
        screen.wait(cx, |session| !session.now().live.operating);
        for (button, file, start, duration) in [
            ("new-audio", "short-rain.ogg", 36_000, 3000),
            ("new-video", "short-sky.mp4", 48_000, 6000),
        ] {
            point_at(screen, 1, start, cx);
            let count = screen.session.read_with(cx, |session, _| starts(session, 1).len());
            screen.click(button, cx);
            cx.simulate_path_prompt_response(move |_| Some(vec![whole(file)]));
            screen.wait(cx, |session| starts(session, 1).len() == count + 1);
            assert!(is_there(screen, "open-media", cx), "its editor is open");
            screen.session.read_with(cx, |session, _| {
                let (id, at) = starts(session, 1)[count];
                let function = &session.now().show.functions[&id];
                assert_eq!((at, function.speed.duration), (start, duration));
                assert_eq!(function.name, file);
            });
        }
    });
}

fn show_no_overlap() {
    on_timeline("story-show-overlap", |screen, cx| {
        point_at(screen, 1, 6000, cx);
        // The cursor is at the start, where "Circle" is.
        screen.click("add-function", cx);
        screen.click(row(STEPS), cx);
        screen.click("take", cx);
        screen.settle(cx);
        screen.wait(cx, |session| session.notice.is_some());
        screen.session.read_with(cx, |session, _| assert_eq!(starts(session, 1).len(), 1));
    });
}

fn show_move_item() {
    on_timeline("story-show-move", |screen, cx| {
        drag(screen, (0, 9000), (0, 39_000), cx);
        screen.wait(cx, |session| starts(session, 0) == [(STEPS, 36_000)]);
        drag(screen, (0, 39_000), (0, 0), cx);
        screen.wait(cx, |session| starts(session, 0) == [(STEPS, 0)]);

        // Escape ends the drag, and the item stays selected where it was.
        let (from, to) = (at(screen, 0, 3000, cx), at(screen, 0, 33_000, cx));
        let button = MouseButton::Left;
        mouse(screen, MouseDownEvent { button, position: from, ..Default::default() }, cx);
        let pressed_button = Some(button);
        mouse(screen, MouseMoveEvent { position: to, pressed_button, ..Default::default() }, cx);
        screen.press(&["escape"], cx);
        mouse(screen, MouseMoveEvent { position: from, pressed_button, ..Default::default() }, cx);
        mouse(screen, MouseUpEvent { button, position: to, ..Default::default() }, cx);
        assert!(is_there(screen, "name", cx));

        // Nothing moves by accident during a show.
        operate(screen, cx);
        drag(screen, (0, 3000), (0, 33_000), cx);
        screen.press(&["delete", "delete"], cx);
        screen.settle(cx);
        screen.session.read_with(cx, |session, _| {
            assert_eq!(starts(session, 0), [(STEPS, 0)]);
            assert_eq!(names(session), ["Wash", "Spots"]);
        });
    });
}

fn show_item_times() {
    on_timeline("story-show-times", |screen, cx| {
        screen.click(on(0, 0), cx);
        screen.click("item-times", cx);
        type_into(screen, "item-start", "10s", cx);
        type_into(screen, "item-duration", "36s", cx);
        screen.click("take", cx);
        screen.wait(cx, |session| starts(session, 0) == [(STEPS, 10_000)]);
        // A chaser gets slower, as in QLC+.
        screen.wait(cx, |session| steps(session) == [12_000, 24_000]);
    });
}

fn show_stretch_or_loop() {
    on_timeline("story-show-stretch", |screen, cx| {
        for (stretches, seconds) in [(false, "24s"), (true, "30s")] {
            screen.click(on(1, 0), cx);
            screen.click("item-times", cx);
            type_into(screen, "item-duration", seconds, cx);
            if stretches {
                screen.click("item-stretch", cx);
            }
            screen.click("take", cx);
            screen.settle(cx);
            let (item, effect) = if stretches { (30_000, 30_000) } else { (24_000, 6000) };
            screen.wait(cx, |session| {
                tracks(session)[1].items[0].duration == Some(item)
                    && session.now().show.functions[&CIRCLE].speed.duration == effect
            });
        }
    });
}

fn show_align_to_cursor() {
    on_timeline("story-show-align", |screen, cx| {
        point_at(screen, 1, 30_000, cx);
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            window.right_click(on(0, 0), cx);
        })
        .unwrap();
        cx.run_until_parked();
        screen.press(&["down", "enter"], cx);
        screen.wait(cx, |session| starts(session, 0) == [(STEPS, 30_000)]);
    });
}

fn show_copy_paste_item() {
    on_timeline("story-show-copy", |screen, cx| {
        screen.click(on(1, 0), cx);
        screen.press(&["main-c"], cx);
        // There is no room between the two.
        point_at(screen, 0, 3000, cx);
        screen.press(&["main-v"], cx);
        screen.wait(cx, |session| session.notice.is_some());
        point_at(screen, 0, 30_000, cx);
        screen.press(&["main-v"], cx);
        screen.wait(cx, |session| starts(session, 0).len() == 2);
        screen.session.read_with(cx, |session, _| {
            let item = &tracks(session)[0].items[1];
            assert_eq!((item.start, item.duration), (30_000, Some(12_000)));
            assert_ne!(item.function, CIRCLE, "it is a function of its own, as in QLC+");
        });
    });
}

fn show_delete_item() {
    on_timeline("story-show-delete", |screen, cx| {
        screen.click(on(0, 0), cx);
        screen.press(&["delete"], cx);
        screen.wait(cx, |session| starts(session, 0).is_empty());
        screen.session.read_with(cx, |session, _| {
            assert!(session.now().show.functions.contains_key(&STEPS));
        });
        // Once more does not delete the track.
        screen.press(&["delete"], cx);
        screen.settle(cx);
        screen.session.read_with(cx, |s, _| assert_eq!(names(s), ["Wash", "Spots"]));
    });
}

fn show_lock_item() {
    on_timeline("story-show-lock", |screen, cx| {
        screen.click(on(0, 0), cx);
        screen.click("lock-item", cx);
        screen.wait(cx, |session| tracks(session)[0].items[0].is_locked);
        drag(screen, (0, 9000), (0, 39_000), cx);
        screen.settle(cx);
        screen.session.read_with(cx, |session, _| assert_eq!(starts(session, 0), [(STEPS, 6000)]));
        screen.click("lock-item", cx);
        screen.wait(cx, |session| !tracks(session)[0].items[0].is_locked);
        drag(screen, (0, 9000), (0, 39_000), cx);
        screen.wait(cx, |session| starts(session, 0) == [(STEPS, 36_000)]);
    });
}

fn show_item_colour() {
    on_timeline("story-show-colour", |screen, cx| {
        screen.click(on(0, 0), cx);
        screen.click("item-colour", cx);
        assert!(is_there(screen, "take", cx));
        screen.click("take", cx);
        screen.wait(cx, |session| tracks(session)[0].items[0].colour.is_some());
    });
}

fn show_snap() {
    on_timeline("story-show-snap", |screen, cx| {
        screen.click("snap", cx);
        // The lines are 1.5 seconds apart.
        drag(screen, (0, 9000), (0, 39_480), cx);
        screen.wait(cx, |session| starts(session, 0) == [(STEPS, 36_000)]);
    });
}

fn show_grid_division() {
    on_timeline("story-show-grid", |screen, cx| {
        screen.click("show-grid", cx);
        screen.press(&["down", "down", "enter"], cx);
        screen.wait(cx, |session| timeline(session, EVENING).is_in_bars);
        let three = |session: &Session| {
            let first = timeline(session, EVENING).tempo.first;
            (first.beats_per_bar.get(), first.bpm.rounded())
        };
        type_into(screen, "show-bpm", "100", cx);
        screen.press(&["enter"], cx);
        screen.wait(cx, |session| three(session) == (3, 100));
        // A beat takes 0.6 seconds, and the lines cannot be closer than 6 pixels.
        screen.click("snap", cx);
        drag(screen, (0, 9000), (0, 39_360), cx);
        screen.wait(cx, |session| starts(session, 0) == [(STEPS, 36_600)]);
    });
}

fn show_zoom() {
    on_timeline("story-show-zoom", |screen, cx| {
        let width = |cx: &mut TestAppContext| {
            cx.update_window(screen.window, |_, window, cx| {
                window.render_frame(cx);
                window.find(on(0, 0)).bounds().size.width / window.rem_size() * 16.0
            })
            .unwrap()
        };
        assert!((width(cx) - 300.0).abs() < 1.0);
        screen.click("zoom-in", cx);
        assert!((width(cx) - 450.0).abs() < 1.0);
        screen.click("zoom-out", cx);
        screen.click("zoom-out", cx);
        assert!((width(cx) - 225.0).abs() < 1.0);
    });
}

fn show_waveform() {
    on_timeline("story-show-wave", |screen, cx| {
        point_at(screen, 1, 30_000, cx);
        screen.click("new-audio", cx);
        cx.simulate_path_prompt_response(|_| Some(vec![whole("short-rain.ogg")]));
        screen.wait(cx, |session| starts(session, 1).len() == 2);
        let wave = SharedString::from("wave-1-1");
        assert!(!is_there(screen, wave.clone(), cx), "only if somebody wants it, as in QLC+");
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            window.right_click(on(1, 1), cx);
        })
        .unwrap();
        cx.run_until_parked();
        // The last entry, and the last one in it.
        screen.press(&["up", "right", "up", "enter"], cx);
        until_there(screen, wave, cx);
    });
}

/// How long the steps of [`STEPS`] take.
fn steps(session: &Session) -> Vec<u32> {
    match &session.now().show.functions[&STEPS].kind {
        FunctionKind::Chaser(chaser) => chaser.steps.iter().map(|it| it.speed.duration).collect(),
        _ => panic!("it is a chaser"),
    }
}

fn show_steps_on_item() {
    on_timeline("story-show-steps", |screen, cx| {
        // The second step starts 6 seconds after the item. What is clicked is selected in the editor, and
        // the typed time is for that step. Its fade in takes one second more.
        for (ms, expected) in [(13_000, [6000, 5000]), (11_000, [5000, 5000])] {
            point_at(screen, 0, ms, cx);
            if !is_there(screen, ("speed", 2_usize), cx) {
                screen.click("speeds", cx);
            }
            screen.click(("speed", 2_usize), cx);
            screen.press(&["main-a"], cx);
            screen.write("4s", cx);
            screen.press(&["enter"], cx);
            screen.wait(cx, |session| steps(session) == expected);
        }
    });
}

fn show_edit_item() {
    on_timeline("story-show-edit", |screen, cx| {
        assert!(!is_there(screen, "name", cx));
        screen.click(on(0, 0), cx);
        type_into(screen, "name", "Slow steps", cx);
        screen.press(&["enter"], cx);
        screen.wait(cx, |session| session.now().show.functions[&STEPS].name == "Slow steps");
        point_at(screen, 1, 60_000, cx);
        assert!(!is_there(screen, "name", cx), "a click beside the items closes it");
    });
}

fn at_second(session: &Session, second: u32) -> bool {
    let all = &session.now().positions;
    all.iter().any(|it| it.function == EVENING && it.position_ms >= second * 1000)
}

fn show_play() {
    on_timeline("story-show-play", |screen, cx| {
        // The function starts a second later.
        point_at(screen, 1, 5000, cx);
        // That was "Circle".
        point_at(screen, 0, 5000, cx);
        screen.press(&["space"], cx);
        screen.wait(cx, |session| session.is_active(EVENING) && session.is_active(CIRCLE));
        screen.wait(cx, |session| session.is_active(STEPS) && at_second(session, 6));
        let time = says(screen, "show-time", cx);
        assert!(time.as_str() >= "00:00:06", "{time}");
    });
}

fn show_pause() {
    on_timeline("story-show-pause", |screen, cx| {
        screen.click("play-show", cx);
        screen.wait(cx, |session| session.now().positions.iter().any(|it| it.function == EVENING));
        screen.click("play-show", cx);
        let paused = |session: &Session| {
            session.now().positions.iter().any(|it| it.function == EVENING && it.is_paused)
        };
        screen.wait(cx, paused);
        assert!(is_there(screen, "show-paused", cx));
        screen.session.read_with(cx, |session, _| assert!(session.is_active(CIRCLE)));
        screen.click("play-show", cx);
        screen.wait(cx, |session| !paused(session));
        assert!(!is_there(screen, "show-paused", cx));
        // From another place, if the cursor was moved meanwhile.
        screen.click("play-show", cx);
        screen.wait(cx, paused);
        point_at(screen, 1, 15_000, cx);
        screen.click("play-show", cx);
        screen.wait(cx, |session| at_second(session, 15));
    });
}

fn show_stop_rewind() {
    on_timeline("story-show-stop", |screen, cx| {
        point_at(screen, 1, 15_000, cx);
        screen.click("play-show", cx);
        screen.wait(cx, |session| at_second(session, 15));
        screen.click("stop-show", cx);
        screen.wait(cx, |session| !session.is_active(EVENING));
        assert!(says(screen, "show-time", cx).starts_with("00:00:1"), "the cursor stays");
        screen.click("stop-show", cx);
        assert_eq!(says(screen, "show-time", cx), "00:00:00.00");
    });
}

fn show_move_cursor() {
    on_timeline("story-show-cursor", |screen, cx| {
        let ruler = at(screen, 0, 15_000, cx) - gpui_kit::point(px(0.0), px(45.0));
        cx.update_window(screen.window, |_, window, cx| window.drag(ruler, ruler, cx)).unwrap();
        assert_eq!(says(screen, "show-time", cx), "00:00:15.00");
        screen.press(&["space"], cx);
        screen.wait(cx, |session| at_second(session, 15));
    });
}

fn show_mute_track() {
    on_timeline("story-show-mute", |screen, cx| {
        screen.click(SharedString::from("mute-1"), cx);
        screen.wait(cx, |session| tracks(session)[1].is_muted);
        point_at(screen, 0, 5000, cx);
        screen.click("play-show", cx);
        screen.wait(cx, |session| session.is_active(STEPS));
        screen.session.read_with(cx, |session, _| assert!(!session.is_active(CIRCLE)));
    });
}

fn show_solo_track() {
    on_timeline("story-show-solo", |screen, cx| {
        let muted = |session: &Session| {
            tracks(session).iter().map(|track| track.is_muted).collect::<Vec<_>>()
        };
        screen.click("add-track", cx);
        screen.click(SharedString::from("solo-1"), cx);
        screen.wait(cx, |session| muted(session) == [true, false, true]);
        screen.click(SharedString::from("solo-1"), cx);
        screen.wait(cx, |session| muted(session) == [false; 3]);
    });
}
