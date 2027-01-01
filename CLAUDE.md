# QLCrs

Lighting control in Rust that plays, reads and writes what QLC+ does. Every feature of QLC+ 5.4.0, and
what only version 4 has, comes first; new features wait until then.

Changes go straight to `main`, and nobody reviews them afterwards. The review skills are that review.

## Before every push to main

1. `git pull --rebase`. Others push to `main` too.
2. Run `tools/check.py`. It does what CI does, as far as one computer can, for all that the change can break, and
   remembers what passed. The comparison with QLC+ is not in it: run that yourself when the change can affect
   playback, see [tools/reference](tools/reference/README.md).
3. Run `/review-core` on what you are about to push. If it changes what the user sees or does, run
   `/review-ui` as well.
4. Fix every finding that blocks. Name the ones you leave open in the commit message, with the reason.
5. Commit, then run `tools/push.sh`. It takes in what others pushed, checks what that can have broken, pushes, and
   starts again if somebody was faster. Never push with `--no-verify`.

A change of documentation alone needs only steps 1 and 5. After the push, look at CI and repair `main` first if it broke.
A test that fails only sometimes is broken, too: repair it instead of running it again. Only a job that never got
a machine is started again, by `.github/workflows/retry.yml`.

## Rules

`.claude/rules/` holds the rules for writing code, and each file loads with the code it is about.
[.claude/rules/README.md](.claude/rules/README.md) says how to write one. When a review misses something or
complains about nothing, change the rule or the check in the same push as the fix.

This repository is public. Nothing private goes in: no user's projects, names, venues or addresses, neither in
code nor in tests, screenshots, commit messages or CI logs.
