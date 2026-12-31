# Fader

Sets a level, a playback level or a submaster. It takes a value, a range, a unit, a label and an optional colour.

- The fill is `ink-muted`, not `live`: a level says how much, not that something runs. If the user gave the widget a colour, the fill takes it at 100%.
- The value stands above in tabular figures and has a fixed width.
- The cap is 32 by 16 and the whole width of the widget can be dragged. Clicking the track moves nothing, so a slip does not jump the light.
- When the real fader is somewhere else, a dashed line shows where it has to pass before it takes over.
- `control-lg` wide at least. In bars it lies flat with a round cap.
