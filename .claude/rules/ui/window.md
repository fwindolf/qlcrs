---
paths:
  - "crates/ui/**/*.rs"
---
# Window and state

The window is one client of the engine. It shows what the engine says and asks for changes.

- The engine's state is read from the one copy that the connection keeps up to date. A view keeps only what
  belongs to the view: a selection, a search text, an open panel. It shows a change when the engine confirms it,
  because others change the show too. While a control is being dragged, it follows the hand. An editor shows its
  own edits at once, through `Session::draft` or `ahead`, because the next edit would take them back otherwise, and only
  until the engine has answered them, so that it never keeps showing what the show does not have.
- What can be computed from the show is computed when the show changes, not stored a second time and not computed
  while drawing. `render` only describes the screen: it asks for nothing, changes nothing and creates no entity,
  subscription or focus handle, because it runs for every frame.
- A part of the screen with a life of its own (state, subscriptions, background work) is an entity, created once by
  the view that owns it. Everything else is a plain function or a one-time element, because every entity is one more
  owner of state. A child that points back to its owner holds it weakly.
- An area in a window of its own has a connection of its own. What is emitted on `Session` stays in that window, and
  another window can hear of a change later than the one that made it.
- Subscriptions and tasks are stored in the view that needs them, so they end with it. Detaching is for work that
  has to finish without the view.
- Files, sockets, dialogs and long calculations never run on the thread that draws. When an answer arrives late, the
  view checks that it still belongs to what is on screen.
- What can be waiting or failed says so in its type, so that a view cannot forget to draw it. While something is
  loaded again, the old content stays.
- Rules about lights, addresses, names and values are plain Rust without GPUI, so they are tested without a window.
  A test of the window drives the real one with a real engine: it does what the user does and checks what the engine
  did.
- A form that stays open and sends its changes at once remembers after each of them what it shows now, not what the
  show makes of it. Otherwise closing it, or an undo, sends something that nobody asked for.
