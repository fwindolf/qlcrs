QLCrs, test version @VERSION@

For trying it out, not for a real event yet.


START

1. Unpack the whole ZIP file, for example to the desktop. The program does not start from inside the ZIP file.
2. Close QLC+. Both cannot use the same MIDI controller, and both would send light.
   Also end an older test version: choose "End the show" when you close it. With "Keep playing" it goes on in the
   background, and the new one cannot start. If in doubt, restart the computer.
3. Double-click qlcrs.exe.

Windows warns at the first start, because the program is not signed: "More info", then "Run anyway". If the firewall
asks, allow access in private networks, or Art-Net does not get through.

Nothing has to be installed. If QLC+ is installed, QLCrs takes its fixtures, gobos, patterns and profiles, otherwise
those of QLC+ 4.14.3, which are included. Shows from QLC+ 5 can need fixtures and patterns that are missing there.
QLCrs finds your own fixtures, curves and profiles in your QLC+ folder. It never writes anything there.


NEW SINCE THE LAST TEST VERSION (06500a7)

Repaired:
- A new widget in a frame is never larger than the frame.
- Arrow up and down change the value in the DMX field.
- "Remap fixtures" shows the right icon for each fixture, and both lists scroll together.
- Shows: while a sequence is edited, its steps are at the top right and the values at the bottom, as in QLC+.
- Ctrl+S also saves where the faders of the console are, as in QLC+.
- A collapsed frame keeps its page list.
- A slow script in a matrix no longer stops the light.

New:
- Second console: rebuild one while the other one runs, and choose which one is used. Add it with the controller symbol
  at the bottom left of the virtual console. QLC+ gets the console in use, only QLCrs knows the other one.
- "Remap fixtures": with "Connect by dragging", pull a line from lamp to lamp.
- What QLC+ does not know, such as texts in Shows, is now inside the .qxw file, too. QLC+ opens it as before, but
  leaves these parts out when it saves. So keep the file "....qxw.qlcrs" beside it. The last test version opens
  such shows without these parts, and only saves them under another name.


PLEASE TRY WITH THE REAL DEVICES

So far this was only tried with simulated ones. Best without an audience, and with a copy of the show:

1. Connect all MIDI controllers, each to its fixed USB port. Restart the computer: is each controller still in its
   place, and are the colours of the pads right?
2. Unplug a controller while the show runs, and plug it into the same port again. Does it go on without a restart,
   with its colours?
3. Switch a light on, close the window with "Keep playing" and open QLCrs again. Does the light stay on?
4. The same with a crash: end all programs that begin with "qlcrs" in the Task Manager, and start QLCrs with the same
   show within 30 minutes. Does the light come back? WLEDs return to their own colour after a short time without a
   signal.
5. Save the show and open it in QLC+. Is everything there?


YOUR SHOWS

QLCrs opens and saves .qxw files. Before it replaces a file from QLC+ for the first time, it keeps that one beside it
as "... before QLCrs.qxw". It is still best to begin with a copy of the show.


IF SOMETHING DOES NOT WORK

Start "QLCrs with log.cmd" and do again what went wrong. Then the file QLCrs.log is in your user folder (C:\Users\...).
It helps most, together with a short description.

The light goes on if you choose "Keep playing" when you close the window. To end it, start QLCrs again and choose "End
the show" when you close it.


GOOD TO KNOW

- Videos need the program mpv (https://mpv.io). Put mpv.exe into this folder.
- An agent can look at the open show and edit it: enter qlcrs-mcp.exe in this folder as an MCP server in its program.
  QLCrs has to be running.
- To remove QLCrs, delete this folder and %LOCALAPPDATA%\QLCrs.
- The folder "licences" names everything that others made.
