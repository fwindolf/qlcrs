//! The window of the monitor, which shows what goes out.

use gpui_kit::AnyWindowHandle;
use qlcrs_api::Request;
use qlcrs_core::{DmxChannel, Monitor, SimpleDeskAction};

use super::console::editing::fill;
use super::*;

pub fn tests() -> Vec<Test> {
    tests![monitor_channels, monitor_numbering, monitor_units, monitor_universe, monitor_font,]
}

/// The first argument is the main window, the second one the monitor.
fn monitored(name: &str, story: impl Fn(&Screen, &Screen, &mut TestAppContext) + RefUnwindSafe) {
    in_window(name, |screen, cx| {
        screen.click("monitor", cx);
        let window = other_window(screen, cx);
        let (app, session) = (screen.app.clone(), screen.session.clone());
        let monitor = Screen { window, app, session };
        screen.wait(cx, |session| !session.mirror.frames.is_empty());
        story(screen, &monitor, cx);
    });
}

fn other_window(screen: &Screen, cx: &mut TestAppContext) -> AnyWindowHandle {
    cx.run_until_parked();
    let all = cx.update(|cx| cx.windows());
    let mut others = all.into_iter().filter(|window| *window != screen.window);
    let found = others.next().expect("the monitor is open");
    assert!(others.next().is_none(), "there is only one");
    found
}

/// What it says about a channel, counted from 0.
fn channel(monitor: &Screen, fixture: FixtureId, offset: usize, cx: &mut TestAppContext) -> String {
    cx.run_until_parked();
    cx.update_window(monitor.window, |_, window, cx| {
        window.render_frame(cx);
        let id = ("monitor-channel", fixture.0 as usize * 512 + offset);
        window.find(id).label().unwrap_or_default().to_string()
    })
    .unwrap()
}

/// Sets the first channel of a fixture, which stays there, and waits until it went out.
fn light(screen: &Screen, fixture: FixtureId, value: u8, cx: &mut TestAppContext) {
    let (universe, address) = place(screen, fixture, cx);
    let values = [(DmxChannel::new(universe, address), value)].into();
    let request = Request::SimpleDesk(SimpleDeskAction::Set(values));
    screen.session.update(cx, |session, cx| session.ask(request, cx));
    screen.wait(cx, |session| {
        let frame = session.mirror.frames.get(usize::from(universe));
        frame.is_some_and(|frame| frame.get(usize::from(address)) == Some(&value))
    });
}

/// The universe and address of a fixture.
fn place(screen: &Screen, fixture: FixtureId, cx: &mut TestAppContext) -> (u16, u16) {
    screen.session.read_with(cx, |session, _| {
        let fixture = &session.now().show.fixtures[&fixture];
        (fixture.universe, fixture.address)
    })
}

fn kept(screen: &Screen, wanted: impl Fn(&Monitor) -> bool, cx: &mut TestAppContext) {
    screen.wait(cx, |session| wanted(&session.now().show.monitor));
}

fn monitor_channels() {
    monitored("story-monitor", |screen, monitor, cx| {
        let (_, address) = place(screen, FRONT, cx);
        light(screen, FRONT, 90, cx);
        let says = |value: u8| format!("channel {}, value {value}", address + 1);
        let text = channel(monitor, FRONT, 0, cx);
        assert!(text.ends_with(&says(90)), "{text}");
        // It goes on after the main window has left a page that shows the light, too.
        screen.click("Simple Desk", cx);
        screen.click("Virtual Console", cx);
        screen.settle(cx);
        light(screen, FRONT, 130, cx);
        let text = channel(monitor, FRONT, 0, cx);
        assert!(text.ends_with(&says(130)), "{text}");

        // A second click finds the same window, and one that was closed opens again.
        screen.click("monitor", cx);
        assert_eq!(other_window(screen, cx), monitor.window);
        cx.update_window(monitor.window, |_, window, _| window.remove_window()).unwrap();
        cx.run_until_parked();
        screen.click("monitor", cx);
        assert_ne!(other_window(screen, cx), monitor.window);
    });
}

fn monitor_numbering() {
    monitored("story-monitor-numbers", |screen, monitor, cx| {
        let (_, address) = place(screen, FRONT, cx);
        assert_ne!(address, 0);
        let in_universe = format!("channel {},", address + 1);
        assert!(channel(monitor, FRONT, 0, cx).contains(&in_universe));
        monitor.click("Relative Channels", cx);
        assert!(channel(monitor, FRONT, 0, cx).contains("channel 1,"));
        kept(screen, |monitor| monitor.counts_in_fixture, cx);
        monitor.click("DMX Channels", cx);
        assert!(channel(monitor, FRONT, 0, cx).contains(&in_universe));
        kept(screen, |monitor| !monitor.counts_in_fixture, cx);
    });
}

fn monitor_units() {
    monitored("story-monitor-units", |screen, monitor, cx| {
        light(screen, DIMMERS, 128, cx);
        assert!(channel(monitor, DIMMERS, 0, cx).ends_with("value 128"));
        monitor.click("Percent Values", cx);
        assert!(channel(monitor, DIMMERS, 0, cx).ends_with("value 51"));
        kept(screen, |monitor| monitor.is_in_percent, cx);
    });
}

fn monitor_universe() {
    monitored("story-monitor-universe", |screen, monitor, cx| {
        let all: Vec<(usize, u16)> = screen.session.read_with(cx, |session, _| {
            let fixtures = session.now().show.fixtures.iter();
            fixtures.map(|(id, fixture)| (id.0 as usize, fixture.universe)).collect()
        });
        let last = all.iter().map(|it| it.1).max().unwrap();
        let count = |universe| all.iter().filter(|it| it.1 == universe).count();
        assert!(count(last) < all.len());
        let shown = |cx: &mut TestAppContext| {
            all.iter().filter(|it| is_there(monitor, ("monitor-fixture", it.0), cx)).count()
        };
        assert_eq!(shown(cx), all.len());
        monitor.click("monitor-universe", cx);
        // The entries are all universes, and then each of them.
        let downs = vec!["down"; usize::from(last) + 1];
        monitor.press(&downs, cx);
        monitor.press(&["enter"], cx);
        assert_eq!(shown(cx), count(last));
    });
}

fn monitor_font() {
    monitored("story-monitor-font", |screen, monitor, cx| {
        let height = |cx: &mut TestAppContext| {
            cx.update_window(monitor.window, |_, window, cx| {
                window.render_frame(cx);
                window.find(("monitor-channel", DIMMERS.0 as usize * 512)).bounds().size
            })
            .unwrap()
        };
        let before = height(cx);
        // Nothing changes for somebody who only looks.
        monitor.click("monitor-font", cx);
        monitor.click("take", cx);
        assert_eq!(height(cx), before);
        monitor.click("monitor-font", cx);
        fill(monitor, "Size", "30", cx);
        monitor.click("take", cx);
        let after = height(cx);
        assert!(after.height > before.height && after.width > before.width);
        kept(screen, |monitor| monitor.font.as_ref().is_some_and(|it| it.contains(",30,")), cx);
    });
}
