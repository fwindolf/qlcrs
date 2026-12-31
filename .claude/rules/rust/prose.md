---
paths:
  - "**/*.rs"
---
# Comments and texts

Prose in code is read as fact, so it holds only what the code cannot say and what stays true.

- The default is no comment. A reason the code cannot show (a hidden constraint, a surprising choice, a
  required order, a quirk of QLC+ or of a device) gets one, and a missing one is a finding like a needless one:
  the next reader undoes it. A comment that repeats the code is deleted, not improved.
- A doc comment says what the thing is for and what a caller must know that name and types do not show: an
  effect, a limit, whether it waits, what `None` means. Where name and types say it all, there is none.
- Prose states what this code does and promises. It does not explain how other code works inside or who calls
  it: that breaks silently when the other code changes.
- Prose describes the code as it is. No history ("now", "no longer"), no task, plan or review: that belongs in
  the commit message.
- A text that reaches a user (an error, a notice, a label, a usage line) says what happened to their show or
  device and what they can do, in words they know. Names of types, processes and messages tell them nothing.
