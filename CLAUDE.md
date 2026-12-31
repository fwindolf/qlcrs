# QLCrs

Lighting control in Rust that plays, reads and writes what QLC+ does. Every feature of QLC+ 5.4.0, and
what only version 4 has, comes first; new features wait until then.

Changes go straight to `main`, and nobody reviews them afterwards. The review skills are that review.

## Before every push to main

1. `git pull --rebase`. Others push to `main` too.
2. Run the checks of `.github/workflows/ci.yml` that the change can affect: tests of the changed crates and
   of the crates that use them, `cargo fmt --check`, and clippy with `-D warnings`.
3. Run `/review-core` on what you are about to push. If it changes what the user sees or does, run
   `/review-ui` as well.
4. Fix every finding that blocks. Name the ones you leave open in the commit message, with the reason.

A change of documentation alone needs only step 1. After the push, look at CI and repair `main` first if it broke.

## Rules

`.claude/rules/` holds the rules for writing code, and each file loads with the code it is about.
[.claude/rules/README.md](.claude/rules/README.md) says how to write one. When a review misses something or
complains about nothing, change the rule or the check in the same push as the fix.

This repository is public. Nothing private goes in: no user's projects, names, venues or addresses, neither in
code nor in tests, screenshots, commit messages or CI logs.
