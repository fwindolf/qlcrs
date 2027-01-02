//! Builds scenes, colour changes, waves, patterns and movements for the lamps of a show from what they can do.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use crate::abilities::{Abilities, Setting, is_light, pick};
use crate::{
    Axis, Chaser, ChaserStep, Command, Drives, Efx, EfxFixture, FixtureGroup, FixtureId, Function,
    FunctionId, FunctionKind, GroupId, Look, Matrix, Palette, PaletteId, PatternRef, Scene, Shape,
    Show, Speed, SpeedSource, Spread, Timing, Values,
};

/// What somebody decides. Everything else follows from the lamps.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectWish {
    /// Where the functions go in the list. What is there with the same name is changed.
    pub folder: String,
    /// Names with lamps. Empty: one group for each type of lamp.
    pub groups: BTreeMap<String, Vec<FixtureId>>,
    /// Names with 0xRRGGBB, in the order of the colour change.
    pub colours: Vec<(String, u32)>,
    /// Points that moving lamps aim at, in metres on the stage. Only lamps with a place there can.
    pub targets: BTreeMap<String, [f32; 3]>,
    /// In milliseconds, for a movement or a wave.
    pub round: u32,
    /// How far a movement goes to each side, in degrees.
    pub swing: u16,
    /// Scenes from programs that the lamps have themselves: a name, and for each channel the name of a range or a
    /// number.
    pub programs: BTreeMap<String, BTreeMap<String, String>>,
    /// Over the heads of a group. `None`: a usual choice.
    pub patterns: Option<Vec<WishedPattern>>,
}

/// A script of QLC+ with its settings, such as `Plasma` with `presetIndex` as `Ocean`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WishedPattern {
    pub name: String,
    pub script: String,
    pub settings: BTreeMap<String, String>,
    /// Names from the colours of the wish, for scripts that take some.
    pub colours: Vec<String>,
    /// In milliseconds.
    pub step: u32,
}

fn usual_patterns() -> Vec<WishedPattern> {
    let pattern = |name: &str, script: &str, settings: &[(&str, &str)], colours: &[&str], step| {
        WishedPattern {
            name: name.into(),
            script: script.into(),
            settings: settings.iter().map(|&(key, value)| (key.into(), value.into())).collect(),
            colours: colours.iter().map(|&it| it.into()).collect(),
            step,
        }
    };
    vec![
        pattern("Plasma rainbow", "Plasma", &[("presetIndex", "Rainbow")], &[], 60),
        pattern("Plasma fire", "Plasma", &[("presetIndex", "Fire")], &[], 60),
        pattern("Plasma ocean", "Plasma", &[("presetIndex", "Ocean")], &[], 60),
        pattern(
            "Waves",
            "Waves",
            &[("orientation", "Horizontal"), ("direction", "Out")],
            &["Blue"],
            80,
        ),
        pattern("Chase", "Stripes", &[("orientation", "Horizontal")], &["White"], 120),
        pattern("Fill", "Fill Unfill", &[("orientation", "Horizontal")], &["Orange"], 80),
        pattern("Sparkle", "Random Column", &[], &["White"], 80),
    ]
}

impl Default for EffectWish {
    fn default() -> Self {
        let colours = [
            ("White", 0xff_ffff),
            ("Red", 0xff_0000),
            ("Orange", 0xff_7000),
            ("Yellow", 0xff_ff00),
            ("Green", 0x00_ff00),
            ("Cyan", 0x00_ffff),
            ("Blue", 0x00_00ff),
            ("Pink", 0xff_00ff),
        ];
        Self {
            folder: "Effects".into(),
            groups: BTreeMap::new(),
            colours: colours.map(|(name, rgb)| (name.into(), rgb)).into(),
            targets: BTreeMap::new(),
            round: 6000,
            swing: 25,
            programs: BTreeMap::new(),
            patterns: None,
        }
    }
}

/// How many of each kind, or the first free number of each.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EffectNumbers {
    pub functions: u32,
    pub palettes: u32,
    pub groups: u32,
}

/// The same show and the same wish always give the same.
#[derive(Clone, Debug, Default)]
pub struct Effects {
    pub commands: Vec<Command>,
    /// How many functions there are, with those that were there before.
    pub count: usize,
    /// How many numbers it took.
    pub new: EffectNumbers,
    /// Scripts that the show lacks. Their patterns are left out.
    pub missing_scripts: BTreeSet<String>,
    /// What the lamps cannot do, or the definition does not say.
    pub left_out: Vec<String>,
}

struct Lamp {
    id: FixtureId,
    can: Abilities,
}

struct Builder<'a> {
    show: &'a Show,
    wish: &'a EffectWish,
    first: EffectNumbers,
    effects: Effects,
}

impl Effects {
    pub fn build(show: &Show, wish: &EffectWish, first: EffectNumbers) -> Result<Self, String> {
        if !(1..=3_600_000).contains(&wish.round) || !(1..=180).contains(&wish.swing) {
            return Err(
                "A round takes up to an hour, and a movement goes up to 180 degrees to each side."
                    .into(),
            );
        }
        if wish.folder.trim().is_empty() {
            return Err("The folder needs a name.".into());
        }
        let patterns = wish.patterns.iter().flatten().map(|pattern| &pattern.name);
        for (what, name) in [
            ("colours", twice(wish.colours.iter().map(|(name, _)| name))),
            ("patterns", twice(patterns)),
        ] {
            if let Some(name) = name {
                return Err(format!("Two of the {what} have the name {name}."));
            }
        }
        let groups = groups(show, wish)?;
        let mut builder = Builder { show, wish, first, effects: Self::default() };
        let mut looks: BTreeMap<&str, Vec<FunctionId>> = BTreeMap::new();
        for (name, lamps) in &groups {
            builder.add_group(name, lamps, &mut looks)?;
        }
        // One function for the whole stage.
        for (colour, parts) in looks.into_iter().filter(|(_, parts)| parts.len() > 1) {
            builder.add("Looks", &format!("All {colour}"), 0, FunctionKind::Collection(parts));
        }
        Ok(builder.effects)
    }
}

/// The first name that is there a second time.
fn twice<'a>(mut names: impl Iterator<Item = &'a String>) -> Option<&'a String> {
    let mut known = BTreeSet::new();
    names.find(|name| !known.insert(*name))
}

/// The lamps of each group, from left to right if all of them have a place on the stage.
fn groups(show: &Show, wish: &EffectWish) -> Result<Vec<(String, Vec<Lamp>)>, String> {
    let mut groups = wish.groups.clone();
    if groups.is_empty() {
        for (&id, fixture) in &show.fixtures {
            if show.definitions.get(&fixture.def).is_some_and(|def| is_light(def)) {
                let model =
                    fixture.def.0.split_once('/').map_or(&*fixture.def.0, |(_, model)| model);
                groups.entry(model.into()).or_default().push(id);
            }
        }
    }
    let mut found = Vec::new();
    for (name, mut ids) in groups {
        let along = |id: &FixtureId| {
            let place = show.places.get(id).and_then(|places| places.first());
            place.map(|place| [place.position[0], place.position[2]])
        };
        if ids.iter().all(|id| along(id).is_some()) {
            ids.sort_by(|a, b| along(a).partial_cmp(&along(b)).unwrap_or(Ordering::Equal));
        }
        let lamps = ids.into_iter().map(|id| {
            let fixture =
                show.fixtures.get(&id).ok_or_else(|| format!("There is no fixture {}.", id.0))?;
            let unknown = || format!("The type of {} is not known.", fixture.name);
            let def = show.definitions.get(&fixture.def).ok_or_else(unknown)?;
            if !is_light(def) {
                return Err(format!("{} is no lamp, but of the kind {}.", fixture.name, def.kind));
            }
            Ok(Lamp { id, can: Abilities::of(show, fixture).ok_or_else(unknown)? })
        });
        found.push((name, lamps.collect::<Result<_, String>>()?));
    }
    Ok(found)
}

impl<'a> Builder<'a> {
    fn add_group(
        &mut self,
        name: &str,
        lamps: &[Lamp],
        looks: &mut BTreeMap<&'a str, Vec<FunctionId>>,
    ) -> Result<(), String> {
        let wish = self.wish;
        let group = self.put_group(name, lamps);
        let on = self.scene(name, "On", lamps, |can| {
            let dimmers = can.dimmers.iter().map(|&at| (at, 255));
            Some(dimmers.chain(can.shutter_open).collect())
        });

        let folder = format!("{name}/Colors");
        let mut scenes = Vec::new();
        for (colour, rgb) in &wish.colours {
            let Some(scene) = self.scene(&folder, colour, lamps, |can| can.colour(*rgb)) else {
                continue;
            };
            scenes.push(scene);
            let look = looks.entry(colour).or_default();
            look.extend(on.into_iter().chain([scene]));
        }
        if scenes.len() > 2 {
            let speed = Speed { fade_in: 500, fade_out: 0, duration: 2000 };
            let step = |function| ChaserStep { function, speed, note: String::new() };
            let timing = Timing { fade_in: SpeedSource::Common, ..Timing::default() };
            let chaser = Chaser { steps: scenes.into_iter().map(step).collect(), timing };
            self.add_with(name, "Color change", speed, FunctionKind::Chaser(chaser));
        }

        self.efx(name, "Rainbow", lamps, Drives::Colour, Shape::Circle, Spread::Asymmetric);
        self.efx(name, "Dimmer wave", lamps, Drives::Dimmer, Shape::Circle, Spread::Asymmetric);
        self.efx(name, "Pulse", lamps, Drives::Dimmer, Shape::Circle, Spread::Parallel);

        let strobe = |can: &Abilities, share: u8| {
            let (slow, fast) = can.strobe?;
            let way = i32::from(fast.1) - i32::from(slow.1);
            let value = i32::from(slow.1) + way * i32::from(share) / 100;
            Some(vec![(slow.0, value as u8)])
        };
        if lamps.iter().any(|lamp| lamp.can.strobe.is_some()) {
            self.scene(name, "Strobe slow", lamps, |can| strobe(can, 25));
            self.scene(name, "Strobe fast", lamps, |can| strobe(can, 90));
        } else {
            self.effects
                .left_out
                .push(format!("{name}: no strobe, because no channel is clearly one"));
        }
        if lamps.iter().any(|lamp| lamp.can.zoom.is_some()) {
            self.scene(name, "Zoom narrow", lamps, |can| can.zoom.map(|it| vec![it.0]));
            self.scene(name, "Zoom wide", lamps, |can| can.zoom.map(|it| vec![it.1]));
        }
        let gobos =
            lamps.iter().flat_map(|lamp| lamp.can.gobos.iter().map(|(gobo, _)| gobo.clone()));
        for gobo in gobos.collect::<BTreeSet<_>>() {
            let pick =
                |can: &Abilities| can.gobos.iter().find(|it| it.0 == gobo).map(|it| vec![it.1]);
            self.scene(&format!("{name}/Gobos"), &gobo, lamps, pick);
        }
        for prism in
            lamps.iter().flat_map(|lamp| &lamp.can.prisms).map(|it| &it.0).collect::<BTreeSet<_>>()
        {
            let pick =
                |can: &Abilities| can.prisms.iter().find(|it| it.0 == *prism).map(|it| vec![it.1]);
            self.scene(&format!("{name}/Prism"), prism, lamps, pick);
        }
        self.add_patterns(name, lamps, group)?;
        self.add_programs(name, lamps)?;
        self.add_movements(name, lamps);
        Ok(())
    }

    /// Patterns need several heads that mix colours.
    fn add_patterns(&mut self, name: &str, lamps: &[Lamp], group: GroupId) -> Result<(), String> {
        let heads: usize =
            lamps.iter().map(|lamp| lamp.can.rgb.len().max(lamp.can.cmy.len())).sum();
        if heads < 4 {
            return Ok(());
        }
        let wish = self.wish;
        for pattern in wish.patterns.clone().unwrap_or_else(usual_patterns) {
            let WishedPattern { name: pattern, script, settings, colours: wanted, step } = pattern;
            let mut used = Vec::new();
            for colour in wanted {
                match wish.colours.iter().find(|(known, _)| *known == colour) {
                    Some((_, rgb)) => used.push(Some(*rgb)),
                    None if wish.patterns.is_none() => {
                        used.push(wish.colours.first().map(|it| it.1))
                    }
                    None => {
                        return Err(format!(
                            "The pattern {pattern} wants {colour}, which is none of the colours."
                        ));
                    }
                }
            }
            if !self.show.scripts.contains_key(&script) {
                self.effects
                    .left_out
                    .push(format!("{name}/{pattern}: there is no script {script}"));
                self.effects.missing_scripts.insert(script);
                continue;
            }
            let matrix = Matrix {
                followed: BTreeMap::new(),
                group: Some(group),
                pattern: PatternRef::Script(script),
                properties: settings,
                colours: used,
                drives: Default::default(),
                order: Default::default(),
                backward: false,
            };
            let speed = Speed { fade_in: 0, fade_out: 0, duration: step.max(20) };
            self.add_with(
                &format!("{name}/Patterns"),
                &pattern,
                speed,
                FunctionKind::Matrix(matrix),
            );
        }
        Ok(())
    }

    fn add_programs(&mut self, name: &str, lamps: &[Lamp]) -> Result<(), String> {
        let choices = lamps
            .iter()
            .flat_map(|lamp| &lamp.can.choices)
            .map(|(channel, all)| (channel, all.len()));
        let choices: BTreeMap<_, _> = choices.collect();
        if choices.is_empty() {
            return Ok(());
        }
        if self.wish.programs.is_empty() {
            let all: Vec<_> =
                choices.iter().map(|(channel, count)| format!("{channel} ({count})")).collect();
            self.effects.left_out.push(format!(
                "{name}: it has programs of its own that nobody has picked: {}",
                all.join(", ")
            ));
        }
        for (program, channels) in &self.wish.programs {
            let mut values = Values::new();
            for lamp in lamps {
                let fixture = &self.show.fixtures[&lamp.id];
                let known = self.show.definitions[&fixture.def]
                    .mode_channels(&fixture.mode)
                    .unwrap_or_default();
                for (channel, wanted) in channels {
                    let Some(at) = known.iter().position(|it| it.name == *channel) else {
                        continue;
                    };
                    let value = pick(known[at], wanted)
                        .ok_or_else(|| format!("{program}: {channel} has no {wanted}."))?;
                    values.entry(lamp.id).or_default().insert(at as u16, value);
                }
            }
            if !values.is_empty() {
                let scene = Scene { values, ..Scene::default() };
                self.add(&format!("{name}/Programs"), program, 0, FunctionKind::Scene(scene));
            }
        }
        Ok(())
    }

    /// Movements are added to a position, so that they work for lamps that hang anywhere.
    fn add_movements(&mut self, name: &str, lamps: &[Lamp]) {
        let moving: Vec<_> =
            lamps.iter().filter(|lamp| lamp.can.moves.is_some()).map(|it| it.id).collect();
        if moving.is_empty() {
            return;
        }
        let placed: Vec<_> =
            moving.iter().copied().filter(|id| self.show.places.contains_key(id)).collect();
        if !self.wish.targets.is_empty() && placed.len() < moving.len() {
            let missing = moving.len() - placed.len();
            self.effects.left_out.push(format!(
                "{name}: {missing} lamps aim at nothing without a place on the stage"
            ));
        }
        let mut positions = Vec::new();
        for (target, point) in self.wish.targets.iter().filter(|_| !placed.is_empty()) {
            let palette =
                self.put_palette(&format!("{} {target}", self.wish.folder), Look::Target(*point));
            let scene = Scene {
                palettes: vec![palette],
                palette_fixtures: placed.clone(),
                ..Scene::default()
            };
            let scene =
                self.add(&format!("{name}/Positions"), target, 1000, FunctionKind::Scene(scene));
            positions.push((target, scene));
        }
        let shapes = [
            ("Circle", Shape::Circle, Spread::Parallel),
            ("Eight", Shape::Eight, Spread::Parallel),
            ("Ballyhoo", Shape::Circle, Spread::Asymmetric),
            ("Sweep", Shape::Line, Spread::Asymmetric),
        ];
        for (shape_name, shape, spread) in shapes {
            let movement = self.efx(name, shape_name, lamps, Drives::Position, shape, spread);
            let Some(movement) = movement else { continue };
            for (target, position) in &positions {
                let both = FunctionKind::Collection(vec![*position, movement]);
                self.add(
                    &format!("{name}/Movements"),
                    &format!("{shape_name} around {target}"),
                    0,
                    both,
                );
            }
        }
        if self.wish.targets.is_empty() {
            self.effects
                .left_out
                .push(format!("{name}: no positions, because there are no targets"));
        }
    }

    fn efx(
        &mut self,
        name: &str,
        what: &str,
        lamps: &[Lamp],
        drives: Drives,
        shape: Shape,
        spread: Spread,
    ) -> Option<FunctionId> {
        let heads = lamps.iter().flat_map(|lamp| {
            let fixture = &self.show.fixtures[&lamp.id];
            let def = &self.show.definitions[&fixture.def];
            (0..).map_while(move |head| Some((lamp.id, head, def.head(&fixture.mode, head)?)))
        });
        // Heads with a shared dimmer or yoke count once.
        let mut used = BTreeSet::new();
        let heads = heads.filter(|(id, _, head)| {
            let channel = match drives {
                Drives::Position => head.pan.and(head.tilt),
                Drives::Dimmer => head.dimmer,
                Drives::Colour => head.red,
            };
            head.can(drives) && channel.is_some_and(|channel| used.insert((*id, channel)))
        });
        let fixtures: Vec<_> = heads
            .map(|(fixture, head, _)| EfxFixture {
                fixture,
                head,
                drives,
                backward: false,
                start_offset: 0,
            })
            .collect();
        if fixtures.is_empty() {
            self.effects.left_out.push(format!(
                "{name}: no {what}, because {}",
                match drives {
                    Drives::Position => "nothing moves",
                    Drives::Dimmer => "there is no dimmer",
                    Drives::Colour => "it cannot mix colours",
                }
            ));
            return None;
        }
        if spread != Spread::Parallel && fixtures.len() < 2 {
            return None;
        }
        let mut efx = Efx { shape, spread, fixtures, ..Efx::default() };
        if drives == Drives::Position {
            let ranges = lamps.iter().filter_map(|lamp| lamp.can.moves);
            let (pan, tilt) = ranges.reduce(|a, b| (a.0.max(b.0), a.1.max(b.1)))?;
            let steps = |range: u16| {
                (f32::from(self.wish.swing) / f32::from(range) * 255.0).clamp(1.0, 127.0)
            };
            (efx.width, efx.height) = (steps(pan) as u8, steps(tilt) as u8);
            efx.relative = true;
            efx.x = Axis { offset: 127, ..efx.x };
        }
        let speed = Speed { duration: self.wish.round, ..Speed::default() };
        Some(self.add_with(name, what, speed, FunctionKind::Efx(efx)))
    }

    /// A scene for the lamps that can do it. Only these channels are in it, so that scenes can be combined.
    fn scene(
        &mut self,
        folder: &str,
        name: &str,
        lamps: &[Lamp],
        settings: impl Fn(&Abilities) -> Option<Vec<Setting>>,
    ) -> Option<FunctionId> {
        let mut values = Values::new();
        let mut missing = 0;
        for lamp in lamps {
            match settings(&lamp.can).filter(|settings| !settings.is_empty()) {
                Some(settings) => {
                    values.insert(lamp.id, settings.into_iter().collect());
                }
                None => missing += 1,
            }
        }
        if missing > 0 {
            self.effects
                .left_out
                .push(format!("{folder}/{name}: {missing} of {} lamps cannot do it", lamps.len()));
        }
        let scene = Scene { values, ..Scene::default() };
        (!scene.values.is_empty()).then(|| self.add(folder, name, 300, FunctionKind::Scene(scene)))
    }

    fn add(&mut self, folder: &str, name: &str, fade: u32, kind: FunctionKind) -> FunctionId {
        self.add_with(folder, name, Speed { fade_in: fade, fade_out: fade, duration: 0 }, kind)
    }

    fn add_with(
        &mut self,
        folder: &str,
        name: &str,
        speed: Speed,
        kind: FunctionKind,
    ) -> FunctionId {
        let folder = format!("{}/{folder}", self.wish.folder);
        let known =
            self.show.functions.iter().find(|(_, it)| it.folder == folder && it.name == name);
        let id = known.map_or_else(
            || {
                self.effects.new.functions += 1;
                FunctionId(self.first.functions + self.effects.new.functions - 1)
            },
            |(id, _)| *id,
        );
        self.effects.count += 1;
        let function = Function {
            name: name.into(),
            folder,
            hidden: false,
            speed,
            tempo: Default::default(),
            blend: Default::default(),
            kind,
        };
        self.effects.commands.push(Command::PutFunction(id, function));
        id
    }

    /// Changes the group that is there with this name.
    fn put_group(&mut self, name: &str, lamps: &[Lamp]) -> GroupId {
        let name = format!("{} {name}", self.wish.folder);
        let known = self.show.groups.iter().find(|(_, group)| group.name == name);
        let id = known.map_or_else(
            || {
                self.effects.new.groups += 1;
                GroupId(self.first.groups + self.effects.new.groups - 1)
            },
            |(id, _)| *id,
        );
        let heads = lamps.iter().flat_map(|lamp| {
            let fixture = &self.show.fixtures[&lamp.id];
            let mode = self.show.definitions[&fixture.def].mode(&fixture.mode);
            let count = mode.map_or(1, |mode| mode.heads.len().max(1)) as u16;
            (0..count).map(|head| (lamp.id, head))
        });
        let heads: Vec<_> = heads.collect();
        let mut group =
            FixtureGroup { name, width: heads.len() as u32, height: 1, heads: Vec::new() };
        group.add(heads);
        self.effects.commands.push(Command::PutGroup(id, group));
        id
    }

    fn put_palette(&mut self, name: &str, look: Look) -> PaletteId {
        let known = self.show.palettes.iter().find(|(_, palette)| palette.name == name);
        let made = self.effects.commands.iter().find_map(|command| match command {
            Command::PutPalette(id, palette) if palette.name == name => Some(*id),
            _ => None,
        });
        if let Some(id) = made {
            return id;
        }
        let id = known.map_or_else(
            || {
                self.effects.new.palettes += 1;
                PaletteId(self.first.palettes + self.effects.new.palettes - 1)
            },
            |(id, _)| *id,
        );
        self.effects
            .commands
            .push(Command::PutPalette(id, Palette { name: name.into(), look, fan: None }));
        id
    }
}
