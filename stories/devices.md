# Inputs, outputs and controllers

In QLC+ 4: `inputoutputmanager.cpp`, `inputoutputpatcheditor.cpp`, `inputprofileeditor.ui`, `selectinputchannel.cpp`,
`plugins/`. In QLC+ 5: `qmlui/qml/inputoutput/`.

## Universes

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| universe-add | 4 5 | adds a universe | fixtures can use it |
| universe-delete | 4 5 | deletes the last universe | it is gone, and a notice says how many fixtures still have an address there |
| universe-rename | 4 5 | names a universe | the name is everywhere |
| universe-output | 4 5 | connects an output | its values go there at once |
| universe-several-outputs | 5 | connects several outputs | each gets the values |
| universe-input | 4 5 | connects an input | its controls reach the console |
| universe-feedback | 4 5 | connects feedback | the controller gets the state of the widgets |
| universe-passthrough | 4 5 | turns on passthrough | what comes in goes out, merged with the show by HTP, and in version 5 also by LTP or alone |
| universe-disconnect | 4 5 | removes a connection | nothing goes there |
| output-pause-blackout | 5 | pauses or blacks out one output | only that one stops |
| input-activity | 4 5 | moves a control | the universe shows that something came in |
| input-monitor | 5 | watches the values of an input | they are shown by channel |

## Devices

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| device-list | 4 5 | looks which devices are there | all inputs and outputs are listed by kind |
| device-replug | 4 5 | unplugs a controller and plugs it in again | it works again without a restart, on the same universe |
| device-missing | 4 5 | opens a project whose device is not there | the connection is kept and used once it is there |
| device-same-model | 4 5 | uses several controllers of one model | each keeps its universe |
| artnet-output | 4 5 | sets address, Art-Net universe, port and mode of an output | the packets arrive there |
| artnet-input | 4 5 | receives Art-Net | values reach the console |
| artnet-nodes | 4 5 | looks which nodes are in the network | they are listed with the universes that reach them, also one that stopped answering |
| sacn | 4 5 | sends and receives E1.31, by multicast or address, with a priority | packets are right |
| osc | 4 5 | sends and receives OSC, with ports and addresses | values and feedback arrive |
| midi-options | 4 5 | sets channel, mode and start message of a MIDI device | notes, controllers and programs work that way |
| midi-clock | 4 5 | sends MIDI clock to the program | beat, start and stop can be used |
| usb-dmx | 4 5 | uses a USB DMX adapter (Open, Pro, uDMX, Peperoni, Velleman) | the values arrive |
| hid | 4 5 | uses a joystick or a HID controller | its controls can be used |
| other-devices | 4 5 | uses Enttec Wing, OLA, SPI, UART, GPIO or DMX4Linux | they work |
| os2l | 4 5 | receives beats and buttons from DJ software | they can be used |
| loopback | 4 5 | leads the output of a universe back as input | values arrive |

## Profiles of controllers

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| profile-choose | 4 5 | chooses the profile of an input | its controls have names |
| profile-own | 4 5 | puts a `.qxi` file into the folder for own profiles or next to the project | it can be chosen |
| profile-edit | 4 5 | makes or changes a profile, control by control | it is saved as `.qxi`, and QLC+ reads it |
| profile-detect | 4 5 | moves the controls one after the other | each is added |
| profile-control-kind | 4 5 | says whether a control is a button, slider, knob, encoder or changes pages | it behaves that way |
| profile-relative | 4 5 | makes a control relative with a sensitivity | it moves values up and down |
| profile-extra-press | 4 5 | lets a button that latches send press and release each time | each use is a press |
| profile-feedback-defaults | 4 5 | sets the feedback for off and on | widgets without their own use them |
| profile-colours | 4 5 | makes a table of colours and MIDI channels | feedback can be picked from it |
| controller-picture | own | selects a profile that has a layout, in the modern look | its controller is drawn in the colours that its buttons have, and what somebody uses is marked there |
| profile-delete | 4 5 | deletes an own profile, after a question | the file is gone |

## Sound and tempo

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| audio-input | 4 5 | chooses the input, sample rate and channels, and sees the level | matrices and triggers use it |
| audio-output | 4 5 | chooses the output | functions play there |
| tempo-source | 5 | takes the beat from a set tempo, tapping, MIDI, OS2L or sound | everything in beats follows |
