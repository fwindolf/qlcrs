use std::fmt;

use serde::{Deserialize, Serialize};

/// The number of a device that answers over DMX lines, as ANSI E1.20 (RDM) defines it: 16 bits for the
/// maker, and 32 for the device.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Uid(pub u64);

impl Uid {
    /// Every device at once. None of them answers to it.
    pub const ALL: Self = Self(0xffff_ffff_ffff);
}

/// As QLC+ writes it.
impl fmt::Display for Uid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:012X}", self.0)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RdmQuestion {
    /// Searches the line of an output. That can take a minute if there are many devices.
    Find,
    /// Reads or writes a parameter of a device. The numbers of the parameters and what they contain
    /// are those of E1.20 and its extensions.
    Ask { device: Uid, parameter: u16, data: Vec<u8>, is_write: bool },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RdmAnswer {
    Found(Vec<Uid>),
    Data(Vec<u8>),
}
