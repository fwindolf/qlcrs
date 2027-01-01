//! An adapter for tests. Each patch names a file in its settings, and the device is there as long as the
//! file is. The test writes into it what the device sends, one `channel value` per line. What the
//! device gets is in files beside it: `opened`, `frame` and `light`. How many lines it has sent and the
//! address of its fixture are there, too, because a slow computer can make the engine restart this.

use std::collections::BTreeMap;
use std::fs;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use qlcrs_core::{Node, RdmAnswer, RdmQuestion, Role, Uid};
use qlcrs_device::{Driver, LineId, LineState, Replies, Reply, Request, serve};

struct Line {
    file: PathBuf,
    is_there: bool,
}

#[derive(Default)]
struct Devices {
    lines: BTreeMap<LineId, Line>,
}

fn write(file: &Path, kind: &str, content: &str) {
    let new = file.with_extension("new");
    fs::write(&new, content).unwrap();
    // So that nobody reads half of it.
    let file = file.with_extension(kind);
    let until = Instant::now() + Duration::from_secs(5);
    // Windows refuses it while the test reads the old one.
    while let Err(error) = fs::rename(&new, &file) {
        assert!(Instant::now() < until, "{}: {error}", file.display());
        thread::sleep(Duration::from_millis(1));
    }
}

impl Driver for Devices {
    const INTERVAL: Duration = Duration::from_millis(5);
    const HAS_RDM: bool = true;

    fn handle(&mut self, request: Request, replies: &Replies) {
        match request {
            Request::Open { line, role, patch, init, .. } => {
                // The devices of the test project are never there.
                let Some(file) = patch.options.get("file").map(PathBuf::from) else {
                    return replies.line(line, LineState::Missing);
                };
                write(&file, "opened", &format!("{:?} {init:?}", patch.options));
                self.lines.insert(line, Line { file, is_there: false });
                replies.line(line, LineState::Missing);
                if role == Role::Output {
                    let (address, name) = (Ipv4Addr::LOCALHOST, "Node".into());
                    replies.send(Reply::Nodes(vec![Node {
                        address,
                        name,
                        description: String::new(),
                        universes: vec![0],
                        is_silent: false,
                        broadcast: None,
                    }]));
                }
            }
            Request::Close { line } => _ = self.lines.remove(&line),
            Request::Frame { line, frame } => {
                if let Some(line) = self.lines.get(&line).filter(|line| line.is_there) {
                    write(&line.file, "frame", &format!("{:?}", &frame.values[..3]));
                }
            }
            Request::Light { line, channel, light } => {
                if let Some(line) = self.lines.get(&line) {
                    let light = format!("{channel} {} {}", light.value, light.variant);
                    write(&line.file, "light", &light);
                }
            }
            Request::Rdm { number, line, question } => {
                let file = &self.lines[&line].file;
                let answer = match question {
                    RdmQuestion::Find => RdmAnswer::Found(vec![Uid(0x1234_0000_0001)]),
                    RdmQuestion::Ask { data, is_write: true, .. } => {
                        write(file, "address", &format!("{} {}", data[0], data[1]));
                        RdmAnswer::Data(Vec::new())
                    }
                    RdmQuestion::Ask { .. } => {
                        let text = fs::read_to_string(file.with_extension("address"));
                        let text = text.unwrap_or_else(|_| "0 1".into());
                        RdmAnswer::Data(text.split(' ').map(|it| it.parse().unwrap()).collect())
                    }
                };
                replies.send(Reply::Rdm { number, result: Ok(answer) });
            }
            _ => {}
        }
    }

    fn idle(&mut self, replies: &Replies) {
        for (&id, line) in &mut self.lines {
            let Ok(text) = fs::read_to_string(&line.file) else {
                if std::mem::take(&mut line.is_there) {
                    let _ = fs::remove_file(line.file.with_extension("sent"));
                    replies.line(id, LineState::Missing);
                }
                continue;
            };
            if !std::mem::replace(&mut line.is_there, true) {
                replies.line(id, LineState::Connected);
            }
            let sent = fs::read_to_string(line.file.with_extension("sent"));
            let sent = sent.map_or(0, |sent| sent.parse().unwrap());
            for (number, control) in (1..).zip(text.lines()).skip(sent) {
                write(&line.file, "sent", &number.to_string());
                let (channel, value) = control.split_once(' ').unwrap();
                let (channel, value) = (channel.parse().unwrap(), value.parse().unwrap());
                replies.send(Reply::Input { line: id, channel, value });
            }
        }
    }
}

fn main() {
    serve(Devices::default());
}
