use std::io;
use std::time::{Duration, Instant};

use serialport::SerialPort;

use crate::cable::{Cable, read};
use crate::pro::{Reader, message};

/// Cables with this protocol answer within a few milliseconds, and the chip hands it on after 16.
pub const ANSWER_WITHIN: Duration = Duration::from_millis(200);

const SERIAL: u8 = 10;
const MAKER: u8 = 0x4d;
const DEVICE: u8 = 0x4e;
const PORT_COUNT: u8 = 0x63;
const PORT_DIRECTIONS: u8 = 0x71;
/// The number of DMXking at ESTA, "jk".
const DMXKING: u16 = 0x6a6b;

/// What a cable tells about itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answers {
    /// Different from the one of the USB chip.
    pub serial: Option<String>,
    pub is_dmxking: bool,
    pub device: Option<u16>,
    pub name: Option<String>,
    /// Whether each port is an input. Only some products of DMXking tell it.
    pub ports: Vec<bool>,
}

impl Answers {
    pub fn is_silent(&self) -> bool {
        *self == Self::default()
    }
}

/// Fails if the cable cannot be used at all. One that says nothing has another protocol.
pub fn ask(cable: &Cable, answer_within: Duration) -> io::Result<Answers> {
    let mut port = cable.open()?;
    let mut ask = |label| question(&mut *port, label, answer_within);
    let serial = ask(SERIAL)?.and_then(|data| <[u8; 4]>::try_from(data).ok());
    let mut answers = Answers {
        serial: serial.map(|[d, c, b, a]| format!("{a:x}{b:02x}{c:02x}{d:02x}")),
        ..Answers::default()
    };
    let numbered = |data: Vec<u8>| {
        let (&number, text) = data.split_first_chunk()?;
        let text = String::from_utf8_lossy(text);
        let text = text.trim_matches(|char: char| char == '\0' || char.is_whitespace());
        Some((u16::from_le_bytes(number), text.to_owned()))
    };
    let Some((maker, _)) = ask(MAKER)?.and_then(numbered) else { return Ok(answers) };
    answers.is_dmxking = maker == DMXKING;
    if let Some((device, name)) = ask(DEVICE)?.and_then(numbered) {
        answers.device = Some(device);
        answers.name = Some(name).filter(|name| !name.is_empty());
    }
    if answers.is_dmxking
        && let Some(count) = ask(PORT_COUNT)?.and_then(|data| data.first().copied())
        && let Some(directions) = ask(PORT_DIRECTIONS)?.and_then(|data| data.first().copied())
    {
        answers.ports = (0..count.min(8)).map(|port| directions >> port & 1 == 1).collect();
    }
    Ok(answers)
}

fn question(
    port: &mut dyn SerialPort,
    label: u8,
    answer_within: Duration,
) -> io::Result<Option<Vec<u8>>> {
    port.write_all(&message(label, &[]))?;
    let until = Instant::now() + answer_within;
    let (mut reader, mut bytes) = (Reader::default(), [0; 256]);
    while let Some(left) = until.checked_duration_since(Instant::now()) {
        let length = read(port, &mut bytes, left)?;
        reader.add(&bytes[..length]);
        while let Some((answer, data)) = reader.next() {
            if answer == label {
                return Ok(Some(data));
            }
        }
    }
    Ok(None)
}
