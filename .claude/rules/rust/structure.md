---
paths:
  - "**/*.rs"
---
# Structure

Code is laid out so that a reader finds each piece where they look for it first.

- Code lives with the thing it is about, however small the piece. What knows one feature's details (its
  format, its names, its rules) sits in that feature's module, not in a general one: readers look there, and
  what they miss gets written twice.
- What follows from one type's data alone is a method on that type, not a loose function elsewhere: a change
  of the fields forces a change of it. Code that does its work on something else and only reads the type for
  input stays with that work.
- A helper earns its place by hiding a decision or by serving several callers. One that only forwards its
  arguments, or names a line or two for one caller, is inlined.
- A trait exists only where a second implementation or a crate boundary needs it. In front of one type it is
  a second declaration to keep in sync, and "tests can pass a fake" is no reason.
- A type parameter, a `dyn` or a macro is used only when a concrete type or a function cannot do it.
- A name says what the thing does in the words of lighting and of QLC+, one word per thing across all crates.
  A function that waits, writes or talks to a device is named with a verb for that: a noun reads like a cheap
  value.
- `pub` is a promise. An item is public only when another crate uses it, `pub(crate)` only when another
  module does.
