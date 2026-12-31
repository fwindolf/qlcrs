---
paths:
  - "**/*.rs"
---
# Types

Types state the shape of data once, so that the compiler checks every use.

- Data of a known shape is parsed into its type once, where it enters: a file, a socket, a device, the command
  line. Nothing after that reads it as text, XML or JSON.
- Values that must not be mixed up (IDs of different things, a channel within a fixture and one within a
  universe, a time and a count of beats) are different types. Numbers that count from 0 inside and from 1 on
  screen are converted where they are shown.
- A state that cannot exist cannot be written down: an enum whose variants carry their own data, not a struct
  of flags and options of which only some combinations are valid.
- A closed set of values is an enum, and our own enums are matched without a catch-all arm where a new variant
  needs a decision: the compiler then lists every place to look at.
- A number is narrowed or rounded on purpose. An `as` that can lose something (a sign, a fraction, high bits)
  has a visible reason why it cannot or why it should. DMX values cut off exactly as QLC+ does.
- A default has one home, at the type. A fallback where the value is read is a second contract, and two readers
  disagree about the same data.
