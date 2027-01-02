//! Whether the tour finds what it talks about, and stays out of the way.

use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AppContext as _, AssetSource as _, Bounds, TestAppContext, VisualTestContext, point, px, size,
};
use qlcrs_language::{ENGLISH, Language, speak};

use super::pictures::{Age, picture_of};
use super::{Part, Side, Stop, Tour, beside};
use crate::app::Page;
use crate::assets::Assets;
use crate::settings::settings;
use crate::testing::{Screen, open};

fn is_there(screen: &Screen, id: &'static str, cx: &mut TestAppContext) -> bool {
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.try_find(id).is_some()
    })
    .unwrap()
}

fn go_to(screen: &Screen, stop: Stop, cx: &mut TestAppContext) {
    cx.update_window(screen.window, |_, window, cx| {
        screen.app.update(cx, |app, cx| app.go_to(stop, window, cx));
    })
    .unwrap();
    cx.run_until_parked();
}

fn resize(screen: &Screen, width: f32, cx: &mut TestAppContext) {
    let size = size(px(width), px(800.0));
    VisualTestContext::from_window(screen.window, cx).simulate_resize(size);
}

fn topic(id: &str) -> Stop {
    let all = Part::ALL
        .into_iter()
        .flat_map(|part| (0..part.topics().len()).map(move |index| Stop { part, index }));
    all.into_iter().find(|stop| stop.topic().id == id).unwrap()
}

#[gpui_kit::test]
fn every_topic_of_the_tour_is_in_the_window(cx: &mut TestAppContext) {
    let (screen, _) = open("tour-places", cx);
    screen.show_modern(cx);
    for width in [1440.0, 1200.0, 1000.0, 760.0] {
        resize(&screen, width, cx);
        for part in Part::ALL {
            for index in 0..part.topics().len() {
                let stop = Stop { part, index };
                go_to(&screen, stop, cx);
                let id = stop.topic().id;
                assert!(is_there(&screen, "tour-card", cx), "{id}");
                assert!(!is_there(&screen, "show-topic", cx), "{id} at {width}");
                // A narrow window says that it is too narrow.
                let needs_more = width < 1240.0 && stop.topic().place.needs_room();
                let says_why = is_there(&screen, "why-not-there", cx);
                assert!(needs_more || !says_why, "{id} at {width}");
            }
        }
    }
}

#[gpui_kit::test]
fn the_tour_puts_no_scene_on_stage(cx: &mut TestAppContext) {
    let (screen, _) = open("tour-blind", cx);
    screen.show_modern(cx);
    screen.click("tour", cx);
    screen.write("shows its light", cx);
    screen.click("scene-tiles", cx);
    assert!(is_there(&screen, "scene-fixtures", cx));
    let is_on_stage =
        |cx: &mut TestAppContext| screen.session.read_with(cx, |it, _| it.is_previewing());
    assert!(!is_on_stage(cx));
    screen.click("blind", cx);
    assert!(is_on_stage(cx));
    // Nor one that was open before, when the tour comes back to its page.
    go_to(&screen, topic("address-map"), cx);
    assert!(!is_on_stage(cx));
    go_to(&screen, topic("scene-tiles"), cx);
    assert!(is_there(&screen, "scene-fixtures", cx));
    assert!(!is_on_stage(cx));
}

#[gpui_kit::test]
fn the_tour_is_away_during_the_show(cx: &mut TestAppContext) {
    let (screen, _) = open("tour-show", cx);
    screen.show_modern(cx);
    go_to(&screen, topic("green-bar"), cx);
    screen.click("mode", cx);
    screen.wait(cx, |session| session.now().live.operating);
    assert!(!is_there(&screen, "tour-card", cx));
    // It leads nowhere, either, because the keys of the show belong to the page that is open.
    screen.click("Virtual Console", cx);
    screen.app.update(cx, |app, cx| {
        app.is_menu_open = true;
        cx.notify();
    });
    cx.simulate_keystrokes(screen.window, "left");
    screen.click("tour", cx);
    assert!(!is_there(&screen, "topics", cx));
    assert_eq!(screen.app.read_with(cx, |app, _| app.page), Page::Console);
    screen.click("mode", cx);
    screen.wait(cx, |session| !session.now().live.operating);
    assert!(is_there(&screen, "tour-card", cx));
    screen.click("end-tour", cx);
    assert!(!is_there(&screen, "tour-card", cx));
}

#[gpui_kit::test]
fn a_topic_that_cannot_be_seen_says_why_or_leads_back(cx: &mut TestAppContext) {
    let (screen, _) = open("tour-elsewhere", cx);
    screen.show_modern(cx);
    go_to(&screen, topic("address-map"), cx);
    screen.click("Shows", cx);
    assert!(!is_there(&screen, "addresses", cx));
    screen.click("show-topic", cx);
    assert!(is_there(&screen, "addresses", cx));
    resize(&screen, 1000.0, cx);
    assert!(is_there(&screen, "why-not-there", cx));
}

#[gpui_kit::test]
fn the_tour_is_offered_once(cx: &mut TestAppContext) {
    let (screen, _) = open("tour-offer", cx);
    screen.show_modern(cx);
    let offer = |cx: &mut TestAppContext| screen.app.update(cx, |app, cx| app.offer_tour(cx));
    offer(cx);
    assert!(is_there(&screen, "take-tour", cx));
    screen.click("decline-tour", cx);
    assert!(cx.update(|cx| settings(cx).knows_tour));
    offer(cx);
    assert!(!is_there(&screen, "tour-card", cx));
}

#[test]
fn the_card_covers_its_target_only_where_nothing_else_is_free() {
    let room = Bounds::new(point(px(0.0), px(50.0)), size(px(1000.0), px(700.0)));
    let card = size(px(300.0), px(200.0));
    let target =
        |x: f32, y: f32, w: f32, h: f32| Bounds::new(point(px(x), px(y)), size(px(w), px(h)));
    for (name, target) in [
        ("in the bar", target(900.0, 5.0, 80.0, 40.0)),
        ("at the bottom", target(20.0, 700.0, 90.0, 40.0)),
        ("on the right", target(700.0, 50.0, 300.0, 700.0)),
        ("on the left", target(0.0, 50.0, 300.0, 700.0)),
    ] {
        for side in [Side::Below, Side::Left, Side::Right] {
            let at = Bounds::new(beside(target, card, room, side), card);
            assert!(!at.intersects(&target), "{name}");
            assert_eq!(at.intersect(&room), at, "{name}");
        }
    }
    let all = target(0.0, 50.0, 1000.0, 700.0);
    let at = Bounds::new(beside(all, card, room, Side::Below), card);
    assert_eq!(at.intersect(&room), at);
}

#[test]
fn the_tour_goes_through_what_has_changed_and_what_is_new() {
    let all: Vec<_> = std::iter::successors(Some(Stop::FIRST), |stop| stop.next()).collect();
    let expected = Part::Changed.topics().len() + Part::Added.topics().len();
    assert_eq!(all.len(), expected);
    let back: Vec<_> = std::iter::successors(all.last().copied(), |it| it.previous()).collect();
    assert!(all.iter().rev().eq(&back));
}

#[gpui_kit::test]
fn the_arrows_lead_on_while_widgets_are_selected(cx: &mut TestAppContext) {
    let (screen, _) = open("tour-widgets", cx);
    screen.show_modern(cx);
    go_to(&screen, topic("properties-beside"), cx);
    let console = |cx: &mut TestAppContext| {
        screen.session.read_with(cx, |session, _| session.now().show.console.clone())
    };
    let before = console(cx);
    // The menu that the tour opens takes the keyboard from the card.
    screen.click("Virtual Console", cx);
    screen.press(&["main-a"], cx);
    go_to(&screen, topic("project-menu"), cx);
    cx.simulate_keystrokes(screen.window, "right left");
    screen.wait_until_taken(cx);
    assert!(console(cx) == before);
    screen.click("Virtual Console", cx);
    screen.press(&["main-a"], cx);
    go_to(&screen, topic("properties-beside"), cx);
    cx.simulate_keystrokes(screen.window, "right");
    screen.wait_until_taken(cx);
    assert!(console(cx) == before);
    let tour = screen.app.read_with(cx, |app, _| app.tour);
    assert!(matches!(tour, Some(Tour::At(stop, _)) if stop == topic("colour-edges")));
    screen.click("Virtual Console", cx);
    screen.press(&["main-a", "right"], cx);
    screen.wait_until_taken(cx);
    assert!(console(cx) != before);
}

#[gpui_kit::test]
fn the_overview_finds_topics_by_their_words(cx: &mut TestAppContext) {
    let (screen, _) = open("tour-search", cx);
    screen.show_modern(cx);
    screen.click("tour", cx);
    assert!(is_there(&screen, "one-bar", cx));
    // The one that is called so is before those that only tell of it.
    screen.write("blackout", cx);
    assert!(is_there(&screen, "find-blackout", cx));
    cx.simulate_keystrokes(screen.window, "enter");
    cx.run_until_parked();
    let tour = screen.app.read_with(cx, |app, _| app.tour);
    assert!(matches!(tour, Some(Tour::At(stop, _)) if stop == topic("find-blackout")));
    // What was searched is still there on the way back, and not the next time.
    screen.click("all-topics", cx);
    assert!(!is_there(&screen, "project-menu", cx));
    cx.simulate_keystrokes(screen.window, "escape");
    assert!(!is_there(&screen, "topics", cx));
    screen.click("tour", cx);
    assert!(is_there(&screen, "one-bar", cx));
    // By the name of a tool that is only in the pictures, and by the next one.
    screen.write("speed dial", cx);
    assert!(is_there(&screen, "find-new-widget", cx));
    screen.press(&["main-a"], cx);
    screen.write("blackout", cx);
    cx.simulate_keystrokes(screen.window, "down enter");
    cx.run_until_parked();
    let tour = screen.app.read_with(cx, |app, _| app.tour);
    assert!(matches!(tour, Some(Tour::At(stop, _)) if stop == topic("one-bar")));
}

#[gpui_kit::test]
fn a_part_of_the_overview_says_if_the_others_have_it(cx: &mut TestAppContext) {
    let (screen, _) = open("tour-parts", cx);
    screen.show_modern(cx);
    screen.click("tour", cx);
    screen.write("speed dial", cx);
    let overview = screen.app.read_with(cx, |app, _| app.overview.clone().unwrap());
    let show = |part, cx: &mut TestAppContext| {
        cx.update_window(screen.window, |_, window, cx| {
            overview.update(cx, |it, cx| it.show_part(part, window, cx));
        })
        .unwrap();
    };
    show(Some(Part::Moved), cx);
    assert!(is_there(&screen, "find-new-widget", cx));
    show(Some(Part::Added), cx);
    assert!(!is_there(&screen, "find-new-widget", cx));
    screen.click("search-all-topics", cx);
    assert!(is_there(&screen, "find-new-widget", cx));
    screen.press(&["main-a"], cx);
    screen.write("nobody calls anything so", cx);
    assert!(!is_there(&screen, "search-all-topics", cx));
}

#[test]
fn every_topic_has_its_pictures() {
    for language in [Language::of_locale("de").unwrap(), ENGLISH] {
        speak(language);
        for part in Part::ALL {
            for topic in part.topics() {
                let new = picture_of(topic.id, Age::New).unwrap_or_else(|| panic!("{}", topic.id));
                let bytes = Assets.load(new).unwrap().unwrap();
                assert!(bytes.starts_with(b"RIFF"), "{new}");
                let is_old = picture_of(topic.id, Age::Old).is_some();
                let is_known = part != Part::Added && topic.id != "find-look";
                assert_eq!(is_old, is_known, "{}", topic.id);
            }
        }
    }
    speak(ENGLISH);
}

#[gpui_kit::test]
fn a_dash_leads_to_its_topic(cx: &mut TestAppContext) {
    let (screen, _) = open("tour-dashes", cx);
    screen.show_modern(cx);
    go_to(&screen, topic("one-bar"), cx);
    screen.click(("tour-dash", 8_usize), cx);
    cx.run_until_parked();
    let tour = screen.app.read_with(cx, |app, _| app.tour);
    assert!(matches!(tour, Some(Tour::At(stop, _)) if stop == topic("address-map")));
    go_to(&screen, topic("find-monitor"), cx);
    assert!(!is_there(&screen, "tour-progress", cx));
}

#[gpui_kit::test]
fn the_arrows_lead_through_an_open_menu(cx: &mut TestAppContext) {
    let (screen, _) = open("tour-keys", cx);
    screen.show_modern(cx);
    go_to(&screen, topic("one-bar"), cx);
    for expected in ["project-menu", "properties-beside"] {
        cx.simulate_keystrokes(screen.window, "right");
        cx.run_until_parked();
        let tour = screen.app.read_with(cx, |app, _| app.tour);
        assert!(matches!(tour, Some(Tour::At(stop, _)) if stop == topic(expected)), "{expected}");
    }
    cx.simulate_keystrokes(screen.window, "escape");
    assert!(!is_there(&screen, "tour-card", cx));
}
