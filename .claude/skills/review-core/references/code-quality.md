# Code quality

The rules in `.claude/rules/rust/` are the standard. These are the places where violations hide.

| Id | Check | Fails when |
|---|---|---|
| C1 | Is it correct at the edges? | Off by one between addresses from 0 and from 1, a fixture at the end of a universe, 16-bit channels, time 0 and endless time, a removed ID, overflow in a conversion |
| C2 | Can threads get stuck or race? | Two locks in different orders, a lock held during I/O or a callback, a thread nobody ends or waits for, a state checked and used under separate locks |
| C3 | Do errors get where they matter? | A dropped `Result`, a panic on outside input, a failure that leaves things half done |
| C4 | Does something repeat what exists? | A helper, type or constant like one in another module or in the standard library. Search by what it does, not by its name |
| C5 | Is there dead weight? | Code without a caller, an option with one value, a check that cannot fail, a wrapper that only forwards, a leftover of an earlier attempt |
| C6 | Do names and comments tell the truth? | A name that promises more, less or something else; a comment that repeats, explains other code or tells history; a surprising line without its reason |
| C7 | Can it be read in one go? | A function with several jobs, deep nesting, a flag that switches between two functions, a clever chain where a loop is plainer |
| C8 | Is it fast enough where it counts? | Copies of the show, allocation or searching through all functions on each tick, frame or MIDI message. Elsewhere clear code wins |
| C9 | Does it work on all three systems? | Paths as text, separators, sockets, signals, time resolution or file locks that differ on Windows or macOS, without a branch or a test there |
| C10 | Is it fit for a public repository? | A secret, a private name, address, path or project; generated files; files with an unknown licence |

An `unsafe` block, an `#[allow]` or a patched dependency needs a reason next to it that still holds.
