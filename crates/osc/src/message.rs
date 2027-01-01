/// Bundles can contain bundles. Nobody sends them deeper than this.
const DEEPEST: u8 = 8;

/// A message with one number for each value.
pub fn write(path: &str, values: &[u8]) -> Vec<u8> {
    let mut packet = Vec::new();
    let mut text = |text: &[u8]| {
        packet.extend(text);
        // At least one zero, up to a multiple of 4.
        packet.resize((packet.len() / 4 + 1) * 4, 0);
    };
    text(path.as_bytes());
    text(format!(",{}", "f".repeat(values.len())).as_bytes());
    for &value in values {
        packet.extend((f32::from(value) / 255.0).to_be_bytes());
    }
    packet
}

/// Calls `hear` for every message of a packet with its path and its numbers as DMX values.
pub fn read(packet: &[u8], hear: &mut impl FnMut(&str, &[u8])) {
    read_nested(packet, hear, DEEPEST);
}

fn read_nested(packet: &[u8], hear: &mut impl FnMut(&str, &[u8]), depth: u8) {
    // The time in it is ignored, like in QLC+.
    if let Some(mut elements) = packet.strip_prefix(b"#bundle\0").and_then(|rest| rest.get(8..)) {
        while let Some((size, rest)) = elements.split_first_chunk() {
            let Some((element, rest)) = rest.split_at_checked(u32::from_be_bytes(*size) as usize)
            else {
                return;
            };
            if let Some(depth) = depth.checked_sub(1) {
                read_nested(element, hear, depth);
            }
            elements = rest;
        }
    } else if let Some((path, values)) = read_message(packet)
        && !values.is_empty()
    {
        hear(path, &values);
    }
}

fn read_message(mut packet: &[u8]) -> Option<(&str, Vec<u8>)> {
    let path = take_text(&mut packet)?;
    let kinds = take_text(&mut packet)?.strip_prefix(',')?;
    let mut values = Vec::new();
    for kind in kinds.chars() {
        // A message that ends too early counts as far as it goes.
        let Some(value) = take_value(kind, &mut packet) else { break };
        values.extend(value);
    }
    Some((path, values))
}

/// `None` if the packet does not contain it, `Some(None)` if it is not a number.
fn take_value(kind: char, packet: &mut &[u8]) -> Option<Option<u8>> {
    // Cut off like in QLC+, but a number that does not fit is not taken for a small one.
    let from_unit = |number: f64| (number * 255.0) as u8;
    Some(match kind {
        'i' => {
            let number = u32::from_be_bytes(take(packet)?);
            // Like in QLC+, large numbers count as part of 24 bits.
            Some(u8::try_from(number).unwrap_or((number / 0x00FF_FFFF) as u8))
        }
        'f' => Some(from_unit(f32::from_be_bytes(take(packet)?).into())),
        'd' => Some(from_unit(f64::from_be_bytes(take(packet)?))),
        'h' | 't' => {
            take::<8>(packet)?;
            None
        }
        'c' | 'r' | 'm' => {
            take::<4>(packet)?;
            None
        }
        's' | 'S' => {
            take_text(packet)?;
            None
        }
        'b' => {
            let size = u32::from_be_bytes(take(packet)?) as usize;
            *packet = packet.get(size.checked_next_multiple_of(4)?..)?;
            None
        }
        // These have no content.
        _ => None,
    })
}

fn take<const SIZE: usize>(packet: &mut &[u8]) -> Option<[u8; SIZE]> {
    let (bytes, rest) = packet.split_first_chunk()?;
    *packet = rest;
    Some(*bytes)
}

fn take_text<'a>(packet: &mut &'a [u8]) -> Option<&'a str> {
    let length = packet.iter().position(|&byte| byte == 0)?;
    let text = std::str::from_utf8(&packet[..length]).ok()?;
    // Some programs leave out the zeros at the very end.
    *packet = packet.get((length / 4 + 1) * 4..).unwrap_or_default();
    Some(text)
}

/// The number that QLC+ gives a control: the CRC-16/X-25 of its path.
pub fn channel(path: &str) -> u32 {
    // QLC+ takes the length from the text in UTF-16, which is shorter than UTF-8.
    let length = path.encode_utf16().count();
    let crc =
        path.as_bytes()[..length].iter().fold(0xFFFFu16, |crc, &byte| {
            (0..8).fold(crc ^ u16::from(byte), |crc, _| {
                if crc & 1 == 1 { crc >> 1 ^ 0x8408 } else { crc >> 1 }
            })
        });
    u32::from(!crc)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heard(packet: &[u8]) -> Vec<(String, Vec<u8>)> {
        let mut heard = Vec::new();
        read(packet, &mut |path, values| heard.push((path.to_owned(), values.to_vec())));
        heard
    }

    /// `#bundle`, a time and the size of each element before it.
    fn bundle(elements: &[Vec<u8>]) -> Vec<u8> {
        let mut packet = b"#bundle\0\0\0\0\0\0\0\0\x01".to_vec();
        for element in elements {
            packet.extend((element.len() as u32).to_be_bytes());
            packet.extend(element);
        }
        packet
    }

    #[test]
    fn a_bundle_contains_messages_and_bundles() {
        let inner = bundle(&[write("/b", &[2, 3]), write("/c", &[4])]);
        let packet = bundle(&[write("/a", &[255]), inner]);
        let expected = [("/a", vec![255]), ("/b", vec![2, 3]), ("/c", vec![4])];
        assert_eq!(heard(&packet), expected.map(|(path, values)| (path.to_owned(), values)));
    }

    #[test]
    fn numbers_become_dmx_values_and_other_things_are_skipped() {
        // Specification of OSC 1.0: a blob has a size and is filled up to 4 bytes.
        let text = b"/x\0\0,sbTif\0\0ab\0\0\0\0\0\x01z\0\0\0";
        let cases: [(u32, f32, [u8; 2]); 5] = [
            (0, 0.0, [0, 0]),
            (200, 0.5, [200, 127]),
            (256, 1.0, [0, 255]),
            (0x7FFF_FFFF, 2.0, [128, 255]),
            (0x00FF_FFFF, -1.0, [1, 0]),
        ];
        for (whole, number, expected) in cases {
            let packet = [&text[..], &whole.to_be_bytes(), &number.to_be_bytes()].concat();
            assert_eq!(heard(&packet), [("/x".to_owned(), expected.to_vec())], "{whole} {number}");
        }
    }

    #[test]
    fn a_broken_packet_does_no_harm() {
        let mut deep = write("/a", &[1]);
        for _ in 0..1000 {
            deep = bundle(&[deep]);
        }
        assert_eq!(heard(&deep), []);
        let whole = bundle(&[b"/x\0\0,sbd\0\0\0\0ab\0\0\0\0\0\x05zzzzz\0\0\0abcdefgh".to_vec()]);
        for end in 0..whole.len() {
            assert_eq!(heard(&whole[..end]), [], "{end} bytes");
        }
        let endless = [&b"/x\0\0,b\0\0"[..], &[0xFF; 4]].concat();
        assert_eq!(heard(&endless), []);
    }
}
