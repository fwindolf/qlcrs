---
paths:
  - "**/*.rs"
---
# Errors

A failure is either handled where something can be done about it, or it travels to someone who can.

- What comes from outside (a file, a client, an adapter, a device, the operating system) can always be wrong. It
  never causes a panic, an endless loop or memory use without a limit. No `unwrap`, `expect`, index or arithmetic
  overflow may depend on it.
- `expect` is for what this code itself guarantees, and its text states the guarantee. In tests `unwrap` is fine.
- There is no check for a state that the types or an earlier validation rule out: it never runs, is never tested
  and hides the real contract.
- An error is not dropped. `let _ =`, `.ok()` and `unwrap_or_default()` on a failure need a comment that says
  why nobody has to know, unless the next line shows it.
- Whatever changes what the user gets on stage or keeps in the file reaches the user. Standard error is not a
  place where users look.
- An error is an enum when a caller chooses its next step by it, and text when it is only shown.
- What failed halfway leaves no trace: an operation is done completely or not at all, and the caller learns which.
