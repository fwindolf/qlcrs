# Fixture types

Describing a lamp that is not in the library.
In QLC+ 4 a program of its own, `fixtureeditor/`. In QLC+ 5: `qmlui/qml/fixtureeditor/`.

## Library

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| library-of-user | 4 5 | puts a `.qxf` file into the folder for own fixtures | it can be added like the ones that came with the program |
| library-types-win | 4 5 | has an own file for a type that came with the program | the own one is used |
| import-fixture-type | 5 | imports a `.qxf` file from the window | it is copied to the own folder and can be used |
| library-offline | own | adds a fixture without a network | the types that came with the program and those downloaded since are there |
| library-update | own | asks for the current types from the repository of QLC+ | new and changed ones are listed before anything changes, and nothing is ever loaded unasked |
| library-update-keeps-shows | own | updates the library while shows use a type that changed | each show keeps the version it was made with until the user agrees to the new one, and they see first which channel moves |
| library-search-online | own | finds no type for a lamp and searches the repository of QLC+ | the types found there are listed, and only the chosen one is loaded |
| library-back-to-qlc4 | own | saves a show with a type that came with neither QLC+ 4.14.3 nor its user | the `.qxf` file is saved beside the show, and with it QLC+ 4.14.3 plays the show the same |

QLC+ 4.14.3 reads all 1784 types that were in the repository of QLC+ on 2026-12-31 (`9c0e453`). Written again by it,
they differ only in spaces, in how older files name a picture, and in values that are the default anyway.

## Editor

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| new-fixture-type | 4 5 | makes a type with maker, model, kind and author | it can be saved as `.qxf`, and QLC+ reads it |
| new-type-while-adding | own | finds no type for a lamp, neither here nor online, and makes one from there | the fixture is added with it, without another search |
| offer-fixture-type | own | offers a type of their own to the project QLC+ | they see first what QLC+ would send back; then the page on GitHub opens and the file is copied, and only they can propose it there |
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
| channel-acts-on | 4 5 | says which channel another one acts on | the type keeps it, which changes no light in QLC+ either |
| alias-channel | 4 5 | lets a range replace a channel by another one | the scene editor shows the other channel while the value is in that range |
| mode-physical | 4 5 | gives a mode physical values of its own | they replace the general ones |
