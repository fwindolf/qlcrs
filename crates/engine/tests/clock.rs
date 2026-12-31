use std::time::Duration;

use qlcrs_core::{
    Area, Clock, ClockKind, Command, Show, Style, Trigger, Widget, WidgetId, WidgetKind,
    WidgetState,
};
use qlcrs_engine::Engine;

#[test]
fn a_clock_shows_the_local_time() {
    let clock = Clock {
        kind: ClockKind::TimeOfDay,
        enabled: true,
        entries: Vec::new(),
        play: Trigger::default(),
        reset: Trigger::default(),
    };
    let widget = Widget {
        parent: None,
        page: 0,
        layer: 0,
        caption: String::new(),
        area: Area::default(),
        style: Style::default(),
        kind: WidgetKind::Clock(clock),
    };
    let mut engine = Engine::new(Show::default(), |_| None);
    engine.apply("test", "Add", vec![Command::PutWidget(WidgetId(1), widget)]).unwrap();
    let seconds = || {
        let now = jiff::ZonedDateTime::now().time();
        (i32::from(now.hour()) * 60 + i32::from(now.minute())) * 60 + i32::from(now.second())
    };
    let before = seconds();
    engine.tick(Duration::from_millis(20));
    let after = seconds();
    let WidgetState::Clock(state) = engine.snapshot().desk[&WidgetId(1)] else { panic!() };
    let shown = state.seconds as i32;
    // Midnight can be in between.
    assert!((before..=after).contains(&shown) || after < before);
}
