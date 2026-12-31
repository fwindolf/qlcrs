# Web page and remote control

In QLC+ 4: `webaccess/`. In QLC+ 5: `webaccess/`, `PopupNetworkServer.qml`, `PopupNetworkClient.qml`.

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| web-console | 4 5 | uses the console in a browser | it does the same as in the window, and both stay equal |
| web-desk | 4 5 | uses the simple desk in a browser | channels follow |
| web-keypad | 4 5 | types channel commands in a browser | channels follow |
| web-load-project | 4 5 | opens a project from the browser | it plays |
| web-configuration | 4 5 | connects universes and sound in a browser | they are used |
| web-login | 4 | protects the page with users that may do different things | others are refused |
| web-api | 4 5 | sends commands over the web socket from an own page | functions, widgets and channels answer as in QLC+ |
| remote-session | 5 | joins the program from another computer | both edit and play the same project |
| remote-permissions | 5 | decides what a client may do | everything else is refused |
