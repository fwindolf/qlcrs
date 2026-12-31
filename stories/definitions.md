# Fixture types

Describing a lamp that is not in the library.
In QLC+ 4 a program of its own, `fixtureeditor/`. In QLC+ 5: `qmlui/qml/fixtureeditor/`.

## Library

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| library-of-user | 4 5 | puts a `.qxf` file into the folder for own fixtures | it can be added like the ones that came with the program |
| library-types-win | 4 5 | has an own file for a type that came with the program | the own one is used |
| import-fixture-type | 5 | imports a `.qxf` file from the window | it is copied to the own folder and can be used |

## Editor

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| new-fixture-type | 4 5 | makes a type with maker, model, kind and author | it can be saved as `.qxf`, and QLC+ reads it |
| open-fixture-type | 4 5 | opens and changes an existing type | the file keeps everything that was not changed |
| edit-physical | 4 5 | enters bulb, lens, size, weight, power, pan and tilt range | the values are used for angles and totals |
| add-type-channel | 4 5 | adds a channel with name, kind, colour, coarse or fine and default value | modes can use it |
| channel-presets | 4 5 | picks a preset, such as "Red" or "Pan" | kind and ranges are filled in |
| edit-capabilities | 4 5 | describes ranges of a channel, with colour, gobo picture or value | the range can be picked by picture or name while editing scenes |
| capabilities-overlap | 4 5 | enters ranges that overlap | the editor says so and does not accept them |
| capability-wizard | 4 5 | makes many ranges of equal width at once | names are numbered, ranges follow each other |
| copy-type-channel | 4 | copies channels between types | the copy has all ranges |
| edit-mode | 4 5 | makes a mode from channels in an order | fixtures in that mode have these channels |
| clone-mode | 4 | clones a mode | the copy has the same channels |
| edit-heads | 4 5 | says which channels of a mode belong to which head | each head can be used on its own in groups, effects and pads |
| channel-acts-on | 4 5 | says which channel another one acts on | a dimmer dims only that channel |
| alias-channel | 4 5 | lets a range replace a channel by another one | the scene editor shows the other channel while the value is in that range |
| mode-physical | 4 5 | gives a mode physical values of its own | they replace the general ones |
