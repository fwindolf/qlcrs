//! The editor of an RGB matrix: which pattern it draws on which fixture group, and a preview.

mod drawn;
mod preview;
mod rules;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::color_picker::{ColorPickerEvent, ColorPickerState, ColorSelect};
use gpui_kit::component::input::{Input, InputEvent, InputState, NumberInput};
use gpui_kit::component::select::Select;
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::{
    Blend, Command, Function, FunctionId, FunctionKind, GroupId, Matrix, MatrixDrives,
    MatrixPicture, MatrixPreview, MatrixText, NoSteps, PatternRef, Show, matrix_steps,
};
use qlcrs_patterns::Patterns;
use qlcrs_script::{Description, Property, PropertyKind};

use self::drawn::{Drawn, entry};
use self::preview::Preview;
use self::rules::{MOST_COLOURS, colour, fit_colours, set_colour, to_sequence};
use super::form::{group, label, problem as problem_line, run_order};
use super::patterns;
use super::speeds::{SpeedSet, Speeds, SpeedsChanged, Time};
use super::tester::Tester;
use crate::icons::QlcIcon;
use crate::launch::script_program;
use crate::session::{Session, SoundBands};
use crate::shared::choice::{Choice, Choices, choices, named, show};
use crate::shared::name_field::{NameField, Named};
use crate::shared::parts::{switch, test_switch, tool, toolbar};
use crate::theme::sizes;

/// Dragging in the colour picker and typing are one edit, once the hand rests this long.
const REST: Duration = Duration::from_millis(250);
/// In a smaller window, the options stand below the preview.
const NARROW: Rems = rems(64.0);
/// Cuts a row of the open list, which shows that there are more.
const PATTERNS: Rems = rems(18.5);
const PLAIN: &str = "Plain Color";

const DRIVES: [(MatrixDrives, &str); 6] = [
    (MatrixDrives::Colour, "Default (RGB)"),
    (MatrixDrives::White, "White"),
    (MatrixDrives::Amber, "Amber"),
    (MatrixDrives::Uv, "UV"),
    (MatrixDrives::Dimmer, "Dimmer"),
    (MatrixDrives::Shutter, "Shutter"),
];
const BLENDS: [(Blend, &str); 4] = [
    (Blend::Normal, "Default (HTP)"),
    (Blend::Mask, "Mask"),
    (Blend::Add, "Additive"),
    (Blend::Subtract, "Subtractive"),
];
pub struct MatrixEditor {
    session: Entity<Session>,
    id: FunctionId,
    pub name: Entity<NameField>,
    tester: Entity<Tester>,
    speeds: Entity<Speeds>,
    shows_speeds: bool,
    preview: Entity<Preview>,
    /// The page is the one in front.
    is_shown: bool,
    patterns: Patterns,
    /// The names of all patterns that come with QLC+. `None` until the engine has answered.
    library: Option<Vec<String>>,
    asking: Option<Task<()>>,
    /// What the fields show.
    show: Arc<Show>,
    function: Option<Function>,
    group: Entity<Choices<Option<GroupId>>>,
    pattern: Entity<Choices<PatternRef>>,
    drawn: Drawn,
    drives: Entity<Choices<MatrixDrives>>,
    blend: Entity<Choices<Blend>>,
    colours: Vec<Entity<ColorPickerState>>,
    /// The colours that were chosen by hand and are no edit yet.
    picked: BTreeSet<usize>,
    /// Of the script that the matrix uses. `None` until it is read, or if there is none.
    description: Option<Description>,
    settings: Vec<Setting>,
    /// Reads the script.
    reading: Option<Task<()>>,
    /// Reads the script of another pattern before the matrix takes it.
    changing: Option<Task<()>>,
    /// Makes an edit of what was changed by hand.
    resting: Option<Task<()>>,
    _fields: Vec<Subscription>,
}

/// The field of a property.
struct Setting {
    property: Property,
    field: Field,
    _changed: Subscription,
}

enum Field {
    List(Entity<Choices<SharedString>>),
    Number(Entity<InputState>),
    Text(Entity<InputState>),
}

impl MatrixEditor {
    pub fn new(
        session: Entity<Session>,
        id: FunctionId,
        is_shown: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = cx.new(|cx| {
            NameField::new(session.clone(), Named::Function(id), "RGB matrix name", window, cx)
        });
        let tester = cx.new(|cx| Tester::new(session.clone(), id, cx));
        let speeds = cx.new(|cx| Speeds::new(window, cx));
        let (group, on_group) = choices(Vec::new(), window, cx, |this: &mut Self, group, _, cx| {
            this.change("Change the fixture group", cx, |_, matrix| matrix.group = group);
        });
        let (pattern, on_pattern) =
            choices(Vec::new(), window, cx, |this: &mut Self, new, window, cx| {
                this.use_pattern(new, window, cx);
            });
        let (drives, on_drives) =
            choices(named(&DRIVES), window, cx, |this: &mut Self, drives, _, cx| {
                let accepted = this.accepted();
                this.change("Change the control mode", cx, |blend, matrix| {
                    matrix.drives = drives;
                    fit_colours(matrix, *blend, accepted);
                });
            });
        let (blend, on_blend) =
            choices(named(&BLENDS), window, cx, |this: &mut Self, blend, _, cx| {
                let accepted = this.accepted();
                this.change("Change the blend mode", cx, |old, matrix| {
                    *old = blend;
                    fit_colours(matrix, blend, accepted);
                });
            });
        let mut fields = vec![on_group, on_pattern, on_drives, on_blend];
        fields.push(cx.observe_in(&session, window, |this, _, window, cx| this.follow(window, cx)));
        fields.push(cx.subscribe(&speeds, |this, _, _: &SpeedsChanged, cx| this.take_speeds(cx)));
        let colours: Vec<_> =
            (0..MOST_COLOURS).map(|_| cx.new(|cx| ColorPickerState::new(window, cx))).collect();
        fields.extend(colours.iter().enumerate().map(|(index, picker)| {
            cx.subscribe(picker, move |this, _, _: &ColorPickerEvent, cx| {
                this.picked.insert(index);
                this.rest(cx);
            })
        }));
        fields.push(cx.subscribe(&session, |this, _, SoundBands(levels), cx| {
            this.preview.update(cx, |preview, _| preview.hear(levels));
        }));
        cx.on_release({
            let me = cx.entity_id();
            move |this, cx| {
                this.session.update(cx, |session, cx| session.watch_bands(me, 0, cx));
            }
        })
        .detach();
        let mut this = Self {
            session,
            id,
            name,
            tester,
            speeds,
            shows_speeds: false,
            preview: cx.new(|_| Preview::default()),
            is_shown,
            patterns: match script_program() {
                Some(program) => Patterns::default().with_script_program(program),
                None => Patterns::default(),
            },
            library: None,
            asking: None,
            show: Arc::default(),
            function: None,
            group,
            pattern,
            drawn: Drawn::new(window, cx),
            drives,
            blend,
            colours,
            picked: BTreeSet::new(),
            description: None,
            settings: Vec::new(),
            reading: None,
            changing: None,
            resting: None,
            _fields: fields,
        };
        this.follow(window, cx);
        this
    }

    /// Asks again until there is an answer, because the engine may be away.
    fn read_library(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.library.is_some() || self.asking.is_some() {
            return;
        }
        let names = patterns::names(&self.session, cx);
        self.asking = Some(cx.spawn_in(window, async move |this, cx| {
            let names = names.await;
            // The editor may be closed by now.
            _ = this.update_in(cx, |this, window, cx| {
                this.asking = None;
                if names.is_some() {
                    this.library = names;
                    this.list_patterns(window, cx);
                }
            });
        }));
    }

    fn list_patterns(&self, window: &mut Window, cx: &mut Context<Self>) {
        let own = [
            (PatternRef::Plain, PLAIN),
            (PatternRef::Text(MatrixText::new()), "Text"),
            (PatternRef::Picture(MatrixPicture::default()), "Image"),
            (PatternRef::Sound, "Audio Spectrum"),
        ];
        let own = own.map(|(value, title)| Choice { value, title: title.into() });
        let names: BTreeSet<_> =
            self.show.scripts.keys().chain(self.library.iter().flatten()).collect();
        let script = |name: &String| Choice {
            value: PatternRef::Script(name.clone()),
            title: name.clone().into(),
        };
        let patterns = own.into_iter().chain(names.into_iter().map(script)).collect();
        self.pattern.update(cx, |field, cx| field.set_items(patterns, window, cx));
        if let Some(matrix) = self.matrix() {
            show(&self.pattern, &entry(&matrix.pattern), window, cx);
        }
    }

    fn matrix(&self) -> Option<&Matrix> {
        matrix_of(self.function.as_ref()?)
    }

    /// How many colours the pattern uses.
    fn accepted(&self) -> usize {
        let own = self.matrix().and_then(|matrix| matrix.pattern.colour_count());
        own.unwrap_or_else(|| {
            self.description.as_ref().map_or(0, |script| script.colours.min(MOST_COLOURS))
        })
    }

    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.read_library(window, cx);
        let session = self.session.read(cx);
        let now = session.now().show.clone();
        let function = session.draft(self.id).cloned();
        cx.notify();
        if Arc::ptr_eq(&now, &self.show) && function == self.function {
            return;
        }
        let before = std::mem::replace(&mut self.show, now.clone());
        let old = std::mem::replace(&mut self.function, function);
        let Some(function) = self.function.clone() else { return };
        let Some(matrix) = matrix_of(&function) else { return };

        if before.groups != now.groups || old.is_none() {
            let none = Choice { value: None, title: "None".into() };
            let group = |(&id, group): (_, &qlcrs_core::FixtureGroup)| Choice {
                value: Some(id),
                title: format!("{}, {} \u{d7} {}", group.name, group.width, group.height).into(),
            };
            let groups = std::iter::once(none).chain(now.groups.iter().map(group)).collect();
            self.group.update(cx, |field, cx| field.set_items(groups, window, cx));
        }
        if !before.scripts.keys().eq(now.scripts.keys()) || old.is_none() {
            self.list_patterns(window, cx);
        }
        show(&self.group, &matrix.group, window, cx);
        show(&self.pattern, &entry(&matrix.pattern), window, cx);
        show(&self.drives, &matrix.drives, window, cx);
        show(&self.blend, &function.blend, window, cx);
        let shown = old.as_ref().and_then(matrix_of);
        if shown.is_none_or(|shown| shown.pattern != matrix.pattern) {
            self.drawn.show(&matrix.pattern, window, cx);
        }
        for (index, picker) in self.colours.iter().enumerate() {
            let new = colour(matrix, index);
            if shown.is_none_or(|shown| colour(shown, index) != new) {
                picker.update(cx, |picker, cx| match new {
                    Some(new) => picker.set_value(rgb(new), window, cx),
                    None => picker.clear_value(window, cx),
                });
            }
        }
        self.speeds.update(cx, |speeds, cx| {
            speeds.show(|part| Time::Is(part.of(function.speed)), function.tempo, window, cx);
        });
        // The script comes with the answer to the edit.
        if let PatternRef::Script(name) = &matrix.pattern
            && !now.scripts.contains_key(name)
            && self.library.iter().flatten().any(|known| known == name)
        {
            return;
        }
        let reads = |matrix: &Matrix| (matrix.pattern.clone(), matrix.properties.clone());
        if shown.map(reads) != Some(reads(matrix)) || before.scripts != now.scripts {
            self.read_script(window, cx);
        }
        let plays = |function: &Function| (function.kind.clone(), function.speed, function.tempo);
        let is_same = old.as_ref().map(plays) == Some(plays(&function))
            && before.groups == now.groups
            && before.scripts == now.scripts;
        if !is_same {
            self.play(cx);
        }
    }

    /// They find pictures where the engine finds them.
    fn patterns(&self, cx: &App) -> Patterns {
        self.patterns.in_folder(self.session.read(cx).now().folder.clone())
    }

    fn play(&self, cx: &mut Context<Self>) {
        self.listen(cx);
        let Some(function) = self.function.clone().filter(|_| self.is_shown) else { return };
        let (show, patterns) = (self.show.clone(), self.patterns(cx));
        self.preview.update(cx, |preview, cx| preview.play(show, function, patterns, cx));
    }

    /// The preview only moves while somebody sees it.
    pub fn show_on_page(&mut self, is_shown: bool, cx: &mut Context<Self>) {
        self.is_shown = is_shown;
        match is_shown {
            true => self.play(cx),
            false => {
                self.listen(cx);
                self.preview.update(cx, |preview, _| preview.stop());
            }
        }
    }

    /// The preview hears the sound while somebody sees it.
    fn listen(&self, cx: &mut Context<Self>) {
        let matrix = self.matrix().filter(|_| self.is_shown);
        let bands = matrix.map_or(0, |matrix| MatrixPreview::bands(&self.show, matrix));
        let who = cx.entity_id();
        self.session.update(cx, |session, cx| session.watch_bands(who, bands, cx));
    }

    fn describe(
        &self,
        script: Option<Arc<str>>,
        properties: BTreeMap<String, String>,
        cx: &App,
    ) -> Task<Option<Description>> {
        let patterns = self.patterns.clone();
        cx.background_spawn(async move { patterns.describe(&script?, &properties) })
    }

    fn read_script(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(matrix) = self.matrix() else { return };
        let script = match &matrix.pattern {
            PatternRef::Script(name) => self.show.scripts.get(name).cloned(),
            _ => None,
        };
        let read = self.describe(script, matrix.properties.clone(), cx);
        self.reading = Some(cx.spawn_in(window, async move |this, cx| {
            let description = read.await;
            // The editor may be closed by now.
            let _ = this.update_in(cx, |this, window, cx| {
                this.show_settings(description, window, cx);
            });
        }));
    }

    fn show_settings(
        &mut self,
        description: Option<Description>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let properties = description.as_ref().map_or(&[][..], |script| &script.properties);
        let what = |property: &Property| (property.name.clone(), property.kind.clone());
        let is_same = (self.settings.iter().map(|setting| what(&setting.property)))
            .eq(properties.iter().map(what));
        if is_same {
            for (setting, property) in self.settings.iter_mut().zip(properties) {
                if setting.property.value != property.value {
                    setting.property.value = property.value.clone();
                    setting.field.show(&property.value, window, cx);
                }
            }
        } else {
            self.settings =
                properties.iter().map(|property| Setting::new(property, window, cx)).collect();
        }
        self.description = description;
        cx.notify();
    }

    /// Reads the script first, because the colours have to fit it.
    fn use_pattern(&mut self, pattern: PatternRef, window: &mut Window, cx: &mut Context<Self>) {
        self.take_typed(cx);
        // Choosing it again keeps the text and the picture.
        if self.matrix().is_some_and(|matrix| entry(&matrix.pattern) == pattern) {
            // Another one that is still being read is not wanted any more.
            self.changing = None;
            return;
        }
        let session = self.session.clone();
        let known = match &pattern {
            PatternRef::Script(name) => self.show.scripts.get(name).cloned(),
            _ => None,
        };
        self.changing = Some(cx.spawn_in(window, async move |this, cx| {
            let (script, new) = match (&pattern, known) {
                (PatternRef::Script(name), None) => {
                    let Some(script) = patterns::script(&session, name, cx).await else {
                        _ = this.update_in(cx, |this, window, cx| this.list_patterns(window, cx));
                        return;
                    };
                    let new = Command::PutScript(name.clone(), script.clone());
                    (Some(script), Some(new))
                }
                (_, known) => (known, None),
            };
            let read = this.update(cx, |this, cx| {
                let properties = this.matrix().map(|matrix| matrix.properties.clone());
                this.describe(script, properties.unwrap_or_default(), cx)
            });
            // The editor may be closed by now.
            let Ok(read) = read else { return };
            let script = read.await;
            let used = pattern.colour_count();
            let accepted =
                used.or(script.as_ref().map(|script| script.colours)).unwrap_or_default();
            let use_it = |function: &mut Function| {
                let FunctionKind::Matrix(matrix) = &mut function.kind else { return };
                matrix.pattern = pattern;
                if let Some(script) = script {
                    matrix.properties.retain(|name, _| {
                        script.properties.iter().any(|property| property.name == *name)
                    });
                }
                fit_colours(matrix, function.blend, accepted);
            };
            _ = this.update(cx, |this, cx| {
                this.edit_after(new.into_iter().collect(), "Change the pattern", cx, use_it);
            });
        }));
    }

    fn edit(&mut self, what: &str, cx: &mut Context<Self>, change: impl FnOnce(&mut Function)) {
        self.edit_after(Vec::new(), what, cx, change);
    }

    /// The first commands are part of the same edit.
    fn edit_after(
        &mut self,
        mut commands: Vec<Command>,
        what: &str,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Function),
    ) {
        let Some(old) = self.session.read(cx).draft(self.id) else { return };
        let mut new = old.clone();
        change(&mut new);
        if new != *old {
            let label = format!("{what} of {}", new.name);
            commands.push(Command::PutFunction(self.id, new));
            self.session.update(cx, |session, cx| session.edit(label, commands, cx));
        }
    }

    fn change(
        &mut self,
        what: &str,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Blend, &mut Matrix),
    ) {
        self.edit(what, cx, |function| {
            if let FunctionKind::Matrix(matrix) = &mut function.kind {
                change(&mut function.blend, matrix);
            }
        });
    }

    fn rest(&mut self, cx: &mut Context<Self>) {
        self.resting = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(REST).await;
            let _ = this.update(cx, |this, cx| this.take_typed(cx));
        }));
    }

    /// Takes the colours that were picked, and settings that differ from those of the matrix.
    fn take_typed(&mut self, cx: &mut Context<Self>) {
        self.resting = None;
        let picked = std::mem::take(&mut self.picked).into_iter();
        let Some(matrix) = self.matrix() else { return };
        let colours: Vec<_> = picked
            .map(|index| (index, self.colours[index].read(cx).value().map(rgb_of)))
            .filter(|&(index, picked)| picked.is_some() && picked != colour(matrix, index))
            .collect();
        let settings = self.settings.iter().filter_map(|setting| {
            let value = setting.field.value(&setting.property.kind, cx)?;
            (value != setting.property.value).then(|| (setting.property.name.clone(), value))
        });
        let settings: Vec<_> = settings.collect();
        let pattern = self.drawn.read(&matrix.pattern, cx);
        let is_drawn = pattern != matrix.pattern;
        if colours.is_empty() && settings.is_empty() && !is_drawn {
            return;
        }
        let accepted = self.accepted();
        let what = match (colours.is_empty(), is_drawn, &pattern) {
            (false, ..) => "Change the colours",
            (_, true, PatternRef::Picture(_)) => "Change the picture",
            (_, true, _) => "Change the text",
            _ => "Change the properties",
        };
        self.change(what, cx, |blend, matrix| {
            colours.into_iter().for_each(|(index, new)| set_colour(matrix, index, new));
            matrix.properties.extend(settings);
            matrix.pattern = pattern;
            fit_colours(matrix, *blend, accepted);
        });
    }

    fn take_speeds(&mut self, cx: &mut Context<Self>) {
        for SpeedSet(part, time) in self.speeds.update(cx, |speeds, cx| speeds.typed(cx)) {
            self.edit("Change the speed", cx, |function| {
                function.speed = part.put(time, function.speed);
            });
        }
    }

    pub fn finish_typing(&mut self, cx: &mut Context<Self>) {
        self.take_typed(cx);
        self.take_speeds(cx);
        self.name.update(cx, |name, cx| name.finish(cx));
    }

    fn save_as_sequence(&mut self, cx: &mut Context<Self>) {
        self.take_typed(cx);
        let (show, id) = (self.show.clone(), self.id);
        let Some(matrix) = self.session.read(cx).draft(id).and_then(matrix_of).cloned() else {
            return;
        };
        let mut patterns = self.patterns(cx);
        let draw = cx.background_spawn(async move { matrix_steps(&show, &matrix, &mut patterns) });
        let session = self.session.clone();
        // It does not stop when somebody opens another function.
        cx.spawn(async move |_, cx| {
            let steps = draw.await;
            session.update(cx, |session, cx| {
                let show = session.now().show.clone();
                let commands = steps
                    .and_then(|steps| to_sequence(&show, id, steps).ok_or(NoSteps::DrawsNothing));
                match commands {
                    Ok(commands) => session.edit("Add Sequence".into(), commands, cx),
                    Err(NoSteps::DrawsNothing) => {
                        session.tell("The pattern draws nothing that can be saved.", cx);
                    }
                    Err(NoSteps::TooMany) => {
                        session.tell("The pattern has too many steps for a sequence.", cx);
                    }
                    Err(NoSteps::Fails) => {
                        session.tell("The pattern failed, so there is no sequence.", cx);
                    }
                }
            });
        })
        .detach();
    }

    fn tools(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let runs = self.tester.read(cx).is_running(cx);
        let can_test = !self.session.read(cx).now().live.operating;
        let has_group = self.matrix().is_some_and(|matrix| matrix.group.is_some());
        let squares = self.preview.read(cx).squares;
        toolbar(cx)
            .child(
                switch("speeds", QlcIcon::Speed, "Speed dial", true, self.shows_speeds, cx)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.shows_speeds = !this.shows_speeds;
                        cx.notify();
                    })),
            )
            .child(
                tool("save-as-sequence", QlcIcon::Sequence, "Save as sequence", has_group)
                    .on_click(cx.listener(|this, _, _, cx| this.save_as_sequence(cx))),
            )
            .child(
                switch("squares", QlcIcon::Square, "Squares in the preview", true, squares, cx)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.preview.update(cx, |preview, cx| {
                            preview.squares = !preview.squares;
                            cx.notify();
                        });
                        cx.notify();
                    })),
            )
            .child(test_switch(can_test, runs, cx).on_click(cx.listener(move |this, _, _, cx| {
                this.tester.update(cx, |tester, cx| match runs {
                    true => tester.stop(cx),
                    false => tester.start(cx),
                });
            })))
            .child(label("Fixture group", cx).ml_2())
            .child(
                div()
                    .id("fixture-group")
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .child(Select::new(&self.group).accessibility_label("Fixture group")),
            )
    }

    /// The colours that the pattern uses. All but the first can be taken away.
    fn colour_fields(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let is_mask = self.function.as_ref().is_some_and(|function| function.blend == Blend::Mask);
        let matrix = self.matrix();
        let field = |(index, picker): (usize, &Entity<ColorPickerState>)| {
            let name = format!("Color {}", index + 1);
            let is_set = matrix.is_some_and(|matrix| colour(matrix, index).is_some());
            h_flex()
                .gap_1()
                .child(
                    div().id(("color", index)).test_support().flex_1().min_w_0().child(
                        match index == 0 && is_mask {
                            // A mask is always white.
                            true => div()
                                .h(sizes(cx).control)
                                .rounded(cx.theme().radius)
                                .bg(white())
                                .into_any_element(),
                            false => ColorSelect::new(picker)
                                .placeholder("None")
                                .featured_colors(LAMPS.map(|lamp| rgb(lamp).into()).to_vec())
                                .accessibility_label(name)
                                .into_any_element(),
                        },
                    ),
                )
                .when(index > 0, |line| {
                    line.child(
                        tool(RESETS[index - 1], QlcIcon::Close, "Reset color", is_set).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.change("Reset a color", cx, |_, matrix| {
                                    set_colour(matrix, index, None);
                                });
                            }),
                        ),
                    )
                })
        };
        v_flex().gap_2().children(self.colours.iter().enumerate().take(self.accepted()).map(field))
    }

    fn options(&self, cx: &mut Context<Self>) -> Div {
        let drives = Select::new(&self.drives).accessibility_label("Control mode");
        let blend = Select::new(&self.blend).accessibility_label("Blend mode");
        let has_colours = self.accepted() > 0;
        let pattern = group("Pattern")
            .child(div().id("pattern").test_support().child(
                Select::new(&self.pattern).accessibility_label("Pattern").menu_max_h(PATTERNS),
            ))
            .child(line("Control mode".into(), drives, cx))
            .when(has_colours, |group| group.child(line("Blend mode".into(), blend, cx)));
        let settings: Vec<_> = (self.settings.iter())
            .map(|setting| {
                let name = SharedString::from(setting.property.label.clone());
                line(name.clone(), setting.field.element(name), cx)
            })
            .collect();
        let colours = has_colours.then(|| self.colour_fields(cx));
        let drawn = self.matrix().map(|matrix| matrix.pattern.clone());
        let drawn = drawn.map(|pattern| self.drawn.groups(&pattern, cx)).unwrap_or_default();
        let devices = &self.session.read(cx).now().devices;
        let problem = match self.matrix().map(|matrix| &matrix.pattern) {
            Some(PatternRef::Sound) => devices.input_problem.clone(),
            _ => devices.matrix_problems.get(&self.id).cloned(),
        };
        // Below the fields, so that none moves when it comes.
        let problem =
            problem.map(|text| div().id("problem").test_support().child(problem_line(text, cx)));
        v_flex()
            .flex_shrink_0()
            // Room for the mark of the focus.
            .pr_1()
            .gap_4()
            .child(pattern.children(colours))
            .children(drawn)
            .children(problem)
            .when(!settings.is_empty(), |all| all.child(group("Properties").children(settings)))
    }

    fn order(&self, cx: &mut Context<Self>) -> Div {
        run_order(
            self.matrix().map(|matrix| (matrix.order, matrix.backward)),
            cx,
            |this, order, cx| {
                this.change("Change the run order", cx, |_, matrix| matrix.order = order);
            },
            |this, backward, cx| {
                this.change("Change the direction", cx, |_, matrix| matrix.backward = backward);
            },
        )
    }
}

/// The colours that lamps can make at full strength.
const LAMPS: [u32; 8] =
    [0xff_0000, 0x00_ff00, 0x00_00ff, 0x00_ffff, 0xff_00ff, 0xff_ff00, 0xff_ffff, 0x00_0000];

/// The picker calculates with other numbers, so cutting off would change the colour.
fn rgb_of(colour: Hsla) -> u32 {
    let Rgba { r, g, b, .. } = colour.into();
    [r, g, b].iter().fold(0, |rgb, part| rgb << 8 | (part * 255.0).round() as u32)
}

const RESETS: [&str; MOST_COLOURS - 1] =
    ["reset-color-2", "reset-color-3", "reset-color-4", "reset-color-5"];

fn matrix_of(function: &Function) -> Option<&Matrix> {
    if let FunctionKind::Matrix(matrix) = &function.kind { Some(matrix) } else { None }
}

/// A field with its name in front.
fn line(name: SharedString, field: impl IntoElement, cx: &App) -> Div {
    h_flex()
        .gap_2()
        .child(label(name.clone(), cx).w(relative(0.4)))
        .child(div().id(name).test_support().flex_1().min_w_0().child(field))
}

impl Setting {
    fn new(property: &Property, window: &mut Window, cx: &mut Context<MatrixEditor>) -> Self {
        let value = property.value.clone();
        let (field, changed) = match &property.kind {
            PropertyKind::List(values) => {
                let choice = |value: &String| Choice {
                    value: SharedString::from(value.clone()),
                    title: value.clone().into(),
                };
                let all = values.iter().map(choice).collect();
                let (field, changed) =
                    choices(all, window, cx, |this: &mut MatrixEditor, _, _, cx| {
                        this.take_typed(cx);
                    });
                (Field::List(field), changed)
            }
            kind => {
                let (least, most) = match kind {
                    PropertyKind::Range(least, most) => (f64::from(*least), f64::from(*most)),
                    // The limits of QLC+.
                    _ => (-1_000_000.0, 1_000_000.0),
                };
                let is_text = *kind == PropertyKind::Text;
                let input = cx.new(|cx| {
                    let input = InputState::new(window, cx);
                    if is_text { input } else { input.min(least).max(most).step(1.0) }
                });
                let changed = cx.subscribe(&input, |this, _, event, cx| match event {
                    InputEvent::Change => this.rest(cx),
                    InputEvent::PressEnter { .. } | InputEvent::Blur => this.take_typed(cx),
                    _ => {}
                });
                (if is_text { Field::Text(input) } else { Field::Number(input) }, changed)
            }
        };
        field.show(&value, window, cx);
        Self { property: property.clone(), field, _changed: changed }
    }
}

impl Field {
    fn show(&self, value: &str, window: &mut Window, cx: &mut App) {
        match self {
            Self::List(field) => show(field, &value.to_owned().into(), window, cx),
            Self::Number(input) | Self::Text(input) => {
                if input.read(cx).value() != value {
                    let value = value.to_owned();
                    input.update(cx, |input, cx| input.set_value(value, window, cx));
                }
            }
        }
    }

    /// As the project writes it. `None` if the text is no number.
    fn value(&self, kind: &PropertyKind, cx: &App) -> Option<String> {
        match (self, kind) {
            (Self::List(field), _) => field.read(cx).selected_value().map(ToString::to_string),
            (Self::Number(input), PropertyKind::Range(least, most)) => {
                let number: i32 = input.read(cx).value().trim().parse().ok()?;
                Some(number.clamp(*least, *most).to_string())
            }
            (Self::Number(input), _) => {
                let number: f64 = input.read(cx).value().trim().parse().ok()?;
                Some(((number * 1000.0).round() / 1000.0).to_string())
            }
            (Self::Text(input), _) => Some(input.read(cx).value().to_string()),
        }
    }

    fn element(&self, name: SharedString) -> AnyElement {
        match self {
            Self::List(field) => Select::new(field).accessibility_label(name).into_any_element(),
            Self::Number(input) => {
                NumberInput::new(input).accessibility_label(name).into_any_element()
            }
            Self::Text(input) => Input::new(input).aria_label(name).into_any_element(),
        }
    }
}

impl Render for MatrixEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let group = self.matrix().and_then(|matrix| matrix.group);
        let dark = |why: &'static str| {
            let dark = h_flex().size_full().justify_center().bg(black()).text_color(white());
            dark.child(why).into_any_element()
        };
        let stage = match group {
            None => dark("No fixture group to control"),
            Some(_) => self.preview.clone().into_any_element(),
        };
        let stage = div()
            .id("matrix-preview")
            .test_support()
            .min_h_0()
            .rounded(cx.theme().radius)
            .overflow_hidden()
            .child(stage);
        let (order, options) = (self.order(cx), self.options(cx));
        let is_narrow = window.viewport_size().width < NARROW.to_pixels(window.rem_size());
        let content = if is_narrow {
            v_flex()
                .id("matrix-options")
                .overflow_y_scroll()
                .child(stage.h_40().flex_shrink_0())
                .child(options)
                .child(order)
        } else {
            h_flex()
                .id("matrix-parts")
                .items_stretch()
                .child(v_flex().flex_1().min_w_0().gap_3().child(stage.flex_1()).child(order))
                .child(
                    options
                        .id("matrix-options")
                        .w_80()
                        .flex_shrink_0()
                        .h_full()
                        .overflow_y_scroll(),
                )
        };
        v_flex()
            .size_full()
            .child(toolbar(cx).child(self.name.clone()))
            .child(self.tools(cx))
            .when(self.shows_speeds, |all| all.child(self.speeds.clone()))
            .child(content.flex_1().min_h_0().p_3().gap_3())
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Hsla, TestAppContext, rgb};
    use qlcrs_core::{
        Command, FixtureGroup, FixtureId, Function, FunctionId, FunctionKind, GroupHead, GroupId,
        Matrix, MatrixDrives, PatternRef, RunOrder,
    };

    use super::{matrix_of, rgb_of};
    use crate::session::Status;
    use crate::testing::{Screen, open};

    const LOOP: FunctionId = FunctionId(6);
    const COLUMNS: FunctionId = FunctionId(900);
    const DIMMERS: GroupId = GroupId(90);
    const GREY: u32 = 0x80_8080;
    /// Draws a column of the first colour.
    const COLUMN: &str = r#"({
        apiVersion: 2, name: "Column", acceptColors: 2, width: 1,
        properties: ["name:width|type:list|display:Width|values:One,Two|write:setWidth|read:getWidth"],
        setWidth: function (width) { this.width = width === "Two" ? 2 : 1; },
        getWidth: function () { return this.width === 2 ? "Two" : "One"; },
        rgbMapStepCount: function (width, height) { return width; },
        rgbMap: function (width, height, rgb, step) {
            var line = [];
            for (var x = 0; x < width; x++) { line[x] = x === step ? rgb : 0; }
            return [line];
        },
    })"#;

    fn wait_for(screen: &Screen, wanted: impl Fn(&Matrix) -> bool, cx: &mut TestAppContext) {
        screen.wait(cx, |session| {
            let function = session.now().show.functions.get(&COLUMNS);
            function.and_then(matrix_of).is_some_and(&wanted)
        });
    }

    #[test]
    fn a_colour_comes_back_from_the_picker_as_it_was() {
        for colour in (0..=0xff_ffff).step_by(4099) {
            assert_eq!(rgb_of(Hsla::from(rgb(colour))), colour, "{colour:06x}");
        }
    }

    #[gpui_kit::test]
    fn a_matrix_is_changed_tested_and_saved_as_a_sequence(cx: &mut TestAppContext) {
        let (screen, _) = open("matrix", cx);
        let head = |head: u16| GroupHead { x: head.into(), y: 0, fixture: FixtureId(1), head };
        let group = FixtureGroup {
            name: "Dimmers".into(),
            width: 3,
            height: 1,
            heads: (0..3).map(head).collect(),
        };
        let matrix = Matrix {
            group: Some(DIMMERS),
            pattern: PatternRef::Script("Column".into()),
            properties: Default::default(),
            colours: vec![Some(GREY), Some(0)],
            drives: MatrixDrives::Dimmer,
            order: RunOrder::Loop,
            backward: false,
        };
        let function = Function {
            name: "Columns".into(),
            folder: String::new(),
            hidden: false,
            speed: Default::default(),
            tempo: Default::default(),
            blend: Default::default(),
            kind: FunctionKind::Matrix(matrix),
        };
        let commands = vec![
            Command::PutScript("Column".into(), COLUMN.into()),
            Command::PutGroup(DIMMERS, group),
            Command::PutFunction(COLUMNS, function),
        ];
        screen.session.update(cx, |session, cx| session.edit("Add".into(), commands, cx));
        wait_for(&screen, |_| true, cx);
        screen.click(("function", COLUMNS.0 as usize), cx);

        screen.click("Ping Pong", cx);
        screen.click("Backward", cx);
        wait_for(&screen, |matrix| matrix.order == RunOrder::PingPong && matrix.backward, cx);
        // Its button is there once the script is read.
        screen.click("reset-color-2", cx);
        wait_for(&screen, |matrix| matrix.colours == [Some(GREY), None], cx);

        // The library is there, too, if the engine was away when the editor opened.
        screen.click(("function", LOOP.0 as usize), cx);
        screen.session.update(cx, |session, cx| session.reconnect(cx));
        screen.click(("function", COLUMNS.0 as usize), cx);
        screen.wait(cx, |session| matches!(session.status, Status::Connected));
        screen.settle(cx);
        // Rows comes after Column.
        screen.click("pattern", cx);
        screen.press(&["down", "enter"], cx);
        let rows = PatternRef::Script("Rows".into());
        wait_for(&screen, |matrix| matrix.pattern == rows, cx);
        screen.click("undo", cx);
        wait_for(&screen, |matrix| matrix.pattern != rows, cx);

        screen.click("test", cx);
        screen.wait(cx, |session| session.is_active(COLUMNS));
        screen.click("test", cx);
        screen.wait(cx, |session| !session.is_active(COLUMNS));

        screen.click("save-as-sequence", cx);
        screen.wait(cx, |session| {
            session.now().show.functions.values().any(|function| match &function.kind {
                // There and back.
                FunctionKind::Sequence(sequence) => {
                    function.name == "Columns Sequence" && sequence.steps.len() == 4
                }
                _ => false,
            })
        });
    }
}
