//! The editor of an RGB matrix: which pattern it draws on which fixture group, and a preview.

mod drawn;
mod gallery;
mod modern;
mod preview;
mod rules;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::button::Button;
use gpui_kit::component::color_picker::{ColorPickerEvent, ColorPickerState, ColorSelect};
use gpui_kit::component::menu::DropdownMenu as _;
use gpui_kit::component::select::Select;
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::{
    Blend, CentralColour, CentralColourId, Command, Function, FunctionId, FunctionKind, GroupId,
    Matrix, MatrixDrives, MatrixPreview, NoSteps, PatternRef, RunOrder, Show, matrix_steps,
};
use qlcrs_language::{text, tr};
use qlcrs_patterns::Patterns;
use qlcrs_script::{Description, Property};

use self::drawn::Drawn;
use self::preview::Preview;
use self::rules::{MOST_COLOURS, colour, fit_colours, set_colour, to_sequence};
use super::central::{colour_menu, first_name, new_item};
use super::edits::changed;
use super::form::{group, label, run_order};
use super::inspector::watch_room;
use super::speeds::{SpeedSet, Speeds, SpeedsChanged, Time};
use super::tester::Tester;
use crate::icons::QlcIcon;
use crate::session::{Session, SoundBands};
use crate::shared::choice::{Choice, Choices, choices, named, show};
use crate::shared::form::problem as problem_line;
use crate::shared::name_field::{NameField, Named};
use crate::shared::parts::{switch, test_switch, tool, toolbar};
use crate::shared::patterns::{self, entry};
use crate::shared::script_field::ScriptField;
use crate::theme::{offers_central_colours, sizes};

/// Dragging in the colour picker and typing are one edit, once the hand rests this long.
const REST: Duration = Duration::from_millis(250);
/// In a smaller window, the options stand below the preview.
const NARROW: Rems = rems(64.0);
/// Cuts a row of the open list, which shows that there are more.
const PATTERNS: Rems = rems(18.5);

const DRIVES: [(MatrixDrives, &str); 6] = [
    (MatrixDrives::Colour, text!("Default (RGB)")),
    (MatrixDrives::White, text!("White")),
    (MatrixDrives::Amber, text!("Amber")),
    (MatrixDrives::Uv, text!("UV")),
    (MatrixDrives::Dimmer, text!("Dimmer")),
    (MatrixDrives::Shutter, text!("Shutter")),
];
const BLENDS: [(Blend, &str); 4] = [
    (Blend::Normal, text!("Default (HTP)")),
    (Blend::Mask, text!("Mask")),
    (Blend::Add, text!("Additive")),
    (Blend::Subtract, text!("Subtractive")),
];
pub struct MatrixEditor {
    session: Entity<Session>,
    id: FunctionId,
    pub name: Entity<NameField>,
    tester: Entity<Tester>,
    speeds: Entity<Speeds>,
    shows_speeds: bool,
    /// The modern look has all patterns in sight, and the options beside them.
    has_inspector: bool,
    /// Beside something else, it has no room for an inspector of its own.
    stands_beside: bool,
    /// Draws the pictures of the patterns.
    drawing: Option<Task<()>>,
    gallery_scroll: UniformListScrollHandle,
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
    settings: Vec<ScriptField>,
    /// Reads the script.
    reading: Option<Task<()>>,
    /// Reads the script of another pattern before the matrix takes it.
    changing: Option<Task<()>>,
    /// Makes an edit of what was changed by hand.
    resting: Option<Task<()>>,
    _fields: Vec<Subscription>,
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
            NameField::new(session.clone(), Named::Function(id), tr!("RGB matrix name"), window, cx)
        });
        let tester = cx.new(|cx| Tester::new(session.clone(), id, cx));
        let speeds = cx.new(|cx| Speeds::new(window, cx));
        let (group, on_group) = choices(Vec::new(), window, cx, |this: &mut Self, group, _, cx| {
            this.change(tr!("Change the fixture group"), cx, |_, matrix| matrix.group = group);
        });
        let (pattern, on_pattern) =
            choices(Vec::new(), window, cx, |this: &mut Self, new, window, cx| {
                this.use_pattern(new, window, cx);
            });
        let (drives, on_drives) =
            choices(named(&DRIVES), window, cx, |this: &mut Self, drives, _, cx| {
                let accepted = this.accepted();
                this.change(tr!("Change the control mode"), cx, |blend, matrix| {
                    matrix.drives = drives;
                    fit_colours(matrix, *blend, accepted);
                });
            });
        let (blend, on_blend) =
            choices(named(&BLENDS), window, cx, |this: &mut Self, blend, _, cx| {
                let accepted = this.accepted();
                this.change(tr!("Change the blend mode"), cx, |old, matrix| {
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
        fields.extend(watch_room(window, cx, |this, window, cx| this.arrange(window, cx)));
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
            has_inspector: false,
            stands_beside: false,
            drawing: None,
            gallery_scroll: UniformListScrollHandle::new(),
            preview: cx.new(|_| Preview::default()),
            is_shown,
            patterns: patterns::drawing(),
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
        this.arrange(window, cx);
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
                    this.draw_gallery(cx);
                }
            });
        }));
    }

    fn list_patterns(&self, window: &mut Window, cx: &mut Context<Self>) {
        let patterns = patterns::all(&self.show, self.library.as_ref());
        self.pattern.update(cx, |field, cx| field.set_items(patterns, window, cx));
        if let Some(matrix) = self.matrix() {
            show(&self.pattern, &entry(&matrix.pattern), window, cx);
        }
        self.reveal_pattern();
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
            let none = Choice { value: None, title: tr!("None").into() };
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
                setting.show(&property.value, window, cx);
            }
        } else {
            self.settings = properties
                .iter()
                .map(|property| {
                    ScriptField::new(property, window, cx, |this: &mut Self, is_done, cx| {
                        if is_done { this.take_typed(cx) } else { this.rest(cx) }
                    })
                })
                .collect();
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
                this.edit_after(new.into_iter().collect(), tr!("Change the pattern"), cx, use_it);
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
        let label = |name: &str| tr!("{what} of {name}", what, name);
        let Some((label, command)) = changed(self.id, old, label, change) else { return };
        commands.push(command);
        self.session.update(cx, |session, cx| session.edit(label, commands, cx));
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
            let value = setting.value(cx)?;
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
            (false, ..) => tr!("Change the colors"),
            (_, true, PatternRef::Picture(_)) => tr!("Change the picture"),
            (_, true, _) => tr!("Change the text"),
            _ => tr!("Change the properties"),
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
            self.edit(tr!("Change the speed"), cx, |function| {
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
                    Ok(commands) => session.edit(tr!("Add Sequence").into(), commands, cx),
                    Err(NoSteps::DrawsNothing) => {
                        session.tell(tr!("The pattern draws nothing that can be saved."), cx);
                    }
                    Err(NoSteps::TooMany) => {
                        session.tell(tr!("The pattern has too many steps for a sequence."), cx);
                    }
                    Err(NoSteps::Fails) => {
                        session.tell(tr!("The pattern failed, so there is no sequence."), cx);
                    }
                }
            });
        })
        .detach();
    }

    fn preview_tools(&self, cx: &mut Context<Self>) -> [Button; 3] {
        let runs = self.tester.read(cx).is_running(cx);
        let can_test = !self.session.read(cx).now().live.operating;
        let has_group = self.matrix().is_some_and(|matrix| matrix.group.is_some());
        let squares = self.preview.read(cx).squares;
        [
            tool("save-as-sequence", QlcIcon::Sequence, tr!("Save as sequence"), has_group)
                .on_click(cx.listener(|this, _, _, cx| this.save_as_sequence(cx))),
            switch("squares", QlcIcon::Square, tr!("Squares in the preview"), true, squares, cx)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.preview.update(cx, |preview, cx| {
                        preview.squares = !preview.squares;
                        cx.notify();
                    });
                    cx.notify();
                })),
            test_switch(can_test, runs, cx).on_click(cx.listener(move |this, _, _, cx| {
                this.tester.update(cx, |tester, cx| match runs {
                    true => tester.stop(cx),
                    false => tester.start(cx),
                });
            })),
        ]
    }

    fn tools(&self, cx: &mut Context<Self>) -> impl IntoElement {
        toolbar(cx)
            .child(
                switch("speeds", QlcIcon::Speed, tr!("Speed dial"), true, self.shows_speeds, cx)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.shows_speeds = !this.shows_speeds;
                        cx.notify();
                    })),
            )
            .children(self.preview_tools(cx))
            .child(self.group_field(cx).flex_1().min_w_0().ml_2())
    }

    fn group_field(&self, cx: &App) -> Div {
        let field = Select::new(&self.group).accessibility_label(tr!("Fixture group"));
        h_flex()
            .gap_1()
            .child(label(tr!("Fixture group"), cx))
            .child(div().id("fixture-group").test_support().flex_1().min_w_0().child(field))
    }

    /// The colours that the pattern uses. All but the first can be taken away.
    fn colour_fields(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let is_mask = self.function.as_ref().is_some_and(|function| function.blend == Blend::Mask);
        let matrix = self.matrix();
        let field = |(index, picker): (usize, &Entity<ColorPickerState>)| {
            let name = tr!("Color {number}", number = index + 1);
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
                                .placeholder(tr!("None"))
                                .featured_colors(LAMPS.map(|lamp| rgb(lamp).into()).to_vec())
                                .accessibility_label(name)
                                .into_any_element(),
                        },
                    ),
                )
                .children(self.central_tool(index, cx))
                .when(index > 0, |line| {
                    line.child(
                        tool(RESETS[index - 1], QlcIcon::Close, tr!("Reset color"), is_set)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.change(tr!("Reset a color"), cx, |_, matrix| {
                                    set_colour(matrix, index, None);
                                });
                            })),
                    )
                })
        };
        v_flex().gap_2().children(self.colours.iter().enumerate().take(self.accepted()).map(field))
    }

    /// Lets a colour of the pattern follow a central one.
    fn central_tool(
        &self,
        index: usize,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let (function, show) = (self.function.as_ref()?, self.session.read(cx).now().show.clone());
        let matrix = matrix_of(function)?;
        if !function.paints() || !offers_central_colours(&show, cx) {
            return None;
        }
        let place = index as u8;
        let now = matrix.followed.get(&place).copied();
        let central = now.and_then(|id| show.central_colours.get(&id));
        let name = match central {
            Some(colour) => tr!("Follows {name}", name = colour.name),
            None => tr!("Follow a central color").to_owned(),
        };
        let this = cx.entity();
        let button = match central {
            Some(colour) => Button::new(FOLLOWS[index])
                .child(div().flex_1().min_w_0().truncate().child(colour.name.clone()))
                .dropdown_caret(true)
                .flex_1()
                .min_w_0(),
            None => tool(FOLLOWS[index], QlcIcon::CentralColours, "", true),
        };
        Some(button.accessibility_label(name.clone()).tooltip(name).dropdown_menu(
            move |menu, _, cx| {
                let new = {
                    let this = this.clone();
                    new_item(move |cx| this.update(cx, |this, cx| this.follow_new(place, cx)))
                };
                let take = {
                    let this = this.clone();
                    move |colour, cx: &mut App| {
                        this.update(cx, |this, cx| this.follow_central(place, colour, cx));
                    }
                };
                colour_menu(menu, &this.read(cx).session, Some(now), new, take, cx)
            },
        ))
    }

    fn follow_central(
        &mut self,
        place: u8,
        colour: Option<CentralColourId>,
        cx: &mut Context<Self>,
    ) {
        self.finish_typing(cx);
        let show = self.session.read(cx).ahead();
        self.change(tr!("Change the colors"), cx, |_, matrix| match colour {
            Some(colour) => matrix.follow(&show, place, colour),
            None => _ = matrix.followed.remove(&place),
        });
    }

    /// Makes a central colour of the one in this place, which then follows it.
    fn follow_new(&mut self, place: u8, cx: &mut Context<Self>) {
        self.finish_typing(cx);
        let Some(matrix) = self.matrix() else { return };
        let rgb = colour(matrix, usize::from(place)).unwrap_or(0xff_ffff);
        let mut show = (*self.session.read(cx).ahead()).clone();
        let id = show.next_central_colour_id();
        let colour = CentralColour { name: first_name(id), rgb, ..CentralColour::default() };
        let add = Command::PutCentralColour(id, colour);
        if show.apply(std::slice::from_ref(&add)).is_err() {
            return;
        }
        self.edit_after(vec![add], tr!("Change the colors"), cx, |function| {
            if let FunctionKind::Matrix(matrix) = &mut function.kind {
                matrix.follow(&show, place, id);
            }
        });
    }

    fn options(&self, cx: &mut Context<Self>) -> Div {
        let drives = Select::new(&self.drives).accessibility_label(tr!("Control mode"));
        let blend = Select::new(&self.blend).accessibility_label(tr!("Blend mode"));
        let has_colours = self.accepted() > 0;
        let pattern = group(tr!("Pattern"))
            .when(!self.has_inspector, |group| {
                let field = Select::new(&self.pattern).accessibility_label(tr!("Pattern"));
                let field = field.menu_max_h(PATTERNS);
                group.child(div().id("pattern").test_support().child(field))
            })
            .child(line(tr!("Control mode").into(), drives, cx))
            .when(has_colours, |group| group.child(line(tr!("Blend mode").into(), blend, cx)));
        let settings: Vec<_> = (self.settings.iter())
            .map(|setting| {
                let name = SharedString::from(setting.property.label.clone());
                line(name.clone(), setting.element(), cx)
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
            .when(!settings.is_empty(), |all| {
                all.child(group(tr!("Properties")).children(settings))
            })
    }

    fn change_order(&mut self, order: RunOrder, cx: &mut Context<Self>) {
        self.change(tr!("Change the run order"), cx, |_, matrix| matrix.order = order);
    }

    fn change_direction(&mut self, backward: bool, cx: &mut Context<Self>) {
        self.change(tr!("Change the direction"), cx, |_, matrix| matrix.backward = backward);
    }

    fn order(&self, cx: &mut Context<Self>) -> Div {
        run_order(
            self.matrix().map(|matrix| (matrix.order, matrix.backward)),
            cx,
            Self::change_order,
            Self::change_direction,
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

const FOLLOWS: [&str; MOST_COLOURS] =
    ["follow-color-1", "follow-color-2", "follow-color-3", "follow-color-4", "follow-color-5"];
const RESETS: [&str; MOST_COLOURS - 1] =
    ["reset-color-2", "reset-color-3", "reset-color-4", "reset-color-5"];

fn matrix_of(function: &Function) -> Option<&Matrix> {
    if let FunctionKind::Matrix(matrix) = &function.kind { Some(matrix) } else { None }
}

/// A field with its name in front.
fn line(name: SharedString, field: impl IntoElement, cx: &App) -> Div {
    h_flex()
        .gap_2()
        .child(label(name.clone(), cx).w(relative(0.45)))
        .child(div().id(name).test_support().flex_1().min_w_0().child(field))
}

impl Render for MatrixEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let group = self.matrix().and_then(|matrix| matrix.group);
        let dark = |why: &'static str| {
            let dark = h_flex().size_full().justify_center().bg(black()).text_color(white());
            dark.child(why).into_any_element()
        };
        let stage = match group {
            None => dark(tr!("No fixture group to control")),
            Some(_) => self.preview.clone().into_any_element(),
        };
        let stage = div()
            .id("matrix-preview")
            .test_support()
            .min_h_0()
            .rounded(cx.theme().radius)
            .overflow_hidden()
            .child(stage);
        if self.has_inspector {
            return self.modern(stage, cx);
        }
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
    use crate::functions::edits::matrix;
    use crate::session::{Session, Status};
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
    fn the_edit_of_a_function_without_a_name_says_which_one_it_was(cx: &mut TestAppContext) {
        let (screen, _) = open("matrix-unnamed", cx);
        let scene = FunctionId(23);
        screen.session.update(cx, |session, cx| {
            let old = session.now().show.functions[&scene].clone();
            let scene_kind = old.kind.clone();
            let (_, matrix) = matrix(None, PatternRef::Plain);
            let unnamed = |kind| Function { name: String::new(), kind, ..old.clone() };
            let commands = vec![
                Command::PutFunction(COLUMNS, unnamed(matrix)),
                Command::PutFunction(scene, unnamed(scene_kind)),
            ];
            session.edit("Add".into(), commands, cx);
        });
        let is_last =
            |session: &Session, label: &str| session.now().history.undo.as_deref() == Some(label);
        screen.wait(cx, |session| is_last(session, "Add"));
        screen.click(("function", COLUMNS.0 as usize), cx);
        screen.click("Ping Pong", cx);
        screen.wait(cx, |session| is_last(session, "Change the run order of RGB Matrix 900"));
        screen.click(("function", scene.0 as usize), cx);
        screen.click("value-0-0", cx);
        screen.write("77", cx);
        screen.press(&["enter"], cx);
        screen.wait(cx, |session| is_last(session, "Change values in Scene 23"));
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
            followed: Default::default(),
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

        // The modern look has them all in sight, after four that are no scripts.
        screen.show_modern(cx);
        screen.click(("pattern-of", 5_usize), cx);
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
