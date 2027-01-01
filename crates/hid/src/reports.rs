//! What a joystick tells, as channels: first the axes, then the buttons.

use crate::device::Kind;

/// More than any joystick has. The description comes from the device and can be wrong.
const MOST_CONTROLS: usize = 512;
const MOST_BITS: usize = 1 << 16;

const DESKTOP: u32 = 1;
const BUTTONS: u32 = 9;
const X: u32 = 0x30;
const Y: u32 = 0x31;
const Z: u32 = 0x32;
const RX: u32 = 0x33;
const RY: u32 = 0x34;
const RZ: u32 = 0x35;
const SLIDER: u32 = 0x36;
const DIAL: u32 = 0x37;
const WHEEL: u32 = 0x38;
/// Windows shows programs like QLC+ six axes, and each takes the first of these that is left. From
/// `joystick.c` of Wine, because Microsoft does not document it.
const WINDOWS_AXES: [&[u32]; 6] = [
    &[X, RY],
    &[Y, RX],
    &[Z, WHEEL, SLIDER, DIAL],
    &[RZ, SLIDER, DIAL, RY, RX],
    &[SLIDER, DIAL, RY, RX],
    &[RX],
];

/// How to read the values of a joystick.
#[derive(Debug)]
pub enum Decoder {
    /// Counts the axes with the first report, which has all of them.
    Linux { axes: Option<u32> },
    /// The controls in the order of their channels.
    Described(Vec<Control>),
}

/// A place in the reports of a device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Control {
    /// The first byte of the report, or `None` if all reports are the same.
    report: Option<u8>,
    /// Where it begins, and how long it is.
    bit: usize,
    bits: usize,
    min: i64,
    max: i64,
    page: u32,
    usage: u32,
}

impl Decoder {
    pub fn linux() -> Self {
        Self::Linux { axes: None }
    }

    pub fn described(kind: Kind, description: &[u8]) -> Self {
        let (mut axes, mut buttons) = (Vec::new(), Vec::new());
        for control in controls(description) {
            match (control.page, control.usage) {
                (DESKTOP, X..=WHEEL) => axes.push(control),
                (BUTTONS, _) => buttons.push(control),
                _ => {}
            }
        }
        if kind == Kind::WindowsJoystick {
            let order = WINDOWS_AXES.iter().filter_map(|usages| {
                let mut places =
                    usages.iter().map(|usage| axes.iter().position(|axis| axis.usage == *usage));
                Some(axes.remove(places.find_map(|place| place)?))
            });
            axes = order.collect();
        }
        axes.extend(buttons);
        Self::Described(axes)
    }

    /// The channels of a report and their values.
    pub fn read(&mut self, bytes: &[u8]) -> Vec<(u32, u8)> {
        match self {
            Self::Linux { axes } => {
                let events: Vec<_> = bytes.as_chunks().0.iter().map(Event::new).collect();
                let axes = *axes.get_or_insert_with(|| {
                    let axes = events.iter().filter(|it| it.is_start && it.kind == Event::AXIS);
                    axes.count() as u32
                });
                events.into_iter().filter_map(|event| event.channel(axes)).collect()
            }
            Self::Described(controls) => {
                let values = (0..).zip(controls);
                values.filter_map(|(channel, it)| Some((channel, it.read(bytes)?))).collect()
            }
        }
    }
}

/// `js_event` of Linux.
struct Event {
    value: i16,
    kind: u8,
    number: u8,
    is_start: bool,
}

impl Event {
    const BUTTON: u8 = 1;
    const AXIS: u8 = 2;
    /// Added to the kind when it is only the state at the start.
    const START: u8 = 0x80;

    fn new(&[_, _, _, _, low, high, kind, number]: &[u8; 8]) -> Self {
        let (value, is_start) = (i16::from_ne_bytes([low, high]), kind & Self::START != 0);
        Self { value, kind: kind & !Self::START, number, is_start }
    }

    fn channel(&self, axes: u32) -> Option<(u32, u8)> {
        let number = u32::from(self.number);
        match self.kind {
            Self::BUTTON => Some((axes + number, on(self.value != 0))),
            Self::AXIS => {
                Some((number, scale(self.value.into(), i16::MIN.into(), i16::MAX.into())))
            }
            _ => None,
        }
    }
}

fn on(is_on: bool) -> u8 {
    if is_on { u8::MAX } else { 0 }
}

/// Rounds down like QLC+.
fn scale(value: i64, min: i64, max: i64) -> u8 {
    let range = (max - min).max(1);
    ((value.clamp(min, max.max(min)) - min) * 255 / range) as u8
}

impl Control {
    fn read(&self, bytes: &[u8]) -> Option<u8> {
        if self.report.is_some_and(|report| bytes.first() != Some(&report)) {
            return None;
        }
        let mut value = 0;
        for bit in 0..self.bits {
            let at = self.bit + bit;
            value |= i64::from(bytes.get(at / 8)? >> (at % 8) & 1) << bit;
        }
        if self.page == BUTTONS {
            return Some(on(value != 0));
        }
        if self.min < 0 && value >> (self.bits - 1) & 1 == 1 {
            value -= 1 << self.bits;
        }
        Some(scale(value, self.min, self.max))
    }
}

/// The settings that stay until they are changed.
#[derive(Clone, Copy, Default)]
struct Globals {
    page: u32,
    min: i64,
    max: i64,
    /// The same without a sign.
    plain_max: i64,
    bits: usize,
    count: usize,
    report: Option<u8>,
}

/// Finds the inputs in a description of reports. The numbers are those of the standard "Device
/// Class Definition for HID 1.11", 6.2.2.
fn controls(mut description: &[u8]) -> Vec<Control> {
    let mut controls = Vec::new();
    let (mut now, mut saved) = (Globals::default(), Vec::new());
    let mut usages: Vec<u32> = Vec::new();
    let mut first_usage = 0;
    // How long each report is so far.
    let mut lengths = std::collections::BTreeMap::new();
    while let Some((&head, rest)) = description.split_first() {
        let length = [0, 1, 2, 4][usize::from(head & 3)];
        let Some((data, rest)) = rest.split_at_checked(length) else { break };
        description = rest;
        let mut padded = [0; 4];
        padded[..length].copy_from_slice(data);
        let value = u32::from_le_bytes(padded);
        let unused = 32 - 8 * length as u32;
        let signed = i64::from((value.checked_shl(unused).unwrap_or(0) as i32) >> unused.min(31));
        let usage = if length == 4 { value } else { now.page << 16 | value };
        match head & !3 {
            0x04 => now.page = value,
            0x14 => now.min = signed,
            0x24 => (now.max, now.plain_max) = (signed, value.into()),
            0x74 => now.bits = value as usize,
            0x84 => now.report = Some(value as u8),
            0x94 => now.count = value as usize,
            0xa4 if saved.len() < MOST_CONTROLS => saved.push(now),
            0xb4 => now = saved.pop().unwrap_or(now),
            0x08 if usages.len() < MOST_CONTROLS => usages.push(usage),
            0x18 => first_usage = usage,
            0x28 => {
                let left = MOST_CONTROLS - usages.len();
                usages.extend((first_usage..=usage).take(left));
            }
            0x80 => {
                let start = if now.report.is_some() { 8 } else { 0 };
                let begin = lengths.entry(now.report).or_insert(start);
                let (is_constant, is_list) = (value & 1 == 1, value & 2 == 0);
                let fits =
                    (1..=32).contains(&now.bits) && now.count.saturating_mul(now.bits) <= MOST_BITS;
                // Without a sign, the largest value can look negative.
                let max = if now.max < now.min { now.plain_max } else { now.max };
                if fits && !is_constant && !is_list && !usages.is_empty() {
                    for index in 0..now.count.min(MOST_CONTROLS - controls.len()) {
                        // The last one counts for all that are left.
                        let usage = usages[index.min(usages.len() - 1)];
                        controls.push(Control {
                            report: now.report,
                            bit: *begin + index * now.bits,
                            bits: now.bits,
                            min: now.min,
                            max,
                            page: usage >> 16,
                            usage: usage & 0xffff,
                        });
                    }
                }
                *begin += now.count.saturating_mul(now.bits).min(MOST_BITS);
                usages.clear();
            }
            // Outputs, features, and the begin and end of a group.
            0x90 | 0xa0 | 0xb0 | 0xc0 => usages.clear(),
            _ => {}
        }
    }
    controls
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Report 1: X, Y and RZ with 8 bits, 4 bits for a hat, 4 of nothing, 10 buttons, 6 of nothing,
    /// and RX with 16 bits and a sign.
    const PAD: &[u8] = &[
        0x05, 1, 0x09, 5, 0xa1, 1, 0x85, 1, //
        0x09, 0x30, 0x09, 0x31, 0x09, 0x35, 0x15, 0, 0x26, 255, 0, 0x75, 8, 0x95, 3, 0x81,
        2, //
        0x09, 0x39, 0x25, 7, 0x75, 4, 0x95, 1, 0x81, 0x42, 0x81, 3, //
        0x05, 9, 0x19, 1, 0x29, 10, 0x25, 1, 0x75, 1, 0x95, 10, 0x81, 2, 0x95, 6, 0x81, 3, //
        0x05, 1, 0x09, 0x33, 0x16, 0, 0x80, 0x26, 255, 127, 0x75, 16, 0x95, 1, 0x81, 2, 0xc0,
    ];

    #[test]
    fn a_described_report_has_axes_and_then_buttons() {
        // The third button, and RX at a quarter.
        let report = [1, 10, 20, 30, 0xf8, 0b100, 0, 0x00, 0xc0];
        let mut mac = Decoder::described(Kind::MacJoystick, PAD);
        let values = mac.read(&report);
        assert_eq!(values.len(), 14);
        assert_eq!(values[..4], [(0, 10), (1, 20), (2, 30), (3, 63)]);
        let pressed: Vec<_> = values[4..].iter().filter(|(_, value)| *value > 0).collect();
        assert_eq!(pressed, [&(6, 255)]);
        assert_eq!(mac.read(&[2, 10, 20, 30, 0, 0, 0, 0, 0]), []);
    }

    #[test]
    fn windows_has_its_own_order_of_axes() {
        // The two sticks and the triggers of a controller for the Xbox: X, Y, RX, RY, Z.
        let pad = [
            0x05, 1, 0x15, 0, 0x26, 255, 0, 0x75, 8, 0x95, 5, //
            0x09, 0x30, 0x09, 0x31, 0x09, 0x33, 0x09, 0x34, 0x09, 0x32, 0x81, 2,
        ];
        let mut windows = Decoder::described(Kind::WindowsJoystick, &pad);
        let values: Vec<_> =
            windows.read(&[1, 2, 3, 4, 5]).into_iter().map(|(_, value)| value).collect();
        assert_eq!(values, [1, 2, 5, 4, 3]);
    }

    #[test]
    fn a_wrong_description_does_no_harm() {
        for end in 0..PAD.len() {
            Decoder::described(Kind::MacJoystick, &PAD[..end]).read(&[1, 2, 3]);
        }
        // Far too many, far too long, and more usages than there can be.
        let huge =
            [0x0b, 1, 0, 9, 0, 0x1a, 0, 0, 0x2a, 255, 255, 0x75, 32, 0x97, 255, 255, 255, 255];
        Decoder::described(
            Kind::MacJoystick,
            &[&huge[..], &[0x81, 2, 0x95, 255, 0x81, 2]].concat(),
        );
    }

    #[test]
    fn linux_tells_the_number_of_axes_with_the_first_events() {
        let event = |value: i16, kind, number| {
            let [low, high] = value.to_ne_bytes();
            [0, 0, 0, 0, low, high, kind, number]
        };
        let mut linux = Decoder::linux();
        let start = [
            event(0, 0x81, 0),
            event(1, 0x81, 1),
            event(0, 0x82, 0),
            event(-32768, 0x82, 1),
            // Already a movement.
            event(-32768, 2, 1),
        ];
        assert_eq!(linux.read(&start.concat()), [(2, 0), (3, 255), (0, 127), (1, 0), (1, 0)]);
        assert_eq!(linux.read(&event(32767, 2, 1)), [(1, 255)]);
        assert_eq!(linux.read(&event(1, 1, 0)), [(2, 255)]);
    }
}
