use std::collections::BTreeSet;

use qlcrs_api::{ChangeRef, ClientInfo, Request, Right, Rights};
use qlcrs_core::{
    Command, DeskAction, Function, FunctionKind, Part, Program, Revision, Show, SimpleDeskAction,
};

use crate::Engine;

const EDIT: [Right; 5] = [
    Right::EditFixtures,
    Right::EditFunctions,
    Right::EditShows,
    Right::EditConsole,
    Right::EditDevices,
];

/// Those of the rights that such a client can have.
pub fn possible(mut rights: Rights, is_agent: bool) -> Rights {
    rights.retain(|right| !is_agent || Right::FOR_AGENTS.contains(right));
    rights
}

/// Refuses a request that needs more than the rights of this client.
pub fn check(
    engine: &Engine,
    id: u64,
    client: &ClientInfo,
    request: &Request,
) -> Result<(), String> {
    let (show, rights) = (engine.show(), &client.rights);
    let by_user = || match client.is_agent {
        true => Err("This is for the user, not for an agent.".to_owned()),
        false => Ok(()),
    };
    match request {
        Request::AgentEdit(edit) => {
            if !client.is_agent {
                return Err("Only an agent edits for a task.".into());
            }
            let mut commands = edit.edit.commands.iter();
            commands.try_for_each(|command| allow_command(rights, show, command))
        }
        // These fail with the reason if there is no such change.
        Request::AcceptChange { change, parts, always } => {
            by_user()?;
            if *always {
                allow(rights, Right::Administer)?;
            }
            allow_deciding(engine, rights, *change, parts)
        }
        Request::RejectChange { change, parts } => {
            let waiting = engine.agents().state.waiting.iter().find(|it| it.id == *change);
            if client.is_agent && waiting.is_some_and(|it| !engine.agents().is_owner(id, it.task)) {
                return Err("This change is not from this agent.".into());
            }
            allow_deciding(engine, rights, *change, parts)
        }
        Request::UndoTask(task) => {
            if client.is_agent && !engine.agents().is_owner(id, *task) {
                return Err(format!("This client has no task {task}."));
            }
            engine.edits_of(*task).try_for_each(|edit| allow_undo(rights, show, edit))
        }
        Request::SetAgentMode(_) | Request::SetReleased(_) => allow(rights, Right::Administer),
        Request::Apply(edit) => {
            by_user()?;
            edit.commands.iter().try_for_each(|command| allow_command(rights, show, command))
        }
        Request::Undo => {
            by_user()?;
            engine.next_undo().map_or(Ok(()), |edit| allow_undo(rights, show, edit))
        }
        Request::Redo => {
            by_user()?;
            let commands = engine.next_redo().map_or(&[][..], |edit| edit.redo_commands());
            commands.iter().try_for_each(|command| allow_command(rights, show, command))
        }
        // It fails with the reason if there is no such edit.
        Request::UndoEdit(edit) => {
            by_user()?;
            engine.revision(*edit).map_or(Ok(()), |edit| allow_undo(rights, show, edit))
        }
        // Whoever edits needs them, too.
        Request::Check(_) | Request::NewIds { .. } => {
            match EDIT.iter().any(|right| rights.contains(right)) {
                true => Ok(()),
                false => allow(rights, Right::Propose),
            }
        }
        // It sets the channel itself where a universe passes its input on, and groups of Simple Desk.
        Request::Operate(DeskAction::Input { .. }) => {
            allow(rights, Right::Operate)?;
            allow(rights, Right::SetChannels)
        }
        Request::Act(_) | Request::Operate(_) | Request::DetectControls(true) => {
            allow(rights, Right::Operate)
        }
        Request::SimpleDesk(action) => match action {
            SimpleDeskAction::Set(_)
            | SimpleDeskAction::Replace(_)
            | SimpleDeskAction::Reset(_)
            | SimpleDeskAction::ResetUniverse(_)
            | SimpleDeskAction::MoveGroup(..) => allow(rights, Right::SetChannels),
            SimpleDeskAction::NextCue(_)
            | SimpleDeskAction::PreviousCue(_)
            | SimpleDeskAction::StopCues(_)
            | SimpleDeskAction::MovePlayback(..)
            | SimpleDeskAction::Flash(..) => allow(rights, Right::Operate),
        },
        // Whoever may no longer show something may still end it.
        Request::Preview(None) | Request::DetectControls(false) => Ok(()),
        Request::Preview(Some(_)) => allow(rights, Right::SetChannels),
        // It is about any file on this computer.
        Request::SoundInfo(_) | Request::VideoInfo(_) | Request::Waveform(_) => {
            allow(rights, Right::EditFunctions)
        }
        Request::WatchDevices(false) | Request::WatchSound(false) | Request::WatchBands(0) => {
            Ok(())
        }
        Request::WatchBands(_) => allow(rights, Right::EditFunctions),
        // It starts the program for every kind of device.
        Request::WatchDevices(true) | Request::WatchSound(true) => {
            allow(rights, Right::EditDevices)
        }
        // These count for all projects.
        Request::SetSoundDevices(_)
        | Request::SaveProfile(_)
        | Request::SaveLayout(_)
        | Request::DeleteProfile(_) => {
            by_user()?;
            allow(rights, Right::EditDevices)
        }
        Request::SaveModifier(_) | Request::SaveDefinition { .. } | Request::LoadOnlineTypes(_) => {
            by_user()?;
            allow(rights, Right::EditFixtures)
        }
        Request::ReadDefinition(_)
        | Request::OfferType(_)
        | Request::OnlineTypes
        | Request::ReadOnlineType(_)
        | Request::ReadFixtureList(_) => allow(rights, Right::EditFixtures),
        Request::New
        | Request::Open(_)
        | Request::OpenAgain(_)
        | Request::Save(_)
        | Request::WriteFixtureList { .. }
        | Request::WriteDefinition { .. }
        | Request::RestartAdapter(_)
        | Request::Rdm { .. }
        | Request::SetRights { .. }
        | Request::Shutdown => allow(rights, Right::Administer),
        Request::Lengths(_)
        | Request::StageValues
        | Request::Revisions
        | Request::Revision(_)
        | Request::Library
        | Request::LibraryItem(_)
        | Request::WatchFrames(_) => Ok(()),
    }
}

/// Who decides about a part has to be able to make the edit.
fn allow_deciding(
    engine: &Engine,
    rights: &Rights,
    change: ChangeRef,
    parts: &BTreeSet<Part>,
) -> Result<(), String> {
    let waiting = engine.agents().state.waiting.iter().find(|waiting| waiting.id == change);
    let commands = waiting.into_iter().flat_map(|waiting| &waiting.commands);
    let is_chosen = |command: &&Command| command.part().is_some_and(|part| parts.contains(&part));
    let mut commands = commands.filter(is_chosen);
    commands.try_for_each(|command| allow_command(rights, engine.show(), command))
}

/// Opening a project that was read.
pub fn check_opening(rights: &Rights, show: &Show) -> Result<(), String> {
    // It may have lost the right while the file was read.
    allow(rights, Right::Administer)?;
    let starts = show.functions.values().any(|function| programs(Some(function)) != (vec![], None));
    match starts && !rights.contains(&Right::StartPrograms) {
        true => Err("This project starts programs. Open it at the computer itself.".into()),
        false => Ok(()),
    }
}

pub fn allow(rights: &Rights, right: Right) -> Result<(), String> {
    match rights.contains(&right) {
        true => Ok(()),
        false => Err(format!("This client may not {right}.")),
    }
}

/// Whoever could make an edit can undo it. So this leaves out what only went along with it, such as
/// the scenes that a removed fixture was in.
fn allow_undo(rights: &Rights, show: &Show, edit: &Revision) -> Result<(), String> {
    let own: Vec<_> = edit.redo_commands().iter().map(Command::part).collect();
    let mut undo = edit.undo_commands().iter();
    undo.try_for_each(|command| match own.contains(&None) || own.contains(&command.part()) {
        true => allow_command(rights, show, command),
        false => Ok(()),
    })
}

fn allow_command(rights: &Rights, show: &Show, command: &Command) -> Result<(), String> {
    let Some(part) = command.part() else {
        // The only one without a part changes the lights of buttons.
        return allow(rights, Right::EditConsole);
    };
    let right = match part {
        Part::Function(id) => {
            let old = show.functions.get(&id);
            let new = match command {
                Command::PutFunction(_, new) => Some(new),
                _ => None,
            };
            // Turning a show into something else, or the other way round, needs both.
            let mut kinds = old.into_iter().chain(new).map(|function| &function.kind).peekable();
            if programs(old) != programs(new) {
                allow(rights, Right::StartPrograms)?;
            }
            if kinds.peek().is_some() {
                return kinds.try_for_each(|kind| allow(rights, right_for(kind)));
            }
            Right::EditFunctions
        }
        Part::Script(_)
        | Part::Palette(_)
        | Part::CentralColour(_)
        | Part::Startup
        | Part::Beats => Right::EditFunctions,
        Part::Definition(_)
        | Part::Look(_)
        | Part::Modifier(_)
        | Part::Fixture(_)
        | Part::Stage
        | Part::Scan
        | Part::Surface(_)
        | Part::Monitor
        | Part::Places(_)
        | Part::Group(_)
        | Part::ChannelsGroup(_)
        | Part::SelectionGroups => Right::EditFixtures,
        Part::CueStack(_) => Right::SetChannels,
        Part::Widget(_)
        | Part::ConsoleSize
        | Part::GrandMaster
        | Part::InSpare(_)
        | Part::Spare
        | Part::Consoles => Right::EditConsole,
        Part::Universe(_) | Part::MidiTemplate(_) | Part::Profile(_) | Part::Layout(_) => {
            Right::EditDevices
        }
        Part::Locks => Right::Administer,
    };
    allow(rights, right)
}

/// The programs that a function can start, or the whole text of a script that can hide them.
pub fn programs(function: Option<&Function>) -> (Vec<&Program>, Option<&str>) {
    match function.map(|function| &function.kind) {
        Some(FunctionKind::Script(script)) => {
            (script.programs().collect(), script.hides_programs().then(|| script.text()))
        }
        _ => Default::default(),
    }
}

fn right_for(kind: &FunctionKind) -> Right {
    match kind {
        FunctionKind::Timeline(_) => Right::EditShows,
        _ => Right::EditFunctions,
    }
}
