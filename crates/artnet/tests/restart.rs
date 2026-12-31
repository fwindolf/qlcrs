use std::collections::BTreeMap;
use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use qlcrs_core::*;
use qlcrs_engine::Engine;
use socket2::{Domain, Socket, Type};

const TICK: Duration = Duration::from_millis(20);
const FADE: FunctionId = FunctionId(1);

/// Both tests listen on the same port.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

/// Shares the port with the adapter. The more specific address gets the packets.
fn receiver() -> UdpSocket {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, None).unwrap();
    socket.set_reuse_address(true).unwrap();
    #[cfg(all(unix, not(target_os = "linux")))]
    socket.set_reuse_port(true).unwrap();
    socket.bind(&SocketAddrV4::new(Ipv4Addr::LOCALHOST, 6454).into()).unwrap();
    let socket = UdpSocket::from(socket);
    socket.set_nonblocking(true).unwrap();
    socket
}

/// One dimmer that takes 5 seconds to full.
fn show() -> Show {
    let dimmer = ChannelDef {
        name: "Dimmer".into(),
        group: ChannelGroup::Intensity,
        colour: None,
        fine: false,
        default: 0,
        capabilities: vec![],
    };
    let def = FixtureDef {
        manufacturer: "Test".into(),
        model: "Dimmer".into(),
        kind: "Dimmer".into(),
        channels: vec![dimmer],
        modes: vec![FixtureMode {
            name: "1ch".into(),
            channels: vec![0],
            ..FixtureMode::default()
        }],
    };
    let fixture = Fixture {
        name: "Dimmer".into(),
        def: DefKey::of(&def),
        mode: "1ch".into(),
        universe: 0,
        address: 0,
        merge: BTreeMap::new(),
        no_fade: Default::default(),
        modifiers: BTreeMap::new(),
    };
    let values = Values::from([(FixtureId(1), BTreeMap::from([(0, 255)]))]);
    let fade = Function {
        name: "Fade".into(),
        folder: String::new(),
        hidden: false,
        speed: Speed { fade_in: 5_000, ..Speed::default() },
        tempo: Tempo::Time,
        blend: Blend::Normal,
        kind: FunctionKind::Scene(Scene { values, ..Scene::default() }),
    };
    let output = Patch {
        adapter: "ArtNet".into(),
        device: DeviceRef::default(),
        options: BTreeMap::from([
            ("outputIP".into(), "127.0.0.1".into()),
            ("outputUni".into(), "3".into()),
        ]),
    };
    let mut show = Show::default();
    show.definitions.insert(DefKey::of(&def), Arc::new(def));
    show.fixtures.insert(FixtureId(1), fixture);
    show.functions.insert(FADE, fade);
    show.universes.insert(0, Universe { outputs: vec![output], ..Universe::default() });
    show
}

/// Restarts the adapter during a fade and returns the longest time without a packet.
fn restart_during_a_fade() -> Duration {
    let socket = receiver();
    let adapter = env!("CARGO_BIN_EXE_qlcrs-artnet");
    let mut engine = Engine::new(show(), move |_| Some(adapter.into()));
    engine.act(LiveAction::Start(FADE));

    // When it came, its number and the value of the dimmer.
    let mut received: Vec<(Instant, u8, u8)> = Vec::new();
    // How many packets came before the restart, and the first of the new program.
    let (mut before, mut first) = (None, None);
    let started = Instant::now();
    while first.is_none_or(|first| received.len() < first + 10) {
        assert!(started.elapsed() < Duration::from_secs(30), "{received:?}");
        engine.tick(TICK);
        if before.is_none() && received.len() >= 20 {
            before = Some(received.len());
            engine.restart("ArtNet");
        }
        thread::sleep(TICK);
        let mut packet = [0; 1024];
        while let Ok(length) = socket.recv(&mut packet) {
            assert_eq!(length, 18 + 512);
            assert_eq!(packet[14..16], [3, 0], "the universe");
            if before.is_some() && packet[12] == 1 {
                first.get_or_insert(received.len());
            }
            received.push((Instant::now(), packet[12], packet[18]));
        }
    }

    // The fade went on where it was, and a strict receiver takes the last packet of the restart.
    assert!(received.windows(2).all(|pair| pair[0].2 <= pair[1].2), "{received:?}");
    let numbers = received[first.unwrap()..].iter().take(3).map(|&(_, number, _)| number);
    assert_eq!(numbers.collect::<Vec<_>>(), [1, 86, 171]);
    received.windows(2).map(|pair| pair[1].0 - pair[0].0).max().unwrap()
}

#[test]
fn a_restart_during_a_fade_is_a_short_gap() {
    let _alone = ONE_AT_A_TIME.lock().unwrap_or_else(|error| error.into_inner());
    // A busy computer can be slow for a while. What is too slow by itself is so every time.
    let mut gaps = Vec::new();
    while gaps.last().is_none_or(|gap| *gap >= Duration::from_secs(1)) {
        assert!(gaps.len() < 5, "{gaps:?}");
        gaps.push(restart_during_a_fade());
    }
}

#[test]
fn nothing_dark_is_sent_when_the_engine_starts_again() {
    let _alone = ONE_AT_A_TIME.lock().unwrap_or_else(|error| error.into_inner());
    let socket = receiver();
    let folder = std::env::temp_dir().join(format!("qlcrs-artnet-{}", std::process::id()));
    let engine = || {
        let adapter = env!("CARGO_BIN_EXE_qlcrs-artnet");
        let mut engine = Engine::new(Show::default(), move |_| Some(adapter.into()));
        engine.keep_state_in(folder.join("running.json"));
        engine.open(Some("show.qxw".into()), show());
        engine
    };
    // Until enough has come, because a busy computer can be much slower than the ticks.
    let play = |engine: &mut Engine, is_enough: &dyn Fn(&[u8]) -> bool| {
        let mut received = Vec::new();
        let mut ticks = 0;
        let started = Instant::now();
        while !is_enough(&received) {
            assert!(started.elapsed() < Duration::from_secs(30), "{received:?}");
            let a = Instant::now();
            engine.tick(TICK);
            let b = Instant::now();
            thread::sleep(TICK);
            ticks += 1;
            if ticks % 25 == 1 || b - a > Duration::from_millis(20) || b.elapsed() > Duration::from_millis(60) {
                eprintln!("  {ticks} at {:?}: tick {:?}, sleep {:?}, events {:?}", started.elapsed(), b - a, b.elapsed(), engine.events());
            }
            let mut packet = [0; 1024];
            while socket.recv(&mut packet).is_ok() {
                received.push(packet[18]);
                eprintln!("  {ticks} at {:?}: got {}", started.elapsed(), packet[18]);
            }
        }
        received
    };
    let mut first = engine();
    first.act(LiveAction::Start(FADE));
    let received = play(&mut first, &|received| received.last().is_some_and(|last| *last > 80));
    let before = *received.last().unwrap();
    // Like a crash: nothing is written at the end.
    drop(first);
    // What was still on its way.
    let mut packet = [0; 1024];
    thread::sleep(Duration::from_millis(300));
    while socket.recv(&mut packet).is_ok() {}

    // If the fade has ended by then, a packet only comes every few seconds.
    eprintln!("SECOND");
    let after = play(&mut engine(), &|received| received.len() >= 5);
    std::fs::remove_dir_all(&folder).unwrap();
    assert!(after.iter().all(|&value| value.saturating_add(5) >= before), "{before}, then {after:?}");
}
