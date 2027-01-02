# Screens of QLC+ 4

Every window, dialog, tab, panel and menu of QLC+ 4.14.3, from its source code, next to what QLCrs has. It shows what
still has to be drawn, built or reworked. The [user stories](../stories/README.md) say what each one has to be able to do;
a story can be on several screens. [surfaces.md](surfaces.md) lists the drawings.

- **Source** is the file in `ui/src/` of QLC+, or the whole path if it is somewhere else.
- **Drawn** names the drawing. **partly** says which stories of the screen it has no control for yet.
- **App** says whether the window of QLCrs has the screen today, at least in part. It does not say that its stories work:
  `cargo test -p qlcrs-stories` does.

A test checks that every story of QLC+ 4 is on a screen or in the last list, so a new one needs a place here.

| Area | Screens | Drawn | Partly drawn | Not drawn | In the app |
| --- | --- | --- | --- | --- | --- |
| [Main window](#main-window) | 10 | 2 | 3 | 5 | 10 |
| [Fixtures](#fixtures) | 14 | 8 | 2 | 4 | 13 |
| [Functions](#functions) | 19 | 10 | 8 | 1 | 18 |
| [Shows](#shows) | 7 | 3 | 3 | 1 | 7 |
| [Virtual Console](#virtual-console) | 40 | 23 | 11 | 6 | 40 |
| [Simple Desk and monitor](#simple-desk-and-monitor) | 7 | 4 | 2 | 1 | 7 |
| [Inputs/Outputs](#inputsoutputs) | 14 | 3 | 4 | 7 | 14 |
| [Fixture definition editor](#fixture-definition-editor) | 11 | 4 | 4 | 3 | 11 |
| [Web page](#web-page) | 3 | 0 | 0 | 3 | 3 |
| **All** | 125 | 57 | 37 | 31 | 123 |

## Main window

| Screen | Kind | Source | Stories | Drawn | App |
| --- | --- | --- | --- | --- | --- |
| Window with six tabs | window | app | `switch-areas`, `detach-area`, `colours-of-interface`, `tooltips`, `language` | Window and toolbar, partly: without `language` | yes |
| Toolbar and menus of files and controls | toolbar | app | `new-project`, `open-project`, `open-recent`, `save-project`, `save-project-as`, `unsaved-mark`, `operate-mode`, `stop-all`, `stop-all-fading`, `blackout`, `live-edit-function`, `live-edit-console`, `full-screen`, `open-help`, `about`, `start-kiosk`, `kiosk-close-button` | Window and toolbar, partly: without `live-edit-console` | partly |
| File dialogs for open and save as | dialog | app | `open-project`, `save-project-as` | Window and toolbar | partly |
| Questions: save changes, leave operate mode, functions still run | message | app | `ask-before-losing-changes`, `design-mode-asks`, `no-exit-in-operate` | Window: questions, partly: without `no-exit-in-operate` | yes |
| Errors after opening | window | app | `open-reports-problems` | no | yes |
| Edit a function in operate mode | window | functionliveeditdialog | `live-edit-function`, `live-edit-scene-blind` | Functions, in the editor itself | yes |
| Dump DMX values | dialog | dmxdumpfactory | `dump-to-new-scene`, `dump-to-existing-scene`, `dump-some-channels`, `dump-to-widget` | no | yes |
| Address tool (DIP switches) | dialog | addresstool | `dip-switches` | no | yes |
| About | dialog | aboutbox | `about` | no | yes |
| Debug log | window | debugbox | `write-log` | no | partly |

## Fixtures

| Screen | Kind | Source | Stories | Drawn | App |
| --- | --- | --- | --- | --- | --- |
| Tab Fixture Groups: tree by group and by universe, with details beside it | tab | fixturemanager<br>fixturetreewidget | `fixtures-by-universe`, `fixture-details`, `totals-of-selection`, `delete-fixtures`, `add-to-fixture-group`, `remove-from-fixture-group`, `delete-fixture-group`, `export-fixtures` | Fixtures: group grid, partly: without `fixture-details`, `totals-of-selection`, `delete-fixtures`, `delete-fixture-group`, `export-fixtures` | partly |
| Tab Channel Groups | tab | fixturemanager | `order-channel-groups`, `delete-channel-group` | Fixtures: channel groups | yes |
| Tab RDM, which 4.14.3 has in its source but never shows | tab | rdmmanager | `rdm-scan`, `rdm-read-write` | no | no |
| Add or edit a fixture | dialog | addfixture | `add-fixture`, `find-fixture-type`, `add-several-fixtures`, `add-generic-dimmer`, `add-generic-rgb`, `first-free-address`, `address-in-use`, `edit-fixture`, `change-fixture-type`, `dip-switches`, `library-of-user`, `library-types-win`, `library-search-online`, `new-type-while-adding` | Fixtures: add or edit a fixture, partly: without `add-generic-dimmer`, `add-generic-rgb`, `dip-switches`, `library-of-user`, `library-types-win` | partly |
| Update library, own | dialog | none | `library-update`, `library-update-keeps-shows` | Fixtures: update library | yes |
| Add RGB panel | dialog | addrgbpanel | `add-rgb-panel`, `rgb-panel-across-universes` | Fixtures: RGB panel | partly |
| Channel properties: can fade, HTP or LTP, modifier | dialog | channelsselection | `channel-does-not-fade`, `channel-forced-htp-ltp`, `channel-modifier`, `channel-options-for-type`, `remove-channel-modifier` | Fixtures: channel properties | yes |
| Channel modifier editor (curves) | dialog | channelmodifiereditor | `edit-modifier` | Fixtures: channel modifier editor | yes |
| Add or edit a channel group | dialog | addchannelsgroup | `add-channel-group`, `channel-group-same-type`, `channel-group-input` | Fixtures: channel groups | yes |
| Create a fixture group | dialog | createfixturegroup | `add-fixture-group` | Fixtures: group grid | yes |
| Fixture group editor (grid) | panel | fixturegroupeditor | `rename-fixture-group`, `fixture-group-size`, `arrange-heads`, `fill-row-or-column`, `add-to-fixture-group`, `remove-from-fixture-group` | Fixtures: group grid | yes |
| Fixture remapping | dialog | fixtureremap | `remap-fixtures`, `remap-channel`, `remap-automatically` | no | yes |
| File dialogs for fixture lists | dialog | fixturemanager | `export-fixtures`, `import-fixtures` | no | yes |
| Select fixtures or heads (used by scenes, effects, pads and others) | dialog | fixtureselection | `scene-add-fixtures`, `effect-add-heads`, `pad-fixtures`, `add-to-fixture-group` | no | partly |

## Functions

| Screen | Kind | Source | Stories | Drawn | App |
| --- | --- | --- | --- | --- | --- |
| Function tree with toolbar and menu | tab | functionmanager<br>functionstreewidget | `functions-by-type`, `new-function`, `edit-function-from-list`, `rename-function`, `clone-functions`, `clone-sequence`, `delete-functions`, `delete-sequence-with-scene`, `select-several-functions`, `choose-startup-function`, `add-folder`, `rename-folder`, `move-to-folder`, `delete-folder`, `see-running-functions` | Functions: tree, partly: without `rename-function`, `clone-sequence`, `delete-sequence-with-scene`, `select-several-functions`, `rename-folder`, `delete-folder` | yes |
| Select function | dialog | functionselection | `pick-function`, `pick-several-functions`, `pick-filter-types`, `pick-remembers-types`, `pick-running-only`, `pick-no-function`, `new-function-while-picking`, `pick-remembers` | Functions: select function, partly: without `new-function-while-picking` | no |
| Function wizard: Introduction, Fixtures, Functions, Virtual Console | dialog | functionwizard | `wizard-functions`, `wizard-odd-even`, `wizard-widgets` | Functions: function wizard | yes |
| Scene editor, tab General | editor | sceneeditor | `scene-add-fixtures`, `scene-remove-fixtures`, `scene-keeps-empty-fixtures`, `scene-channel-groups`, `scene-name`, `scene-blind`, `scene-live`, `scene-fade-times`, `scene-to-chaser`, `scene-colour-tool`, `scene-position-tool`, `scene-copy-paste`, `scene-copy-to-all`, `scene-tick-all` | Functions: scene editor, partly: without `scene-add-fixtures`, `scene-remove-fixtures`, `scene-keeps-empty-fixtures`, `scene-channel-groups`, `scene-live` | yes |
| Scene editor, tab of a fixture, and tab All fixtures | editor | sceneeditor<br>fixtureconsole<br>consolechannel | `scene-one-tab-per-fixture`, `scene-all-channels-view`, `scene-tick-channel`, `scene-untick-channel`, `scene-fader`, `scene-type-value`, `scene-copy-selected-channels` | Functions: scene editor, partly: without `scene-copy-selected-channels` | yes |
| Scene editor, tab Channels Groups | editor | groupsconsole | `scene-channel-group-fader` | no | yes |
| Menu of a channel: ranges, colours and gobos | menu | consolechannel<br>clickandgowidget | `scene-pick-capability` | Functions: scene editor | yes |
| Position tool | dialog | positiontool | `scene-position-tool` | Functions: scene editor | yes |
| Speed dials for fades and duration | window | speeddialwidget<br>speeddial | `scene-fade-times`, `chaser-speed-dial`, `effect-speed`, `matrix-speed` | Functions: chaser | partly |
| Chaser editor | editor | chasereditor | `chaser-add-steps`, `chaser-remove-steps`, `chaser-move-steps`, `chaser-cut-copy-paste`, `chaser-shuffle`, `chaser-step-note`, `chaser-common-times`, `chaser-times-per-step`, `chaser-times-of-functions`, `chaser-type-times`, `chaser-hold-duration`, `chaser-several-steps-times`, `chaser-endless-step`, `chaser-speed-dial`, `chaser-run-order`, `chaser-direction`, `chaser-test-from-step`, `chaser-test-step-through`, `test-function` | Functions: chaser, partly: without `chaser-type-times`, `chaser-several-steps-times`, `chaser-endless-step` | partly |
| Sequence editor: steps, with the scene editor beside it | editor | chasereditor<br>sceneeditor | `sequence-create`, `sequence-step-values`, `sequence-new-step-copies`, `sequence-channels`, `sequence-play` | Functions: sequence, partly: without `sequence-create` | partly |
| Effect (EFX) editor, tab General | editor | efxeditor | `effect-add-heads`, `effect-remove-heads`, `effect-order-heads`, `effect-mode-per-head`, `effect-reverse-head`, `effect-offset-per-head`, `effect-fixture-order`, `effect-test` | Functions: EFX, General tab | yes |
| Effect (EFX) editor, tab Movement | editor | efxeditor<br>efxpreviewarea | `effect-pattern`, `effect-size-place`, `effect-lissajous`, `effect-relative`, `effect-run-order`, `effect-speed`, `effect-preview`, `effect-colour-background`, `effect-test`, `test-function` | Functions: EFX, Movement tab | yes |
| Collection editor | editor | collectioneditor | `collection-add`, `collection-remove`, `collection-order`, `collection-not-itself`, `collection-test`, `test-function` | Functions: collection, partly: without `collection-not-itself` | partly |
| RGB matrix editor | editor | rgbmatrixeditor | `matrix-group`, `matrix-pattern`, `matrix-colours`, `matrix-reset-colour`, `matrix-pattern-options`, `matrix-text`, `matrix-image`, `matrix-offset`, `matrix-audio-spectrum`, `matrix-blend-mode`, `matrix-control-mode`, `matrix-dimmer-control`, `matrix-run-order`, `matrix-speed`, `matrix-preview`, `matrix-to-sequence`, `matrix-test`, `test-function` | Functions: RGB matrix | yes |
| Script editor | editor | scripteditor | `script-write`, `script-check`, `script-functions`, `script-stop-on-exit`, `script-test` | Functions: script editor, partly: without `script-stop-on-exit` | yes |
| Script editor, dialogs to insert a command | dialog | scripteditor | `script-insert-command`, `script-fixture`, `script-wait-random`, `script-blackout`, `script-system-command` | Functions: script editor | yes |
| Audio editor | editor | audioeditor | `audio-add-files`, `audio-change-file`, `audio-fades`, `audio-volume`, `audio-loop`, `audio-device`, `test-function` | Functions: audio editor | yes |
| Video editor | editor | videoeditor | `video-add-files`, `video-address`, `video-screen`, `video-loop`, `test-function` | Functions: video editor | yes |

## Shows

| Screen | Kind | Source | Stories | Drawn | App |
| --- | --- | --- | --- | --- | --- |
| Show manager: toolbar, tracks and timeline | tab | showmanager/showmanager<br>showmanager/multitrackview<br>showmanager/headeritems | `show-choose`, `show-add-track`, `show-move-track`, `show-delete-track`, `show-add-function`, `show-no-overlap`, `show-move-item`, `show-copy-paste-item`, `show-delete-item`, `show-item-colour`, `show-snap`, `show-snap-items`, `show-low-tracks`, `show-text-track`, `show-grid-division`, `show-zoom`, `show-steps-on-item`, `show-play`, `show-pause`, `show-stop-rewind`, `show-move-cursor`, `show-mute-track`, `show-solo-track` | Shows, partly: without `show-move-track`, `show-delete-track`, `show-steps-on-item` | yes |
| New show, and names of shows and tracks | dialog | showmanager/showmanager | `show-create`, `show-rename`, `show-rename-track` | Shows, partly: without `show-rename`, `show-rename-track` | yes |
| Menu of a track | menu | showmanager/trackitem | `show-move-track`, `show-rename-track`, `show-delete-track` | no | yes |
| Menu of an item | menu | showmanager/showitem | `show-align-to-cursor`, `show-lock-item`, `show-stretch-or-loop`, `show-waveform`, `show-sound-picture`, `show-sound-changes` | Shows, partly: without `show-align-to-cursor` | yes |
| Start time and duration | window | showmanager/timingstool | `show-item-times` | Shows | yes |
| Editor of the selected item, beside the timeline | panel | showmanager/showmanager | `show-edit-item`, `show-add-new-sequence` | Shows | yes |
| Show editor in the function tree | editor | showmanager/showeditor | `show-add-function` | Shows | yes |

## Virtual Console

| Screen | Kind | Source | Stories | Drawn | App |
| --- | --- | --- | --- | --- | --- |
| Console with its toolbar | tab | virtualconsole/virtualconsole<br>virtualconsole/vcwidget | `console-add-widget`, `console-add-by-key`, `console-select-several`, `console-move`, `console-resize`, `console-copy-paste`, `console-cut-paste`, `console-delete`, `console-stacking`, `console-rename`, `console-background`, `console-picture`, `console-text-colour`, `console-font`, `console-border`, `console-reset-looks`, `input-pages`, `feedback-on-open` | Virtual Console: design, partly: without `console-add-by-key`, `console-resize`, `console-border`, `console-reset-looks`, `input-pages`, `feedback-on-open` | partly |
| Menu of a widget | menu | virtualconsole/vcwidget<br>virtualconsole/virtualconsole | `console-context-menu`, `console-stacking`, `console-align`, `console-properties` | Virtual Console: menu of a widget | yes |
| Dialogs for colour, font, picture and name | dialog | virtualconsole/virtualconsole | `console-background`, `console-text-colour`, `console-font`, `console-picture`, `console-rename` | Virtual Console: design | yes |
| Grand master beside the console | panel | grandmasterslider<br>virtualconsole/vcdockarea | `grand-master`, `grand-master-hidden` | Window and toolbar | yes |
| Zoom beside the console | panel | QLC+ 5 | `console-zoom` | Virtual Console: design | yes |
| Settings, tab General | dialog | virtualconsole/vcproperties | `console-size` | Virtual Console: settings | yes |
| Settings, tab Widgets | dialog | virtualconsole/vcproperties | `console-default-sizes`, `console-button-status-style` | Virtual Console: settings | yes |
| Settings, tab Grand Master | dialog | virtualconsole/vcproperties | `grand-master-limit`, `grand-master-all-channels`, `grand-master-by-controller`, `grand-master-inverted`, `grand-master-hidden` | Virtual Console: settings | yes |
| Add a button matrix | dialog | virtualconsole/addvcbuttonmatrix | `console-add-button-matrix` | Virtual Console: design | yes |
| Add a slider matrix | dialog | virtualconsole/addvcslidermatrix | `console-add-slider-matrix` | Virtual Console: design | yes |
| External input and key, a part of all settings | panel | inputselectionwidget | `input-detect`, `input-choose`, `input-remove`, `input-key` | Virtual Console: button properties, partly: without `input-remove` | yes |
| Key combination | dialog | assignhotkey | `input-key` | Virtual Console: button properties | yes |
| Select an input channel | dialog | selectinputchannel | `input-choose` | Virtual Console: button properties | yes |
| Custom feedback | dialog | customfeedbackdialog | `feedback-custom`, `feedback-colour-table`, `feedback-midi-channel`, `feedback-of-key` | Virtual Console: custom feedback, partly: without `feedback-of-key` | yes |
| Select a widget | dialog | virtualconsole/vcwidgetselection | `trigger-target`, `dump-to-widget` | Virtual Console: audio triggers, partly: without `dump-to-widget` | yes |
| Button in operation | widget | virtualconsole/vcbutton | `button-toggle`, `button-flash`, `button-blackout`, `button-stop-all`, `button-started-elsewhere`, `button-takes-over`, `button-no-function`, `button-icon` | no | yes |
| Button properties | dialog | virtualconsole/vcbuttonproperties | `console-rename`, `console-properties`, `console-cancel-properties`, `button-toggle`, `button-flash`, `button-flash-options`, `button-blackout`, `button-stop-all`, `button-start-level`, `button-label-from-function`, `button-label-choice` | Virtual Console: button properties, partly: without `button-flash-options`, `button-label-from-function` | yes |
| Slider or knob in operation, with its click and go menu | widget | virtualconsole/vcslider<br>clickandgowidget | `slider-level`, `slider-playback`, `slider-playback-flash`, `slider-submaster`, `slider-click-and-go`, `slider-monitor`, `slider-override`, `slider-wheel`, `slider-catch-up` | no | yes |
| Slider properties, tab General | dialog | virtualconsole/vcsliderproperties | `slider-as-knob`, `slider-inverted`, `slider-display`, `slider-catch-up` | Virtual Console: slider properties, other tabs | yes |
| Slider properties, tab Level | dialog | virtualconsole/vcsliderproperties | `slider-level`, `slider-level-channels`, `slider-level-range`, `slider-click-and-go`, `slider-monitor`, `slider-override` | Virtual Console: slider properties, Level tab, partly: without `slider-override` | yes |
| Slider properties, tab Playback | dialog | virtualconsole/vcsliderproperties | `slider-playback`, `slider-playback-flash` | Virtual Console: slider properties, other tabs | yes |
| Slider properties, tab Submaster | dialog | virtualconsole/vcsliderproperties | `slider-submaster` | Virtual Console: slider properties, other tabs | yes |
| Frame and solo frame in operation | widget | virtualconsole/vcframe<br>virtualconsole/vcsoloframe | `frame-header`, `frame-collapse`, `frame-disable`, `frame-pages`, `frame-page-names`, `solo-one-at-a-time`, `solo-started-by-chaser` | Virtual Console: frames in operation, partly: without `solo-one-at-a-time`, `solo-started-by-chaser` | yes |
| Frame properties, tab General | dialog | virtualconsole/vcframeproperties | `frame-header`, `frame-hide-enable-button`, `frame-fixed`, `solo-mix-sliders`, `solo-ignore-monitored`, `frame-disable` | Virtual Console: frame properties, General tab, partly: without `solo-mix-sliders`, `solo-ignore-monitored` | yes |
| Frame properties, tab Pages | dialog | virtualconsole/vcframeproperties | `frame-pages`, `frame-pages-wrap`, `frame-page-names`, `frame-clone-first-page` | Virtual Console: frame properties, Pages tab | yes |
| Cue list in operation | widget | virtualconsole/vccuelist | `cue-play-stop`, `cue-pause`, `cue-next-previous`, `cue-jump`, `cue-progress`, `cue-crossfade`, `cue-steps-fader`, `cue-edit-note`, `cue-columns` | Virtual Console: cue list, partly: without `cue-crossfade`, `cue-steps-fader`, `cue-edit-note` | yes |
| Cue list properties: Cue List, Playback, Next Cue, Previous Cue, Side Fader | dialog | virtualconsole/vccuelistproperties | `cue-chaser`, `cue-button-layout`, `cue-next-when-stopped`, `cue-play-stop`, `cue-next-previous`, `cue-crossfade`, `cue-steps-fader` | Virtual Console: cue list, partly: without `cue-crossfade`, `cue-steps-fader` | yes |
| Speed dial in operation | widget | virtualconsole/vcspeeddial<br>speeddial | `dial-turn-type`, `dial-tap`, `dial-factor`, `dial-presets`, `dial-apply`, `dial-endless`, `dial-by-controller` | Virtual Console: speed dial, partly: without `dial-turn-type`, `dial-endless` | yes |
| Speed dial properties: Functions, Input, Appearance, Multiplier, Presets | dialog | virtualconsole/vcspeeddialproperties | `dial-functions`, `dial-parts`, `dial-factor`, `dial-presets`, `dial-by-controller`, `dial-tap`, `dial-apply` | Virtual Console: speed dial | yes |
| XY pad in operation | widget | virtualconsole/vcxypad<br>virtualconsole/vcxypadarea | `pad-move`, `pad-by-controller`, `pad-window`, `pad-position-preset`, `pad-effect-preset`, `pad-scene-preset`, `pad-group-preset` | Virtual Console: XY pad, partly: without `pad-window` | yes |
| XY pad properties: General, Fixtures, Presets | dialog | virtualconsole/vcxypadproperties | `pad-by-controller`, `pad-inverted`, `pad-fixtures`, `pad-position-preset`, `pad-effect-preset`, `pad-scene-preset`, `pad-group-preset` | Virtual Console: XY pad | yes |
| Range of a fixture on the XY pad | dialog | virtualconsole/vcxypadfixtureeditor | `pad-fixtures` | Virtual Console: XY pad | yes, in the properties |
| Animation in operation | widget | virtualconsole/vcmatrix | `animation-level`, `animation-colours`, `animation-pattern`, `animation-presets` | no | yes |
| Animation properties: General, Custom Controls | dialog | virtualconsole/vcmatrixproperties | `animation-presets`, `animation-at-once`, `animation-parts` | no | yes |
| Select an animation preset | dialog | virtualconsole/vcmatrixpresetselection | `animation-presets` | no | yes |
| Audio triggers in operation | widget | virtualconsole/vcaudiotriggers<br>audiotriggerwidget | `trigger-on-off` | Virtual Console: audio triggers | yes |
| Audio triggers properties: Triggers, Input | dialog | virtualconsole/vcaudiotriggersproperties | `trigger-bars`, `trigger-target`, `trigger-thresholds`, `trigger-divisor`, `trigger-on-off` | Virtual Console: audio triggers | yes |
| Clock in operation | widget | virtualconsole/vcclock | `clock-time`, `clock-stopwatch` | Virtual Console: clock | yes |
| Clock properties: General, Input | dialog | virtualconsole/vcclockproperties | `clock-time`, `clock-stopwatch`, `clock-schedule` | Virtual Console: clock | yes |
| Label | widget | virtualconsole/vclabel | `label-text` | no | yes |

## Simple Desk and monitor

| Screen | Kind | Source | Stories | Drawn | App |
| --- | --- | --- | --- | --- | --- |
| Simple Desk: channel faders of a universe or by fixture | tab | simpledesk | `desk-channel`, `desk-reset-channel`, `desk-reset-universe`, `desk-universe-page`, `desk-by-fixture`, `desk-shows-output` | Simple Desk, partly: without `desk-reset-channel`, `desk-shows-output` | yes |
| Simple Desk, tab Cue Stack, with the playback faders | tab | simpledesk<br>playbackslider<br>cuestackmodel | `stack-record-cue`, `stack-edit-cue`, `stack-order`, `stack-play`, `stack-playback-fader`, `stack-flash`, `stack-clone` | Simple Desk, partly: without `stack-order` | yes |
| Simple Desk, tab Channel groups | tab | simpledesk<br>groupsconsole | `desk-channel-groups` | Simple Desk | yes |
| Monitor, DMX view | window | monitor/monitor<br>monitor/monitorfixture | `monitor-channels`, `monitor-numbering`, `monitor-units`, `monitor-universe`, `monitor-font` | Monitor: DMX view | yes |
| Monitor, 2D view | window | monitor/monitor<br>monitor/monitorgraphicsview | `stage-view`, `stage-view-fixtures`, `stage-view-place`, `stage-view-size`, `stage-view-labels` | Monitor: 2D view | yes |
| Properties of a fixture in the 2D view | panel | monitor/monitorfixturepropertieseditor | `stage-view-place`, `stage-view-gel` | Monitor: 2D view | yes |
| Background picture of the 2D view | dialog | monitor/monitorbackgroundselection | `stage-view-background`, `stage-view-background-function` | no | yes |

## Inputs/Outputs

| Screen | Kind | Source | Stories | Drawn | App |
| --- | --- | --- | --- | --- | --- |
| Universes, with add, delete and name | tab | inputoutputmanager | `universe-add`, `universe-delete`, `universe-rename`, `universe-passthrough`, `input-activity` | Inputs/Outputs | yes |
| Tab Mapping: devices with input, output and feedback | tab | inputoutputpatcheditor | `universe-output`, `universe-input`, `universe-feedback`, `universe-disconnect`, `device-list`, `device-replug`, `device-missing`, `device-same-model`, `loopback` | Inputs/Outputs, partly: without `device-replug` | partly |
| Tab Profile | tab | inputoutputpatcheditor | `profile-choose`, `profile-delete`, `profile-own`, `controller-picture` | Inputs/Outputs, partly: without `controller-picture` | yes |
| Tab Audio | tab | inputoutputpatcheditor | `audio-input`, `audio-output` | Inputs/Outputs | yes |
| Input profile editor: General, Input Mapping, Colors, MIDI Channels | dialog | inputprofileeditor | `profile-edit`, `profile-detect`, `profile-control-kind`, `profile-relative`, `profile-extra-press`, `profile-feedback-defaults`, `profile-colours` | Inputs/Outputs: input profile editor, partly: without `profile-edit`, `profile-detect`, `profile-control-kind` | yes |
| A channel of an input profile | dialog | inputchanneleditor | `profile-edit`, `profile-control-kind` | no | yes |
| Configure Art-Net: Universes, Nodes Tree | dialog | plugins/artnet/src/configureartnet | `artnet-output`, `artnet-input`, `artnet-nodes` | Inputs/Outputs: Art-Net and MIDI, partly: without `artnet-input` | yes |
| Configure MIDI | dialog | plugins/midi/src/common/configuremidiplugin | `midi-options`, `midi-clock` | Inputs/Outputs: Art-Net and MIDI, partly: without `midi-clock` | partly |
| Configure E1.31 (sACN) | dialog | plugins/E1.31/configuree131 | `sacn` | no | partly |
| Configure OSC | dialog | plugins/osc/configureosc | `osc` | no | partly |
| Configure USB DMX | dialog | plugins/dmxusb/src/dmxusbconfig | `usb-dmx` | no | partly |
| Configure HID | dialog | plugins/hid/configurehid | `hid` | no | partly |
| Configure OS2L | dialog | plugins/os2l/os2lconfiguration | `os2l` | no | partly |
| Configure OLA, SPI and GPIO | dialog | plugins/ola/configureolaio<br>plugins/spi/spiconfiguration<br>plugins/gpio/gpioconfiguration | `other-devices` | no | partly |

## Fixture definition editor

| Screen | Kind | Source | Stories | Drawn | App |
| --- | --- | --- | --- | --- | --- |
| Window with open, save and new | window | fixtureeditor/app | `new-fixture-type`, `open-fixture-type`, `offer-fixture-type` | Fixtures: fixture definition editor, partly: without `open-fixture-type` | yes |
| Tab General | tab | fixtureeditor/fixtureeditor | `new-fixture-type` | Fixtures: fixture definition editor | yes |
| Tab Physical | tab | fixtureeditor/editphysical | `edit-physical` | Fixtures: fixture definition editor | yes |
| Tab Channels | tab | fixtureeditor/fixtureeditor | `add-type-channel`, `copy-type-channel` | Fixtures: fixture definition editor, partly: without `copy-type-channel` | yes |
| Tab Modes | tab | fixtureeditor/fixtureeditor | `clone-mode` | Fixtures: fixture definition editor | yes |
| Tab Aliases | tab | fixtureeditor/fixtureeditor | `alias-channel` | no | yes |
| Edit channel | dialog | fixtureeditor/editchannel | `add-type-channel`, `channel-presets`, `edit-capabilities`, `capabilities-overlap` | Fixtures: fixture definition editor, in the tab Channels, partly: without `channel-presets`, `capabilities-overlap` | yes |
| Capability wizard | dialog | fixtureeditor/capabilitywizard | `capability-wizard` | no | yes |
| Edit mode: Channels, Heads, Physical | dialog | fixtureeditor/editmode | `edit-mode`, `edit-heads`, `channel-acts-on`, `mode-physical` | Fixtures: fixture definition editor, in the tab Modes, partly: without `edit-heads`, `channel-acts-on`, `mode-physical` | yes |
| Channels of a mode | dialog | fixtureeditor/addchannelsdialog | `edit-mode` | Fixtures: fixture definition editor, in the tab Modes | yes |
| Edit head | dialog | fixtureeditor/edithead | `edit-heads` | no | yes |

## Web page

| Screen | Kind | Source | Stories | Drawn | App |
| --- | --- | --- | --- | --- | --- |
| Virtual console | page | webaccess/src/webaccess | `web-console`, `web-load-project`, `web-login` | no | yes, without XY pads and speed dials, as in QLC+ |
| Simple desk with keypad | page | webaccess/src/webaccesssimpledesk | `web-desk`, `web-keypad` | no | yes |
| Configuration | page | webaccess/src/webaccessconfiguration | `web-configuration`, `web-login` | no | yes, without the list of loaded fixtures |

## Without a screen

Command line, files and what happens by itself: `start-with-project`, `start-operating`, `start-full-screen`, `start-with-language`, `start-without-window`, `start-web`, `startup-function-runs`, `saved-file-opens-in-qlc4`, `go-back-to-qlc4`, `unknown-content-survives`, `audio-in-chaser`, `collection-stop`, `matrix-own-scripts`, `show-from-console`, `web-api`.
