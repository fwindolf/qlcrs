//! Edits of the console, as the commands that the engine applies in one step.

use std::collections::{BTreeMap, BTreeSet};

use qlcrs_core::{
    Area, AudioTriggers, BandScale, Border, Button, ButtonAction, Clock, ClockKind, Command,
    ConsoleSize, CueList, DialPart, Elsewhere, Frame, MatrixPart, MatrixWidget, Show, Slider,
    SliderDrives, Solo, SpeedDial, Style, Trigger, Widget, WidgetId, WidgetKind, XyPad,
};
use qlcrs_language::tr;

use super::widgets::is_page;

/// Positions and sizes are multiples of this, as in QLC+.
pub const GRID: i32 = 5;
/// What can still be grabbed.
pub const LEAST: i32 = 2 * GRID;

/// How large the console is, or its open page if each has a size of its own.
pub fn size_now(show: &Show, page: Option<WidgetId>) -> ConsoleSize {
    let page = page.and_then(|page| show.console.get(&page));
    page.map_or(show.console_size, |page| ConsoleSize {
        width: page.area.width,
        height: page.area.height,
    })
}

/// Gives it this size.
pub fn resize(show: &Show, page: Option<WidgetId>, size: ConsoleSize) -> Option<Command> {
    let Some(page) = page else { return Some(Command::SetConsoleSize(size)) };
    let mut widget = show.console.get(&page)?.clone();
    (widget.area.width, widget.area.height) = (size.width, size.height);
    Some(Command::PutWidget(page, widget))
}

/// What the toolbar adds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum New {
    Button,
    Slider,
    Knob,
    Dial,
    Pad,
    Cues,
    Clock,
    Frame,
    SoloFrame,
    Label,
    Triggers,
    Animation,
}

impl New {
    /// The name that the settings keep it under.
    pub fn key(self) -> &'static str {
        match self {
            Self::Button => "button",
            Self::Slider => "slider",
            Self::Knob => "knob",
            Self::Dial => "dial",
            Self::Pad => "pad",
            Self::Cues => "cue-list",
            Self::Clock => "clock",
            Self::Frame => "frame",
            Self::SoloFrame => "solo-frame",
            Self::Label => "label",
            Self::Triggers => "audio-triggers",
            Self::Animation => "animation",
        }
    }

    /// The size in QLC+ 4.
    pub fn usual_size(self) -> (u32, u32) {
        match self {
            Self::Button => (50, 50),
            Self::Slider => (60, 200),
            Self::Knob => (60, 90),
            Self::Dial => (200, 175),
            Self::Pad => (230, 230),
            Self::Cues => (300, 240),
            Self::Clock => (150, 50),
            Self::Frame | Self::SoloFrame => (200, 200),
            Self::Label => (100, 30),
            Self::Triggers => (300, 200),
            Self::Animation => (160, 120),
        }
    }
}

/// Where new widgets go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub frame: Option<WidgetId>,
    pub page: u16,
    pub at: (i32, i32),
}

/// Rounds down to a grid.
fn snap(length: i32, grid: i32) -> i32 {
    length.div_euclid(grid) * grid
}

/// The layer in front of everything else in a frame.
fn front(show: &Show, frame: Option<WidgetId>) -> u32 {
    let inside = show.console.values().filter(|widget| widget.parent == frame);
    inside.map(|widget| widget.layer + 1).max().unwrap_or(0)
}

/// New solo frames of QLC+ 5 stop what something else has started, and new audio triggers hear
/// differently.
pub fn suit_qlc5(commands: &mut [Command]) {
    for command in commands {
        let Command::PutWidget(_, widget) = command else { continue };
        match &mut widget.kind {
            WidgetKind::Frame(Frame { solo: Some(solo), .. }) => solo.elsewhere = Elsewhere::Stops,
            WidgetKind::AudioTriggers(triggers) => triggers.scale = BandScale::Decibels,
            _ => {}
        }
    }
}

pub fn frame(solo: bool) -> Frame {
    Frame { solo: solo.then(Solo::default), ..Frame::default() }
}

fn dial() -> SpeedDial {
    use DialPart::{Dial, Hours, Milliseconds, Minutes, PlusMinus, Seconds, Tap};
    let parts = [PlusMinus, Dial, Tap, Hours, Minutes, Seconds, Milliseconds];
    SpeedDial { range: (0, 10_000), parts: parts.into(), ..SpeedDial::default() }
}

/// The frame around everything, which each project of QLC+ 4 has.
pub fn home() -> Widget {
    let frame = Frame { show_header: false, ..frame(false) };
    Widget {
        parent: None,
        page: 0,
        layer: 0,
        caption: String::new(),
        area: Area::default(),
        style: Style::default(),
        kind: WidgetKind::Frame(frame),
    }
}

/// Where the room for widgets begins, which is below the header.
fn top(show: &Show, frame: Option<WidgetId>) -> i32 {
    let frame = frame.and_then(|id| show.console.get(&id)?.frame());
    if frame.is_some_and(|frame| frame.show_header) { HEADER as i32 } else { 0 }
}

/// The next place where no other widget begins, so that none is hidden below a new one.
pub fn free_place(show: &Show, place: Place) -> Place {
    const STEP: i32 = 2 * GRID;
    let is_taken = |(x, y): (i32, i32)| {
        show.console.values().any(|widget| {
            let area = widget.area;
            (widget.parent, widget.page) == (place.frame, place.page) && (area.x, area.y) == (x, y)
        })
    };
    let (x, y) = (snap(place.at.0, GRID), snap(place.at.1, GRID).max(top(show, place.frame)));
    // At the edge of the frame, all of them would end up at the same place anyway.
    let mut steps = (0..show.console.len() as i32).map(|step| (x + step * STEP, y + step * STEP));
    Place { at: steps.find(|at| !is_taken(*at)).unwrap_or((x, y)), ..place }
}

/// The name of a new animation.
pub fn animation_name(id: WidgetId) -> String {
    tr!("Animation {id}", id = id.0)
}

/// A new widget, with the name it has in QLC+ 4.
pub fn new(
    show: &Show,
    kind: New,
    (width, height): (u32, u32),
    place: Place,
) -> (WidgetId, Widget) {
    let id = show.next_widget_id();
    let slider = |knob| {
        WidgetKind::Slider(Slider {
            drives: SliderDrives::Function { function: None, flash: None },
            trigger: Trigger::default(),
            knob,
            inverted: false,
            percent: false,
            catch: false,
        })
    };
    let (caption, kind) = match kind {
        New::Button => {
            let button = Button {
                action: ButtonAction::Toggle { function: None, level: None },
                trigger: Trigger::default(),
                icon: None,
            };
            (tr!("Button {id}", id = id.0), WidgetKind::Button(button))
        }
        New::Slider => (tr!("Slider {id}", id = id.0), slider(false)),
        New::Knob => (tr!("Knob {id}", id = id.0), slider(true)),
        New::Dial => (tr!("Duration").into(), WidgetKind::SpeedDial(dial())),
        New::Pad => (tr!("XY Pad").into(), WidgetKind::XyPad(XyPad::default())),
        New::Cues => (tr!("Cue list").into(), WidgetKind::CueList(CueList::default())),
        New::Clock => {
            let clock = Clock {
                kind: ClockKind::TimeOfDay,
                enabled: true,
                entries: Vec::new(),
                play: Trigger::default(),
                reset: Trigger::default(),
            };
            (String::new(), WidgetKind::Clock(clock))
        }
        New::Frame => (String::new(), WidgetKind::Frame(frame(false))),
        New::SoloFrame => (String::new(), WidgetKind::Frame(frame(true))),
        New::Label => (tr!("Label").into(), WidgetKind::Label),
        New::Triggers => {
            (tr!("Audio Triggers").into(), WidgetKind::AudioTriggers(AudioTriggers::default()))
        }
        New::Animation => {
            let parts = MatrixPart::all().collect();
            let matrix = MatrixWidget { parts, ..MatrixWidget::default() };
            (animation_name(id), WidgetKind::Matrix(matrix))
        }
    };
    let border = match kind {
        WidgetKind::Button(_) | WidgetKind::Label => Border::None,
        _ => Border::Sunken,
    };
    let widget = Widget {
        parent: place.frame,
        page: place.page,
        layer: front(show, place.frame),
        caption,
        area: Area { x: 0, y: 0, width, height },
        style: Style { border, ..Style::default() },
        kind,
    };
    let area = fitted(show, place, widget.area);
    (id, Widget { area, ..widget })
}

/// Makes the area of a new widget as small as the room in its frame, and puts it there, below the header.
fn fitted(show: &Show, Place { frame, at: (x, y), .. }: Place, area: Area) -> Area {
    let top = top(show, frame);
    let Some((width, height)) = room(show, frame) else {
        return kept_inside(show, frame, Area { x, y, ..area });
    };
    let fit = |length: u32, room: i32| (length as i32).min(snap(room, GRID)).max(LEAST) as u32;
    let (width, height) = (fit(area.width, width), fit(area.height, height - top));
    kept_inside(show, frame, Area { x, y: y.max(top), width, height })
}

/// The size of a frame. The console itself grows with what is in it.
fn room(show: &Show, frame: Option<WidgetId>) -> Option<(i32, i32)> {
    let frame = show.console.get(&frame?).filter(|frame| !is_page(frame))?;
    Some((frame.area.width as i32, frame.area.height as i32))
}

/// On the grid, and not outside of its frame.
fn kept_inside(show: &Show, frame: Option<WidgetId>, area: Area) -> Area {
    let (mut x, mut y) = (snap(area.x, GRID), snap(area.y, GRID));
    if let Some((width, height)) = room(show, frame) {
        x = x.min(width - area.width as i32);
        y = y.min(height - area.height as i32);
    }
    Area { x: x.max(0), y: y.max(0), ..area }
}

/// The selected widgets without those in a frame that is selected, because they go with it.
pub fn outermost(show: &Show, ids: &[WidgetId]) -> Vec<WidgetId> {
    let parent = |id: &WidgetId| show.console.get(id)?.parent;
    let is_inside =
        |id: &WidgetId| std::iter::successors(parent(id), parent).any(|frame| ids.contains(&frame));
    let there = ids.iter().filter(|id| show.console.contains_key(id));
    there.copied().filter(|id| !is_inside(id)).collect()
}

/// Moves widgets by the way that brings `grabbed` onto a grid. Together they stop at the edge.
pub fn moved(
    show: &Show,
    ids: &[WidgetId],
    grabbed: WidgetId,
    (dx, dy): (i32, i32),
    grid: i32,
) -> BTreeMap<WidgetId, Area> {
    let Some(from) = show.console.get(&grabbed).map(|widget| widget.area) else {
        return BTreeMap::new();
    };
    let (mut dx, mut dy) = (snap(from.x + dx, grid) - from.x, snap(from.y + dy, grid) - from.y);
    let ids = outermost(show, ids);
    let widgets = || ids.iter().map(|id| (*id, &show.console[id]));
    for (_, widget) in widgets() {
        let Some((width, height)) = room(show, widget.parent) else { continue };
        dx = dx.min((width - widget.area.x - widget.area.width as i32).max(0));
        dy = dy.min((height - widget.area.y - widget.area.height as i32).max(0));
    }
    for (_, widget) in widgets() {
        (dx, dy) = (dx.max(-widget.area.x.max(0)), dy.max(-widget.area.y.max(0)));
    }
    let area =
        |widget: &Widget| Area { x: widget.area.x + dx, y: widget.area.y + dy, ..widget.area };
    widgets().map(|(id, widget)| (id, area(widget))).collect()
}

/// The area of a widget whose corner is dragged. It stops at the edge of its frame. One that already
/// reaches beyond it, as QLC+ allows, can only become smaller. A side that the mouse hardly follows stays
/// as it is, or a widget that fills a frame beside the grid would come off its edge.
pub fn resized(show: &Show, id: WidgetId, (dx, dy): (i32, i32), grid: i32) -> Option<Area> {
    let Widget { parent, area, .. } = *show.console.get(&id)?;
    let (right, bottom) = room(show, parent).unwrap_or((i32::MAX, i32::MAX));
    let new = |length: u32, by: i32, start: i32, edge: i32| {
        if snap(by, grid) == 0 {
            return length;
        }
        let most = edge.saturating_sub(start).max(length as i32);
        snap(length as i32 + by, grid).max(LEAST).min(most) as u32
    };
    let (width, height) =
        (new(area.width, dx, area.x, right), new(area.height, dy, area.y, bottom));
    Some(Area { width, height, ..area })
}

/// Changes several widgets in the same way. Those that stay as they are do not count.
pub fn change(
    show: &Show,
    ids: impl IntoIterator<Item = WidgetId>,
    change: impl Fn(WidgetId, &mut Widget),
) -> Vec<Command> {
    let changed = |id: WidgetId| {
        let old = show.console.get(&id)?;
        let mut new = old.clone();
        change(id, &mut new);
        (new != *old).then_some(Command::PutWidget(id, new))
    };
    ids.into_iter().filter_map(changed).collect()
}

pub fn delete(show: &Show, ids: &[WidgetId]) -> Vec<Command> {
    outermost(show, ids).into_iter().map(Command::RemoveWidget).collect()
}

/// Brings widgets to the front, or sends them to the back. They keep their order.
pub fn stack(show: &Show, ids: &[WidgetId], to_front: bool) -> Vec<Command> {
    let frames: BTreeSet<_> =
        ids.iter().filter_map(|id| Some(show.console.get(id)?.parent)).collect();
    let mut commands = Vec::new();
    for frame in frames {
        let inside = show.console.iter().filter(|(_, widget)| widget.parent == frame);
        let mut inside: Vec<_> = inside.map(|(&id, widget)| (widget.layer, id)).collect();
        inside.sort_unstable();
        inside.sort_by_key(|(_, id)| ids.contains(id) == to_front);
        let layers: BTreeMap<_, _> =
            (0..).zip(inside).map(|(layer, (_, id))| (id, layer)).collect();
        let raise = |id: WidgetId, widget: &mut Widget| widget.layer = layers[&id];
        commands.extend(change(show, layers.keys().copied(), raise));
    }
    commands
}

/// Widgets that were copied, as they were then. Each frame comes with everything in it.
#[derive(Clone, Debug, Default)]
pub struct Copied {
    top: Vec<WidgetId>,
    widgets: BTreeMap<WidgetId, Widget>,
}

impl Copied {
    pub fn new(show: &Show, ids: &[WidgetId]) -> Self {
        let mut top = outermost(show, ids);
        top.sort_by_key(|id| show.console[id].layer);
        let inside = top.iter().flat_map(|&id| show.widgets_inside(id));
        let all = inside.chain(top.iter().copied());
        let widgets = all.map(|id| (id, show.console[&id].clone())).collect();
        Self { top, widgets }
    }

    pub fn is_empty(&self) -> bool {
        self.top.is_empty()
    }

    pub fn len(&self) -> usize {
        self.widgets.len()
    }

    pub fn has(&self, id: WidgetId) -> bool {
        self.widgets.contains_key(&id)
    }

    /// Where the widgets go so that the corner of all of them together is at the place.
    fn placed(&self, show: &Show, place: Place) -> Vec<(WidgetId, Widget)> {
        let areas = || self.top.iter().map(|id| self.widgets[id].area);
        let left = areas().map(|area| area.x).min().unwrap_or(0);
        let top = areas().map(|area| area.y).min().unwrap_or(0);
        let layers = front(show, place.frame)..;
        let place = |(&id, layer): (&WidgetId, u32)| {
            let widget = self.widgets[&id].clone();
            let (x, y) = (widget.area.x - left + place.at.0, widget.area.y - top + place.at.1);
            let area = kept_inside(show, place.frame, Area { x, y, ..widget.area });
            (id, Widget { parent: place.frame, page: place.page, layer, area, ..widget })
        };
        self.top.iter().zip(layers).map(place).collect()
    }

    /// Copies them there with new numbers. Also returns the copies of the outermost ones. What does
    /// not exist any more, such as a function, is left out.
    pub fn paste(&self, show: &Show, place: Place) -> (Vec<Command>, Vec<WidgetId>) {
        self.put(show, self.placed(show, place), show.next_widget_id())
    }

    /// Copies them with new numbers from `first` on. `placed` are the outermost ones as they shall
    /// be.
    fn put(
        &self,
        show: &Show,
        placed: Vec<(WidgetId, Widget)>,
        first: WidgetId,
    ) -> (Vec<Command>, Vec<WidgetId>) {
        let ids: BTreeMap<_, _> =
            self.widgets.keys().copied().zip((first.0..).map(WidgetId)).collect();
        let top: BTreeMap<_, _> = placed.into_iter().collect();
        let mut commands = Vec::new();
        let mut open = self.top.clone();
        while let Some(id) = open.pop() {
            let widget = top.get(&id).cloned().unwrap_or_else(|| {
                let inside = self.widgets[&id].clone();
                Widget { parent: inside.parent.map(|frame| ids[&frame]), ..inside }
            });
            commands.push(Command::PutWidget(ids[&id], widget.only_existing(show)));
            // Frames come before what is in them.
            let inside = self.widgets.iter().filter(|(_, widget)| widget.parent == Some(id));
            open.extend(inside.map(|(&id, _)| id));
        }
        (commands, self.top.iter().map(|id| ids[id]).collect())
    }

    /// Moves the ones that were cut, with all that was changed since.
    pub fn move_to(&self, show: &Show, place: Place) -> (Vec<Command>, Vec<WidgetId>) {
        // A frame cannot go into itself.
        let above = std::iter::successors(place.frame, |id| show.console.get(id)?.parent);
        let above: BTreeSet<_> = above.collect();
        let mut commands = Vec::new();
        for (id, new) in self.placed(show, place) {
            if let Some(now) = show.console.get(&id).filter(|_| !above.contains(&id)) {
                let area = Area { x: new.area.x, y: new.area.y, ..now.area };
                let Widget { parent, page, layer, .. } = new;
                let widget = Widget { parent, page, layer, area, ..now.clone() };
                commands.push(Command::PutWidget(id, widget));
            }
        }
        (commands, self.top.clone())
    }
}

/// The height of the header of a frame in QLC+.
const HEADER: u32 = 40;

/// The widgets directly in a frame on a page.
fn on_page(show: &Show, frame: WidgetId, page: impl Fn(u16) -> bool) -> Vec<WidgetId> {
    let inside = show.console.iter().filter(|(_, widget)| widget.parent == Some(frame));
    inside.filter(|(_, widget)| page(widget.page)).map(|(&id, _)| id).collect()
}

/// The widgets that no page would show if a frame had only this many.
fn behind(show: &Show, frame: WidgetId, pages: usize) -> Vec<WidgetId> {
    let has_pages = show.console.get(&frame).and_then(Widget::frame);
    match has_pages.is_some_and(|frame| frame.pages.is_some()) {
        true => on_page(show, frame, |page| usize::from(page) >= pages),
        false => Vec::new(),
    }
}

/// How many widgets that are, with all that is in them.
pub fn count_behind(show: &Show, frame: WidgetId, pages: usize) -> usize {
    Copied::new(show, &behind(show, frame, pages)).len()
}

/// How many widgets come with [`change_frame`] when it clones the first page to `pages` in all.
pub fn clones(show: &Show, frame: WidgetId, pages: usize) -> usize {
    Copied::new(show, &on_page(show, frame, |page| page == 0)).len() * pages.saturating_sub(1)
}

/// Gives a frame other properties, and makes the widgets in it fit, as QLC+ does.
pub fn change_frame(
    show: &Show,
    id: WidgetId,
    caption: &str,
    new: &Frame,
    clone: bool,
) -> Vec<Command> {
    let Some((old, before)) = show.console.get(&id).and_then(|it| Some((it, it.frame()?))) else {
        return Vec::new();
    };
    let pages = new.pages.as_ref().map_or(1, |pages| pages.pages.len());
    let gone = if new.pages.is_none() { behind(show, id, 1) } else { Vec::new() };
    let mut commands: Vec<_> = gone.iter().copied().map(Command::RemoveWidget).collect();
    let mut inside = on_page(show, id, |_| true);
    inside.retain(|id| !gone.contains(id));
    // Below the header, there is less room.
    let lower = new.show_header && !before.show_header && !inside.is_empty();
    let height = if lower { HEADER } else { 0 };
    commands.extend(change(show, [id], |_, widget| {
        widget.caption = caption.to_owned();
        widget.kind = WidgetKind::Frame(new.clone());
        widget.area.height = old.area.height + height;
    }));
    let down = |_: WidgetId, widget: &mut Widget| widget.area.y += height as i32;
    commands.extend(change(show, inside, down));
    if clone {
        let copied = Copied::new(show, &on_page(show, id, |page| page == 0));
        for page in 1..pages {
            let placed = copied.top.iter().map(|id| {
                let mut widget = copied.widgets[id].clone();
                widget.page = page as u16;
                down(*id, &mut widget);
                (*id, widget)
            });
            let first = show.next_widget_id().0 + (copied.len() * (page - 1)) as u32;
            commands.extend(copied.put(show, placed.collect(), WidgetId(first)).0);
        }
    }
    commands
}

/// Buttons or sliders of one size in a frame of their own.
pub struct Matrix {
    pub columns: u32,
    pub rows: u32,
    pub size: (u32, u32),
    pub solo: bool,
    /// Sliders instead of buttons.
    pub sliders: bool,
}

/// How many widgets come with one edit at most. The engine adds them between two frames of light.
pub const MOST: u32 = 999;

/// Around the widgets in the frame of a matrix.
const MATRIX_EDGE: u32 = 10;

/// The frame comes first. The functions go to the buttons row by row.
pub fn matrix(
    show: &Show,
    matrix: &Matrix,
    functions: &[qlcrs_core::FunctionId],
    place: Place,
) -> Vec<Command> {
    let Matrix { columns, rows, size: (width, height), solo, sliders } = *matrix;
    let (id, mut around) = new(show, New::Frame, New::Frame.usual_size(), place);
    let area = Area {
        x: place.at.0,
        y: place.at.1,
        width: columns * width + 2 * MATRIX_EDGE,
        height: rows * height + 2 * MATRIX_EDGE,
    };
    around.area = kept_inside(show, place.frame, area);
    around.kind = WidgetKind::Frame(Frame {
        show_header: false,
        allows_widgets: false,
        allows_resizing: false,
        ..frame(solo)
    });
    let mut commands = vec![Command::PutWidget(id, around)];
    let cells = (0..rows).flat_map(|row| (0..columns).map(move |column| (column, row)));
    for (number, (column, row)) in (0..).zip(cells) {
        let kind = if sliders { New::Slider } else { New::Button };
        let (_, mut widget) = new(show, kind, (width, height), place);
        let own = WidgetId(id.0 + 1 + number);
        (widget.parent, widget.page, widget.layer) = (Some(id), 0, number);
        widget.caption = match sliders {
            true => tr!("Slider {id}", id = own.0),
            false => tr!("Button {id}", id = own.0),
        };
        widget.area = Area {
            x: (MATRIX_EDGE + column * width) as i32,
            y: (MATRIX_EDGE + row * height) as i32,
            width,
            height,
        };
        let function = functions.get(number as usize);
        if let Some((function, known)) =
            function.and_then(|id| Some((*id, show.functions.get(id)?)))
            && let WidgetKind::Button(button) = &mut widget.kind
        {
            button.action = ButtonAction::Toggle { function: Some(function), level: None };
            widget.caption = known.name.clone();
        }
        commands.push(Command::PutWidget(own, widget));
    }
    commands
}

#[cfg(test)]
mod tests {
    use qlcrs_core::{Page, Pages};

    use super::*;

    const HERE: Place = Place { frame: None, page: 0, at: (0, 0) };
    const FRAME: WidgetId = WidgetId(1);

    fn apply(show: &mut Show, commands: Vec<Command>) {
        show.apply(&commands).unwrap();
    }

    fn put(show: &mut Show, kind: New, frame: Option<WidgetId>, at: (i32, i32)) -> WidgetId {
        let (id, widget) = new(show, kind, kind.usual_size(), Place { frame, page: 0, at });
        apply(show, vec![Command::PutWidget(id, widget)]);
        id
    }

    /// A frame of 200 by 200 with two buttons of 50 by 50.
    fn show() -> (Show, WidgetId, WidgetId) {
        let mut show = Show::default();
        assert_eq!(put(&mut show, New::Frame, None, (100, 100)), FRAME);
        let first = put(&mut show, New::Button, Some(FRAME), (12, 40));
        let second = put(&mut show, New::Button, Some(FRAME), (100, 40));
        (show, first, second)
    }

    fn at(show: &Show, id: WidgetId) -> (i32, i32) {
        (show.console[&id].area.x, show.console[&id].area.y)
    }

    #[test]
    fn new_widgets_are_on_the_grid_and_inside() {
        let (mut show, first, _) = show();
        assert_eq!(at(&show, first), (10, 40));
        let slider = put(&mut show, New::Slider, Some(FRAME), (190, 190));
        assert_eq!(at(&show, slider), (140, 40));
        assert_eq!(show.console[&slider].area.height, 160, "what is left below the header");
        assert_eq!(show.console[&slider].caption, "Slider 4");
    }

    #[test]
    fn new_widgets_do_not_hide_each_other() {
        let (show, first, _) = show();
        let place = Place { frame: Some(FRAME), page: 0, at: (13, 41) };
        assert_eq!(at(&show, first), (10, 40));
        assert_eq!(free_place(&show, place).at, (20, 50));
        assert_eq!(free_place(&show, Place { page: 1, ..place }).at, (10, 40));
        // Without a click, both begin below the header.
        let mut show = show;
        let place = free_place(&show, Place { at: (0, 0), ..place });
        let first = put(&mut show, New::Button, Some(FRAME), place.at);
        assert_eq!(at(&show, first), (0, 40));
        assert_eq!(free_place(&show, Place { at: (0, 0), ..place }).at, (10, 50));
    }

    #[test]
    fn a_new_slider_reacts_at_once_as_in_qlc() {
        let (_, slider) = new(&Show::default(), New::Slider, New::Slider.usual_size(), HERE);
        assert!(matches!(slider.kind, WidgetKind::Slider(Slider { catch: false, .. })));
    }

    #[test]
    fn several_widgets_stop_together_at_the_edge() {
        let (show, first, second) = show();
        let areas = moved(&show, &[first, second], first, (500, 7), GRID);
        assert_eq!((areas[&first].x, areas[&second].x), (60, 150));
        assert_eq!((areas[&first].y, areas[&second].y), (45, 45));
        let areas = moved(&show, &[first, second], second, (-500, -500), GRID);
        assert_eq!((areas[&first].x, areas[&second].x), (0, 90));
        // With the frame, the widgets in it stay where they are in it.
        let areas = moved(&show, &[first, FRAME], FRAME, (10, 10), GRID);
        assert_eq!(areas.keys().collect::<Vec<_>>(), [&FRAME]);
    }

    #[test]
    fn a_widget_stays_large_enough_to_grab() {
        let (mut show, first, _) = show();
        let area = Area { x: 0, y: 0, width: 50, height: 50 };
        show.console.get_mut(&first).unwrap().area = area;
        let smaller = resized(&show, first, (13, -500), GRID);
        assert_eq!(smaller, Some(Area { width: 60, height: 10, ..area }));
    }

    #[test]
    fn a_widget_grows_up_to_the_edge_of_its_frame() {
        let (mut show, first, _) = show();
        let Area { width, height, .. } = show.console[&FRAME].area;
        let mut size = |area: Area, by| {
            show.console.get_mut(&first).unwrap().area = area;
            let area = resized(&show, first, by, GRID).unwrap();
            (area.width, area.height)
        };
        let inside = Area { x: 10, y: 20, width: 50, height: 50 };
        assert_eq!(size(inside, (5000, 5000)), (width - 10, height - 20));
        // From QLC+, where nothing stops it.
        let larger = Area { x: 10, y: 20, width: width + 100, height: height + 100 };
        assert_eq!(size(larger, (50, 50)), (larger.width, larger.height));
        assert_eq!(size(larger, (-20, 0)), (larger.width - 20, larger.height));
        let beside_grid = Area { width: width - 13, ..inside };
        assert_eq!(size(beside_grid, (1, -10)), (width - 13, 40));
        // Without a frame around it, nothing stops it here either.
        let free = resized(&show, FRAME, (5000, 0), GRID).unwrap();
        assert!(free.width >= width + 5000 - GRID as u32);
    }

    #[test]
    fn a_copy_of_a_frame_has_copies_inside() {
        let (mut show, first, _) = show();
        let copied = Copied::new(&show, &[first, FRAME]);
        // Also when the original has changed or is gone.
        apply(&mut show, vec![Command::RemoveWidget(FRAME)]);
        let (commands, copies) = copied.paste(&show, Place { at: (300, 0), ..HERE });
        apply(&mut show, commands);
        let [copy] = copies[..] else { panic!("{copies:?}") };
        assert_eq!(at(&show, copy), (300, 0));
        let inside = show.widgets_inside(copy);
        assert_eq!(inside.iter().map(|id| at(&show, *id).0).collect::<Vec<_>>(), [10, 100]);
    }

    #[test]
    fn pasted_widgets_keep_their_distance() {
        let (mut show, first, second) = show();
        let copied = Copied::new(&show, &[second, first]);
        let (commands, copies) = copied.paste(&show, Place { at: (300, 200), ..HERE });
        apply(&mut show, commands);
        assert_eq!(
            copies.iter().map(|id| at(&show, *id)).collect::<Vec<_>>(),
            [(300, 200), (390, 200)]
        );
    }

    #[test]
    fn what_was_cut_moves_but_not_into_itself() {
        let (mut show, first, _) = show();
        let cut = Copied::new(&show, &[first]);
        let (commands, _) = cut.move_to(&show, Place { at: (300, 0), ..HERE });
        apply(&mut show, commands);
        assert_eq!((show.console[&first].parent, at(&show, first)), (None, (300, 0)));
        assert_eq!(show.console.len(), 3);
        let cut = Copied::new(&show, &[FRAME]);
        let (commands, _) = cut.move_to(&show, Place { frame: Some(FRAME), ..HERE });
        assert_eq!(commands, []);
    }

    #[test]
    fn stacking_keeps_the_order_of_the_others() {
        let (mut show, first, second) = show();
        let third = put(&mut show, New::Label, Some(FRAME), (0, 0));
        let order = |show: &Show| {
            let mut ids = [first, second, third];
            ids.sort_by_key(|id| show.console[id].layer);
            ids
        };
        let commands = stack(&show, &[first], true);
        apply(&mut show, commands);
        assert_eq!(order(&show), [second, third, first]);
        let commands = stack(&show, &[third, first], false);
        apply(&mut show, commands);
        assert_eq!(order(&show), [third, first, second]);
    }

    #[test]
    fn a_matrix_has_its_widgets_in_rows() {
        let mut show = Show::default();
        let wanted = Matrix { columns: 3, rows: 2, size: (50, 40), solo: true, sliders: false };
        let commands = matrix(&show, &wanted, &[], HERE);
        apply(&mut show, commands);
        let frame = &show.console[&FRAME];
        assert_eq!((frame.area.width, frame.area.height), (170, 100));
        assert!(frame.frame().unwrap().solo.is_some());
        assert_eq!(at(&show, WidgetId(6)), (60, 50));
        assert_eq!(show.console.len(), 7);
    }

    fn paged(count: usize) -> Frame {
        let pages = Pages { pages: vec![Page::default(); count], ..Pages::default() };
        Frame { pages: Some(pages), ..frame(false) }
    }

    #[test]
    fn the_first_page_is_cloned_with_everything_in_it() {
        let (mut show, first, _) = show();
        // Not on the grid.
        let commands = change(&show, [first], |_, widget| widget.area.x = 13);
        apply(&mut show, commands);
        let inner = put(&mut show, New::Frame, Some(FRAME), (0, 0));
        put(&mut show, New::Button, Some(inner), (0, 0));
        assert_eq!(clones(&show, FRAME, 3), 8);
        let commands = change_frame(&show, FRAME, "", &paged(3), true);
        apply(&mut show, commands);
        for page in 0..3 {
            let ids = on_page(&show, FRAME, |it| it == page);
            assert_eq!(ids.iter().map(|id| at(&show, *id).0).collect::<Vec<_>>(), [13, 100, 0]);
            assert_eq!(on_page(&show, ids[2], |page| page == 0).len(), 1);
        }
        // Without the last page, its widgets stay for when it comes back.
        assert_eq!(count_behind(&show, FRAME, 2), 4);
        let commands = change_frame(&show, FRAME, "", &paged(2), false);
        apply(&mut show, commands);
        assert_eq!(show.console.len(), 13);
        // Without pages, only the first one is left.
        let commands = change_frame(&show, FRAME, "", &frame(false), false);
        apply(&mut show, commands);
        assert_eq!(show.console.len(), 5);
    }

    #[test]
    fn a_frame_without_pages_keeps_widgets_with_another_page() {
        let (mut show, first, _) = show();
        let commands = change(&show, [first], |_, widget| widget.page = 1);
        apply(&mut show, commands);
        let commands = change_frame(&show, FRAME, "New name", &frame(false), false);
        assert_eq!(count_behind(&show, FRAME, 1), 0);
        assert_eq!(commands.len(), 1);
        apply(&mut show, commands);
        assert!(show.console.contains_key(&first));
    }

    #[test]
    fn a_new_header_moves_the_widgets_down() {
        let (mut show, first, _) = show();
        let bare = Frame { show_header: false, ..frame(false) };
        for (now, y, height) in [(bare, 40, 200), (frame(false), 80, 240)] {
            let commands = change_frame(&show, FRAME, "", &now, false);
            apply(&mut show, commands);
            assert_eq!((at(&show, first).1, show.console[&FRAME].area.height), (y, height));
        }
    }

    #[test]
    fn a_new_widget_is_on_the_page_that_is_open() {
        let (mut show, ..) = show();
        let commands = change(&show, [FRAME], |_, widget| {
            if let WidgetKind::Frame(frame) = &mut widget.kind {
                frame.pages = Some(Pages { pages: vec![Page::default(); 2], ..Pages::default() });
            }
        });
        apply(&mut show, commands);
        let there = Place { frame: Some(FRAME), page: 1, at: (0, 0) };
        let (_, widget) = new(&show, New::Label, New::Label.usual_size(), there);
        assert_eq!(widget.page, 1);
    }
}
