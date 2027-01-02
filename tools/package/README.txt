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


NEW SINCE THE LAST TEST VERSION (544ecfe)

Scenes:
- Selection groups: keep selected fixtures under a name of their own, at most 4 in a show, and select them in any scene
  with one click.
- Ctrl+Shift while pulling, with the arrow keys and on a tick changes the same channel of all fixtures in the scene,
  also of other types.
- Unused channels can be hidden.
- Search above the functions: #col finds functions that change colors, #pos those that set pan or tilt.

Central colors:
- Choose a color once, and fixtures in scenes, sequences and RGB matrices follow it. Changing it changes all of them at
  once, also during the show. Fixtures with a color wheel take the color that is most alike. The symbol "Central
  colors" is in the bar of the functions.
- QLC+ plays each scene with the color that it was saved with.

Shows:
- Texts with a color, a duration and an exact time from the clock, on several tracks. A track can move with the music.
- Import labels from Audacity, from the project (.aup3) or from exported labels (.txt).
- Steps of a sequence can have a color on the timeline.
- Music can show its loudness, its low, middle and high tones or a spectrogram, and lines where the loudness changes a
  lot. Switch it on with a right click on the music.

Virtual console and 2D view:
- Right click on several selected widgets in a frame: align them and make the gaps between them equal.
- A widget also stays in its frame when it is made larger.
- The 2D view shows the mixed color also for lamps whose color wheel is open.

What QLC+ does not know of this is inside the .qxw file and in the file "....qxw.qlcrs" beside it. QLC+ leaves it out
when it saves, so keep the second file. The last test version (544ecfe) opens shows saved with this one only without
these extras, so without second console, texts and central colors, and only saves them under another name.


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
