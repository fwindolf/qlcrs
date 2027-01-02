//! One browser with an open web socket. It is a client of the engine with the rights of its user, so the engine
//! decides what it may do.

use std::collections::VecDeque;
use std::io;
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use qlcrs_api::{Answer, Client, Event, FromEngine, LibraryItem, Mirror, Proposal, Request};
use qlcrs_core::{
    ClockAction, CueAction, DeskAction, FIRST_MATRIX_CONTROL, FunctionId, FunctionKind, LiveAction,
    MatrixAction, PatternRef, SideFader, SimpleDeskAction, UNIVERSE_SIZE, WidgetId, WidgetKind,
    WidgetState,
};
use tungstenite::{Message, WebSocket};

use crate::command::{ChannelRange, Command, Question, WidgetCommand};
use crate::server::Shared;
use crate::users::{Level, Users};
use crate::{BROWSER, page, told};

/// How long the browser waits at most for news from the engine, and the engine for commands.
const TURN: Duration = Duration::from_millis(10);
const BETWEEN_PINGS: Duration = Duration::from_secs(1);
/// Every browser answers a ping. One that is silent for so long has left the network, maybe while it holds a flash.
const LONGEST_SILENCE: Duration = Duration::from_secs(4);
/// A browser that asks faster than the engine answers is not answered.
const MOST_QUESTIONS: usize = 64;
const BETWEEN_SHOWS: Duration = Duration::from_millis(250);
/// The channels that the page of QLC+ shows at once.
const DESK_PAGE: u16 = 32;

mod settings;

pub struct Talk<'a> {
    shared: &'a Shared,
    browser: WebSocket<TcpStream>,
    level: Level,
    client: Client,
    mirror: Mirror,
    messages: Receiver<FromEngine>,
    /// What waits for an answer, by the ID of the request.
    questions: VecDeque<(u64, Asked)>,
    /// What was started or stopped here and is not in the mirror yet, by the ID of the request.
    switched: VecDeque<(u64, FunctionId, bool)>,
    /// `None` for pages that are not ours.
    follows: Option<Follow>,
    settings: Option<Follow>,
    /// The names of those in the library.
    profiles: Vec<String>,
    setups: settings::Setups,
    login: Login,
    heard: Instant,
    pinged: Instant,
}

/// How the browser came in, to notice when it would not come in like that any more.
pub struct Login {
    /// What it sent as `Authorization`.
    pub header: Option<String>,
    pub level: Level,
    /// How many changes of the users are known.
    pub changes: usize,
}

enum Asked {
    /// The values that are on stage.
    Channels(ChannelRange),
    Library,
    /// For this universe.
    Profile(u16),
}

/// Our own page draws the whole console again after each change of the show.
struct Follow {
    is_outdated: bool,
    told: Instant,
}

impl Follow {
    fn start() -> Self {
        Self { is_outdated: false, told: Instant::now() }
    }

    /// Whether it has to be told again. While somebody drags a widget in the window, the show changes all the
    /// time.
    fn is_due(&mut self) -> bool {
        let is_due = self.is_outdated && self.told.elapsed() >= BETWEEN_SHOWS;
        if is_due {
            *self = Self::start();
        }
        is_due
    }
}

impl<'a> Talk<'a> {
    pub fn start(
        shared: &'a Shared,
        browser: WebSocket<TcpStream>,
        level: Level,
        login: Login,
    ) -> io::Result<Self> {
        browser.get_ref().set_read_timeout(Some(TURN))?;
        browser.get_ref().set_write_timeout(Some(LONGEST_SILENCE))?;
        let (client, now, messages) = Client::connect(&shared.socket, BROWSER, level.rights())?;
        let mirror = Mirror::new(now);
        Ok(Self {
            shared,
            browser,
            level,
            client,
            mirror,
            messages,
            questions: VecDeque::new(),
            switched: VecDeque::new(),
            follows: None,
            settings: None,
            profiles: Vec::new(),
            setups: settings::Setups::default(),
            login,
            heard: Instant::now(),
            pinged: Instant::now(),
        })
    }

    /// Until one of both sides is gone. The page then connects again.
    pub fn go_on(mut self) -> io::Result<()> {
        loop {
            let read = self.browser.read();
            if read.is_ok() {
                self.heard = Instant::now();
            } else if self.heard.elapsed() > LONGEST_SILENCE {
                return Err(io::ErrorKind::TimedOut.into());
            }
            if !self.may_stay() {
                // The page connects again, with what its user may do now.
                return Ok(());
            }
            match read {
                Ok(Message::Text(text)) => {
                    if let Some(command) = Command::parse(&text) {
                        self.obey(command)?;
                    }
                }
                Ok(Message::Close(_)) => return Ok(()),
                Ok(_) => {}
                Err(tungstenite::Error::Io(error)) if is_pause(&error) => {}
                Err(error) => return Err(failed(error)),
            }
            loop {
                match self.messages.try_recv() {
                    Ok(message) => self.hear(message)?,
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return Ok(()),
                }
            }
            self.go_on_setting_up()?;
            self.tell_show()?;
            self.ping()?;
            match self.browser.flush() {
                Err(tungstenite::Error::Io(error)) if is_pause(&error) => {}
                result => result.map_err(failed)?,
            }
        }
    }

    fn may_stay(&mut self) -> bool {
        let changes = self.shared.user_changes.load(Ordering::Relaxed);
        if changes == self.login.changes {
            return true;
        }
        self.login.changes = changes;
        self.outdate_settings();
        let Some(users) = &self.shared.users else { return true };
        let users = users.lock().unwrap_or_else(PoisonError::into_inner);
        users.level(self.login.header.as_deref()) == Some(self.login.level)
    }

    fn ping(&mut self) -> io::Result<()> {
        if self.pinged.elapsed() < BETWEEN_PINGS {
            return Ok(());
        }
        self.pinged = Instant::now();
        self.browser.write(Message::Ping(Default::default())).map_err(failed)?;
        // A page is not told of pings, but ours has to notice as well that the connection is gone.
        match self.follows.is_some() || self.settings.is_some() {
            true => self.say("QLCRS|ALIVE".into()),
            false => Ok(()),
        }
    }

    fn say(&mut self, text: String) -> io::Result<()> {
        self.browser.write(Message::text(text)).map_err(failed)
    }

    /// The pages of QLC+ show this in a box.
    fn alert(&mut self, text: &str) -> io::Result<()> {
        self.say(format!("ALERT|{text}"))
    }

    fn hear(&mut self, message: FromEngine) -> io::Result<()> {
        match message {
            FromEngine::Event(event) => {
                let show = self.mirror.now.show.clone();
                let drawn = self.drawn_besides_show();
                let is_about_devices = matches!(event, Event::Devices(_));
                let is_opened = matches!(event, Event::Opened(_));
                let said = match &event {
                    Event::Live(live) => told::live(&show, &self.mirror.now.live, live),
                    Event::Desk(changes) => told::desk(&show, &self.mirror.now.desk, changes),
                    _ => Vec::new(),
                };
                self.mirror.take(event).map_err(|_| io::ErrorKind::InvalidData)?;
                let is_same =
                    Arc::ptr_eq(&show, &self.mirror.now.show) && drawn == self.drawn_besides_show();
                if let Some(follow) = &mut self.follows {
                    follow.is_outdated |= !is_same;
                }
                if let Some(follow) = &mut self.settings {
                    follow.is_outdated |= !is_same || is_about_devices;
                }
                if is_opened {
                    self.forget_setups()?;
                }
                said.into_iter().try_for_each(|text| self.say(text))
            }
            FromEngine::Answer { id, result } => {
                self.setups.answer.take_if(|answer| *answer == id);
                self.switched.retain(|(request, ..)| *request != id);
                let question = self.questions.iter().position(|(question, _)| *question == id);
                let question = question.and_then(|at| self.questions.remove(at));
                match (question, result) {
                    (Some((_, Asked::Channels(range))), Ok(Answer::StageValues(values))) => {
                        self.say(told::channels(range, &self.mirror.now, &values))
                    }
                    (Some((_, Asked::Library)), Ok(Answer::Library(library))) => {
                        self.profiles = library.profiles.iter().map(|it| it.name.clone()).collect();
                        self.outdate_settings();
                        Ok(())
                    }
                    (
                        Some((_, Asked::Profile(universe))),
                        Ok(Answer::LibraryItem(LibraryItem::Profile { profile, layout })),
                    ) => {
                        let name = profile.name().to_owned();
                        let put = LibraryItem::put_profile(profile, layout);
                        self.use_profile(universe, Some(name), put)
                    }
                    (_, Ok(_)) => Ok(()),
                    (_, Err(error)) => self.alert(&error),
                }
            }
            FromEngine::Refused(reason) => Err(io::Error::other(reason)),
            FromEngine::Welcome { .. } => Ok(()),
        }
    }

    /// The project, and which page of a console from QLC+ 5 is open.
    fn drawn_besides_show(&self) -> (Option<PathBuf>, Vec<WidgetId>) {
        let now = &self.mirror.now;
        let open = now.desk.iter().filter_map(|(id, state)| match state {
            WidgetState::Frame { open: true, .. } => Some(*id),
            _ => None,
        });
        (now.project.clone(), open.collect())
    }

    fn tell_show(&mut self) -> io::Result<()> {
        if self.follows.as_mut().is_some_and(Follow::is_due) {
            self.say(page::show(&self.mirror.now, self.level))?;
        }
        if self.settings.as_mut().is_some_and(Follow::is_due) {
            self.tell_settings()?;
        }
        Ok(())
    }

    fn obey(&mut self, command: Command) -> io::Result<()> {
        let now = &self.mirror.now;
        match command {
            Command::FollowShow if self.level < Level::Console => {
                self.alert("This user may not use the console.")
            }
            Command::FollowShow => {
                self.follows = Some(Follow::start());
                self.say(page::show(now, self.level))
            }
            Command::FollowSettings | Command::Setup(_) if self.level < Level::Everything => {
                self.alert("This user may not change the settings.")
            }
            Command::FollowSettings => {
                if self.settings.is_none() {
                    self.watch_devices()?;
                    let id = self.client.ask(Request::Library)?;
                    self.questions.push_back((id, Asked::Library));
                }
                self.settings = Some(Follow::start());
                self.tell_settings()
            }
            Command::Setup(command) => self.plan(command),
            Command::SwitchMode => self.act(LiveAction::Operate(!now.live.operating)),
            Command::GrandMaster(value) => self.act(LiveAction::GrandMaster(value)),
            Command::SetFunction(id, runs) => {
                let last = self.switched.iter().rev().find(|(_, other, _)| *other == id);
                let runs_now = last.map_or(now.live.active.contains(&id), |(_, _, runs)| *runs);
                if now.show.functions.contains_key(&id) && runs_now != runs {
                    let action = if runs { LiveAction::Start(id) } else { LiveAction::Stop(id) };
                    let request = self.client.ask(Request::Act(action))?;
                    self.switched.push_back((request, id, runs));
                }
                Ok(())
            }
            Command::SetChannel(channel, value) => {
                match channel.universe() < u32::from(now.show.universe_range().end) {
                    true => self.desk(SimpleDeskAction::Set([(channel, value)].into())),
                    false => Ok(()),
                }
            }
            Command::ResetChannel(channel) => {
                self.desk(SimpleDeskAction::Reset(channel))?;
                let size = UNIVERSE_SIZE as u32;
                let first = (channel.0 % size) as u16 / DESK_PAGE * DESK_PAGE;
                // Numbers that are too high belong to no universe.
                match u16::try_from(channel.universe()) {
                    Ok(universe) => {
                        self.tell_channels(ChannelRange { universe, first, count: DESK_PAGE })
                    }
                    Err(_) => Ok(()),
                }
            }
            Command::ResetUniverse(universe) => {
                self.desk(SimpleDeskAction::ResetUniverse(universe))?;
                self.tell_channels(ChannelRange { universe, first: 0, count: DESK_PAGE })
            }
            Command::Question(Question::Channels(range)) => self.tell_channels(range),
            Command::Question(question) => {
                if self.level < Level::Console {
                    return Ok(());
                }
                let was_loaded = question == Question::IsProjectLoaded
                    && self.shared.was_loaded.swap(false, Ordering::Relaxed);
                match told::answer(&question, now, was_loaded) {
                    Some(answer) => self.say(answer),
                    None => Ok(()),
                }
            }
            Command::Widget(id, command) => self.use_widget(id, command),
            Command::Note { function, cue, since, note } => {
                self.write_note(function, cue, since, note)
            }
            Command::AddUser { name, password, level } => {
                self.change_users(|users| users.add(&name, &password, level))
            }
            Command::RemoveUser(name) => self.change_users(|users| users.remove(&name)),
            Command::SetUserLevel(name, level) => {
                self.change_users(|users| users.set_level(&name, level))
            }
        }
    }

    fn tell_channels(&mut self, range: ChannelRange) -> io::Result<()> {
        if self.level < Level::Desk || self.questions.len() >= MOST_QUESTIONS {
            return Ok(());
        }
        let id = self.client.ask(Request::StageValues)?;
        self.questions.push_back((id, Asked::Channels(range)));
        Ok(())
    }

    /// Only what is saved counts after a restart, so a failure is told.
    fn change_users(
        &mut self,
        change: impl FnOnce(&mut Users) -> Result<(), String>,
    ) -> io::Result<()> {
        let shared = self.shared;
        let Some(users) = shared.users.as_ref() else { return Ok(()) };
        if self.level < Level::Everything {
            return self.alert("This user may not change users.");
        }
        let mut users: MutexGuard<Users> = users.lock().unwrap_or_else(PoisonError::into_inner);
        let result = change(&mut users);
        drop(users);
        shared.user_changes.fetch_add(1, Ordering::Relaxed);
        result.or_else(|error| self.alert(&error))
    }

    fn edit(&mut self, label: String, commands: Vec<qlcrs_core::Command>) -> io::Result<u64> {
        let number = self.mirror.now.number;
        self.client.ask(Request::Apply(Proposal { label, commands, blind: false, number }))
    }

    fn use_widget(&mut self, id: WidgetId, command: WidgetCommand) -> io::Result<()> {
        let now = &self.mirror.now;
        let Some(widget) = now.show.console.get(&id) else { return Ok(()) };
        let state = now.desk.get(&id);
        let cue = |action| DeskAction::Cue(id, action);
        let matrix = |action| DeskAction::Matrix(id, action);
        let control = |number: u32| {
            let at = number.checked_sub(FIRST_MATRIX_CONTROL)?;
            u16::try_from(at).ok()
        };
        let action = match (&widget.kind, command) {
            (WidgetKind::Button(_), WidgetCommand::Value(0)) => DeskAction::Release(id),
            (WidgetKind::Button(_), WidgetCommand::Value(_)) => DeskAction::Press(id),
            (WidgetKind::Slider(_), WidgetCommand::Value(value)) => DeskAction::Move(id, value),
            (WidgetKind::AudioTriggers(_), WidgetCommand::Value(value)) => {
                DeskAction::Enable(id, value > 0)
            }
            (WidgetKind::CueList(_), WidgetCommand::Play) => cue(CueAction::Play),
            (WidgetKind::CueList(_), WidgetCommand::Stop) => cue(CueAction::Stop),
            (WidgetKind::CueList(_), WidgetCommand::Next) => cue(CueAction::Next),
            (WidgetKind::CueList(_), WidgetCommand::Previous) => cue(CueAction::Previous),
            (WidgetKind::CueList(_), WidgetCommand::Cue(at)) => cue(CueAction::Cue(at)),
            (WidgetKind::CueList(list), WidgetCommand::SideFader(value)) => {
                let top = list.side_fader.top();
                match list.side_fader {
                    SideFader::None => return Ok(()),
                    SideFader::Crossfade | SideFader::Steps => cue(CueAction::Fade(value.min(top))),
                }
            }
            (WidgetKind::CueList(list), WidgetCommand::CueNote(at, note)) => {
                return match list.function {
                    Some(function) => self.write_note(function, at, now.number, note),
                    None => Ok(()),
                };
            }
            (WidgetKind::Frame(_), WidgetCommand::Enable(on)) => DeskAction::Enable(id, on),
            (
                WidgetKind::Frame(frame),
                turn @ (WidgetCommand::NextPage | WidgetCommand::PreviousPage),
            ) => {
                let (Some(pages), Some(&WidgetState::Frame { page, .. })) = (&frame.pages, state)
                else {
                    return Ok(());
                };
                let new = match turn {
                    WidgetCommand::NextPage => pages.after(page),
                    _ => pages.before(page),
                };
                let Some(new) = new else { return Ok(()) };
                DeskAction::Turn(id, new)
            }
            (WidgetKind::Clock(_), WidgetCommand::ToggleClock) => {
                DeskAction::Clock(id, ClockAction::Toggle)
            }
            (WidgetKind::Clock(_), WidgetCommand::ResetClock) => {
                DeskAction::Clock(id, ClockAction::Reset)
            }
            (WidgetKind::Matrix(_), WidgetCommand::MatrixFader(value)) => {
                DeskAction::Move(id, value)
            }
            (WidgetKind::Matrix(_), WidgetCommand::MatrixPattern(name)) => {
                let pattern = PatternRef::named(&name);
                if let PatternRef::Script(name) = &pattern
                    && !now.show.scripts.contains_key(name)
                {
                    return Ok(());
                }
                matrix(MatrixAction::Pattern(pattern))
            }
            (WidgetKind::Matrix(_), WidgetCommand::MatrixColour(index, colour)) => {
                matrix(MatrixAction::Colour(index, Some(colour)))
            }
            (WidgetKind::Matrix(_), WidgetCommand::MatrixKnob(number, value)) => {
                match control(number) {
                    Some(at) => matrix(MatrixAction::Turn(at, value)),
                    None => return Ok(()),
                }
            }
            (WidgetKind::Matrix(_), WidgetCommand::MatrixButton(number)) => match control(number) {
                Some(at) => matrix(MatrixAction::Press(at)),
                None => return Ok(()),
            },
            // No page of QLC+ sends that.
            _ => return Ok(()),
        };
        self.send(Request::Operate(action))
    }

    /// The note is a part of the show, so writing it is an edit. It is for the cue that was at this place in the
    /// show with the number `since`, and the engine refuses it if somebody else has changed the cues after that.
    fn write_note(
        &mut self,
        function: FunctionId,
        at: u32,
        since: u64,
        note: String,
    ) -> io::Result<()> {
        let now = &self.mirror.now;
        let Some(mut changed) = now.show.functions.get(&function).cloned() else { return Ok(()) };
        let step = match &mut changed.kind {
            FunctionKind::Chaser(chaser) => {
                chaser.steps.get_mut(at as usize).map(|step| &mut step.note)
            }
            FunctionKind::Sequence(sequence) => {
                sequence.steps.get_mut(at as usize).map(|step| &mut step.note)
            }
            _ => None,
        };
        let Some(step) = step else { return Ok(()) };
        *step = note;
        let label = format!("Write a note in {}", changed.name);
        let commands = vec![qlcrs_core::Command::PutFunction(function, changed)];
        self.send(Request::Apply(Proposal { label, commands, blind: false, number: since }))
    }

    fn act(&mut self, action: LiveAction) -> io::Result<()> {
        self.send(Request::Act(action))
    }

    fn desk(&mut self, action: SimpleDeskAction) -> io::Result<()> {
        self.send(Request::SimpleDesk(action))
    }

    fn send(&mut self, request: Request) -> io::Result<()> {
        self.client.ask(request).map(|_| ())
    }
}

/// Nothing was sent for a while.
fn is_pause(error: &io::Error) -> bool {
    matches!(error.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut)
}

fn failed(error: tungstenite::Error) -> io::Error {
    match error {
        tungstenite::Error::Io(error) => error,
        error => io::Error::other(error),
    }
}
