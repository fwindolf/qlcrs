---
paths:
  - "design/**"
---
# Design system

- A value lives in `tokens.json`, a rule in `README.md`, and what is special to one component in that component's
  folder. None repeats another, because the app is built from the first and reviewed against the others.
- A new token needs a meaning that no existing one has. A colour for one screen is not a meaning.
- A changed or added colour is checked in both themes and both looks with every colour it is used on. The test of the theme lists the
  pairs, and a new pair is added there.
- A component is added when a second screen needs it or when it has states of its own. It says what it takes, when to
  use it and how each state looks, and its preview shows these states.
- Previews use invented shows. Names, files and pictures of real users stay out, because the repository is public.
