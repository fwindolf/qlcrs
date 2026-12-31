//! Plays functions of a QLC+ project on the devices of the project, without a user interface.

use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};
use std::{env, fs};

use qlcrs_core::{FunctionId, LiveAction};
use qlcrs_engine::{Engine, installed_adapter};
use qlcrs_qlc::{Library, read_project};

const TICK: Duration = Duration::from_millis(20);
const USAGE: &str = "usage: qlcrs-engine <QLC+ resources> <project.qxw> [function ID]...";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args_os().skip(1);
    let (Some(resources), Some(project)) = (args.next(), args.next().map(PathBuf::from)) else {
        return Err(USAGE.into());
    };
    let functions = args
        .map(|id| id.to_str().and_then(|id| id.parse().ok()).map(FunctionId).ok_or(USAGE))
        .collect::<Result<Vec<_>, _>>()?;

    let (library, failed) = Library::read_folder(resources.as_ref())?;
    for (path, error) in failed {
        eprintln!("cannot read {}: {error}", path.display());
    }
    let import = read_project(&String::from_utf8_lossy(&fs::read(&project)?), &library)?;
    for skipped in &import.skipped {
        eprintln!("not supported yet: {skipped:?}");
    }

    let mut engine = Engine::new(import.show, installed_adapter);
    for id in functions {
        engine.act(LiveAction::Start(id));
    }
    let mut last = Instant::now();
    let mut next = last;
    loop {
        // The show follows the clock, even if a tick comes late.
        let now = Instant::now();
        let elapsed = Duration::from_millis((now - last).as_millis() as u64);
        last += elapsed;
        engine.tick(elapsed);
        for event in engine.events() {
            println!("{event:?}");
        }
        next = (next + TICK).max(now);
        thread::sleep(next.saturating_duration_since(Instant::now()));
    }
}
