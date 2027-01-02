//! A browser that changes what the computer is connected with.

use std::collections::VecDeque;
use std::io;
use std::sync::PoisonError;
use std::time::{Duration, Instant};

use qlcrs_api::{LibraryKey, Request, Snapshot};

use super::{Asked, Talk};
use crate::command::SetupCommand;
use crate::setup::{self, Found};

/// Some devices only tell after a while that they are there.
const LONGEST_SEARCH: Duration = Duration::from_secs(5);
const MOST_SETUPS: usize = 64;

#[derive(Default)]
pub(super) struct Setups {
    waiting: VecDeque<SetupCommand>,
    /// What the engine has not answered yet. What it changed is told before its answer.
    pub(super) answer: Option<u64>,
    /// Since when the engine tells of all devices.
    watched: Option<Instant>,
}

impl Talk<'_> {
    pub(super) fn outdate_settings(&mut self) {
        if let Some(follow) = &mut self.settings {
            follow.is_outdated = true;
        }
    }

    pub(super) fn tell_settings(&mut self) -> io::Result<()> {
        let users = self.shared.users.as_ref();
        let users = users.map(|users| users.lock().unwrap_or_else(PoisonError::into_inner));
        let text = setup::settings(&self.mirror.now, &self.profiles, users.as_deref());
        drop(users);
        self.say(text)
    }

    pub(super) fn plan(&mut self, command: SetupCommand) -> io::Result<()> {
        if self.setups.waiting.len() >= MOST_SETUPS {
            return self.alert("These are too many settings at once.");
        }
        self.setups.waiting.push_back(command);
        Ok(())
    }

    /// One after the other, because each edit has the whole universe with what the one before changed.
    pub(super) fn go_on_setting_up(&mut self) -> io::Result<()> {
        if self.setups.answer.is_some() {
            return Ok(());
        }
        let Some(command) = self.setups.waiting.pop_front() else {
            return match self.settings {
                None if self.setups.watched.take().is_some() => {
                    self.send(Request::WatchDevices(false))
                }
                _ => Ok(()),
            };
        };
        if self.set_up(&command)? {
            return Ok(());
        }
        // The list of a kind of device is only complete while somebody watches it.
        self.watch_devices()?;
        if self.setups.watched.is_some_and(|since| since.elapsed() > LONGEST_SEARCH) {
            return self.alert("There is no such device.");
        }
        self.setups.waiting.push_front(command);
        Ok(())
    }

    pub(super) fn watch_devices(&mut self) -> io::Result<()> {
        if self.setups.watched.is_none() {
            self.setups.watched = Some(Instant::now());
            self.send(Request::WatchDevices(true))?;
        }
        Ok(())
    }

    /// What was meant for the show before must not change this one.
    pub(super) fn forget_setups(&mut self) -> io::Result<()> {
        self.questions.retain(|(_, asked)| !matches!(asked, Asked::Profile(_)));
        let is_late = self.setups.answer.take().is_some() || !self.setups.waiting.is_empty();
        self.setups.waiting.clear();
        match is_late {
            true => self.alert("Another project was opened before the settings were changed."),
            false => Ok(()),
        }
    }

    /// `false` if the device is not known yet.
    fn set_up(&mut self, command: &SetupCommand) -> io::Result<bool> {
        let Snapshot { show, devices, .. } = &self.mirror.now;
        let show = show.clone();
        match command {
            SetupCommand::Connect(universe, role, pick) => {
                match setup::connection(&show, devices, *universe, *role, pick) {
                    Found::Here(commands) => {
                        self.change(
                            format!("Devices of {}", show.universe_name(*universe)),
                            commands,
                        )?;
                    }
                    Found::NotYet => return Ok(false),
                    Found::Refused(why) => self.alert(&why)?,
                    Found::Nothing => {}
                }
            }
            SetupCommand::Sound(role, name) => {
                match setup::sound_devices(devices, *role, name.as_deref()) {
                    Some(devices) => {
                        let id = self.client.ask(Request::SetSoundDevices(devices))?;
                        self.setups.answer = Some(id);
                    }
                    None => return Ok(false),
                }
            }
            SetupCommand::Passthrough(universe, on) => {
                if let Some(commands) = setup::passthrough(&show, *universe, *on) {
                    self.change(
                        format!("Passthrough of {}", show.universe_name(*universe)),
                        commands,
                    )?;
                }
            }
            SetupCommand::Profile(universe, name) => match name {
                Some(name) if !show.profiles.contains_key(name) => {
                    let request = Request::LibraryItem(LibraryKey::Profile(name.clone()));
                    let id = self.client.ask(request)?;
                    self.questions.push_back((id, Asked::Profile(*universe)));
                    self.setups.answer = Some(id);
                }
                name => self.use_profile(*universe, name.clone(), Vec::new())?,
            },
        }
        Ok(true)
    }

    fn change(&mut self, label: String, commands: Vec<qlcrs_core::Command>) -> io::Result<()> {
        self.setups.answer = Some(self.edit(label, commands)?);
        Ok(())
    }

    /// As in QLC+, only an input has a profile.
    pub(super) fn use_profile(
        &mut self,
        universe: u16,
        name: Option<String>,
        put: Vec<qlcrs_core::Command>,
    ) -> io::Result<()> {
        let show = self.mirror.now.show.clone();
        let old = show.universes.get(&universe).filter(|old| old.input.is_some());
        if old.is_none_or(|old| old.profile == name) {
            return Ok(());
        }
        let label = format!("Profile of {}", show.universe_name(universe));
        let change = show.change_universe(universe, |universe| universe.profile = name);
        self.change(label, put.into_iter().chain(change).collect())
    }
}
