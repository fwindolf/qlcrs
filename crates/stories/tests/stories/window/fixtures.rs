//! The windows around the fixtures: addresses and another rig.

use std::time::Duration;

use qlcrs_core::Values;

use super::*;

pub fn tests() -> Vec<Test> {
    tests![dip_switches, remap_fixtures, remap_channel, remap_automatically]
}

fn dip_switches() {
    in_fixtures("story-dip-switches", |screen, cx| {
        let switch = |number: usize| ElementId::from(("switch", number));
        let on = |cx: &mut TestAppContext| {
            cx.update_window(screen.window, |_, window, cx| {
                window.render_frame(cx);
                let is_on = |number: &usize| window.find(switch(*number)).checked() == Some(true);
                (1..=10).filter(is_on).collect::<Vec<_>>()
            })
            .unwrap()
        };
        // Only to look something up.
        screen.click("address-tool", cx);
        assert_eq!(on(cx), [1]);
        // No field shows an address that the switches cannot have.
        type_into(screen, "dip-address", "600", cx);
        assert_eq!(on(cx), [10]);
        screen.press(&["backspace"], cx);
        assert_eq!(on(cx), [1, 2, 5, 6]);
        type_into(screen, "dip-address", "200", cx);
        assert_eq!(on(cx), [4, 7, 8]);
        // The picture turns, not the address.
        screen.click("from-right", cx);
        screen.click("upside-down", cx);
        assert_eq!(on(cx), [4, 7, 8]);
        screen.click("take", cx);

        choose_type(screen, "wash", "type Maker/Wash", cx);
        type_into(screen, "address", "200", cx);
        screen.click("dip-switches", cx);
        assert_eq!(on(cx), [4, 7, 8]);
        screen.click(switch(4), cx);
        screen.click(switch(2), cx);
        // The window in front is the one that takes Enter.
        screen.click("dip-address", cx);
        screen.press(&["enter"], cx);
        assert_eq!(add(screen, 1, cx)[0].address + 1, 194);
    });
}

/// Opens the window that exchanges the fixtures, with a folder for the new show.
fn in_remap(
    name: &str,
    story: impl Fn(&Screen, PathBuf, &mut TestAppContext) + std::panic::RefUnwindSafe,
) {
    in_fixtures(name, |screen, cx| {
        let folder = std::env::temp_dir().join(format!("{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        screen.click("remap", cx);
        story(screen, folder.clone(), cx);
        std::fs::remove_dir_all(folder).unwrap();
    });
}

/// Accepts the window and gives the changed show, as the new file has it.
fn remapped(screen: &Screen, folder: PathBuf, cx: &mut TestAppContext) -> Show {
    let file = folder.join("Tour.qxw");
    type_into(screen, "remapped-name", file.to_str().unwrap(), cx);
    screen.click("take", cx);
    screen.wait(cx, |session| session.now().project.as_ref() == Some(&file));
    assert!(!is_there(screen, "connections", cx));
    let show = screen.session.read_with(cx, |session, _| session.now().show.clone());
    let saved = std::fs::read_to_string(&file).unwrap();
    for fixture in show.fixtures.values() {
        assert!(saved.contains(&format!("<Name>{}</Name>", fixture.name)));
    }
    Show::clone(&show)
}

/// Accepts the window in front. The one behind it has a button with the same name.
fn accept_inner(screen: &Screen, field: &'static str, cx: &mut TestAppContext) {
    screen.click(field, cx);
    screen.press(&["enter"], cx);
}

/// A window has the keys again when the one in front of it has faded out.
fn get_keys_back(cx: &mut TestAppContext) {
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
}

/// What the scene with [`FRONT`] sets, by the number of the fixture and the channel.
fn scene(show: &Show) -> Vec<(u32, u16, u8)> {
    let values: &Values = &show.functions[&PALETTES].scene().unwrap().values;
    let all = values.iter().flat_map(|(fixture, channels)| {
        channels.iter().map(|(&channel, &value)| (fixture.0, channel, value))
    });
    all.collect()
}

fn remap_fixtures() {
    in_remap("qlcrs-story-remap", |screen, folder, cx| {
        // A scene with the first and the third dimmer, and a group with both.
        let values = Values::from([(DIMMERS, [(0, 10), (2, 30)].into())]);
        let mut palettes = screen
            .session
            .read_with(cx, |session, _| session.now().show.functions[&PALETTES].clone());
        palettes.kind = FunctionKind::Scene(Scene { values, ..Scene::default() });
        let channels = vec![(DIMMERS, 0), (DIMMERS, 2)];
        let group = ChannelsGroup { channels, ..ChannelsGroup::default() };
        let commands =
            vec![Command::PutFunction(PALETTES, palettes), Command::PutChannelsGroup(REDS, group)];
        apply(screen, commands, cx);
        screen.wait(cx, |session| !session.now().show.channels_groups.is_empty());
        let before = screen.session.read_with(cx, |session, _| session.now().show.clone());

        click(screen, "source-fixture 1", cx);
        screen.click("clone-source", cx);
        // One more that does the same, with fewer channels.
        screen.click("add-target", cx);
        type_into(screen, "dimmer-channels", "2", cx);
        type_into(screen, "fixture-name", "New", cx);
        accept_inner(screen, "dimmer-channels", cx);
        screen.click("connect", cx);

        let show = remapped(screen, folder, cx);
        let names: Vec<_> = show.fixtures.iter().map(|(id, it)| (id.0, it.name.as_str())).collect();
        assert_eq!(names, [(1, "Dimmers"), (2, "Dimmers")]);
        assert_eq!(scene(&show), [(1, 0, 10), (1, 2, 30), (2, 0, 10)]);
        let first = show.channels_groups[0].1.channels.iter().map(|(id, channel)| (id.0, *channel));
        assert_eq!(first.collect::<Vec<_>>(), [(1, 0), (2, 0), (1, 2)]);
        // One undo brings everything back.
        screen.press(&["main-z"], cx);
        screen.wait(cx, |session| session.now().show.fixtures == before.fixtures);
        screen.session.read_with(cx, |session, _| {
            assert_eq!(session.now().show.functions, before.functions);
            assert_eq!(session.now().show.console, before.console);
        });
    });
}

fn remap_channel() {
    lines_are_dragged();
    a_list_scrolls_for_a_line();
    in_remap("qlcrs-story-remap-channel", |screen, folder, cx| {
        screen.click("add-target", cx);
        type_into(screen, "dimmer-channels", "4", cx);
        accept_inner(screen, "dimmer-channels", cx);
        click(screen, "target-fixture 1", cx);
        screen.press(&["right"], cx);
        click(screen, "target-channel 1 3", cx);
        click(screen, "source-fixture 0", cx);
        // A fixture and a channel do not go together.
        screen.click("connect", cx);
        screen.press(&["right"], cx);
        for channel in ["source-channel 0 2", "source-channel 0 1"] {
            click(screen, channel, cx);
            screen.click("connect", cx);
        }
        click(screen, "source-channel 0 2", cx);
        screen.click("disconnect", cx);

        // Nothing takes the place of another file, and the connections stay.
        let other = folder.join("Other.qxw");
        std::fs::write(&other, "other").unwrap();
        for name in [other.clone(), folder.join("none/Tour.qxw")] {
            type_into(screen, "remapped-name", name.to_str().unwrap(), cx);
            screen.click("take", cx);
            assert!(is_there(screen, "told", cx));
            screen.press(&["enter"], cx);
        }
        assert_eq!(std::fs::read_to_string(other).unwrap(), "other");
        // The work is not thrown away by a slip.
        get_keys_back(cx);
        screen.press(&["escape"], cx);
        screen.click("Keep editing", cx);
        click(screen, "target-fixture 1", cx);
        screen.click("remove-target", cx);
        screen.click("Cancel", cx);
        let show = remapped(screen, folder, cx);
        assert_eq!(scene(&show), [(1, 3, 9)]);

        screen.click("remap", cx);
        click(screen, "source-fixture 1", cx);
        screen.click("clone-source", cx);
        assert!(!is_there(screen, "lost", cx));
        screen.click("remove-target", cx);
        screen.click("Delete", cx);
        // Without new fixtures there is nothing to lose.
        get_keys_back(cx);
        screen.press(&["escape"], cx);
        assert!(!is_there(screen, "connections", cx));
        screen.click("remap", cx);
        click(screen, "source-fixture 1", cx);
        screen.click("clone-source", cx);
        screen.press(&["escape"], cx);
        screen.click("Discard", cx);
        assert!(!is_there(screen, "connections", cx));
    });
}

fn lines_are_dragged() {
    in_remap("qlcrs-story-remap-drag", |screen, folder, cx| {
        let drag = |from: &'static str, to: &'static str, cx: &mut TestAppContext| {
            cx.update_window(screen.window, |_, window, cx| {
                window.render_frame(cx);
                window.drag_to(SharedString::from(from), SharedString::from(to), cx);
            })
            .unwrap();
            cx.run_until_parked();
        };
        screen.click("add-target", cx);
        type_into(screen, "dimmer-channels", "4", cx);
        type_into(screen, "fixture-name", "New", cx);
        accept_inner(screen, "dimmer-channels", cx);
        // Only with the tick. If it did connect, the new one would get the old name.
        drag("source-fixture 1", "target-fixture 1", cx);
        screen.click("drag-lines", cx);
        // Escape ends the drag and not the window.
        let from = screen.center(SharedString::from("source-fixture 1"), cx);
        send(screen, MouseDownEvent { position: from, click_count: 1, ..Default::default() }, cx);
        hold_at(screen, from + point(px(20.0), px(0.0)), cx);
        assert!(cx.update(|cx| cx.has_active_drag()));
        screen.press(&["escape"], cx);
        assert!(!cx.update(|cx| cx.has_active_drag()));
        assert!(is_there(screen, "connections", cx) && !is_there(screen, "Discard", cx));
        // A row of the same list and another kind of row take nothing.
        drag("source-fixture 1", "source-fixture 0", cx);
        // A closed fixture opens for a channel that is held on it, not for a fixture.
        let opens_for = |from: &'static str, cx: &mut TestAppContext| {
            let from = screen.center(SharedString::from(from), cx);
            let down = MouseDownEvent { position: from, click_count: 1, ..Default::default() };
            send(screen, down, cx);
            hold_at(screen, from + point(px(20.0), px(0.0)), cx);
            let onto = screen.center(SharedString::from("target-fixture 1"), cx);
            hold_at(screen, onto, cx);
            cx.executor().advance_clock(Duration::from_secs(1));
            let is_open = is_there(screen, SharedString::from("target-channel 1 2"), cx);
            screen.press(&["escape"], cx);
            is_open
        };
        assert!(!opens_for("source-fixture 1", cx));
        click(screen, "source-fixture 1", cx);
        screen.press(&["right"], cx);
        assert!(opens_for("source-channel 1 0", cx));
        drag("source-fixture 1", "target-channel 1 2", cx);
        // From the right to the left, too, and for single channels.
        click(screen, "source-fixture 0", cx);
        screen.press(&["right"], cx);
        drag("target-channel 1 3", "source-channel 0 1", cx);
        let show = remapped(screen, folder.clone(), cx);
        assert_eq!(scene(&show), [(1, 3, 9)]);
        assert!(show.fixtures.values().all(|fixture| fixture.name == "New"));
        // The tick stays for the next time.
        screen.click("remap", cx);
        click(screen, "source-fixture 1", cx);
        screen.click("clone-source", cx);
        screen.click("disconnect", cx);
        assert!(is_there(screen, "lost", cx));
        drag("source-fixture 1", "target-fixture 1", cx);
        assert!(!is_there(screen, "lost", cx));
    });
}

/// Moves there with the left button down.
fn hold_at(screen: &Screen, position: Point<Pixels>, cx: &mut TestAppContext) {
    // The second one reaches what the first one has changed.
    for _ in 0..2 {
        let pressed_button = Some(MouseButton::Left);
        send(screen, MouseMoveEvent { position, pressed_button, ..Default::default() }, cx);
    }
}

fn a_list_scrolls_for_a_line() {
    in_remap("qlcrs-story-remap-edge", |screen, _, cx| {
        let smallest = size(px(860.0), px(520.0));
        VisualTestContext::from_window(screen.window, cx).simulate_resize(smallest);
        screen.click("drag-lines", cx);
        screen.click("clone-others", cx);
        for fixture in ["source-fixture 1", "target-fixture 1"] {
            click(screen, fixture, cx);
            screen.press(&["right"], cx);
        }
        let center =
            |id: &'static str, cx: &mut TestAppContext| screen.center(SharedString::from(id), cx);
        let tops = |cx: &mut TestAppContext| {
            ["source-fixture 1", "target-fixture 1"].map(|id| center(id, cx).y)
        };
        let wait = |cx: &mut TestAppContext| {
            cx.executor().advance_clock(Duration::from_millis(100));
            cx.run_until_parked();
        };
        let from = center("source-fixture 1", cx);
        send(screen, MouseDownEvent { position: from, click_count: 1, ..Default::default() }, cx);
        hold_at(screen, from + point(px(20.0), px(0.0)), cx);
        let gap = cx
            .update_window(screen.window, |_, window, cx| {
                window.render_frame(cx);
                window.find("connections").bounds()
            })
            .unwrap();
        let x = center("target-fixture 1", cx).x;
        let before = tops(cx);
        hold_at(screen, point(x, gap.bottom() - px(5.0)), cx);
        wait(cx);
        let lower = tops(cx);
        assert!(lower[1] < before[1] && lower[0] == before[0], "{before:?} {lower:?}");
        hold_at(screen, point(x, gap.top() + px(5.0)), cx);
        wait(cx);
        assert_eq!(tops(cx), before);
        // Nothing moves any more once the line is gone.
        hold_at(screen, point(x, gap.bottom() - px(5.0)), cx);
        screen.press(&["escape"], cx);
        wait(cx);
        let after = tops(cx);
        wait(cx);
        assert_eq!(tops(cx), after);
    });
}

fn the_wheel_moves_both_lists() {
    in_remap("qlcrs-story-remap-wheel", |screen, _, cx| {
        let smallest = size(px(860.0), px(520.0));
        VisualTestContext::from_window(screen.window, cx).simulate_resize(smallest);
        // Between the lists, the wheel moves both. Above one of them, only that one.
        screen.click("clone-others", cx);
        for fixture in ["source-fixture 1", "target-fixture 1"] {
            click(screen, fixture, cx);
            screen.press(&["right"], cx);
        }
        let rows = ["source-universe 0", "target-universe 0"].map(SharedString::from);
        let tops = |cx: &mut TestAppContext| rows.clone().map(|row| screen.center(row, cx).y);
        let scroll = |at, by: f32, cx: &mut TestAppContext| {
            let delta = ScrollDelta::Pixels(point(px(0.0), px(by)));
            send(screen, ScrollEvent { position: at, delta, ..Default::default() }, cx);
        };
        let (gap, left) = (
            screen.center("connections", cx),
            screen.center(SharedString::from("source-fixture 1"), cx),
        );
        let before = tops(cx);
        scroll(gap, -10.0, cx);
        assert_eq!(tops(cx), before.map(|top| top - px(10.0)));
        scroll(left, -10.0, cx);
        assert_eq!(tops(cx), [before[0] - px(20.0), before[1] - px(10.0)]);
        // Neither goes beyond its first row.
        scroll(gap, 5000.0, cx);
        assert_eq!(tops(cx), before);
    });
}

fn remap_automatically() {
    in_fixtures("story-remap-auto", |screen, cx| {
        let list = export("remap-auto", screen, cx);
        let folder = list.parent().unwrap().to_owned();
        screen.click("remap", cx);
        screen.click("import-targets", cx);
        cx.run_until_parked();
        cx.simulate_path_prompt_response(move |_| Some(vec![list]));
        until_there(screen, "Connect", cx);
        // What the list could not bring is said first.
        assert!(is_there(screen, "told", cx));
        screen.press(&["enter"], cx);
        screen.click("Connect", cx);
        // All addresses are in use now.
        click(screen, "source-fixture 0", cx);
        screen.click("clone-source", cx);
        assert!(is_there(screen, "told", cx));
        screen.press(&["enter"], cx);
        let show = remapped(screen, folder.clone(), cx);
        let front = show.fixtures.iter().find(|(_, fixture)| fixture.name == "Front").unwrap();
        assert_eq!(scene(&show), [(front.0.0, 1, 9)]);
        std::fs::remove_dir_all(folder).unwrap();
    });
    the_wheel_moves_both_lists();
    in_remap("qlcrs-story-remap-others", |screen, folder, cx| {
        // All tools have room in the smallest window.
        let smallest = size(px(860.0), px(520.0));
        VisualTestContext::from_window(screen.window, cx).simulate_resize(smallest);
        cx.run_until_parked();
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            let list = window.find("connections").bounds();
            assert!(window.find("disconnect").bounds().bottom() <= list.bottom());
        })
        .unwrap();
        let before = screen.session.read_with(cx, |session, _| session.now().show.clone());
        // One lamp is exchanged, and all others stay.
        screen.click("add-target", cx);
        type_into(screen, "dimmer-channels", "2", cx);
        type_into(screen, "fixture-name", "New", cx);
        type_into(screen, "address", "400", cx);
        accept_inner(screen, "dimmer-channels", cx);
        // It would take the name of the old one.
        screen.click("take-names", cx);
        click(screen, "source-fixture 1", cx);
        screen.click("connect", cx);
        screen.click("clone-others", cx);
        let show = remapped(screen, folder, cx);
        let names = |show: &Show| -> BTreeSet<_> {
            show.fixtures.values().map(|it| (it.address, it.name.clone())).collect()
        };
        let mut expected = names(&before);
        expected.retain(|(_, name)| *name != before.fixtures[&DIMMERS].name);
        expected.insert((399, "New".into()));
        assert_eq!(names(&show), expected);
    });
}
