//! What no agent may change. The project keeps it.

use std::collections::BTreeSet;

use gpui_kit::component::menu::PopupMenuItem;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::*;
use qlcrs_core::{Command, Scope, Show};
use qlcrs_language::{count, tr};

use super::are_known;
use super::rows::name_of_scope;
use crate::icons::QlcIcon;
use crate::session::{Session, Status};
use crate::shared::function_tree::SEPARATOR;

/// A folder of the tree of functions, given with its type, which the lock does not know. Nothing for a type.
pub fn folder_scope(path: &str) -> Option<Scope> {
    path.split_once(SEPARATOR).map(|(_, folder)| Scope::Folder(folder.into()))
}

/// What is locked and holds this, too.
fn around<'a>(show: &'a Show, scope: &Scope) -> Option<&'a Scope> {
    show.locks.iter().find(|lock| match (*lock, scope) {
        (Scope::Folder(outer), Scope::Folder(path)) => {
            path.strip_prefix(outer.as_str()).is_some_and(|rest| rest.starts_with('/'))
        }
        (Scope::Frame(outer), Scope::Frame(id)) => {
            outer != id && lock.contains(show, &qlcrs_core::Part::Widget(*id))
        }
        _ => false,
    })
}

/// Locks all of it, or unlocks it if all of it is locked.
pub fn switch_lock(session: &Entity<Session>, scopes: &BTreeSet<Scope>, cx: &mut App) {
    session.update(cx, |session, cx| {
        let show = session.ahead();
        let is_locked = scopes.is_subset(&show.locks);
        let locks = match is_locked {
            true => show.locks.difference(scopes).cloned().collect(),
            false => show.locks.union(scopes).cloned().collect(),
        };
        let name = match scopes.iter().next().filter(|_| scopes.len() == 1) {
            Some(scope) => name_of_scope(&show, scope),
            None => count!(scopes.len(), "{count} fixture", "{count} fixtures"),
        };
        let label = match is_locked {
            true => tr!("Unlock {name} for agents", name),
            false => tr!("Lock {name} for agents", name),
        };
        session.edit(label, vec![Command::SetLocks(locks)], cx);
    });
}

/// The line of a context menu for these things. `None` while nobody works with agents.
pub fn lock_item(
    session: &Entity<Session>,
    scopes: BTreeSet<Scope>,
    cx: &App,
) -> Option<PopupMenuItem> {
    let now = session.read(cx);
    if !are_known(now) {
        return None;
    }
    let show = &now.now().show;
    let can = now.status == Status::Connected && !scopes.is_empty();
    let is_locked = !scopes.is_empty() && scopes.is_subset(&show.locks);
    let outer = scopes.iter().next().and_then(|scope| around(show, scope));
    if let Some(outer) = outer.filter(|_| !is_locked && scopes.len() == 1) {
        let name = name_of_scope(show, outer);
        let item = PopupMenuItem::new(tr!("Locked for agents with {name}", name));
        return Some(item.disabled(true));
    }
    let name = match is_locked {
        true => tr!("Unlock for agents"),
        false => tr!("Lock for agents"),
    };
    let session = session.clone();
    let item = PopupMenuItem::new(name).disabled(!can);
    Some(item.on_click(move |_, _, cx| switch_lock(&session, &scopes, cx)))
}

/// Beside what is locked itself. What is in it has no sign of its own.
pub fn lock_sign(show: &Show, scope: &Scope) -> Option<AnyElement> {
    show.locks.contains(scope).then(|| {
        let words = tr!("Locked for agents");
        div()
            .id("locked")
            .test_support()
            .flex_shrink_0()
            .role(Role::Image)
            .aria_label(words)
            .tooltip(move |window, cx| Tooltip::new(words).build(window, cx))
            .child(QlcIcon::Lock.image().size_4())
            .into_any_element()
    })
}

/// Keeps folders locked that get other paths with an edit, given in pairs of old and new with their type. Nothing if
/// none of them is locked.
pub fn locks_moved(show: &Show, paths: &[(String, String)], edit: &[Command]) -> Option<Command> {
    if show.locks.is_empty() {
        return None;
    }
    let mut locks = show.locks.clone();
    for (from, to) in paths {
        let (Some(Scope::Folder(from)), Some(Scope::Folder(to))) =
            (folder_scope(from), folder_scope(to))
        else {
            continue;
        };
        let moved = locks.iter().filter_map(|lock| {
            let Scope::Folder(path) = lock else { return None };
            let rest = path.strip_prefix(from.as_str())?;
            let is_inside = rest.is_empty() || rest.starts_with(SEPARATOR);
            is_inside.then(|| (lock.clone(), Scope::Folder(format!("{to}{rest}"))))
        });
        let moved: Vec<_> = moved.collect();
        for (old, new) in moved {
            if !is_still_used(show, &old, edit) {
                locks.remove(&old);
            }
            locks.insert(new);
        }
    }
    (locks != show.locks).then_some(Command::SetLocks(locks))
}

/// The same folder can hold functions of other types, which stay where they are.
fn is_still_used(show: &Show, lock: &Scope, edit: &[Command]) -> bool {
    let moves = |id| edit.iter().any(|it| matches!(it, Command::PutFunction(put, _) if *put == id));
    let mut stay = show.functions.keys().filter(|id| !moves(**id));
    stay.any(|id| lock.contains(show, &qlcrs_core::Part::Function(*id)))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use qlcrs_core::{Command, Function, FunctionId, FunctionKind, Scene, Scope, Show, WidgetId};

    use super::{around, locks_moved};

    fn scene(folder: &str) -> Function {
        Function {
            name: "Warm".into(),
            folder: folder.into(),
            hidden: false,
            speed: Default::default(),
            tempo: Default::default(),
            blend: Default::default(),
            kind: FunctionKind::Scene(Scene::default()),
        }
    }

    fn folder(path: &str) -> Scope {
        Scope::Folder(path.into())
    }

    fn moved(show: &Show, edit: &[Command]) -> Option<BTreeSet<Scope>> {
        let paths = [("Scene/Stage".to_owned(), "Scene/Hall".to_owned())];
        match locks_moved(show, &paths, edit)? {
            Command::SetLocks(locks) => Some(locks),
            _ => None,
        }
    }

    #[test]
    fn a_lock_follows_its_folder() {
        let mut show = Show::default();
        show.functions.insert(FunctionId(1), scene("Stage/Left"));
        show.functions.insert(FunctionId(2), scene("Stageyard"));
        let edit = [Command::PutFunction(FunctionId(1), scene("Hall/Left"))];
        assert_eq!(moved(&show, &edit), None);
        show.locks = [folder("Stage/Left"), folder("Stageyard")].into();
        let expected = [folder("Hall/Left"), folder("Stageyard")].into();
        assert_eq!(moved(&show, &edit), Some(expected));
        // Something of another type is left in the folder.
        show.functions.insert(FunctionId(3), scene("Stage/Left"));
        let all = [folder("Stage/Left"), folder("Stageyard"), folder("Hall/Left")].into();
        assert_eq!(moved(&show, &edit), Some(all));
    }

    #[test]
    fn a_lock_around_something_is_found() {
        let show = Show { locks: [folder("Stage")].into(), ..Show::default() };
        assert_eq!(around(&show, &folder("Stage/Left")), Some(&folder("Stage")));
        assert_eq!(around(&show, &folder("Stage")), None);
        assert_eq!(around(&show, &folder("Stageyard")), None);
        assert_eq!(around(&show, &Scope::Frame(WidgetId(1))), None);
    }
}
