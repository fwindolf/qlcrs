# Effects (EFX)

Moving heads along a shape. In QLC+ 4: `efxeditor.cpp`, `efxpreviewarea.cpp`. In QLC+ 5: `EFXEditor.qml`.

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| effect-add-heads | 4 5 | adds fixtures or single heads | only heads that can do it are offered |
| effect-remove-heads | 4 5 | removes heads, after a question | they no longer move |
| effect-order-heads | 4 5 | moves heads up and down | serial and asymmetric order follow it |
| effect-mode-per-head | 4 5 | chooses position, dimmer or RGB for a head | these channels follow the shape |
| effect-reverse-head | 4 5 | reverses single heads | they go the other way |
| effect-offset-per-head | 4 5 | types a start offset for each head | each starts there on the shape |
| effect-offset-spread | 5 | spreads offsets over all heads, rising or random | each head has its share |
| effect-pattern | 4 5 | chooses circle, eight, line, line 2, diamond, square, square choppy, square true, leaf or lissajous | heads draw it |
| effect-size-place | 4 5 | sets width, height, offset, rotation and start offset | the shape changes that way |
| effect-lissajous | 4 5 | sets frequency and phase of a lissajous | the fields are only active for that shape |
| effect-relative | 4 5 | makes the effect relative | it moves around the position a scene sets |
| effect-fixture-order | 4 5 | chooses parallel, serial or asymmetric | heads start together, one after the other, or together with an offset |
| effect-run-order | 4 5 | chooses loop, single shot, ping-pong and the direction | it plays that way |
| effect-speed | 4 5 | sets fade in, fade out and the time of a round | a round takes that time |
| effect-preview | 4 5 | watches the shape while changing it | a dot for each head moves at the real speed |
| effect-aim-light | own | turns on the light while pointing the heads with Ctrl and a click | dimmer and shutter open, if wanted each head in another colour, and nothing of it is saved |
| effect-colour-background | 4 | shows colours behind the shape | it shows which colour RGB heads get |
| effect-dimmer-control | 5 | lets the effect control the dimmer too | heads are lit while it runs |
| effect-test | 4 5 | plays it from the editor | the heads move |
