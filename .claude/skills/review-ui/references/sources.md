# Sources

Where the checks come from, read on 2026-12-31. What is not named here is our own call.

## During a show

- [ISA, The high performance HMI](https://www.isa.org/web/acom/article/the-high-performance-hmi), about control rooms: colour is
  used sparingly, the colours of alarms for nothing else, and colour is never the only sign of an important state. Behind S1,
  S2, S10 and S11. Its grey backgrounds are meant for bright rooms, so S12 does not follow it.
- [QLC+ buttons](https://qlcplus.org/docs/html_en_EN/vcbutton.html): the border is green when the button runs its function and
  orange when something else started it. Users know this difference (S2).
- [grandMA3, programmer](https://help.malighting.com/grandMA3/2.3/HTML/operate_programmer.html): in preview the borders of the
  windows change colour, so that it shows everywhere that nothing goes to the stage (S3, S9).
- [ETC, blackout](https://support.etcconnect.com/ETC/Consoles/ColorSource/Software_and_Programming/Where_is_Blackout_on_the_ColorSource_console%3F):
  a clear sign while it is on (S3, S4). Read as a summary.
- [QLC+ forum, touch screens](https://forum.qlcplus.org/viewtopic.php?p=65789): buttons that act on release or need a double tap
  spoil the timing at a gig (S8).
- [NN/g, modes](https://www.nngroup.com/articles/modes/): people act in the wrong mode when the mode is not obvious (S9). Read as a
  summary.
- WCAG 2.2: [three flashes](https://www.w3.org/WAI/WCAG22/Understanding/three-flashes-or-below-threshold.html) (S12) and
  [target size](https://www.w3.org/WAI/standards-guidelines/wcag/new-in-22/) (S13).
- [Ableton Live, remote control](https://www.ableton.com/en/manual/midi-and-key-remote-control/): a fader that is not where the value
  is makes it jump, waits until it passes the value, or closes in on it (S14).

Our own: one second in S1, 0.1 seconds in S8 (NN/g names the same limit for sliders), the test in grey and at a quarter size.

## Layout

- The checks on order, grouping, emphasis and density come from an earlier review skill for data applications, which built on
  Stephen Few's [mistakes in dashboard design](https://flylib.com/books/en/2.412.1/thirteen_common_mistakes_in_dashboard_design.html),
  NN/g on [proximity](https://www.nngroup.com/articles/gestalt-proximity/) and on
  [showing the current place](https://www.nngroup.com/articles/navigation-you-are-here/), and Baymard on
  [going back](https://baymard.com/blog/back-button-expectations).
- [NN/g, modal dialogs](https://www.nngroup.com/articles/modal-nonmodal-dialog/): they interrupt and hide what is needed (L12, S7).
- [Canva](https://www.canva.com/help/glow-up/): tools for the selected element appear in a bar and a panel beside the design (L2, L12).

Our own: the numbers in L6.

## Working with things

- [NN/g, sliders and knobs](https://www.nngroup.com/articles/sliders-knobs/): a slider to find and a linked field for the exact value, and
  an easy way back to the default (K1, K2).
- [FabFilter](https://www.fabfilter.com/help/pro-l/using/knobs) and
  [FL Studio](https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/html/basics_interface.htm): a finer drag with a
  key, a gesture to type, one to reset. The gestures differ between makers, so K2 asks that all exist and K3 that ours agree.
- [Ableton Live, remote control](https://www.ableton.com/en/manual/midi-and-key-remote-control/): in mapping mode everything that can be
  mapped is highlighted, one touches the control on screen and then on the device, and a browser lists all mappings (K7).
- [GNOME, dialogs](https://developer.gnome.org/hig/patterns/feedback/dialogs.html): undo is better than a question, because people click
  questions away (K10, S6). Read as a summary.
- [W3C, tree view](https://www.w3.org/WAI/ARIA/apg/patterns/treeview/): which keys open, close, move and select in a nested list
  (N1, N3).
- [NN/g, drag and drop](https://www.nngroup.com/articles/drag-drop/): show that a thing was picked up, and what will happen
  before it is dropped (N6). Read as a summary.
- [WCAG 2.2, dragging](https://www.w3.org/WAI/WCAG22/Understanding/dragging-movements.html): a drag needs another way (N7).

Our own: N2, N4, N5 and N8, which describe what users know from file managers and note tools, and K5, K6 and K8, which come
from how a console with many similar buttons is built in QLC+.

## Consistency and AI tells

- WCAG 2.2: [contrast and use of colour](https://www.w3.org/WAI/WCAG22/quickref/) (U7, U8).
- [NN/g, consistency](https://www.nngroup.com/articles/consistency-and-standards/) and Brad Frost's
  [interface inventory](https://bradfrost.com/blog/post/interface-inventory/) (U2 to U4).
- [Wikipedia, signs of AI writing](https://en.wikipedia.org/wiki/Wikipedia:Signs_of_AI_writing) (T5, T6) and
  [impeccable](https://github.com/pbakaus/impeccable), a detector of generated design (T1 to T3).

Our own: the rest of the list, and counting kinds instead of hits.
