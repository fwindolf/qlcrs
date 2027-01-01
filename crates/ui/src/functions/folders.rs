//! Folders of functions. A project only knows them from the functions in them, as in QLC+, so an empty one is
//! gone when the project is opened again.

use std::collections::BTreeSet;

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::select::Select;
use gpui_kit::component::v_flex;
use gpui_kit::*;
use qlcrs_core::{Command, Function, FunctionId, Show};
use qlcrs_language::tr;

use crate::shared::choice::{Choice, ManyChoices, many_choices};
use crate::shared::dialog::ask_when;
use crate::shared::function_tree::{SEPARATOR, kind_of};
use crate::theme::colours;

/// In rems.
const WIDTH: f32 = 28.0;

/// The path of a folder in the tree, such as `Scene/Church/Left`. Its first part is the type.
pub fn path_of(function: &Function) -> String {
    let kind = kind_of(&function.kind).name;
    let parts = function.folder.split(SEPARATOR).filter(|part| !part.is_empty());
    std::iter::once(kind).chain(parts).collect::<Vec<_>>().join("/")
}

/// Without the type. That is what a function knows.
pub fn folder_of(path: &str) -> &str {
    path.split_once(SEPARATOR).map_or("", |(_, folder)| folder)
}

fn kind_name(path: &str) -> &str {
    path.split_once(SEPARATOR).map_or(path, |(kind, _)| kind)
}

/// Nothing for a type, which is in no folder.
pub fn parent_of(path: &str) -> Option<&str> {
    path.rsplit_once(SEPARATOR).map(|(parent, _)| parent)
}

fn name_in(path: &str) -> &str {
    path.rsplit_once(SEPARATOR).map_or(path, |(_, name)| name)
}

/// The same path once `from` is called `to`.
pub fn renamed(path: &str, from: &str, to: &str) -> Option<String> {
    let rest = path.strip_prefix(from)?;
    (rest.is_empty() || rest.starts_with(SEPARATOR)).then(|| format!("{to}{rest}"))
}

/// Everything that the user sees in a folder and below it.
pub fn all_in(show: &Show, path: &str) -> BTreeSet<FunctionId> {
    let is_in = |function: &Function| renamed(&path_of(function), path, path).is_some();
    let all = show.functions.iter().filter(|(_, function)| !function.hidden && is_in(function));
    all.map(|(id, _)| *id).collect()
}

/// Gives a folder another path, and with it everything in it.
pub fn rename(show: &Show, from: &str, to: &str) -> Vec<Command> {
    let put = |id: FunctionId| {
        let function = &show.functions[&id];
        let path = renamed(&path_of(function), from, to)?;
        let folder = folder_of(&path).to_owned();
        Some(Command::PutFunction(id, Function { folder, ..function.clone() }))
    };
    all_in(show, from).into_iter().filter_map(put).collect()
}

/// What the page knows about the folders, all by their paths.
#[derive(Default)]
pub struct Folders {
    pub open: BTreeSet<SharedString>,
    /// The type or folder that is selected alone.
    pub alone: Option<SharedString>,
    /// Those that stay without functions until another project is opened.
    pub kept: BTreeSet<String>,
    changes: Vec<Change>,
}

/// A folder that got another path, which undo takes back.
struct Change {
    from: String,
    to: String,
    is_undone: bool,
}

impl Folders {
    /// Folders got other paths, as pairs of old and new.
    pub fn change(&mut self, show: &Show, paths: Vec<(String, String)>) {
        for (from, to) in paths {
            self.follow(&from, &to);
            // Without functions it is no edit.
            if !all_in(show, &from).is_empty() {
                self.changes.push(Change { from, to, is_undone: false });
            }
        }
    }

    fn follow(&mut self, from: &str, to: &str) {
        let new = |path: &str| renamed(path, from, to).unwrap_or_else(|| path.to_owned());
        self.open = self.open.iter().map(|path| new(path).into()).collect();
        self.kept = self.kept.iter().map(|path| new(path)).collect();
        self.alone = self.alone.take().map(|path| new(&path).into());
    }

    /// Follows undo and redo, and drops what is gone.
    pub fn load(&mut self, show: &Show) {
        let mut changes = std::mem::take(&mut self.changes);
        for change in changes.iter_mut().rev() {
            let (here, there) = match change.is_undone {
                false => (&change.to, &change.from),
                true => (&change.from, &change.to),
            };
            if all_in(show, here).is_empty() && !all_in(show, there).is_empty() {
                self.follow(here, there);
                change.is_undone = !change.is_undone;
            }
        }
        self.changes = changes;
        let is_there = |path: &SharedString| {
            let is_kept = self.kept.iter().any(|kept| renamed(kept, path, path).is_some());
            parent_of(path).is_none() || is_kept || !all_in(show, path).is_empty()
        };
        self.alone = self.alone.take().filter(is_there);
    }
}

/// What goes into another folder together.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Moved {
    /// Their paths. None of them is in another one.
    pub folders: Vec<String>,
    /// Those that are in none of the folders.
    pub functions: BTreeSet<FunctionId>,
}

impl Moved {
    pub fn count(&self) -> usize {
        self.folders.len() + self.functions.len()
    }

    /// The type of everything, unless there are several.
    pub fn kind<'a>(&'a self, show: &'a Show) -> Option<&'a str> {
        let functions = self.functions.iter().filter_map(|id| show.functions.get(id));
        let of_functions = functions.map(|function| kind_of(&function.kind).name);
        let mut kinds = self.folders.iter().map(|path| kind_name(path)).chain(of_functions);
        let first = kinds.next()?;
        kinds.all(|kind| kind == first).then_some(first)
    }

    /// Whether it can go into a folder and is not there already. A folder is for one type, as in QLC+.
    pub fn fits(&self, show: &Show, target: &str) -> bool {
        let goes_into_itself =
            self.folders.iter().any(|folder| renamed(target, folder, folder).is_some());
        let changes = self.folders.iter().any(|folder| parent_of(folder) != Some(target))
            || self
                .functions
                .iter()
                .filter_map(|id| show.functions.get(id))
                .any(|it| path_of(it) != target);
        self.kind(show) == Some(kind_name(target)) && !goes_into_itself && changes
    }

    /// The old and the new path of each folder.
    pub fn paths(&self, target: &str) -> Vec<(String, String)> {
        let to = |folder: &String| format!("{target}{SEPARATOR}{}", name_in(folder));
        self.folders.iter().map(|folder| (folder.clone(), to(folder))).collect()
    }

    pub fn commands(&self, show: &Show, target: &str) -> Vec<Command> {
        let paths = self.paths(target);
        let in_folders = paths.iter().flat_map(|(from, to)| rename(show, from, to));
        let alone = self.functions.iter().filter_map(|id| {
            let folder = folder_of(target).to_owned();
            let function = Function { folder, ..show.functions.get(id)?.clone() };
            Some(Command::PutFunction(*id, function))
        });
        in_folders.chain(alone).collect()
    }
}

struct FolderName {
    name: Entity<InputState>,
    /// The names of the folders beside it.
    others: BTreeSet<String>,
}

impl FolderName {
    fn read(&self, cx: &App) -> Result<String, Option<&'static str>> {
        let name = self.name.read(cx).value().trim().to_owned();
        if name.contains(SEPARATOR) {
            return Err(Some(tr!("A name cannot have a slash")));
        }
        if self.others.contains(&name) {
            return Err(Some(tr!("There is another folder with this name")));
        }
        if name.is_empty() { Err(None) } else { Ok(name) }
    }
}

impl Render for FolderName {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = colours(cx);
        let problem = self.read(cx).err().flatten();
        let name = Input::new(&self.name).aria_label(tr!("Folder name"));
        v_flex()
            .gap_1()
            .child(div().text_sm().text_color(look.ink_muted).child(tr!("Folder name")))
            .child(div().id("folder-name").test_support().child(name))
            // Always there, so that the dialog keeps its size.
            .child(
                div()
                    .id("folder-problem")
                    .h_5()
                    .text_sm()
                    .text_color(look.danger_ink)
                    .children(problem),
            )
    }
}

/// `then` gets a name that none of the `others` has.
pub fn ask_for_name(
    (title, action): (&'static str, &'static str),
    name: &str,
    others: BTreeSet<String>,
    window: &mut Window,
    cx: &mut App,
    then: impl Fn(String, &mut Window, &mut App) + 'static,
) {
    let name = cx.new(|cx| InputState::new(window, cx).default_value(name.to_owned()));
    let form = cx.new(|cx| {
        cx.observe(&name, |_, _, cx| cx.notify()).detach();
        FolderName { name: name.clone(), others }
    });
    let (asked, named) = (form.clone(), form.clone());
    let ready = move |cx: &App| named.read(cx).read(cx).is_ok();
    let width = rems(WIDTH).to_pixels(window.rem_size());
    ask_when(title, form, (action, ready), width, window, cx, move |window, cx| {
        let name = asked.read(cx).read(cx);
        let is_named = name.is_ok();
        if let Ok(name) = name {
            then(name, window, cx);
        }
        is_named
    });
    name.update(cx, |name, cx| {
        name.focus(window, cx);
        name.select_all(window, cx);
    });
}

struct Target {
    chosen: Option<String>,
    field: Entity<ManyChoices<String>>,
    _chosen: Subscription,
}

impl Render for Target {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().id("target-folder").test_support().child(
            Select::new(&self.field)
                .search_placeholder(tr!("Search"))
                .accessibility_label(tr!("Folder")),
        )
    }
}

/// Asks for one of these paths.
pub fn ask_for_folder(
    paths: Vec<String>,
    window: &mut Window,
    cx: &mut App,
    then: impl Fn(&str, &mut App) + 'static,
) {
    let choice =
        |path: String| Choice { title: path.replace(SEPARATOR, " / ").into(), value: path };
    let all = paths.into_iter().map(choice).collect();
    let form = cx.new(|cx| {
        let (field, chosen) = many_choices(all, window, cx, |this: &mut Target, path, _, cx| {
            this.chosen = Some(path);
            cx.notify();
        });
        Target { chosen: None, field, _chosen: chosen }
    });
    let (asked, filled) = (form.clone(), form.clone());
    let ready = move |cx: &App| filled.read(cx).chosen.is_some();
    let width = rems(WIDTH).to_pixels(window.rem_size());
    let action = (tr!("Move"), ready);
    ask_when(tr!("Move to folder"), form.clone(), action, width, window, cx, move |_, cx| {
        let chosen = asked.read(cx).chosen.clone();
        if let Some(path) = &chosen {
            then(path, cx);
        }
        chosen.is_some()
    });
    form.read(cx).field.clone().update(cx, |field, cx| field.focus(window, cx));
}

#[cfg(test)]
mod tests {
    use qlcrs_core::{Blend, FunctionKind, Scene, Speed, Tempo};

    use super::{Command, Folders, Function, FunctionId, Moved, Show, path_of, rename};
    use std::collections::BTreeSet;

    fn function(folder: &str, kind: FunctionKind) -> Function {
        Function {
            name: String::new(),
            folder: folder.into(),
            hidden: false,
            speed: Speed::default(),
            tempo: Tempo::default(),
            blend: Blend::default(),
            kind,
        }
    }

    /// Scenes in "A", "A/B", "AB" and no folder, and a collection in "A".
    fn show() -> Show {
        let scene = |folder| function(folder, FunctionKind::Scene(Scene::default()));
        let collection = function("A", FunctionKind::Collection(Vec::new()));
        let functions = [scene("A"), scene("A/B"), scene("AB"), scene(""), collection];
        Show { functions: (0..).map(FunctionId).zip(functions).collect(), ..Show::default() }
    }

    fn after(mut show: Show, commands: &[Command]) -> Vec<String> {
        show.apply(commands).unwrap();
        show.functions.values().map(path_of).collect()
    }

    #[test]
    fn another_name_takes_along_what_is_in_the_folder() {
        let commands = rename(&show(), "Scene/A", "Scene/C");
        let expected = ["Scene/C", "Scene/C/B", "Scene/AB", "Scene", "Collection/A"];
        assert_eq!(after(show(), &commands), expected);
    }

    #[test]
    fn folders_and_functions_move_together() {
        let moved = Moved { folders: vec!["Scene/A".into()], functions: [FunctionId(3)].into() };
        let expected = ["Scene/AB/A", "Scene/AB/A/B", "Scene/AB", "Scene/AB", "Collection/A"];
        assert_eq!(after(show(), &moved.commands(&show(), "Scene/AB")), expected);
    }

    #[test]
    fn undo_and_redo_take_the_selected_and_empty_folders_along() {
        let mut folders = Folders {
            alone: Some("Scene/A".into()),
            kept: BTreeSet::from(["Scene/A/Empty".into()]),
            ..Folders::default()
        };
        let (before, mut after) = (show(), show());
        after.apply(&rename(&before, "Scene/A", "Scene/C")).unwrap();
        folders.change(&before, vec![("Scene/A".into(), "Scene/C".into())]);
        for (show, path) in [(&after, "Scene/C"), (&before, "Scene/A"), (&after, "Scene/C")] {
            folders.load(show);
            assert_eq!(folders.alone.as_deref(), Some(path));
            assert_eq!(folders.kept, BTreeSet::from([format!("{path}/Empty")]));
        }
        folders.kept.clear();
        folders.load(&Show::default());
        assert_eq!(folders.alone, None);
    }

    #[test]
    fn what_is_gone_does_not_move() {
        let moved = Moved { folders: Vec::new(), functions: [FunctionId(99)].into() };
        assert!(!moved.fits(&show(), "Scene/A"));
        assert!(moved.commands(&show(), "Scene/A").is_empty());
    }

    #[test]
    fn a_folder_takes_its_type_but_not_itself() {
        let folder = Moved { folders: vec!["Scene/A".into()], functions: BTreeSet::new() };
        let fits = |target| folder.fits(&show(), target);
        assert!(fits("Scene/AB"));
        for target in ["Scene", "Scene/A", "Scene/A/B", "Collection/A"] {
            assert!(!fits(target), "{target}");
        }
        let both = Moved { folders: Vec::new(), functions: [FunctionId(3), FunctionId(4)].into() };
        assert!(!both.fits(&show(), "Scene/A"));
    }
}
