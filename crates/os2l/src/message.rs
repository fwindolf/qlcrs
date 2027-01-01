use serde_json::Value;

/// QLC+ has a fixed channel for the beat.
const BEAT: u32 = 8341;
/// More than any message has. A program that never ends one is broken.
const LONGEST_MESSAGE: usize = 1 << 14;

/// A control that was moved.
#[derive(Debug, PartialEq, Eq)]
pub struct Event {
    pub channel: u32,
    pub value: u8,
    pub name: String,
}

/// Takes the messages of one program apart. They follow each other without anything in between.
#[derive(Debug, Default)]
pub struct Reader(Vec<u8>);

impl Reader {
    pub fn add(&mut self, bytes: &[u8]) {
        self.0.extend(bytes);
    }

    /// The next message that means something.
    pub fn next_event(&mut self) -> Option<Event> {
        // A bracket in a name ends the message, too, like in QLC+.
        while let Some(end) = self.0.iter().position(|&byte| byte == b'}') {
            let message: Vec<_> = self.0.drain(..=end).collect();
            if let Some(event) = read(&message) {
                return Some(event);
            }
        }
        if self.0.len() > LONGEST_MESSAGE {
            self.0.clear();
        }
        None
    }
}

fn read(message: &[u8]) -> Option<Event> {
    let message: Value = serde_json::from_slice(message).ok()?;
    match message["evt"].as_str()? {
        "btn" => {
            let name = message["name"].as_str().unwrap_or_default();
            let value = if message["state"] == "off" { 0 } else { 255 };
            Some(Event { channel: channel(name), value, name: name.into() })
        }
        "cmd" => {
            // A number that is not a whole one counts as 0 in Qt, and a negative one starts from the
            // other end.
            let whole = |id: f64| id.fract() == 0.0 && id == f64::from(id as i32);
            let id = message["id"].as_f64().filter(|&id| whole(id)).unwrap_or_default();
            let channel = (id as i32).cast_unsigned();
            let value = message["param"].as_f64().unwrap_or_default() as u8;
            Some(Event { channel, value, name: format!("cmd{channel}") })
        }
        "beat" => Some(Event { channel: BEAT, value: 255, name: "beat".into() }),
        _ => None,
    }
}

/// QLC+ counts the characters, but takes as many bytes. That leaves out the end of names with other
/// letters than English ones.
fn channel(name: &str) -> u32 {
    checksum(&name.as_bytes()[..name.encode_utf16().count()]).into()
}

/// `qChecksum` of Qt, which is the CRC-16 of X.25.
fn checksum(bytes: &[u8]) -> u16 {
    let crc =
        bytes.iter().fold(u16::MAX, |crc, &byte| {
            (0..8).fold(crc ^ u16::from(byte), |crc, _| {
                if crc & 1 == 1 { crc >> 1 ^ 0x8408 } else { crc >> 1 }
            })
        });
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_button_has_the_channel_of_its_name() {
        // The check value of this CRC in every catalogue.
        assert_eq!(channel("123456789"), 0x906e);
        // "ü" has two bytes.
        assert_eq!(channel("ü123456789x"), u32::from(checksum("ü123456789".as_bytes())));
    }

    #[test]
    fn messages_can_arrive_in_pieces_or_several_at_once() {
        let mut reader = Reader::default();
        reader.add(br#"{"evt":"btn","name":"123456789","sta"#);
        assert_eq!(reader.next_event(), None);
        reader.add(br#"te":"on"}{"evt":"cmd","id":7,"param":42.9}{"evt":"cmd","id":-1}{"evt":"cmd","id":7.5}{"evt":"other"}{nonsense}"#);
        reader.add(br#"{"evt":"beat","change":false,"pos":1,"bpm":120.0,"strength":1.0}"#);
        let event = |channel, value, name: &str| Some(Event { channel, value, name: name.into() });
        assert_eq!(reader.next_event(), event(0x906e, 255, "123456789"));
        assert_eq!(reader.next_event(), event(7, 42, "cmd7"));
        assert_eq!(reader.next_event(), event(u32::MAX, 0, "cmd4294967295"));
        assert_eq!(reader.next_event(), event(0, 0, "cmd0"));
        assert_eq!(reader.next_event(), event(BEAT, 255, "beat"));
        assert_eq!(reader.next_event(), None);
    }

    #[test]
    fn a_message_without_an_end_is_given_up() {
        let mut reader = Reader::default();
        for _ in 0..10 {
            reader.add(&[b'{'; 4096]);
            reader.next_event();
            assert!(reader.0.len() <= LONGEST_MESSAGE);
        }
    }
}
