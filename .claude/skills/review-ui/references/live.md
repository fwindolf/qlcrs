# During a show

The room is dark, the music is loud and the eyes are on the stage. The screen is read at a glance and pressed without a
second look. The audience sees every mistake.

| Id | Check | Fails when |
|---|---|---|
| S1 | Can you tell in one second what is running? | Running and idle differ only in a thin border, a small icon or a shade; running things are out of view or in a closed folder and nothing says so |
| S2 | Is each state its own? | Two of these look the same: running, running because something else started it, selected, focused, pressed, waiting for a mapping, disabled, not available |
| S3 | Does the screen say what is true on stage? | It shows what was asked for as if it had happened; blackout, a lowered grand master or a lost output is not visible on every page |
| S4 | Are blackout, stop all and grand master always there? | They move, scroll away, or hide behind a dialog or a page |
| S5 | Is an accident hard? | Opening or selecting something changes the light, also while it runs dimmed or covered by something later; Something destructive or loud sits next to something used all the time; one stray click, key or turn of the wheel changes the light; a key acts on stage while a text field has the focus |
| S6 | Is an accident cheap? | An edit cannot be undone; a live action cannot be reversed with the same control |
| S7 | Does nothing get in the way? | While a show runs, a dialog or notice takes the focus, a page is rebuilt or a list jumps. A question is only right before something that cannot be undone |
| S8 | Does it act at once, on press? | A flash or a cue waits for the release, a second click or an animation. The press itself is not visible within 0.1 seconds |
| S9 | Is building kept apart from running? | It is not clear at a glance whether a click plays, selects or edits; editing happens by accident; the mode shows only in one corner |
| S10 | Is a problem seen and understood? | A lost device or engine is only a dot or a log line; something stopped that the user would not expect to, or they have to act, and the text does not say so; it comes back as new notices, or stays after it is solved |
| S11 | Does strong colour mean something? | Red, or the brightest thing on screen, is something normal; colours of functions or of light compete with warnings; colour alone carries a state |
| S12 | Is it kind to eyes in the dark? | Large bright areas in the dark theme, a white flash when something opens, or animation without meaning. Anything that flashes more than three times a second, a preview of a strobe included |
| S13 | Can it be hit in a hurry? | A control used during a show is smaller than the design system's size for that, or touches its neighbour. Anything smaller than 24 by 24 pixels |
| S14 | Do screen and hardware agree? | A moved fader or pressed pad does not show on screen, or the value waits for the fader to pass it and nothing says so |

Test S1 and S2 on the screenshot in grey (`convert in.png -colorspace Gray out.png`) and at a quarter of its size. What
cannot be told apart there fails.
