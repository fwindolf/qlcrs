//! The shows, with the mouse and the keys.

use std::mem;

use gpui_kit::{
    InputEvent, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    Point, ScrollDelta, ScrollEvent, TouchPhase, px,
};
use qlcrs_core::{
    Chaser, ChaserStep, Note, NoteTrack, Speed, SpeedSource, Tempo, Timeline, TimelineItem, Timing,
    Track,
};

use qlcrs_api::Request;
use qlcrs_ui::session::Status;
use qlcrs_ui::settings::Skin;
use qlcrs_ui::theme::skin;
use qlcrs_web::testing::start_engine_with;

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
        new_function_while_picking,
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
        show_snap_items,
        show_low_tracks,
        show_text_track,
        show_text_range,
        show_text_tracks,
        show_text_moves_with_music,
        show_import_labels,
        show_step_colour,
        show_grid_division,
        show_zoom,
        show_waveform,
        show_sound_picture,
        show_sound_changes,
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
/// Everything in it takes 18 seconds.
const ALL: FunctionId = FunctionId(300);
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
        // A minute of the timeline has room beside the editor, in both looks.
        cx.simulate_window_resize(screen.window, size(px(2800.0), px(800.0)));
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
        // High enough for the scroll bar, which is over the second track when an editor is open.
        let y = match skin(cx) {
            Skin::Classic => 64.0 * track as f32 + 40.0,
            Skin::Modern => 56.0 * track as f32 + 28.0,
        };
        origin + gpui_kit::point(part * (ms as f32 / 60.0), part * y)
    })
    .unwrap()
}

/// The button of the toolbar, which the modern look has in a menu.
fn add(screen: &Screen, what: &'static str, cx: &mut TestAppContext) {
    if cx.update(|cx| skin(cx)) == Skin::Classic {
        return screen.click(what, cx);
    }
    let place = ["add-function", "new-sequence", "new-audio", "new-video"]
        .iter()
        .position(|it| *it == what);
    screen.click("add-to-show", cx);
    cx.run_until_parked();
    for _ in 0..=place.unwrap() {
        screen.press(&["down"], cx);
    }
    screen.press(&["enter"], cx);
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

/// Places on the first track near the left and the right edge, and how much time lies between the edges.
fn edges(screen: &Screen, cx: &mut TestAppContext) -> (Point<Pixels>, Point<Pixels>, u32) {
    let lanes = cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.find("show-lanes").bounds()
    });
    let lanes = lanes.unwrap();
    // The last pixels belong to the line that moves the edge of the editor, or to a scroll bar.
    let [left, right] = [lanes.left() + px(4.0), lanes.right() - px(20.0)]
        .map(|x| gpui_kit::point(x, lanes.top() + px(40.0)));
    (left, right, (f32::from(lanes.size.width) * 60.0) as u32)
}

/// Drags something there and keeps it there for some seconds.
fn hold(screen: &Screen, from: Point<Pixels>, to: Point<Pixels>, cx: &mut TestAppContext) {
    let button = MouseButton::Left;
    mouse(screen, MouseDownEvent { button, position: from, ..Default::default() }, cx);
    let pressed_button = Some(button);
    // No hand is quite still. In a wide window there is only room to scroll once it is held at the edge.
    for by in [1.0, 0.0] {
        let position = to + gpui_kit::point(px(0.0), px(by));
        mouse(screen, MouseMoveEvent { position, pressed_button, ..Default::default() }, cx);
        is_there(screen, "show-lanes", cx);
    }
    for _ in 0..200 {
        cx.executor().advance_clock(Duration::from_millis(16));
        is_there(screen, "show-lanes", cx);
    }
}

fn let_go(screen: &Screen, position: Point<Pixels>, cx: &mut TestAppContext) {
    let button = MouseButton::Left;
    mouse(screen, MouseUpEvent { button, position, ..Default::default() }, cx);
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

fn says(screen: &Screen, id: impl Into<ElementId>, cx: &mut TestAppContext) -> String {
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
        screen.wait_until_taken(cx);
        // After a double click, the keys go to the window that opened.
        double_click(screen, "track-1", cx);
        screen.press(&["a", "space", "b", "enter"], cx);
        screen.wait(cx, |session| names(session) == ["Wash", "a b"]);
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
        // With room for an inspector, the modern look only has the key.
        cx.simulate_window_resize(screen.window, size(px(1200.0), px(800.0)));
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
        for start in [30_000, 55_000] {
            point_at(screen, 1, start, cx);
            add(screen, "add-function", cx);
            screen.click(row(STEPS), cx);
            screen.click("take", cx);
            screen.settle(cx);
        }
        let all = [(CIRCLE, 0), (STEPS, 30_000), (STEPS, 55_000)];
        screen.wait(cx, |session| starts(session, 1) == all);
        // A scene becomes a sequence with a track of its own.
        add(screen, "add-function", cx);
        screen.click(row(PALETTES), cx);
        screen.click("take", cx);
        screen.wait(cx, |session| tracks(session).len() == 3);
        screen.session.read_with(cx, |session, _| {
            let id = tracks(session)[2].items[0].function;
            let kind = &session.now().show.functions[&id].kind;
            assert!(matches!(kind, FunctionKind::Sequence(sequence) if sequence.steps.len() == 1));
        });

        // The editor in the list of functions says what plays when.
        screen.click("Functions", cx);
        screen.click(row(EVENING), cx);
        let parts =
            ["Evening", "Steps", "Circle", "Steps", "Steps", "Palettes", "New Sequence 205"];
        for (index, name) in parts.into_iter().enumerate() {
            assert_eq!(says(screen, ("Function", index), cx), name);
        }
        assert!(!is_there(screen, ("Function", parts.len()), cx));

        // Only the engine knows how long a collection takes.
        let tracks = vec![Track { items: vec![item(ALL, 0, None)], ..Track::default() }];
        let kind = FunctionKind::Timeline(Timeline { tracks, ..Timeline::default() });
        let like = screen
            .session
            .read_with(cx, |session, _| session.now().show.functions[&MORNING].clone());
        let all = Function { kind: FunctionKind::Collection(vec![STEPS]), ..like.clone() };
        let show = Function { kind, ..like };
        let commands = vec![Command::PutFunction(ALL, all), Command::PutFunction(MORNING, show)];
        apply(screen, commands, cx);
        screen.click(row(MORNING), cx);
        until_there(screen, ("Duration", 1usize), cx);
        let asked = Instant::now();
        while says(screen, ("Duration", 1usize), cx) == "0ms" {
            assert!(asked.elapsed() < Duration::from_secs(20), "nobody says how long it takes");
            thread::sleep(Duration::from_millis(5));
        }
        let whole = says(screen, ("Duration", 0usize), cx);
        assert_eq!(whole, says(screen, ("Duration", 1usize), cx));
    });
}

fn new_function_while_picking() {
    on_timeline("story-show-new-track", |screen, cx| {
        add(screen, "add-function", cx);
        screen.click("new-track", cx);
        screen.wait(cx, |session| names(session) == ["Wash", "Spots", "Track 3"]);
        assert!(!is_there(screen, "new-track", cx));
        // What is added next goes there.
        add(screen, "add-function", cx);
        screen.click(row(STEPS), cx);
        screen.click("take", cx);
        screen.wait(cx, |session| starts(session, 2) == [(STEPS, 0)]);
    });
}

fn show_add_new_sequence() {
    on_timeline("story-show-new", |screen, cx| {
        point_at(screen, 1, 30_000, cx);
        add(screen, "new-sequence", cx);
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
            add(screen, button, cx);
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
        add(screen, "add-function", cx);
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

        // At the edge, the timeline scrolls as long as the button is down.
        let (left, right, width) = edges(screen, cx);
        let from = at(screen, 0, 3000, cx);
        hold(screen, from, right, cx);
        let_go(screen, right, cx);
        screen.wait(cx, |session| starts(session, 0)[0].1 > width);
        // Who takes something near the edge and moves it away from there does not want to scroll.
        let before = screen.session.read_with(cx, |session, _| starts(session, 0)[0].1);
        let to = right - gpui_kit::point(px(10.0), px(0.0));
        hold(screen, right, to, cx);
        let_go(screen, to, cx);
        screen.wait(cx, |session| starts(session, 0)[0].1 == before - 600);
        hold(screen, to, left, cx);
        let_go(screen, left, cx);
        screen.wait(cx, |session| starts(session, 0) == [(STEPS, 0)]);

        // Escape ends the drag, and the item stays selected where it was.
        let place = |cx: &mut TestAppContext| {
            let bounds = cx.update_window(screen.window, |_, window, cx| {
                window.render_frame(cx);
                window.find(on(0, 0)).bounds()
            });
            bounds.unwrap()
        };
        let (before, from) = (place(cx), at(screen, 0, 3000, cx));
        hold(screen, from, right, cx);
        screen.press(&["escape"], cx);
        let_go(screen, right, cx);
        assert_eq!(place(cx), before);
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
        // In a wide window of the modern look, without a dialog.
        screen.show_modern(cx);
        screen.click(on(1, 0), cx);
        screen.click(("colour", 4_usize), cx);
        screen.wait(cx, |session| tracks(session)[1].items[0].colour == Some(0xff_0000));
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

fn show_snap_items() {
    on_timeline("story-show-snap-items", |screen, cx| {
        screen.click("snap-items", cx);
        // Near the end of an item on the other track, and then too far from everything.
        drag(screen, (0, 9000), (0, 15_300), cx);
        screen.wait(cx, |session| starts(session, 0) == [(STEPS, 12_000)]);
        drag(screen, (0, 15_000), (0, 63_000), cx);
        screen.wait(cx, |session| starts(session, 0) == [(STEPS, 60_000)]);
    });
}

fn show_low_tracks() {
    on_timeline("story-show-low-tracks", |screen, cx| {
        let height = |cx: &mut TestAppContext| {
            cx.update_window(screen.window, |_, window, cx| {
                window.render_frame(cx);
                window.find(header(0)).bounds().size.height / window.rem_size()
            })
            .unwrap()
        };
        let before = height(cx);
        screen.click("low-tracks", cx);
        assert!(height(cx) * 1.5 < before);
        // The mouse finds the second track where it is now.
        screen.click(on(1, 0), cx);
        screen.press(&["delete"], cx);
        screen.wait(cx, |session| starts(session, 1).is_empty());
        screen.click("mute-0", cx);
        screen.wait(cx, |session| tracks(session)[0].is_muted);
    });
}

fn show_text_track() {
    on_timeline("story-show-text-track", |screen, cx| {
        let texts = |session: &Session| texts(session, 0);
        let write = |text: &str, cx: &mut TestAppContext| {
            type_into(screen, "note-text", text, cx);
            screen.press(&["enter"], cx);
        };
        screen.click("add-text", cx);
        write("Verse", cx);
        screen.wait(cx, |session| texts(session) == [(0, "Verse".into())]);
        screen.wait_until_taken(cx);
        // After a double click, the keys go to the window that opened.
        double_click(screen, "show-text-0-0", cx);
        screen.press(&["a", "space", "b", "enter"], cx);
        screen.wait(cx, |session| texts(session) == [(0, "a b".into())]);
        screen.wait_until_taken(cx);
        assert!(!screen.session.read_with(cx, |session, _| session.is_active(EVENING)));
        // Somebody else changes it while the window is open.
        screen.press(&["f2"], cx);
        screen.session.update(cx, |session, cx| {
            let mut function = session.now().show.functions[&EVENING].clone();
            let FunctionKind::Timeline(timeline) = &mut function.kind else { unreachable!() };
            timeline.notes[0].notes.insert(0, Note { text: "Other".into(), ..Note::default() });
            session.edit("Other".into(), vec![Command::PutFunction(EVENING, function)], cx);
        });
        screen.wait(cx, |session| texts(session) == [(0, "Other".into())]);
        write("Intro", cx);
        screen.center("refused", cx);
        screen.wait(cx, |session| texts(session) == [(0, "Other".into())]);
        screen.press(&["enter"], cx);
        screen.wait(cx, |session| texts(session) == [(0, "Intro".into())]);
        screen.wait_until_taken(cx);
        screen.press(&["delete"], cx);
        screen.wait(cx, |session| texts(session).is_empty());
        screen.press(&["main-z"], cx);
        screen.wait(cx, |session| texts(session) == [(0, "Intro".into())]);
        screen.session.read_with(cx, |session, _| {
            assert_eq!(starts(session, 0), [(STEPS, 6000)], "the tracks stay as they are");
        });
        // The mouse takes it where an item starts.
        screen.click("snap-items", cx);
        let way = at(screen, 0, 7100, cx).x - at(screen, 0, 1000, cx).x;
        cx.update_window(screen.window, |_, window, cx| {
            let text = window.find("show-text-0-0").bounds();
            let from = gpui_kit::point(text.left() + px(5.0), text.center().y);
            window.drag(from, from + gpui_kit::point(way, px(0.0)), cx);
        })
        .unwrap();
        screen.wait(cx, |session| texts(session) == [(6000, "Intro".into())]);
        // What is new is selected instead.
        screen.click("add-track", cx);
        screen.wait(cx, |session| names(session).len() == 3);
        screen.press(&["f2"], cx);
        type_into(screen, "asked-name", "Beams", cx);
        screen.press(&["enter"], cx);
        screen.wait(cx, |session| names(session)[2] == "Beams");
        screen.session.read_with(cx, |session, _| {
            assert_eq!(texts(session), [(6000, "Intro".into())]);
        });
    });
}

/// The texts of a row, by their start.
fn texts(session: &Session, row: usize) -> Vec<(u32, String)> {
    let track = timeline(session, EVENING).notes.get(row);
    let notes = track.into_iter().flat_map(|track| &track.notes);
    notes.map(|(start, note)| (*start, note.text.clone())).collect()
}

/// Puts rows with texts above the tracks. Each text has its start and its length.
fn put_texts(screen: &Screen, rows: &[&[(u32, u32, &str)]], cx: &mut TestAppContext) {
    let mut evening =
        screen.session.read_with(cx, |session, _| session.now().show.functions[&EVENING].clone());
    let FunctionKind::Timeline(timeline) = &mut evening.kind else { panic!("it is a show") };
    let note = |&(start, length, text): &(u32, u32, &str)| {
        (start, Note { text: text.into(), length, colour: None })
    };
    let row = |notes: &&[_]| NoteTrack {
        notes: notes.iter().map(note).collect(),
        ..NoteTrack::default()
    };
    timeline.notes = rows.iter().map(row).collect();
    apply(screen, vec![Command::PutFunction(EVENING, evening)], cx);
    screen.wait(cx, |session| timeline_rows(session) == rows.len());
}

fn timeline_rows(session: &Session) -> usize {
    timeline(session, EVENING).notes.len()
}

fn first_note(session: &Session) -> (u32, Note) {
    let notes = &timeline(session, EVENING).notes[0].notes;
    notes.first_key_value().map(|(start, note)| (*start, note.clone())).unwrap()
}

fn show_text_range() {
    on_timeline("story-show-text-range", |screen, cx| {
        put_texts(screen, &[&[(6000, 0, "Verse")]], cx);
        screen.click("show-text-0-6000", cx);
        // The clock is about the selected text, to the millisecond.
        screen.click("show-time", cx);
        screen.write("0:05.123", cx);
        screen.press(&["enter"], cx);
        screen.wait(cx, |session| first_note(session).0 == 5123);
        screen.wait_until_taken(cx);
        screen.click("show-time", cx);
        screen.write("9", cx);
        screen.press(&["escape"], cx);
        assert!(says(screen, "show-time", cx).contains("00:00:05"), "nothing was taken");

        // A time that another text has is refused, and the first one stays the selected one.
        put_texts(screen, &[&[(5123, 0, "Verse"), (9000, 0, "Chorus")]], cx);
        screen.click("show-text-0-5123", cx);
        screen.click("show-time", cx);
        screen.write("9", cx);
        screen.press(&["enter"], cx);
        screen.wait(cx, |session| session.notice.is_some());
        screen.press(&["delete"], cx);
        screen.wait(cx, |session| texts(session, 0) == [(9000, "Chorus".into())]);
        screen.press(&["main-z"], cx);
        screen.wait(cx, |session| texts(session, 0).len() == 2);
        put_texts(screen, &[&[(5123, 0, "Verse")]], cx);
        screen.click("show-text-0-5123", cx);

        screen.press(&["f2"], cx);
        type_into(screen, "note-duration", "20s", cx);
        screen.press(&["enter"], cx);
        screen.wait(cx, |session| first_note(session).1.length == 20_000);
        screen.wait_until_taken(cx);
        // The mouse moves the end, and the start stays.
        let way = at(screen, 0, 11_000, cx).x - at(screen, 0, 1000, cx).x;
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            let from = window.find("show-text-end-0-5123").bounds().center();
            window.drag(from, from + gpui_kit::point(way, px(0.0)), cx);
        })
        .unwrap();
        screen.wait(cx, |session| first_note(session).1.length.abs_diff(30_000) < 100);
        screen.session.read_with(cx, |session, _| assert_eq!(first_note(session).0, 5123));
        screen.wait_until_taken(cx);

        // The cursor says where it ends.
        point_at(screen, 1, 15_123, cx);
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            window.right_click("show-text-0-5123", cx);
        })
        .unwrap();
        cx.run_until_parked();
        screen.press(&["down", "down", "down", "enter"], cx);
        screen.wait(cx, |session| first_note(session).1.length.abs_diff(10_000) < 100);
        screen.wait_until_taken(cx);

        screen.click("item-colour", cx);
        screen.click("take", cx);
        screen.wait(cx, |session| first_note(session).1.colour.is_some());
        screen.wait_until_taken(cx);
        screen.show_modern(cx);
        screen.click("show-text-0-5123", cx);
        assert!(is_there(screen, "show-text", cx));
        screen.click(("colour", 4_usize), cx);
        screen.wait(cx, |session| first_note(session).1.colour == Some(0xff_0000));
    });
}

fn show_text_tracks() {
    on_timeline("story-show-text-tracks", |screen, cx| {
        put_texts(screen, &[&[(0, 0, "Verse")], &[(12_000, 0, "Flash")]], cx);
        screen.click("show-text-1-12000", cx);
        screen.press(&["up"], cx);
        screen.press(&["delete"], cx);
        screen.wait(cx, |session| texts(session, 0).is_empty());
        screen.press(&["main-z"], cx);
        screen.wait(cx, |session| texts(session, 0).len() == 1);
        // The mouse takes a text to another row.
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            let text = window.find("show-text-1-12000").bounds();
            let from = gpui_kit::point(text.left() + px(5.0), text.center().y);
            let to = window.find("show-texts-0").bounds().center().y;
            window.drag(from, gpui_kit::point(from.x, to), cx);
        })
        .unwrap();
        screen.wait(cx, |session| {
            texts(session, 0) == [(0, "Verse".into()), (12_000, "Flash".into())]
        });
        screen.wait_until_taken(cx);
        // What somebody adds goes to the row with the button.
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            window.right_click("text-track-1", cx);
        })
        .unwrap();
        cx.run_until_parked();
        // "Delete text track"
        screen.press(&["up", "enter"], cx);
        screen.wait(cx, |session| timeline_rows(session) == 1);
        screen.session.read_with(cx, |session, _| assert_eq!(texts(session, 0).len(), 2));
    });
}

/// Puts a sound on the second track, where nothing is.
fn add_rain(screen: &Screen, start: u32, cx: &mut TestAppContext) {
    point_at(screen, 1, start, cx);
    add(screen, "new-audio", cx);
    cx.simulate_path_prompt_response(|_| Some(vec![whole("short-rain.ogg")]));
    screen.wait(cx, |session| starts(session, 1).len() == 2);
    screen.wait_until_taken(cx);
}

/// Takes the file through the menu of the first row.
fn import(screen: &Screen, file: PathBuf, cx: &mut TestAppContext) {
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.right_click("text-track-0", cx);
    })
    .unwrap();
    cx.run_until_parked();
    screen.press(&["down", "enter"], cx);
    cx.simulate_path_prompt_response(move |_| Some(vec![file]));
}

fn show_import_labels() {
    on_timeline("story-show-import-labels", |screen, cx| {
        add_rain(screen, 30_000, cx);
        let file = whole("story-show-labels.txt");
        std::fs::write(&file, "0.500000\t0.500000\tDrop\n1.000000\t2.500000\tStorm\n").unwrap();
        import(screen, file, cx);
        // They count from the start of the music.
        screen.wait(cx, |session| {
            texts(session, 0) == [(30_500, "Drop".into()), (31_000, "Storm".into())]
        });
        screen.session.read_with(cx, |session, _| {
            let track = &timeline(session, EVENING).notes[0];
            assert_eq!(
                (track.name.as_str(), track.notes[&31_000].length),
                ("story-show-labels", 1500)
            );
        });
        screen.wait_until_taken(cx);
        import(screen, whole("short-rain.ogg"), cx);
        screen.wait(cx, |session| session.notice.is_some());
        screen.session.read_with(cx, |session, _| assert_eq!(timeline_rows(session), 1));
    });
}

fn show_text_moves_with_music() {
    on_timeline("story-show-text-music", |screen, cx| {
        add_rain(screen, 30_000, cx);
        put_texts(screen, &[&[(30_000, 0, "Drop")]], cx);
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            window.right_click("text-track-0", cx);
        })
        .unwrap();
        cx.run_until_parked();
        // "Moves with" is the last entry, and the sound the last one in it.
        screen.press(&["up", "right", "up", "enter"], cx);
        screen.wait(cx, |session| timeline(session, EVENING).notes[0].sound.is_some());
        screen.wait_until_taken(cx);
        drag(screen, (1, 31_000), (1, 41_000), cx);
        screen.wait(cx, |session| starts(session, 1)[1].1 != 30_000);
        screen.session.read_with(cx, |session, _| {
            assert_eq!(texts(session, 0), [(starts(session, 1)[1].1, "Drop".into())]);
        });
        // Both come back with one undo.
        screen.press(&["main-z"], cx);
        screen.wait(cx, |session| {
            starts(session, 1)[1].1 == 30_000 && texts(session, 0)[0].0 == 30_000
        });
    });
}

fn show_step_colour() {
    on_timeline("story-show-step-colour", |screen, cx| {
        point_at(screen, 1, 13_000, cx);
        add(screen, "new-sequence", cx);
        screen.wait(cx, |session| starts(session, 1).len() == 2);
        screen.wait_until_taken(cx);
        let colours = |session: &Session| -> Vec<_> {
            let id = starts(session, 1)[1].0;
            match &session.now().show.functions[&id].kind {
                FunctionKind::Sequence(sequence) => {
                    sequence.steps.iter().map(|step| step.colour).collect()
                }
                _ => panic!("it is a sequence"),
            }
        };
        screen.click("add-steps", cx);
        screen.wait(cx, |session| colours(session).len() == 1);
        screen.wait_until_taken(cx);
        screen.click("add-steps", cx);
        screen.wait(cx, |session| colours(session).len() == 2);
        screen.wait_until_taken(cx);
        // The new step is the selected one. Red is the fifth colour, below the one for none.
        screen.click("step-colours", cx);
        screen.press(&["down", "down", "down", "down", "enter"], cx);
        screen.wait(cx, |session| colours(session)[1].is_some());
        screen.session.read_with(cx, |session, _| {
            assert_eq!(colours(session), [None, Some(0xff_0000)]);
        });
        // The menu is about the step that was clicked, also if another item is the selected one.
        let (id, mut sequence) = screen.session.read_with(cx, |session, _| {
            let id = starts(session, 1)[1].0;
            (id, session.now().show.functions[&id].clone())
        });
        sequence.speed.duration = 1000;
        apply(screen, vec![Command::PutFunction(id, sequence)], cx);
        screen.wait_until_taken(cx);
        screen.click(on(0, 0), cx);
        let first = at(screen, 1, 13_500, cx);
        let press =
            |button| MouseDownEvent { button, position: first, ..MouseDownEvent::default() };
        mouse(screen, press(MouseButton::Right), cx);
        // "Step colour" is the last entry, and the one for white the second in it.
        screen.press(&["up", "right", "down", "enter"], cx);
        screen.wait(cx, |session| colours(session) == [Some(0xff_ffff), Some(0xff_0000)]);
        // A chaser has no such button.
        screen.click(on(0, 0), cx);
        assert!(!is_there(screen, "step-colours", cx));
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
        if cx.update(|cx| skin(cx)) == Skin::Modern {
            screen.click("zoom-in", cx);
            assert!((width(cx) - 450.0).abs() < 1.0);
            screen.click("zoom-out", cx);
            screen.click("zoom-out", cx);
            assert!((width(cx) - 225.0).abs() < 1.0);
            return;
        }
        // As in QLC+, the left end is the nearest and the right end the farthest.
        let slider =
            cx.update_window(screen.window, |_, window, _| window.find("zoom-slider").bounds());
        let slider = slider.unwrap();
        let on_slider = |part: f32| {
            gpui_kit::point(slider.left() + slider.size.width * part, slider.center().y)
        };
        let drag = |from: f32, to: f32, cx: &mut TestAppContext| {
            let (from, to) = (on_slider(from), on_slider(to));
            cx.update_window(screen.window, |_, window, cx| window.drag(from, to, cx)).unwrap();
            cx.run_until_parked();
        };
        drag(0.5, 0.0, cx);
        assert!((width(cx) - 900.0).abs() < 1.0);
        drag(0.5, 1.0, cx);
        assert!((width(cx) - 60.0).abs() < 1.0);
        screen.press(&["left"], cx);
        assert!((width(cx) - 900.0 / 14.0).abs() < 1.0);
        // While the cursor is out of sight, the middle of what is seen stays where it is.
        let texts = [(80_000, 0, "Middle"), (82_000, 0, "Later"), (200_000, 0, "End")];
        put_texts(screen, &[&texts], cx);
        drag(0.5, 0.0, cx);
        let from_middle = |text: &'static str, cx: &mut TestAppContext| {
            cx.update_window(screen.window, |_, window, cx| {
                window.render_frame(cx);
                let middle = window.find("show-lanes").bounds().center().x;
                (window.find(text).bounds().left() - middle) / window.rem_size() * 16.0
            })
            .unwrap()
        };
        let (middle, later) = ("show-text-0-80000", "show-text-0-82000");
        let half = cx.update_window(screen.window, |_, window, _| {
            window.find("show-lanes").bounds().size.width / 2.0
        });
        let way = px(4000.0) - half.unwrap();
        let event = ScrollEvent {
            position: at(screen, 0, 1000, cx),
            delta: ScrollDelta::Pixels(gpui_kit::point(-way, px(0.0))),
            modifiers: Modifiers::none(),
            touch_phase: TouchPhase::default(),
            source: Default::default(),
        };
        send(screen, event, cx);
        assert!(from_middle(middle, cx).abs() < 2.0);
        assert!((from_middle(later, cx) - 100.0).abs() < 2.0);
        screen.press(&["right"], cx);
        assert!((from_middle(later, cx) - 50.0).abs() < 2.0);
        assert!(from_middle(middle, cx).abs() < 2.0);
        // Far enough out for the cursor to be seen, and back in the same drag.
        screen.press(&["left"], cx);
        let (button, position) = (MouseButton::Left, on_slider(0.0));
        mouse(screen, MouseDownEvent { button, position, ..Default::default() }, cx);
        for part in [0.2, 0.5, 0.5, 0.0, 0.0] {
            let (pressed_button, position) = (Some(button), on_slider(part));
            mouse(screen, MouseMoveEvent { pressed_button, position, ..Default::default() }, cx);
        }
        mouse(screen, MouseUpEvent { button, position, ..Default::default() }, cx);
        assert!((from_middle(later, cx) - 100.0).abs() < 2.0);
        assert!(from_middle(middle, cx).abs() < 2.0);
    });
}

/// A sound of three seconds on the second track, which starts at second 30.
fn on_sound(name: &str, story: impl Fn(&Screen, &mut TestAppContext) + RefUnwindSafe) {
    on_timeline(name, |screen, cx| {
        point_at(screen, 1, 30_000, cx);
        add(screen, "new-audio", cx);
        cx.simulate_path_prompt_response(|_| Some(vec![whole("short-rain.ogg")]));
        screen.wait(cx, |session| starts(session, 1).len() == 2);
        story(screen, cx);
    });
}

/// Chooses in one of the last two menus of the sound, each counted from the end.
fn choose_for_sound(screen: &Screen, menu: usize, entry: usize, cx: &mut TestAppContext) {
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.right_click(on(1, 1), cx);
    })
    .unwrap();
    cx.run_until_parked();
    let keys = [&vec!["up"; menu][..], &["right"], &vec!["up"; entry][..], &["enter"]].concat();
    screen.press(&keys, cx);
}

const PICTURES: usize = 2;
const CHANGES: usize = 1;

fn show_waveform() {
    on_sound("story-show-wave", |screen, cx| {
        choose_for_sound(screen, PICTURES, 7, cx);
        assert!(!is_there(screen, "wave-1-1", cx));
        // The left side, the right one and both.
        for entry in [6, 5, 4] {
            choose_for_sound(screen, PICTURES, entry, cx);
            until_there(screen, "wave-1-1", cx);
        }
    });
}

fn show_sound_picture() {
    on_sound("story-show-sound-picture", |screen, cx| {
        // Until somebody chooses, only the modern look draws anything, because QLC+ does not.
        if cx.update(|cx| skin(cx)) == Skin::Modern {
            until_there(screen, "wave-1-1", cx);
        } else {
            assert!(!is_there(screen, "wave-1-1", cx));
        }
        for entry in [3, 2, 1] {
            choose_for_sound(screen, PICTURES, entry, cx);
            until_there(screen, "wave-1-1", cx);
        }
        // The next sound has the same picture, and nobody has to ask for it.
        point_at(screen, 1, 45_000, cx);
        add(screen, "new-audio", cx);
        cx.simulate_path_prompt_response(|_| Some(vec![whole("short-wind.ogg")]));
        screen.wait(cx, |session| starts(session, 1).len() == 3);
        until_there(screen, "wave-1-2", cx);
        // One that cannot be read says so.
        point_at(screen, 1, 52_000, cx);
        add(screen, "new-audio", cx);
        cx.simulate_path_prompt_response(|_| Some(vec![whole("short-unheard.ogg")]));
        until_there(screen, "unheard-1-3", cx);
        assert!(!is_there(screen, "unheard-1-2", cx));
    });
    sound_after_lost_engine();
}

/// The engine ends while it listens, which says nothing about the file.
fn sound_after_lost_engine() {
    on_sound("story-sound-lost-engine", |screen, cx| {
        let show = screen.session.read_with(cx, |session, _| session.now().show.functions.clone());
        point_at(screen, 1, 45_000, cx);
        add(screen, "new-audio", cx);
        cx.simulate_path_prompt_response(|_| Some(vec![whole("short-slow.ogg")]));
        screen.wait(cx, |session| starts(session, 1).len() == 3);
        choose_for_sound(screen, PICTURES, 3, cx);
        screen.session.update(cx, |session, cx| session.ask(Request::Shutdown, cx));
        screen.wait(cx, |session| matches!(session.status, Status::Lost(_)));
        cx.run_until_parked();
        let socket = start_engine_with("story-sound-next-engine", |name| {
            (name == "Audio").then(|| env!("CARGO_BIN_EXE_sounds").into())
        });
        screen.session.update(cx, |session, _| session.launch.socket = socket);
        screen.wait(cx, |session| {
            session.status == Status::Connected && session.now().project.is_some()
        });
        // A show comes after what it plays.
        let (shows, others): (Vec<_>, Vec<_>) = show
            .into_iter()
            .partition(|(_, function)| matches!(function.kind, FunctionKind::Timeline(_)));
        let all = others.into_iter().chain(shows);
        let commands = all.map(|(id, function)| Command::PutFunction(id, function));
        apply(screen, commands.collect(), cx);
        until_there(screen, "wave-1-1", cx);
    });
}

fn show_sound_changes() {
    on_sound("story-show-sound-changes", |screen, cx| {
        let drag_to = |ms: u32, cx: &mut TestAppContext| {
            let now = screen.session.read_with(cx, |session, _| starts(session, 0)[0].1);
            drag(screen, (0, now + 3000), (0, ms + 3000), cx);
        };
        let starts_at = |ms: u32, cx: &mut TestAppContext| {
            screen.wait(cx, |session| starts(session, 0) == [(STEPS, ms)]);
            screen.wait_until_taken(cx);
        };
        screen.click("snap-items", cx);
        choose_for_sound(screen, CHANGES, 2, cx);
        until_there(screen, "changes-1-1", cx);
        // The sound is louder from second 32 on. At second 31 is only one weak hit.
        drag_to(32_250, cx);
        starts_at(32_000, cx);
        drag_to(31_250, cx);
        starts_at(31_250, cx);
        choose_for_sound(screen, CHANGES, 1, cx);
        drag_to(30_750, cx);
        starts_at(31_000, cx);
        // A text goes there, too, but not where one is already.
        put_texts(screen, &[&[(32_000, 0, "Loud"), (40_000, 0, "Later")]], cx);
        screen.wait_until_taken(cx);
        let way = at(screen, 0, 32_250, cx).x - at(screen, 0, 40_000, cx).x;
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            let text = window.find("show-text-0-40000").bounds();
            let from = gpui_kit::point(text.left() + px(5.0), text.center().y);
            window.drag(from, from + gpui_kit::point(way, px(0.0)), cx);
        })
        .unwrap();
        screen.wait(cx, |session| timeline(session, EVENING).notes[0].notes.contains_key(&32_250));
        choose_for_sound(screen, CHANGES, 3, cx);
        assert!(!is_there(screen, "changes-1-1", cx));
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

/// Puts [`CIRCLE`] there on the second track.
fn add_late(screen: &Screen, start: u32, cx: &mut TestAppContext) {
    let mut evening =
        screen.session.read_with(cx, |session, _| session.now().show.functions[&EVENING].clone());
    let FunctionKind::Timeline(timeline) = &mut evening.kind else { panic!("it is a show") };
    timeline.tracks[1].items.push(item(CIRCLE, start, Some(12_000)));
    apply(screen, vec![Command::PutFunction(EVENING, evening)], cx);
    screen.wait(cx, |session| starts(session, 1).len() == 2);
}

/// Draws and lets everything happen that waits for the next frame.
fn draw(screen: &Screen, cx: &mut TestAppContext) {
    for _ in 0..4 {
        cx.run_until_parked();
        let drawn = cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            window.simulate_next_frame(cx);
        });
        drawn.unwrap();
    }
}

/// What the editor covers after a click comes back into view.
fn show_reveal_edited(name: &str, is_operating: bool) {
    on_timeline(name, |screen, cx| {
        cx.simulate_window_resize(screen.window, size(px(1200.0), px(800.0)));
        add_late(screen, 42_000, cx);
        if is_operating {
            operate(screen, cx);
        }
        draw(screen, cx);
        screen.click(on(1, 1), cx);
        draw(screen, cx);
        let places = cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            (window.find(on(1, 1)).bounds(), window.find("show-lanes").bounds())
        });
        let (item, lanes) = places.unwrap();
        assert!(lanes.left() <= item.left() && item.left() < lanes.right(), "{item:?} {lanes:?}");
    });
}

/// The second click of two may be on the editor that the first one opened.
fn show_edit_double_click(name: &str, is_operating: bool) {
    on_timeline(name, |screen, cx| {
        if is_operating {
            operate(screen, cx);
        }
        let button = MouseButton::Left;
        for (count, is_taken) in [(2, false), (1, true)] {
            screen.click(on(0, 0), cx);
            let position = screen.center("remove-steps", cx);
            let down =
                MouseDownEvent { button, position, click_count: count, ..Default::default() };
            mouse(screen, down, cx);
            let_go(screen, position, cx);
            screen.settle(cx);
            let left = screen.session.read_with(cx, |session, _| steps(session).len());
            assert_eq!(left, if is_taken { 1 } else { 2 });
        }
    });
}

/// The editor does not take the place of the menu that a right click opens.
fn show_edit_menu(name: &str, is_closed_by_click: bool) {
    on_timeline(name, |screen, cx| {
        cx.simulate_window_resize(screen.window, size(px(1280.0), px(800.0)));
        add_late(screen, 30_000, cx);
        draw(screen, cx);
        // The first entry moves the item there.
        point_at(screen, 1, 14_000, cx);
        let position = screen.center(on(1, 1), cx);
        let button = MouseButton::Right;
        mouse(screen, MouseDownEvent { button, position, ..Default::default() }, cx);
        draw(screen, cx);
        assert!(!is_there(screen, "name", cx), "the menu would vanish with its place");
        if is_closed_by_click {
            let button = MouseButton::Left;
            mouse(screen, MouseDownEvent { button, position, ..Default::default() }, cx);
            draw(screen, cx);
            assert!(!is_there(screen, "name", cx), "nothing moves below the pointer");
            let_go(screen, position, cx);
        } else {
            screen.press(&["down", "enter"], cx);
            screen.wait(cx, |session| starts(session, 1) == [(CIRCLE, 0), (CIRCLE, 14_000)]);
        }
        draw(screen, cx);
        assert!(is_there(screen, "name", cx), "once the menu is closed");
    });
}

/// Beside the timeline there is no room for an inspector, too.
fn show_edit_narrow() {
    on_timeline("story-show-edit-narrow", |screen, cx| {
        cx.simulate_window_resize(screen.window, size(px(1280.0), px(800.0)));
        let kinds = screen.session.read_with(cx, |session, _| {
            let all = session.now().show.functions.values();
            let is_wanted = |kind: &FunctionKind| {
                matches!(kind, FunctionKind::Matrix(_) | FunctionKind::Efx(_))
                    || matches!(kind, FunctionKind::Collection(_))
            };
            all.map(|it| it.kind.clone()).filter(is_wanted).collect::<Vec<_>>()
        });
        assert!(kinds.len() >= 3);
        for kind in kinds {
            let of = mem::discriminant(&kind);
            let function = screen.session.read_with(cx, |session, _| Function {
                kind,
                ..session.now().show.functions[&CIRCLE].clone()
            });
            apply(screen, vec![Command::PutFunction(CIRCLE, function)], cx);
            screen.wait(cx, |session| {
                mem::discriminant(&session.now().show.functions[&CIRCLE].kind) == of
            });
            draw(screen, cx);
            screen.click(on(1, 0), cx);
            draw(screen, cx);
            let name = cx.update_window(screen.window, |_, window, cx| {
                window.render_frame(cx);
                window.find("name").bounds()
            });
            let width = name.unwrap().size.width;
            assert!(width > px(160.0), "the name has {width}");
        }
    });
}

fn show_edit_item() {
    show_edit_narrow();
    show_edit_menu("story-show-edit-menu", false);
    show_edit_menu("story-show-edit-menu-closed", true);
    show_edit_double_click("story-show-double", false);
    show_edit_double_click("story-show-double-live", true);
    show_reveal_edited("story-show-reveal", false);
    show_reveal_edited("story-show-reveal-live", true);
    on_timeline("story-show-edit", |screen, cx| {
        assert!(!is_there(screen, "name", cx));
        add_late(screen, 110_000, cx);
        screen.click(on(0, 0), cx);
        is_there(screen, on(1, 1), cx);
        let is_shown = is_there(screen, on(1, 1), cx);
        let (item, name) = (screen.center(on(0, 0), cx), screen.center("name", cx));
        if cx.update(|cx| skin(cx)) == Skin::Modern {
            assert!(is_shown && name.y > item.y, "below the timeline, which stays as wide");
        } else {
            assert!(!is_shown, "that is behind the editor");
            assert!(name.x > item.x && name.y < item.y, "beside the timeline, not below it");
        }
        type_into(screen, "name", "Slow steps", cx);
        screen.press(&["enter"], cx);
        screen.wait(cx, |session| session.now().show.functions[&STEPS].name == "Slow steps");
        point_at(screen, 1, 55_000, cx);
        assert!(!is_there(screen, "name", cx), "a click beside the items closes it");
        is_there(screen, on(1, 1), cx);
        assert!(is_there(screen, on(1, 1), cx), "the timeline is drawn where the editor was");
        // The ruler does not close it below the pointer, or the timeline would scroll away.
        screen.click(on(0, 0), cx);
        let ruler = screen.center("show-ruler", cx);
        let button = MouseButton::Left;
        mouse(screen, MouseDownEvent { button, position: ruler, ..Default::default() }, cx);
        assert!(is_there(screen, "name", cx));
        let_go(screen, ruler, cx);
        assert!(!is_there(screen, "name", cx));
        // The keys of the scene editor work here, too. Before the first fixture is a list of them all.
        let scene = screen.session.read_with(cx, |session, _| {
            let functions = &session.now().show.functions;
            let kind = functions[&PALETTES].kind.clone();
            Function { kind, ..functions[&STEPS].clone() }
        });
        apply(screen, vec![Command::PutFunction(STEPS, scene)], cx);
        screen.wait(cx, |session| session.now().show.functions[&STEPS].scene().is_some());
        screen.click(on(0, 0), cx);
        screen.click("fixture-tabs", cx);
        let first = ("fixture-tab", DIMMERS.0 as usize);
        assert!(is_there(screen, first, cx));
        screen.press(&["alt-left"], cx);
        assert!(!is_there(screen, first, cx));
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
        let x = at(screen, 0, 15_000, cx).x;
        cx.update_window(screen.window, |_, window, cx| {
            let ruler = gpui_kit::point(x, window.find("show-ruler").bounds().center().y);
            window.drag(ruler, ruler, cx);
        })
        .unwrap();
        assert_eq!(says(screen, "show-time", cx), "00:00:15.00");
        // At the edge, the timeline scrolls with it, and Escape takes both back.
        let (_, right, _) = edges(screen, cx);
        let item = at(screen, 1, 30_000, cx);
        hold(screen, item, right, cx);
        assert!(says(screen, "show-time", cx).as_str() > "00:01:30");
        screen.press(&["escape"], cx);
        let_go(screen, right, cx);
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
