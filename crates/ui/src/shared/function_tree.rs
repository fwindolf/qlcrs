//! The functions sorted by type and folder, as in QLC+.

use std::collections::BTreeMap;

use qlcrs_core::{Function, FunctionId, FunctionKind, Show};
use qlcrs_language::{text, translate};

use crate::icons::QlcIcon;

pub struct Kind {
    /// In English, because folders and settings are kept with it.
    pub name: &'static str,
    pub icon: QlcIcon,
}

impl Kind {
    pub fn label(&self) -> &'static str {
        translate(self.name)
    }
}

pub fn kind_of(kind: &FunctionKind) -> Kind {
    let (name, icon) = match kind {
        FunctionKind::Scene(_) => (text!("Scene"), QlcIcon::Scene),
        FunctionKind::Chaser(_) => (text!("Chaser"), QlcIcon::Chaser),
        FunctionKind::Sequence(_) => (text!("Sequence"), QlcIcon::Sequence),
        FunctionKind::Efx(_) => (text!("EFX"), QlcIcon::Efx),
        FunctionKind::Collection(_) => (text!("Collection"), QlcIcon::Collection),
        FunctionKind::Matrix(_) => (text!("RGB Matrix"), QlcIcon::Matrix),
        FunctionKind::Timeline(_) => (text!("Show"), QlcIcon::Show),
        FunctionKind::Script(_) => (text!("Script"), QlcIcon::Script),
        FunctionKind::Audio(_) => (text!("Audio"), QlcIcon::Audio),
        FunctionKind::Video(_) => (text!("Video"), QlcIcon::Video),
    };
    Kind { name, icon }
}

/// The types that the show has functions of, each with one of them.
pub fn kinds_of(show: &Show) -> impl Iterator<Item = (Kind, &FunctionKind)> {
    let listed = || show.functions.values().filter(|function| !function.hidden);
    KINDS.iter().filter_map(move |&name| {
        let function = listed().find(|function| kind_of(&function.kind).name == name)?;
        Some((kind_of(&function.kind), &function.kind))
    })
}

/// In the order of QLC+.
const KINDS: [&str; 10] = [
    "Scene",
    "Chaser",
    "Sequence",
    "EFX",
    "Collection",
    "RGB Matrix",
    "Show",
    "Script",
    "Audio",
    "Video",
];

/// Between a type, its folders and their subfolders.
pub const SEPARATOR: char = '/';

/// A type or folder with everything in it.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Folder {
    /// The type and all folders down to this one, such as `Scene/Church/Left`.
    pub path: String,
    pub name: String,
    pub folders: Vec<Folder>,
    /// By name.
    pub functions: Vec<FunctionId>,
}

impl Folder {
    /// All functions in it, also those in its folders.
    pub fn all(&self) -> Vec<FunctionId> {
        let deeper = self.folders.iter().flat_map(Folder::all);
        deeper.chain(self.functions.iter().copied()).collect()
    }
}

/// How a function is called where it is listed.
pub fn name_of(id: FunctionId, function: &Function) -> String {
    match function.name.trim() {
        "" => format!("{} {}", kind_of(&function.kind).label(), id.0),
        name => name.to_owned(),
    }
}

/// The functions with all words of the search in their name, in any order. Types and folders
/// without one are left out.
pub fn functions_by_type(show: &Show, search: &str) -> Vec<Folder> {
    wanted_by_type(show, search, |_, _| true)
}

/// Like [`functions_by_type`], but only those that are wanted.
pub fn wanted_by_type(
    show: &Show,
    search: &str,
    wanted: impl Fn(FunctionId, &Function) -> bool,
) -> Vec<Folder> {
    let search = search.to_lowercase();
    let mut fitting: Vec<_> = (show.functions.iter())
        .filter(|&(&id, function)| !function.hidden && wanted(id, function))
        .map(|(&id, function)| (name_of(id, function).to_lowercase(), id, function))
        .filter(|(name, ..)| search.split_whitespace().all(|word| name.contains(word)))
        .collect();
    fitting.sort_by(|(a, a_id, _), (b, b_id, _)| (a, a_id).cmp(&(b, b_id)));
    let mut kinds: BTreeMap<usize, Folder> = BTreeMap::new();
    for (_, id, function) in fitting {
        let name = kind_of(&function.kind).name;
        let place = KINDS.iter().position(|kind| *kind == name).unwrap_or(KINDS.len());
        let mut folder = kinds.entry(place).or_insert_with(|| Folder {
            path: name.into(),
            name: name.into(),
            ..Folder::default()
        });
        for part in function.folder.split(SEPARATOR).filter(|part| !part.is_empty()) {
            folder = subfolder(folder, part);
        }
        folder.functions.push(id);
    }
    kinds.into_values().collect()
}

/// Adds folders without functions, given by their paths. Their types have to be there.
pub fn add_folders<'a>(kinds: &mut [Folder], paths: impl IntoIterator<Item = &'a String>) {
    for path in paths {
        let mut parts = path.split(SEPARATOR);
        let kind = parts.next();
        if let Some(kind) = kinds.iter_mut().find(|folder| Some(&*folder.name) == kind) {
            parts.fold(kind, |folder, part| subfolder(folder, part));
        }
    }
}

fn subfolder<'a>(folder: &'a mut Folder, name: &str) -> &'a mut Folder {
    let key = |name: &str| (name.to_lowercase(), name.to_owned());
    let place = folder.folders.binary_search_by_key(&key(name), |folder| key(&folder.name));
    let index = place.unwrap_or_else(|index| {
        let path = format!("{}{SEPARATOR}{name}", folder.path);
        folder.folders.insert(index, Folder { path, name: name.into(), ..Folder::default() });
        index
    });
    &mut folder.folders[index]
}

#[cfg(test)]
mod tests {
    use qlcrs_core::{Blend, Scene, Speed, Tempo};

    use super::*;

    fn function(name: &str, folder: &str, kind: FunctionKind) -> Function {
        Function {
            name: name.into(),
            folder: folder.into(),
            hidden: false,
            speed: Speed::default(),
            tempo: Tempo::default(),
            blend: Blend::default(),
            kind,
        }
    }

    fn scene(name: &str, folder: &str) -> Function {
        function(name, folder, FunctionKind::Scene(Scene::default()))
    }

    /// The paths of all folders and the numbers of the functions in each.
    fn outline(functions: Vec<Function>, search: &str) -> Vec<(String, Vec<u32>)> {
        fn add(folder: &Folder, outline: &mut Vec<(String, Vec<u32>)>) {
            let ids = folder.functions.iter().map(|id| id.0).collect();
            outline.push((folder.path.clone(), ids));
            folder.folders.iter().for_each(|folder| add(folder, outline));
        }
        let functions = (0..).map(FunctionId).zip(functions).collect();
        let show = Show { functions, ..Show::default() };
        let mut outline = Vec::new();
        functions_by_type(&show, search).iter().for_each(|kind| add(kind, &mut outline));
        outline
    }

    #[test]
    fn folders_are_below_their_type() {
        let functions = vec![
            function("All", "", FunctionKind::Collection(Vec::new())),
            scene("warm", "Stage/left"),
            scene("Blue", "Stage/left"),
            scene("Top", ""),
            scene("Red", "Stage/Back"),
            Function { hidden: true, ..scene("Bound", "") },
        ];
        let expected = [
            ("Scene", vec![3]),
            ("Scene/Stage", vec![]),
            ("Scene/Stage/Back", vec![4]),
            ("Scene/Stage/left", vec![2, 1]),
            ("Collection", vec![0]),
        ];
        assert_eq!(outline(functions, ""), expected.map(|(path, ids)| (path.into(), ids)));
    }

    #[test]
    fn a_search_finds_words_in_any_order() {
        let functions =
            || vec![scene("Front blue red", "A"), scene("Front blue", "B"), scene("", "")];
        let found = |search| -> Vec<u32> {
            outline(functions(), search).into_iter().flat_map(|(_, ids)| ids).collect()
        };
        assert_eq!(found("RED front"), [0]);
        assert_eq!(found("scene"), [2], "without a name, it is found by its type");
        assert_eq!(outline(functions(), "green"), []);
    }
}
