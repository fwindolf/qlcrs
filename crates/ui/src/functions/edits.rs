//! Edits of functions, as the commands that the engine applies in one step.

use std::collections::BTreeSet;
use std::sync::Arc;

use gpui_kit::{App, Entity};
use qlcrs_core::{
    Audio, Chaser, ChaserStep, Command, Efx, Function, FunctionId, FunctionKind, GroupId, Matrix,
    PatternRef, RunOrder, Scene, Script, Sequence, Show, Speed, SpeedSource, Timing, Video,
    VideoView,
};
use qlcrs_language::tr;

use super::media::{Medium, name_of_file};
use crate::icons::QlcIcon;
use crate::session::Session;
use crate::shared::function_tree::name_of;

/// Changes the function as the user sees it, also what the engine has not answered yet. Nothing is
/// sent if it stays the same. `label` gets the name that lists show, which a function without a
/// name has, too.
pub fn change_function(
    session: &Entity<Session>,
    id: FunctionId,
    cx: &mut App,
    label: impl FnOnce(&str) -> String,
    change: impl FnOnce(&mut Function),
) {
    let Some(old) = session.read(cx).draft(id) else { return };
    let Some((label, command)) = changed(id, old, label, change) else { return };
    session.update(cx, |session, cx| session.edit(label, vec![command], cx));
}

/// The edit of [`change_function`], for a caller that sends it with other commands or in another
/// way.
pub fn changed(
    id: FunctionId,
    old: &Function,
    label: impl FnOnce(&str) -> String,
    change: impl FnOnce(&mut Function),
) -> Option<(String, Command)> {
    let mut new = old.clone();
    change(&mut new);
    (new != *old).then(|| (label(&name_of(id, old)), Command::PutFunction(id, new)))
}

/// The texts above timelines that are about a sound know it by its file. They stay with it if it gets another one, unless
/// another function still plays the old one.
pub fn bring_notes(show: &Show, id: FunctionId, file: &str) -> Vec<Command> {
    let file_of = |function: &Function| match &function.kind {
        FunctionKind::Audio(audio) => Some(audio.file.clone()),
        _ => None,
    };
    let Some(old) = show.functions.get(&id).and_then(file_of).filter(|old| !old.is_empty()) else {
        return Vec::new();
    };
    let mut others = show.functions.iter().filter(|(other, _)| **other != id);
    if others.any(|(_, function)| file_of(function).as_ref() == Some(&old)) {
        return Vec::new();
    }
    let edits = show.functions.iter().filter_map(|(id, function)| {
        let FunctionKind::Timeline(timeline) = &function.kind else { return None };
        if !timeline.notes.iter().any(|track| track.sound.as_ref() == Some(&old)) {
            return None;
        }
        let mut function = function.clone();
        if let FunctionKind::Timeline(timeline) = &mut function.kind {
            let sounds = timeline.notes.iter_mut().filter_map(|track| track.sound.as_mut());
            sounds.filter(|sound| **sound == old).for_each(|sound| *sound = file.into());
        }
        Some(Command::PutFunction(*id, function))
    });
    edits.collect()
}

/// Deletes functions. Like in QLC+, they also leave the collections and chasers that use them, and
/// the hidden scene of a sequence goes with the last sequence that uses it.
pub fn delete(show: &Show, ids: &BTreeSet<FunctionId>) -> Vec<Command> {
    let scenes = ids.iter().filter_map(|id| scene_of(&show.functions.get(id)?.kind));
    let is_unused = |id: &FunctionId| {
        show.functions.get(id).is_some_and(|scene| scene.hidden)
            && !show
                .functions
                .iter()
                .any(|(user, function)| !ids.contains(user) && function.children().contains(id))
    };
    let ids = &ids.iter().copied().chain(scenes.filter(is_unused)).collect::<BTreeSet<_>>();
    let mut commands = Vec::new();
    for (&id, function) in show.functions.iter().filter(|(id, _)| !ids.contains(id)) {
        let mut left = function.clone();
        match &mut left.kind {
            FunctionKind::Collection(members) => members.retain(|member| !ids.contains(member)),
            FunctionKind::Chaser(chaser) => {
                chaser.steps.retain(|step| !ids.contains(&step.function));
            }
            _ => {}
        }
        if left != *function {
            commands.push(Command::PutFunction(id, left));
        }
    }
    // What uses others goes first, because nothing in use can be removed.
    let mut remaining: Vec<_> =
        ids.iter().filter_map(|&id| Some((id, show.functions.get(&id)?.children()))).collect();
    while !remaining.is_empty() {
        let used: BTreeSet<_> =
            remaining.iter().flat_map(|(_, children)| children.iter().copied()).collect();
        let (later, now): (Vec<_>, Vec<_>) =
            remaining.into_iter().partition(|(id, _)| used.contains(id));
        if now.is_empty() {
            break;
        }
        commands.extend(now.into_iter().map(|(id, _)| Command::RemoveFunction(id)));
        remaining = later;
    }
    commands
}

/// A scene that has to stay because of a sequence that stays, and that sequence.
pub fn needed_by_sequence(
    show: &Show,
    ids: &BTreeSet<FunctionId>,
) -> Option<(FunctionId, FunctionId)> {
    let staying = show.functions.iter().filter(|(id, _)| !ids.contains(id));
    staying
        .filter_map(|(&id, function)| Some((scene_of(&function.kind)?, id)))
        .find(|(scene, _)| ids.contains(scene))
}

/// Copies functions and names the copies as QLC+ does. Also returns the copies. The copy of a
/// sequence has a scene of its own, so that a change of one leaves the other alone.
pub fn clone(show: &Show, ids: &BTreeSet<FunctionId>) -> (Vec<Command>, Vec<FunctionId>) {
    let mut new = (show.next_function_id().0..).map(FunctionId);
    let mut next = || new.next().expect("there are more numbers than functions");
    let (mut commands, mut copies) = (Vec::new(), Vec::new());
    for (&original, function) in show.functions.iter().filter(|(id, _)| ids.contains(id)) {
        let mut copy = function.clone();
        copy.name = tr!("{name} (Copy)", name = name_of(original, function));
        if let FunctionKind::Sequence(sequence) = &mut copy.kind
            && let Some(scene) = show.functions.get(&sequence.scene)
        {
            sequence.scene = next();
            commands.push(Command::PutFunction(sequence.scene, scene.clone()));
        }
        let id = next();
        commands.push(Command::PutFunction(id, copy));
        copies.push(id);
    }
    (commands, copies)
}

/// Makes a copy of a scene the next step of a chaser, and names it as QLC+ does.
pub fn add_copy(
    show: &Show,
    scene: FunctionId,
    chaser: FunctionId,
) -> Option<(Vec<Command>, FunctionId)> {
    let id = show.next_function_id();
    let mut copy = show.functions.get(&scene)?.clone();
    let mut function = show.functions.get(&chaser)?.clone();
    let name = name_of(chaser, &function);
    let FunctionKind::Chaser(Chaser { steps, .. }) = &mut function.kind else { return None };
    steps.push(ChaserStep { function: id, speed: Speed::default(), note: String::new() });
    copy.name = format!("{name} - {}", steps.len());
    Some((vec![Command::PutFunction(id, copy), Command::PutFunction(chaser, function)], id))
}

fn scene_of(kind: &FunctionKind) -> Option<FunctionId> {
    if let FunctionKind::Sequence(sequence) = kind { Some(sequence.scene) } else { None }
}

/// What the user can make, in the order of the toolbar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum New {
    Scene,
    Chaser,
    Sequence,
    Efx,
    Collection,
    Matrix,
    Script,
    Audio,
    Video,
}

impl New {
    pub const ALL: [Self; 9] = [
        Self::Scene,
        Self::Chaser,
        Self::Sequence,
        Self::Efx,
        Self::Collection,
        Self::Matrix,
        Self::Script,
        Self::Audio,
        Self::Video,
    ];

    /// The ID of its button, its icon, the tooltip and what the edit is called.
    pub fn look(self) -> (&'static str, QlcIcon, &'static str, &'static str) {
        match self {
            Self::Scene => ("new-scene", QlcIcon::Scene, tr!("New scene"), tr!("Add scene")),
            Self::Chaser => ("new-chaser", QlcIcon::Chaser, tr!("New chaser"), tr!("Add chaser")),
            Self::Sequence => {
                ("new-sequence", QlcIcon::Sequence, tr!("New sequence"), tr!("Add sequence"))
            }
            Self::Efx => ("new-efx", QlcIcon::Efx, tr!("New EFX"), tr!("Add EFX")),
            Self::Collection => (
                "new-collection",
                QlcIcon::Collection,
                tr!("New collection"),
                tr!("Add collection"),
            ),
            Self::Matrix => {
                ("new-matrix", QlcIcon::Matrix, tr!("New RGB matrix"), tr!("Add RGB matrix"))
            }
            Self::Script => ("new-script", QlcIcon::Script, tr!("New script"), tr!("Add script")),
            Self::Audio => ("new-audio", QlcIcon::Audio, tr!("New audio"), tr!("Add audio")),
            Self::Video => ("new-video", QlcIcon::Video, tr!("New video"), tr!("Add video")),
        }
    }
}

impl New {
    /// As in QLC+.
    fn first_name(self, FunctionId(id): FunctionId) -> String {
        match self {
            Self::Scene => tr!("New Scene {id}", id),
            Self::Chaser => tr!("New Chaser {id}", id),
            Self::Sequence => tr!("New Sequence {id}", id),
            Self::Efx => tr!("New EFX {id}", id),
            Self::Collection => tr!("New Collection {id}", id),
            Self::Matrix => tr!("New RGB Matrix {id}", id),
            Self::Script => tr!("New Script {id}", id),
            Self::Audio => tr!("New Audio {id}", id),
            Self::Video => tr!("New Video {id}", id),
        }
    }
}

/// The pattern of new matrices, as in QLC+.
pub const FIRST_PATTERN: &str = "Stripes";

/// Makes a function and names it as QLC+ does. A matrix takes the script of [`FIRST_PATTERN`] into the
/// show, unless it is there or there is none.
pub fn new(
    show: &Show,
    folder: String,
    new: New,
    first: Option<Arc<str>>,
) -> (Vec<Command>, FunctionId) {
    let mut id = show.next_function_id();
    let mut commands = Vec::new();
    let mut speed = Speed::default();
    let kind = match new {
        New::Scene => FunctionKind::Scene(Scene::default()),
        New::Collection => FunctionKind::Collection(Vec::new()),
        New::Chaser => FunctionKind::Chaser(Chaser { steps: Vec::new(), timing: TIMING }),
        New::Sequence => {
            let scene = id;
            id = FunctionId(scene.0 + 1);
            let kind = FunctionKind::Scene(Scene::default());
            commands.push(Command::PutFunction(
                scene,
                Function { hidden: true, ..function(New::Scene.first_name(scene), kind) },
            ));
            FunctionKind::Sequence(Sequence { scene, steps: Vec::new(), timing: TIMING })
        }
        New::Script => FunctionKind::Script(Script::default()),
        New::Audio => audio(String::new()),
        New::Video => video(String::new()),
        New::Efx => {
            speed.duration = 20_000;
            FunctionKind::Efx(Efx::default())
        }
        New::Matrix => {
            let put = |script: &Arc<str>| Command::PutScript(FIRST_PATTERN.into(), script.clone());
            commands.extend(first.as_ref().map(put));
            let pattern = match first.is_some() || show.scripts.contains_key(FIRST_PATTERN) {
                true => PatternRef::Script(FIRST_PATTERN.into()),
                false => PatternRef::Plain,
            };
            let (own, kind) = matrix(None, pattern);
            speed = own;
            kind
        }
    };
    let name = new.first_name(id);
    let function = Function { folder, speed, ..function(name, kind) };
    commands.push(Command::PutFunction(id, function));
    (commands, id)
}

/// Steps keep the fades of their functions and share a duration.
const TIMING: Timing = Timing {
    order: RunOrder::Loop,
    backward: false,
    fade_in: SpeedSource::Function,
    fade_out: SpeedSource::Function,
    duration: SpeedSource::Common,
};

/// A function for each file, with how long it plays.
pub fn media(
    show: &Show,
    folder: &str,
    medium: Medium,
    files: Vec<(String, u32)>,
) -> (Vec<Command>, Vec<FunctionId>) {
    let ids = (show.next_function_id().0..).map(FunctionId);
    let make = |(id, (source, duration)): (FunctionId, (String, u32))| {
        let name = name_of_file(&source);
        let kind = match medium {
            Medium::Sound => audio(source),
            Medium::Video => video(source),
        };
        let speed = Speed { duration, ..Speed::default() };
        let function = Function { folder: folder.to_owned(), speed, ..function(name, kind) };
        (Command::PutFunction(id, function), id)
    };
    ids.zip(files).map(make).unzip()
}

fn audio(file: String) -> FunctionKind {
    FunctionKind::Audio(Audio { file, device: String::new(), volume: 100, loops: false })
}

fn video(source: String) -> FunctionKind {
    FunctionKind::Video(Video { source, loops: false, view: VideoView::default() })
}

/// A new matrix, with the speed that it has in QLC+.
pub fn matrix(group: Option<GroupId>, pattern: PatternRef) -> (Speed, FunctionKind) {
    let matrix = Matrix {
        followed: Default::default(),
        group,
        pattern,
        properties: Default::default(),
        colours: vec![Some(0xff_0000)],
        drives: Default::default(),
        order: Default::default(),
        backward: false,
    };
    (Speed { duration: 500, ..Speed::default() }, FunctionKind::Matrix(matrix))
}

pub fn function(name: String, kind: FunctionKind) -> Function {
    Function {
        name,
        folder: String::new(),
        hidden: false,
        speed: Default::default(),
        tempo: Default::default(),
        blend: Default::default(),
        kind,
    }
}

/// What a chaser or collection cannot take, because it would start itself: the function and
/// everything that leads to it.
pub fn leading_to(show: &Show, id: FunctionId) -> BTreeSet<FunctionId> {
    let mut found = BTreeSet::from([id]);
    let mut waiting = vec![id];
    while let Some(id) = waiting.pop() {
        for (&user, function) in &show.functions {
            if function.children().contains(&id) && found.insert(user) {
                waiting.push(user);
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(kinds: impl IntoIterator<Item = FunctionKind>) -> Show {
        let mut show = Show::default();
        for (id, kind) in (1..).zip(kinds) {
            let function = Function { folder: "Folder".into(), ..function(format!("F{id}"), kind) };
            show.apply(&[Command::PutFunction(FunctionId(id), function)]).unwrap();
        }
        show
    }

    fn scene() -> FunctionKind {
        FunctionKind::Scene(Scene::default())
    }

    fn ids(ids: &[u32]) -> BTreeSet<FunctionId> {
        ids.iter().copied().map(FunctionId).collect()
    }

    #[test]
    fn a_new_matrix_without_a_script_is_plain() {
        let mut show = show([]);
        let (commands, id) = new(&show, String::new(), New::Matrix, None);
        show.apply(&commands).unwrap();
        let FunctionKind::Matrix(matrix) = &show.functions[&id].kind else { panic!() };
        assert_eq!(matrix.pattern, PatternRef::Plain);
    }

    #[test]
    fn deleted_functions_leave_the_others() {
        let step = |id| ChaserStep {
            function: FunctionId(id),
            speed: Speed::default(),
            note: String::new(),
        };
        let chaser = Chaser { steps: vec![step(1), step(2), step(1)], ..Chaser::default() };
        let collection = FunctionKind::Collection(vec![FunctionId(3), FunctionId(2)]);
        let mut show = show([scene(), scene(), FunctionKind::Chaser(chaser), collection]);
        show.apply(&delete(&show, &ids(&[1]))).unwrap();
        assert_eq!(show.functions[&FunctionId(3)].children(), [FunctionId(2)]);
        // One of them uses the other, whatever their numbers are.
        show.apply(&delete(&show, &ids(&[2, 3]))).unwrap();
        assert_eq!(show.functions.keys().copied().collect::<BTreeSet<_>>(), ids(&[4]));
        assert_eq!(show.functions[&FunctionId(4)].children(), []);
    }

    #[test]
    fn a_sequence_that_stays_needs_its_scene() {
        let sequence = Sequence { scene: FunctionId(1), steps: vec![], timing: Timing::default() };
        let show = show([scene(), FunctionKind::Sequence(sequence)]);
        let needed = Some((FunctionId(1), FunctionId(2)));
        assert_eq!(needed_by_sequence(&show, &ids(&[1])), needed);
        assert_eq!(needed_by_sequence(&show, &ids(&[2])), None);
        assert_eq!(needed_by_sequence(&show, &ids(&[1, 2])), None);
    }

    #[test]
    fn copies_stay_in_the_folder() {
        let mut show = show([scene(), scene()]);
        let (commands, copies) = clone(&show, &ids(&[1, 2]));
        show.apply(&commands).unwrap();
        assert_eq!(copies, [FunctionId(3), FunctionId(4)]);
        let copy = &show.functions[&FunctionId(4)];
        assert_eq!((copy.name.as_str(), copy.folder.as_str()), ("F2 (Copy)", "Folder"));
    }

    #[test]
    fn a_function_cannot_start_itself() {
        let collection = |id| FunctionKind::Collection(vec![FunctionId(id)]);
        let show = show([scene(), collection(1), collection(2)]);
        assert_eq!(leading_to(&show, FunctionId(2)), [FunctionId(2), FunctionId(3)].into());
    }
}
