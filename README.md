# QLCrs

Lighting control for DMX fixtures, written in Rust. QLCrs rebuilds the workflow of
[QLC+](https://github.com/mcallegari/qlcplus) with a new engine and a new desktop UI.

Status: early development, not ready for shows.

## Development

    cargo test

`tools/check.py` checks what CI checks, for the other systems too. `tools/push.sh` runs it and pushes to `main`, also
while others do. The first build sets `core.hooksPath` of the clone, so that no push to `main` goes around the check.

Linux needs some headers (`libasound2-dev libfontconfig1-dev libssl-dev libxkbcommon-x11-dev pkg-config` on Debian and Ubuntu).
Videos need the player [mpv](https://mpv.io) (tested with 0.37) in the `PATH` or beside QLCrs.

Start the user interface. It uses the fixtures of an installed QLC+, of the folder `resources` beside the program, or
of the folder you name:

    cargo build --workspace
    target/debug/qlcrs [--resources <QLC+ folder>] [<project.qxw>]

The workflow "Package" builds a folder for Windows that needs no installation, and tries it there. It stays with the
run for some days.
"Release" does the same for a commit whose CI is green, and publishes the result as a pre-release, which can be
downloaded without an account:

    gh workflow run release.yml -f commit=<commit>

On another branch than main, somebody has to start CI first: `gh workflow run ci.yml --ref <branch>`.
"Download" then tries what was published as its user would, also over an older package.

It takes the options of QLC+ 4, such as `--operate`, `--kiosk` and `--fullscreen`; `--help` lists them. On Windows
only a debug build can show that list.

`--web` lets browsers operate the show on port 9999, also without a window with `--nogui`. Everybody in the network can
then do everything; `--web-auth` asks for a password once there is a user with level 100. Users are added on
the Configuration page of a browser, and a file from QLC+ works with `--web-auth-file`.

It starts the engine, which plays the show, or joins the one that runs already. The engine also works
alone:

    target/debug/qlcrs-engine <QLC+ folder> <project.qxw> [function ID]...

After a crash or a restart, the first project that is opened goes on where it was, if it is the same one
and the engine ran within the last 30 minutes. Opened a second time, it starts from the beginning.

Edits that were not saved come back when their project is opened after a crash or a restart, however long ago
that was. The project file itself only changes when the show is saved. If QLC+ saved it last, that version stays beside
it as `… before QLCrs.qxw`. Opening a project while the engine runs,
also the same one again, drops the edits of the show that was open. A new show that was never saved is there
again when the engine starts without a project, except within half an hour after another project was running. It stays
kept until it is saved or replaced by another new one.

It keeps playing without a client. Clients such as the user interface connect to it through
`crates/api`.

`qlcrs-mcp` lets an agent look at the open show and edit it, over the
[Model Context Protocol](https://modelcontextprotocol.io). The program of the agent starts it and talks to it over
standard input and output, while QLCrs is running on the same computer. Most of them take it like this:

    { "mcpServers": { "qlcrs": { "command": "<full path>/target/debug/qlcrs-mcp" } } }

What the agent adds is there at once, and what changes something of the user usually waits until they accept it. Each
task of the agent can be undone as a whole.

Every kind of device has its own adapter program, which the engine restarts when it fails.
Scripts run in programs of their own, too, so that they cannot end the engine: one for each script of QLC+ 5, and a
few that the patterns of matrices share.

On Linux, a USB device often needs a udev rule before a program may use it. Those of QLC+ are enough, except for
a Velleman K8062, which QLC+ only knows on Windows. It needs this line in `/etc/udev/rules.d/z65-velleman.rules`:

    KERNEL=="hidraw*", SUBSYSTEM=="hidraw", ATTRS{idVendor}=="10cf", ATTRS{idProduct}=="8062", MODE="0666"

QLC+ decides what is correct: [tools/reference](tools/reference/README.md) compares the DMX output of
both programs on public projects.

[stories](stories/README.md) lists everything a user can do with QLC+. `cargo test -p qlcrs-stories` shows how much
of it works here.
