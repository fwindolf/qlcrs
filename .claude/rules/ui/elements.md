---
paths:
  - "crates/ui/**/*.rs"
---
# Elements

- Colours, sizes, spacing, radii, type and motion come from `design/tokens.json` through the theme, and components
  and states from `design/README.md`. A value written into a view is a finding. What the design system lacks is added
  there first. Only colours that are data, such as a light or a button's own colour, come from elsewhere.
- Sizes are relative to the text size, so that enlarging the interface keeps its proportions. Pixels are for
  hairlines and for positions that the user or a project chose.
- The window has two looks, see `design/README.md`. Only the theme and the icons ask which one is on. A view that
  asks itself needs a line there.
- A component of the UI kit is used before one of our own, also for menus, pickers, trees, tables and resizable
  panels, because it brings the keyboard, focus and dismissal with it. One of our own that a second view needs moves
  to the shared parts.
- Whatever can be clicked has a role, a name and a place in the keyboard order, and shows its focus. An icon alone also
  has a tooltip.
- Where things can overlap, because a project puts them there, the one in front blocks the mouse for those behind it.
  GPUI gives a click to all of them otherwise.
- An element's identity comes from the id of the thing it shows, never from its position or its text, because
  selection, focus and scroll position follow the identity when a list changes.
- A list that grows with the show draws only what is visible.
- `window.on_key_event` only hears keys while its element is on the way to the focus, unlike `on_mouse_event`. A key
  that has to work whatever has the focus is taken with `cx.intercept_keystrokes`.
  It passes on Escape with other keys (`is_escape`), because that stops all functions.
- Opening something moves the focus into it, closing it gives the focus back.
- A field in the console ends with Enter, Escape and a click elsewhere, and gives the focus back each time: while a
  field has it, no key of the console works.
- A button of the kit does not take the focus, so a field does not notice the click. A command finishes what is being
  typed first if it uses it or moves what it belongs to.
  It sends that edit itself, because an event of the field arrives only after the command, such as an undo.
- A control that stands for several others, such as the fader of a group, still agrees with them after they were
  changed or reset elsewhere.
- Long text is cut at the end and readable in a tooltip. A region that shrinks says which of its parts gives way.
