//! How an agent names what is in a show: by its name, or by a reference such as `function:12`, which is always clear.

use std::collections::BTreeSet;
use std::fmt;

use qlcrs_core::{
    CentralColourId, DefKey, FixtureId, FunctionId, GroupId, PaletteId, Part, Show, Widget,
    WidgetId, WidgetKind,
};

/// In an answer that asks for a clear reference.
const MOST_CANDIDATES: usize = 10;

/// What an agent can find and change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    FixtureType,
    Fixture,
    Group,
    Palette,
    CentralColour,
    Function,
    Widget,
    Universe,
    Controller,
    Surface,
}

impl Kind {
    pub const ALL: [Self; 10] = [
        Self::FixtureType,
        Self::Fixture,
        Self::Group,
        Self::Palette,
        Self::CentralColour,
        Self::Function,
        Self::Widget,
        Self::Universe,
        Self::Controller,
        Self::Surface,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::FixtureType => "fixture_type",
            Self::Fixture => "fixture",
            Self::Group => "group",
            Self::Palette => "palette",
            Self::CentralColour => "central_colour",
            Self::Function => "function",
            Self::Widget => "widget",
            Self::Universe => "universe",
            Self::Controller => "controller",
            Self::Surface => "surface",
        }
    }

    /// `None` for what an agent does not see as an item, such as the tempo.
    pub fn of(part: &Part) -> Option<Self> {
        Some(match part {
            Part::Definition(_) => Self::FixtureType,
            Part::Fixture(_) => Self::Fixture,
            Part::Group(_) => Self::Group,
            Part::Palette(_) => Self::Palette,
            Part::CentralColour(_) => Self::CentralColour,
            Part::Function(_) => Self::Function,
            Part::Widget(_) => Self::Widget,
            Part::Universe(_) => Self::Universe,
            Part::Layout(_) => Self::Controller,
            Part::Surface(_) => Self::Surface,
            _ => return None,
        })
    }

    pub fn items(self, show: &Show) -> Vec<Part> {
        match self {
            Self::FixtureType => show.definitions.keys().cloned().map(Part::Definition).collect(),
            Self::Fixture => show.fixtures.keys().copied().map(Part::Fixture).collect(),
            Self::Group => show.groups.keys().copied().map(Part::Group).collect(),
            Self::Palette => show.palettes.keys().copied().map(Part::Palette).collect(),
            Self::CentralColour => {
                show.central_colours.keys().copied().map(Part::CentralColour).collect()
            }
            Self::Function => show.functions.keys().copied().map(Part::Function).collect(),
            Self::Widget => show.console.keys().copied().map(Part::Widget).collect(),
            Self::Universe => show.universe_range().map(Part::Universe).collect(),
            Self::Controller => show.layouts.keys().cloned().map(Part::Layout).collect(),
            Self::Surface => show.surfaces.keys().cloned().map(Part::Surface).collect(),
        }
    }

    fn part(self, number: &str) -> Option<Part> {
        match self {
            Self::FixtureType => return Some(Part::Definition(DefKey(number.into()))),
            Self::Controller => return Some(Part::Layout(number.into())),
            Self::Surface => return Some(Part::Surface(number.into())),
            _ => {}
        }
        let number: u32 = number.parse().ok()?;
        Some(match self {
            Self::FixtureType | Self::Controller | Self::Surface => return None,
            Self::Fixture => Part::Fixture(FixtureId(number)),
            Self::Group => Part::Group(GroupId(number)),
            Self::Palette => Part::Palette(PaletteId(number)),
            Self::CentralColour => Part::CentralColour(CentralColourId(number)),
            Self::Function => Part::Function(FunctionId(number)),
            Self::Widget => Part::Widget(WidgetId(number)),
            Self::Universe => Part::Universe(u16::try_from(number.checked_sub(1)?).ok()?),
        })
    }
}

/// The more exact kind of an item, such as `scene` or `button`.
pub fn kind_of(show: &Show, part: &Part) -> Option<&'static str> {
    Some(match part {
        Part::InSpare(_) => widget_kind(widget_in_spare(show, part)?),
        Part::Function(id) => function_kind(show.functions.get(id)?.kind.name()),
        Part::Widget(id) => widget_kind(show.console.get(id)?),
        part => Kind::of(part)?.name(),
    })
}

fn widget_kind(widget: &Widget) -> &'static str {
    match &widget.kind {
        WidgetKind::Frame(frame) if frame.solo.is_some() => "solo_frame",
        WidgetKind::Frame(_) => "frame",
        WidgetKind::Button(_) => "button",
        WidgetKind::Slider(_) => "slider",
        WidgetKind::SpeedDial(_) => "speed_dial",
        WidgetKind::CueList(_) => "cue_list",
        WidgetKind::XyPad(_) => "xy_pad",
        WidgetKind::Clock(_) => "clock",
        WidgetKind::AudioTriggers(_) => "audio_triggers",
        WidgetKind::Matrix(_) => "animation",
        WidgetKind::Label => "label",
    }
}

/// A widget of the console that is not in use. An agent is told of it, but cannot name it.
fn widget_in_spare<'a>(show: &'a Show, part: &Part) -> Option<&'a Widget> {
    let Part::InSpare(part) = part else { return None };
    let Part::Widget(id) = &**part else { return None };
    show.spare.as_ref()?.widgets.get(id)
}

/// The name of QLC+ in the spelling of the other kinds.
fn function_kind(name: &str) -> &'static str {
    match name {
        "Scene" => "scene",
        "Collection" => "collection",
        "Chaser" => "chaser",
        "Sequence" => "sequence",
        "EFX" => "efx",
        "RGBMatrix" => "rgb_matrix",
        "Show" => "show",
        "Audio" => "audio",
        "Video" => "video",
        _ => "script",
    }
}

pub fn name_of(show: &Show, part: &Part) -> Option<String> {
    Some(match part {
        Part::Definition(key) => show.definitions.get(key)?.title(),
        Part::Fixture(id) => show.fixtures.get(id)?.name.clone(),
        Part::Group(id) => show.groups.get(id)?.name.clone(),
        Part::Palette(id) => show.palettes.get(id)?.name.clone(),
        Part::CentralColour(id) => show.central_colours.get(id)?.name.clone(),
        Part::Function(id) => show.functions.get(id)?.name.clone(),
        Part::Widget(id) => show.console.get(id)?.caption.clone(),
        Part::InSpare(_) => widget_in_spare(show, part)?.caption.clone(),
        Part::Universe(id) => show.universe_name(*id),
        Part::Layout(name) if show.layouts.contains_key(name) => name.clone(),
        Part::Surface(name) if show.surfaces.contains_key(name) => name.clone(),
        _ => return None,
    })
}

/// A reference with the name behind it, such as `function:12 (Warm)`. [`find`] understands it, too.
pub struct Label<'a>(pub &'a Show, pub &'a Part);

impl fmt::Display for Label<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self(show, part) = self;
        match Kind::of(part) {
            Some(kind) => write!(f, "{}:", kind.name())?,
            None => write!(f, "{part}")?,
        }
        match part {
            Part::Definition(key) => return write!(f, "{}", key.0),
            Part::Layout(name) | Part::Surface(name) => return write!(f, "{name}"),
            Part::Fixture(FixtureId(id))
            | Part::Group(GroupId(id))
            | Part::Palette(PaletteId(id))
            | Part::CentralColour(CentralColourId(id))
            | Part::Function(FunctionId(id))
            | Part::Widget(WidgetId(id)) => write!(f, "{id}")?,
            Part::Universe(id) => write!(f, "{}", u32::from(*id) + 1)?,
            _ => {}
        }
        match name_of(show, part) {
            Some(name) if !name.is_empty() => write!(f, " ({name})"),
            _ => Ok(()),
        }
    }
}

/// The item that a text means. `new` are those of the same edit, which `new:<name>` tells from the others. Fails with
/// what the text could mean instead.
pub fn find(show: &Show, new: &BTreeSet<Part>, text: &str, kinds: &[Kind]) -> Result<Part, String> {
    if let Some((prefix, rest)) = text.split_once(':')
        && let Some(kind) = Kind::ALL.into_iter().find(|kind| kind.name() == prefix)
        && let Some(part) = kind.part(match kind {
            Kind::FixtureType | Kind::Controller | Kind::Surface => rest,
            _ => rest.split_once(' ').map_or(rest, |(number, _)| number),
        })
    {
        let is_there = match part {
            Part::Universe(id) => show.universe_range().contains(&id),
            _ => show.has(&part),
        };
        return match is_there {
            true if kinds.contains(&kind) => Ok(part),
            true => Err(format!("{text} does not fit here. This has to be a {}.", list(kinds))),
            false => Err(format!("There is no {prefix}:{rest}.")),
        };
    }
    let (wanted, only_new) = match text.strip_prefix("new:") {
        Some(name) => (name, true),
        None => (text, false),
    };
    let parts: Vec<Part> = kinds.iter().flat_map(|kind| kind.items(show)).collect();
    let named = |is_it: &dyn Fn(&str) -> bool| -> Vec<&Part> {
        let parts = parts.iter().filter(|part| !only_new || new.contains(part));
        parts.filter(|part| name_of(show, part).is_some_and(|name| is_it(&name))).collect()
    };
    let mut found = named(&|name| name == wanted);
    let lower = wanted.to_lowercase();
    if found.is_empty() {
        found = named(&|name| name.to_lowercase() == lower);
    }
    let labels = |found: &[&Part]| {
        let all = found.iter().take(MOST_CANDIDATES);
        all.map(|part| Label(show, part).to_string()).collect::<Vec<_>>().join(", ")
    };
    match found[..] {
        [part] => Ok(part.clone()),
        [] => {
            let similar = named(&|name| {
                let name = name.to_lowercase();
                !name.is_empty() && (name.contains(&lower) || lower.contains(&name))
            });
            let hint = match similar.is_empty() {
                true => "Look for it with `find`. What is new in an edit has to come before what \
                         uses it."
                    .into(),
                false => format!("Similar: {}.", labels(&similar)),
            };
            Err(format!("There is no {} called \"{wanted}\". {hint}", list(kinds)))
        }
        _ => Err(format!(
            "\"{wanted}\" can be {} things: {}. Use the reference.",
            found.len(),
            labels(&found)
        )),
    }
}

fn list(kinds: &[Kind]) -> String {
    if kinds.len() == Kind::ALL.len() {
        return "item".into();
    }
    kinds.iter().map(|kind| kind.name()).collect::<Vec<_>>().join(" or ")
}
