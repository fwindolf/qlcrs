//! The messages of `Rpc.proto` and `Ola.proto` in the sources of OLA, as far as they are needed.

/// The version of the protocol, in the first 4 bits. The other 28 are the length.
const VERSION: u32 = 1 << 28;
/// The type of a message that gets no answer.
const STREAM_REQUEST: u32 = 10;
/// What every program has that does not ask for another one.
const PRIORITY: u32 = 100;

/// Sets the channels of a universe. `number` counts the messages.
pub fn stream(number: u32, universe: u32, values: &[u8]) -> Vec<u8> {
    let mut data = Vec::new();
    add_number(&mut data, 1, universe);
    add_bytes(&mut data, 2, values);
    add_number(&mut data, 3, PRIORITY);
    let mut message = vec![0; 4];
    add_number(&mut message, 1, STREAM_REQUEST);
    add_number(&mut message, 2, number);
    add_bytes(&mut message, 3, b"StreamDmxData");
    add_bytes(&mut message, 4, &data);
    let length = message.len() as u32 - 4;
    // The server runs on the same computer, so it has the same order of bytes.
    message[..4].copy_from_slice(&(VERSION | length).to_ne_bytes());
    message
}

fn add_number(message: &mut Vec<u8>, field: u8, number: u32) {
    message.push(field << 3);
    add_varint(message, number);
}

fn add_bytes(message: &mut Vec<u8>, field: u8, bytes: &[u8]) {
    message.push(field << 3 | 2);
    add_varint(message, bytes.len() as u32);
    message.extend(bytes);
}

/// 7 bits in each byte, and the first bit says whether there are more.
fn add_varint(message: &mut Vec<u8>, mut number: u32) {
    while number >= 0x80 {
        message.push(number as u8 | 0x80);
        number >>= 7;
    }
    message.push(number as u8);
}
