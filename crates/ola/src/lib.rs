//! Sends to the server of the [Open Lighting Architecture](https://www.openlighting.org/ola/), which
//! runs on the same computer and knows many devices of its own.

mod message;

use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpStream};
use std::thread;
use std::time::{Duration, Instant};

use qlcrs_core::Role;
use qlcrs_device::plugged::{self, Orders, Plugged};
use qlcrs_device::{Job, Worker};

/// Where the server listens, unless somebody changed its settings.
pub const SERVER: SocketAddr = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 9010));

/// How many universes QLC+ offers.
const UNIVERSES: u32 = 4;
const PERIOD: Duration = Duration::from_millis(20);
/// The server forgets a universe that is silent for 2.5 s.
const REPEAT: Duration = Duration::from_millis(500);
/// A server that hangs has failed.
const LONGEST_WAIT: Duration = Duration::from_secs(1);

/// The adapter "OLA".
pub fn ola(server: SocketAddr) -> Plugged<Universe> {
    let find = || Some((1..=UNIVERSES).map(Universe::new).collect());
    Plugged::new(find, move |universe, orders, _| {
        let number = universe.number;
        Worker::start(orders, move |job| send(job, number, server))
    })
}

/// One of the server.
#[derive(Clone, Debug)]
pub struct Universe {
    number: u32,
    name: String,
}

impl Universe {
    fn new(number: u32) -> Self {
        Self { number, name: format!("OLA Universe {number}") }
    }
}

impl plugged::Device for Universe {
    fn path(&self) -> &str {
        &self.name
    }

    fn place(&self) -> &str {
        &self.name
    }

    fn name(&self) -> &str {
        &self.name
    }

    fn other_name(&self) -> &str {
        ""
    }

    fn can(&self, role: Role) -> bool {
        role == Role::Output
    }
}

fn send(job: &Job<Orders>, universe: u32, server: SocketAddr) -> io::Result<()> {
    let mut stream = TcpStream::connect_timeout(&server, LONGEST_WAIT)
        .map_err(|_| io::Error::other("OLA does not answer. Is olad running on this computer?"))?;
    stream.set_nodelay(true)?;
    stream.set_write_timeout(Some(LONGEST_WAIT))?;
    job.connected();
    let mut sent: Option<(Vec<u8>, Instant)> = None;
    let mut number = 0;
    while let Some((frame, false)) =
        job.orders(|orders| (orders.outputs.values().flatten().next().cloned(), orders.is_over))
    {
        if let Some(frame) = frame
            && sent
                .as_ref()
                .is_none_or(|(values, at)| *values != frame.values || at.elapsed() >= REPEAT)
        {
            stream.write_all(&message::stream(number, universe, &frame.values))?;
            number = number.wrapping_add(1);
            sent = Some((frame.values, Instant::now()));
        }
        ensure_open(&mut stream)?;
        thread::sleep(PERIOD);
    }
    Ok(())
}

/// The server does not answer to values, so only reading shows early that it has ended.
fn ensure_open(stream: &mut TcpStream) -> io::Result<()> {
    stream.set_nonblocking(true)?;
    let read = stream.read(&mut [0; 1024]);
    stream.set_nonblocking(false)?;
    match read {
        Ok(0) => Err(io::Error::other("OLA has ended")),
        Err(error) if error.kind() != io::ErrorKind::WouldBlock => Err(error),
        _ => Ok(()),
    }
}
