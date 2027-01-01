# Fixtures

Telling the program which lamps hang where.
In QLC+ 4: `fixturemanager.cpp`, `addfixture.ui`, `addrgbpanel.ui`, `channelsselection.ui`, `channelmodifiereditor.ui`,
`fixtureremap.cpp`, `addresstool.ui`, `rdmmanager.ui`. In QLC+ 5: `fixturesfunctions/`, `FixtureBrowser.qml`.

## Adding and changing

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| add-fixture | 4 5 | picks a type, mode, universe and address and adds a fixture | it is in the list at that address with the channels of the mode |
| find-fixture-type | 4 5 | types part of a name to find a type | only makers and models that match are shown, with their number |
| add-several-fixtures | 4 5 | adds several at once with a gap between them | they are named `Name #1`, `#2` and so on, at consecutive addresses plus the gap |
| add-generic-dimmer | 4 5 | adds a generic dimmer with a number of channels | it has that many intensity channels |
| add-generic-rgb | 4 5 | adds a generic RGB fixture | it has red, green and blue in the order chosen |
| first-free-address | 4 5 | opens the form to add a fixture | the address is the first one with enough room |
| address-in-use | 4 5 | types an address that is taken | the form says so, and the fixture cannot be added |
| add-rgb-panel | 4 5 | adds a panel with rows, columns, start corner, snake or zigzag, direction and order of colours | one fixture for each row, and a group with the pixels where they are |
| rgb-panel-across-universes | 4 5 | adds a panel that is larger than a universe | it continues in the next one |
| edit-fixture | 4 5 | changes name, universe, address or mode | the list and the output follow, and functions keep their values |
| change-fixture-type | 4 | changes the type of a fixture that is in use | functions keep the fixture |
| rename-several-fixtures | 5 | renames several fixtures at once with numbers | each gets the name and its number |
| delete-fixtures | 4 5 | deletes fixtures, after a question | they leave all functions, groups and widgets |
| move-fixture-in-universe | 5 | drags a fixture to another address in the map of the universe | it has that address; a taken place refuses it |
| cut-paste-fixtures | 5 | cuts fixtures in the map and pastes them into another universe | they are at the first free place there |
| dip-switches | 4 5 | looks up the DIP switches for an address, and turns the picture as the fixture hangs | switches and address always agree, whichever is changed |

## Looking at them

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| fixtures-by-universe | 4 5 | sees the fixtures of each universe | universe, address range and channels are right |
| search-fixtures | 5 | types part of a name | only fixtures, groups and channels that match are listed |
| fixture-details | 4 5 | selects a fixture | maker, mode, channels with their values, power and weight are shown |
| totals-of-selection | 4 5 | selects several fixtures, a group or a universe | the total weight and power are shown |
| print-fixtures | 5 | prints the list of a universe | the page has all fixtures with their addresses |

## Channels

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| channel-does-not-fade | 4 5 | clears "Can fade" for a channel | it jumps to its value while others fade |
| channel-forced-htp-ltp | 4 5 | forces a channel to HTP or LTP | two functions on it mix by that rule |
| channel-modifier | 4 5 | gives a channel a curve | every value goes out as the curve says |
| channel-options-for-type | 4 5 | applies such options to all fixtures of the same type | all of them have it |
| remove-channel-modifier | 4 5 | removes a curve | values go out unchanged |
| edit-modifier | 4 5 | makes a curve by adding, dragging and removing points or typing values, and saves it with a name | it can be chosen for other channels and projects; built-in curves are not overwritten |

## Channel groups

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| add-channel-group | 4 | makes a group of channels, such as all reds | it is in the list and in the scene editor |
| channel-group-same-type | 4 | ticks a channel for all fixtures of the same type and mode | it is ticked on all of them |
| channel-group-input | 4 | connects a channel group to a fader of a controller | the fader moves the group in the scene editor |
| order-channel-groups | 4 | moves a channel group up or down | the order is kept |
| delete-channel-group | 4 | deletes a channel group | it is gone, the channels stay |

## Fixture groups

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| add-fixture-group | 4 5 | puts the selected fixtures into a new group with a size | their heads fill the grid |
| add-to-fixture-group | 4 5 | adds fixtures to an existing group | they take free cells; a fixture can be in several groups |
| remove-from-fixture-group | 4 5 | takes fixtures out of a group | they stay in the project |
| delete-fixture-group | 4 5 | deletes a group | its fixtures stay |
| rename-fixture-group | 4 5 | renames a group | matrices that use it still do |
| fixture-group-size | 4 5 | sets columns and rows of the grid | matrices draw on that size |
| arrange-heads | 4 5 | drags a head to another cell | it moves, or swaps with the head there |
| fill-row-or-column | 4 | fills a row or column from the selected cell, in either direction | the heads follow in the order they were chosen |
| turn-heads | 5 | turns or flips the selected heads by 90, 180 or 270 degrees | their cells change that way |

## Moving to another rig

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| export-fixtures | 4 | saves the fixtures to a `.qxfl` file | the file has fixtures and groups |
| import-fixtures | 4 | adds the fixtures of a `.qxfl` file | they are in the project with their groups |
| remap-fixtures | 4 5 | connects each old fixture to one or more new ones | scenes, effects, console and groups use the new ones, in a new file |
| remap-channel | 4 5 | connects single channels | only these move |
| remap-automatically | 4 5 | connects fixtures by name, or clones the old ones, one or all others | channels of the same kind are connected |

## RDM

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| rdm-scan | 4 | searches for devices that support RDM | they are listed with model, address and ID |
| rdm-read-write | 4 | reads and writes a parameter, such as the address | the device answers, and the new value is shown |
