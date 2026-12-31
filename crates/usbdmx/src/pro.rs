//! The messages of the Enttec DMX USB Pro, which many other makers use, too.

const START: u8 = 0x7e;
const END: u8 = 0xe7;
/// Longer ones are damaged. The longest real ones have one universe.
const LONGEST: usize = 1024;

pub fn message(label: u8, data: &[u8]) -> Vec<u8> {
    let [low, high] = (data.len() as u16).to_le_bytes();
    [&[START, label, low, high], data, &[END]].concat()
}

/// Finds messages in what arrives.
#[derive(Debug, Default)]
pub struct Reader(Vec<u8>);

impl Reader {
    pub fn add(&mut self, bytes: &[u8]) {
        self.0.extend(bytes);
    }

    /// The label and the data.
    pub fn next(&mut self) -> Option<(u8, Vec<u8>)> {
        loop {
            let start = self.0.iter().position(|&byte| byte == START).unwrap_or(self.0.len());
            self.0.drain(..start);
            let &[_, label, low, high, ..] = &self.0[..] else { return None };
            let length = usize::from(u16::from_le_bytes([low, high]));
            if length <= LONGEST {
                let &end = self.0.get(4 + length)?;
                if end == END {
                    let data = self.0[4..4 + length].to_vec();
                    self.0.drain(..5 + length);
                    return Some((label, data));
                }
            }
            // That was no start.
            self.0.remove(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_are_found_between_anything_else() {
        let first = message(5, &[0, 0, 1, 2]);
        let second = message(10, &[4, 3, 2, 1]);
        // A start without an end, and one with a length that cannot be.
        let bytes = [&[1, 2][..], &first, &[START, 5, 1, 0, 9, 9], &[START, 5, 255, 255], &second];
        let mut reader = Reader::default();
        let mut found = Vec::new();
        for byte in bytes.concat() {
            reader.add(&[byte]);
            found.extend(std::iter::from_fn(|| reader.next()));
        }
        assert_eq!(found, [(5, vec![0, 0, 1, 2]), (10, vec![4, 3, 2, 1])]);
    }
}
