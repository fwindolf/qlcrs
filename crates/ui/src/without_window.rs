//! Plays a show on a computer without a screen, for browsers and controllers.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use qlcrs_api::{Client, ENDED, FromEngine, Mirror, Request, WEB_CLIENTS};
use qlcrs_core::LiveAction;
use qlcrs_language::tr;

use crate::arguments::Options;
use crate::launch::{Connected, Launch, LaunchError};
use crate::session::Operate;

/// How often it looks whether it has to stop.
const LOOK: Duration = Duration::from_millis(200);
/// An engine that ends again and again must not keep the computer busy.
const BEFORE_RESTART: Duration = Duration::from_secs(1);

/// Until the engine is ended in a window that has joined, or `stops` becomes true.
pub fn run(options: Options, stops: &AtomicBool) -> Result<(), String> {
    let Options { launch, project, operate, web, notice, .. } = options;
    if let Some(notice) = notice {
        eprintln!("{notice}");
    }
    let mut engine = Engine::join(&launch)?;
    let operates = operate != Operate::AsItIs;
    let started = match project {
        Some(project) => engine.ask(Request::Open(project)),
        None => Ok(()),
    };
    let started = started.and_then(|()| engine.operate(operates)).and_then(|()| match web {
        Some(page) => launch
            .open_to_browsers(&page, |reason| eprintln!("{reason}"))
            .map_err(|error| tr!("The web page could not be started: {error}", error)),
        None => Ok(()),
    });
    if started.is_err() {
        if !engine.was_running {
            // There is no window where somebody could end it.
            engine.end()?;
        }
        return started;
    }
    println!("Ctrl+C ends the show.");
    loop {
        match engine.wait(stops) {
            End::Ended => return Ok(()),
            End::Stopped => return engine.end(),
            End::Lost => {}
        }
        // After a crash the show goes on where it was, as it does with a window.
        eprintln!("The connection to the engine is lost. It is started again if it has ended.");
        thread::sleep(BEFORE_RESTART);
        let project = engine.mirror.now.project.take();
        engine = Engine::join(&launch)?;
        if let Some(project) = project {
            engine.ask(Request::OpenAgain(project))?;
        }
        engine.operate(operates)?;
    }
}

enum End {
    Ended,
    Stopped,
    Lost,
}

struct Engine {
    client: Client,
    messages: Receiver<FromEngine>,
    mirror: Mirror,
    was_running: bool,
}

impl Engine {
    fn join(launch: &Launch) -> Result<Self, String> {
        let connected = launch.connect().map_err(|error| match error {
            LaunchError::NoResources => {
                "The fixtures of QLC+ are missing. Say where it is with --resources.".into()
            }
            LaunchError::Failed(reason) => reason,
        })?;
        let Connected { client, snapshot, messages, was_running } = connected;
        Ok(Self { client, messages, mirror: Mirror::new(snapshot), was_running })
    }

    /// Waits for the answer.
    fn ask(&mut self, request: Request) -> Result<(), String> {
        let question = self.client.ask(request).map_err(|error| error.to_string())?;
        loop {
            match self.messages.recv().map_err(|_| tr!("The engine does not answer."))? {
                FromEngine::Answer { id, result } if id == question => return result.map(|_| ()),
                FromEngine::Refused(reason) => return Err(reason),
                message => self.hear(message),
            }
        }
    }

    fn operate(&mut self, operates: bool) -> Result<(), String> {
        match operates && !self.mirror.now.live.operating {
            true => self.ask(Request::Act(LiveAction::Operate(true))),
            false => Ok(()),
        }
    }

    fn hear(&mut self, message: FromEngine) {
        if let FromEngine::Event(event) = message {
            // Only the project, the mode and the clients matter here, which come as a whole.
            _ = self.mirror.take(event);
        }
    }

    fn wait(&mut self, stops: &AtomicBool) -> End {
        while !stops.load(Ordering::Relaxed) {
            match self.messages.recv_timeout(LOOK) {
                Ok(FromEngine::Refused(reason)) if reason == ENDED => return End::Ended,
                // It was too slow for the engine, which plays on.
                Ok(FromEngine::Refused(_)) => return End::Lost,
                Ok(message) => self.hear(message),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return End::Lost,
            }
        }
        End::Stopped
    }

    /// Somebody at a window who has joined keeps the show.
    fn end(&mut self) -> Result<(), String> {
        let own = self.client.id();
        let others = self.mirror.clients.iter().filter(|(id, _)| **id != own);
        let mut others = others.filter(|(_, other)| !WEB_CLIENTS.contains(&other.name.as_str()));
        match others.next() {
            Some(_) => Ok(()),
            None => self.ask(Request::Shutdown),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use qlcrs_api::Right;
    use qlcrs_core::FunctionId;

    use super::*;
    use crate::arguments;
    use crate::testing::{end_engines, project, start_engine};

    /// Of the test project.
    const SCENE: FunctionId = FunctionId(3);

    #[test]
    fn a_project_that_cannot_be_opened_leaves_a_running_show_alone() {
        let socket = format!("qlcrs-ui-missing-project-{}", std::process::id());
        start_engine(&socket, |_| None);
        let connect = |name| Client::connect(&socket, name, Right::ALL.into()).unwrap();
        let (mut browser, _, messages) = connect(WEB_CLIENTS[0]);
        let mut ask = |request| {
            let asked = browser.ask(request).unwrap();
            messages.iter().find_map(|message| match message {
                FromEngine::Answer { id, result } if id == asked => Some(result),
                _ => None,
            })
        };
        ask(Request::Open(project())).unwrap().unwrap();
        ask(Request::Act(LiveAction::Start(SCENE))).unwrap().unwrap();

        let missing = OsString::from("/missing/show.qxw");
        let line = ["--nogui".into(), "--socket".into(), socket.clone().into(), missing];
        let options = arguments::parse(line).unwrap();
        run(options, &AtomicBool::new(false)).unwrap_err();

        assert!(ask(Request::StageValues).is_some(), "the engine has ended");
        let (_client, now, _messages) = connect("After");
        assert!(now.live.active.contains(&SCENE));
        end_engines();
    }
}
