//! Plays the server. The bytes follow `Rpc.proto` and `Ola.proto` in the sources of OLA.

#![cfg(unix)]

use std::io::Read;
use std::net::{Ipv4Addr, TcpListener};
use std::time::Duration;

use qlcrs_core::Role;
use qlcrs_device::LineState;
use setup::Setup;

#[path = "../../device/tests/shared/setup.rs"]
mod setup;

/// Such that no program gets it that lets the system choose.
const PORT: u16 = 21200;

#[test]
fn a_universe_reaches_the_server_and_again_after_it_restarted() {
    let setup = Setup::new("ola", env!("CARGO_BIN_EXE_simulated-ola"), &PORT.to_string());
    setup.open(0, Role::Output, "OLA Universe 2", &[]);
    setup.wait_for(0, |state| matches!(state, LineState::Failed(_)));
    setup.send(0, &[7, 200]);
    // Universe 2, 512 values and priority 100.
    let mut wanted = [&b"\x08\x02\x12\x80\x04\x07\xc8"[..], &[0; 510], b"\x18\x64"].concat();
    let head = b"\x08\x0a\x10\x00\x1a\x0dStreamDmxData\x22\x87\x04";
    wanted.splice(0..0, *head);
    for _ in 0..2 {
        let server = TcpListener::bind((Ipv4Addr::LOCALHOST, PORT)).unwrap();
        let (mut adapter, _) = server.accept().unwrap();
        adapter.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        // The second time without new values, or the server would forget the universe.
        for number in 0..2 {
            wanted[3] = number;
            let mut header = [0; 4];
            adapter.read_exact(&mut header).unwrap();
            assert_eq!(u32::from_ne_bytes(header), 0x1000_0000 | wanted.len() as u32);
            let mut message = vec![0; wanted.len()];
            adapter.read_exact(&mut message).unwrap();
            assert_eq!(message, wanted);
        }
        setup.wait_for(0, |state| *state == LineState::Connected);
        drop((adapter, server));
        setup.wait_for(0, |state| matches!(state, LineState::Failed(_)));
    }
}
