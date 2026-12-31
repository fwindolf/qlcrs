//! Edits of functions, as the commands that the engine applies in one step.

use std::collections::BTreeSet;

use qlcrs_core::{Command, Function, FunctionId, FunctionKind, Scene, Show};

use crate::shared::function_tree::name_of;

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
        copy.name = format!("{} (Copy)", name_of(original, function));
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

fn scene_of(kind: &FunctionKind) -> Option<FunctionId> {
    if let FunctionKind::Sequence(sequence) = kind { Some(sequence.scene) } else { None }
}

pub fn new_scene(show: &Show, folder: String) -> (Command, FunctionId) {
    let id = show.next_function_id();
    let function = Function {
        name: format!("New Scene {}", id.0),
        folder,
        hidden: false,
        speed: Default::default(),
        tempo: Default::default(),
        blend: Default::default(),
        kind: FunctionKind::Scene(Scene::default()),
    };
    (Command::PutFunction(id, function), id)
}

#[cfg(test)]
mod tests {
    use qlcrs_core::{Chaser, ChaserStep, Sequence, Speed, Timing};

    use super::*;

    fn show(kinds: impl IntoIterator<Item = FunctionKind>) -> Show {
        let mut show = Show::default();
        for (id, kind) in (1..).zip(kinds) {
            let (_, scene) = match new_scene(&show, "Folder".into()).0 {
                Command::PutFunction(id, function) => (id, function),
                other => panic!("{other:?}"),
            };
            let function = Function { name: format!("F{id}"), kind, ..scene };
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
}
