//! Simple Desk, with its cue stacks.

use qlcrs_core::{
    ButtonAction, CuePlayback, CueStack, CueStackId, DmxChannel, SliderDrives, Speed, Values,
    Widget, WidgetId, WidgetKind,
};

use super::console::editing::fill;
use super::console::editing::properties::choose;
use super::console::{button, center, down, place, slider, toggle, up, widget};
use super::*;
use crate::editors::pick;

pub fn tests() -> Vec<Test> {
    tests![
        desk_channel,
        desk_reset_channel,
        desk_reset_universe,
        desk_universe_page,
        desk_by_fixture,
        desk_shows_output,
        desk_channel_groups,
        stack_record_cue,
        stack_edit_cue,
        stack_order,
        stack_play,
        stack_playback_fader,
        stack_flash,
        stack_clone,
        dump_to_new_scene,
        dump_to_existing_scene,
        dump_some_channels,
        dump_to_widget,
    ]
}

const STACK: CueStackId = CueStackId(0);
/// The first dimmers of [`DIMMERS`].
const ONE: DmxChannel = DmxChannel(0);
const TWO: DmxChannel = DmxChannel(1);

fn on_desk(name: &str, story: impl Fn(&Screen, &mut TestAppContext) + RefUnwindSafe) {
    in_window(name, |screen, cx| {
        screen.click("Simple Desk", cx);
        story(screen, cx);
    });
}

fn part(kind: &str, what: &str, number: u32) -> SharedString {
    format!("desk-{kind}-{what}-{number}").into()
}

fn cue_part(row: usize, column: &str) -> SharedString {
    format!("desk-cue-{row}-{column}").into()
}

/// Types into the field above a fader.
fn type_value(screen: &Screen, channel: DmxChannel, value: &str, cx: &mut TestAppContext) {
    screen.click(part("channel", "value", channel.0), cx);
    screen.write(value, cx);
    screen.press(&["enter"], cx);
}

fn type_in_cue(screen: &Screen, row: usize, column: &str, text: &str, cx: &mut TestAppContext) {
    let cell = cue_part(row, column);
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.double_click(cell, cx);
    })
    .unwrap();
    screen.press(&["main-a"], cx);
    screen.write(text, cx);
    screen.press(&["enter"], cx);
}

/// Pulls a fader from its handle at the bottom to its middle.
fn pull(screen: &Screen, fader: SharedString, cx: &mut TestAppContext) {
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        let fader = window.find(fader).bounds();
        let at = |part| point(fader.center().x, fader.top() + fader.size.height * part);
        window.drag(at(0.95), at(0.5), cx);
    })
    .unwrap();
}

fn held(session: &Session) -> Vec<(u32, u8)> {
    let values = &session.now().simple_desk.values;
    values.iter().map(|(channel, value)| (channel.0, *value)).collect()
}

/// What the first two dimmers get, whoever sends it.
fn light(session: &Session) -> [u8; 2] {
    session.mirror.frames.first().map_or([0, 0], |frame| [frame[0], frame[1]])
}

fn cues(session: &Session) -> Vec<(&str, Vec<u8>)> {
    let cues = session.now().show.cue_stacks.get(&STACK).map_or(&[][..], |stack| &stack.cues);
    cues.iter().map(|cue| (&*cue.name, cue.values.values().copied().collect())).collect()
}

fn playback(session: &Session) -> CuePlayback {
    session.now().simple_desk.playbacks.get(&STACK).copied().unwrap_or_default()
}

/// Two cues, with the first dimmer at 100 and at 200. Nothing is held.
fn with_cues(name: &str, story: impl Fn(&Screen, &mut TestAppContext) + RefUnwindSafe) {
    on_desk(name, |screen, cx| {
        for (place, value) in [(1, "100"), (2, "200")] {
            type_value(screen, ONE, value, cx);
            screen.wait(cx, |session| held(session) == [(0, value.parse().unwrap())]);
            screen.click("desk-record", cx);
            screen.wait(cx, |session| cues(session).len() == place);
        }
        screen.click("desk-reset", cx);
        screen.wait(cx, |session| held(session).is_empty());
        story(screen, cx);
    });
}

fn desk_channel() {
    on_desk("story-desk-channel", |screen, cx| {
        pull(screen, part("channel", "fader", 0), cx);
        screen.wait(cx, |session| matches!(held(session)[..], [(0, 100..=160)]));
        type_value(screen, TWO, "70", cx);
        screen.wait(cx, |session| light(session)[1] == 70);
        // Passing by with Tab holds nothing.
        screen.click(part("channel", "value", 1), cx);
        screen.press(&["tab", "tab", "escape"], cx);
        screen.settle(cx);
        screen.session.read_with(cx, |session, _| assert_eq!(held(session).len(), 2));
    });
}

fn desk_reset_channel() {
    on_desk("story-desk-reset", |screen, cx| {
        type_value(screen, ONE, "50", cx);
        type_value(screen, TWO, "70", cx);
        screen.wait(cx, |session| held(session) == [(0, 50), (1, 70)]);
        screen.click(part("channel", "reset", 0), cx);
        screen.wait(cx, |session| held(session) == [(1, 70)] && light(session) == [0, 70]);
    });
}

fn desk_reset_universe() {
    on_desk("story-desk-reset-all", |screen, cx| {
        type_value(screen, ONE, "50", cx);
        type_value(screen, TWO, "70", cx);
        screen.wait(cx, |session| held(session).len() == 2);
        screen.click("desk-reset", cx);
        screen.wait(cx, |session| held(session).is_empty() && light(session) == [0, 0]);
    });
}

fn desk_universe_page() {
    on_desk("story-desk-page", |screen, cx| {
        screen.click("desk-forward", cx);
        assert!(!is_there(screen, part("channel", "fader", 0), cx));
        type_value(screen, DmxChannel(32), "7", cx);
        screen.wait(cx, |session| held(session) == [(32, 7)]);
        // The next universe begins with its first page.
        choose(screen, "desk-universe", 1, cx);
        type_value(screen, DmxChannel(512 + 10), "9", cx);
        screen.wait(cx, |session| held(session) == [(32, 7), (522, 9)]);
    });
}

fn desk_by_fixture() {
    on_desk("story-desk-fixtures", |screen, cx| {
        // The fixture at address 101, which is not on the first page.
        assert!(!is_there(screen, part("channel", "fader", 100), cx));
        screen.click("desk-view", cx);
        type_value(screen, DmxChannel(100), "9", cx);
        screen.wait(cx, |session| held(session) == [(100, 9)]);
        assert!(!is_there(screen, part("channel", "fader", 4), cx), "no fixture is there");
    });
}

fn desk_shows_output() {
    on_desk("story-desk-output", |screen, cx| {
        let shown = |cx: &mut TestAppContext| {
            cx.update_window(screen.window, |_, window, cx| {
                window.render_frame(cx);
                window.find(part("channel", "value", 0)).label().unwrap_or_default().to_string()
            })
            .unwrap()
        };
        assert!(shown(cx).ends_with("value 0"), "{}", shown(cx));
        let show = screen.session.read_with(cx, |session, _| session.now().show.clone());
        let values = [(DIMMERS, [(0, 33)].into())].into();
        let kind = FunctionKind::Scene(Scene { values, ..Scene::default() });
        let lit = Function { name: "Lit".into(), kind, ..show.functions[&PALETTES].clone() };
        apply(screen, vec![Command::PutFunction(BLANK, lit)], cx);
        act(screen, LiveAction::Start(BLANK), cx);
        screen.wait(cx, |session| light(session)[0] == 33);
        assert!(shown(cx).ends_with("value 33"), "{}", shown(cx));
    });
}

fn desk_channel_groups() {
    on_desk("story-desk-groups", |screen, cx| {
        let channels = vec![(DIMMERS, 0), (DIMMERS, 1)];
        let group = ChannelsGroup { name: "Both".into(), channels, level: 0, input: None };
        apply(screen, vec![Command::PutChannelsGroup(REDS, group)], cx);
        screen.wait(cx, |session| !session.now().show.channels_groups.is_empty());
        turn_to(screen, "desk-tabs", 1, cx);
        pull(screen, part("group", "fader", REDS.0), cx);
        screen.wait(
            cx,
            |session| matches!(held(session)[..], [(0, one @ 100..=160), (1, two)] if one == two),
        );
        screen.click(part("group", "reset", REDS.0), cx);
        screen.wait(cx, |session| {
            held(session).is_empty() && session.now().simple_desk.groups.is_empty()
        });
    });
}

fn stack_record_cue() {
    with_cues("story-stack-record", |screen, cx| {
        screen.session.read_with(cx, |session, _| {
            assert_eq!(cues(session), [("Cue 1", vec![100]), ("Cue 2", vec![200])]);
        });
        // What is still typed above a fader is in the next one.
        screen.click(part("channel", "value", 1), cx);
        screen.press(&["main-a"], cx);
        screen.write("80", cx);
        screen.click("desk-record", cx);
        screen.wait(cx, |session| cues(session).get(2) == Some(&("Cue 3", vec![80])));
        // They are of the first playback only.
        screen.click(part("playback", "select", 1), cx);
        assert!(!is_there(screen, cue_part(0, "Name"), cx));
    });
}

fn stack_edit_cue() {
    with_cues("story-stack-edit", |screen, cx| {
        type_in_cue(screen, 0, "Name", "Calm", cx);
        screen.wait(cx, |session| cues(session)[0].0 == "Calm");
        // A time is for all that are selected.
        screen.click(cue_part(0, "Name"), cx);
        screen.press(&["main-a"], cx);
        type_in_cue(screen, 1, "Fade In", "2s", cx);
        // They also stay selected when Tab goes on to the next time.
        screen.press(&["main-a"], cx);
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            window.double_click(cue_part(1, "Fade In"), cx);
        })
        .unwrap();
        screen.press(&["tab", "main-a"], cx);
        screen.write("3s", cx);
        screen.press(&["enter"], cx);
        let speed = Speed { fade_in: 2000, fade_out: 0, duration: 5000 };
        screen.wait(cx, |session| {
            session.now().show.cue_stacks[&STACK].cues.iter().all(|cue| cue.speed == speed)
        });
        // The faders show the cue, and change it.
        screen.click("desk-edit", cx);
        screen.click(cue_part(0, "Name"), cx);
        screen.wait(cx, |session| held(session) == [(0, 100)]);
        type_value(screen, TWO, "70", cx);
        screen.wait(cx, |session| cues(session)[0].1 == [100, 70]);
        // Also after an undo, and after the cue is gone.
        screen.press(&["main-z"], cx);
        screen.wait(cx, |session| held(session) == [(0, 100)]);
        screen.click("desk-delete", cx);
        screen.wait(cx, |session| cues(session).len() == 1 && held(session) == [(0, 200)]);
        screen.press(&["main-z"], cx);
        screen.wait(cx, |session| cues(session).len() == 2);
        screen.click(cue_part(0, "Name"), cx);
        screen.wait(cx, |session| held(session) == [(0, 100)]);
        screen.click(cue_part(1, "Name"), cx);
        screen.wait(cx, |session| held(session) == [(0, 200)]);
        screen.click(part("channel", "reset", 0), cx);
        screen.wait(cx, |session| cues(session)[1].1.is_empty());
    });
}

fn stack_order() {
    with_cues("story-stack-order", |screen, cx| {
        let names = |wanted: &'static [&str]| {
            move |session: &Session| {
                cues(session).into_iter().map(|(name, _)| name).collect::<Vec<_>>() == wanted
            }
        };
        let (from, to) =
            (center(screen, cue_part(0, "Name"), cx), center(screen, cue_part(1, "Name"), cx));
        cx.update_window(screen.window, |_, window, cx| window.drag(from, to, cx)).unwrap();
        screen.wait(cx, names(&["Cue 2", "Cue 1"]));
        // It is selected now, so it goes back with the button.
        screen.click("desk-up", cx);
        screen.wait(cx, names(&["Cue 1", "Cue 2"]));
        screen.click(cue_part(0, "Name"), cx);
        screen.press(&["delete"], cx);
        screen.wait(cx, names(&["Cue 2"]));
        screen.press(&["main-z"], cx);
        screen.wait(cx, names(&["Cue 1", "Cue 2"]));
        for (row, modifiers) in [(0, Modifiers::none()), (1, CTRL)] {
            click_with(screen, cue_part(row, "Name").to_string(), modifiers, cx);
        }
        screen.press(&["delete"], cx);
        screen.wait(cx, names(&[]));
        screen.press(&["main-z"], cx);
        screen.wait(cx, names(&["Cue 1", "Cue 2"]));
    });
}

fn stack_play() {
    with_cues("story-stack-play", |screen, cx| {
        for (button, value) in
            [("desk-next", 100), ("desk-next", 200), ("desk-previous", 100), ("desk-stop", 0)]
        {
            screen.click(button, cx);
            screen.wait(cx, |session| light(session)[0] == value);
        }
    });
}

fn stack_playback_fader() {
    with_cues("story-stack-fader", |screen, cx| {
        pull(screen, part("playback", "fader", 0), cx);
        screen.wait(cx, |session| {
            playback(session).cue == Some(0) && (30..=70).contains(&light(session)[0])
        });
        screen.click(part("playback", "value", 0), cx);
        screen.write("0", cx);
        screen.press(&["enter"], cx);
        screen.wait(cx, |session| playback(session).cue.is_none() && light(session)[0] == 0);
    });
}

fn stack_flash() {
    with_cues("story-stack-flash", |screen, cx| {
        let flash = center(screen, part("playback", "flash", 0), cx);
        down(screen, flash, cx);
        screen.wait(cx, |session| light(session)[0] == 100);
        up(screen, flash, cx);
        screen.wait(cx, |session| light(session)[0] == 0);
    });
}

fn stack_clone() {
    with_cues("story-stack-clone", |screen, cx| {
        screen.click("desk-clone", cx);
        fill(screen, "clone-to", "3", cx);
        screen.click("take", cx);
        let cues_of = |session: &Session, id| {
            let stacks = &session.now().show.cue_stacks;
            stacks.get(&CueStackId(id)).cloned().unwrap_or_else(CueStack::default)
        };
        screen.wait(cx, |session| {
            cues_of(session, 2).cues.len() == 2 && cues_of(session, 2) == cues_of(session, 0)
        });
    });
}

/// Plays a scene that sets two of the first three dimmers, and opens the window for it.
fn on_lit_stage(name: &str, story: impl Fn(&Screen, &mut TestAppContext) + RefUnwindSafe) {
    in_window(name, |screen, cx| {
        let values = Values::from([(DIMMERS, [(0, 200), (1, 0), (2, 50)].into())]);
        let scene = screen.session.read_with(cx, |session, _| {
            let kind = FunctionKind::Scene(Scene { values, ..Scene::default() });
            let palettes = &session.now().show.functions[&PALETTES];
            Function { name: "Lit".into(), kind, ..palettes.clone() }
        });
        apply(screen, vec![Command::PutFunction(BLANK, scene)], cx);
        watch(screen, cx);
        act(screen, LiveAction::Start(BLANK), cx);
        screen.wait(cx, |session| on_stage(session) == Some(200));
        story(screen, cx);
    });
}

fn open_dump(screen: &Screen, cx: &mut TestAppContext) {
    screen.press(&["main-d"], cx);
    until_there(screen, "dump-name", cx);
}

/// The dimmers in the scene with this name.
fn kept(session: &Session, name: &str) -> Option<BTreeMap<u16, u8>> {
    let mut all = session.now().show.functions.values();
    let scene = all.find(|function| function.name == name)?.scene()?;
    Some(scene.values.get(&DIMMERS).cloned().unwrap_or_default())
}

fn dump_to_new_scene() {
    on_lit_stage("story-dump-new", |screen, cx| {
        // In a show, too.
        screen.click("mode", cx);
        screen.wait(cx, |session| session.now().live.operating);
        act(screen, LiveAction::Start(BLANK), cx);
        screen.wait(cx, |session| on_stage(session) == Some(200));
        open_dump(screen, cx);
        screen.write("Kept", cx);
        screen.press(&["enter"], cx);
        screen.wait(cx, |session| kept(session, "Kept").is_some());
        screen.session.read_with(cx, |session, _| {
            let dimmers = kept(session, "Kept").unwrap();
            assert_eq!([0, 1, 2, 3].map(|at| dimmers.get(&at).copied()), [200, 0, 50, 0].map(Some));
            let show = &session.now().show;
            let scene = show.functions.values().find(|it| it.name == "Kept").unwrap();
            let fixtures: Vec<_> = scene.scene().unwrap().values.keys().collect();
            assert_eq!(fixtures, show.fixtures.keys().collect::<Vec<_>>());
        });
        screen.click("undo", cx);
        screen.wait(cx, |session| kept(session, "Kept").is_none());
    });
}

fn dump_to_existing_scene() {
    on_lit_stage("story-dump-over", |screen, cx| {
        let old = Values::from([(DIMMERS, [(0, 1), (2, 1)].into())]);
        let scene = screen.session.read_with(cx, |session, _| {
            let kind = FunctionKind::Scene(Scene { values: old, ..Scene::default() });
            Function { name: "Older".into(), kind, ..session.now().show.functions[&BLANK].clone() }
        });
        let older = FunctionId(61);
        apply(screen, vec![Command::PutFunction(older, scene)], cx);
        screen.wait(cx, |session| kept(session, "Older").is_some());
        open_dump(screen, cx);
        screen.click("dump-over", cx);
        pick(screen, "Older", cx);
        // Its channels are ticked.
        screen.click("take", cx);
        let wanted = BTreeMap::from([(0, 200), (2, 50)]);
        screen.wait(cx, |session| kept(session, "Older").as_ref() == Some(&wanted));
        // Or a new one after all.
        act(screen, LiveAction::Stop(BLANK), cx);
        screen.wait(cx, |session| on_stage(session) == Some(0));
        // The dialogs fade out.
        cx.executor().advance_clock(Duration::from_secs(1));
        open_dump(screen, cx);
        screen.click("dump-over", cx);
        pick(screen, "Older", cx);
        screen.click("dump-new", cx);
        let count = screen.session.read_with(cx, |session, _| session.now().show.functions.len());
        screen.click("take", cx);
        screen.wait(cx, |session| session.now().show.functions.len() == count + 1);
        screen.session.read_with(cx, |session, _| assert_eq!(kept(session, "Older"), Some(wanted)));
    });
}

fn dump_some_channels() {
    on_lit_stage("story-dump-some", |screen, cx| {
        open_dump(screen, cx);
        screen.write("Chosen", cx);
        screen.click("dump-some", cx);
        // Nothing is ticked yet.
        screen.press(&["enter"], cx);
        assert!(is_there(screen, "dump-name", cx));
        screen.click(SharedString::from(format!("tick {}", DIMMERS.0)), cx);
        screen.click("take", cx);
        let all = BTreeMap::from([(0, 200), (1, 0), (2, 50), (3, 0)]);
        screen.wait(cx, |session| kept(session, "Chosen").as_ref() == Some(&all));
        // The choice stays for the next time.
        open_dump(screen, cx);
        screen.write("Lit only", cx);
        screen.click("only-lit", cx);
        screen.click("take", cx);
        let lit = BTreeMap::from([(0, 200), (2, 50)]);
        screen.wait(cx, |session| kept(session, "Lit only").as_ref() == Some(&lit));
    });
}

fn dump_to_widget() {
    const BUTTON: WidgetId = WidgetId(102);
    const SLIDER: WidgetId = WidgetId(103);
    const DARK: WidgetId = WidgetId(104);
    on_lit_stage("story-dump-to", |screen, cx| {
        let drives = SliderDrives::Function { function: None, flash: None };
        let fader = widget(place(200, 50, 60, 200), WidgetKind::Slider(slider(drives)));
        let widgets = [
            (BUTTON, toggle(10, LOOP)),
            (SLIDER, fader),
            (DARK, button(80, ButtonAction::Blackout)),
        ];
        let widgets = widgets.map(|(id, it)| Command::PutWidget(id, Widget { parent: None, ..it }));
        apply(screen, widgets.to_vec(), cx);
        screen.wait(cx, |session| session.now().show.console.contains_key(&DARK));
        let started = |session: &Session, id| {
            let show = &session.now().show;
            let widget = &show.console[&id];
            let function = widget.function().and_then(|id| show.functions.get(&id));
            function.map(|function| (function.name.clone(), widget.caption.clone()))
        };
        for (kind, name, id) in
            [("add-to-button", "To button", BUTTON), ("add-to-slider", "To slider", SLIDER)]
        {
            open_dump(screen, cx);
            screen.write(name, cx);
            // What was ticked in another list is forgotten.
            let (other, hidden) = match id == BUTTON {
                true => ("add-to-slider", SLIDER),
                false => ("add-to-button", BUTTON),
            };
            screen.click(other, cx);
            screen.click(("dump-target", hidden.0 as usize), cx);
            let before = screen.session.read_with(cx, |session, _| started(session, hidden));
            screen.click(kind, cx);
            // It starts no function.
            assert!(!is_there(screen, ("dump-target", DARK.0 as usize), cx));
            screen.click(("dump-target", id.0 as usize), cx);
            screen.click("take", cx);
            let wanted = Some((name.to_owned(), name.to_owned()));
            screen.wait(cx, |session| started(session, id) == wanted);
            let after = screen.session.read_with(cx, |session, _| started(session, hidden));
            assert_eq!(after, before);
        }
        open_dump(screen, cx);
        screen.write("To chaser", cx);
        screen.click("add-to-chaser", cx);
        screen.click(("dump-target", LOOP.0 as usize), cx);
        screen.click("take", cx);
        screen.wait(cx, |session| {
            let show = &session.now().show;
            let last = show.functions[&LOOP].children().last().map(|id| &show.functions[id]);
            last.is_some_and(|scene| scene.name == "To chaser")
        });
        // The chaser stays ticked for the next time, but not in another project.
        open_dump(screen, cx);
        assert!(is_there(screen, "dump-ticked", cx));
        screen.press(&["escape"], cx);
        let copy = std::env::temp_dir().join(format!("qlcrs-dump-{}.qxw", std::process::id()));
        std::fs::copy(project(), &copy).unwrap();
        screen.session.update(cx, |session, cx| session.open(copy.clone(), cx));
        screen.wait(cx, |session| session.now().project.as_ref() == Some(&copy));
        open_dump(screen, cx);
        assert!(!is_there(screen, "dump-ticked", cx));
        std::fs::remove_file(copy).unwrap();
    });
}
