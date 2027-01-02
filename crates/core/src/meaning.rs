//! What functions and widgets do, in the words that people choose them by.

use std::collections::{BTreeMap, BTreeSet};

use crate::palette::fixtures_of;
use crate::{
    ChannelDef, ChannelGroup, Colour, Drives, FixtureId, Function, FunctionId, FunctionKind,
    MatrixDrives, PresetAction, Show, Shows, Values, Widget, WidgetId, WidgetKind,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Aspect {
    Dimmer,
    Colour,
    /// The lamps stay where they are turned to.
    Position,
    Movement,
    /// The shape of the light: gobos, prisms, zoom and effects.
    Beam,
}

/// What something does to the lamps. Empty for what has nothing to do with any.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Meaning {
    pub lamps: BTreeSet<FixtureId>,
    pub aspects: BTreeSet<Aspect>,
    /// As 0xRRGGBB at full brightness, each only once. Empty if nobody can know them, such as those of a script.
    pub colours: BTreeSet<u32>,
}

/// Whether people would call both the same colour. Lamps mix a colour in different ways.
fn is_close(a: u32, b: u32) -> bool {
    let distances = a.to_be_bytes().into_iter().zip(b.to_be_bytes());
    let square = |(a, b): (u8, u8)| u32::from(a.abs_diff(b)).pow(2);
    distances.map(square).sum::<u32>() <= 64 * 64
}

/// A dark red is a red. `None` for black.
fn at_full(rgb: [u32; 3]) -> Option<u32> {
    let most = rgb.into_iter().max().filter(|&most| most > 0)?;
    Some(rgb.into_iter().fold(0, |all, part| (all << 8) | (part * 255 / most)))
}

/// What a full channel of this colour adds to red, green and blue.
fn light_of(colour: Colour) -> [u32; 3] {
    match colour {
        Colour::Red => [255, 0, 0],
        Colour::Green => [0, 255, 0],
        Colour::Blue => [0, 0, 255],
        Colour::White => [255, 255, 255],
        Colour::Amber => [255, 126, 0],
        Colour::Uv => [148, 0, 211],
        Colour::Lime => [191, 255, 0],
        Colour::Indigo => [75, 0, 130],
        // These take light away, see `mixed`.
        Colour::Cyan | Colour::Magenta | Colour::Yellow => [0; 3],
    }
}

/// The colour that these channels mix. `None` if it is black, or if they mix none.
fn mixed(channels: &[(Colour, u8)]) -> Option<u32> {
    let value = |wanted| {
        channels.iter().find(|(colour, _)| *colour == wanted).map(|(_, value)| u32::from(*value))
    };
    let filters = [Colour::Cyan, Colour::Magenta, Colour::Yellow].map(value);
    let mut light = [0; 3];
    if filters.iter().any(Option::is_some) {
        light = filters.map(|filter| 255 - filter.unwrap_or(0));
    }
    for &(colour, value) in channels {
        for (sum, part) in light.iter_mut().zip(light_of(colour)) {
            *sum += part * u32::from(value) / 255;
        }
    }
    at_full(light)
}

fn wheel_colour(channel: &ChannelDef, value: u8) -> Option<u32> {
    let range = channel.capabilities.iter().find(|it| (it.min..=it.max).contains(&value))?;
    match range.shows {
        Some(Shows::Colour(rgb, None)) => at_full([rgb >> 16 & 255, rgb >> 8 & 255, rgb & 255]),
        _ => None,
    }
}

impl Meaning {
    /// Whether both do the same, each to its own lamps.
    pub(crate) fn does_the_same(&self, other: &Self) -> bool {
        let has_all = |a: &Self, b: &Self| {
            a.colours.iter().all(|one| b.colours.iter().any(|two| is_close(*one, *two)))
        };
        self.aspects == other.aspects && has_all(self, other) && has_all(other, self)
    }

    fn add(&mut self, other: &Self) {
        self.lamps.extend(&other.lamps);
        self.aspects.extend(&other.aspects);
        for &colour in &other.colours {
            self.add_colour(colour);
        }
    }

    fn add_colour(&mut self, colour: u32) {
        if !self.colours.iter().any(|&known| is_close(known, colour)) {
            self.colours.insert(colour);
        }
    }

    /// `None` if it shows several colours, or none.
    pub fn colour(&self) -> Option<u32> {
        let mut colours = self.colours.iter();
        colours.next().copied().filter(|_| colours.next().is_none())
    }

    fn of_values(show: &Show, values: &Values) -> Self {
        let mut meaning = Self::default();
        for (&id, channels) in values.iter().filter(|(_, channels)| !channels.is_empty()) {
            meaning.lamps.insert(id);
            let Some(fixture) = show.fixtures.get(&id) else { continue };
            let Some(defs) = show.channels(fixture) else { continue };
            let mode = show.definitions.get(&fixture.def).and_then(|def| def.mode(&fixture.mode));
            let heads = mode.map_or(&[][..], |mode| &mode.heads);
            // All that belong to no head come together.
            let head_of = |at: u16| heads.iter().position(|head| head.contains(&at));
            let mut mixes = BTreeMap::<_, Vec<_>>::new();
            for (&at, &value) in channels {
                let Some(&channel) = defs.get(usize::from(at)).filter(|def| !def.fine) else {
                    continue;
                };
                if let Some(aspect) = aspect_of(channel, value) {
                    meaning.aspects.insert(aspect);
                }
                if let Some(colour) = channel.colour {
                    mixes.entry(head_of(at)).or_default().push((colour, value));
                } else if channel.group == ChannelGroup::Colour
                    && let Some(colour) = wheel_colour(channel, value)
                {
                    meaning.add_colour(colour);
                }
            }
            for colour in mixes.values().filter_map(|mix| mixed(mix)) {
                meaning.add_colour(colour);
            }
        }
        // A scene that takes all colour away is not one for a colour.
        if meaning.colours.is_empty() && !uses_wheel(show, values) {
            meaning.aspects.remove(&Aspect::Colour);
        }
        meaning
    }

    /// Without its children.
    fn of_function(show: &Show, function: &Function) -> Self {
        let mut meaning = Self::default();
        match &function.kind {
            FunctionKind::Scene(_) | FunctionKind::Sequence(_) => {
                for values in show.sent_values(function) {
                    meaning.add(&Self::of_values(show, &values));
                }
                let set =
                    function.scene().into_iter().flat_map(|scene| scene.sets_colours.values());
                for rgb in set {
                    meaning.aspects.insert(Aspect::Colour);
                    let parts = [rgb >> 16 & 255, rgb >> 8 & 255, rgb & 255];
                    at_full(parts).into_iter().for_each(|colour| meaning.add_colour(colour));
                }
            }
            FunctionKind::Efx(efx) => {
                for entry in &efx.fixtures {
                    meaning.lamps.insert(entry.fixture);
                    meaning.aspects.insert(match entry.drives {
                        Drives::Position => Aspect::Movement,
                        Drives::Dimmer => Aspect::Dimmer,
                        Drives::Colour => Aspect::Colour,
                    });
                }
            }
            FunctionKind::Matrix(matrix) => {
                let group = matrix.group.and_then(|id| show.groups.get(&id));
                meaning.lamps.extend(group.into_iter().flat_map(fixtures_of));
                if matrix.drives == MatrixDrives::Colour {
                    meaning.aspects.insert(Aspect::Colour);
                    let used = matrix.pattern.colour_count().unwrap_or(matrix.colours.len());
                    for rgb in matrix.colours.iter().take(used).flatten() {
                        let parts = [rgb >> 16 & 255, rgb >> 8 & 255, rgb & 255];
                        at_full(parts).into_iter().for_each(|colour| meaning.add_colour(colour));
                    }
                } else {
                    meaning.aspects.insert(Aspect::Dimmer);
                }
            }
            FunctionKind::Script(script) => {
                for (id, at) in script.channels().filter(|(id, _)| show.fixtures.contains_key(id)) {
                    meaning.lamps.insert(id);
                    let channel = at.try_into().ok().and_then(|at| show.channel(id, at));
                    meaning.aspects.extend(channel.and_then(|channel| aspect_of(channel, 255)));
                }
            }
            FunctionKind::Collection(_)
            | FunctionKind::Chaser(_)
            | FunctionKind::Timeline(_)
            | FunctionKind::Audio(_)
            | FunctionKind::Video(_) => {}
        }
        meaning
    }

    /// Turning from one place to the next is a movement.
    fn see_movement(&mut self, positions: usize) {
        if positions > 1 {
            self.aspects.insert(Aspect::Movement);
        }
        if self.aspects.contains(&Aspect::Movement) {
            self.aspects.remove(&Aspect::Position);
        }
    }
}

fn uses_wheel(show: &Show, values: &Values) -> bool {
    let mut channels =
        values.iter().flat_map(|(&id, channels)| channels.keys().map(move |&at| (id, at)));
    channels.any(|(id, at)| show.channel(id, at).is_some_and(|it| it.group == ChannelGroup::Colour))
}

fn aspect_of(channel: &ChannelDef, value: u8) -> Option<Aspect> {
    match channel.group {
        ChannelGroup::Intensity if channel.colour.is_some() => Some(Aspect::Colour),
        ChannelGroup::Intensity => Some(Aspect::Dimmer),
        ChannelGroup::Colour => Some(Aspect::Colour),
        ChannelGroup::Pan | ChannelGroup::Tilt => Some(Aspect::Position),
        // Many scenes set these to 0, which is open, along with something else.
        ChannelGroup::Gobo | ChannelGroup::Prism | ChannelGroup::Beam | ChannelGroup::Effect => {
            (value > 0).then_some(Aspect::Beam)
        }
        ChannelGroup::Shutter
        | ChannelGroup::Speed
        | ChannelGroup::Maintenance
        | ChannelGroup::Nothing => None,
    }
}

fn children(function: &Function) -> Vec<FunctionId> {
    match &function.kind {
        FunctionKind::Script(script) => script.starts().collect(),
        _ => function.children(),
    }
}

/// The meaning of everything in a show. Made once for a question and not kept, because every edit can change it.
#[derive(Clone, Debug, Default)]
pub struct Meanings {
    functions: BTreeMap<FunctionId, Meaning>,
    widgets: BTreeMap<WidgetId, Meaning>,
}

impl Meanings {
    pub fn of(show: &Show) -> Self {
        let mut all = Self::default();
        // Not with recursion, because a show can nest functions as deep as it likes.
        let mut seen = BTreeSet::new();
        let mut open: Vec<_> = show.functions.keys().map(|&id| (id, false)).collect();
        while let Some((id, is_ready)) = open.pop() {
            let Some(function) = show.functions.get(&id) else { continue };
            if is_ready {
                let meaning = all.with_children(show, function);
                all.functions.insert(id, meaning);
            } else if seen.insert(id) {
                open.push((id, true));
                open.extend(children(function).into_iter().map(|child| (child, false)));
            }
        }
        all.widgets = show.console.iter().map(|(&id, it)| (id, all.of_widget(show, it))).collect();
        all
    }

    fn with_children(&self, show: &Show, function: &Function) -> Meaning {
        let mut meaning = Meaning::of_function(show, function);
        let children: BTreeSet<_> = children(function).into_iter().collect();
        // A script that starts itself is not known yet.
        let children: Vec<_> = children.iter().filter_map(|id| self.functions.get(id)).collect();
        children.iter().for_each(|child| meaning.add(child));
        let is_position = |it: &Meaning| it.aspects.contains(&Aspect::Position);
        let positions = match &function.kind {
            FunctionKind::Chaser(_) => children.iter().filter(|child| is_position(child)).count(),
            FunctionKind::Sequence(sequence) => {
                let places = |values: &Values| -> Vec<_> {
                    let all = values.iter().flat_map(|(&id, channels)| {
                        channels.iter().map(move |(&at, &value)| (id, at, value))
                    });
                    let turns = |id, at| {
                        show.channel(id, at).is_some_and(|it| {
                            matches!(it.group, ChannelGroup::Pan | ChannelGroup::Tilt)
                        })
                    };
                    all.filter(|&(id, at, _)| turns(id, at)).collect()
                };
                let steps = sequence.steps.iter().map(|step| places(&step.values));
                let steps = steps.filter(|places| !places.is_empty());
                // The same place in every step is no movement.
                steps.collect::<BTreeSet<_>>().len()
            }
            _ => 0,
        };
        meaning.see_movement(positions);
        meaning
    }

    fn of_widget(&self, show: &Show, widget: &Widget) -> Meaning {
        let mut meaning = Meaning::default();
        for function in widget.functions().filter_map(|id| self.functions.get(&id)) {
            meaning.add(function);
        }
        for (id, at) in widget.channels() {
            meaning.lamps.insert(id);
            let channel = show.channel(id, at);
            meaning.aspects.extend(channel.and_then(|channel| aspect_of(channel, 255)));
        }
        if let WidgetKind::XyPad(pad) = &widget.kind {
            meaning.lamps.extend(pad.heads.iter().map(|head| head.fixture));
            meaning.aspects.insert(Aspect::Movement);
            for preset in &pad.presets {
                if let PresetAction::Heads(heads) = &preset.action {
                    meaning.lamps.extend(heads.iter().map(|(id, _)| *id));
                }
            }
        }
        meaning.see_movement(0);
        meaning
    }

    /// `None` if the show has no such function.
    pub fn function(&self, id: FunctionId) -> Option<&Meaning> {
        self.functions.get(&id)
    }

    /// The same for a widget. That of a frame does not count what is in it.
    pub fn widget(&self, id: WidgetId) -> Option<&Meaning> {
        self.widgets.get(&id)
    }

    /// The widgets that are like this one, with itself. Only what is worth a choice is there: more than one widget,
    /// and not the same ones as another entry.
    pub fn like(&self, show: &Show, id: WidgetId) -> Vec<(Likeness, BTreeSet<WidgetId>)> {
        let mut found: Vec<(_, BTreeSet<_>)> = Vec::new();
        let Some(one) = self.widget(id).filter(|one| !one.lamps.is_empty()) else { return found };
        for likeness in Likeness::ALL {
            let matches = |(other, it): (&WidgetId, &Meaning)| {
                likeness.is_between(show, one, it).then_some(*other)
            };
            let widgets: BTreeSet<_> = self.widgets.iter().filter_map(matches).collect();
            if widgets.len() > 1 && found.iter().all(|(_, known)| *known != widgets) {
                found.push((likeness, widgets));
            }
        }
        found
    }
}

/// Why widgets belong together.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Likeness {
    Lamps,
    /// All their lamps are of the same types.
    LampType,
    /// Both show one colour, and people would call it the same.
    Colour,
}

impl Likeness {
    pub const ALL: [Self; 3] = [Self::Lamps, Self::LampType, Self::Colour];

    fn is_between(self, show: &Show, a: &Meaning, b: &Meaning) -> bool {
        let types = |meaning: &Meaning| -> BTreeSet<_> {
            let lamps = meaning.lamps.iter().filter_map(|id| show.fixtures.get(id));
            lamps.map(|lamp| (lamp.def.clone(), lamp.mode.clone())).collect()
        };
        match self {
            Self::Lamps => a.lamps == b.lamps,
            Self::LampType => !types(a).is_empty() && types(a) == types(b),
            Self::Colour => a.colour().zip(b.colour()).is_some_and(|(a, b)| is_close(a, b)),
        }
    }
}
