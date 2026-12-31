//! What the user interface knows about the engine, and how it asks for changes.

use std::path::PathBuf;
use std::time::Duration;

use futures::StreamExt;
use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use gpui_kit::*;
use qlcrs_api::{Answer, Client, Event, FromEngine, Mirror, Request, Snapshot};
use qlcrs_core::{FunctionId, LiveAction};

use crate::launch::{Launch, LaunchError};

const RETRY: Duration = Duration::from_secs(2);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Connecting,
    Connected,
    /// The user has to choose the folder of QLC+.
    NoResources,
    /// It is tried again by itself.
    Lost(String),
}

pub struct Session {
    pub status: Status,
    pub mirror: Mirror,
    /// Something to tell the user, until it is dismissed.
    pub notice: Option<String>,
    /// What [`Self::notice`] said about the show that is open.
    told_recovery: Option<String>,
    /// What the project contains but QLCrs does not support yet, until it is dismissed.
    pub unsupported: Vec<String>,
    pub launch: Launch,
    client: Option<Client>,
    /// The ID of the request to open a project, while it is being read.
    opening: Option<u64>,
    /// That project was open before the engine was lost.
    opens_again: bool,
    /// Opened once there is an engine.
    open_next: Option<PathBuf>,
    /// Opened if the next engine has no project, because the last one ended.
    reopen: Option<PathBuf>,
    watching: bool,
    _connection: Task<()>,
}

type Messages = UnboundedReceiver<FromEngine>;

impl Session {
    pub fn new(launch: Launch, project: Option<PathBuf>, cx: &mut Context<Self>) -> Self {
        Self {
            status: Status::Connecting,
            mirror: Mirror::default(),
            notice: None,
            told_recovery: None,
            unsupported: Vec::new(),
            launch,
            client: None,
            opening: None,
            opens_again: false,
            open_next: project,
            reopen: None,
            watching: false,
            _connection: Self::keep_connected(cx),
        }
    }

    pub fn now(&self) -> &Snapshot {
        &self.mirror.now
    }

    pub fn is_opening(&self) -> bool {
        self.opening.is_some()
    }

    pub fn is_active(&self, id: FunctionId) -> bool {
        self.now().live.active.contains(&id)
    }

    /// An edit or action. Its effect arrives as an event, like that of any other client.
    pub fn ask(&mut self, request: Request, cx: &mut Context<Self>) -> Option<u64> {
        let asked = self.client.as_mut()?.ask(request);
        // A broken connection is noticed by the side that reads.
        asked.inspect_err(|error| self.tell(format!("The engine is gone: {error}"), cx)).ok()
    }

    pub fn act(&mut self, action: LiveAction, cx: &mut Context<Self>) {
        self.ask(Request::Act(action), cx);
    }

    pub fn toggle(&mut self, id: FunctionId, cx: &mut Context<Self>) {
        let action = match self.is_active(id) {
            true => LiveAction::Stop(id),
            false => LiveAction::Start(id),
        };
        self.act(action, cx);
    }

    pub fn open(&mut self, project: PathBuf, cx: &mut Context<Self>) {
        (self.opening, self.opens_again) = (self.ask(Request::Open(project), cx), false);
        cx.notify();
    }

    pub fn watch(&mut self, watching: bool, cx: &mut Context<Self>) {
        if self.watching != watching {
            self.watching = watching;
            self.ask(Request::WatchFrames(watching), cx);
        }
    }

    pub fn use_resources(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        self.launch.resources = Some(folder);
        self.status = Status::Connecting;
        self._connection = Self::keep_connected(cx);
        cx.notify();
    }

    pub fn dismiss_notice(&mut self, cx: &mut Context<Self>) {
        self.notice = None;
        cx.notify();
    }

    pub fn dismiss_unsupported(&mut self, cx: &mut Context<Self>) {
        self.unsupported.clear();
        cx.notify();
    }

    fn tell(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.notice = Some(text.into());
        cx.notify();
    }

    fn keep_connected(cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            // Ends when the session is dropped, or without the files of QLC+.
            loop {
                let Ok(launch) = this.update(cx, |this, _| this.launch.clone()) else { return };
                let connected = cx.background_spawn(async move { connect(&launch) }).await;
                let mut messages = match connected {
                    Ok((client, snapshot, messages)) => {
                        let joined =
                            this.update(cx, |this, cx| this.connected(client, snapshot, cx));
                        if joined.is_err() {
                            return;
                        }
                        messages
                    }
                    Err(error) => {
                        let retry = this.update(cx, |this, cx| this.not_connected(error, cx));
                        if !retry.unwrap_or(false) {
                            return;
                        }
                        cx.background_executor().timer(RETRY).await;
                        continue;
                    }
                };
                let mut reason = None;
                while let Some(first) = messages.next().await {
                    // Takes everything that is there before the window is drawn again.
                    let mut batch = vec![first];
                    while let Ok(message) = messages.try_recv() {
                        batch.push(message);
                    }
                    match this.update(cx, |this, cx| this.take(batch, cx)) {
                        Ok(Ok(())) => {}
                        Ok(Err(why)) => {
                            reason = Some(why);
                            break;
                        }
                        Err(_) => return,
                    }
                }
                let lost = this.update(cx, |this, cx| this.lost(reason, cx));
                if lost.is_err() {
                    return;
                }
                cx.background_executor().timer(RETRY).await;
            }
        })
    }

    fn connected(&mut self, client: Client, snapshot: Snapshot, cx: &mut Context<Self>) {
        self.status = Status::Connected;
        self.mirror = Mirror::new(snapshot);
        self.tell_recovery();
        self.client = Some(client);
        if self.watching {
            self.ask(Request::WatchFrames(true), cx);
        }
        let current = self.now().project.clone();
        let reopen = self.reopen.take().filter(|_| current.is_none());
        let next = self.open_next.take().filter(|project| current.as_ref() != Some(project));
        if let Some(project) = next {
            self.open(project, cx);
        } else if let Some(project) = reopen {
            (self.opening, self.opens_again) = (self.ask(Request::OpenAgain(project), cx), true);
        }
        cx.notify();
    }

    /// Whether to try again.
    fn not_connected(&mut self, error: LaunchError, cx: &mut Context<Self>) -> bool {
        cx.notify();
        match error {
            LaunchError::NoResources => {
                self.status = Status::NoResources;
                false
            }
            LaunchError::Failed(reason) => {
                self.status = Status::Lost(reason);
                true
            }
        }
    }

    /// Every window tells it, whoever opened the show. Any other notice stays until somebody read
    /// it.
    fn tell_recovery(&mut self) {
        let recovery = &self.now().recovery;
        let back = "The engine ended before the show was saved. Your edits are back.";
        let now = recovery.problem.clone().or_else(|| recovery.has_unsaved.then(|| back.into()));
        let before = std::mem::replace(&mut self.told_recovery, now.clone());
        if now.is_some() || self.notice == before {
            self.notice = now;
        }
    }

    fn lost(&mut self, reason: Option<String>, cx: &mut Context<Self>) {
        let reason = reason.unwrap_or_else(|| "The engine ended unexpectedly.".into());
        self.status = Status::Lost(reason);
        self.client = None;
        self.opening = None;
        self.reopen = self.now().project.clone();
        self.mirror.now.live.active.clear();
        self.mirror.frames.clear();
        cx.notify();
    }

    /// Fails with the reason if the connection cannot go on.
    fn take(&mut self, messages: Vec<FromEngine>, cx: &mut Context<Self>) -> Result<(), String> {
        cx.notify();
        for message in messages {
            match message {
                FromEngine::Event(event) => {
                    let is_opened = matches!(event, Event::Opened(_));
                    let taken = self.mirror.take(event);
                    taken.map_err(|_| "This window missed a change of the show.")?;
                    if is_opened {
                        self.tell_recovery();
                    }
                }
                FromEngine::Answer { id, result } => self.answered(id, result, cx),
                FromEngine::Welcome(_) => {}
                FromEngine::Refused(reason) => return Err(reason),
            }
        }
        Ok(())
    }

    fn answered(&mut self, id: u64, result: Result<Answer, String>, cx: &mut Context<Self>) {
        let opened = self.opening == Some(id);
        if opened {
            self.opening = None;
        }
        match result {
            Ok(Answer::Opened { skipped }) if opened => {
                // After a lost engine, the user has seen them already.
                if !self.opens_again {
                    self.unsupported = skipped;
                }
            }
            Ok(_) => {}
            Err(error) => self.tell(error, cx),
        }
    }
}

/// Like [`Launch::connect`], but the messages can be awaited.
fn connect(launch: &Launch) -> Result<(Client, Snapshot, Messages), LaunchError> {
    let (client, snapshot, messages) = launch.connect()?;
    let (forward, awaited) = unbounded();
    std::thread::spawn(move || {
        messages.into_iter().try_for_each(|message| forward.unbounded_send(message))
    });
    Ok((client, snapshot, awaited))
}

#[cfg(test)]
mod tests {
    use gpui_kit::{AppContext, TestAppContext};
    use qlcrs_api::{Change, Event, FromEngine, HistoryState, Recovery, Snapshot};

    use super::Session;
    use crate::launch::Launch;

    fn opened(has_unsaved: bool) -> FromEngine {
        let recovery = Recovery { has_unsaved, problem: None };
        FromEngine::Event(Event::Opened(Box::new(Snapshot { recovery, ..Snapshot::default() })))
    }

    #[gpui_kit::test]
    fn a_notice_about_a_show_goes_away_with_it(cx: &mut TestAppContext) {
        // Without an engine, and without the files to start one.
        let launch = Launch { socket: "qlcrs-ui-no-engine".into(), resources: None };
        let session = cx.new(|cx| Session::new(launch, None, cx));
        session.update(cx, |session, cx| {
            session.take(vec![opened(true)], cx).unwrap();
            assert!(session.notice.is_some());
            // An edit does not make the notice wrong yet.
            let history = HistoryState::default();
            let change = Change { number: 1, commands: Vec::new(), history };
            session.take(vec![FromEngine::Event(Event::Changed(change))], cx).unwrap();
            assert!(session.notice.is_some());
            session.take(vec![opened(false)], cx).unwrap();
            assert_eq!(session.notice, None);

            session.tell("The disk is full.", cx);
            session.take(vec![opened(false)], cx).unwrap();
            assert_eq!(session.notice.as_deref(), Some("The disk is full."));
        });
    }
}
