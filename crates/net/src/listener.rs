use std::io::{self, ErrorKind};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::sync::{Arc, Weak};
use std::thread;
use std::time::Duration;

use socket2::{Domain, Protocol, Socket, Type};

/// How long a listener that is no longer needed can go on.
const NOTICE_END: Duration = Duration::from_millis(100);
/// The largest that UDP allows.
const LONGEST_PACKET: usize = 1 << 16;

/// A socket for a port that other programs on this computer can use at the same time.
pub fn bind_shared(address: Ipv4Addr, port: u16) -> io::Result<UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    socket.set_broadcast(true)?;
    socket.set_reuse_address(true)?;
    #[cfg(all(unix, not(target_os = "linux")))]
    socket.set_reuse_port(true)?;
    socket.bind(&SocketAddrV4::new(address, port).into())?;
    Ok(socket.into())
}

/// Listens until it is dropped.
#[derive(Debug)]
pub struct Listener {
    _alive: Arc<()>,
}

impl Listener {
    /// `hear` is called from another thread for every packet.
    pub fn start(
        socket: UdpSocket,
        hear: impl FnMut(&[u8], SocketAddr) + Send + 'static,
    ) -> io::Result<Self> {
        socket.set_read_timeout(Some(NOTICE_END))?;
        let alive = Arc::new(());
        let needed = Arc::downgrade(&alive);
        thread::spawn(move || listen(&socket, &needed, hear));
        Ok(Self { _alive: alive })
    }
}

fn listen(socket: &UdpSocket, needed: &Weak<()>, mut hear: impl FnMut(&[u8], SocketAddr)) {
    let mut packet = vec![0; LONGEST_PACKET];
    while needed.strong_count() > 0 {
        match socket.recv_from(&mut packet) {
            Ok((length, sender)) => hear(&packet[..length], sender),
            Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            // Such as a computer that did not want a packet of ours, which Windows tells here. The
            // next packet can be fine.
            Err(_) => thread::sleep(Duration::from_millis(10)),
        }
    }
}
