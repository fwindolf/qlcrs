# Architecture

One engine owns the show and the output. Clients ask it for changes, adapters talk to devices, and each may fail alone.

    clients (window, later others)  <- api ->  engine (core, script, qlc)  <- device ->  adapters (artnet, midi, ...)

| Id | Check | Look at | Fails when |
|---|---|---|---|
| A1 | Do dependencies point the right way? | `Cargo.toml` of changed crates | The core depends on a crate that does I/O or on another crate of ours; a client depends on the engine outside its tests; an adapter depends on the engine or on `api` outside its tests; the engine names one kind of device where any adapter would do |
| A2 | Is the decision where the knowledge is? | New logic, its inputs | The window or an adapter decides something about the show; the core knows a file format, a protocol or a screen; the same rule is written in two crates |
| A3 | Is there one source of truth? | New fields and caches | A state is kept twice without one side being told of every change, or a view remembers what the engine already says |
| A4 | Does every change of the show go through a command with an exact undo? | New ways to write to the show | A second path; an undo that restores less or in the wrong order; a command that fails after it changed something; a command that changes other parts, too, and does not name them in its undo, so that locks, waiting changes and later undos miss them |
| A5 | Can the output loop wait or grow? | Everything called from the tick, locks, channels | It can block on a client, adapter, file, script or a lock held during such work; its cost depends on the size of the show; a queue has no limit |
| A6 | What happens if the other side dies right now? | Each new exchange between programs | The show stops, stays half changed or needs a restart; the new state is missing after an adapter or a client comes back; a restart sends darkness; a stored state is restored wrongly after a long time without any action |
| A7 | Can a later client use it without new work? | New requests, events, permissions | It works only for the window, needs knowledge of a screen, or is protected only by a disabled button |
| A8 | Is it as small as the task? | New crates, traits, layers, settings, dependencies | A part exists for something nobody uses yet, or a dependency replaces a few lines |

One exception to A1 and A7: the window runs the scripts of matrices itself, for the preview, their options and "Save as
sequence". The preview draws up to 50 pictures a second of a matrix that nobody has started, which is no work for the
engine during a show. When a second client edits matrices, the options and the steps become requests.

For A6, name each new or changed exchange and answer three cases: it dies before, during and after. For A5, follow the
calls from the loop; do not trust a name. A new dependency is worth its size and upkeep, is maintained, builds on
Windows, macOS and Linux, and has a licence that fits Apache-2.0.
