---
paths:
  - "crates/core/**/*.rs"
  - "crates/engine/**/*.rs"
  - "crates/patterns/**/*.rs"
  - "crates/script/**/*.rs"
---
# Show and engine

The engine owns the show and the output. The light goes on whatever a client, a device or an edit does.

- The core does no I/O, reads no clock and starts no thread. Time, randomness and everything from outside is handed
  in: only then can playback be compared with QLC+ value by value.
- The show changes only through commands. Each is checked first, applies completely or not at all, and returns
  what undoes it exactly. A new kind of change is a new command, not a second way in.
- Live actions (start, stop, a fader, blackout) are not edits. They change no show, and undo does not touch them.
- The loop that produces frames never waits: not for a client, an adapter, a file, a lock that somebody holds
  while doing any of these, or a script that does not end. Slow work happens on another thread and is handed over
  finished. Queues have a limit and a decision for what happens when it is reached.
- The work of one tick grows with what is running, not with the size of the show. Whatever can be prepared when
  the show changes is not computed again for every tick.
- Playback is deterministic: the same show, actions and ticks give the same frames. Nothing on that path depends on
  the order of a hash map, on wall time or on an unseeded random number.
- An error in one function or script ends or skips that function. The others play on.
- What a client may do depends on its rights alone, and every request needs one unless it only reads. The desktop
  window gets no way in of its own, and limits are enforced in the engine, not by hiding a button.
