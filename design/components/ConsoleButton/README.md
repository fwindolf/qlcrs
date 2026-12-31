# ConsoleButton

A button of the virtual console, drawn as QLC+ 4 draws it.

- The user's background colour, picture, font and text colour at full strength, in every state. The name is centred and wraps.
- The border shows the state: grey off, green running, orange when something else started its function, red for a flash that overrides or forces LTP. A dark line inside it keeps it visible on any colour. With the LED style, a lamp in the corner shows this instead.
- A flash button carries the flash icon in its corner.
- In Operate it reacts on press, not on release, and a flash runs as long as it is held.
- The pad on the controller gets the values the project sets for each state.
- Imported buttons keep their size and place, even below `pad-min`.
- In Design a click selects it, a drag moves it, and a double-click opens its properties.
- The preview still shows an earlier look with dimmed colours.
