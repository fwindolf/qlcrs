QLCrs, test version @VERSION@

For trying it out, not for a real event yet.


START

1. Unpack the whole ZIP file, for example to the desktop. The program does not start from inside the ZIP file.
2. Close QLC+. Both cannot use the same MIDI controller, and both would send light.
3. Double-click qlcrs.exe.

Windows warns at the first start, because the program is not signed: "More info", then "Run anyway". If the firewall
asks, allow access in private networks, or Art-Net does not get through.

Nothing has to be installed. If QLC+ is installed, QLCrs takes its fixtures, gobos, patterns and profiles, otherwise
those of QLC+ 4.14.3, which are included. Shows from QLC+ 5 can need fixtures and patterns that are missing there.
QLCrs finds your own fixtures, curves and profiles in your QLC+ folder. It never writes anything there.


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
- To remove QLCrs, delete this folder and %LOCALAPPDATA%\QLCrs.
- The folder "licences" names everything that others made.
