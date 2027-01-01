//! Finds the DMX frames in what a cable without a chip of its own receives.
//!
//! A frame is a break, a start code and the values. The break arrives as a byte 0. Linux marks it: it
//! writes 255, 0, 0, and doubles each 255 that is a value. Its driver for FTDI works with packets of 62
//! bytes, and that leaves traces:
//! - The packet after a break can be taken for a break itself if its last byte is 0.
//! - If the chip also reports the break as an error, no 255 in the packet that ends with it is doubled,
//!   and maybe none in the packet after it.
//!
//! So where a frame ends follows from the length of a whole universe first, and from the marks alone only
//! if that does not fit.

use qlcrs_core::UNIVERSE_SIZE;

const MARK: [u8; 3] = [255, 0, 0];
const PACKET: usize = 62;
/// The start code and all channels.
const WHOLE: usize = 1 + UNIVERSE_SIZE;
/// Where the packet begins that ends with the break after a whole universe.
const LAST_PACKET: usize = WHOLE / PACKET * PACKET;
/// Two whole universes in which every value is doubled, and their marks.
const MOST_BYTES: usize = 4 * (WHOLE + MARK.len());

#[derive(Debug)]
pub struct Frames {
    /// Whether the system marks breaks.
    is_marked: bool,
    /// Whether it did so. Otherwise, a pause has to show where a frame ends.
    has_breaks: bool,
    bytes: Vec<u8>,
    /// How many bytes the last frame had.
    length: usize,
}

/// What begins at a place among the bytes.
enum Part {
    /// The start code and the values, and how many bytes they took, without the mark at the end.
    Frame(Vec<u8>, usize),
    Nothing,
    /// The end has not come yet.
    Unfinished,
}

impl Frames {
    pub fn new(is_marked: bool) -> Self {
        Self { is_marked, has_breaks: false, bytes: Vec::new(), length: 0 }
    }

    /// Returns the latest values that are complete now.
    pub fn add(&mut self, bytes: &[u8]) -> Option<Vec<u8>> {
        self.bytes.extend(bytes);
        let mut latest = None;
        if self.is_marked {
            if !self.has_breaks
                && let Some(at) = find_mark(&self.bytes)
            {
                self.bytes.drain(..at);
                self.has_breaks = true;
            }
            while self.has_breaks && !MARK.starts_with(&self.bytes) {
                let part = match self.bytes.strip_prefix(&MARK) {
                    Some(rest) => next(rest),
                    None => Part::Nothing,
                };
                match part {
                    Part::Frame(frame, length) => {
                        self.bytes.drain(..MARK.len() + length);
                        latest = self.accept(&frame).or(latest);
                    }
                    Part::Nothing => {
                        self.has_breaks = false;
                        self.bytes.remove(0);
                        return self.add(&[]).or(latest);
                    }
                    Part::Unfinished => break,
                }
            }
        }
        if self.bytes.len() > MOST_BYTES {
            // What remains is too long for a frame, also after a pause.
            self.has_breaks = false;
            self.bytes.drain(..self.bytes.len() - MOST_BYTES);
        }
        latest
    }

    /// Nothing came for a while. Returns the values that ended with that.
    pub fn pause(&mut self) -> Option<Vec<u8>> {
        let bytes = std::mem::take(&mut self.bytes);
        if self.has_breaks {
            let rest = bytes.strip_prefix(&MARK)?;
            // Without the mark that would end it.
            let whole = PLAIN.iter().find_map(|is_plain| {
                let (frame, length) = values(rest, *is_plain).ok()?;
                (length == rest.len()).then_some(frame)
            });
            return self.accept(&whole.unwrap_or_else(|| without_doubles(rest)));
        }
        let bytes = if self.is_marked { without_doubles(&bytes) } else { bytes };
        let (&first, frame) = bytes.split_first()?;
        if first != 0 {
            self.length = 0;
            return None;
        }
        self.accept(frame)
    }

    /// A frame with another length than the one before is most likely a piece of one.
    fn accept(&mut self, frame: &[u8]) -> Option<Vec<u8>> {
        let is_same = std::mem::replace(&mut self.length, frame.len()) == frame.len();
        let [0, values @ ..] = frame else { return None };
        if !is_same || values.is_empty() || values.len() > UNIVERSE_SIZE {
            return None;
        }
        // Like in QLC+, channels that are not sent are dark.
        let mut values = values.to_vec();
        values.resize(UNIVERSE_SIZE, 0);
        Some(values)
    }
}

/// Where in a whole universe no 255 is doubled, the most likely first.
const PLAIN: [fn(usize) -> bool; 3] =
    [|_| false, |place| place >= LAST_PACKET, |place| !(PACKET..LAST_PACKET).contains(&place)];

/// The frame after a mark.
fn next(bytes: &[u8]) -> Part {
    for is_plain in PLAIN {
        match whole(bytes, is_plain) {
            Part::Nothing => {}
            // A less likely one may fit already, but by chance.
            part => return part,
        }
    }
    shorter(bytes)
}

/// A whole universe with a mark after it.
fn whole(bytes: &[u8], is_plain: fn(usize) -> bool) -> Part {
    match values(bytes, is_plain) {
        Ok((frame, length)) => match &bytes[length..] {
            [255, 0, 0, ..] => Part::Frame(frame, length),
            rest if MARK.starts_with(rest) => Part::Unfinished,
            _ => Part::Nothing,
        },
        Err(part) => part,
    }
}

/// As many bytes as a whole universe has, and how many they took.
fn values(bytes: &[u8], is_plain: fn(usize) -> bool) -> Result<(Vec<u8>, usize), Part> {
    let (mut frame, mut at) = (Vec::with_capacity(WHOLE), 0);
    while frame.len() < WHOLE {
        let (byte, length) = match &bytes[at..] {
            [] => return Err(Part::Unfinished),
            [255, 0, 0, ..] if frame.len() == PACKET - 1 => (0, MARK.len()),
            [byte, ..] if is_plain(frame.len()) => (*byte, 1),
            rest => value(rest, frame.len())?,
        };
        frame.push(byte);
        at += length;
    }
    Ok((frame, at))
}

/// A frame up to the next mark.
fn shorter(bytes: &[u8]) -> Part {
    let (mut frame, mut at) = (Vec::new(), 0);
    loop {
        match value(&bytes[at..], frame.len()) {
            Ok((byte, length)) => {
                frame.push(byte);
                at += length;
            }
            // Only a mark ends it.
            Err(Part::Nothing) => return Part::Frame(frame, at),
            Err(part) => return part,
        }
        if frame.len() > WHOLE {
            return Part::Nothing;
        }
    }
}

/// The value that the bytes begin with, and how many of them it takes. It fails with `Nothing` if they
/// begin with a break.
fn value(bytes: &[u8], place: usize) -> Result<(u8, usize), Part> {
    match bytes {
        [] | [255] | [255, 0] => Err(Part::Unfinished),
        [255, 255, ..] => Ok((255, 2)),
        [255, 0, 0, ..] if place == PACKET - 1 => Ok((0, MARK.len())),
        [255, 0, 0, ..] => Err(Part::Nothing),
        [byte, ..] => Ok((*byte, 1)),
    }
}

fn find_mark(bytes: &[u8]) -> Option<usize> {
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at..] {
            [255, 255, ..] => at += 2,
            [255, 0, 0, ..] => return Some(at),
            _ => at += 1,
        }
    }
    None
}

fn without_doubles(bytes: &[u8]) -> Vec<u8> {
    let (mut plain, mut is_second) = (Vec::with_capacity(bytes.len()), false);
    for &byte in bytes {
        is_second = byte == 255 && !is_second && plain.last() == Some(&255);
        if !is_second {
            plain.push(byte);
        }
    }
    plain
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the chip and its driver do.
    #[derive(Clone, Copy, Debug)]
    struct Chip {
        /// It still reports a break with the packet after it.
        stays: bool,
        /// It reports an error with each break.
        is_error: bool,
        /// The sender rests so long that the chip does not wait for the next break.
        rests: bool,
    }

    const PLAIN_CHIP: Chip = Chip { stays: false, is_error: false, rests: false };

    /// What `ftdi_process_packet` and `n_tty` of Linux 6 make of frames, each with a break before it,
    /// packet by packet.
    fn linux(frames: &[Vec<u8>], chip: Chip) -> Vec<Vec<u8>> {
        let (mut packets, mut bytes) = (Vec::new(), Vec::new());
        for frame in frames {
            if chip.rests && !bytes.is_empty() {
                packets.push((std::mem::take(&mut bytes), false));
            }
            bytes.push(0);
            packets.push((std::mem::take(&mut bytes), true));
            for &byte in frame {
                bytes.push(byte);
                if bytes.len() == PACKET {
                    packets.push((std::mem::take(&mut bytes), false));
                }
            }
        }
        if chip.rests {
            packets.push((bytes, false));
        }
        let mut was_break = false;
        let read = packets.into_iter().map(|(packet, is_break)| {
            let reports = is_break || was_break && chip.stays;
            was_break = is_break;
            let (&last, others) = packet.split_last().unwrap();
            let double = |byte: u8| match byte {
                255 if !(reports && chip.is_error) => vec![255, 255],
                _ => vec![byte],
            };
            let mut read: Vec<_> = others.iter().flat_map(|&byte| double(byte)).collect();
            read.extend(if reports && last == 0 { MARK.to_vec() } else { double(last) });
            read
        });
        read.collect()
    }

    /// A start code and as many values, some of them not dark.
    fn frame(count: usize, lit: &[(usize, u8)]) -> Vec<u8> {
        let mut frame = vec![0; 1 + count];
        for &(channel, value) in lit {
            frame[channel] = value;
        }
        frame
    }

    /// The values must be found, and no others, however the bytes are cut.
    fn check(frame: &[u8], chip: Chip) {
        let mut wanted = frame[1..].to_vec();
        wanted.resize(UNIVERSE_SIZE, 0);
        // Enough bytes to see that a short one is not a whole universe.
        let repeated = 6 + 2 * WHOLE / frame.len();
        let packets = linux(&vec![frame.to_vec(); repeated], chip);
        let bytes = packets.concat();
        let pieces = |size| bytes.chunks(size).map(<[u8]>::to_vec).collect();
        for parts in [packets, pieces(1), pieces(40), pieces(1000)] {
            let mut frames = Frames::new(true);
            frames.add(&[9]);
            let found: Vec<_> = parts.iter().filter_map(|part| frames.add(part)).collect();
            assert!(found.iter().all(|values| *values == wanted), "{chip:?}");
            assert!(!found.is_empty(), "{chip:?}");
        }
    }

    #[test]
    fn whole_universes_are_found_whatever_the_chip_reports() {
        let scenes: [&[(usize, u8)]; 9] = [
            &[],
            &[(1, 255)],
            &[(1, 7), (62, 100), (512, 3)],
            &[(61, 255), (62, 255)],
            &[(510, 255)],
            &[(500, 255), (505, 255)],
            &[(500, 255), (505, 255), (510, 255)],
            &[(496, 255), (511, 255), (512, 255)],
            &[(512, 255)],
        ];
        let full: Vec<_> = (1..=512).map(|channel| (channel, 255)).collect();
        for (stays, is_error) in [(false, false), (false, true), (true, false), (true, true)] {
            for lit in scenes.into_iter().chain([&full[..]]) {
                check(&frame(512, lit), Chip { stays, is_error, rests: false });
            }
        }
        for lit in scenes.into_iter().chain([&full[..]]) {
            check(&frame(512, lit), Chip { rests: true, ..PLAIN_CHIP });
            check(&frame(512, lit), Chip { rests: true, stays: true, ..PLAIN_CHIP });
            check(&frame(512, lit), Chip { rests: true, is_error: true, ..PLAIN_CHIP });
        }
    }

    #[test]
    fn shorter_universes_are_found() {
        for (count, lit) in [(24, 24), (100, 62), (100, 70), (400, 255)] {
            let frame = frame(count, &[(1, 255), (lit, 9)]);
            check(&frame, PLAIN_CHIP);
            check(&frame, Chip { stays: true, ..PLAIN_CHIP });
        }
    }

    #[test]
    fn a_frame_that_nothing_follows_counts_after_a_pause() {
        for count in [100, 512] {
            let last = frame(count, &[(1, 255), (count, 255)]);
            let chip = Chip { rests: true, ..PLAIN_CHIP };
            let packets = linux(&[frame(count, &[]), last.clone()], chip);
            let mut frames = Frames::new(true);
            for packet in packets {
                assert_eq!(frames.add(&packet), None);
            }
            assert_eq!(frames.pause().unwrap()[..count], last[1..]);
            assert_eq!(frames.pause(), None);
            let packets = linux(&[last.clone(), last.clone()], chip);
            let found: Vec<_> = packets.iter().filter_map(|packet| frames.add(packet)).collect();
            assert!(!found.is_empty() || frames.pause().is_some());
        }
    }

    #[test]
    fn pieces_and_other_start_codes_are_no_light() {
        let (light, mut text) = (frame(512, &[(1, 7)]), frame(512, &[(1, 8)]));
        text[0] = 0xcc;
        let piece = frame(200, &[(1, 9)]);
        let all = [&light, &light, &text, &light, &piece, &light, &light, &light].map(Clone::clone);
        let mut frames = Frames::new(true);
        let bytes = linux(&all, PLAIN_CHIP).concat();
        let found: Vec<_> = bytes.iter().filter_map(|&byte| frames.add(&[byte])).collect();
        assert_eq!(found.iter().map(|values| values[0]).collect::<Vec<_>>(), [7; 3]);
    }

    #[test]
    fn without_marks_a_frame_ends_with_a_pause() {
        for is_marked in [false, true] {
            let mut frames = Frames::new(is_marked);
            let mut send = |bytes: &[u8]| {
                assert_eq!(frames.add(bytes), None);
                frames.pause().map(|values| [values[0], values[1], values[2]])
            };
            let full: &[u8] = if is_marked { &[255, 255] } else { &[255] };
            let frame = |last: u8| [&[0, 0], full, &[2, last]].concat();
            assert_eq!(send(&frame(3)), None);
            assert_eq!(send(&frame(3)), Some([255, 2, 3]));
            // It was already running.
            assert_eq!(send(&[&[9], full, &[2, 3]].concat()), None);
            assert_eq!(send(&[1; 9000]), None);
            assert_eq!(send(&frame(4)), None);
            assert_eq!(send(&frame(4)), Some([255, 2, 4]));
            assert_eq!(send(&[]), None);
        }
    }
}
