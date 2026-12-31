# QLCrs

Lighting control for DMX fixtures, written in Rust. QLCrs rebuilds the workflow of
[QLC+](https://github.com/mcallegari/qlcplus) with a new engine and a new desktop UI.

Status: early development, not ready for shows.

## Development

    cargo test

Linux needs the headers of ALSA for MIDI (`libasound2-dev` on Debian and Ubuntu).

Play functions of a project on its Art-Net and MIDI devices, with the resources folder of QLC+:

    cargo build --workspace
    target/debug/qlcrs-engine <QLC+ resources> <project.qxw> [function ID]...

The engine keeps playing without a client. Clients such as the user interface connect to it through
`crates/api`.

Every kind of device has its own adapter program, which the engine restarts when it fails.

QLC+ decides what is correct: [tools/reference](tools/reference/README.md) compares the DMX output of
both programs on public projects.
