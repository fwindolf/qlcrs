---
paths:
  - "**/tests/**/*.rs"
  - "**/tests.rs"
  - "**/src/**/*.rs"
---
# Tests

A test proves one behaviour that somebody relies on, and fails when that behaviour breaks.

- A test reaches the code the way its callers do and checks what they can observe: DMX values, a state, an event,
  an error, a file. One tied to the inside breaks with every refactoring and proves nothing.
- Parts of this repository are real in tests, processes and sockets included. Only what lies outside is replaced:
  the hardware, the network beyond this machine, the clock.
- Time is passed in as ticks wherever the code allows it. A test that needs real time waits for the event with a
  generous limit; it never sleeps and hopes. A measured duration is asserted only when the duration is the promise.
- Expected values come from QLC+, a specification or a calculation shown in the test. A value copied from our own
  output proves only that nothing changed.
- A test has one path and a name that states the behaviour. Cases are a table, and a failure says which case it was.
- A test that something is not in the window first shows that the place where it would be is there.
- A fixed bug leaves a test behind that fails without the fix.
- Files for tests are made up or public with a fitting licence. A user's project is neither, also when it is
  shortened or renamed.
- A feature that a user of QLC+ knows gets the test of its story in `stories/`, through the window once it is there.
  A story that only works in part says what is missing instead of passing as done. One that takes other steps than
  in QLC+ 4 needs a reason in `stories/README.md`.
