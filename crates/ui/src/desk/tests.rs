//! What must not happen by accident while a show runs. What works is tested by the user stories.

use gpui_kit::{
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, TestAppContext, point, px,
};
use qlcrs_core::{Command, Cue, CueStack, CueStackId, DmxChannel};

use crate::session::Session;
use crate::testing::{Screen, key, open, project, send};

const STACK: CueStackId = CueStackId(0);
const FLASH: &str = "desk-playback-flash-0";
const FADER: &str = "desk-channel-fader-1";

/// With a cue in the first playback.
fn on_desk(test: &str, cx: &mut TestAppContext) -> Screen {
    let (screen, _) = open(test, cx);
    let cue = Cue { values: [(DmxChannel(0), 255)].into(), ..Cue::default() };
    let stack = CueStack { cues: vec![cue], ..CueStack::default() };
    let commands = vec![Command::PutCueStack(STACK, stack)];
    screen.session.update(cx, |session, cx| session.edit("Prepare".into(), commands, cx));
    screen.click("Simple Desk", cx);
    screen.settle(cx);
    screen
}

fn press(screen: &Screen, id: &'static str, cx: &mut TestAppContext) {
    let (button, position) = (MouseButton::Left, screen.center(id, cx));
    send(screen, MouseDownEvent { button, position, ..Default::default() }, cx);
}

fn release(screen: &Screen, id: &'static str, cx: &mut TestAppContext) {
    let (button, position) = (MouseButton::Left, screen.center(id, cx));
    send(screen, MouseUpEvent { button, position, ..Default::default() }, cx);
}

fn pull(screen: &Screen, by: f32, cx: &mut TestAppContext) {
    let position = screen.center(FADER, cx) + point(px(0.0), px(by));
    send(screen, MouseMoveEvent { position, ..Default::default() }, cx);
}

fn flashes(session: &Session) -> bool {
    session.now().simple_desk.playbacks.get(&STACK).is_some_and(|playback| playback.is_flashing)
}

/// Holds the key on the flash button.
fn flash_with_key(screen: &Screen, cx: &mut TestAppContext) {
    press(screen, FLASH, cx);
    release(screen, FLASH, cx);
    screen.wait(cx, |session| !flashes(session));
    key(screen, "space", true, cx);
    screen.wait(cx, flashes);
}

#[gpui_kit::test]
fn arrow_keys_change_the_value_that_is_typed(cx: &mut TestAppContext) {
    let screen = on_desk("desk-arrows", cx);
    screen.click("desk-channel-value-2", cx);
    screen.press(&["down"], cx);
    screen.settle(cx);
    screen.session.read_with(cx, |session, _| {
        let held = &session.now().simple_desk.values;
        assert!(!held.contains_key(&DmxChannel(2)), "nothing holds what did not change");
    });
    screen.press(&["escape"], cx);
    screen.click("desk-channel-value-1", cx);
    screen.write("77", cx);
    for (key, value) in [("up", 78), ("down", 77), ("pageup", 87), ("pagedown", 77)] {
        screen.press(&[key], cx);
        screen.wait(cx, |session| {
            session.now().simple_desk.values.get(&DmxChannel(1)) == Some(&value)
        });
    }
}

#[gpui_kit::test]
fn a_flash_ends_with_its_key_after_a_fader_was_moved(cx: &mut TestAppContext) {
    let screen = on_desk("desk-flash-key", cx);
    flash_with_key(&screen, cx);
    press(&screen, FADER, cx);
    pull(&screen, -30.0, cx);
    screen.wait(cx, |session| session.now().simple_desk.values.contains_key(&DmxChannel(1)));
    screen.session.read_with(cx, |session, _| assert!(flashes(session)));
    key(&screen, "space", false, cx);
    screen.wait(cx, |session| !flashes(session));
    release(&screen, FADER, cx);
}

#[gpui_kit::test]
fn a_flash_lasts_until_mouse_and_key_are_up(cx: &mut TestAppContext) {
    let screen = on_desk("desk-flash-twice", cx);
    flash_with_key(&screen, cx);
    press(&screen, FLASH, cx);
    key(&screen, "space", false, cx);
    screen.settle(cx);
    screen.session.read_with(cx, |session, _| assert!(flashes(session)));
    release(&screen, FLASH, cx);
    screen.wait(cx, |session| !flashes(session));
}

#[gpui_kit::test]
fn a_flash_ends_when_something_else_gets_the_keys(cx: &mut TestAppContext) {
    let screen = on_desk("desk-flash-focus", cx);
    flash_with_key(&screen, cx);
    screen.press(&["main-d"], cx);
    screen.wait(cx, |session| !flashes(session));
}

#[gpui_kit::test]
fn a_held_fader_does_not_move_in_the_next_project(cx: &mut TestAppContext) {
    let screen = on_desk("desk-held", cx);
    press(&screen, FADER, cx);
    pull(&screen, -30.0, cx);
    screen.wait(cx, |session| !session.now().simple_desk.values.is_empty());
    let opened = screen.session.read_with(cx, |session, _| session.opened);
    screen.session.update(cx, |session, cx| session.open(project(), cx));
    screen.wait(cx, |session| session.opened != opened);
    pull(&screen, -60.0, cx);
    screen.settle(cx);
    screen.session.read_with(cx, |session, _| assert!(session.now().simple_desk.values.is_empty()));
}

#[gpui_kit::test]
fn what_belongs_to_a_fader_stands_where_it_does_in_qlc(cx: &mut TestAppContext) {
    let screen = on_desk("desk-places", cx);
    let orders: [&[&'static str]; 2] = [
        &["desk-channel-value-0", "desk-channel-fader-0", "desk-channel-reset-0"],
        &[
            "desk-playback-select-0",
            "desk-playback-value-0",
            "desk-playback-fader-0",
            "desk-playback-flash-0",
        ],
    ];
    for order in orders {
        let heights: Vec<_> = order.iter().map(|id| screen.center(*id, cx).y).collect();
        assert!(heights.is_sorted_by(|above, below| above < below), "{order:?}: {heights:?}");
    }
}

#[gpui_kit::test]
fn the_modern_look_has_the_cues_beside_the_channels(cx: &mut TestAppContext) {
    let screen = on_desk("desk-modern", cx);
    screen.show_modern(cx);
    let (fader, flash) = (screen.center(FADER, cx), screen.center(FLASH, cx));
    let cues = screen.center("desk-cue-list", cx);
    assert!(flash.y > fader.y, "the playbacks are below the channels");
    assert!(cues.x > fader.x, "the cues are beside the channels");
}
