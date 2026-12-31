use std::collections::BTreeMap;

use qlcrs_core::UNIVERSE_SIZE;

/// The last values of an input, because only changes matter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Heard([u8; UNIVERSE_SIZE]);

impl Default for Heard {
    fn default() -> Self {
        Self([0; UNIVERSE_SIZE])
    }
}

impl Heard {
    pub fn new(known: &BTreeMap<u32, u8>) -> Self {
        let mut heard = Self::default();
        for (&channel, &value) in known {
            if let Some(known) = heard.0.get_mut(channel as usize) {
                *known = value;
            }
        }
        heard
    }

    /// Takes the values from the first channel on and tells which are new.
    pub fn hear(&mut self, values: &[u8], mut tell: impl FnMut(u32, u8)) {
        for ((channel, &value), heard) in (0..).zip(values).zip(&mut self.0) {
            if *heard != value {
                *heard = value;
                tell(channel, value);
            }
        }
    }
}
