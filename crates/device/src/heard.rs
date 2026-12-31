use std::collections::BTreeMap;

use qlcrs_core::UNIVERSE_SIZE;

/// The last values of an input, because only changes matter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Heard {
    values: [u8; UNIVERSE_SIZE],
    /// Whether somebody was told about the channel. The others count as 0.
    is_told: [bool; UNIVERSE_SIZE],
}

impl Default for Heard {
    fn default() -> Self {
        Self { values: [0; UNIVERSE_SIZE], is_told: [false; UNIVERSE_SIZE] }
    }
}

impl Heard {
    pub fn new(known: &BTreeMap<u32, u8>) -> Self {
        let mut heard = Self::default();
        for (&channel, &value) in known {
            if let Some(own) = heard.values.get_mut(channel as usize) {
                *own = value;
                heard.is_told[channel as usize] = true;
            }
        }
        heard
    }

    /// Takes the values from the first channel on and tells which are new.
    pub fn hear(&mut self, values: &[u8], mut tell: impl FnMut(u32, u8)) {
        for (channel, &value) in (0..).zip(values) {
            if self.set(channel, value) {
                tell(channel, value);
            }
        }
    }

    /// Whether the value is new.
    pub fn set(&mut self, channel: u32, value: u8) -> bool {
        let channel = channel as usize;
        let Some(heard) = self.values.get_mut(channel).filter(|heard| **heard != value) else {
            return false;
        };
        *heard = value;
        self.is_told[channel] = true;
        true
    }

    /// Takes the first value of a control that can rest at any value, so nobody has moved it. Only
    /// new if somebody was told another one before.
    pub fn begin(&mut self, channel: u32, value: u8) -> bool {
        if self.is_told.get(channel as usize) == Some(&true) {
            return self.set(channel, value);
        }
        if let Some(heard) = self.values.get_mut(channel as usize) {
            *heard = value;
        }
        false
    }
}
