# DeviceRow

An adapter or a connection and its health. It takes the name, the device, the state and what the user can do.

- Connected is a check and a word in `ok-ink`. Missing or failed is an icon and a sentence in `danger-ink`. A question to the user is `ink` with the alert icon.
- No coloured dots: a dot has no shape that tells red from green.
- A device that comes back changes to connected by itself. Nothing has to be dismissed.
- "Restart" is always there for adapters that QLCrs supports. Its tooltip says that the rest of the show goes on and that lights keep their last values.
