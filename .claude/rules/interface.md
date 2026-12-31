---
paths:
  - "crates/api/**/*.rs"
  - "crates/device/src/lib.rs"
  - "crates/device/src/protocol.rs"
  - "crates/core/src/**/*.rs"
---
# Messages between programs

Clients, the engine and the adapters are separate programs. What they send each other is a contract, and the types
of the show are part of it because edits carry them.

- A change that an older program would misread changes the version of the interface it belongs to. Programs of
  different versions refuse each other with a reason; they never guess.
- A message states what is so or what is wanted, not how a screen will use it. The engine does not know which
  clients exist.
- Every request gets exactly one answer, also when it fails, and the answer comes after the events that it caused.
- A client that connects gets the whole state, and from then on every change. It never has to ask again or to
  combine two sources, and it notices when it missed something.
- A reader accepts nothing without a limit: the length of a message, a list and a queue are bounded.
- Paths, names and codes that only mean something inside one program do not cross to another.
