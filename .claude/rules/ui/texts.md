---
paths:
  - "crates/ui/**/*.rs"
  - "crates/language/**"
  - "crates/web/**"
---
# Texts

- Every text that the user reads is written in English where it is shown, inside the macros of `crates/language`, and
  its German goes into `crates/language/texts/de.toml` in the same change. The other languages fall back to English.
- The English is American, as in QLC+: color, not colour. Names in the code and words that files have stay as they are.
- A translator gets whole sentences with names in braces. Never join words into a sentence or append an "s", because
  other languages have another order and other endings. What is counted has one text for one and one for many. Only the
  name of an edit may put a name behind what was done, with `{what} {name}`, which German writes with a colon.
- A constant or a table only marks its text, and it is translated where it is shown. So the language can change while
  the window is open.
- What is saved, compared or used as an id stays English, also the name of a folder. Translate it on the way to the
  screen. Names that the user or a fixture file gave are never translated. The name of an edit is sent to the engine
  in the language of the window, so compare it in all languages.
- Use the word of QLC+ 4 in that language if it has the same text, except where its translator took it for something
  else. German says "du".
- A word that needs two translations gets its meaning written in front of it. Look where a text of one word is used
  already before you use it again: "Next" on a button and beside a cue are two words in German.
- A test that looks for a text runs in English. Elements are found by their id in every language.
- The engine, the adapters and the server of the web page speak English, because their clients can have several
  languages. What they say for the user is in `SAID` of `crates/language`, and a client shows it with `heard`. A new
  message goes into that list, as one sentence made by one `format!`, and not too close to another one.
- The web page is in the language of each browser. Its script translates with `say("…")`, and what stands in
  `index.html` translates itself.
