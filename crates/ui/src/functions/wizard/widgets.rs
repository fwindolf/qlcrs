//! The widgets that the function wizard can put on the console.

use std::collections::{BTreeMap, BTreeSet};

use qlcrs_core::{
    Area, Border, Button, ButtonAction, ChannelDef, ChannelGroup, ClickAndGo, Colour, Command,
    CueList, FixtureId, FunctionId, Level, PadAxis, PadHead, Page, Pages, Show, Slider,
    SliderDrives, Style, Trigger, Widget, WidgetId, WidgetKind, XyPad, console_pages,
};
use qlcrs_language::tr;

use super::plan::{Choice, FixtureType, Kind, Makes, Palette, heads, mixers, range_places};
use super::ticks::Node;
use crate::console::edits::{frame, home};
use crate::icons::QlcIcon;

/// How the widgets look, and which pages the frames for channels have.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub height: u32,
    pub width: u32,
    pub per_line: u32,
    pub all: bool,
    pub each_fixture: bool,
    pub each_head: bool,
}

/// As in QLC+.
impl Default for Look {
    fn default() -> Self {
        let (height, width, per_line) = (250, 70, 10);
        Self { height, width, per_line, all: true, each_fixture: true, each_head: false }
    }
}

/// A widget that can be ticked, or a frame around others.
pub struct Item {
    /// Widgets on different pages that are ticked together have the same one.
    key: String,
    name: String,
    /// What it says on the console.
    caption: String,
    kind: ItemKind,
}

enum ItemKind {
    Frame {
        solo: bool,
        inside: Vec<Item>,
    },
    Paged {
        all: Option<Vec<Item>>,
        has_heads: bool,
        /// One page for each fixture or head, with its name.
        single: Vec<(String, Vec<Item>)>,
    },
    /// The key of its function, and its colour.
    Button(String, Option<u32>),
    /// The key of its chaser.
    Cues(String),
    Slider {
        channels: Vec<(FixtureId, u16)>,
        colour: ClickAndGo,
        knob: bool,
        follows: bool,
    },
    Pad(Vec<PadHead>),
}

impl Item {
    fn named(key: String, name: String, kind: ItemKind) -> Self {
        Self { key, caption: name.clone(), name, kind }
    }

    fn icon(&self) -> QlcIcon {
        match &self.kind {
            ItemKind::Frame { solo: true, .. } => QlcIcon::SoloFrame,
            ItemKind::Frame { solo: false, .. } | ItemKind::Paged { .. } => QlcIcon::Frame,
            ItemKind::Button(..) => QlcIcon::Button,
            ItemKind::Cues(_) => QlcIcon::CueList,
            ItemKind::Slider { knob: true, .. } => QlcIcon::Knob,
            ItemKind::Slider { knob: false, .. } => QlcIcon::Slider,
            ItemKind::Pad(_) => QlcIcon::XyPad,
        }
    }

    pub fn node(&self) -> Node {
        let nodes = |items: &[Self]| items.iter().map(Self::node).collect::<Vec<_>>();
        let page = |key: &str, name: String, items: &[Self]| Node {
            key: format!("{} {key}", self.key),
            name,
            icon: QlcIcon::Frame,
            inside: nodes(items),
        };
        let inside = match &self.kind {
            ItemKind::Frame { inside, .. } => nodes(inside),
            ItemKind::Paged { all, has_heads, single } => {
                let each = if *has_heads {
                    tr!("Page for each head")
                } else {
                    tr!("Page for each fixture")
                };
                let all = all.iter().map(|items| page("all", tr!("Page “All”").into(), items));
                let each = single.first().map(|(_, items)| page("each", each.into(), items));
                all.chain(each).collect()
            }
            ItemKind::Button(..)
            | ItemKind::Cues(_)
            | ItemKind::Slider { .. }
            | ItemKind::Pad(_) => Vec::new(),
        };
        Node { key: self.key.clone(), name: self.name.clone(), icon: self.icon(), inside }
    }
}

/// All widgets for the functions that are wanted, and for the channels of the fixtures.
pub fn items(choice: &Choice, show: &Show, palettes: &[Palette]) -> Vec<Item> {
    let of_palettes = palettes.iter().map(|palette| of_palette(show, palette));
    let types = choice.types(show);
    let of_channels = types.iter().filter_map(|of| of_channels(show, of, choice.look));
    of_palettes.chain(of_channels).collect()
}

fn of_palette(show: &Show, palette: &Palette) -> Item {
    let (mut inside, mut buttons, mut cues) = (Vec::new(), Vec::new(), Vec::new());
    for planned in &palette.functions {
        let key = planned.key.clone();
        let (into, kind) = match planned.makes {
            Makes::Scene(_) | Makes::Matrix(_) => {
                (&mut buttons, ItemKind::Button(key.clone(), planned.colour))
            }
            Makes::Chaser => (&mut cues, ItemKind::Cues(key.clone())),
        };
        let (name, caption) = (planned.short.clone(), planned.caption.clone());
        into.push(Item { key, name, caption, kind });
    }
    let key = format!("{} {:?}", palette.def.0, palette.kind);
    let name = format!("{} - {}", palette.kind.name(), palette.model);
    let solo = palette.kind == Kind::Animations;
    if solo {
        return Item::named(key, name, ItemKind::Frame { solo, inside: buttons });
    }
    let has_scenes = !buttons.is_empty();
    inside.push(Item::named(
        format!("{key} presets"),
        tr!("Presets solo frame").into(),
        ItemKind::Frame { solo: true, inside: buttons },
    ));
    inside.extend(cues);
    if has_scenes {
        let (name, channels, colour) = match palette.kind {
            Kind::Colours => {
                let mixers = mixers(show, &palette.fixtures);
                let is_cmy = mixers.iter().all(|it| it.is_cmy);
                let channels = mixers
                    .iter()
                    .flat_map(|it| it.parts.iter().flatten().map(|at| (it.fixture, *at)));
                match is_cmy {
                    true => (tr!("Click & Go CMY"), channels.collect(), ClickAndGo::Cmy),
                    false => (tr!("Click & Go RGB"), channels.collect(), ClickAndGo::Rgb),
                }
            }
            Kind::Shutter | Kind::Gobos | Kind::ColourMacros | Kind::Animations => {
                (tr!("Click & Go Macro"), range_places(show, palette), ClickAndGo::Preset)
            }
        };
        let kind = ItemKind::Slider { channels, colour, knob: false, follows: false };
        inside.push(Item::named(format!("{key} slider"), name.into(), kind));
    }
    Item::named(key, name, ItemKind::Frame { solo, inside })
}

/// The fixtures and the head that a page is for.
#[derive(Clone, Copy)]
struct Part<'a> {
    key: &'a str,
    fixtures: &'a [FixtureId],
    head: Option<u16>,
    follows: bool,
}

fn of_channels(show: &Show, of: &FixtureType, look: Look) -> Option<Item> {
    if !(look.all || look.each_fixture || look.each_head) {
        return None;
    }
    let first = show.fixtures.get(of.fixtures.first()?)?;
    let key = format!("{} channels", of.def.0);
    let head_count = show.head_count(first);
    let fixtures: Vec<&[FixtureId]> = match look.each_fixture {
        true => of.fixtures.chunks(1).collect(),
        false => vec![&of.fixtures],
    };
    let by_head = look.each_head && head_count > 1;
    let heads: Vec<_> = if by_head { (0..head_count).map(Some).collect() } else { vec![None] };
    let all =
        Part { key: &format!("{key} all"), fixtures: &of.fixtures, head: None, follows: false };
    let kind = if fixtures.len() * heads.len() < 2 {
        ItemKind::Frame { solo: false, inside: controls(show, all) }
    } else {
        let each = format!("{key} each");
        let pages =
            fixtures.iter().flat_map(|fixtures| heads.iter().map(move |head| (fixtures, head)));
        let single = pages.map(|(fixtures, &head)| {
            let fixture = fixtures.first().filter(|_| look.each_fixture);
            let fixture = fixture.and_then(|id| show.fixtures.get(id)).map(|it| it.name.clone());
            let head_name = head.map(|head| tr!("Head {number}", number = u32::from(head) + 1));
            let name = fixture.into_iter().chain(head_name).collect::<Vec<_>>().join(", ");
            (name, controls(show, Part { key: &each, fixtures, head, follows: look.all }))
        });
        let all = look.all.then(|| controls(show, all));
        ItemKind::Paged { all, has_heads: by_head, single: single.collect() }
    };
    let item = Item::named(key, tr!("Channels - {model}", model = of.model), kind);
    let has_any = !item.node().inside.iter().all(|node| {
        // A page without channels has nothing to tick.
        matches!(item.kind, ItemKind::Paged { .. }) && node.inside.is_empty()
    });
    has_any.then_some(item)
}

/// Where the channels are that do the same as `channel` of the first head.
fn same_channels(show: &Show, part: Part, channel: &ChannelDef) -> Vec<(FixtureId, u16)> {
    let mut found = BTreeSet::new();
    for id in part.fixtures {
        let Some(fixture) = show.fixtures.get(id) else { continue };
        let def = show.definitions.get(&fixture.def);
        let mode = def.and_then(|def| def.mode(&fixture.mode));
        let (Some(channels), Some(mode)) = (show.channels(fixture), mode) else { continue };
        let Some(at) = channels.iter().position(|it| it.name == channel.name) else { continue };
        let at = at as u16;
        let in_head = mode.heads.first().and_then(|head| head.iter().position(|it| *it == at));
        let Some(in_head) = in_head else {
            found.insert((*id, at));
            continue;
        };
        let heads = mode.heads.iter().enumerate();
        let heads = heads.filter(|(head, _)| part.head.is_none_or(|it| usize::from(it) == *head));
        found.extend(heads.filter_map(|(_, head)| Some((*id, *head.get(in_head)?))));
    }
    found.into_iter().collect()
}

/// A slider or pad for each channel of the first head, and for those of no head unless it is for one head.
fn controls(show: &Show, part: Part) -> Vec<Item> {
    let first = part.fixtures.first().and_then(|id| show.fixtures.get(id));
    let Some((fixture, channels)) = first.and_then(|it| Some((it, show.channels(it)?))) else {
        return Vec::new();
    };
    let mode = show.definitions.get(&fixture.def).and_then(|def| def.mode(&fixture.mode));
    let heads_of_mode = mode.map_or(&[][..], |mode| &mode.heads);
    let own = heads_of_mode.first().into_iter().flatten().copied();
    let others = 0..channels.len() as u16;
    let others = others.filter(|_| part.head.is_none());
    let others = others.filter(|at| !heads_of_mode.iter().flatten().any(|it| it == at));
    let order: Vec<&ChannelDef> =
        own.chain(others).filter_map(|at| channels.get(usize::from(at)).copied()).collect();
    let rgb = [Colour::Red, Colour::Green, Colour::Blue];
    let mixing = order.iter().copied().filter(|it| {
        it.group == ChannelGroup::Intensity && it.colour.is_some_and(|it| rgb.contains(&it))
    });
    let mixing: Vec<_> = mixing.collect();
    let has_rgb = rgb.iter().all(|colour| mixing.iter().any(|it| it.colour == Some(*colour)));
    let moves = [ChannelGroup::Pan, ChannelGroup::Tilt]
        .iter()
        .all(|group| order.iter().any(|it| it.group == *group));
    let slider =
        |channels, colour, knob| ItemKind::Slider { channels, colour, knob, follows: part.follows };
    let (mut items, mut has_pad, mut has_mix) = (Vec::new(), false, false);
    for channel in order {
        let places = || same_channels(show, part, channel);
        let group = channel.group.name();
        let (name, kind) = match (channel.group, channel.colour) {
            (ChannelGroup::Pan | ChannelGroup::Tilt, _) => {
                if !moves || std::mem::replace(&mut has_pad, true) {
                    continue;
                }
                let heads = heads(show, part.fixtures).into_iter();
                let heads = heads.filter(|(_, at, _)| part.head.is_none_or(|head| head == *at));
                let axis = PadAxis::default();
                let heads =
                    heads.map(|(fixture, head, _)| PadHead { fixture, head, x: axis, y: axis });
                (tr!("XY pad").into(), ItemKind::Pad(heads.collect()))
            }
            (ChannelGroup::Intensity, Some(Colour::Red | Colour::Green | Colour::Blue))
                if has_rgb =>
            {
                if std::mem::replace(&mut has_mix, true) {
                    continue;
                }
                let all = mixing.iter().flat_map(|it| same_channels(show, part, it));
                (tr!("RGB - Click & Go").into(), slider(all.collect(), ClickAndGo::Rgb, false))
            }
            (ChannelGroup::Intensity, _) => {
                let kind = slider(places(), ClickAndGo::Nothing, false);
                (format!("{} - {group}", channel.name), kind)
            }
            (ChannelGroup::Speed, _) => {
                let kind = slider(places(), ClickAndGo::Preset, true);
                (format!("{} - {group}", channel.name), kind)
            }
            _ => {
                let kind = slider(places(), ClickAndGo::Preset, false);
                (tr!("{name} - Click & Go", name = channel.name), kind)
            }
        };
        // The unit has no place on a narrow slider.
        let caption = name.split(" - ").next().unwrap_or(&name).to_owned();
        items.push(Item { key: format!("{} {name}", part.key), name, caption, kind });
    }
    items
}

/// Around the widgets in a frame, and between them.
const GAP: u32 = 10;
/// Where the first widget is, below the header.
const TOP: u32 = 40;
/// Wide enough for the names of all patterns.
const BUTTON: (u32, u32) = (90, 50);
const CUES_WIDTH: u32 = 300;
/// The buttons in a solo frame have lines of this many.
const SOLO_LINE: u32 = 4;
/// A frame is never smaller.
const LEAST: (u32, u32) = (100, 50);

struct Maker<'a> {
    choice: &'a Choice,
    functions: &'a BTreeMap<String, FunctionId>,
    next: u32,
    widgets: Vec<(WidgetId, Widget)>,
}

/// Puts the widgets that are ticked side by side below everything that is on the console already, where
/// QLC+ 4 would cover it.
pub fn make(
    choice: &Choice,
    show: &Show,
    palettes: &[Palette],
    functions: &BTreeMap<String, FunctionId>,
) -> Vec<Command> {
    let first = show.next_widget_id();
    let page = console_pages(&show.console).first().copied();
    let parent = page.unwrap_or(first);
    let next = if page.is_some() { first.0 } else { first.0 + 1 };
    let there =
        || show.console.values().filter(|it| it.parent == page && it.page == 0 && page.is_some());
    let end = there().map(|it| it.area.y.saturating_add_unsigned(it.area.height)).max();
    let y = end.map_or(GAP as i32, |end| end.max(0) + GAP as i32);
    let layers = there().map(|it| it.layer + 1).max().unwrap_or(0)..;
    let mut maker = Maker { choice, functions, next, widgets: Vec::new() };
    let mut x = GAP;
    for (item, layer) in items(choice, show, palettes).iter().zip(layers) {
        let size = maker.put(item, Spot { parent, page: 0, layer, x: x as i32, y });
        x += size.map_or(0, |(width, _)| width + GAP);
    }
    let base = (page.is_none() && !maker.widgets.is_empty()).then(|| (first, home()));
    base.into_iter()
        .chain(maker.widgets)
        .map(|(id, widget)| Command::PutWidget(id, widget))
        .collect()
}

/// How many widgets [`make`] adds.
pub fn count(choice: &Choice, show: &Show, palettes: &[Palette]) -> usize {
    make(choice, show, palettes, &BTreeMap::new()).len()
}

#[derive(Clone, Copy)]
struct Spot {
    parent: WidgetId,
    page: u16,
    layer: u32,
    x: i32,
    y: i32,
}

impl Maker<'_> {
    /// Gives the size. `None` if nothing of it is ticked.
    fn put(&mut self, item: &Item, spot: Spot) -> Option<(u32, u32)> {
        let Look { height, width, .. } = self.choice.look;
        let is_frame = matches!(item.kind, ItemKind::Frame { .. } | ItemKind::Paged { .. });
        if !is_frame && !self.choice.widgets.contains(&item.key) {
            return None;
        }
        let id = WidgetId(self.next);
        self.next += 1;
        let at = self.widgets.len();
        let function = |key: &String| self.functions.get(key).copied();
        let mut style = Style { border: Border::Sunken, ..Style::default() };
        let (size, kind) = match &item.kind {
            ItemKind::Frame { solo, inside } => {
                let size = self.fill(inside, id, 0, *solo);
                (size, WidgetKind::Frame(frame(*solo)))
            }
            ItemKind::Paged { all, single, .. } => {
                let all = all.iter().map(|items| (tr!("All"), items));
                let single = single.iter().map(|(name, items)| (name.as_str(), items));
                let (mut pages, mut size) = (Vec::new(), None);
                for (name, items) in all.chain(single) {
                    if let Some((width, height)) = self.fill(items, id, pages.len() as u16, false) {
                        pages.push(Page { name: name.into(), ..Page::default() });
                        let (most_width, most_height) = size.unwrap_or(LEAST);
                        size = Some((width.max(most_width), height.max(most_height)));
                    }
                }
                let pages = Some(Pages { pages, ..Pages::default() });
                let kind = WidgetKind::Frame(qlcrs_core::Frame { pages, ..frame(false) });
                (size, kind)
            }
            ItemKind::Button(key, colour) => {
                style = Style { background: *colour, border: Border::None, ..style };
                let action = ButtonAction::Toggle { function: function(key), level: None };
                let button = Button { action, trigger: Trigger::default(), icon: None };
                (Some(BUTTON), WidgetKind::Button(button))
            }
            ItemKind::Cues(key) => {
                let cues = CueList { function: function(key), ..CueList::default() };
                (Some((CUES_WIDTH, height)), WidgetKind::CueList(cues))
            }
            ItemKind::Slider { channels, colour, knob, follows } => {
                // In this order they also come back from a file.
                let channels: BTreeSet<_> = channels.iter().copied().collect();
                let level = Level {
                    channels: channels.into_iter().collect(),
                    low: 0,
                    high: 255,
                    value: 0,
                    follows: follows.then(Trigger::default),
                    colour: *colour,
                };
                let slider = Slider {
                    drives: SliderDrives::Level(level),
                    trigger: Trigger::default(),
                    knob: *knob,
                    inverted: false,
                    percent: false,
                    catch: false,
                };
                (Some((width, height)), WidgetKind::Slider(slider))
            }
            ItemKind::Pad(heads) => {
                let pad = XyPad { heads: heads.clone(), ..XyPad::default() };
                (Some((height, height)), WidgetKind::XyPad(pad))
            }
        };
        let (width, height) = size?;
        let Spot { parent, page, layer, x, y } = spot;
        let area = Area { x, y, width, height };
        let caption = item.caption.clone();
        let widget = Widget { parent: Some(parent), page, layer, caption, area, style, kind };
        // A frame comes before what is in it.
        self.widgets.insert(at, (id, widget));
        Some((width, height))
    }

    /// Puts what is ticked into a page of a frame, in lines. Gives the size that the frame needs.
    fn fill(
        &mut self,
        items: &[Item],
        parent: WidgetId,
        page: u16,
        solo: bool,
    ) -> Option<(u32, u32)> {
        let per_line = if solo { SOLO_LINE } else { self.choice.look.per_line.max(1) };
        let (mut x, mut y, mut line, mut count) = (GAP, TOP, 0, 0);
        let mut size = LEAST;
        for item in items {
            let spot = Spot { parent, page, layer: count, x: x as i32, y: y as i32 };
            let Some((width, height)) = self.put(item, spot) else { continue };
            size = (size.0.max(x + width + GAP), size.1.max(y + height + GAP));
            line = line.max(height);
            count += 1;
            if count % per_line == 0 {
                (x, y, line) = (GAP, y + line + GAP, 0);
            } else {
                x += width + GAP;
            }
        }
        (count > 0).then_some(size)
    }
}
