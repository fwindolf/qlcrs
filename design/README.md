# QLCrs design system

QLCrs is used next to a stage, often in the dark, by someone who looks at the lights and not at the screen. The interface stays quiet and grey so that the only colours are the ones on stage, plus two that carry meaning.

`tokens.json` holds every value, and the app builds its theme from it. Each component has rules and a preview in `components/`. [surfaces.md](surfaces.md) says which user stories the drawn surfaces cover, and which still need one. [screens.md](screens.md) lists every screen of QLC+ 4 next to its drawing and the app.

## Principles

1. **Warm is live, cool is editing.** `live` (tungsten) means it plays right now. `edit` (daylight) means it is selected, focused or the next thing to do. The two never swap, and neither is decoration. The console and the function tree are the exception: they use the green and orange of QLC+ 4. Simple Desk is another: in the classic look, a channel that is held there is red and the fixtures take turns in two pale colours, as in QLC+ 4. An item can be both: selected and running are separate signs.
2. **Colour belongs to the lights.** Every surface is a neutral grey, because a tinted interface changes how stage colours look. Kinds of functions, fixtures and devices are told apart by icon and word, never by hue alone.
3. **Show the light, not its name.** A scene card shows the colours it sends. A fixture row shows its lamps. Text comes second.
4. **The console looks as it was built.** Widgets keep the colours, fonts and pictures the user gave them. Only the border shows the state, as in QLC+.
5. **Nothing surprises during a show.** Live controls keep their place and size. Nothing that appears pushes a live control away, and no dialog covers one unasked.
6. **A QLC+ user does not relearn.** A thing is where it is in QLC+ 4, under the same name. Every step they know still works: the same click, menu and shortcut. What QLCrs adds stands beside the known way and never replaces it, and no option is dropped. Every difference needs a reason the user would agree with, such as fewer clicks for something frequent. "More modern" is none. Changed steps are listed under "Different steps" in [the stories](../stories/README.md).

## States

Every state has a shape, icon or word as well as a colour. Each has one look everywhere.

| State | Look | Applies to |
| --- | --- | --- |
| Off | Neutral fill, `line` border | everything that can run |
| Running | `live-soft` fill, 2px solid `live-ink` border, play icon in `live-ink` | cards, cues |
| Running in a tree | Green play icon in `ok-ink` after the name, as in QLC+ 4 | functions, folders with one inside |
| Running on the console | Green border, as in QLC+ 4 | console buttons |
| Started elsewhere | Orange border, as in QLC+ 4 | console buttons |
| Next | 1px solid `live-ink` border, the word "Next" | cues, chaser steps |
| Selected | `edit-soft` fill, 2px `edit-ink` border | anything that can be edited |
| Focused | 2px `edit-ink` ring outside the control, 2px away | anything the keyboard reaches |
| Held by hand in Simple Desk | `held` fill, and the reset button below can be used | channels, channel groups |
| Listening for a controller | Dashed `edit-ink` border, pulse, "Press a control" | console widgets, input fields |
| Disabled | 45% opacity, and a tooltip that says why | controls |
| Disconnected | Unplug icon and a sentence in `danger-ink`; the last known value stays, at 45% opacity | devices and what depends on them |
| Connected | Check icon and "Connected" in `ok-ink` | devices |
| Failed | Alert icon and a sentence in `danger-ink` | devices, files, functions |

When an item is selected and running, it keeps the running look and gets the selection as an outer 2px `edit-ink` ring.

There is no warning colour. Yellow and orange would look live. Something the user should know but that does not break the show uses `ink`, the alert icon and a sentence on `raised`. If light or control is lost, it uses `danger-ink`.

## Two looks

The app has two looks, and the button beside the one for light and dark switches them. Classic is the default and stays close to QLC+ 4. Classic changes only for a reason, because its users know QLC+ 4.14.3. Modern has other colours, shapes and icons, and may put things in other places, see [Layout](#layout). Every function is in both, except those that change many things at once, which only Modern offers. They have the same names, and the same stories test both, in a window of 1200 px. What modern shows beside an editor in a wider one has tests of its own, see `Screen::show_modern`. What differs in modern is in [modern](modern/README.md). These things go beyond values:

- The page is a card with round corners. The tab that is open has a line in `edit` below it, and in the classic look it is attached to the page as in QLC+.
- The console has thin borders around buttons that are off. One that is on is filled with `live-soft` if it has no colour of its own, and a large one has a small play icon. Frames and widgets other than buttons are cards without a line around them. Blackout, stop and flash are black or white, whichever can be read on the colour of the button, and the sign for flash is smaller on small buttons.
- The track of a slider on the console takes the colour of the text where the user chose a background. In classic it is grey and blue on any colour, as in QLC+ 4.
- Panels and cards of the UI kit have a shadow.
- The monitor window has a 3D view. Classic stays as QLC+ 4, which has none.
- Central colours have a button in Functions and above the faders of a scene.
- Controllers are drawn from their layouts, and the feedback of a key only offers what the key can show. `shows_layouts` in `shared/controller.rs` is the one place that decides this.
- Each icon has one quiet colour for what it is about, or a few. None of them is `live` or `edit`.

A new screen takes its colours, sizes and icons from `theme.rs` and `icons.rs`, and then works in both. Look at it in both, in light and dark.

## Colours the user chose

Console widgets can carry their own background, picture, font and text colour, and imported QLC+ projects are full of them. They are drawn as in QLC+ 4: the chosen colour at full strength, whatever the state. In the modern look the colour is an edge at the bottom of a button, as wide as the button and never mixed with anything, and the text stands on a neutral key. A setting of the console fills the whole button instead. A button with a picture keeps it in both looks. A grey border means off, in the modern look a thin one, green running, orange started elsewhere, and red a flash that overrides. A dark line inside the border keeps it visible on any colour. The frame that a user gave a widget ("Sunken" or "Raised") is a little darker than the background of the widget, as in QLC+, so nobody sees it on black. These colours are the `console-` tokens, and nothing outside the console uses them. With "LED" chosen in the console settings, a lamp in the corner shows the same, dark while the button is off, and the border is the thin `edge` of every button.

## Type

Atkinson Hyperlegible Next ships with the app, so it looks the same on Windows, macOS and Linux. It was drawn to keep 0 and O, and 1, l and I apart, which matters for addresses read in the dark.

- `title` once per page, `heading` for panels and frames, `label` for names and buttons, `body` for sentences, `caption` for second lines.
- Nothing is smaller than 12px, except what is printed on a drawn controller, where a tooltip has the same name.
- Every number that changes or sits in a column uses `number` or `readout`, with tabular figures, so it does not jitter.
- The system font is what GPUI Kit advises. This one replaces it on purpose, for the reason above.
- Sentence case everywhere. No capitals for emphasis.

## Space, size and shape

- Space comes from the `space-*` steps only. In GPUI these are `gap_1` to `gap_8` and `p_1` to `p_8`. Tight inside a group, one step more between groups.
- Controls are `control` high. Buttons use the arrow pointer, only links use the hand. What is touched during a show is `control-lg` or more. Nothing clickable is under `control-sm`.
- `radius-md` for controls and cards, `radius-lg` for what contains them, `radius-sm` for swatches and caps. Full rounds are only for lamps, knobs, toggles and status dots.
- Layers are told apart by fill (`ground`, `surface`, `raised`). Only what floats has `shadow-float`. No gradients, no glass, no glow, except the light of a lamp. What looks like a real thing in QLC+ 4 keeps its shading in the classic look: faders with their handles, and the headers of frames. A drawn controller (`device-*`) is only in the modern look and looks like the real one, from the colours in its layout: a key has exactly the colour of its light and glows around itself only while it is lit, and nothing outside of the drawing takes its colours.
- A spectrogram has colours of its own, from dark for silence to light for the loudest tone, because it is read like the ones in sound editors, whatever colour the item has. Its item's name stands on the colour of the item.
- Do not nest a card in a card.
- A function or button is a card because it is an object that can be pressed, dragged and dropped. Settings, text and sections are not cards.
- Facts in one line are joined with commas, not with dots in the middle.

## Layout

The arrangement of the classic look is that of QLC+ 4. What [Modern](#layout-of-the-modern-look) places elsewhere is below.

- **Tabs along the bottom**: Fixtures, Functions, Shows, Virtual Console, Simple Desk, Inputs/Outputs. Icon and word.
- **Toolbar on top**: file, undo and redo, Monitor, Address tool, full screen and Help on the left, the name of the project in the middle. Dump DMX, both Live edits, Stop all with its fade times, Blackout and Design/Operate on the right. It never scrolls, moves or hides. Blackout is the square symbol of QLC+: it fills with `danger` while it is on, and a notice says so in words.
- **Second toolbar**: the buttons of QLC+ 4 for this tab, in the same order, with the same icons and names.
- **Functions**: a tree by type, then folder, all closed at first and in the order of their names. A colour or position sign stands after the name. The scene editor opens below it, the other editors on the right.
- **Virtual Console**: the grand master as a vertical fader on the left, called "GM" as in QLC+, with the zoom below it. Ctrl+Shift and the wheel zoom, because Ctrl and the wheel moves a slider in small steps. Double-click or the context menu opens the properties of a widget in a window. With a second console, a bar above the tools names both and says which one is in use. Only the other one can be used instead or deleted there.
- **Fixtures**: universes first, then groups, in the tree on the left, details or the grid of the group on the right.
- **Notices** along the bottom edge, above the tabs. The page above gets shorter, so no live control moves.
- Everything works at 860 by 520, the smallest window. Toolbars then fold what does not fit into a menu at their end. In the top bar that is the "…" after undo and redo, so that Blackout and Design/Operate stay where they are.

The previews in `components/` that show a sidebar, a selection bar, or Play, Edit and Map come from an earlier version. Take their colours and states, not their arrangement.

## Layout of the modern look

The list on the left, the work in the middle. A screen that is not mentioned here looks as in Classic.

- **Panels**: each part of a page is a round panel in `surface` on `page`, with `page-gap` between them and around them, and a line only inside of a panel. The same in windows of their own, such as the Monitor and the changes by agents. Notices are as wide as the panels. Buttons and fields are filled and have no outline. In a list each selected row is a bar of its own, so that several are still told apart.
- **One bar on top**, and none at the bottom, in line with the panels below it. From the left, each group in a panel of its own: the name of the show, which opens the menu of the project, with a dot in `edit` while something is not saved; Save, Undo and Redo; the areas as tabs, only words, the open one filled with `edit-soft`; Search, Stop all with its fade times and Blackout; Operate, which is the main button. In a window narrower than 1240px only the open area shows its name, the others their icon.
- **The menu of the project** has what belongs to the whole window and is needed less often: New, Open, the recent projects, Save as, Monitor, Address tool, full screen, Dump DMX, both Live edits, light and dark, the look and Help.
- **Functions**: the tree is always on the left. Below it, "New" opens a menu of all that can be made, and beside it is what can be done with the selection. Every editor is on the right, also the scene editor.
- **A fader** is flat, with a tall handle of four tones, and marks beside its way. The line on the handle has the colour of the channel.
- **A scene** has its fixtures as tiles: the colour that it gives a fixture, its level beside it, and below the tiles the faders of the selected ones. A fixture without a colour shows a lamp. "Table" has a row for each fixture under its type, and a column for each kind of channel. A cell is empty if the fixture has no such channel, and has only an outline if the scene leaves it alone. Beside them, `inspector` wide, is everything that the selected fixtures can do, or all fixtures if none is selected: a switch for each kind, a field to pick the colour or position, and a flat fader for each channel. Colours are shown as they are. "Faders" has the strips of Classic, and the editor remembers which of the three was open. In a narrow window the inspector is below them.
- **A central colour** is chosen below the field of colours, and its name is in the cell of each fixture that follows it. Above the faders it is a tool, and its colour is at the head of the fixture. Beside each colour of an RGB matrix is the same tool. What a colour wheel shows instead is below the colour in the list of them, and can be changed there.
- **A chaser or sequence** has a strip above the list with its steps as wide as they last, each in the colour of its light with the fade in cut off. Below the timeline of a show they are cards, with the running one as in the table of states. In the list, the column "Times" draws how each step fades in, holds and fades out. The inspector has the times of the selected steps, and the order, the direction and where the times come from as segments. In a narrow window it is arranged as in Classic.
- **An effect** has its shapes as tiles, then the preview, then the fixtures. **A matrix** has the preview, and below it all patterns as tiles. A tile shows what it is for in grey, never in the colours of the function. Everything else is in the inspector, and in a narrow window it is arranged as in Classic.
- **A collection** has a column for each model of fixture, with the colours that a function gives it, or a sign for its position or anything else. The inspector counts the fixtures of the selected functions.
- **A script** has all commands in the inspector, where Classic has a menu. **A sound** is drawn from its start to its end with its fades, as chosen in the inspector, and with a line in `ok-ink` where it plays. **A video** has the screens to choose from in their shape.
- **The console** has no toolbar, and makes itself as small as the room beside the inspector needs until the user zooms. Its frames and faders are panels. Below it, "Widget" opens a menu of all that can be added, and the zoom is on the right. The inspector has the selected widgets: the caption, for buttons the function and what a press does, colours to click on, and the tools for the clipboard and the order. Buttons also have the fade times of their functions and the lights of their pads there. What it sets goes to all of them. "Select" selects what is for the same fixtures, the same type of fixture or the same colour as the last one instead. "All properties" opens the dialog of Classic. In a narrow window it is arranged as in Classic.
- **Fixtures** has the addresses of one universe in the middle, 32 in a line. A fixture is a block there, as long as its channels, and a click selects it like one in the list. Two shades tell neighbours of different types apart. The inspector has what is known about the selection, what can be done with it, and the channels with their values. A group opens as its grid in the middle.
- **Inputs/Outputs** has the universes on the left with "Universe" below them, and the name and passthrough of the selected one above the devices. "Profile" has the drawn controller, or what the profile knows of each control, with the profiles beside it.
- **Shows** has an item in `pad` with its colour as an edge on top, which nothing tints. Below the timeline is what plays it and how it snaps, above it what can be added. The steps of a sequence have the colour of their light there, with the fade in cut off as on their cards. The editor of an item opens below the timeline. The inspector has the times, the colour and the lock of the selected item. Until the user chooses, a sound shows its loudness and its strong changes, where Classic shows nothing, as QLC+ does.
- **Simple Desk** has the cues beside all faders, from top to bottom. The playbacks are below the channels.
- In a narrow window these four are arranged as in Classic.
- **Settings** are a page, not a dialog, and what is chosen there counts at once. The list on the left has those of the show above those of the computer. A narrow window has the dialogs of Classic.
- **Search** (Ctrl K) is always in the bar. It finds functions, widgets and fixtures: Enter opens what was found, Ctrl Enter starts or stops it, and Tab goes to the next kind. In Shows, Ctrl K locks the selected item, as in QLC+, and during a show all keys belong to the console, so that only the button searches.
- **The tour** is for somebody who knows QLC+ 4, and the only place that explains what works as expected. Its page has a search and one row for each topic: what has changed, where to find it or what is new, with a picture of QLC+ 4 and one of now beside each other. A line is around the place in both. The pictures are of a made-up show, and `tools/tour` takes them again when the look has changed. A click on a topic goes to the place in the window, and dashes at the top of the card tell how far the tour is. A line in `edit-ink` is around it, and a card beside it says how it was, how it is and why. The window works as usual meanwhile. The card never covers the bar, and is gone in operate mode. It is offered once, when somebody comes to this look, and then is in the menu of the project. What changes a place or a step in this look changes its topic, in `crates/ui/src/app/tour/topics.rs`.
- **Operate** colours the bar on top with `operate-bar`. What plays is green everywhere, where Classic has orange. Only the console keeps an orange border for what something else has started.

## Nested things

Functions are in folders, collections and chasers contain functions, fixtures are in groups and universes, widgets are in frames and pages.

- A tree is only for real containment. It indents by 16px, shows how many things are inside, and keeps what was folded open.
- A folder shows its subfolders first, then its content.
- Something playing inside a closed folder, frame or page shows the play icon on it.
- "Used by" lists where a function or fixture is used: before deleting, and in its context menu.

## Search and filter

- Quick find (Ctrl K) covers the whole project. The search on a page covers the current folder and everything under it, and each result shows its folder.
- Words match in any order and anywhere in the name. Matches in a tree keep their parents visible.
- A filter that is on is always visible and has a way to clear it. When nothing fits, the page says which filter hides the rest.
- The selection survives searching and filtering, and the count says how many selected items are hidden.

## Selecting

- A click selects one, Ctrl or Cmd adds, Shift takes the range, dragging over empty space draws a frame around several. Ctrl A takes all that the filter shows. Escape clears.
- Ctrl or Cmd and a click on a checkbox of a channel changes that channel on all fixtures of the same type and mode in the scene, and on no others. The same goes for pulling its fader, its keys, Enter after typing, and a range. Ctrl or Cmd and a click on the fader only selects the channel for copying, as in QLC+.
- A press becomes a drag after 10 pixels, as in QLC+. Until then it is a click.
- One click on a function also opens its editor. Test in the editor starts it.
- The arrow keys move the selection, F2 renames, Delete deletes.
- An action on several items is one step for undo.
- Selecting never starts anything. On the console, widgets are selected in Design and work in Operate.

## Drag and drop

Everything that can be dragged can also be done with a menu or the keyboard.

| Drag | Onto | Result |
| --- | --- | --- |
| functions, folders | a folder in the tree | moves them |
| functions | empty space on the console | one button each, with name and colour |
| functions | a button or fader of the console | links it |
| functions | a chaser, collection or track of a show | adds them at the line |
| fixtures | a group | adds them, they stay in their other groups |
| fixtures | a universe or the address map | moves them to the shown addresses |
| a device | a universe | connects it |

- Dragging one of several selected items drags all of them, and the count is shown at the pointer.
- The place it will go is shown before the drop: a 2px `edit-ink` line between items, or a 2px `edit-ink` border around what takes it. What cannot take it stays as it is.
- Holding over a closed folder or another page for half a second opens it. Near an edge the list scrolls. Escape cancels.
- Nothing can be dragged in Operate.

## Editing the console and mapping controllers

What works in QLC+, and its form here:

| QLC+ today | Why it works | Here |
| --- | --- | --- |
| Design and operate mode | no accident during a show | the same switch for the whole program |
| Auto-detect: press the control instead of typing its number | nobody knows the numbers | the same button, and choosing the input by hand |
| Widget matrix | eight buttons are one task | the same, and dragging several functions makes a row of buttons |
| Properties window of a widget | every option in one place | the same window, options and order |
| Solo frames | one colour at a time without thinking | the same, "Solo frame" in the header |
| Monitoring colour and custom feedback | the pad tells the truth | dim, bright or blink to choose from, and value, colour and MIDI channel for each state under Custom |
| Input profiles with names and colours for controls | "Pad 3" instead of "channel 131" | a picture of the controller with what each control does |
| Values taken over only when the fader passes them | light does not jump | the default, with a line on the fader that shows where |

Opening one window per widget is slow for eight buttons. With several widgets selected, the window changes all of them.

## Motion and flashing

- Motion explains a change. `fast` for hover and press, `move` for popovers and panels. Live state switches at once, without a transition.
- The pulse fades a border between 100% and 35% and back in `pulse`. It is never a hard blink.
- The interface never flashes more than three times a second. Lamps and swatches show a strobe as a strobe icon, not as flashing.
- With reduced motion, the pulse stands still at 100%. The dashed border still tells the state.

## Icons

What QLC+ 4 has a button for uses the icon of QLC+ (Apache 2.0), so that its users find it. They are in [icons](icons/README.md). The modern look has its own picture for each of them. A tree shows the kind of function with its icon. Beside it stand at most two colours if the function sets nothing but colour, or the XY pad in lines if it sets nothing but pan and tilt. The space stays empty for all others, so that the names stand in one line. One that does more shows neither, because a colour would hide the rest. The rest is Lucide, from GPUI Kit ([licence](LICENSE-LUCIDE)), 16px in controls, trees and tabs, 20px where a thumbnail has no colour, with the default stroke, in the colour of the text beside them. An icon alone needs a tooltip and an accessible name. No emoji, no icon in a coloured tile.

| Thing | Icon | Thing | Icon |
| --- | --- | --- | --- |
| Running | `Play` | Connected | `Check` |
| Alert | `TriangleAlert` | Disconnected | `Unplug` |
| Device | `Cable` | Strobe | `Zap` |

## Controls

These follow what audio software already taught its users.

- Drag a fader or knob to change it, hold Shift for fine steps, double-click to type a value. Alt-click sets the default. The arrow keys work too. The wheel only scrolls, because a stray turn must not change light. The console in Operate is the exception: there it moves the slider under the pointer, as in QLC+ 4.
- A knob turns with vertical dragging.
- Values are shown in the unit the user picked, percent or 0 to 255, and always next to the control.
- The function picker has a search, starts in the folder that was used last, and keeps the chosen types, also after a restart.
- What is the same for most buttons, such as how a pad shows on and off, is set once for the project. A button only has a setting of its own where it differs, and its window shows which ones do.
- Several selected items can be changed at once. Fields with different values show "Mixed".
- Escape cancels a drag, a dialog or a selection, the topmost first. It never stops the show.
- Undo covers editing. Starting, stopping and faders are not undone.
- Ask before something is lost, not before something that Undo brings back.

## Words

- Name things as QLC+ does: scene, chaser, collection, universe, virtual console, solo frame. Its users know them.
- An action that asks for more before it happens ends with "…".
- Buttons are verbs: "Open", "Add fixture", "Stop all". The button that confirms repeats the verb. Properties windows keep OK and Cancel, as in QLC+.
- A state names itself in a word or two: "Connected", "Not plugged in". What happens next is not explained when it is what everyone expects: no "It connects as soon as it is", no "The show goes on".
- A sentence is for the unexpected, or for what the user has to do: "Two controllers fit. Choose one."
- Addresses and universes count from 1.
- Leave room: German labels are about a third longer. Truncate names at the end and show them in full in a tooltip.

## Review checklist

A screen passes when every answer is yes.

1. Is everything amber live right now, and everything live amber? On the console, do the borders follow QLC+ 4?
2. Is everything blue selected, focused, the current page or a main action?
3. Can each state be told without colour, by shape, icon or word?
4. Are all colours, sizes, spaces and radii tokens? No literals in `crates/ui`.
5. Is text at least 12px, with 4.5:1 contrast, and are fields, icons and borders with meaning at 3:1, in both themes?
6. Are live controls at least 40px high, and everything else at least 24px?
7. Does nothing move or cover a live control when a notice, panel or dialog appears?
8. Do changing numbers use tabular figures in a fixed width?
9. Are the user's colours, fonts and pictures drawn as chosen, and unchanged in the file?
10. Are empty, loading, disabled, disconnected, long-name and hundreds-of-items cases drawn?
11. Does every control work with the keyboard, show its focus, and have an accessible name?
12. Is there one main action at most, no card in a card, no gradient but those of faders, frame headers and drawn controllers, no coloured icon tile, no decoration?
13. Does everything that can be dragged show where it will go, work without the mouse and undo in one step?
14. Do nested lists, search and selection behave as described, also with a filter on?
15. Is there one page title, and does every sentence say something the screen does not already show?

## Sources

- Layout, spacing, pointers, words and commands on the desktop: [GPUI Kit design guides](https://gpui-kit.com/docs/design-guides/) (CC BY 4.0, adapted).
- Practices for desktop apps in Rust: [gpui-starter](https://gpui-starter.freeoxide.com/blog/rust-gui-best-practices-2026/).
- Nested lists that take drops, and quick find: [Notion](https://www.notion.com/help/navigate-with-the-sidebar).
- Clicking a parameter and moving a control to map it, and taking over values: [Live manual](https://www.ableton.com/en/manual/midi-and-key-remote-control/).
- Drag and drop with the keyboard, and no handles in trees: [Clarity](https://uxdesign.cc/drag-and-drop-for-design-systems-8d40502eb26d).
- Pads that show the clip's colour and pulse while it plays, and light and dark themes that follow the system: [Ableton Push manual](https://www.ableton.com/en/manual/using-push-2/), [Live 12 manual](https://www.ableton.com/en/live-manual/12/first-steps/).
- Colour as information about state, and one central list of colours: [grandMA3 manual](https://help.malighting.com/grandMA3/2.3/HTML/ws_colors_system.html).
- Colours named by role, always paired with a foreground: [Canva app guidelines](https://www.canva.dev/docs/apps/design-guidelines/colors/).
- Off, on and monitoring as three button states: [QLC+ manual](https://docs.qlcplus.org/v4/virtual-console/button).
- Shift for fine steps, double-click to type: [FabFilter](https://www.fabfilter.com/help/pro-l/using/knobs), [Soundtoys](https://support.soundtoys.com/article/91-soundtoys-shortcuts).
- Three flashes a second at most: [WCAG 2.3.1](https://www.w3.org/WAI/WCAG22/Understanding/three-flashes-or-below-threshold.html).
