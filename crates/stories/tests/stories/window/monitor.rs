//! The window of the monitor, which shows what goes out.

use gpui_kit::{AnyWindowHandle, Bounds, Pixels, px};
use qlcrs_api::Request;
use qlcrs_core::{Backdrop, DmxChannel, Monitor, Place, SimpleDeskAction};
use qlcrs_ui::settings::Skin;
use qlcrs_ui::theme::change_skin;

use super::console::editing::fill;
use super::*;

pub fn tests() -> Vec<Test> {
    tests![
        monitor_channels,
        monitor_numbering,
        monitor_units,
        monitor_universe,
        monitor_font,
        stage_view,
        stage_view_fixtures,
        stage_view_place,
        stage_view_size,
        stage_view_gel,
        stage_view_background,
        stage_view_background_function,
        stage_view_labels,
        stage_view_3d,
    ]
}

/// The first argument is the main window, the second one the monitor.
fn monitored(name: &str, story: impl Fn(&Screen, &Screen, &mut TestAppContext) + RefUnwindSafe) {
    in_window(name, |screen, cx| {
        screen.click("monitor", cx);
        let window = other_window(screen, cx);
        let (app, session) = (screen.app.clone(), screen.session.clone());
        let monitor = Screen { window, app, session };
        // Fields only notice that they are left in an active window.
        cx.update_window(window, |_, window, _| window.activate_window()).unwrap();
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

/// The monitor with the plan of the stage, and [`FRONT`] on it, in the first corner.
fn staged(name: &str, story: impl Fn(&Screen, &Screen, &mut TestAppContext) + RefUnwindSafe) {
    monitored(name, |screen, monitor, cx| {
        let places = screen.session.read_with(cx, |session, _| session.now().show.places.clone());
        let mut commands: Vec<_> =
            places.keys().map(|id| Command::PutPlaces(*id, Vec::new())).collect();
        commands.push(Command::PutPlaces(FRONT, vec![Place::default()]));
        apply(screen, commands, cx);
        monitor.click("monitor-plan", cx);
        kept(screen, |monitor| monitor.shows_stage, cx);
        story(screen, monitor, cx);
    });
}

fn on_stage(fixture: FixtureId) -> (&'static str, usize) {
    ("stage-fixture", fixture.0 as usize)
}

fn area(monitor: &Screen, id: impl Into<ElementId>, cx: &mut TestAppContext) -> Bounds<Pixels> {
    cx.run_until_parked();
    let id = id.into();
    cx.update_window(monitor.window, |_, window, cx| {
        window.render_frame(cx);
        window.find(id).bounds()
    })
    .unwrap()
}

/// What the engine keeps of the place of [`FRONT`].
fn placed(screen: &Screen, wanted: impl Fn(&Place) -> bool, cx: &mut TestAppContext) {
    screen.wait(cx, |session| {
        session.now().show.places.get(&FRONT).is_some_and(|places| wanted(&places[0]))
    });
}

fn stage_view() {
    staged("story-stage", |_, monitor, cx| {
        assert!(is_there(monitor, on_stage(FRONT), cx));
        assert!(!is_there(monitor, on_stage(DIMMERS), cx));
        monitor.click("monitor-dmx", cx);
        assert!(is_there(monitor, ("monitor-fixture", FRONT.0 as usize), cx));
        assert!(!is_there(monitor, on_stage(FRONT), cx));
    });
}

fn stage_view_fixtures() {
    staged("story-stage-fixtures", |screen, monitor, cx| {
        monitor.click("stage-add", cx);
        monitor.click(SharedString::from(format!("#{}", DIMMERS.0)), cx);
        monitor.press(&["enter"], cx);
        screen.wait(cx, |session| session.now().show.places.contains_key(&DIMMERS));
        let [front, dimmers] = [FRONT, DIMMERS].map(|id| area(monitor, on_stage(id), cx));
        assert!(!front.intersects(&dimmers));

        monitor.click(on_stage(DIMMERS), cx);
        monitor.click("stage-remove", cx);
        screen.wait(cx, |session| !session.now().show.places.contains_key(&DIMMERS));
        assert!(!is_there(monitor, on_stage(DIMMERS), cx));
        assert!(is_there(monitor, on_stage(FRONT), cx));
    });
}

fn stage_view_place() {
    staged("story-stage-place", |screen, monitor, cx| {
        let before = area(monitor, on_stage(FRONT), cx);
        // It is 300 mm wide, and is drawn to scale.
        let way = before.size.width * 2.0;
        cx.update_window(monitor.window, |_, window, cx| {
            let from = before.center();
            window.drag(from, from + point(way, before.size.height), cx);
        })
        .unwrap();
        placed(screen, |it| (it.position[0] - 600.0).abs() < 5.0 && it.position[1] > 200.0, cx);
        let after = area(monitor, on_stage(FRONT), cx);
        assert!((after.origin.x - before.origin.x - way).abs() < px(1.0));

        // What was dragged is selected, so that its fields are there.
        fill(monitor, "place-horizontal", "1.25", cx);
        fill(monitor, "place-rotation", "90", cx);
        monitor.press(&["enter"], cx);
        placed(screen, |it| it.position[0] == 1250.0 && it.rotation == [0.0, 90.0, 0.0], cx);
        // The other one is as it was.
        placed(screen, |it| it.position[1] > 200.0, cx);
        monitor.click("stage-plan", cx);
        assert!(!is_there(monitor, "place-rotation", cx));
    });
}

fn stage_view_size() {
    staged("story-stage-size", |screen, monitor, cx| {
        let before = area(monitor, on_stage(FRONT), cx);
        fill(monitor, "stage-width", "20", cx);
        fill(monitor, "stage-height", "15", cx);
        monitor.press(&["enter"], cx);
        // The second number is the depth, as the flat plan is seen from above.
        screen.wait(cx, |session| session.now().show.stage.size == [20, 3, 15]);
        let wide = area(monitor, on_stage(FRONT), cx);
        assert!(wide.size.width < before.size.width);
        monitor.click("stage-units", cx);
        monitor.press(&["down", "enter"], cx);
        screen.wait(cx, |session| session.now().show.stage.is_in_feet);
        assert!(area(monitor, on_stage(FRONT), cx).size.width > wide.size.width);
    });
}

fn stage_view_gel() {
    staged("story-stage-gel", |screen, monitor, cx| {
        monitor.click(on_stage(FRONT), cx);
        monitor.click("place-gel", cx);
        monitor.click("take", cx);
        // The window for colours starts with white.
        placed(screen, |it| it.gel == Some(0xff_ffff), cx);
        monitor.click("place-gel-reset", cx);
        placed(screen, |it| it.gel.is_none(), cx);
    });
}

fn choose_picture(name: &str, cx: &mut TestAppContext) {
    cx.run_until_parked();
    let path = std::env::temp_dir().join(name);
    cx.simulate_path_prompt_response(move |_| Some(vec![path]));
    cx.run_until_parked();
}

fn stage_view_background() {
    staged("story-stage-background", |screen, monitor, cx| {
        assert!(!is_there(monitor, "stage-picture", cx));
        monitor.click("stage-backdrop", cx);
        monitor.click("Common background", cx);
        monitor.click("backdrop-choose", cx);
        choose_picture("hall.png", cx);
        monitor.click("take", cx);
        let is_hall = |backdrop: &Backdrop| matches!(backdrop, Backdrop::Picture(path) if path.ends_with("hall.png"));
        kept(screen, |monitor| is_hall(&monitor.backdrop), cx);
        assert!(is_there(monitor, "stage-picture", cx));
        monitor.click("stage-backdrop", cx);
        monitor.click("No background", cx);
        monitor.click("take", cx);
        kept(screen, |monitor| monitor.backdrop == Backdrop::None, cx);
        assert!(!is_there(monitor, "stage-picture", cx));
    });
}

fn stage_view_background_function() {
    staged("story-stage-function", |screen, monitor, cx| {
        monitor.click("stage-backdrop", cx);
        monitor.click("Custom background list", cx);
        monitor.click("backdrop-add", cx);
        monitor.click(row(LOOP), cx);
        monitor.press(&["enter"], cx);
        choose_picture("loop.png", cx);
        assert!(is_there(monitor, ("backdrop-row", LOOP.0 as usize), cx));
        monitor.click("take", cx);
        let has_picture = |monitor: &Monitor| matches!(&monitor.backdrop, Backdrop::OfFunctions(all) if all.contains_key(&LOOP));
        kept(screen, has_picture, cx);
        assert!(!is_there(monitor, "stage-picture", cx));
        act(screen, LiveAction::Start(LOOP), cx);
        screen.wait(cx, |session| session.is_active(LOOP));
        assert!(is_there(monitor, "stage-picture", cx));
        // It stays when the function ends.
        act(screen, LiveAction::Stop(LOOP), cx);
        screen.wait(cx, |session| !session.is_active(LOOP));
        assert!(is_there(monitor, "stage-picture", cx));
    });
}

fn stage_view_labels() {
    staged("story-stage-labels", |screen, monitor, cx| {
        let name = ("stage-name", FRONT.0 as usize);
        assert!(!is_there(monitor, name, cx));
        monitor.click("stage-names", cx);
        kept(screen, |monitor| monitor.shows_names, cx);
        assert!(is_there(monitor, name, cx));
        monitor.click("stage-names", cx);
        kept(screen, |monitor| !monitor.shows_names, cx);
        assert!(!is_there(monitor, name, cx));
    });
}

fn stage_view_3d() {
    staged("story-stage-3d", |screen, monitor, cx| {
        let lamp = ("space-fixture", FRONT.0 as usize);
        // The classic look stays as QLC+ 4.
        cx.update(|cx| change_skin(Skin::Modern, cx));
        monitor.settle(cx);
        monitor.click("monitor-space", cx);
        let hangs = area(monitor, lamp, cx);
        monitor.click(lamp, cx);
        fill(monitor, "space-height", "1.5", cx);
        monitor.press(&["enter"], cx);
        // The plan of QLC+ 4 ignores the third number, where the height is.
        placed(screen, |it| it.position == [0.0, 0.0, 1500.0], cx);
        assert!(area(monitor, lamp, cx).origin.y > hangs.origin.y);
        monitor.click("monitor-plan", cx);
        assert!(is_there(monitor, on_stage(FRONT), cx));
    });
}
