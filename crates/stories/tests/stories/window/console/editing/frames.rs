//! The window with the properties of a frame.

use std::path::Path;

use qlcrs_core::{BandScale, Elsewhere};

use super::properties::{choose, settle};
use super::*;

pub fn tests() -> Vec<Test> {
    tests![
        frame_hide_enable_button,
        frame_fixed,
        frame_clone_first_page,
        solo_mix_sliders,
        solo_ignore_monitored
    ]
}

const TABS: &str = "frame-tabs";

/// The header of [`FRAME`], which selects it.
fn open(screen: &Screen, cx: &mut TestAppContext) {
    let there = in_frame(screen, 300.0, 280.0, cx);
    click_there(screen, there, cx);
    screen.press(&["main-e"], cx);
}

fn now(session: &Session) -> &Frame {
    get(session, FRAME).frame().unwrap()
}

/// Clicks these in the first tab.
fn set(
    name: &str,
    ticks: &[&'static str],
    story: impl Fn(&Screen, &mut TestAppContext) + RefUnwindSafe,
) {
    designing(name, |screen, cx| {
        open(screen, cx);
        for tick in ticks {
            screen.click(*tick, cx);
        }
        screen.click("take", cx);
        screen.wait(cx, |session| *now(session) != Frame::default());
        settle(screen, cx);
        story(screen, cx);
    });
}

pub fn hide_header() {
    set("story-hide-header", &["show-header"], |screen, cx| {
        screen.wait(cx, |session| !now(session).show_header);
    });
}

fn frame_hide_enable_button() {
    set("story-hide-enable", &["show-enable-button"], |screen, cx| {
        assert!(is_there(screen, part("collapse", FRAME), cx));
        assert!(!is_there(screen, part("enable", FRAME), cx));
    });
}

fn frame_fixed() {
    set("story-frame-fixed", &["allows-widgets", "allows-resizing"], |screen, cx| {
        let before = screen.session.read_with(cx, |session, _| area(session, FRAME));
        let corner = in_frame(screen, 396.0, 296.0, cx);
        drag_by(screen, corner, (-50.0, -50.0), cx);
        screen.settle(cx);
        screen.session.read_with(cx, |session, _| {
            assert_eq!(area(session, FRAME).2, before.2);
        });
        let inside = in_frame(screen, 300.0, 200.0, cx);
        click_there(screen, inside, cx);
        screen.click("new-label", cx);
        screen.wait(cx, has(NEW));
        screen
            .session
            .read_with(cx, |session, _| assert_ne!(get(session, NEW).parent, Some(FRAME)));
    });
}

fn solo_mix_sliders() {
    designing("story-solo-mixing", |screen, cx| {
        let around = get_frame(screen, Frame { solo: Some(Solo::default()), ..plain() }, cx);
        apply(screen, vec![Command::PutWidget(FRAME, around)], cx);
        screen.wait(cx, |session| now(session).solo.is_some());
        open(screen, cx);
        screen.click("mixing", cx);
        screen.click("take", cx);
        screen.wait(cx, |session| {
            now(session).solo == Some(Solo { mixing: true, ..Solo::default() })
        });
        settle(screen, cx);
        let other = slider(SliderDrives::Function { function: Some(PALETTES), flash: None });
        let sliders = [(A, at(10, plays(None))), (B, at(100, other))];
        let sliders = sliders.map(|(id, slider)| Command::PutWidget(id, slider));
        apply(screen, sliders.into(), cx);
        screen.wait(cx, |session| matches!(get(session, B).kind, WidgetKind::Slider(_)));
        operate(screen, cx);
        drag(screen, A, -500.0, cx);
        screen.wait(cx, |session| slider_at(session, A) == 255);
        drag(screen, B, -50.0, cx);
        screen.wait(cx, |session| {
            slider_at(session, B) > 40 && (1..255).contains(&slider_at(session, A))
        });
        drag(screen, B, -500.0, cx);
        screen.wait(cx, |session| slider_at(session, B) == 255 && slider_at(session, A) == 0);
    });
}

fn solo_ignore_monitored() {
    designing("story-solo-monitored", |screen, cx| {
        let put = |elsewhere, cx: &mut TestAppContext| {
            let solo = Some(Solo { elsewhere, ..Solo::default() });
            let around = get_frame(screen, Frame { solo, ..plain() }, cx);
            apply(screen, vec![Command::PutWidget(FRAME, around)], cx);
            screen.wait(cx, move |session| now(session).solo == solo);
            open(screen, cx);
        };
        // The second click takes the first one back.
        for (before, after) in [
            (Elsewhere::Stops, Elsewhere::OnlyStartupStops),
            (Elsewhere::OnlyStartupStops, Elsewhere::Stops),
        ] {
            put(before, cx);
            screen.click("exclude-monitored", cx);
            screen.click("take", cx);
            screen.wait(cx, move |session| now(session).solo.unwrap().elsewhere == after);
            settle(screen, cx);
        }
        // A file of QLC+ 4 cannot keep it.
        put(Elsewhere::GoesOn, cx);
        assert!(is_there(screen, "mixing", cx));
        assert!(!is_there(screen, "exclude-monitored", cx));
        screen.press(&["escape"], cx);
        settle(screen, cx);

        // In a project of QLC+ 5, a new one stops them.
        let project = Path::new(env!("CARGO_MANIFEST_DIR")).join("../qlc/tests/show.qxw");
        let project = std::fs::read_to_string(project).unwrap();
        let project = project.replace("<Version>4.14.3<", "<Version>5.4.0<");
        let path = std::env::temp_dir().join(format!("qlcrs-solo-{}.qxw", std::process::id()));
        std::fs::write(&path, project).unwrap();
        let chosen = path.clone();
        screen.session.update(cx, |session, cx| session.open(chosen, cx));
        screen.wait(cx, |session| session.now().is_qlc5);
        settle(screen, cx);
        let stopping = |session: &Session| {
            let solos = session.now().show.console.values().filter_map(|it| it.frame()?.solo);
            solos.filter(|solo| solo.elsewhere == Elsewhere::Stops).count()
        };
        let before = screen.session.read_with(cx, |session, _| stopping(session));
        screen.click("new-solo", cx);
        screen.wait(cx, move |session| stopping(session) == before + 1);
        screen.press(&["main-shift-m"], cx);
        screen.click("solo-frame", cx);
        screen.click("take", cx);
        screen.wait(cx, move |session| stopping(session) == before + 2);
        // And new audio triggers hear as there.
        settle(screen, cx);
        screen.click("new-triggers", cx);
        screen.wait(cx, |session| {
            session.now().show.console.values().any(|widget| match &widget.kind {
                WidgetKind::AudioTriggers(triggers) => triggers.scale == BandScale::Decibels,
                _ => false,
            })
        });
        std::fs::remove_file(path).unwrap();
    });
}

fn get_frame(screen: &Screen, frame: Frame, cx: &mut TestAppContext) -> Widget {
    let now = screen.session.read_with(cx, |session, _| get(session, FRAME).clone());
    Widget { kind: WidgetKind::Frame(frame), ..now }
}

/// Opens the second tab of [`FRAME`] and gives it three pages.
fn with_pages(name: &str, story: impl Fn(&Screen, &mut TestAppContext) + RefUnwindSafe) {
    designing(name, |screen, cx| {
        open(screen, cx);
        turn_to(screen, TABS, 1, cx);
        screen.click("paged", cx);
        fill(screen, "Number of pages", "3", cx);
        story(screen, cx);
    });
}

fn names(session: &Session) -> Vec<&str> {
    let pages = now(session).pages.iter().flat_map(|pages| &pages.pages);
    pages.map(|page| page.name.as_str()).collect()
}

pub fn enable_pages() {
    with_pages("story-enable-pages", |screen, cx| {
        screen.click("take", cx);
        screen.wait(cx, |session| names(session) == ["Page: 1", "Page: 2", "Page: 3"]);
    });
}

pub fn wrap_pages() {
    with_pages("story-wrap-pages", |screen, cx| {
        screen.click("wrap", cx);
        screen.click("take", cx);
        screen.wait(cx, |session| now(session).pages.as_ref().is_some_and(|pages| pages.wrap));
    });
}

pub fn name_page() {
    with_pages("story-name-page", |screen, cx| {
        // The number is taken with the next click.
        screen.click("wrap", cx);
        choose(screen, "page", 1, cx);
        fill(screen, "page-name", "Chorus", cx);
        screen.click("take", cx);
        screen.wait(cx, |session| names(session) == ["Page: 1", "Chorus", "Page: 3"]);
    });
}

fn frame_clone_first_page() {
    with_pages("story-clone-page", |screen, cx| {
        screen.click("clone", cx);
        screen.click("take", cx);
        screen.wait(cx, |session| {
            let on_page = |page| {
                let widgets = session.now().show.console.values();
                let widgets = widgets.filter(|it| (it.parent, it.page) == (Some(FRAME), page));
                let look = |it: &Widget| (it.caption.clone(), it.area, it.kind.clone());
                widgets.map(look).collect::<Vec<_>>()
            };
            on_page(0).len() == 3 && on_page(1) == on_page(0) && on_page(2) == on_page(0)
        });
    });
}
