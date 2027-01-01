use qlcrs_core::Uid;

use crate::ask::Answers;
use crate::cable::{ATMEL, Cable, FTDI, MICROCHIP, NXP};

/// Speeds of QLC+: what the DMX standard allows, and less for cables that leave the work to the
/// computer.
const FREQUENCY: u32 = 44;
const OPEN_FREQUENCY: u32 = 30;

const SEND: u8 = 6;
const SEND_SECOND: u8 = 0xa9;
/// The next ports follow.
const DMXKING_SEND: u8 = 0x64;
const ULTRADMX_PRO: u16 = 2;

/// How to talk to a cable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Protocol {
    /// The computer makes the DMX signal itself.
    Open,
    /// The computer reads the DMX signal itself.
    OpenInput,
    /// Messages of Enttec. `has_setup` is for the one with a second port that must be switched on.
    Pro {
        has_setup: bool,
    },
    /// Single channels, each with an answer.
    Dmx4All,
    Vince,
}

/// A choice of the user, by the names of QLC+.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Pro,
    Open,
    OpenInput,
    ProMk2,
    Ultra,
    Dmx4All,
    Vince,
    Eurolite,
}

impl Mode {
    pub const ALL: [(Self, &str); 8] = [
        (Self::Pro, "Pro RX/TX"),
        (Self::Open, "Open TX"),
        (Self::OpenInput, "Open RX"),
        (Self::ProMk2, "Pro Mk2"),
        (Self::Ultra, "Ultra Pro"),
        (Self::Dmx4All, "DMX4ALL"),
        (Self::Vince, "Vince TX"),
        (Self::Eurolite, "Eurolite"),
    ];

    pub fn name(self) -> &'static str {
        Self::ALL.iter().find(|(mode, _)| *mode == self).map_or("", |(_, name)| name)
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.iter().find(|(_, other)| *other == name).map(|(mode, _)| *mode)
    }
}

/// A socket of a cable.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Port {
    /// Counts from 1.
    Dmx(usize),
    /// The second one of a Pro Mk2 can be used for MIDI instead, in both directions.
    Midi,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Output {
    /// Counts from 1.
    pub number: usize,
    /// What a message for this port begins with.
    pub label: u8,
}

/// How an output asks the devices behind it.
#[derive(Clone, Copy, Debug)]
pub struct RdmPort {
    pub own: Uid,
    /// What the messages begin with: one for a single device, and one for a search.
    pub ask: u8,
    pub search: u8,
}

/// What a cable can do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Widget {
    pub mode: Mode,
    pub protocol: Protocol,
    pub frequency: u32,
    pub outputs: Vec<Output>,
    pub has_input: bool,
    name: String,
    serial: String,
}

/// Whether the cable has to be asked before it can be used.
pub fn needs_answers(cable: &Cable) -> bool {
    detect(cable).is_none_or(|mode| matches!(mode, Mode::Pro | Mode::ProMk2))
}

impl Widget {
    /// `chosen` wins over what the cable seems to be.
    pub fn new(cable: &Cable, answers: &Answers, chosen: Option<Mode>) -> Self {
        let is_pro = answers.serial.is_some() || answers.is_dmxking;
        let mode = detect(cable).unwrap_or(if is_pro { Mode::Pro } else { Mode::Open });
        // Without a name, it gets the one that its maker uses.
        let name = cable.name.as_deref().unwrap_or(match mode {
            Mode::Pro | Mode::ProMk2 | Mode::Ultra => "DMX USB PRO",
            Mode::Open | Mode::OpenInput => "FT232R USB UART",
            Mode::Dmx4All => "DMX4ALL",
            Mode::Vince => "USB-DMX512 CONVERTER",
            Mode::Eurolite => "USB DMX512 Pro",
        });
        let upper = name.to_uppercase();
        let is_ultra = answers.is_dmxking && answers.device == Some(ULTRADMX_PRO);
        let output = |number, label| Output { number, label };
        let mode = match chosen {
            Some(chosen) => chosen,
            None if mode == Mode::Pro && is_ultra => Mode::Ultra,
            None => mode,
        };
        let (outputs, has_input) = match mode {
            Mode::Pro if chosen.is_none() && cable.vendor == NXP => {
                let ports = (0..).zip(&answers.ports).filter(|(_, is_input)| !**is_input);
                let outputs =
                    ports.map(|(port, _)| output(usize::from(port) + 1, DMXKING_SEND + port));
                (outputs.collect(), answers.ports.contains(&true))
            }
            Mode::Pro => {
                let sends_only = answers.is_dmxking || upper.contains("DMXIS");
                (vec![output(1, SEND)], chosen.is_some() || !sends_only)
            }
            Mode::ProMk2 => (vec![output(1, SEND), output(2, SEND_SECOND)], true),
            Mode::Ultra => (vec![output(1, DMXKING_SEND), output(2, DMXKING_SEND + 1)], true),
            Mode::Open | Mode::Dmx4All | Mode::Vince => (vec![output(1, 0)], false),
            Mode::OpenInput => (Vec::new(), true),
            Mode::Eurolite => (vec![output(1, SEND)], false),
        };
        let protocol = match mode {
            Mode::Open => Protocol::Open,
            Mode::OpenInput => Protocol::OpenInput,
            Mode::Pro | Mode::Ultra | Mode::Eurolite => Protocol::Pro { has_setup: false },
            Mode::ProMk2 => Protocol::Pro { has_setup: true },
            Mode::Dmx4All => Protocol::Dmx4All,
            Mode::Vince => Protocol::Vince,
        };
        Self {
            mode,
            protocol,
            frequency: if mode == Mode::Open { OPEN_FREQUENCY } else { FREQUENCY },
            outputs,
            has_input,
            name: answers.name.clone().unwrap_or_else(|| name.to_owned()),
            serial: answers.serial.clone().unwrap_or_else(|| cable.serial.clone()),
        }
    }

    /// What QLC+ writes into a project, in English.
    pub fn output_id(&self, output: &Output) -> String {
        match self.mode {
            Mode::Pro | Mode::ProMk2 | Mode::Ultra => {
                format!("{} - DMX Output {} - (S/N: {})", self.name, output.number, self.serial)
            }
            _ => self.plain_id(),
        }
    }

    /// What QLC+ calls a port, in English. `None` if the cable has no such port.
    pub fn port_id(&self, port: Port, is_input: bool) -> Option<String> {
        match port {
            Port::Midi if self.has_midi() => {
                let direction = if is_input { "Input" } else { "Output" };
                Some(format!("{} - MIDI {direction} - (S/N: {})", self.name, self.serial))
            }
            Port::Midi => None,
            Port::Dmx(_) if is_input => self.has_input.then(|| self.input_id()),
            Port::Dmx(number) => {
                let output = self.outputs.iter().find(|output| output.number == number)?;
                Some(self.output_id(output))
            }
        }
    }

    /// `None` if the output cannot ask devices.
    pub fn rdm(&self, output: usize) -> Option<RdmPort> {
        let can_ask = matches!(self.mode, Mode::Pro | Mode::ProMk2 | Mode::Ultra)
            && self.outputs.iter().any(|it| it.number == output);
        // There are no messages for more outputs than two.
        let (ask, search) = match output {
            1 => (0x07, 0x0b),
            2 => (0x9d, 0xb6),
            _ => return None,
        };
        // The registered number of Enttec and that of the cable, as QLC+ does it.
        let serial = u32::from_str_radix(&self.serial, 16).unwrap_or(0);
        let number = serial.wrapping_add(output as u32 - 1);
        can_ask.then_some(RdmPort { own: Uid(0x454e << 32 | u64::from(number)), ask, search })
    }

    pub fn has_midi(&self) -> bool {
        self.mode == Mode::ProMk2
    }

    /// How many places QLC+ gives the cable in its lists of inputs and outputs. The ports of a Pro
    /// Mk2 for MIDI come after those for DMX.
    pub fn places(&self) -> (u32, u32) {
        let midi = u32::from(self.has_midi());
        (u32::from(self.has_input) + midi, self.outputs.len() as u32 + midi)
    }

    pub fn input_id(&self) -> String {
        match self.mode {
            Mode::Pro | Mode::ProMk2 | Mode::Ultra => {
                format!("{} - DMX Input - (S/N: {})", self.name, self.serial)
            }
            _ => self.plain_id(),
        }
    }

    fn plain_id(&self) -> String {
        match self.mode {
            Mode::Dmx4All | Mode::Eurolite => self.name.clone(),
            _ => format!("{} (S/N: {})", self.name, self.serial),
        }
    }
}

/// In the order of QLC+. `None` if only an answer can tell.
fn detect(cable: &Cable) -> Option<Mode> {
    let name = cable.name.as_deref().unwrap_or_default().to_uppercase();
    let has = |parts: &[&str]| parts.iter().any(|part| name.contains(part));
    Some(match (cable.vendor, cable.product) {
        _ if has(&["PRO MK2"]) => Mode::ProMk2,
        (NXP, _) => Mode::Pro,
        _ if has(&["DMX USB PRO", "ULTRADMX", "DMXIS"]) => Mode::Pro,
        _ if has(&["USB-DMX512 CONVERTER"]) => Mode::Vince,
        (FTDI, 0xc850) | (ATMEL, 0x2018) => Mode::Dmx4All,
        (MICROCHIP, 0xfa63) => Mode::Eurolite,
        _ if cable.name.is_none() => return None,
        _ => Mode::Open,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_first_two_outputs_ask_devices() {
        let cable = Cable {
            path: "max".into(),
            vendor: NXP,
            product: 1,
            name: Some("ultraDMX MAX".into()),
            serial: "1".into(),
        };
        let answers = Answers { is_dmxking: true, ports: vec![false; 4], ..Answers::default() };
        let widget = Widget::new(&cable, &answers, None);
        assert_eq!(widget.outputs.len(), 4);
        let can_ask = [1, 2, 3, 4, 5].map(|output| widget.rdm(output).is_some());
        assert_eq!(can_ask, [true, true, false, false, false]);
    }
}
