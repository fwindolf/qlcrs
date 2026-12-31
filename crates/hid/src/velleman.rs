use std::io;
use std::thread;
use std::time::{Duration, Instant};

use qlcrs_core::UNIVERSE_SIZE;
use qlcrs_device::Job;
use qlcrs_device::plugged::Orders;

use crate::device::Port;

/// 8 bytes, after the number of the report.
type Packet = [u8; 9];

/// What a packet begins with. The protocol is described at
/// <https://k8062forlinux.sourceforge.net/usbproto.php>, while QLC+ uses a library of the maker.
const START: u8 = 4;
const GO_ON: u8 = 2;
const ONE: u8 = 3;

/// How often to send at most. The device itself takes only so many packets in a second, and writing
/// waits for it.
const PERIOD: Duration = Duration::from_millis(25);
/// The device never gets fewer channels.
const FEWEST: usize = 22;

/// Sends the universe again and again, because the device does not repeat it.
pub fn send(job: &Job<Orders>, port: &mut dyn Port) -> io::Result<()> {
    job.connected();
    // A channel that is not used any more still has to go dark.
    let mut used = FEWEST;
    while let Some((frame, false)) =
        job.orders(|orders| (orders.outputs.values().flatten().next().cloned(), orders.is_over))
    {
        let next = Instant::now() + PERIOD;
        if let Some(frame) = frame {
            used = used.max(frame.used.into());
            for packet in packets(&frame.values, used) {
                port.write(&packet)?;
            }
        }
        thread::sleep(next.saturating_duration_since(Instant::now()));
    }
    Ok(())
}

/// Has at least as many channels as are used. More would only make the device slower.
fn packets(values: &[u8], used: usize) -> Vec<Packet> {
    let packet = |start: &[u8], values: &[u8]| {
        let mut packet = [0; 9];
        packet[1..][..start.len()].copy_from_slice(start);
        packet[1 + start.len()..][..values.len()].copy_from_slice(values);
        packet
    };
    let mut all = [0; UNIVERSE_SIZE];
    let length = values.len().min(all.len());
    all[..length].copy_from_slice(&values[..length]);
    // The second byte is the first channel that follows.
    let (first, rest) = all.split_at(6);
    let (sevens, last) = rest.as_chunks::<7>();
    let mut packets = vec![packet(&[START, 1], first)];
    packets.extend(sevens.iter().map(|seven| packet(&[GO_ON], seven)));
    // The device must not get more channels than there are.
    packets.extend(last.iter().map(|value| packet(&[ONE], &[*value])));
    let mut channels = 0;
    packets.retain(|packet| {
        let is_needed = channels < used;
        channels += match packet[1] {
            START => 6,
            GO_ON => 7,
            _ => 1,
        };
        is_needed
    });
    packets
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packets_hold_every_channel_once() {
        let values: Vec<_> = (0..512).map(|channel| channel as u8).collect();
        let all = packets(&values, 512);
        assert_eq!(all.len(), 1 + 72 + 2);
        assert_eq!(all[0], [0, 4, 1, 0, 1, 2, 3, 4, 5]);
        assert_eq!(all[1], [0, 2, 6, 7, 8, 9, 10, 11, 12]);
        assert_eq!(all[72], [0, 2, 247, 248, 249, 250, 251, 252, 253]);
        assert_eq!(all[73..], [[0, 3, 254, 0, 0, 0, 0, 0, 0], [0, 3, 255, 0, 0, 0, 0, 0, 0]]);
        assert_eq!(packets(&values, 22), all[..4]);
        assert_eq!(packets(&values, 28), all[..5]);
    }
}
