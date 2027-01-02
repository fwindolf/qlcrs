---
name: review-ui
description: Reviews the running QLCrs window like a product designer who has run shows - safety during a show, layout, nested lists and editing, consistency with the design system, and signs of generated UI. Use before every push that changes what the user sees or does in crates/ui, and when asked for a UI, UX or design review. Code is reviewed by review-core.
argument-hint: "[page or feature, or nothing for what is not on main yet]"
context: fork
agent: general-purpose
background: false
---

# UI review

Look at the screen before the code. Say what a person who builds and runs a show cannot do, gets wrong or has to
work for, prove it with a screenshot or a measurement, and name the change.

Scope: `$ARGUMENTS`

Nothing given: every screen and state that `git diff $(git merge-base HEAD origin/main)` changes, plus one look at
each other page, because shared parts change them too.

Read first:

- `design/README.md` (rules, states, components), `design/tokens.json` (all values), and the files of
  `.claude/rules/` whose `paths` match `crates/ui`. They are the standard, and the checks here do not repeat them. If
  one contradicts a check, it wins, except for [live.md](references/live.md): there the finding is about the standard.
- What the feature does in QLC+: its manual page and, for details, its source. Users come from there.

## 1. Purpose

Every screen serves one of two situations first:

| | Building | Running |
|---|---|---|
| Where | At a desk, for hours, mouse and keyboard | In the dark, eyes on stage, one hand on a controller |
| Goal | Many similar things, fast and correct | The right thing now, and no surprise |
| Costs most | Repeating steps, hunting in lists | A wrong or missed press, a state misread |

For each screen in scope write down which situation it serves, the two to four tasks the user comes with, most
important first, and what on the screen answers each. This is a guess from `README.md`, QLC+ and the screen itself;
say how sure you are. A task that QLC+ supports and the screen does not is a finding only if the change claims it.

## 2. Look

`${CLAUDE_SKILL_DIR}/scripts/app.sh` builds the program and drives the real window without a visible screen. Its first
lines list the commands. It needs Xvfb, xdotool, ImageMagick and a Vulkan driver such as `mesa-vulkan-drivers`.

- Open `crates/qlc/tests/show.qxw` or a public project from `tools/reference/fetch-shows.sh`. The program really sends
  to its devices: never open a project whose outputs could reach real lights, and never one that a user gave privately.
- Capture the screens in scope with a small and a large show (hundreds of functions, folders, long names), in dark and
  light and both looks, at 1280x820 and at the smallest window size that `crates/ui/src/main.rs` allows.
- Reach the states that exist: empty, one, many; selected, running, started by something else; device missing, ambiguous
  or failed; engine gone; blackout on; grand master down; text being typed; a filter without results.
- A page that the change touches also gets the same picture from a build of `origin/main`. Compare them side by side:
  what moved, disappeared or got harder to read without being meant is a finding, in Classic first of all.
- Pictures go into a folder outside the repository.

Before reading any code, write three lines per screen: where the eye lands first, second, third; what the screen seems
to say; which task from step 1 that answers. A wrong or missing answer is evidence.

Then use it. Do each task and count clicks, keys and pointer travel. Do it eight times in a row if a real show needs that.
Do it with the keyboard alone. Press things twice, and drag past the end.

If it cannot run here, judge from the code and the tests of `crates/ui`, say so in the verdict and list what was not
seen. Never describe a screen that you did not see.

## 3. Checks

In this order, each file open while you use it:

1. [live.md](references/live.md): safe and readable while a show runs?
2. [layout.md](references/layout.md): order, emphasis, density, finding the way.
3. [controls.md](references/controls.md): nested lists, selection, drag and drop, faders, mapping, keyboard.
4. [consistency.md](references/consistency.md): design system, words, accessibility.
5. [ai-tells.md](references/ai-tells.md): signs that nobody looked at it.

[sources.md](references/sources.md) says where the checks come from and which are our own calls.

Sizes, positions and colours are measured on a screenshot (`crop`, `contrast`) or read from the code, never guessed. Then
find the code behind each finding and name the fix in terms of the design system and the UI kit.

## 4. Judge

| Level | When |
|---|---|
| Breaks the show | The user can trigger the wrong thing, misread what is on stage, lose work, or cannot finish the task. State what the screen shows and what is true |
| Extra work | A task from step 1 needs an extra step, search or second try, or its answer is missed at first look. Name the task and the step |
| Minor | Everything else |

- One cause is one finding, with all its checks and places. Look at each "Breaks the show" again on a fresh screenshot.
- Would it still be wrong with another project? If only this project causes it, leave it out.
- An older problem on a screen that the change only touches is reported once and marked "older".
- Do not ask for features that QLC+ does not have. If the approach is wrong, say it once, with the better one.
- Do not ask for calm by hiding things. Software for shows is dense, because reaching costs more than seeing.

## 5. Report

    Verdict per screen: safe | works with effort | unsafe | not seen
    Purpose: <screen: situation, tasks, how sure>

    Breaks the show
    1. <what is wrong on the screen> (<checks>; <screen and state>; <picture>)
       Shows / true: ...
       Fix: <change> (file:line)
    Extra work
    ...
    Minor
    ...
    AI tells: <screen: kinds, with the place of each>
    Keep: <at most three things that work and must survive the fixes>
    Not seen: <states and sizes, with the reason>

The verdict follows from the worst finding of a screen: "unsafe" for Breaks the show, "works with effort" for Extra
work, otherwise "safe". What blocks a push: an unsafe screen, or three or more kinds of AI tells on a screen that the
change adds or redesigns.

End with `app.sh stop`, and change nothing in the repository. If a check led you to a wrong finding, or a real problem
fits none, say so in one last line.
