---
paths:
  - "crates/ui/**/*.rs"
---
# Desktop window

The window is one client of the engine. It shows what the engine says and asks for changes.

- The engine's state is read from the one copy that the connection keeps up to date. A view keeps only what
  belongs to the view: a selection, a search text, an open panel. It shows a change when the engine confirms it,
  because others change the show too. While a control is being dragged, it follows the hand.
- `render` only describes the screen. It asks for nothing, computes nothing that grows with the show for every
  frame, and long lists draw only what is visible. Files, sockets and dialogs are never waited for on the thread
  that draws.
- Colours, sizes, spacing, radii, type and motion come from `design/tokens.json` through the theme, and components
  and states from `design/README.md`. A value written into a view is a finding. What the design system lacks is
  added there first.
- A component of the UI kit is used before one of our own. One of our own that a second view needs moves to the
  shared parts.
- Whatever can be clicked has a role, a name and a place in the keyboard order, and shows its focus.
- Texts on screen are plain sentences or names in sentence case, in the words of QLC+ where users know them.
- A test drives the real window with a real engine: it clicks what the user clicks and checks what the engine did.
