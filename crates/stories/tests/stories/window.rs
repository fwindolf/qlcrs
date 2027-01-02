//! Stories through the real window, with clicks and keys, and a real engine behind its socket.

mod console;
mod desk;
mod devices;
mod fixtures;
mod folders;
mod monitor;
mod project;
mod scenes;
mod shows;

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::panic::RefUnwindSafe;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AppContext, ElementId, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, Point, ScrollDelta, ScrollEvent, SharedString, TestAppContext, VisualTestContext,
    bounds, point, px, run_test, size,
};
use qlcrs_api::Request;
use qlcrs_core::{
    Alias, Audio, BeatSource, Beats, Bpm, Capability, ChannelDef, ChannelGroup, ChannelsGroup,
    ChannelsGroupId, Chaser, Colour, Command, DefKey, Drives, FOREVER, Fixture, FixtureDef,
    FixtureGroup, FixtureId, FixtureMode, Function, FunctionId, FunctionKind, GenericMode,
    GroupHead, GroupId, GroupInput, LiveAction, Merge, Modifier, NewFixtures, PatternRef, Scene,
    Script, SelectionGroup, Show, Shows, Timeline, Timing, Video, VideoView,
};
use qlcrs_ui::arguments::parse;
use qlcrs_ui::session::{ControlUsed, ListLosses, Session, Status};
use qlcrs_ui::settings::Skin;
use qlcrs_ui::testing::{Screen, open_as, own_library, project, send};
use qlcrs_ui::theme::skin;

use console::{center, click_by_hand, pull};

use crate::{Test, media, tests};

pub fn tests() -> Vec<Test> {
    let mut all = tests![
        open_project,
        open_reports_problems,
        save_project,
        save_project_as,
        unknown_content_survives,
        unsaved_mark,
        new_project,
        ask_before_losing_changes,
        no_exit_in_operate,
        undo_redo but "not every kind of content can be edited in the window yet",
        operate_mode,
        design_mode_asks,
        startup_function_runs,
        stop_all,
        stop_all_fading,
        blackout,
        grand_master,
        grand_master_hidden,
        grand_master_inverted,
        switch_areas,
        functions_by_type,
        search_functions,
        search_functions_by_effect,
        new_function,
        edit_function_from_list,
        rename_function,
        clone_functions,
        delete_functions,
        select_several_functions,
        choose_startup_function,
        see_running_functions,
        scene_add_fixtures,
        scene_remove_fixtures,
        scene_tick_channel,
        scene_untick_channel,
        scene_channel_for_same_type,
        scene_value_for_same_type,
        scene_value_for_all_fixtures,
        scene_selection_groups,
        scene_hide_unused_channels,
        scene_tick_all,
        scene_keeps_empty_fixtures,
        scene_fader,
        scene_type_value,
        scene_all_channels_view,
        scene_copy_paste,
        scene_copy_to_all,
        scene_several_fixtures,
        scene_channel_groups,
        scene_channel_group_fader,
        scene_name,
        scene_live,
        scene_blind,
        scene_light_heads,
        scene_pick_capability,
        scene_colour_tool,
        scene_fade_times,
        clone_sequence,
        delete_sequence_with_scene,
        test_function,
        fixtures_by_universe,
        add_fixture,
        find_fixture_type,
        add_several_fixtures,
        add_generic_dimmer,
        export_fixtures,
        import_fixtures,
        add_generic_rgb,
        first_free_address,
        address_in_use,
        add_rgb_panel,
        rgb_panel_across_universes,
        edit_fixture,
        change_fixture_type,
        search_fixtures but "not by channel",
        fixture_details,
        totals_of_selection,
        delete_fixtures,
        channel_does_not_fade,
        channel_forced_htp_ltp,
        channel_options_for_type,
        channel_modifier,
        remove_channel_modifier,
        edit_modifier,
        add_fixture_group,
        add_to_fixture_group,
        remove_from_fixture_group,
        delete_fixture_group,
        rename_fixture_group,
        fixture_group_size,
        arrange_heads,
        fill_row_or_column,
        add_channel_group,
        channel_group_same_type,
        channel_group_input,
        order_channel_groups,
        delete_channel_group,
        start_with_project,
        start_operating,
        start_kiosk,
        kiosk_close_button,
    ];
    all.extend(console::tests());
    all.extend(desk::tests());
    all.extend(monitor::tests());
    all.extend(scenes::tests());
    all.extend(shows::tests());
    all.extend(devices::tests());
    all.extend(project::tests());
    all.extend(fixtures::tests());
    all.extend(folders::tests());
    all
}

/// "Warm" in the test project, which the list hides. "Loop" is a chaser that starts it.
const WARM: FunctionId = FunctionId(3);
/// A scene with [`FRONT`] and [`DIMMERS`].
pub const PALETTES: FunctionId = FunctionId(23);
/// A scene without fixtures. Only tests that add it have it.
const BLANK: FunctionId = FunctionId(60);
pub const LOOP: FunctionId = FunctionId(6);
/// What the user knows as Ctrl.
pub const CTRL: Modifiers = Modifiers {
    control: !cfg!(target_os = "macos"),
    platform: cfg!(target_os = "macos"),
    alt: false,
    shift: false,
    function: false,
};
pub const EFFECT: FunctionId = FunctionId(11);
pub const SEQUENCE: FunctionId = FunctionId(9);
/// The hidden scene of [`SEQUENCE`].
const BOUND: FunctionId = FunctionId(10);
/// Has [`LOOP`] as a member. Only tests that add it have it.
const COLLECTION: FunctionId = FunctionId(61);
const FRONT: FixtureId = FixtureId(0);
pub const DIMMERS: FixtureId = FixtureId(1);
/// Of the same type and mode as [`FRONT`]. Only tests that add it have it.
const TWIN: FixtureId = FixtureId(50);
const REDS: ChannelsGroupId = ChannelsGroupId(0);

/// Opens the test project in a window. The name keeps the engines of the tests apart.
pub fn in_window(name: &str, story: impl Fn(&Screen, &mut TestAppContext) + RefUnwindSafe) {
    started_with(&[], name, story);
}

/// The same with an engine that finds its programs for devices like this.
pub fn in_window_with(
    find: fn(&str) -> Option<PathBuf>,
    name: &str,
    story: impl Fn(&Screen, &mut TestAppContext) + RefUnwindSafe,
) {
    run_window(&[], name, find, story);
}

/// The same after a start with this in front of the project on the command line.
fn started_with(
    arguments: &[&str],
    name: &str,
    story: impl Fn(&Screen, &mut TestAppContext) + RefUnwindSafe,
) {
    run_window(arguments, name, |_| None, story);
}

fn run_window(
    arguments: &[&str],
    name: &str,
    find: fn(&str) -> Option<PathBuf>,
    story: impl Fn(&Screen, &mut TestAppContext) + RefUnwindSafe,
) {
    // What the macro for GPUI tests does, which only makes tests for the harness of Rust.
    run_test(
        1,
        &[],
        0,
        &mut |dispatcher, _| {
            let mut cx = TestAppContext::build(dispatcher.clone(), None);
            let options =
                parse(arguments.iter().map(Into::into).chain([project().into()])).unwrap();
            let (screen, _) = open_as(name, find, &options, &mut cx);
            story(&screen, &mut cx);
            drop(screen);
            cx.run_until_parked();
            cx.update(|cx| {
                cx.background_executor().forbid_parking();
                cx.quit();
            });
            cx.run_until_parked();
            drop(cx);
            dispatcher.drain_tasks();
        },
        None,
    );
}

pub fn row(id: FunctionId) -> (&'static str, usize) {
    ("function", id.0 as usize)
}

/// To the first functions, when the editor leaves the list little room.
pub fn scroll_up_from(screen: &Screen, id: FunctionId, cx: &mut TestAppContext) {
    let position = screen.center(row(id), cx);
    let delta = ScrollDelta::Pixels(point(px(0.0), px(5000.0)));
    send(
        screen,
        ScrollEvent {
            position,
            delta,
            modifiers: Modifiers::none(),
            touch_phase: Default::default(),
            source: Default::default(),
        },
        cx,
    );
}

pub fn click_with(screen: &Screen, id: String, modifiers: Modifiers, cx: &mut TestAppContext) {
    let at = center(screen, SharedString::from(id), cx);
    click_by_hand(screen, at, modifiers, cx);
}

pub fn is_there(screen: &Screen, id: impl Into<ElementId>, cx: &mut TestAppContext) -> bool {
    cx.run_until_parked();
    let id = id.into();
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.try_find(id).is_some()
    })
    .unwrap()
}

/// Waits for something that is only drawn once the engine has answered a question.
pub fn until_there(screen: &Screen, id: impl Into<ElementId>, cx: &mut TestAppContext) {
    let id = id.into();
    let until = Instant::now() + Duration::from_secs(20);
    while !is_there(screen, id.clone(), cx) {
        assert!(Instant::now() < until, "{id:?} does not appear");
        thread::sleep(Duration::from_millis(5));
    }
}

/// Switches the scene editor to "General" (0) or "All fixtures" (1).
fn view(screen: &Screen, tab: usize, cx: &mut TestAppContext) {
    // The modern look has tiles before them.
    let tab = tab + usize::from(cx.update(|cx| skin(cx)) == Skin::Modern);
    turn_to(screen, "scene-views", tab, cx);
}

pub fn turn_to(screen: &Screen, tabs: &'static str, tab: usize, cx: &mut TestAppContext) {
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.within(tabs).click(tab, cx);
    })
    .unwrap();
}

pub fn apply(screen: &Screen, commands: Vec<Command>, cx: &mut TestAppContext) {
    screen.session.update(cx, |session, cx| session.edit("Prepare".into(), commands, cx));
}

fn add_blank(screen: &Screen, cx: &mut TestAppContext) {
    let show = screen.session.read_with(cx, |session, _| session.now().show.clone());
    let kind = FunctionKind::Scene(Scene::default());
    let blank = Function { name: "Blank".into(), kind, ..show.functions[&PALETTES].clone() };
    apply(screen, vec![Command::PutFunction(BLANK, blank)], cx);
    screen.wait(cx, |session| session.now().show.functions.contains_key(&BLANK));
}

fn add_collection(screen: &Screen, cx: &mut TestAppContext) {
    let show = screen.session.read_with(cx, |session, _| session.now().show.clone());
    let kind = FunctionKind::Collection(vec![LOOP, EFFECT]);
    let collection = Function { name: "Both".into(), kind, ..show.functions[&LOOP].clone() };
    apply(screen, vec![Command::PutFunction(COLLECTION, collection)], cx);
    screen.wait(cx, |session| session.now().show.functions.contains_key(&COLLECTION));
}

fn act(screen: &Screen, action: LiveAction, cx: &mut TestAppContext) {
    screen.session.update(cx, |session, cx| session.act(action, cx));
}

/// The part of a control for a channel of a scene.
fn channel(what: &str, (fixture, channel): (FixtureId, u16)) -> String {
    format!("{what}-{}-{channel}", fixture.0)
}

/// What the scene [`PALETTES`] sets a channel to.
fn value(session: &Session, (fixture, channel): (FixtureId, u16)) -> Option<u8> {
    let scene = session.now().show.functions[&PALETTES].scene()?;
    scene.values.get(&fixture)?.get(&channel).copied()
}

/// Opens the test scene in its editor, with [`TWIN`] in it.
fn in_editor(name: &str, story: fn(&Screen, &mut TestAppContext)) {
    // The name of the engine has to be known before the window opens.
    let prepare = move |screen: &Screen, cx: &mut TestAppContext| {
        let show = screen.session.read_with(cx, |session, _| session.now().show.clone());
        let mut twin = show.fixtures[&FRONT].clone();
        twin.address = 200;
        let mut palettes = show.functions[&PALETTES].clone();
        if let FunctionKind::Scene(scene) = &mut palettes.kind {
            scene.values.entry(TWIN).or_default();
        }
        let commands =
            vec![Command::PutFixture(TWIN, twin), Command::PutFunction(PALETTES, palettes)];
        apply(screen, commands, cx);
        screen.wait(cx, |session| session.now().show.fixtures.contains_key(&TWIN));
        screen.click(row(PALETTES), cx);
        story(screen, cx);
    };
    in_window(name, prepare);
}

/// Which of the two functions the list shows.
fn listed(screen: &Screen, cx: &mut TestAppContext) -> [bool; 2] {
    cx.run_until_parked();
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        [PALETTES, LOOP].map(|id| window.try_find(row(id)).is_some())
    })
    .unwrap()
}

fn open_project() {
    in_window("story-open", |screen, cx| {
        screen.session.read_with(cx, |session, _| {
            let show = &session.now().show;
            let counts = [show.fixtures.len(), show.groups.len(), show.universes.len()];
            // The file has a fourth fixture on an address that is taken.
            assert_eq!(counts, [3, 1, 2]);
            assert_eq!(show.functions[&WARM].name, "Warm");
            assert!(!show.console.is_empty());
        });
        assert_eq!(listed(screen, cx), [true, true]);
    });
}

fn open_reports_problems() {
    in_window("story-problems", |screen, cx| {
        let details = |cx: &mut TestAppContext| {
            cx.update_window(screen.window, |_, window, cx| {
                window.render_frame(cx);
                window.try_find("notice-details").is_some_and(|details| details.visible())
            })
            .unwrap()
        };
        assert!(!details(cx));
        screen.click("details", cx);
        assert!(details(cx));
        let listed = screen
            .session
            .read_with(cx, |session, _| session.losses.as_ref().unwrap().parts().join("\n"));
        // A fixture without a place and a kind of function that does not exist yet.
        for missing in ["On top", "Function/Hologram"] {
            assert!(listed.contains(missing), "{missing} is not in:\n{listed}");
        }
    });
}

fn undo_redo() {
    in_window("story-undo", |screen, cx| {
        let is_there = |session: &Session| session.now().show.functions.contains_key(&EFFECT);
        screen.session.update(cx, |session, cx| {
            let commands = vec![Command::RemoveFunction(EFFECT)];
            session.edit("Remove".into(), commands, cx);
        });
        screen.wait(cx, |session| !is_there(session));
        screen.press(&["main-z"], cx);
        screen.wait(cx, is_there);
        screen.press(&["main-shift-z"], cx);
        screen.wait(cx, |session| !is_there(session));
    });
}

fn stop_all() {
    in_window("story-stop", |screen, cx| {
        let start = |cx: &mut TestAppContext| {
            act(screen, LiveAction::Start(LOOP), cx);
            screen.wait(cx, |session| session.is_active(LOOP) && session.is_active(WARM));
        };
        start(cx);
        screen.click("stop-all", cx);
        screen.wait(cx, |session| session.now().live.active.is_empty());
        start(cx);
        screen.press(&["main-shift-escape"], cx);
        screen.wait(cx, |session| session.now().live.active.is_empty());
    });
}

fn blackout() {
    in_window("story-blackout", |screen, cx| {
        for on in [true, false] {
            screen.click("blackout", cx);
            screen.wait(cx, |session| session.now().live.blackout == on);
        }
    });
}

/// Opens the settings of the grand master, changes them and takes them.
fn set_master(screen: &Screen, change: impl Fn(&mut TestAppContext), cx: &mut TestAppContext) {
    screen.click("settings", cx);
    turn_to(screen, "settings-tabs", 3, cx);
    change(cx);
    screen.click("take", cx);
}

/// Pulls its handle from one height to another.
fn pull_master(screen: &Screen, from: f32, to: f32, cx: &mut TestAppContext) {
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        let track = window.find("grand-master").bounds();
        let at = |part| point(track.center().x, track.bottom() - track.size.height * part);
        window.drag(at(from), at(to), cx);
    })
    .unwrap();
}

fn grand_master() {
    in_window("story-master", |screen, cx| {
        screen.click("Virtual Console", cx);
        pull_master(screen, 0.99, 0.5, cx);
        // The middle, give or take the height of the handle.
        screen.wait(cx, |session| (110..=145).contains(&session.now().live.grand_master));
        // The other pages say that it dims.
        screen.click("Functions", cx);
        screen.click("dimmed", cx);
        assert!(is_there(screen, "grand-master", cx));
    });
}

fn grand_master_hidden() {
    in_window("story-master-hidden", |screen, cx| {
        screen.click("Virtual Console", cx);
        pull_master(screen, 0.99, 0.5, cx);
        screen.wait(cx, |session| session.now().live.grand_master < 200);
        screen.settle(cx);
        let value = screen.session.read_with(cx, |session, _| session.now().live.grand_master);
        set_master(screen, |cx| screen.click("master-shown", cx), cx);
        screen.wait(cx, |session| session.now().show.grand_master.hidden);
        screen.session.read_with(cx, |session, _| {
            assert_eq!(session.now().live.grand_master, value);
        });
        // It goes once it does nothing, or nobody could end that.
        assert!(is_there(screen, "grand-master", cx));
        act(screen, LiveAction::GrandMaster(255), cx);
        screen.wait(cx, |session| session.now().live.grand_master == 255);
        assert!(!is_there(screen, "grand-master", cx));
    });
}

fn grand_master_inverted() {
    in_window("story-master-inverted", |screen, cx| {
        screen.click("Virtual Console", cx);
        set_master(screen, |cx| screen.click("Inverted", cx), cx);
        screen.wait(cx, |session| session.now().show.grand_master.inverted);
        // It was at 100%, which is at the bottom now.
        pull_master(screen, 0.01, 0.75, cx);
        screen.wait(cx, |session| (40..=90).contains(&session.now().live.grand_master));
    });
}

fn search_functions() {
    in_window("story-search", |screen, cx| {
        screen.click("search", cx);
        cx.update_window(screen.window, |_, window, cx| window.input("palet", cx)).unwrap();
        assert_eq!(listed(screen, cx), [true, false]);
    });
}

/// Makes a colour lamp of the front light, with the dimmer as its last channel. Without the library
/// it has only dimmers.
fn colour_the_front(screen: &Screen, cx: &mut TestAppContext) {
    let show = screen.session.read_with(cx, |session, _| session.now().show.clone());
    let mut def = (*show.definitions[&show.fixtures[&FRONT].def]).clone();
    let colours = [Colour::Red, Colour::Green, Colour::Blue, Colour::White];
    for (channel, colour) in def.channels.iter_mut().zip(colours) {
        channel.name = format!("{colour:?}");
        channel.colour = Some(colour);
    }
    apply(screen, vec![Command::PutDefinition(def.into())], cx);
    screen.wait(cx, |session| {
        session.now().show.channel(FRONT, 0).is_some_and(|channel| channel.colour.is_some())
    });
}

fn search_functions_by_effect() {
    in_window("story-search-effect", |screen, cx| {
        colour_the_front(screen, cx);
        let show = screen.session.read_with(cx, |session, _| session.now().show.clone());
        let mut blank = show.functions[&PALETTES].clone();
        blank.name = "Blank".into();
        blank.kind = FunctionKind::Scene(Scene::default());
        let mut effect = show.functions[&EFFECT].clone();
        let FunctionKind::Efx(efx) = &mut effect.kind else { panic!() };
        efx.fixtures[0].drives = Drives::Position;
        efx.fixtures[1].drives = Drives::Colour;
        let commands =
            vec![Command::PutFunction(EFFECT, effect), Command::PutFunction(BLANK, blank)];
        apply(screen, commands, cx);
        screen.wait(cx, |session| session.now().show.functions.contains_key(&BLANK));
        let shown = |cx: &mut TestAppContext| {
            [PALETTES, LOOP, EFFECT, BLANK].map(|id| is_there(screen, row(id), cx))
        };
        // The chaser changes colours through its scene.
        for (search, wanted) in [
            ("#col", [true, true, true, false]),
            ("#POS", [false, false, true, false]),
            ("#col pal", [true, false, false, false]),
            ("#col blank", [false; 4]),
        ] {
            screen.click("search", cx);
            screen.press(&["main-a"], cx);
            screen.write(search, cx);
            assert_eq!(shown(cx), wanted, "{search}");
        }

        // Only a name opens folders. Without one, they stay as somebody left them.
        let search = |text: &str, cx: &mut TestAppContext| {
            screen.click("search", cx);
            screen.press(&["main-a"], cx);
            screen.write(text, cx);
            is_there(screen, row(PALETTES), cx)
        };
        assert!(search("#col", cx));
        screen.click(folders::folder("Scene"), cx);
        assert!(!is_there(screen, row(PALETTES), cx));
        assert!(search("#col pal", cx));
        assert!(!search("#Col", cx));
        assert!(is_there(screen, folders::folder("Scene"), cx));
        screen.click(folders::folder("Scene"), cx);
        assert!(is_there(screen, row(PALETTES), cx));
    });
}

fn see_running_functions() {
    in_window("story-running", |screen, cx| {
        add_collection(screen, cx);
        let marked = |cx: &mut TestAppContext| {
            cx.update_window(screen.window, |_, window, cx| {
                window.render_frame(cx);
                [PALETTES, LOOP].map(|id| window.find(row(id)).checked())
            })
            .unwrap()
        };
        assert_eq!(marked(cx), [Some(false), Some(false)]);
        act(screen, LiveAction::Start(COLLECTION), cx);
        screen.wait(cx, |session| session.is_active(LOOP));
        assert_eq!(marked(cx), [Some(false), Some(true)], "also what the collection started");
    });
}

/// The show counts as saved a little earlier than the answer comes, which tells what was lost.
pub fn until_saved(screen: &Screen, cx: &mut TestAppContext) {
    screen.wait(cx, |session| !session.has_unsaved() && !session.is_saving());
}

/// Saves the project there, and waits for it.
fn save_as(screen: &Screen, path: &Path, cx: &mut TestAppContext) {
    screen.click("save-as", cx);
    cx.run_until_parked();
    let path = path.to_owned();
    cx.simulate_new_path_selection(move |_| Some(path));
    until_saved(screen, cx);
}

/// Opens a project in the same window.
fn open_file(screen: &Screen, path: &Path, cx: &mut TestAppContext) {
    let (chosen, folder) = (path.to_owned(), path.parent().unwrap().to_owned());
    screen.click("open", cx);
    cx.run_until_parked();
    cx.simulate_path_prompt_response(move |_| Some(vec![chosen]));
    screen.wait(cx, move |session| {
        session.now().folder.as_ref() == Some(&folder) && !session.now().show.console.is_empty()
    });
}

/// Saves what was changed as a new project in a folder of its own, and gives its path and content.
fn save_new(name: &str, screen: &Screen, cx: &mut TestAppContext) -> (PathBuf, String) {
    let folder = std::env::temp_dir().join(format!("qlcrs-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("Show.qxw");
    screen.wait(cx, |session| session.has_unsaved());
    save_as(screen, &path, cx);
    let saved = std::fs::read_to_string(&path).unwrap();
    (path, saved)
}

/// What the test project has and QLCrs does not know is still there after an edit, as it was.
fn unknown_content_survives() {
    in_window("story-unknown", |screen, cx| {
        apply(screen, vec![Command::RemoveFunction(EFFECT)], cx);
        let (path, saved) = save_new("unknown", screen, cx);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
        assert!(!saved.contains("Sweep"), "the edit is saved");
        for kept in
            [r#"Type="Hologram" Name="Rainbow""#, r#"<FixtureVal ID="77">0,255"#, "<Hologram "]
        {
            assert!(saved.contains(kept), "{kept} is gone");
        }
    });
}

/// Ctrl+S writes into the file that was opened, and nobody is asked anything.
fn save_project() {
    in_window("story-save-project", |screen, cx| {
        let folder = std::env::temp_dir().join(format!("qlcrs-into-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("Show.qxw");
        std::fs::copy(project(), &path).unwrap();
        open_file(screen, &path, cx);
        for id in [EFFECT, LOOP] {
            apply(screen, vec![Command::RemoveFunction(id)], cx);
            screen.wait(cx, |session| session.has_unsaved());
            screen.press(&["main-s"], cx);
            until_saved(screen, cx);
        }
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(!saved.contains("Sweep"), "{saved}");
        // Only the first time, what QLC+ saved is kept beside it.
        let kept = std::fs::read(folder.join("Show before QLCrs.qxw")).unwrap();
        assert_eq!(kept, std::fs::read(project()).unwrap());
        assert!(!folder.join("Show before QLCrs 2.qxw").exists());

        // What another program saved meanwhile stays, and the edits can go elsewhere.
        std::fs::write(&path, "from QLC+").unwrap();
        apply(screen, vec![Command::SetStartup(None)], cx);
        screen.wait(cx, |session| session.has_unsaved());
        screen.press(&["main-s"], cx);
        screen.wait(cx, |session| session.tells_not_saved());
        screen.click("save-elsewhere", cx);
        cx.run_until_parked();
        let other = folder.join("Other.qxw");
        let chosen = other.clone();
        cx.simulate_new_path_selection(move |_| Some(chosen));
        until_saved(screen, cx);
        assert!(other.exists() && !is_there(screen, "save-elsewhere", cx));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "from QLC+");
        std::fs::remove_dir_all(folder).unwrap();
    });
}

fn save_project_as() {
    in_window("story-save-as", |screen, cx| {
        let bpm = Bpm::from_thousandths(127_500).unwrap();
        let beats = Beats { source: BeatSource::Internal, bpm };
        apply(screen, vec![Command::RemoveFunction(EFFECT), Command::SetBeats(beats)], cx);
        let (path, saved) = save_new("save", screen, cx);
        assert!(saved.contains("Palettes") && !saved.contains("Sweep"));
        // Only a new name tells what QLC+ forgets.
        let told = |cx: &mut TestAppContext| {
            screen.session.read_with(cx, |session, _| session.forgotten.join("\n"))
        };
        assert_eq!(told(cx), "exact tempo of the show");
        assert!(is_there(screen, "forgotten-list", cx), "it is told without a click");

        // Now it is a file of its own, which is replaced without a question.
        apply(screen, vec![Command::SetStartup(Some(LOOP))], cx);
        screen.wait(cx, |session| session.has_unsaved());
        screen.press(&["main-s"], cx);
        until_saved(screen, cx);
        assert_eq!(told(cx), "");
        assert!(std::fs::read_to_string(&path).unwrap().contains("Autostart=\"6\""));
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    });
}

fn unsaved_mark() {
    in_window("story-unsaved", |screen, cx| {
        assert!(!is_there(screen, "unsaved", cx));
        apply(screen, vec![Command::RemoveFunction(EFFECT)], cx);
        screen.wait(cx, |session| session.has_unsaved());
        assert!(is_there(screen, "unsaved", cx));
    });
}

fn ask_before_losing_changes() {
    in_window("story-ask", |screen, cx| {
        apply(screen, vec![Command::RemoveFunction(EFFECT)], cx);
        screen.wait(cx, |session| session.has_unsaved());
        screen.click("open", cx);
        cx.run_until_parked();
        screen.click("Cancel", cx);
        cx.run_until_parked();
        assert!(!VisualTestContext::from_window(screen.window, cx).simulate_close());
        cx.run_until_parked();
        screen.click("Cancel", cx);
        cx.run_until_parked();
        screen.session.read_with(cx, |session, _| {
            assert!(session.has_unsaved() && !session.is_opening());
        });
    });
}

fn new_project() {
    in_window("story-new-project", |screen, cx| {
        act(screen, LiveAction::Start(LOOP), cx);
        screen.wait(cx, |session| session.is_active(LOOP));
        screen.press(&["main-n"], cx);
        screen.wait(cx, |session| {
            let now = session.now();
            let show = &now.show;
            let is_empty = show.fixtures.is_empty() && show.console.is_empty();
            is_empty
                && show.functions.is_empty()
                && now.live.active.is_empty()
                && now.project.is_none()
        });
        // What was wrong in the other one is not wrong here.
        assert!(!is_there(screen, "details", cx));
        let can_add = ["new-scene", "new-item"].into_iter().any(|id| is_there(screen, id, cx));
        assert!(can_add, "there is something to work on");
        screen.press(&["main-1"], cx);
        screen.wait(cx, |session| session.now().show.functions.len() == 1 && session.has_unsaved());
        // It is asked for before the next one.
        screen.click("new", cx);
        cx.run_until_parked();
        screen.click("Don't save", cx);
        screen.wait(cx, |session| session.now().show.functions.is_empty());
    });
}

fn no_exit_in_operate() {
    in_window("story-exit", |screen, cx| {
        screen.press(&["main-f12"], cx);
        // Also without a function, because a fader may light the stage.
        screen.wait(cx, |session| session.now().live.operating);
        for id in ["new", "open"] {
            screen.click(id, cx);
            cx.run_until_parked();
            assert!(!cx.did_prompt_for_paths());
        }
        assert!(!VisualTestContext::from_window(screen.window, cx).simulate_close());
        cx.run_until_parked();
        screen.click("Cancel", cx);
        cx.run_until_parked();
        screen.session.read_with(cx, |session, _| {
            assert!(session.now().live.operating && session.status == Status::Connected);
            assert!(!session.now().show.functions.is_empty());
        });
    });
}

fn operate_mode() {
    in_window("story-operate", |screen, cx| {
        screen.press(&["main-f12"], cx);
        screen.wait(cx, |session| session.now().live.operating);
        screen.click("mode", cx);
        screen.wait(cx, |session| !session.now().live.operating);
        assert!(!is_there(screen, "Stop and design", cx), "nothing runs, so nothing is asked");
    });
}

fn design_mode_asks() {
    in_window("story-design", |screen, cx| {
        screen.click("mode", cx);
        screen.wait(cx, |session| session.now().live.operating);
        act(screen, LiveAction::Start(LOOP), cx);
        screen.wait(cx, |session| session.is_active(LOOP));
        for (answer, operating) in [("Cancel", true), ("Stop and design", false)] {
            screen.click("mode", cx);
            cx.run_until_parked();
            screen.click(answer, cx);
            screen.wait(cx, |session| session.now().live.operating == operating);
            screen.wait(cx, |session| session.now().live.active.is_empty() != operating);
        }
    });
}

fn startup_function_runs() {
    in_window("story-startup-runs", |screen, cx| {
        apply(screen, vec![Command::SetStartup(Some(LOOP))], cx);
        screen.wait(cx, |session| session.now().show.startup == Some(LOOP));
        screen.click("mode", cx);
        screen.wait(cx, |session| session.is_active(LOOP));
    });
}

fn stop_all_fading() {
    in_window("story-fade-stop", |screen, cx| {
        act(screen, LiveAction::Start(LOOP), cx);
        screen.wait(cx, |session| session.is_active(LOOP));
        screen.click("stop-fading", cx);
        for key in ["down", "enter"] {
            screen.press(&[key], cx);
        }
        screen.wait(cx, |session| session.now().live.active.is_empty());
    });
}

fn switch_areas() {
    in_window("story-areas", |screen, cx| {
        let areas: [(&str, ElementId); 5] = [
            ("Fixtures", SharedString::from("fixture 1").into()),
            ("Functions", "search".into()),
            ("Shows", "new-show".into()),
            ("Virtual Console", "console".into()),
            ("Simple Desk", "desk-reset".into()),
        ];
        for (area, part) in areas {
            screen.click(area, cx);
            assert!(is_there(screen, part, cx), "{area}");
        }
    });
}

fn functions_by_type() {
    in_window("story-types", |screen, cx| {
        add_collection(screen, cx);
        add_blank(screen, cx);
        let (timeline, script, audio, video) =
            (FunctionId(62), FunctionId(63), FunctionId(64), FunctionId(65));
        let sound =
            Audio { file: "a.ogg".into(), device: String::new(), volume: 100, loops: false };
        let picture = Video { source: "a.mp4".into(), loops: false, view: VideoView::default() };
        let others = [
            (timeline, FunctionKind::Timeline(Timeline::default())),
            (script, FunctionKind::Script(Script::default())),
            (audio, FunctionKind::Audio(sound)),
            (video, FunctionKind::Video(picture)),
        ];
        // With the name of the collection, so that a search leaves few enough rows to see all of them.
        let both = screen
            .session
            .read_with(cx, |session, _| session.now().show.functions[&COLLECTION].clone());
        let put = |(id, kind)| Command::PutFunction(id, Function { kind, ..both.clone() });
        apply(screen, others.map(put).into(), cx);
        screen.wait(cx, |session| session.now().show.functions.contains_key(&video));
        cx.run_until_parked();
        // The types are in alphabetical order, as in QLC+.
        assert!(is_in_order(screen, [LOOP, COLLECTION, EFFECT, BLANK, PALETTES, SEQUENCE], cx));
        assert!(!is_there(screen, row(WARM), cx), "what belongs to a sequence is hidden");
        screen.click("search", cx);
        cx.update_window(screen.window, |_, window, cx| window.input("both", cx)).unwrap();
        assert!(is_in_order(screen, [audio, COLLECTION, script, timeline, video], cx));
    });
}

/// Whether the rows of these functions are below each other.
fn is_in_order<const N: usize>(
    screen: &Screen,
    ids: [FunctionId; N],
    cx: &mut TestAppContext,
) -> bool {
    let tops = cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        ids.map(|id| window.find(row(id)).bounds().top())
    });
    tops.unwrap().is_sorted()
}

fn new_function() {
    in_window_with(media::player, "story-new", |screen, cx| {
        let count = |session: &Session| {
            session.now().show.functions.values().filter(|function| !function.hidden).count()
        };
        let mut before = screen.session.read_with(cx, |session, _| count(session));
        let buttons = [
            "new-scene",
            "new-chaser",
            "new-sequence",
            "new-efx",
            "new-collection",
            "new-matrix",
            "new-script",
        ];
        for (button, key) in buttons.into_iter().zip(["1", "2", "3", "4", "5", "6", "7"]) {
            screen.click(button, cx);
            screen.wait(cx, |session| count(session) == before + 1);
            assert!(is_there(screen, "name", cx), "{button}");
            screen.press(&[&format!("main-{key}")], cx);
            screen.wait(cx, |session| count(session) == before + 2);
            before += 2;
        }
        // These come from files.
        for (button, key, file) in [("new-audio", "8", "/a.ogg"), ("new-video", "9", "/a.mp4")] {
            screen.click(button, cx);
            cx.simulate_path_prompt_response(move |_| Some(vec![file.into()]));
            screen.wait(cx, |session| count(session) == before + 1);
            assert!(is_there(screen, "media-file", cx), "{button}");
            screen.press(&[&format!("main-{key}")], cx);
            cx.simulate_path_prompt_response(move |_| Some(vec![file.into()]));
            screen.wait(cx, |session| count(session) == before + 2);
            before += 2;
        }
        // As in QLC+, a matrix starts with a pattern from the library.
        let stripes = PatternRef::Script("Stripes".into());
        let draws = |function: &Function| matches!(&function.kind, FunctionKind::Matrix(matrix) if matrix.pattern == stripes);
        screen.session.read_with(cx, |session, _| {
            let functions = session.now().show.functions.values();
            assert_eq!(functions.filter(|function| draws(function)).count(), 2);
        });
    });
}

fn edit_function_from_list() {
    in_window("story-edit", |screen, cx| {
        screen.click(row(PALETTES), cx);
        assert!(is_there(screen, SharedString::from(channel("fader", (FRONT, 0))), cx));
        assert!(!screen.session.read_with(cx, |session, _| session.is_active(PALETTES)));
        scroll_up_from(screen, PALETTES, cx);
        screen.click(row(LOOP), cx);
        screen.click("test", cx);
        screen.wait(cx, |session| session.is_active(LOOP));
        screen.click("stop-test", cx);
        screen.wait(cx, |session| !session.is_active(LOOP));
    });
}

fn rename_function() {
    in_window("story-rename", |screen, cx| {
        screen.click(row(LOOP), cx);
        screen.press(&["f2"], cx);
        screen.press(&["main-a"], cx);
        screen.write("Circle", cx);
        screen.press(&["enter"], cx);
        screen.wait(cx, |session| session.now().show.functions[&LOOP].name == "Circle");
    });
}

fn scene_name() {
    in_editor("story-scene-name", |screen, cx| {
        screen.click("name", cx);
        screen.press(&["main-a"], cx);
        screen.write("Mixed", cx);
        // Leaving the field is enough.
        screen.click("search", cx);
        screen.wait(cx, |session| session.now().show.functions[&PALETTES].name == "Mixed");
    });
}

fn clone_functions() {
    in_window("story-clone", |screen, cx| {
        screen.click(row(PALETTES), cx);
        screen.press(&["main-c"], cx);
        screen.wait(cx, |session| {
            let functions = &session.now().show.functions;
            let copy = functions.values().find(|function| function.name == "Palettes (Copy)");
            copy.is_some_and(|copy| copy.kind == functions[&PALETTES].kind)
        });
    });
}

fn select_several_functions() {
    in_window("story-select", |screen, cx| {
        add_blank(screen, cx);
        screen.click(row(PALETTES), cx);
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            window.click_with_modifiers(row(BLANK), Modifiers::shift(), cx);
        })
        .unwrap();
        scroll_up_from(screen, BLANK, cx);
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            window.click_with_modifiers(row(LOOP), CTRL, cx);
        })
        .unwrap();
        screen.press(&["delete"], cx);
        screen.wait(cx, |session| {
            let functions = &session.now().show.functions;
            [BLANK, PALETTES, LOOP].iter().all(|id| !functions.contains_key(id))
        });
    });
}

fn delete_functions() {
    in_window("story-delete", |screen, cx| {
        add_collection(screen, cx);
        screen.click(row(LOOP), cx);
        screen.press(&["delete"], cx);
        screen.wait(cx, |session| {
            let functions = &session.now().show.functions;
            // The collection had it as a member.
            !functions.contains_key(&LOOP) && functions.contains_key(&COLLECTION)
        });
        screen.press(&["main-z"], cx);
        screen.wait(cx, |session| session.now().show.functions.contains_key(&LOOP));
    });
}

fn choose_startup_function() {
    in_window("story-startup", |screen, cx| {
        screen.click(row(LOOP), cx);
        for startup in [Some(LOOP), None] {
            screen.click("startup", cx);
            screen.wait(cx, |session| session.now().show.startup == startup);
        }
    });
}

fn scene_add_fixtures() {
    in_window("story-add-fixtures", |screen, cx| {
        add_blank(screen, cx);
        screen.click(row(BLANK), cx);
        view(screen, 0, cx);
        screen.click("add-fixtures", cx);
        screen.click(SharedString::from("#0"), cx);
        screen.press(&["enter"], cx);
        screen.wait(cx, |session| {
            let scene = session.now().show.functions[&BLANK].scene().unwrap();
            scene.values.contains_key(&FRONT)
        });
        assert!(is_there(screen, ("scene-fixture", FRONT.0 as usize), cx));

        // A fixture group and a universe stand for what is in them.
        let mut groups =
            screen.session.read_with(cx, |session, _| session.now().show.groups.clone());
        let (&id, group) = groups.iter_mut().next().unwrap();
        group.heads = vec![
            GroupHead { x: 0, y: 0, fixture: DIMMERS, head: 0 },
            GroupHead { x: 1, y: 0, fixture: FRONT, head: 0 },
        ];
        apply(screen, vec![Command::PutGroup(id, group.clone())], cx);
        screen.wait(cx, |session| session.now().show.groups[&id] == *group);
        let show = screen.session.read_with(cx, |session, _| session.now().show.clone());
        let (group, in_group) = show.groups.first_key_value().unwrap();
        let in_group: BTreeSet<_> = in_group.heads.iter().map(|head| head.fixture).collect();
        let in_universe = show.fixtures.iter().filter(|(_, fixture)| fixture.universe == 0);
        let in_universe: BTreeSet<_> = in_universe.map(|(id, _)| *id).collect();
        let has = |expected: BTreeSet<FixtureId>| {
            move |session: &Session| {
                let scene = session.now().show.functions[&BLANK].scene().unwrap();
                scene.values.keys().eq(&expected)
            }
        };
        for (item, expected) in
            [(format!("all of group {}", group.0), in_group), ("universe 0".into(), in_universe)]
        {
            assert!(expected.len() > 1);
            let kind = FunctionKind::Scene(Scene::default());
            let empty = Function { kind, ..show.functions[&BLANK].clone() };
            apply(screen, vec![Command::PutFunction(BLANK, empty)], cx);
            screen.wait(cx, has(BTreeSet::new()));
            screen.click("add-fixtures", cx);
            screen.click(SharedString::from(item), cx);
            screen.click("take", cx);
            screen.wait(cx, has(expected));
        }
    });
}

fn scene_remove_fixtures() {
    in_editor("story-remove-fixtures", |screen, cx| {
        let left = |session: &Session| {
            let scene = session.now().show.functions[&PALETTES].scene().unwrap();
            scene.values.keys().copied().collect::<Vec<_>>()
        };
        view(screen, 0, cx);
        screen.click(("scene-fixture", FRONT.0 as usize), cx);
        screen.click("remove-fixtures", cx);
        screen.wait(cx, |session| left(session) == [DIMMERS, TWIN]);
        assert!(!is_there(screen, ("scene-fixture", FRONT.0 as usize), cx));
        assert!(is_there(screen, ("scene-fixture", DIMMERS.0 as usize), cx));
        // Both that are left, with the keys.
        screen.click(("scene-fixture", DIMMERS.0 as usize), cx);
        screen.press(&["home", "shift-down"], cx);
        screen.click("remove-fixtures", cx);
        screen.wait(cx, |session| left(session).is_empty());
        for id in [DIMMERS, TWIN] {
            assert!(!is_there(screen, ("scene-fixture", id.0 as usize), cx), "{id:?}");
        }
    });
}

fn scene_tick_channel() {
    in_editor("story-tick", |screen, cx| {
        click_with(screen, channel("tick", (FRONT, 0)), Modifiers::none(), cx);
        screen.wait(cx, |session| value(session, (FRONT, 0)) == Some(0));
    });
}

fn scene_untick_channel() {
    in_editor("story-untick", |screen, cx| {
        let tick = channel("tick", (FRONT, 1));
        click_with(screen, tick.clone(), Modifiers::none(), cx);
        screen.wait(cx, |session| value(session, (FRONT, 1)).is_none());
        click_with(screen, tick, Modifiers::none(), cx);
        screen.wait(cx, |session| value(session, (FRONT, 1)) == Some(9));
    });
}

fn scene_channel_for_same_type() {
    in_editor("story-same-type", |screen, cx| {
        for set in [Some(0), None] {
            click_with(screen, channel("tick", (FRONT, 2)), CTRL, cx);
            screen
                .wait(cx, |session| [FRONT, TWIN].iter().all(|&id| value(session, (id, 2)) == set));
            screen.session.read_with(cx, |session, _| {
                assert_eq!(value(session, (DIMMERS, 2)), None, "another type");
            });
        }
    });
}

fn scene_value_for_all_fixtures() {
    in_editor("story-value-all", |screen, cx| {
        colour_the_front(screen, cx);
        let dimmers = [(FRONT, 4), (TWIN, 4), (DIMMERS, 0)];
        let all = |wanted: fn(u8) -> bool| {
            move |session: &Session| {
                let values = dimmers.map(|at| value(session, at));
                values.iter().all(|it| *it == values[0]) && values[0].is_some_and(wanted)
            }
        };
        let both = Modifiers { shift: true, ..CTRL };
        let fader = center(screen, SharedString::from(channel("fader", dimmers[0])), cx);
        let up = |by: f32| fader - point(px(0.0), px(by));
        pull(screen, fader, &[up(50.0)], both, cx);
        // More than Shift alone would make of it.
        screen.wait(cx, all(|value| value > 10));
        screen.press(&["main-shift-home"], cx);
        screen.wait(cx, all(|value| value == 255));
        screen.press(&["main-shift-down"], cx);
        screen.wait(cx, all(|value| value == 254));
        click_with(screen, channel("value", dimmers[0]), Modifiers::none(), cx);
        screen.write("30", cx);
        screen.press(&["main-shift-up"], cx);
        screen.wait(cx, all(|value| value == 31));
        screen.press(&["main-shift-down"], cx);
        screen.wait(cx, all(|value| value == 30));
        screen.write("32", cx);
        screen.press(&["main-shift-enter"], cx);
        screen.wait(cx, all(|value| value == 32));
        screen.session.read_with(cx, |session, _| {
            assert_eq!(value(session, (DIMMERS, 1)), None, "only one of its dimmers");
        });
        click_with(screen, channel("tick", dimmers[0]), both, cx);
        screen.wait(cx, move |session| dimmers.iter().all(|at| value(session, *at).is_none()));
    });
}

fn scene_selection_groups() {
    in_editor("story-selection-groups", |screen, cx| {
        colour_the_front(screen, cx);
        let groups = |session: &Session| session.now().show.selection_groups.clone();
        let group = |name: &str| SharedString::from(format!("selection-{name}"));
        let add = |name: &str, cx: &mut TestAppContext| {
            screen.click("new-selection", cx);
            screen.write(name, cx);
            screen.press(&["enter"], cx);
        };
        screen.click(("strip", FRONT.0 as usize), cx);
        let dimmers = center(screen, ("strip", DIMMERS.0 as usize), cx);
        click_by_hand(screen, dimmers, CTRL, cx);
        add("This is far too long", cx);
        screen.settle(cx);
        assert!(is_there(screen, "refused", cx));
        screen.press(&["main-a"], cx);
        screen.write("Odd", cx);
        screen.press(&["enter"], cx);
        let odd = SelectionGroup { name: "Odd".into(), fixtures: [FRONT, DIMMERS].into() };
        screen.wait(cx, move |session| groups(session) == [odd.clone()]);

        // A change of one of them changes both after another selection.
        screen.click(("strip", TWIN.0 as usize), cx);
        screen.click(group("Odd"), cx);
        type_value(screen, (FRONT, 4), "77", cx);
        screen.wait(cx, |session| value(session, (DIMMERS, 0)) == Some(77));
        screen.session.read_with(cx, |session, _| assert_eq!(value(session, (TWIN, 4)), None));

        // What is still typed is only for what was selected.
        screen.click(("strip", TWIN.0 as usize), cx);
        click_with(screen, channel("value", (TWIN, 4)), Modifiers::none(), cx);
        screen.write("99", cx);
        screen.click(group("Odd"), cx);
        screen.wait(cx, |session| value(session, (TWIN, 4)) == Some(99));
        screen.press(&["enter"], cx);
        screen.settle(cx);
        screen.session.read_with(cx, |session, _| {
            assert_eq!([(FRONT, 4), (DIMMERS, 0)].map(|at| value(session, at)), [Some(77); 2]);
        });

        // Another scene without one of them selects the rest, and the group stays whole.
        let mut only = screen
            .session
            .read_with(cx, |session, _| session.now().show.functions[&PALETTES].clone());
        only.name = "Only".into();
        only.kind = FunctionKind::Scene(Scene {
            values: [(DIMMERS, Default::default()), (TWIN, Default::default())].into(),
            ..Scene::default()
        });
        apply(screen, vec![Command::PutFunction(BLANK, only)], cx);
        screen.wait(cx, |session| session.now().show.functions.contains_key(&BLANK));
        screen.click(row(BLANK), cx);
        screen.click(group("Odd"), cx);
        type_value(screen, (DIMMERS, 0), "5", cx);
        screen.wait(cx, |session| {
            let scene = session.now().show.functions[&BLANK].scene().unwrap();
            scene.values[&DIMMERS].get(&0) == Some(&5) && scene.values[&TWIN].is_empty()
        });

        // There is room for four.
        for name in ["Two", "Three", "Four"] {
            add(name, cx);
            screen.wait(cx, move |session| {
                groups(session).last().is_some_and(|group| group.name == name)
            });
        }
        screen.click("new-selection", cx);
        assert!(!is_there(screen, "asked-name", cx));
        // The faders stay where they are, also when the line above them is full.
        let strip = ("strip", DIMMERS.0 as usize);
        let before = center(screen, strip, cx);
        screen.click(strip, cx);
        assert_eq!(center(screen, strip, cx).y, before.y);
        screen.press(&["main-z"], cx);
        screen.wait(cx, move |session| groups(session).len() == 3);
    });
}

fn scene_hide_unused_channels() {
    in_editor("story-hide-unused", |screen, cx| {
        let shown = |cx: &mut TestAppContext| {
            [(FRONT, 0), (FRONT, 1), (FRONT, 4), (DIMMERS, 0)]
                .map(|at| is_there(screen, SharedString::from(channel("fader", at)), cx))
        };
        assert_eq!(shown(cx), [true; 4]);
        type_value(screen, (FRONT, 4), "20", cx);
        screen.wait(cx, |session| value(session, (FRONT, 4)) == Some(20));
        screen.click("hide-unused", cx);
        assert_eq!(shown(cx), [false, true, true, false]);
        assert!(is_there(screen, ("strip", DIMMERS.0 as usize), cx), "its fixture stays");
        // Tab goes to the next one that is there.
        click_with(screen, channel("value", (FRONT, 1)), Modifiers::none(), cx);
        screen.press(&["tab"], cx);
        screen.write("21", cx);
        screen.press(&["enter"], cx);
        screen.wait(cx, |session| value(session, (FRONT, 4)) == Some(21));
        screen.session.read_with(cx, |session, _| assert_eq!(value(session, (FRONT, 2)), None));
        // What is unticked now stays, so that a second click ticks it again and not its neighbour.
        let tick = center(screen, SharedString::from(channel("tick", (FRONT, 1))), cx);
        for wanted in [None, Some(9)] {
            click_by_hand(screen, tick, Modifiers::none(), cx);
            screen.wait(cx, move |session| value(session, (FRONT, 1)) == wanted);
            assert_eq!(shown(cx), [false, true, true, false]);
        }
        screen.click("hide-unused", cx);
        assert_eq!(shown(cx), [true; 4]);
    });
}

fn scene_value_for_same_type() {
    in_editor("story-value-same-type", |screen, cx| {
        let all = |wanted: fn(u8) -> bool| {
            move |session: &Session| {
                let values = [FRONT, TWIN].map(|id| value(session, (id, 2)));
                values[0] == values[1] && values[0].is_some_and(wanted)
            }
        };
        let fader = center(screen, SharedString::from(channel("fader", (FRONT, 2))), cx);
        let up = |by: f32| fader - point(px(0.0), px(by));
        pull(screen, fader, &[up(50.0)], CTRL, cx);
        // A fader can be high, and then this is a small part of it.
        screen.wait(cx, all(|value| value > 10));
        // The fader that was pulled has the keys.
        screen.press(&["main-home"], cx);
        screen.wait(cx, all(|value| value == 255));
        screen.press(&["main-down"], cx);
        screen.wait(cx, all(|value| value == 254));
        screen.press(&["down"], cx);
        screen.wait(cx, |session| value(session, (FRONT, 2)) == Some(253));
        screen.session.read_with(cx, |session, _| {
            assert_eq!(value(session, (TWIN, 2)), Some(254), "without Ctrl only this one");
        });
        screen.click(SharedString::from(channel("value", (FRONT, 2))), cx);
        screen.write("31", cx);
        screen.press(&["main-enter"], cx);
        screen.wait(cx, all(|value| value == 31));
        screen.click(SharedString::from(channel("value", (FRONT, 2))), cx);
        screen.press(&["main-up"], cx);
        screen.wait(cx, all(|value| value == 32));
        screen.press(&["escape"], cx);
        screen.session.read_with(cx, |session, _| {
            assert_eq!(value(session, (DIMMERS, 2)), None, "another type");
        });
    });
    in_editor("story-value-click", |screen, cx| {
        // A click with Ctrl selects, and lights nothing while the button is down.
        watch(screen, cx);
        for (id, value) in [(FRONT, "12"), (TWIN, "99")] {
            type_value(screen, (id, 2), value, cx);
        }
        let twin = |session: &Session| session.mirror.frames.get(1).map(|frame| frame[202]);
        screen.wait(cx, move |session| twin(session) == Some(99));
        let fader = center(screen, SharedString::from(channel("fader", (FRONT, 2))), cx);
        let (button, modifiers) = (MouseButton::Left, CTRL);
        let press = MouseDownEvent { button, position: fader, modifiers, ..Default::default() };
        console::mouse(screen, press, cx);
        let show = screen.session.read_with(cx, |session, _| session.now().show.clone());
        let renamed = Function { name: "Other".into(), ..show.functions[&LOOP].clone() };
        apply(screen, vec![Command::PutFunction(LOOP, renamed)], cx);
        screen.wait(cx, |session| session.now().show.functions[&LOOP].name == "Other");
        screen.settle(cx);
        // That went dark for a moment. Nothing else changes this light.
        screen.wait(cx, move |session| twin(session) == Some(99));
        let position = fader + point(px(0.0), px(8.0));
        let pressed_button = Some(button);
        console::mouse(screen, MouseMoveEvent { position, pressed_button, modifiers }, cx);
        console::mouse(screen, MouseUpEvent { button, position, modifiers, click_count: 1 }, cx);
        screen.settle(cx);
        screen.session.read_with(cx, |session, _| {
            assert_eq!([FRONT, TWIN].map(|id| value(session, (id, 2))), [Some(12), Some(99)]);
        });
        let picked = cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            window.find(SharedString::from(channel("label", (FRONT, 2)))).selected()
        });
        assert_eq!(picked.unwrap(), Some(true));
    });
}

fn scene_tick_all() {
    in_editor("story-tick-all", |screen, cx| {
        screen.click(("strip", DIMMERS.0 as usize), cx);
        for (button, ticked) in [("tick-all", true), ("untick-all", false)] {
            screen.click(button, cx);
            screen.wait(cx, |session| {
                (0..4).all(|channel| value(session, (DIMMERS, channel)).is_some() == ticked)
            });
            screen.session.read_with(cx, |session, _| {
                assert_eq!(value(session, (FRONT, 0)), None, "it is not selected");
            });
        }
    });
}

fn scene_keeps_empty_fixtures() {
    in_editor("story-empty-fixture", |screen, cx| {
        click_with(screen, channel("tick", (FRONT, 1)), Modifiers::none(), cx);
        screen.wait(cx, |session| value(session, (FRONT, 1)).is_none());
        assert!(is_there(screen, ("strip", FRONT.0 as usize), cx));
        // Also after the project was closed.
        let (path, _) = save_new("empty-fixture", screen, cx);
        screen.session.update(cx, |session, cx| session.start_new(cx));
        screen.wait(cx, |session| session.now().show.functions.is_empty());
        let saved = path.clone();
        screen.session.update(cx, |session, cx| session.open(saved, cx));
        screen.wait(cx, |session| session.now().show.functions.contains_key(&PALETTES));
        screen.session.read_with(cx, |session, _| {
            let scene = session.now().show.functions[&PALETTES].scene().unwrap();
            assert!(scene.values[&FRONT].is_empty(), "{:?}", scene.values);
        });
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    });
}

/// Opens the test scene with a group of channels in the show, of a fixture that is in the scene and
/// of one that is not.
fn with_group(name: &str, story: fn(&Screen, &mut TestAppContext)) {
    in_window(name, move |screen, cx| {
        let show = screen.session.read_with(cx, |session, _| session.now().show.clone());
        let mut twin = show.fixtures[&FRONT].clone();
        twin.address = 200;
        let channels = vec![(FRONT, 1), (TWIN, 1), (TWIN, 2)];
        let group = ChannelsGroup { name: "Reds".into(), channels, level: 0, input: None };
        let commands =
            vec![Command::PutFixture(TWIN, twin), Command::PutChannelsGroup(REDS, group)];
        apply(screen, commands, cx);
        screen.wait(cx, |session| !session.now().show.channels_groups.is_empty());
        screen.click(row(PALETTES), cx);
        view(screen, 0, cx);
        screen.click(("scene-group", REDS.0 as usize), cx);
        screen.wait(cx, |session| value(session, (TWIN, 2)) == Some(0));
        story(screen, cx);
    });
}

fn scene_channel_groups() {
    with_group("story-channel-groups", |screen, cx| {
        screen.session.read_with(cx, |session, _| {
            // Ticking alone changes no value that was there.
            assert_eq!(value(session, (FRONT, 1)), Some(9));
            assert_eq!(value(session, (TWIN, 1)), Some(0));
            assert_eq!(value(session, (TWIN, 0)), None, "not in the group");
        });
        assert!(is_there(screen, ("scene-fixture", TWIN.0 as usize), cx));
        screen.click("untick-groups", cx);
        screen.wait(cx, |session| value(session, (FRONT, 1)).is_none());
        screen.session.read_with(cx, |session, _| {
            let scene = session.now().show.functions[&PALETTES].scene().unwrap();
            assert!(scene.channels_groups.is_empty());
            assert!(scene.values.contains_key(&TWIN), "fixtures stay");
        });
        // The value comes back with the tick.
        screen.click("tick-groups", cx);
        screen.wait(cx, |session| value(session, (FRONT, 1)) == Some(9));
        screen.click(("scene-fixture", TWIN.0 as usize), cx);
        screen.click("remove-fixtures", cx);
        screen.wait(cx, |session| value(session, (TWIN, 1)).is_none());
        screen.click("untick-groups", cx);
        screen.wait(cx, |session| value(session, (FRONT, 1)).is_none());
        assert!(!is_there(screen, ("scene-fixture", TWIN.0 as usize), cx));
    });
}

fn scene_channel_group_fader() {
    with_group("story-group-fader", |screen, cx| {
        view(screen, 1, cx);
        screen.click(SharedString::from(format!("value-group-{}", REDS.0)), cx);
        screen.write("120", cx);
        screen.press(&["enter"], cx);
        screen.wait(cx, |session| {
            [(FRONT, 1), (TWIN, 1), (TWIN, 2)].iter().all(|&at| value(session, at) == Some(120))
        });
        screen.session.read_with(cx, |session, _| {
            let scene = session.now().show.functions[&PALETTES].scene().unwrap();
            assert_eq!(scene.channels_groups, [(REDS, 120)]);
            assert_eq!(value(session, (FRONT, 2)), None, "not in the group");
        });
        // One step back takes all of it back.
        screen.press(&["main-z"], cx);
        screen.wait(cx, |session| {
            value(session, (FRONT, 1)) == Some(9) && value(session, (TWIN, 1)) == Some(0)
        });
    });
}

fn scene_fader() {
    in_editor("story-fader", |screen, cx| {
        cx.run_until_parked();
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            let id = SharedString::from(channel("fader", (FRONT, 1)));
            let fader = window.find(id).bounds();
            let at = |part| point(fader.center().x, fader.top() + fader.size.height * part);
            window.drag(at(0.9), at(0.4), cx);
        })
        .unwrap();
        // Half of the track is a bit more than half of the values, because of the cap.
        screen.wait(cx, |session| value(session, (FRONT, 1)).is_some_and(|value| value > 120));
        screen.press(&["main-z"], cx);
        screen.wait(cx, |session| value(session, (FRONT, 1)) == Some(9));
    });
}

fn scene_type_value() {
    in_editor("story-type", |screen, cx| {
        click_with(screen, channel("value", (FRONT, 1)), Modifiers::none(), cx);
        screen.write("200", cx);
        screen.press(&["tab"], cx);
        screen.write("30", cx);
        screen.press(&["shift-tab"], cx);
        screen.write("201", cx);
        screen.press(&["enter"], cx);
        screen.wait(cx, |session| {
            value(session, (FRONT, 1)) == Some(201) && value(session, (FRONT, 2)) == Some(30)
        });
    });
}

fn scene_all_channels_view() {
    in_editor("story-all-channels", |screen, cx| {
        view(screen, 0, cx);
        view(screen, 1, cx);
        for id in [FRONT, DIMMERS, TWIN] {
            assert!(is_there(screen, ("strip", id.0 as usize), cx), "{id:?}");
        }
        screen.session.read_with(cx, |session, _| {
            assert_eq!(value(session, (FRONT, 1)), Some(9));
        });
    });
}

fn scene_copy_paste() {
    in_editor("story-copy", |screen, cx| {
        screen.click(("strip", FRONT.0 as usize), cx);
        screen.click("copy", cx);
        screen.click(("strip", TWIN.0 as usize), cx);
        screen.click("paste", cx);
        screen.wait(cx, |session| value(session, (TWIN, 1)) == Some(9));
        screen.session.read_with(cx, |session, _| {
            assert_eq!(value(session, (TWIN, 0)), None, "it has no tick in the first one");
        });
    });
}

fn scene_copy_to_all() {
    in_editor("story-copy-all", |screen, cx| {
        screen.click(("strip", FRONT.0 as usize), cx);
        screen.click("copy-to-all", cx);
        screen.wait(cx, |session| value(session, (TWIN, 1)) == Some(9));
    });
}

fn scene_several_fixtures() {
    in_editor("story-several", |screen, cx| {
        screen.click(("strip", FRONT.0 as usize), cx);
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            let twin = ("strip", TWIN.0 as usize);
            window.click_with_modifiers(twin, CTRL, cx);
        })
        .unwrap();
        click_with(screen, channel("value", (FRONT, 3)), Modifiers::none(), cx);
        screen.write("77", cx);
        screen.press(&["enter"], cx);
        screen.wait(cx, |session| {
            [FRONT, TWIN].iter().all(|&id| value(session, (id, 3)) == Some(77))
        });
    });
}

/// The DMX value of the first dimmer, which the test scene does not set at first.
fn on_stage(session: &Session) -> Option<u8> {
    session.mirror.frames.first().map(|frame| frame[0])
}

fn watch(screen: &Screen, cx: &mut TestAppContext) {
    screen.session.update(cx, |session, cx| session.watch(true, cx));
}

fn scene_live() {
    in_editor("story-live", |screen, cx| {
        watch(screen, cx);
        type_value(screen, (DIMMERS, 0), "200", cx);
        screen.wait(cx, |session| on_stage(session) == Some(200));
        // It is only there for the one who edits.
        scroll_up_from(screen, PALETTES, cx);
        screen.click(row(LOOP), cx);
        screen.wait(cx, |session| on_stage(session) == Some(0));
    });
}

fn scene_blind() {
    in_editor("story-blind", |screen, cx| {
        watch(screen, cx);
        type_value(screen, (DIMMERS, 0), "200", cx);
        screen.wait(cx, |session| on_stage(session) == Some(200));
        screen.click("blind", cx);
        screen.wait(cx, |session| on_stage(session) == Some(0));
        type_value(screen, (DIMMERS, 0), "100", cx);
        screen.wait(cx, |session| value(session, (DIMMERS, 0)) == Some(100));
        assert_eq!(screen.session.read_with(cx, |session, _| on_stage(session)), Some(0));
        // One that runs keeps its light, too, until it starts again.
        let act = |action, cx: &mut TestAppContext| {
            screen.session.update(cx, |session, cx| session.act(action, cx));
        };
        act(LiveAction::Start(PALETTES), cx);
        screen.wait(cx, |session| on_stage(session) == Some(100));
        type_value(screen, (DIMMERS, 0), "50", cx);
        screen.wait(cx, |session| value(session, (DIMMERS, 0)) == Some(50));
        assert_eq!(screen.session.read_with(cx, |session, _| on_stage(session)), Some(100));
        // Neither does undoing one of two put the other one on stage.
        type_value(screen, (DIMMERS, 0), "60", cx);
        screen.wait(cx, |session| value(session, (DIMMERS, 0)) == Some(60));
        screen.session.update(cx, |session, cx| session.ask(Request::Undo, cx));
        screen.wait(cx, |session| value(session, (DIMMERS, 0)) == Some(50));
        assert_eq!(screen.session.read_with(cx, |session, _| on_stage(session)), Some(100));
        act(LiveAction::Stop(PALETTES), cx);
        screen.wait(cx, |session| on_stage(session) == Some(0));
        act(LiveAction::Start(PALETTES), cx);
        screen.wait(cx, |session| on_stage(session) == Some(50));
    });
}

/// Patches heads with these channels from address 300 on, ten apart, as all that the scene "Palettes"
/// sets, and gives the scene.
fn light_only<const N: usize>(
    screen: &Screen,
    channels: Vec<ChannelDef>,
    values: [(FixtureId, BTreeMap<u16, u8>); N],
    cx: &mut TestAppContext,
) -> Function {
    let mode = FixtureMode { channels: (0..channels.len()).collect(), ..Default::default() };
    let def = FixtureDef { channels, modes: vec![mode], ..Default::default() };
    let fixture = |address| Fixture {
        name: "Head".into(),
        def: DefKey::of(&def),
        mode: String::new(),
        universe: 0,
        address,
        merge: Default::default(),
        no_fade: Default::default(),
        modifiers: Default::default(),
    };
    let show = screen.session.read_with(cx, |session, _| session.now().show.clone());
    let mut function = show.functions[&PALETTES].clone();
    let FunctionKind::Scene(scene) = &mut function.kind else { panic!() };
    let mut commands = vec![Command::PutDefinition(def.clone().into())];
    let addresses = (300..).step_by(10);
    let heads = addresses.zip(&values);
    commands.extend(heads.map(|(address, (id, _))| Command::PutFixture(*id, fixture(address))));
    *scene = Scene { values: values.into(), ..Scene::default() };
    commands.push(Command::PutFunction(PALETTES, function.clone()));
    apply(screen, commands, cx);
    screen.wait(cx, |session| session.now().show.functions[&PALETTES] == function);
    function
}

const HEAD: FixtureId = FixtureId(70);

fn scene_pick_capability() {
    in_editor("story-ranges-picked", |screen, cx| {
        let range = |min, max, name: &str, shows| Capability {
            min,
            max,
            name: name.into(),
            shows,
            ..Capability::default()
        };
        let red = range(10, 19, "Red", Some(Shows::Colour(0xff_00_00, None)));
        let alias = Alias { mode: String::new(), channel: "Speed".into(), becomes: "Angle".into() };
        let turn = Capability { aliases: vec![alias], ..range(20, 255, "Turn", None) };
        let channel = |name: &str, group, capabilities| ChannelDef {
            name: name.into(),
            group,
            capabilities,
            ..ChannelDef::default()
        };
        let star = Some(Shows::Picture("Others/star.svg".into()));
        let gobos = vec![range(0, 99, "Open", None), range(100, 199, "Star", star)];
        let channels = vec![
            channel("Wheel", ChannelGroup::Colour, vec![range(0, 9, "White", None), red, turn]),
            channel("Gobo", ChannelGroup::Gobo, gobos.clone()),
            channel("Speed", ChannelGroup::Speed, vec![range(0, 255, "Slow to fast", None)]),
            channel("Angle", ChannelGroup::Speed, gobos),
        ];
        light_only(screen, channels, [(HEAD, BTreeMap::new())], cx);
        watch(screen, cx);
        let is = |at: u16, wanted: u8| {
            move |session: &Session| value(session, (HEAD, at)) == Some(wanted)
        };
        assert!(!is_there(screen, channel_part("ranges", 2), cx), "one range is no choice");
        screen.click(channel_part("ranges", 0), cx);
        until_there(screen, tile(2), cx);
        // It stays open, so that they can be compared on stage.
        for (place, wanted) in [(1, 15), (0, 5), (1, 15)] {
            screen.click(tile(place), cx);
            screen.wait(cx, is(0, wanted));
        }
        screen.wait(cx, |session| session.mirror.frames[0][300] == 15);
        assert!(is_there(screen, tile(1), cx));
        // As in QLC+, the right end of a range is its last value.
        let end = cx
            .update_window(screen.window, |_, window, cx| {
                window.render_frame(cx);
                let place = window.find(tile(1)).bounds();
                point(place.right() - px(1.0), place.center().y)
            })
            .unwrap();
        console::down(screen, end, cx);
        console::up(screen, end, cx);
        screen.wait(cx, is(0, 19));
        // While it turns, the speed is an angle.
        screen.click(tile(2), cx);
        screen.wait(cx, is(0, 138));
        until_there(screen, channel_part("ranges", 2), cx);
        screen.press(&["escape"], cx);
        assert!(!is_there(screen, tile(1), cx));
        // A double click opens and closes it, and sets nothing.
        let button = console::center(screen, channel_part("ranges", 1), cx);
        for _ in 0..2 {
            console::down(screen, button, cx);
            console::up(screen, button, cx);
            cx.run_until_parked();
        }
        screen.settle(cx);
        screen.session.read_with(cx, |session, _| assert_eq!(value(session, (HEAD, 1)), None));
        assert!(!is_there(screen, tile(1), cx));
        screen.click(channel_part("ranges", 1), cx);
        until_there(screen, tile(1), cx);
        screen.click(tile(1), cx);
        screen.wait(cx, is(1, 150));
        // With Ctrl, also on the others of this type.
        let other = FixtureId(HEAD.0 + 1);
        let show = screen.session.read_with(cx, |session, _| session.now().show.clone());
        let twin = Fixture { address: 320, ..show.fixtures[&HEAD].clone() };
        let mut scene = show.functions[&PALETTES].clone();
        if let FunctionKind::Scene(scene) = &mut scene.kind {
            scene.values.entry(other).or_default();
        }
        let both = vec![Command::PutFixture(other, twin), Command::PutFunction(PALETTES, scene)];
        apply(screen, both, cx);
        screen.wait(cx, move |session| session.now().show.fixtures.contains_key(&other));
        let at = center(screen, tile(0), cx);
        click_by_hand(screen, at, CTRL, cx);
        screen.wait(cx, move |session| {
            let set = [HEAD, other].map(|id| value(session, (id, 1)));
            set[0] == set[1] && set[0].is_some_and(|value| value < 100)
        });
    });
}

fn tile(place: usize) -> ElementId {
    ("range", place).into()
}

fn channel_part(what: &str, at: u16) -> SharedString {
    channel(what, (HEAD, at)).into()
}

fn scene_colour_tool() {
    in_editor("story-colour-tool", |screen, cx| {
        let light = |colour| ChannelDef {
            group: ChannelGroup::Intensity,
            colour: Some(colour),
            ..ChannelDef::default()
        };
        let colours = [Colour::Red, Colour::Green, Colour::Blue, Colour::White, Colour::Red];
        let before = BTreeMap::from([(0, 9), (3, 7)]);
        let second = FixtureId(71);
        let values = [(HEAD, before.clone()), (second, before.clone())];
        light_only(screen, colours.map(light).into(), values, cx);
        watch(screen, cx);
        let stage = |wanted: [u8; 5]| {
            move |session: &Session| {
                let frame = session.mirror.frames.first();
                frame.is_some_and(|frame| frame[300..305] == wanted)
            }
        };
        let set = |session: &Session, id| {
            let show = &session.now().show;
            show.functions[&PALETTES].scene().unwrap().values[&id].clone()
        };
        let choose = |colour: &str, end: &str, cx: &mut TestAppContext| {
            screen.click("colour-tool", cx);
            until_there(screen, "colour-code", cx);
            type_into(screen, "colour-code", colour, cx);
            screen.wait(cx, stage([255, 128, 0, 7, 255]));
            screen.session.read_with(cx, |session, _| assert_eq!(set(session, HEAD), before));
            screen.press(&[end], cx);
        };
        screen.wait(cx, stage([9, 0, 0, 7, 0]));
        choose("#ff8000", "escape", cx);
        screen.wait(cx, stage([9, 0, 0, 7, 0]));
        // Only what is selected, and white stays.
        screen.click(("strip", HEAD.0 as usize), cx);
        choose("#ff8000", "enter", cx);
        let orange = BTreeMap::from([(0, 255), (1, 128), (2, 0), (3, 7), (4, 255)]);
        screen.wait(cx, |session| set(session, HEAD) == orange);
        screen.session.read_with(cx, |session, _| assert_eq!(set(session, second), before));
        screen.click("undo", cx);
        screen.wait(cx, |session| set(session, HEAD) == before);
    });
}

fn scene_fade_times() {
    in_editor("story-fades", |screen, cx| {
        let speed = |session: &Session| session.now().show.functions[&PALETTES].speed;
        screen.click("speeds", cx);
        let duration = screen.session.read_with(cx, |session, _| speed(session).duration);
        // One right after the other, before the engine has answered.
        for (field, time) in [(0_usize, "1s500ms"), (1, "2s"), (1, "5s"), (1, "2s")] {
            screen.click(("speed", field), cx);
            screen.press(&["main-a"], cx);
            screen.write(time, cx);
            screen.press(&["enter"], cx);
        }
        screen
            .wait(cx, |session| (speed(session).fade_in, speed(session).fade_out) == (1500, 2000));
        assert!(!is_there(screen, ("speed", 2_usize), cx), "a scene has no end");
        screen.settle(cx);
        screen.session.read_with(cx, |session, _| {
            assert_eq!((speed(session).fade_out, speed(session).duration), (2000, duration));
        });
        screen.click(("tap", 1_usize), cx);
        thread::sleep(Duration::from_millis(300));
        screen.click(("tap", 1_usize), cx);
        screen.wait(cx, |session| {
            (300..FOREVER).contains(&speed(session).fade_out) && speed(session).fade_out != 2000
        });
    });
}

fn scene_light_heads() {
    in_editor("story-light", |screen, cx| {
        let channel = |group, colour| ChannelDef { group, colour, ..ChannelDef::default() };
        let light = |colour| channel(ChannelGroup::Intensity, colour);
        let colours = [Colour::Red, Colour::Green, Colour::Blue].map(|it| light(Some(it)));
        let range = |min, max, preset: &str| Capability {
            min,
            max,
            preset: preset.into(),
            ..Capability::default()
        };
        let shutter = ChannelDef {
            capabilities: vec![range(0, 99, "ShutterClose"), range(100, 200, "ShutterOpen")],
            ..channel(ChannelGroup::Shutter, None)
        };
        let channels: Vec<_> = [channel(ChannelGroup::Pan, None), light(None), shutter]
            .into_iter()
            .chain(colours)
            .collect();
        let heads = [FixtureId(70), FixtureId(71)];
        let points = light_only(screen, channels, heads.map(|head| (head, [(0, 7)].into())), cx);
        watch(screen, cx);
        let shows = |first: [u8; 6], second: [u8; 6]| {
            move |session: &Session| {
                let frame = session.mirror.frames.first();
                frame.is_some_and(|frame| frame[300..306] == first && frame[310..316] == second)
            }
        };
        screen.wait(cx, shows([7, 0, 0, 0, 0, 0], [7, 0, 0, 0, 0, 0]));
        screen.click("light", cx);
        screen.wait(cx, shows([7, 255, 150, 255, 255, 255], [7, 255, 150, 255, 0, 0]));
        screen.click("light-colours", cx);
        screen.wait(cx, shows([7, 255, 150, 255, 255, 255], [7, 255, 150, 255, 255, 255]));
        screen.session.read_with(cx, |session, _| {
            assert_eq!(session.now().show.functions[&PALETTES], points);
        });
        // The shutters close again, which would stay open if only the values were taken away.
        let is_dark = shows([7, 0, 0, 0, 0, 0], [7, 0, 0, 0, 0, 0]);
        screen.click("light", cx);
        screen.wait(cx, is_dark);
        screen.click("light", cx);
        screen.wait(cx, move |session| !is_dark(session));
        // A show must not begin with it, also if the scene is put on stage there.
        screen.click("mode", cx);
        screen.wait(cx, is_dark);
        screen.click("blind", cx);
        screen.wait(cx, |session| session.is_previewing());
        screen.settle(cx);
        screen.session.read_with(cx, |session, _| assert!(is_dark(session)));
        // Turned on in a show, it ends with "Stop all".
        screen.click("light", cx);
        screen.wait(cx, move |session| !is_dark(session));
        screen.click("stop-all", cx);
        screen.wait(cx, |session| !session.is_previewing());
        screen.click("blind", cx);
        screen.wait(cx, is_dark);
    });
}

fn type_value(screen: &Screen, at: (FixtureId, u16), text: &str, cx: &mut TestAppContext) {
    click_with(screen, channel("value", at), Modifiers::none(), cx);
    screen.write(text, cx);
    screen.press(&["enter"], cx);
}

fn clone_sequence() {
    in_window("story-clone-sequence", |screen, cx| {
        screen.click(row(SEQUENCE), cx);
        screen.click("clone", cx);
        screen.wait(cx, |session| {
            let functions = &session.now().show.functions;
            let copy = functions.values().find(|function| function.name == "Steps (Copy)");
            copy.is_some_and(|copy| {
                let (scenes, own) = (functions[&SEQUENCE].children(), copy.children());
                own != scenes && functions[&own[0]].kind == functions[&scenes[0]].kind
            })
        });
    });
}

fn delete_sequence_with_scene() {
    in_window("story-delete-sequence", |screen, cx| {
        screen.click(row(SEQUENCE), cx);
        screen.press(&["delete"], cx);
        screen.wait(cx, |session| {
            let functions = &session.now().show.functions;
            !functions.contains_key(&SEQUENCE) && !functions.contains_key(&BOUND)
        });
    });
}

fn test_function() {
    in_window("story-test", |screen, cx| {
        screen.click(row(LOOP), cx);
        screen.click("test", cx);
        screen.wait(cx, |session| session.is_active(LOOP));
        // Another editor ends it.
        screen.click(row(SEQUENCE), cx);
        screen.wait(cx, |session| !session.is_active(LOOP));
    });
}

/// The group of the test project, three by two: the heads of [`FRONT`] at the bottom left and the top
/// right.
const GROUP: GroupId = GroupId(4);
/// The group that a test makes.
const NEW_GROUP: GroupId = GroupId(5);

pub fn in_fixtures(name: &str, story: impl Fn(&Screen, &mut TestAppContext) + RefUnwindSafe) {
    in_window(name, |screen, cx| {
        screen.click("Fixtures", cx);
        story(screen, cx);
    });
}

pub fn click(screen: &Screen, id: &'static str, cx: &mut TestAppContext) {
    screen.click(SharedString::from(id), cx);
}

pub fn sees(screen: &Screen, id: &'static str, cx: &mut TestAppContext) -> bool {
    is_there(screen, SharedString::from(id), cx)
}

/// Where the heads of a fixture are in a group.
fn cells(session: &Session, group: GroupId, fixture: FixtureId) -> Vec<(u32, u32, u16)> {
    let heads = session.now().show.groups.get(&group).into_iter().flat_map(|group| &group.heads);
    let heads = heads.filter(|head| head.fixture == fixture);
    heads.map(|head| (head.x, head.y, head.head)).collect()
}

/// Chooses an entry of the menu that is open.
pub fn choose(screen: &Screen, steps: usize, cx: &mut TestAppContext) {
    for _ in 0..steps {
        screen.press(&["down"], cx);
    }
    screen.press(&["enter"], cx);
}

fn fixtures_by_universe() {
    in_fixtures("story-by-universe", |screen, cx| {
        assert!(sees(screen, "universe 0", cx) && sees(screen, "universe 1", cx));
        assert!(sees(screen, "fixture 1", cx));
        click(screen, "universe 0", cx);
        assert!(!sees(screen, "fixture 1", cx) && sees(screen, "fixture 0", cx));
    });
}

/// Opens the form for a new fixture and selects a type.
pub fn choose_type(screen: &Screen, search: &str, item: &'static str, cx: &mut TestAppContext) {
    screen.click("add-fixture", cx);
    screen.settle(cx);
    screen.write(search, cx);
    click(screen, item, cx);
    screen.settle(cx);
}

pub fn type_into(screen: &Screen, field: &'static str, text: &str, cx: &mut TestAppContext) {
    screen.click(field, cx);
    screen.press(&["main-a"], cx);
    screen.write(text, cx);
}

/// Accepts the form and returns the fixtures that are new then, in the order of their addresses.
pub fn add(screen: &Screen, amount: usize, cx: &mut TestAppContext) -> Vec<Fixture> {
    let fixtures = |session: &Session| session.now().show.fixtures.clone();
    let before = screen.session.read_with(cx, |session, _| fixtures(session));
    screen.click("take", cx);
    screen.wait(cx, |session| session.now().show.fixtures.len() == before.len() + amount);
    let after = screen.session.read_with(cx, |session, _| fixtures(session));
    let new = after.into_iter().filter(|(id, _)| !before.contains_key(id));
    let mut new: Vec<_> = new.map(|(_, fixture)| fixture).collect();
    new.sort_by_key(|fixture| (fixture.universe, fixture.address));
    new
}

fn add_fixture() {
    in_fixtures("story-add-fixture", |screen, cx| {
        choose_type(screen, "spot", "type Maker/Spot", cx);
        screen.click("fixture-mode", cx);
        choose(screen, 1, cx);
        screen.click("fixture-universe", cx);
        choose(screen, 1, cx);
        type_into(screen, "address", "301", cx);
        let new = add(screen, 1, cx).remove(0);
        assert_eq!((new.name.as_str(), new.mode.as_str()), ("Spot", "Large"));
        assert_eq!((new.universe, new.address), (1, 300));
        screen.session.read_with(cx, |session, _| {
            assert_eq!(session.now().show.channel_count(&new), 5);
        });
        screen.settle(cx);
        assert!(is_there(screen, "fixture-details", cx));
        // The keys work on the new one, without a click in the list.
        let amount = |session: &Session| session.now().show.fixtures.len();
        let all = screen.session.read_with(cx, |session, _| amount(session));
        screen.press(&["delete"], cx);
        screen.wait(cx, |session| amount(session) == all - 1);
    });
}

fn find_fixture_type() {
    in_fixtures("story-find-type", |screen, cx| {
        screen.click("add-fixture", cx);
        screen.settle(cx);
        screen.write("mak was", cx);
        assert!(sees(screen, "type Maker/Wash", cx));
        assert!(!sees(screen, "type Maker/Spot", cx) && !sees(screen, "Generic", cx));
    });
}

fn add_several_fixtures() {
    in_fixtures("story-add-several", |screen, cx| {
        choose_type(screen, "spot", "type Maker/Spot", cx);
        type_into(screen, "quantity", "3", cx);
        type_into(screen, "gap", "2", cx);
        type_into(screen, "address", "201", cx);
        let new = add(screen, 3, cx);
        let places: Vec<_> = new.iter().map(|it| (it.name.as_str(), it.address)).collect();
        assert_eq!(places, [("Spot #1", 200), ("Spot #2", 205), ("Spot #3", 210)]);
    });
}

/// Exports the fixtures and returns the file.
fn export(name: &str, screen: &Screen, cx: &mut TestAppContext) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("qlcrs-{name}-{}", std::process::id()));
    _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    export_to(folder.join("Rig"), screen, cx);
    folder.join("Rig.qxfl")
}

fn export_to(chosen: PathBuf, screen: &Screen, cx: &mut TestAppContext) {
    screen.click("export-fixtures", cx);
    cx.run_until_parked();
    cx.simulate_new_path_selection(move |_| Some(chosen));
    cx.run_until_parked();
    screen.wait(cx, |session| !session.has_questions());
}

fn export_fixtures() {
    in_fixtures("story-export", |screen, cx| {
        let path = export("export", screen, cx);
        let list = std::fs::read_to_string(&path).unwrap();
        screen.session.read_with(cx, |session, _| {
            let show = &session.now().show;
            let count = |tag: &str| list.matches(tag).count();
            assert_eq!(count("<Fixture>"), show.fixtures.len());
            assert_eq!(count("<FixtureGroup "), show.groups.len());
        });
        // The dialog has asked already whether to replace it.
        std::fs::write(&path, "old").unwrap();
        export_to(path.clone(), screen, cx);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), list);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    });
}

fn import_fixtures() {
    const OWN: &str = "Own";
    in_fixtures("story-import", |screen, cx| {
        let list = export("import", screen, cx);
        let rig = |session: &Session| {
            let show = &session.now().show;
            let name = |id: &FixtureId| show.fixtures[id].name.clone();
            let fixtures = show.fixtures.values().filter(|it| it.name != OWN);
            let mut fixtures: Vec<_> =
                fixtures.map(|it| (it.universe, it.address, it.name.clone())).collect();
            fixtures.sort();
            let groups = show.groups.values().map(|group| {
                let heads = group.heads.iter().map(|it| (it.x, it.y, name(&it.fixture), it.head));
                (group.name.clone(), heads.collect::<Vec<_>>())
            });
            (fixtures, groups.collect::<Vec<_>>())
        };
        let before = screen.session.read_with(cx, |session, _| rig(session));
        screen.session.update(cx, |session, cx| session.ask(Request::New, cx));
        screen.wait(cx, |session| session.now().show.fixtures.is_empty());
        // The start page is there until the show has something.
        let mut def = Arc::new(FixtureDef::generic("Generic", "Generic"));
        GenericMode::dimmers(1).add_to(&mut def);
        let (mode, name) = (def.modes[0].name.clone(), OWN.into());
        let own = NewFixtures { def, mode, name, universe: 9, address: 0, amount: 1, gap: 0 };
        apply(screen, own.commands(&Show::default(), None).1, cx);
        screen.wait(cx, |session| !session.now().show.fixtures.is_empty());
        screen.click("Fixtures", cx);

        let import = |cx: &mut TestAppContext| {
            let list = list.clone();
            screen.click("import-fixtures", cx);
            cx.run_until_parked();
            cx.simulate_path_prompt_response(move |_| Some(vec![list]));
        };
        import(cx);
        screen.wait(cx, |session| session.now().show.fixtures.len() > 1);
        assert_eq!(screen.session.read_with(cx, |session, _| rig(session)), before);

        // Their addresses are in use now, and the user is told which ones.
        let first = before.0[0].2.clone();
        import(cx);
        screen.wait(cx, |session| {
            let Some(ListLosses::Imported(parts)) = &session.list_losses else { return false };
            parts.iter().any(|part| part.contains(&format!("{first} has these addresses")))
        });
        assert_eq!(screen.session.read_with(cx, |session, _| rig(session)), before);
        screen.click("dismiss-list", cx);
        assert!(!is_there(screen, "dismiss-list", cx));
        std::fs::remove_dir_all(list.parent().unwrap()).unwrap();
    });
}

fn add_generic_dimmer() {
    in_fixtures("story-add-dimmer", |screen, cx| {
        screen.click("add-fixture", cx);
        type_into(screen, "dimmer-channels", "6", cx);
        screen.click("next-free", cx);
        let new = add(screen, 1, cx).remove(0);
        screen.session.read_with(cx, |session, _| {
            let show = &session.now().show;
            let channels = show.definitions[&new.def].mode_channels(&new.mode).unwrap();
            let groups: Vec<_> = channels.into_iter().map(|channel| channel.group).collect();
            assert_eq!(groups, [ChannelGroup::Intensity; 6]);
        });
    });
}

fn add_generic_rgb() {
    in_fixtures("story-add-rgb", |screen, cx| {
        choose_type(screen, "generic rgb", "type Generic/Generic RGB", cx);
        screen.click("fixture-mode", cx);
        choose(screen, 1, cx);
        let new = add(screen, 1, cx).remove(0);
        screen.session.read_with(cx, |session, _| {
            let show = &session.now().show;
            let channels = show.definitions[&new.def].mode_channels(&new.mode).unwrap();
            let colours: Vec<_> = channels.into_iter().filter_map(|it| it.colour).collect();
            assert_eq!(colours, [Colour::Green, Colour::Red, Colour::Blue]);
        });
    });
}

fn first_free_address() {
    in_fixtures("story-free-address", |screen, cx| {
        choose_type(screen, "wash", "type Maker/Wash", cx);
        let show = screen.session.read_with(cx, |session, _| session.now().show.clone());
        let new = add(screen, 1, cx).remove(0);
        let is_free = |address: u16| {
            let ends = address + 3;
            show.fixtures.values().filter(|it| it.universe == 0).all(|it| {
                ends <= it.address || it.address + show.channel_count(it) as u16 <= address
            })
        };
        assert_eq!(Some(new.address), (0..512).find(|&address| is_free(address)));
    });
}

fn address_in_use() {
    in_fixtures("story-address-used", |screen, cx| {
        choose_type(screen, "wash", "type Maker/Wash", cx);
        // The laser is there.
        type_into(screen, "address", "101", cx);
        assert!(is_there(screen, "address-used", cx));
        let count = |session: &Session| session.now().show.fixtures.len();
        let before = screen.session.read_with(cx, |session, _| count(session));
        screen.click("take", cx);
        screen.settle(cx);
        assert!(is_there(screen, "address-used", cx), "the form stays open");
        assert_eq!(screen.session.read_with(cx, |session, _| count(session)), before);
    });
}

fn add_rgb_panel() {
    in_fixtures("story-add-panel", |screen, cx| {
        screen.click("add-panel", cx);
        type_into(screen, "panel-columns", "4", cx);
        type_into(screen, "panel-rows", "2", cx);
        screen.click("Bottom-right", cx);
        screen.click("components", cx);
        choose(screen, 1, cx);
        let rows = add(screen, 2, cx);
        let names: Vec<_> = rows.iter().map(|row| row.name.as_str()).collect();
        assert_eq!(names, ["RGB Panel - Row 1", "RGB Panel - Row 2"]);
        screen.session.read_with(cx, |session, _| {
            let show = &session.now().show;
            let channels = show.definitions[&rows[0].def].mode_channels(&rows[0].mode).unwrap();
            assert_eq!(channels[0].colour, Some(Colour::Blue), "BGR");
            let group = &show.groups[&NEW_GROUP];
            assert_eq!((group.width, group.height), (4, 2));
            // The wire starts at the bottom right and runs back in the second row.
            let ids: Vec<_> = show.fixtures.iter().rev().take(2).map(|(&id, _)| id).collect();
            let first = [(0, 1, 3), (1, 1, 2), (2, 1, 1), (3, 1, 0)];
            assert_eq!(cells(session, NEW_GROUP, ids[1]), first);
            let second = [(0, 0, 0), (1, 0, 1), (2, 0, 2), (3, 0, 3)];
            assert_eq!(cells(session, NEW_GROUP, ids[0]), second);
        });

        // The next one of a wall is of the same kind. This size fits into the first gap.
        screen.click("add-panel", cx);
        type_into(screen, "address", "1", cx);
        screen.click("next-free", cx);
        let next = add(screen, 2, cx);
        assert_eq!((next[0].universe, next[0].address), (0, 4));
        assert_eq!(next[0].mode, rows[0].mode);
    });
}

fn rgb_panel_across_universes() {
    in_fixtures("story-large-panel", |screen, cx| {
        screen.click("add-panel", cx);
        type_into(screen, "panel-columns", "100", cx);
        type_into(screen, "panel-rows", "3", cx);
        screen.click("panel-universe", cx);
        choose(screen, 2, cx);
        type_into(screen, "address", "1", cx);
        let rows = add(screen, 3, cx);
        let places: Vec<_> = rows.iter().map(|row| (row.universe, row.address)).collect();
        assert_eq!(places, [(2, 0), (3, 0), (4, 0)]);
    });
}

fn edit_fixture() {
    in_fixtures("story-edit-fixture", |screen, cx| {
        let scene = screen
            .session
            .read_with(cx, |session, _| session.now().show.functions[&PALETTES].clone());
        click(screen, "fixture 0", cx);
        screen.click("properties", cx);
        screen.settle(cx);
        type_into(screen, "fixture-name", "Moved", cx);
        type_into(screen, "address", "401", cx);
        screen.click("take", cx);
        screen.wait(cx, |session| session.now().show.fixtures[&FRONT].name == "Moved");
        screen.session.read_with(cx, |session, _| {
            let show = &session.now().show;
            assert_eq!(show.fixtures[&FRONT].address, 400);
            assert_eq!(show.functions[&PALETTES], scene, "functions keep their values");
        });
    });
}

fn change_fixture_type() {
    in_fixtures("story-change-type", |screen, cx| {
        click(screen, "fixture 1", cx);
        screen.click("properties", cx);
        screen.settle(cx);
        screen.click("search-types", cx);
        screen.write("spot", cx);
        click(screen, "type Maker/Spot", cx);
        screen.settle(cx);
        screen.click("take", cx);
        screen.wait(cx, |session| session.now().show.fixtures[&DIMMERS].def.0 == "Maker/Spot");
        screen.session.read_with(cx, |session, _| {
            let show = &session.now().show;
            let scene = show.functions[&PALETTES].scene().unwrap();
            assert!(scene.values.contains_key(&DIMMERS), "functions keep the fixture");
        });
    });
}

fn search_fixtures() {
    in_fixtures("story-search-fixtures", |screen, cx| {
        screen.click("search-fixtures", cx);
        screen.write("laser", cx);
        assert!(sees(screen, "fixture 2", cx) && !sees(screen, "fixture 1", cx));
    });
}

fn fixture_details() {
    in_fixtures("story-details", |screen, cx| {
        assert!(!is_there(screen, "fixture-details", cx));
        click(screen, "fixture 0", cx);
        assert!(is_there(screen, "fixture-details", cx));
    });
}

fn totals_of_selection() {
    in_fixtures("story-totals", |screen, cx| {
        click(screen, "fixture 0", cx);
        assert!(!is_there(screen, "totals", cx));
        click_with(screen, "fixture 1".into(), CTRL, cx);
        assert!(is_there(screen, "totals", cx));
        click(screen, "universe 1", cx);
        assert!(is_there(screen, "totals", cx));
    });
}

fn delete_fixtures() {
    in_fixtures("story-delete-fixtures", |screen, cx| {
        click(screen, "fixture 0", cx);
        click_with(screen, "fixture 1".into(), CTRL, cx);
        screen.press(&["delete"], cx);
        screen.wait(cx, |session| {
            let show = &session.now().show;
            !show.fixtures.contains_key(&FRONT) && !show.fixtures.contains_key(&DIMMERS)
        });
        screen.session.read_with(cx, |session, _| {
            assert_eq!(cells(session, GROUP, FRONT), []);
            assert!(session.now().show.functions[&PALETTES].scene().is_some());
        });
        screen.click("undo", cx);
        screen.wait(cx, |session| cells(session, GROUP, FRONT).len() == 2);
    });
}

fn add_twin(screen: &Screen, cx: &mut TestAppContext) {
    let show = screen.session.read_with(cx, |session, _| session.now().show.clone());
    let mut twin = show.fixtures[&FRONT].clone();
    twin.address = 200;
    apply(screen, vec![Command::PutFixture(TWIN, twin)], cx);
    screen.wait(cx, |session| session.now().show.fixtures.contains_key(&TWIN));
}

/// Opens the window for the channels, with those of the fixture in sight.
fn open_channels(screen: &Screen, search: &str, cx: &mut TestAppContext) {
    screen.click("channels", cx);
    screen.write(search, cx);
    screen.click("expand-all", cx);
}

fn channel_does_not_fade() {
    in_fixtures("story-no-fade", |screen, cx| {
        open_channels(screen, "dimmers", cx);
        click(screen, "fade-1-0", cx);
        screen.settle(cx);
        let jumps = |session: &Session| {
            session.now().show.fixtures[&DIMMERS].no_fade.iter().copied().collect::<Vec<_>>()
        };
        assert!(screen.session.read_with(cx, |session, _| jumps(session)).is_empty());
        screen.click("take", cx);
        screen.wait(cx, |session| jumps(session) == [0]);
    });
}

fn channel_forced_htp_ltp() {
    in_fixtures("story-forced", |screen, cx| {
        open_channels(screen, "dimmers", cx);
        click(screen, "LTP-1-1", cx);
        screen.click("take", cx);
        screen.wait(cx, |session| {
            session.now().show.fixtures[&DIMMERS].merge.get(&1) == Some(&Merge::Ltp)
        });
    });
}

fn channel_options_for_type() {
    in_fixtures("story-for-type", |screen, cx| {
        add_twin(screen, cx);
        open_channels(screen, "front", cx);
        screen.click("for-type", cx);
        click(screen, "fade-0-1", cx);
        screen.click("take", cx);
        screen.wait(cx, |session| {
            let jumps = |id| session.now().show.fixtures[&id].no_fade.contains(&1);
            jumps(FRONT) && jumps(TWIN) && !jumps(DIMMERS)
        });
    });
}

/// The curve of the first channel of the dimmers.
fn curve_of_dimmer(session: &Session) -> Option<Vec<(u8, u8)>> {
    let show = &session.now().show;
    let name = show.fixtures[&DIMMERS].modifiers.get(&0)?;
    Some(show.modifiers[name].points.clone())
}

/// Opens the curve of the first channel of the dimmers. The engine reads it, and the list, first.
fn open_curve(screen: &Screen, cx: &mut TestAppContext) {
    click(screen, "curve-1-0", cx);
    until_there(screen, ("curve-point", 0_usize), cx);
    until_there(screen, SharedString::from("curve Invert"), cx);
}

/// Accepts the curve, and then the channels.
fn take_curve(screen: &Screen, cx: &mut TestAppContext) {
    screen.click("curve", cx);
    // Until the curve has come back from the engine, Enter does nothing.
    let closes = (0..100).any(|_| {
        screen.press(&["enter"], cx);
        screen.settle(cx);
        !is_there(screen, "curve", cx)
    });
    assert!(closes, "the window of the curve closes");
    screen.click("take", cx);
}

fn channel_modifier() {
    in_fixtures("story-modifier", |screen, cx| {
        open_channels(screen, "dimmers", cx);
        open_curve(screen, cx);
        click(screen, "curve Invert", cx);
        screen.settle(cx);
        take_curve(screen, cx);
        screen.wait(cx, |session| curve_of_dimmer(session) == Some(vec![(0, 255), (255, 0)]));
        screen.click("undo", cx);
        screen.wait(cx, |session| curve_of_dimmer(session).is_none());
    });
}

fn remove_channel_modifier() {
    in_fixtures("story-no-modifier", |screen, cx| {
        let curve = Modifier { name: "Mine".into(), points: vec![(0, 9), (255, 90)] };
        let mut dimmers = screen
            .session
            .read_with(cx, |session, _| session.now().show.fixtures[&DIMMERS].clone());
        dimmers.modifiers.insert(0, curve.name.clone());
        let commands =
            vec![Command::PutModifier(Arc::new(curve)), Command::PutFixture(DIMMERS, dimmers)];
        apply(screen, commands, cx);
        screen.wait(cx, |session| curve_of_dimmer(session).is_some());
        open_channels(screen, "dimmers", cx);
        open_curve(screen, cx);
        assert!(sees(screen, "curve Mine", cx), "also one that only the show has");
        screen.click("unset-curve", cx);
        cx.run_until_parked();
        screen.click("take", cx);
        screen.wait(cx, |session| curve_of_dimmer(session).is_none());
    });
}

fn edit_modifier() {
    let name = "story-edit-modifier";
    in_fixtures(name, |screen, cx| {
        open_channels(screen, "dimmers", cx);
        open_curve(screen, cx);
        // The one that is there to begin with, with a point more.
        screen.click("add-point", cx);
        type_into(screen, "curve-input", "100", cx);
        type_into(screen, "curve-output", "7", cx);
        screen.press(&["tab"], cx);
        screen.click("add-point", cx);
        screen.click("remove-point", cx);
        screen.click("curve", cx);
        screen.press(&["up"], cx);
        assert!(sees(screen, "curve-taken", cx), "what came with QLC+ stays as it is");
        // Looking at others does not lose it.
        click(screen, "curve Invert", cx);
        screen.settle(cx);
        screen.click("draft", cx);
        type_into(screen, "curve-name", "Mine", cx);
        assert!(!sees(screen, "curve-taken", cx) && !sees(screen, "curve-replaces", cx));
        screen.click("save-curve", cx);
        until_there(screen, SharedString::from("curve Mine"), cx);
        take_curve(screen, cx);
        let drawn = vec![(0, 0), (100, 8), (255, 127)];
        screen.wait(cx, |session| curve_of_dimmer(session).as_ref() == Some(&drawn));

        // Changed later, it changes for every channel that has it. The first point goes as high as
        // the one in the middle.
        screen.click("channels", cx);
        screen.write("dimmers", cx);
        screen.click("expand-all", cx);
        open_curve(screen, cx);
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            window.drag_to(("curve-point", 0_usize), ("curve-point", 1_usize), cx);
        })
        .unwrap();
        screen.click("save-curve", cx);
        screen.wait(cx, |session| {
            let points = curve_of_dimmer(session).unwrap();
            // The screen has fewer dots than the curve has steps.
            points[0].0 == 0 && (7..=9).contains(&points[0].1) && points[1..] == drawn[1..]
        });
        screen.settle(cx);
        assert!(!sees(screen, "curve-replaces", cx), "it is the one that is changed");
        // Another one with its name would replace it.
        screen.click("templates", cx);
        screen.press(&["home", "up", "up", "up"], cx);
        screen.settle(cx);
        type_into(screen, "curve-name", "Mine", cx);
        assert!(sees(screen, "curve-replaces", cx));
        std::fs::remove_dir_all(own_library(&format!("qlcrs-ui-{name}-{}", std::process::id())))
            .unwrap();
    });
}

fn add_fixture_group() {
    in_fixtures("story-add-group", |screen, cx| {
        click(screen, "fixture 1", cx);
        screen.click("group", cx);
        choose(screen, 2, cx);
        screen.write("Wash", cx);
        screen.press(&["enter"], cx);
        screen.wait(cx, |session| session.now().show.groups.contains_key(&NEW_GROUP));
        screen.session.read_with(cx, |session, _| {
            let group = &session.now().show.groups[&NEW_GROUP];
            assert_eq!((group.name.as_str(), group.width, group.height), ("Wash", 2, 2));
            let heads = [(0, 0, 0), (1, 0, 1), (0, 1, 2), (1, 1, 3)];
            assert_eq!(cells(session, NEW_GROUP, DIMMERS), heads);
        });
        // It opens.
        assert!(sees(screen, "cell-1-1", cx));
    });
}

fn add_to_fixture_group() {
    in_fixtures("story-add-to-group", |screen, cx| {
        click(screen, "fixture 1", cx);
        screen.click("group", cx);
        choose(screen, 1, cx);
        screen.wait(cx, |session| cells(session, GROUP, DIMMERS).len() == 4);
        screen.session.read_with(cx, |session, _| {
            assert_eq!(cells(session, GROUP, FRONT).len(), 2, "they stay where they are");
        });
    });
}

fn remove_from_fixture_group() {
    in_fixtures("story-remove-from-group", |screen, cx| {
        open_group(screen, cx);
        click(screen, "group 4 0", cx);
        screen.click("ungroup", cx);
        screen.wait(cx, |session| cells(session, GROUP, FRONT).is_empty());
        assert!(sees(screen, "fixture 0", cx));
    });
}

/// Selects the group and shows its fixtures.
fn open_group(screen: &Screen, cx: &mut TestAppContext) {
    click(screen, "group 4", cx);
}

fn delete_fixture_group() {
    in_fixtures("story-delete-group", |screen, cx| {
        open_group(screen, cx);
        screen.click("delete", cx);
        screen.wait(cx, |session| !session.now().show.groups.contains_key(&GROUP));
        screen.session.read_with(cx, |session, _| {
            assert!(session.now().show.fixtures.contains_key(&FRONT));
        });
    });
}

fn rename_fixture_group() {
    in_fixtures("story-rename-group", |screen, cx| {
        open_group(screen, cx);
        screen.press(&["f2"], cx);
        screen.write("Sides", cx);
        screen.press(&["enter"], cx);
        screen.wait(cx, |session| session.now().show.groups[&GROUP].name == "Sides");
    });
}

fn fixture_group_size() {
    in_fixtures("story-group-size", |screen, cx| {
        open_group(screen, cx);
        screen.click("rows", cx);
        screen.press(&["main-a"], cx);
        screen.write("5", cx);
        screen.press(&["enter"], cx);
        screen.wait(cx, |session| session.now().show.groups[&GROUP].height == 5);
        assert!(sees(screen, "cell-0-4", cx));
    });
}

fn arrange_heads() {
    in_fixtures("story-arrange", |screen, cx| {
        open_group(screen, cx);
        assert!(sees(screen, "cell-0-1", cx));
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            let cell = |id| SharedString::from(id);
            window.drag_to(cell("cell-0-1"), cell("cell-2-0"), cx);
        })
        .unwrap();
        // They change places.
        screen.wait(cx, |session| cells(session, GROUP, FRONT) == [(2, 0, 0), (0, 1, 1)]);
        // A hand that is not quite still selects one and moves nothing.
        click_with(screen, "cell-2-0".into(), Modifiers::none(), cx);
        screen.press(&["delete"], cx);
        screen.wait(cx, |session| cells(session, GROUP, FRONT) == [(0, 1, 1)]);
    });
}

fn fill_row_or_column() {
    in_fixtures("story-fill", |screen, cx| {
        open_group(screen, cx);
        click(screen, "cell-2-1", cx);
        screen.click("fill-left", cx);
        click(screen, "#1", cx);
        screen.press(&["enter"], cx);
        // From right to left, over what is there. The last one does not fit.
        screen.wait(cx, |session| {
            cells(session, GROUP, DIMMERS) == [(0, 1, 2), (1, 1, 1), (2, 1, 0)]
        });
        assert!(screen.session.read_with(cx, |session, _| session.notice.is_some()));

        // Another group gives exactly the heads that it has.
        let head = |x, head| GroupHead { x, y: 0, fixture: DIMMERS, head };
        let other = FixtureGroup {
            name: "Two".into(),
            width: 2,
            height: 1,
            heads: vec![head(0, 3), head(1, 1)],
        };
        let mut cleared =
            screen.session.read_with(cx, |session, _| session.now().show.groups[&GROUP].clone());
        cleared.heads.clear();
        let commands =
            vec![Command::PutGroup(GroupId(70), other), Command::PutGroup(GROUP, cleared)];
        apply(screen, commands, cx);
        screen.wait(cx, |session| session.now().show.groups.contains_key(&GroupId(70)));
        click(screen, "cell-2-1", cx);
        screen.click("fill-left", cx);
        click(screen, "all of group 70", cx);
        screen.press(&["enter"], cx);
        screen.wait(cx, |session| cells(session, GROUP, DIMMERS) == [(1, 1, 1), (2, 1, 3)]);
    });
}

/// Opens the list of channel groups.
fn in_channel_groups(name: &str, story: impl Fn(&Screen, &mut TestAppContext) + RefUnwindSafe) {
    in_fixtures(name, |screen, cx| {
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            window.within("fixture-lists").click(1_usize, cx);
        })
        .unwrap();
        story(screen, cx);
    });
}

fn channel_groups(session: &Session) -> Vec<ChannelsGroup> {
    session.now().show.channels_groups.iter().map(|(_, group)| group.clone()).collect()
}

/// Two groups with the first channel of the dimmers.
/// Where the faders of these groups are.
const LEVEL: u8 = 99;

fn add_two_groups(screen: &Screen, cx: &mut TestAppContext) {
    let commands = ["Reds", "Blues"].into_iter().enumerate().map(|(id, name)| {
        let group = ChannelsGroup {
            name: name.into(),
            channels: vec![(DIMMERS, 0)],
            level: LEVEL,
            ..ChannelsGroup::default()
        };
        Command::PutChannelsGroup(ChannelsGroupId(id as u32), group)
    });
    apply(screen, commands.collect(), cx);
    screen.wait(cx, |session| channel_groups(session).len() == 2);
}

fn add_channel_group() {
    in_channel_groups("story-channel-group", |screen, cx| {
        add_two_groups(screen, cx);
        screen.click("add-fixture", cx);
        screen.write("Dim", cx);
        screen.click("expand-all", cx);
        click(screen, "tick-channel-1-0", cx);
        click(screen, "tick-channel-1-1", cx);
        click(screen, "tick-channel-1-0", cx);
        screen.click("take", cx);
        let names = |session: &Session| -> Vec<_> {
            channel_groups(session).into_iter().map(|group| group.name).collect()
        };
        screen.wait(cx, |session| names(session) == ["Reds", "Blues", "Dim"]);
        let group = screen.session.read_with(cx, |session, _| channel_groups(session).remove(2));
        assert_eq!(group.channels, [(DIMMERS, 1)]);
        // It is selected, so that it can be changed at once.
        screen.click("properties", cx);
        type_into(screen, "channel-group-name", "Dimmers", cx);
        click(screen, "tick-channel-1-0", cx);
        screen.click("take", cx);
        screen.wait(cx, |session| {
            let group = &channel_groups(session)[2];
            group.name == "Dimmers" && group.channels == [(DIMMERS, 0), (DIMMERS, 1)]
        });
        // The position of its fader is no part of the window.
        click(screen, "channel-group #0", cx);
        screen.click("properties", cx);
        type_into(screen, "channel-group-name", "Warm", cx);
        screen.click("take", cx);
        screen.wait(cx, |session| names(session) == ["Warm", "Blues", "Dimmers"]);
        let level = screen.session.read_with(cx, |session, _| channel_groups(session)[0].level);
        assert_eq!(level, LEVEL);
    });
}

fn channel_group_same_type() {
    in_channel_groups("story-channel-group-type", |screen, cx| {
        add_twin(screen, cx);
        // The same lamp in another mode, where QLC+ does not tick anything either.
        let commands = screen.session.read_with(cx, |session, _| {
            let show = &session.now().show;
            let mut other = show.fixtures[&FRONT].clone();
            let mut def = (*show.definitions[&other.def]).clone();
            let mut mode = def.mode(&other.mode).unwrap().clone();
            mode.name = "Other".into();
            other.mode.clone_from(&mode.name);
            other.address = 300;
            def.modes.push(mode);
            vec![
                Command::PutDefinition(Arc::new(def)),
                Command::PutFixture(FixtureId(TWIN.0 + 1), other),
            ]
        });
        apply(screen, commands, cx);
        screen.settle(cx);
        for (name, channel, key) in [("Fronts", 1, None), ("Again", 0, Some("space"))] {
            screen.click("add-fixture", cx);
            screen.write(name, cx);
            if key.is_none() {
                // The next window still has it.
                screen.click("for-type", cx);
            }
            screen.click("fixture 0", cx);
            match key {
                None => click(screen, "tick-channel-0-1", cx),
                Some(key) => {
                    click(screen, "channel 0 0", cx);
                    screen.press(&[key], cx);
                }
            }
            screen.click("take", cx);
            screen.wait(cx, |session| {
                let groups = channel_groups(session);
                let group = groups.iter().find(|group| group.name == name);
                group.is_some_and(|it| it.channels == [(FRONT, channel), (TWIN, channel)])
            });
        }
    });
}

fn channel_group_input() {
    in_channel_groups("story-channel-group-input", |screen, cx| {
        let used = |value, cx: &mut TestAppContext| {
            let used = ControlUsed { universe: 1, channel: 7, value, name: None };
            screen.session.update(cx, |_, cx| cx.emit(used));
            cx.run_until_parked();
        };
        let input = |session: &Session| channel_groups(session)[0].input;
        let reds = ChannelsGroup {
            name: "Reds".into(),
            channels: vec![(FRONT, 1)],
            ..ChannelsGroup::default()
        };
        apply(screen, vec![Command::PutChannelsGroup(ChannelsGroupId(0), reds)], cx);
        screen.wait(cx, |session| !channel_groups(session).is_empty());
        click(screen, "channel-group #0", cx);
        screen.click("properties", cx);
        screen.click("group-input-detect", cx);
        used(99, cx);
        screen.click("take", cx);
        screen.wait(cx, |session| input(session) == Some(GroupInput { universe: 1, channel: 7 }));
        screen.click("Functions", cx);
        screen.click(row(PALETTES), cx);
        view(screen, 0, cx);
        screen.click(("scene-group", 0_usize), cx);
        screen.wait(cx, |session| {
            let scene = session.now().show.functions[&PALETTES].scene().unwrap();
            !scene.channels_groups.is_empty()
        });
        view(screen, 1, cx);
        used(120, cx);
        // The value is taken when the fader rests.
        cx.executor().advance_clock(Duration::from_secs(2));
        screen.wait(cx, |session| value(session, (FRONT, 1)) == Some(120));
        screen.click("Fixtures", cx);
        click(screen, "channel-group #0", cx);
        screen.click("properties", cx);
        screen.click("group-input-no-control", cx);
        screen.click("take", cx);
        screen.wait(cx, |session| input(session).is_none());
    });
}

fn order_channel_groups() {
    in_channel_groups("story-channel-group-order", |screen, cx| {
        add_two_groups(screen, cx);
        let is_first = |session: &Session, name| channel_groups(session)[0].name == name;
        click(screen, "channel-group #1", cx);
        screen.click("up", cx);
        screen.wait(cx, |session| is_first(session, "Blues"));
        // It stays selected.
        screen.click("down", cx);
        screen.wait(cx, |session| is_first(session, "Reds"));
    });
}

fn delete_channel_group() {
    in_channel_groups("story-delete-channel-group", |screen, cx| {
        add_two_groups(screen, cx);
        click(screen, "channel-group #0", cx);
        screen.press(&["delete"], cx);
        screen.wait(cx, |session| channel_groups(session).len() == 1);
        screen.session.read_with(cx, |session, _| {
            assert!(session.now().show.fixtures.contains_key(&DIMMERS));
            assert_eq!(channel_groups(session)[0].name, "Blues");
        });
        // What is selected later stays, even after a window that changed nothing.
        add_two_groups(screen, cx);
        click(screen, "channel-group #0", cx);
        screen.click("properties", cx);
        screen.click("take", cx);
        screen.settle(cx);
        click(screen, "channel-group #1", cx);
        screen.click("up", cx);
        screen.settle(cx);
        screen.press(&["delete"], cx);
        screen.wait(cx, |session| channel_groups(session).len() == 1);
        let left = screen.session.read_with(cx, |session, _| channel_groups(session).remove(0));
        assert_eq!(left.name, "Reds");
    });
}

fn start_with_project() {
    started_with(&["--open"], "story-start-project", |screen, cx| {
        let open = screen.session.read_with(cx, |session, _| session.now().project.clone());
        assert_eq!(open, std::path::absolute(project()).ok());
    });
}

fn start_operating() {
    started_with(&["--operate"], "story-start-operating", |screen, cx| {
        screen.wait(cx, |session| session.now().live.operating);
        // It is only about the start.
        screen.click("mode", cx);
        screen.wait(cx, |session| !session.now().live.operating);
        screen.settle(cx);
        assert!(!screen.session.read_with(cx, |session, _| session.now().live.operating));
    });
}

fn start_kiosk() {
    started_with(&["--kiosk"], "story-start-kiosk", |screen, cx| {
        let operates = |session: &Session| session.now().live.operating;
        screen.wait(cx, operates);
        assert!(is_there(screen, "console", cx));
        for name in ["mode", "save", "open", "undo", "Functions", "Simple Desk"] {
            assert!(!is_there(screen, name, cx), "{name}");
        }
        // Nobody there can do anything about parts that are missing.
        screen.wait(cx, |session| session.losses.is_some());
        assert!(!is_there(screen, "dismiss-losses", cx));
        // No key leads out of it either.
        let number = screen.session.read_with(cx, |session, _| session.now().number);
        screen.press(&["main-z", "main-shift-s", "main-a", "delete"], cx);
        screen.settle(cx);
        let now = screen.session.read_with(cx, |session, _| session.now().clone());
        assert!(now.live.operating);
        assert_eq!(now.number, number);
        // QLC+ forgets at the end of a kiosk which frames were collapsed, so this is no edit.
        let songs = |cx: &mut TestAppContext| {
            let height = cx.update_window(screen.window, |_, window, cx| {
                window.render_frame(cx);
                window.find(("widget", 2_usize)).bounds().size.height
            });
            height.unwrap()
        };
        let open = songs(cx);
        for is_open in [false, true] {
            screen.click(("collapse", 2_usize), cx);
            screen.settle(cx);
            assert_eq!(songs(cx) == open, is_open);
        }
        assert_eq!(screen.session.read_with(cx, |session, _| session.now().number), number);
        // Another window can, and then it goes back at once.
        act(screen, LiveAction::Operate(false), cx);
        screen.settle(cx);
        screen.wait(cx, operates);
        console::pads::heads_are_followed(screen, cx);
    });
}

fn kiosk_close_button() {
    started_with(
        &["--kiosk", "--closebutton", "30,40,80,50"],
        "story-kiosk-close",
        |screen, cx| {
            screen.wait(cx, |session| session.now().live.operating);
            cx.update_window(screen.window, |_, window, cx| {
                window.render_frame(cx);
                // From the corner of the console, next to the grand master.
                let place = window.find("close-program").bounds();
                let corner = window.find("console").bounds().origin;
                assert!(corner.x > px(0.0));
                let from_corner = point(px(30.0), px(40.0));
                assert_eq!(place, bounds(corner + from_corner, size(px(80.0), px(50.0))));
            })
            .unwrap();
            // It ends a show that runs, too.
            act(screen, LiveAction::Start(LOOP), cx);
            screen.wait(cx, |session| !session.now().live.active.is_empty());
            screen.click("close-program", cx);
            cx.run_until_parked();
            screen.click("Cancel", cx);
            screen.settle(cx);
            // The safe answer is the one for Enter.
            screen.click("close-program", cx);
            cx.run_until_parked();
            screen.press(&["enter"], cx);
            screen.settle(cx);
            assert!(screen.session.read_with(cx, |session, _| session.status == Status::Connected));
            screen.click("close-program", cx);
            cx.run_until_parked();
            screen.click("Close", cx);
            screen.wait(cx, |session| session.status != Status::Connected);
        },
    );
}
