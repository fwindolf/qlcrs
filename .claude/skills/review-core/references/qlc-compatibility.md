# Compatibility with QLC+

Somebody opens a show they built over years and expects the same light. This area applies when the change touches reading or
writing of QLC+ files, playback, fixtures, input and feedback, the virtual console, scripts, or `tools/reference`.

| Id | Check | Fails when |
|---|---|---|
| Q1 | Is the behaviour taken from QLC+ itself? | It rests on the manual, a name or a guess. Find the place in the source of QLC+ at the versions in `tools/reference/build.sh`, and compare defaults, limits, rounding, order of merging and what happens with 0, missing and out-of-range values |
| Q2 | Does everything in the file arrive or get listed? | An element, attribute, enum value or flag that QLC+ writes is dropped in silence. Compare with the save function in QLC+, not with an example file |
| Q3 | Do versions 4 and 5 both open? | A form that only one of them writes breaks or changes the result, or the code does not say which one it follows |
| Q4 | Does it play the same? | A DMX value differs at any tick, with no tolerance, and the difference is not in the list of deliberate ones |
| Q5 | Is a deliberate difference honest? | It is missing in `tools/reference/README.md`, has no reason that a user would accept, or the comparison leaves out more than this difference. Where the comparison leaves the difference out, a test in the crate shows what QLCrs does instead |
| Q6 | Did coverage of the comparison stay? | A project, function type or option is skipped that was compared before, or a new kind of function is not compared although it can be |
| Q7 | Does the way back work? | A written `.qxw` loses, reorders or changes something that QLC+ stores; a version that QLC+ saved is replaced without a copy beside it; what cannot be exported is not listed first; QLC+ drops something that only QLCrs makes, which the comparison cannot see because it plays files of QLC+ |
| Q8 | Do older files of QLCrs still open? | Applies once a version was released: a changed file or setting has no way in from the old form |
| Q9 | Do names stay the ones users know? | A function, option or device is called differently from QLC+ without a reason, or a library builds the device names that projects store in another way |
| Q10 | Is QLC+ code used properly? | Code, fixtures or scripts are taken from QLC+ (Apache-2.0) or elsewhere without the notice that the licence asks for |

## Which comparison to run

`tools/reference/README.md` has the commands. Building QLC+ once takes a while, so look in `target/` first.

- Playback, reading of functions or fixtures, or the comparison itself changed: run both versions on the public projects.
  Say how many projects and functions were compared, and compare that with the number before the change.
- Only reading of something that the comparison does not cover, such as the console or inputs: check the values in a test
  against the source of QLC+, and say that this was not compared.
- Something new is added to the output: check the places in `tools/reference/main.cpp` that correct values of QLC+, such as
  the blackout, and that the comparison reaches them.
- It cannot run here: say so. A change of playback then stays "Not decided" until CI has compared it, and the verdict names
  that condition.

A difference is a bug of ours until the source of QLC+ shows otherwise. A bug of QLC+ is copied if shows depend on it, and
corrected only on purpose (Q5).
