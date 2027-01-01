# Tests

The question is not how many lines are covered, but which mistakes would go unnoticed.

| Id | Check | Fails when |
|---|---|---|
| T1 | Is each changed behaviour protected? | You can break it in a plausible way (a wrong sign, a missed case, a swapped order, a removed line) and no test fails. Try the most important one in a copy. Or `tools/check.py` skips the test although the code that it protects changed |
| T2 | Are the failure cases tested? | Only the good case is, for bad input, a device that disappears, a client that stops reading, an undo, an empty show |
| T3 | Is the test at the right level? | It checks internals; it replaces a part of ours with a stand-in; it starts processes for something the core can show with ticks |
| T4 | Where do the expected values come from? | They were copied from our own output, or the test repeats the calculation of the code. A simulated device cuts or marks its bytes as we expect, not as its driver does and when |
| T5 | Can it fail for the wrong reason? | It sleeps, uses a fixed port or socket name that a parallel test uses too (`tools/check.py` runs whole test programs at the same time), depends on order, speed, an attached device or the folder it runs in |
| T6 | Can it pass for the wrong reason? | A condition or loop can skip the assertion, the wait gives up in silence, the comparison ran on nothing |
| T7 | Does a failure explain itself? | The name says less than the behaviour, or the message does not show which case and which values |
| T8 | Did tests get weaker? | One was deleted, ignored, loosened or got a longer limit without a reason that holds |
| T9 | Is it worth its time? | A second test for the same behaviour, or seconds of waiting that ticks would save |

T1 decides most reviews. For each behaviour in your description of the change, write down the test that protects it. An
empty line there is a finding: "Blocks" if a user would notice the mistake on stage or in a file, "Fix" otherwise. Pure
renames, texts and layout need no test of their own.
