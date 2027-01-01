# Frame

Groups console widgets under one header, with pages if it has several. It takes a name, the pages, an optional colour, and if only one widget may run (solo frame).

- A solo frame has a red header and a red border, as in QLC+ 4.
- The name stands in white on the left and is cut where it has no room. A tooltip shows all of it.
- Header controls: fold, a tick that enables, page back, page number, page on. The page number has a fixed width.
- A folded frame shows how many of its widgets run, so nothing plays unseen.
- The background is `surface`, or 12% of the user's colour over it. A frame inside a frame has the border only.
- If the project hides the header, it stays hidden while operating and shows while editing.
