use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use qlcrs_core::{BandScale, DeviceRef, Listener, ListenerId, SoundDevices, SoundId, WidgetId};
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
        view: None,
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

#[test]
fn a_restarted_adapter_knows_the_chosen_devices() {
    let (events, received) = mpsc::channel();
    let program = env!("CARGO_BIN_EXE_faulty").into();
    let adapter = Adapter::start(program, move |event| _ = events.send(event));
    let hall = DeviceRef { name: Some("Hall".into()), ..DeviceRef::default() };
    adapter.choose_sound_devices(SoundDevices { input: None, output: Some(hall) }, false);
    for _ in 0..2 {
        loop {
            // The program tells it there.
            match received.recv_timeout(Duration::from_secs(20)).expect("it comes in time") {
                Event::InputProblem(name) => break assert_eq!(name.as_deref(), Some("Hall")),
                _ => continue,
            }
        }
        adapter.restart();
    }
}

#[test]
fn it_listens_again_after_a_restart() {
    let (sender, events) = mpsc::channel();
    let adapter = Adapter::start(env!("CARGO_BIN_EXE_faulty").into(), move |event| {
        let _ = sender.send(event);
    });
    let id = ListenerId::Widget(WidgetId(3));
    let listener = Listener { bands: 7, scale: BandScale::Linear, volume: 1.0 };
    let heard = || loop {
        match events.recv_timeout(Duration::from_secs(30)).expect("something happens") {
            Event::Heard(levels) => return levels,
            Event::Running | Event::Stopped { .. } => {}
            other => panic!("{other:?}"),
        }
    };
    adapter.listen(vec![(id, listener)]);
    assert_eq!(heard()[0].1.volume, 7);
    // The same again is nothing new.
    adapter.listen(vec![(id, listener)]);
    adapter.restart();
    assert_eq!(heard()[0].1.volume, 7);
    adapter.listen(Vec::new());
    assert!(heard().is_empty());
}
