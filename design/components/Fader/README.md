# Fader

Sets a level, a playback level or a submaster. It takes a value, a range, a unit, a label and an optional colour.

- Classic draws it as QLC+ 4: a grey handle with a line, and blue below it. A submaster has a dark handle and green, the grand master a red handle. Modern fills it in `ink-muted`. Neither is `live`: a level says how much, not that something runs.
- The value stands above in tabular figures with three digits, such as "000", as in QLC+.
- The cap is 32 wide and `fader-cap` high, and the whole width of the widget can be dragged. Clicking the track moves nothing, so a slip does not jump the light.
- When the real fader is somewhere else, a dashed line shows where it has to pass before it takes over.
- `control-lg` wide at least. In bars it lies flat with a round cap.
