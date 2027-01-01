---
paths:
  - "crates/device/**/*.rs"
  - "crates/artnet/**/*.rs"
  - "crates/board/**/*.rs"
  - "crates/hid/**/*.rs"
  - "crates/loopback/**/*.rs"
  - "crates/midi/**/*.rs"
  - "crates/audio/**/*.rs"
  - "crates/net/**/*.rs"
  - "crates/ola/**/*.rs"
  - "crates/os2l/**/*.rs"
  - "crates/osc/**/*.rs"
  - "crates/sacn/**/*.rs"
  - "crates/usb/**/*.rs"
  - "crates/usbdmx/**/*.rs"
  - "crates/video/**/*.rs"
  - "crates/wing/**/*.rs"
---
# Device adapters

An adapter is a small program for one kind of device. It may crash, hang or be restarted at any time, and the show
goes on.

- The engine holds everything an adapter needs to continue: the open lines, the last frame, the lights of
  controllers, the identity of each device. An adapter keeps nothing that would be missed after a restart.
- From failure to working again takes less than a second. A restart sends the last frame first, and never a frame
  of zeros or a message that ends the stream: receivers would go dark.
- A device that disappears is a normal state, not a failure of the adapter. It is reported and used again as soon
  as it is back, without anything the user has to do.
- A line that fails is reported even if others of the same device work.
- Silence is not an answer. A device that says nothing is asked again, because it may still be starting.
- A device is recognised by its identity, never by its position in a list. If several fit equally well, or a
  different one is in its place, the adapter reports that and does not pick one: a wrong guess moves the wrong
  light.
- An adapter answers the engine while a device or the network blocks. A call that can hang runs on its own thread
  or with a time limit.
- An input begins with what arrives after it was opened. Nothing that waited in a socket or port from before counts.
- An adapter translates between the engine and one protocol and decides nothing about the show.
- What the protocol or a well-known device expects (a rate, a start-up message, a size) is stated with its source.
- After a restart, everything comes again: lines, frames and lights. None of it may look like somebody moved a control.
- Every message that an adapter relies on is one that the engine really sends, which a test of the engine or the core
  shows.
