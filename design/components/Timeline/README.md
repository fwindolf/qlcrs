# Timeline

The show editor: functions and audio placed on tracks over time. It takes tracks, items with start and length, and the play position.

- An item has the colour that QLC+ gives its type, or the one that the user chose. Its text is black or white, whatever reads better.
- A selected item has a border in `ink`, one that plays in `live-ink`. On a muted track the colour fades and the text is `ink-muted`.
- While an item is dragged over another one, it has a dashed border in `danger-ink` and a warning sign.
- The play position is a 2px line over all tracks, `live-ink` while the show plays and `ink` otherwise.
- Times are in tabular figures. Items snap to the lines of the grid if "Snap to grid" is on.
- In operate mode items can be selected, but not changed. Tracks can still be muted.
