use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use qlcrs_core::SoundId;
use qlcrs_device::{Adapter, Event, SoundSettings, SoundState};

const SOUND: SoundId = SoundId(4);

fn next(events: &Receiver<Event>) -> SoundState {
    next_of(SOUND, events)
}

/// Fails if another sound tells something before.
fn next_of(expected: SoundId, events: &Receiver<Event>) -> SoundState {
    loop {
        match events.recv_timeout(Duration::from_secs(30)).expect("something happens") {
            Event::Sound { sound, state } if sound == expected => return state,
            Event::Running | Event::Stopped { .. } => {}
            other => panic!("{other:?}"),
        }
    }
}

fn settings() -> SoundSettings {
    SoundSettings {
        file: "song.ogg".into(),
        device: String::new(),
        loops: false,
        position_ms: 5000,
        volume: 1.0,
        fade_in_ms: 0,
        fade_out_ms: 0,
        is_paused: true,
    }
}

/// See `adapter/faulty.rs` for what this adapter does.
#[test]
fn a_sound_goes_on_after_a_restart() {
    let (sender, events) = mpsc::channel();
    let adapter = Adapter::start(env!("CARGO_BIN_EXE_faulty").into(), move |event| {
        let _ = sender.send(event);
    });
    let settings = settings();
    adapter.play(SOUND, settings.clone());
    // It waits until the program runs, but the time does not count while it is paused.
    assert_eq!(next(&events), SoundState::At(6000));
    adapter.adjust(SOUND, 0.0, false);
    let SoundState::At(position_ms) = next(&events) else { panic!("it does not play") };
    assert!((7000..20_000).contains(&position_ms), "{position_ms}");

    adapter.adjust(SOUND, 0.5, false);
    assert_eq!(next(&events), SoundState::Ended);
    // Nobody plays it any more, also not after a restart.
    adapter.adjust(SOUND, 0.0, false);
    adapter.restart();
    let second = SoundId(5);
    adapter.play(second, settings);
    assert_eq!(next_of(second, &events), SoundState::At(6000));
}

/// The volume of a sound moves while it ends.
#[test]
fn a_sound_can_end_at_any_time() {
    let (sender, events) = mpsc::channel();
    let adapter = Adapter::start(env!("CARGO_BIN_EXE_faulty").into(), move |event| {
        let _ = sender.send(event);
    });
    for id in (0..300).map(SoundId) {
        adapter.play(id, settings());
        next_of(id, &events);
        // The short wait lets the other threads work. On a slow computer they never get the lock
        // otherwise.
        let is_over = || {
            events
                .recv_timeout(Duration::from_micros(50))
                .is_ok_and(|event| matches!(event, Event::Sound { state: SoundState::Ended, .. }))
        };
        while !is_over() {
            adapter.adjust(id, 0.5, false);
        }
    }
}
