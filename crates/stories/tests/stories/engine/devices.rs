//! What an input profile makes of the values of a controller.

use std::sync::Arc;

use qlcrs_core::*;

use super::stage::*;
use crate::{Test, tests};

pub fn tests() -> Vec<Test> {
    tests![profile_control_kind but "page controls do not turn the faders of the scene editor", profile_relative, profile_extra_press, universe_passthrough,]
}

const FRAME: WidgetId = WidgetId(1);
const SLIDER: WidgetId = WidgetId(2);
const BUTTON: WidgetId = WidgetId(3);
/// How long [`Stage::operate`] takes in ticks of 50 ms, the time after which relative controls move on.
const MOVES: u8 = (2 * TICK_MS / 50) as u8;

/// A slider for the dimmer and a button for [`THIRTY`]. One of them uses the control that the profile
/// describes.
fn with(user: WidgetId, control: ProfileControl) -> Stage {
    let mut stage = Stage::new();
    let used = Control { universe: 0, channel: 1, feedback: Feedback::default() };
    let trigger = Trigger { control: Some(used), key: None };
    let own = |id| if id == user { trigger.clone() } else { Trigger::default() };
    let action = ButtonAction::Toggle { function: Some(THIRTY), level: None };
    let button = Button { action, trigger: own(BUTTON), icon: None };
    let mut slider = level_slider(Some(FRAME), &[(PAR, 0)]);
    let WidgetKind::Slider(kind) = &mut slider.kind else { unreachable!() };
    kind.trigger = own(SLIDER);
    let frame = Frame::default();
    let profile = InputProfile {
        manufacturer: "Test".into(),
        model: "Controller".into(),
        controls: [(1, control)].into(),
        ..InputProfile::default()
    };
    let universe = Universe { profile: Some(profile.name()), ..Universe::default() };
    stage.edit(vec![
        Command::PutWidget(FRAME, widget(None, WidgetKind::Frame(frame))),
        Command::PutWidget(SLIDER, slider),
        Command::PutWidget(BUTTON, widget(Some(FRAME), WidgetKind::Button(button))),
        Command::PutProfile(Arc::new(profile)),
        Command::PutUniverse(0, universe),
    ]);
    stage
}

/// Where the slider is after the controller has sent something.
fn slider_after(stage: &mut Stage, value: u8) -> u8 {
    stage.operate(DeskAction::Input { universe: 0, channel: 1, value });
    match stage.state(SLIDER) {
        WidgetState::Slider { value, .. } => value,
        other => panic!("{other:?}"),
    }
}

fn universe_passthrough() {
    let mut stage = Stage::new();
    let passthrough = Some(Passthrough::Highest);
    let universe = Universe { passthrough, ..Universe::default() };
    stage.edit(vec![Command::PutUniverse(0, universe)]);
    stage.start(THIRTY);
    for (value, light) in [(20, 30), (90, 90), (0, 30)] {
        stage.operate(DeskAction::Input { universe: 0, channel: 0, value });
        assert_eq!(stage.look(0), [light]);
    }
}

fn profile_control_kind() {
    let encoder =
        ProfileControl { kind: ControlKind::Encoder, sensitivity: 5, ..Default::default() };
    let mut stage = with(SLIDER, encoder);
    let steps = [65, 65, 65, 63].map(|value| slider_after(&mut stage, value));
    assert_eq!(steps, [5, 10, 15, 10]);
    let mut stage =
        with(SLIDER, ProfileControl { kind: ControlKind::Slider, ..Default::default() });
    assert_eq!(slider_after(&mut stage, 65), 65);
}

fn profile_relative() {
    // Each move is (227 - 127) / 20 = 5.
    let stick = ProfileControl { relative: true, sensitivity: 20, ..Default::default() };
    let mut stage = with(SLIDER, stick);
    let up = slider_after(&mut stage, 227);
    assert_eq!(up, 5 * MOVES);
    assert_eq!(slider_after(&mut stage, 127), up, "it stays when the control is let go");
    assert_eq!(slider_after(&mut stage, 27), 0);
}

fn profile_extra_press() {
    let latching = ProfileControl { extra_press: true, ..Default::default() };
    let mut stage = with(BUTTON, latching);
    for (value, running) in [(127, true), (0, false), (127, true)] {
        stage.operate(DeskAction::Input { universe: 0, channel: 1, value });
        assert_eq!(stage.running().contains(&THIRTY), running, "{value}");
    }
}
