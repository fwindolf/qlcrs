# Functions

Finding, sorting and managing what can be played. The editors have pages of their own.
In QLC+ 4: `functionmanager.cpp`, `functionstreewidget.cpp`, `functionselection.ui`, `functionwizard.ui`.
In QLC+ 5: `FunctionManager.qml`, `RightPanel.qml`, `UsageList.qml`, `stagewizard/`.

## List

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| functions-by-type | 4 5 | sees functions sorted by type: scenes, chasers, sequences, effects, collections, matrices, shows, scripts, audio, video | every function is under its type, by name |
| filter-functions-by-type | 5 | shows only some types | only these are listed |
| search-functions | 5 | types part of a name | only functions that match are listed |
| search-functions-by-effect | own | types `#col` or `#pos`, also with a part of a name | only functions that change colours, or that set pan or tilt, are listed, also if they do it through others; folders open only for a part of a name |
| new-function | 4 5 | makes a function of any type with a button or Ctrl+1 to Ctrl+9 | it is in the list and its editor is open |
| edit-function-from-list | 4 5 | selects a function | its editor is next to the list, and changes apply at once |
| rename-function | 4 5 | renames a function | the new name is everywhere it is used |
| rename-several-functions | 5 | renames several functions at once with numbers | each has the name and its number |
| clone-functions | 4 5 | clones the selected functions | each copy is named `Name (Copy)` and can be changed on its own |
| clone-sequence | 4 5 | clones a sequence | its scene is cloned too |
| delete-functions | 4 5 | deletes the selected functions, after a question | they leave collections, chasers, shows and widgets |
| delete-sequence-with-scene | 4 | deletes a sequence whose scene nothing else uses | the hidden scene is deleted too |
| select-several-functions | 4 5 | selects a range, single ones, or all with Ctrl+A | commands apply to all of them |
| function-usage | 5 | asks where a function is used | functions and widgets that use it are listed and can be opened |
| choose-startup-function | 4 5 | chooses the function that starts with the show, or none | it is marked and kept in the project |

## Folders

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| add-folder | 4 5 | makes a folder under a type or in a folder | new functions go into the selected one |
| rename-folder | 4 5 | renames a folder with a double-click | its functions stay in it |
| move-to-folder | 4 5 | drags functions or folders into a folder and out again | they are there, also after saving |
| delete-folder | 4 5 | deletes a folder, after a question | the functions in it and below it are deleted |

## Choosing a function elsewhere

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| pick-function | 4 | picks a function for a button, chaser or collection from a tree with types and folders | it is connected |
| pick-several-functions | 4 5 | picks several at once | they are added in the order they were selected |
| pick-filter-types | 4 | ticks which types the list shows | only these are shown, and the selection stays |
| pick-remembers-types | 4 | opens the picker again | it shows the types from last time, also after a restart |
| pick-remembers | own | opens the picker again | it starts in the folder from last time |
| pick-running-only | 4 | shows only what runs | the list has exactly the running functions |
| pick-no-function | 4 | picks "no function" | the connection is removed |
| new-function-while-picking | 4 | adds a function to a show and chooses "Create a new track" in the picker | the show has a new, empty track, and it is chosen |
| drag-function-to-target | 5 | drags a function onto a chaser, a collection, a show or the console | it is added there |

## Trying out

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| test-function | 4 5 | plays the function that is being edited | it is on stage until stopped or another one is edited |
| see-running-functions | 4 5 | looks which functions run | the ones that run are marked |

## Wizard

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| wizard-functions | 4 | lets the wizard make scenes and chasers for colours, gobos, shutter and animations of chosen fixtures | they are in the list, sorted by fixture type |
| wizard-odd-even | 4 | has the wizard split them into odd and even fixtures | there is one function for each half |
| wizard-widgets | 4 | has the wizard make buttons in solo frames, sliders and pads for them | they are on the console and work |
| stage-wizard | 5 | goes through show type, fixtures, venue, effects and controller | a console with pages, functions and controller connections is made |
