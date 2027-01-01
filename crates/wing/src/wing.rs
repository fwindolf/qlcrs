use std::collections::BTreeMap;

use crate::playback::{Faders, SLIDERS};

/// Pages count from 0 here and from 1 on the Playback wing.
const LAST_PAGE: u8 = 98;
/// A packet of a wing begins with this, then the version of its firmware and the flags follow.
const FROM_WING: &[u8] = b"WODD";
const TO_WING: &[u8] = b"WIDD";
const FLAGS: usize = 5;
const BUTTONS: usize = 6;

/// Channels of the Playback wing after those of its faders and buttons.
const GO: u32 = 50;
const BACK: u32 = 51;
const PAGE_DOWN: u32 = 52;
const PAGE_UP: u32 = 53;

/// The channel for each bit of the buttons of a Program wing, from the last byte to the first.
#[rustfmt::skip]
const PROGRAM_BUTTONS: [Option<u32>; 72] = {
    const NO: u32 = u32::MAX;
    let channels = [
        6, 5, NO, 4, 3, 2, 1, 0,
        14, 13, 12, 11, 10, 9, 8, 7,
        17, 16, NO, NO, NO, NO, NO, 15,
        25, 24, 23, 22, 21, 20, 19, 18,
        38, 37, 36, 30, 29, 28, 27, 26,
        56, 50, 49, 48, 47, 46, 40, 39,
        57, 35, 34, 45, 44, 55, 54, 58,
        32, 31, 43, 42, 41, 53, 52, 51,
        NO, 64, 63, 62, 61, 60, 59, 33,
    ];
    let mut buttons = [None; 72];
    let mut bit = 0;
    while bit < 72 {
        if channels[bit] != NO {
            buttons[bit] = Some(channels[bit]);
        }
        bit += 1;
    }
    buttons
};
const PROGRAM_ENCODERS: [(u32, usize); 3] = [(65, 25), (66, 26), (67, 27)];

/// The same for a Playback wing, without the faders before them.
#[rustfmt::skip]
const PLAYBACK_BUTTONS: [u32; 40] = [
    7, 6, 5, 4, 3, 2, 1, 0,
    15, 14, 13, 12, 11, 10, 9, 8,
    28, 27, 21, 20, 19, 18, 17, 16,
    31, 30, 26, 25, 24, 23, 22, 29,
    39, 38, 37, 36, 35, 34, 33, 32,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Playback,
    Shortcut,
    Program,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Playback => "Playback",
            Self::Shortcut => "Shortcut",
            Self::Program => "Program",
        }
    }

    /// `None` if the packet is not from a wing or too short for it.
    pub fn of(packet: &[u8]) -> Option<Self> {
        let flags = packet.get(FLAGS).filter(|_| packet.starts_with(FROM_WING))?;
        let (kind, length) = match flags & 3 {
            1 => (Self::Playback, 25),
            2 => (Self::Shortcut, 14),
            3 => (Self::Program, 28),
            _ => return None,
        };
        (packet.len() >= length).then_some(kind)
    }
}

/// The state of a wing.
#[derive(Debug)]
pub struct Wing {
    kind: Kind,
    page: u8,
    values: BTreeMap<u32, u8>,
    faders: Faders,
}

impl Wing {
    /// `values` is what the engine has from before.
    pub fn new(kind: Kind, values: BTreeMap<u32, u8>) -> Self {
        let heard = std::array::from_fn(|slider| values.get(&(slider as u32)).copied());
        Self { kind, page: 0, values, faders: Faders::new(heard) }
    }

    /// Returns the new values, and whether the wing has to show another page.
    pub fn hear(&mut self, packet: &[u8]) -> (Vec<(u32, u8)>, bool) {
        let mut now = Vec::new();
        let before = self.page;
        match self.kind {
            Kind::Playback => {
                // 0 is a button that is down, for all wings.
                let is_down = |bit: u8| packet[BUTTONS] >> bit & 1 == 0;
                self.turn_page(is_down(7), is_down(6));
                for (channel, bit) in [(PAGE_UP, 7), (PAGE_DOWN, 6), (GO, 4), (BACK, 5)] {
                    now.push((channel, on(is_down(bit))));
                }
                let pressed = pressed(&packet[7..12]);
                let buttons = PLAYBACK_BUTTONS.iter().zip(pressed);
                now.extend(buttons.map(|(button, is_on)| (button + SLIDERS as u32, on(is_on))));
                let positions = std::array::from_fn(|slider| packet[15 + slider]);
                for ((slider, position), counts) in
                    (0..).zip(positions).zip(self.faders.hear(&positions))
                {
                    // The first packet only shows where a fader stands.
                    self.values.entry(slider).or_insert(position);
                    now.extend(counts.map(|value| (slider, value)));
                }
            }
            Kind::Shortcut => {
                self.turn_page(packet[FLAGS] >> 3 & 1 == 0, packet[FLAGS] >> 2 & 1 == 0);
                for (key, is_on) in (0..).zip(pressed(&packet[BUTTONS..14])) {
                    // Each byte begins with its highest bit. The last four are no buttons.
                    let channel = key / 8 * 8 + 7 - key % 8;
                    if channel < 60 {
                        now.push((channel, on(is_on)));
                    }
                }
            }
            Kind::Program => {
                for (channel, is_on) in PROGRAM_BUTTONS.iter().zip(pressed(&packet[BUTTONS..15])) {
                    now.extend(channel.map(|channel| (channel, on(is_on))));
                }
                for (channel, byte) in PROGRAM_ENCODERS {
                    let value = *self.values.get(&channel).unwrap_or(&0);
                    // It only tells the direction.
                    now.push(match packet[byte] {
                        255 => (channel, value.wrapping_add(1)),
                        1 => (channel, value.wrapping_sub(1)),
                        _ => (channel, value),
                    });
                }
            }
        }
        now.retain(|&(channel, value)| self.values.insert(channel, value).unwrap_or(0) != value);
        (now, self.page != before)
    }

    fn turn_page(&mut self, up: bool, down: bool) {
        // Playback wings can have both down at once, which changes nothing.
        if up {
            self.page = if self.page == LAST_PAGE { 0 } else { self.page + 1 };
        }
        if down {
            self.page = self.page.checked_sub(1).unwrap_or(LAST_PAGE);
        }
    }

    /// Returns whether the wing has to show another page.
    pub fn follow(&mut self, channel: u32, value: u8) -> bool {
        if self.kind != Kind::Playback {
            return false;
        }
        // The console only tells about the page that is open.
        if channel < SLIDERS as u32 {
            self.faders.follow(channel as usize, value);
        }
        let is_page = matches!(channel, PAGE_DOWN | PAGE_UP);
        if is_page {
            self.page = value.min(LAST_PAGE);
        }
        is_page
    }

    /// What makes the wing show its page. `None` for one that shows none.
    pub fn page_packet(&self) -> Option<[u8; 41]> {
        let shown = match self.kind {
            Kind::Playback => self.page + 1,
            // Two decimal digits.
            Kind::Shortcut => ((self.page / 10) << 4) | (self.page % 10),
            Kind::Program => return None,
        };
        let mut packet = [0; 41];
        packet[..TO_WING.len()].copy_from_slice(TO_WING);
        // The version of the message.
        packet[4] = 1;
        packet[37] = shown;
        Some(packet)
    }
}

fn on(is_on: bool) -> u8 {
    if is_on { u8::MAX } else { 0 }
}

/// Whether each button is down, from the last byte to the first and from the lowest bit on.
fn pressed(bytes: &[u8]) -> impl Iterator<Item = bool> {
    bytes.iter().rev().flat_map(|byte| (0..8).map(move |bit| byte >> bit & 1 == 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(flags: u8) -> Vec<u8> {
        let mut packet = [FROM_WING, &[1, flags], &[255; 9], &[0; 13]].concat();
        if flags & 3 == 1 {
            packet[12..].fill(0);
        }
        packet
    }

    /// The expected ones are those in the unit tests of QLC+: the byte, the bit and the channel.
    #[test]
    fn buttons_have_the_channels_of_qlc_plus() {
        let playback = [(11, 7, 10), (11, 0, 17), (9, 7, 26), (8, 6, 32), (9, 0, 38), (8, 7, 39)];
        let shortcut = [(13, 7, 0), (13, 0, 7), (12, 7, 8), (6, 7, 56), (6, 4, 59)];
        let program = [(14, 7, 0), (14, 0, 6), (13, 7, 7), (12, 1, 16), (6, 7, 33), (6, 1, 64)];
        for (flags, kind, buttons) in [
            (0xfd, Kind::Playback, &playback[..]),
            (0xfe, Kind::Shortcut, &shortcut),
            (0xff, Kind::Program, &program),
        ] {
            let mut wing = Wing::new(kind, BTreeMap::new());
            assert_eq!(Kind::of(&packet(flags)), Some(kind));
            assert_eq!(wing.hear(&packet(flags)), (vec![], false));
            for &(byte, bit, channel) in buttons {
                let mut pressed = packet(flags);
                pressed[byte] = !(1 << bit);
                assert_eq!(wing.hear(&pressed).0, [(channel, 255)], "{kind:?} {byte} {bit}");
                assert_eq!(wing.hear(&packet(flags)).0, [(channel, 0)]);
            }
        }
    }

    #[test]
    fn encoders_count_and_wrap() {
        let mut wing = Wing::new(Kind::Program, [(66, 7)].into());
        let mut turned = packet(0xff);
        (turned[25], turned[26]) = (1, 255);
        assert_eq!(wing.hear(&turned).0, [(65, 255), (66, 8)]);
        assert_eq!(wing.hear(&turned).0, [(65, 254), (66, 9)]);
    }

    #[test]
    fn a_wing_shows_its_page() {
        let mut shortcut = Wing::new(Kind::Shortcut, BTreeMap::new());
        let shown = |wing: &Wing| wing.page_packet().unwrap()[37];
        // Down from the first page is the last one, number 98 in decimal digits.
        assert!(shortcut.hear(&packet(0b1111_1010)).1);
        assert_eq!(shown(&shortcut), 0x98);
        assert!(shortcut.hear(&packet(0b1111_0110)).1);
        assert_eq!(shown(&shortcut), 0);

        let mut playback = Wing::new(Kind::Playback, BTreeMap::new());
        let mut up = packet(0xfd);
        up[6] = 0x7f;
        assert_eq!(playback.hear(&up), (vec![(PAGE_UP, 255)], true));
        assert_eq!(shown(&playback), 2);
        assert!(playback.follow(PAGE_DOWN, 5));
        assert_eq!(shown(&playback), 6);
        assert_eq!(playback.page_packet().unwrap()[..5], *b"WIDD\x01");
    }

    #[test]
    fn short_and_strange_packets_are_from_no_wing() {
        for flags in [0xfd, 0xfe, 0xff] {
            let packet = packet(flags);
            for length in 0..packet.len() {
                if let Some(kind) = Kind::of(&packet[..length]) {
                    Wing::new(kind, BTreeMap::new()).hear(&packet[..length]);
                }
            }
        }
        assert_eq!(Kind::of(b"WIDD\x01\xff----------------------"), None);
        assert_eq!(Kind::of(&packet(0xfc)), None);
    }
}
