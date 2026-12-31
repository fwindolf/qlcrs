//! Reads the files here, whose format `tools/reference/packets.cpp` describes. For tests.

use std::collections::BTreeMap;

use qlcrs_core::{DeviceRef, Patch, UNIVERSE_SIZE};
use qlcrs_device::Frame;

/// One line of a file, with what QLC+ did then.
#[derive(Debug, Default)]
pub struct Step {
    pub text: String,
    pub kind: String,
    /// A universe or a port.
    pub number: u16,
    pub words: Vec<String>,
    /// The packets, without where they went.
    pub sent: Vec<Vec<u8>>,
    pub values: Vec<Value>,
    /// The paths of OSC by channel.
    pub paths: Vec<(u32, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Value {
    pub universe: u16,
    pub channel: u32,
    pub value: u8,
}

pub fn read(file: &str) -> Vec<Step> {
    let mut steps: Vec<Step> = Vec::new();
    for line in file.lines().filter(|line| !line.starts_with('#')) {
        let mut words = line.split(' ').map(str::to_owned);
        let kind = words.next().unwrap();
        let first = words.next().unwrap();
        let words: Vec<_> = words.collect();
        match kind.as_str() {
            "sent" => steps.last_mut().unwrap().sent.push(bytes(&words)),
            "value" => {
                let step = steps.last_mut().unwrap();
                let channel = words[0].parse().unwrap();
                let (universe, value) = (first.parse().unwrap(), words[1].parse().unwrap());
                step.values.push(Value { universe, channel, value });
                step.paths.extend(words.get(2).map(|path| (channel, path.clone())));
            }
            _ => {
                let (text, number) = (line.to_owned(), first.parse().unwrap());
                steps.push(Step { text, kind, number, words, ..Step::default() });
            }
        }
    }
    steps
}

impl Step {
    /// Of `output` and `input`. `changed` replaces settings that do not work in a test.
    pub fn patch(&self, adapter: &str, changed: &[(&str, String)]) -> Patch {
        let options = self.words.iter().map(|word| word.split_once('=').unwrap());
        let options = options.map(|(name, value)| (name.to_owned(), value.to_owned()));
        let changed = changed.iter().map(|(name, value)| ((*name).to_owned(), value.clone()));
        let options: BTreeMap<_, _> = options.chain(changed).collect();
        let device = DeviceRef { id: Some("127.0.0.1".into()), ..DeviceRef::default() };
        Patch { adapter: adapter.into(), device, options }
    }

    /// Of `frame`.
    pub fn frame(&self) -> Frame {
        let mut values = bytes(&self.words);
        let used = values.len() as u16;
        values.resize(UNIVERSE_SIZE, 0);
        Frame { values, used, patched: used }
    }
}

pub fn bytes(words: &[String]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for word in words {
        let (byte, count) = word.split_once('*').unwrap_or((word, "1"));
        let byte = u8::from_str_radix(byte, 16).unwrap();
        bytes.resize(bytes.len() + count.parse::<usize>().unwrap(), byte);
    }
    bytes
}
