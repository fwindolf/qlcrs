---
paths:
  - "crates/qlc/**/*.rs"
  - "crates/compare/**/*.rs"
  - "tools/reference/**"
---
# Files and behaviour of QLC+

QLC+ decides what is correct. Somebody's show, built over years, has to open, play the same, and go back.

- What QLC+ does is read in its source or observed in its running engine, both at the versions that
  `tools/reference` builds. Its manual, its file format and our memory are hints. A quirk that is copied gets a
  comment that says it is one.
- A sample file from QLC+ is made by its own code with its own constants. A helper program where somebody typed the
  names in again only confirms our mistake.
- Everything in a file is either in the show or listed as skipped, with the name the user gave it. An element, an
  attribute or a value that the reader does not know is never passed over silently.
- A damaged or strange file gives what can be read plus the list, as QLC+ does, or an error. It never gives a show
  that looks complete and is not.
- Saving goes to a new file, or replaces the project that is open, if no other program changed it since. If QLC+ saved
  it last, that version is kept beside it first, and nothing is replaced if this fails. The answer lists what is not the same when the file is read again.
- A deliberate difference from QLC+ is written down in `tools/reference/README.md` with its reason, and the
  comparison leaves out or corrects exactly that. A tolerance, or a project taken off the list, is not a way to make
  it pass.
- Versions 4 and 5 differ. A change states which one it follows when they do, and both comparisons run.
