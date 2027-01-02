# Entrypoints

Everything that enters a program can be missing, late, wrong, huge or repeated. List every entrypoint that the change adds
or alters, then check each.

| Kind | Where |
|---|---|
| Command line and start | `main.rs` of every program |
| Messages of clients | the engine's server, `crates/api` |
| Messages of the engine and of adapters | `crates/device`, both directions |
| Files | `crates/qlc`: projects, fixtures, curves, MIDI templates; matrix scripts |
| Network and devices | the adapters: packets, MIDI messages, devices that come and go |
| The user | clicks, keys and dialogs in `crates/ui`; signals and closing the window |

| Id | Check | Fails when |
|---|---|---|
| E1 | Is input turned into types at the edge? | Text, XML or JSON is passed on, or validated again further inside |
| E2 | Does bad input stay harmless? | A panic, an endless loop, or memory or time without a limit. Try empty, truncated, a valid message of another kind that is shorter than ours, wrong type, number out of range, duplicate ID, cycle, very long, nested very deep, by a file or by commands, not UTF-8 |
| E3 | Is order and timing safe? | It relies on messages arriving in one order, once, or after start-up. Try twice, too early, after the end, two clients at once, a slow reader. What a user accepts is what was shown, also for what goes along with it |
| E4 | Does the caller learn the result? | A request without an answer, an answer before its effect, success reported for something ignored, an error only on standard error |
| E5 | Is the error text for the person who gets it? | It names an internal type, a code or no way on |
| E6 | Does start and stop leave things clean? | It depends on the current folder; a second start breaks the first; a crash leaves a socket or process that blocks the next start; ending the window ends a running show without asking |
| E7 | Does it stay thin? | The entrypoint decides something about the show that another entrypoint then lacks |
| E8 | Is nothing opened wider than needed? | A socket reachable from other machines without a reason, a path from a file or client used without a check, a script that reaches beyond its pattern |
| E9 | Is it documented where it is used? | A new option or program is missing in its usage line or in `README.md` |

E2 and E3 are decided by trying, not by reading, wherever a test can reach the entrypoint. Bad input of a kind that no test
covers yet is a finding for the tests as well.
