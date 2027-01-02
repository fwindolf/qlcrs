//! The window that makes and changes types of fixtures, as the fixture definition editor of QLC+.

mod aliases;
mod capabilities;
mod channels;
mod draft;
mod fields;
mod heads;
mod mode_channels;
mod modes;
mod offer;
mod physical;
mod wizard;

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::{DialogAction, DialogButtonProps, DialogClose, DialogFooter};
use gpui_kit::component::input::{self as kit_input, InputState};
use gpui_kit::component::select::Select;
use gpui_kit::component::tab::TabBar;
use gpui_kit::component::{Disableable as _, IconName, WindowExt as _, h_flex, v_flex};
use gpui_kit::*;
use qlcrs_api::{Answer, Request};
use qlcrs_core::{DefKey, DefProblem, FIXTURE_KINDS, FixtureDef};
use qlcrs_language::{text, tr, translate};

use self::aliases::AliasPage;
use self::channels::ChannelPage;
pub use self::draft::Start;
use self::draft::{Draft, Went, edit, go, type_in};
use self::fields::{input, line, put, start, text};
use self::modes::ModePage;
use self::offer::offer;
use self::physical::{Changed, PhysicalForm};
use crate::app::{Redo, Undo};
use crate::main_key;
use crate::session::Session;
use crate::shared::channel_mark::name_of_kind;
use crate::shared::choice::{Choice, Choices, choices, show};
use crate::shared::dialog::choose;
use crate::theme::colours;

/// Those of the main window do not work in dialogs.
const CONTEXT: &str = "FixtureDefinition";

pub fn bindings() -> [KeyBinding; 2] {
    [
        KeyBinding::new(main_key!("z"), Undo, Some(CONTEXT)),
        KeyBinding::new(main_key!("shift-z"), Redo, Some(CONTEXT)),
    ]
}

/// In rems.
const WIDTH: f32 = 61.0;
const PAGE: f32 = 32.0;
const HEAD_AND_FOOT: f32 = 17.0;

const TABS: [&str; 5] =
    [text!("General"), text!("Physical"), text!("Channels"), text!("Modes"), text!("Aliases")];
const GENERAL: usize = 0;
const PHYSICAL: usize = 1;
const CHANNELS: usize = 2;
const MODES: usize = 3;
const ALIASES: usize = 4;

type Then = Rc<dyn Fn(Arc<FixtureDef>, &mut Window, &mut App)>;

struct DefinitionEditor {
    session: Entity<Session>,
    draft: Entity<Draft>,
    tab: usize,
    /// So that the keys for undo arrive here, wherever the user clicked.
    focus: FocusHandle,
    manufacturer: Entity<InputState>,
    model: Entity<InputState>,
    kind: Entity<Choices<String>>,
    author: Entity<InputState>,
    physical: Entity<PhysicalForm>,
    channels: Entity<ChannelPage>,
    modes: Entity<ModePage>,
    aliases: Entity<AliasPage>,
    /// Somebody wanted to save it. Only then it says what is missing.
    was_tried: bool,
    is_saving: bool,
    then: Then,
    _heard: Vec<Subscription>,
    _saves: Task<()>,
}

impl DefinitionEditor {
    fn new(
        session: Entity<Session>,
        draft: Draft,
        then: Then,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let def = draft.def().clone();
        let draft = cx.new(|_| draft);
        let mut field = |id, value: &str, set: fn(&mut FixtureDef, String)| {
            text(value, window, cx, move |this: &mut Self, text, cx| {
                type_in(&this.draft, (id, None, None), cx, |def| set(def, text));
            })
        };
        let (manufacturer, on_manufacturer) =
            field("manufacturer", &def.manufacturer, |def, text| def.manufacturer = text);
        let (model, on_model) = field("model", &def.model, |def, text| def.model = text);
        let (author, on_author) = field("author", &def.author, |def, text| def.author = text);
        let mut kinds: Vec<_> = FIXTURE_KINDS.map(str::to_owned).into();
        // A file can have one that QLC+ does not offer.
        if !kinds.contains(&def.kind) {
            kinds.push(def.kind.clone());
        }
        let kinds =
            kinds.into_iter().map(|it| Choice { title: name_of_kind(&it).into(), value: it });
        let (kind, on_kind) =
            choices(kinds.collect(), window, cx, |this: &mut Self, kind: String, _, cx| {
                edit(&this.draft, cx, |def| def.kind = kind);
            });
        show(&kind, &def.kind, window, cx);
        let physical = cx.new(|cx| PhysicalForm::new(def.physical, window, cx));
        let on_physical = cx.subscribe(&physical, |this, _, change: &Changed, cx| {
            let set = |def: &mut FixtureDef| def.physical = change.now.clone();
            match change.field {
                Some(field) => type_in(&this.draft, (field, None, None), cx, set),
                None => edit(&this.draft, cx, set),
            }
        });
        let on_went = cx.subscribe_in(&draft, window, |this, _, Went(before), window, cx| {
            this.follow(before, window, cx);
        });
        let on_draft = cx.observe(&draft, |_, _, cx| cx.notify());
        Self {
            channels: cx.new(|cx| ChannelPage::new(session.clone(), draft.clone(), window, cx)),
            modes: cx.new(|cx| ModePage::new(draft.clone(), window, cx)),
            aliases: cx.new(|cx| AliasPage::new(draft.clone(), cx)),
            session,
            draft,
            tab: GENERAL,
            focus: cx.focus_handle(),
            manufacturer,
            model,
            kind,
            author,
            physical,
            was_tried: false,
            is_saving: false,
            then,
            _heard: vec![
                on_manufacturer,
                on_model,
                on_author,
                on_kind,
                on_physical,
                on_draft,
                on_went,
            ],
            _saves: Task::ready(()),
        }
    }

    /// Shows what a step back or forward has changed.
    fn follow(&mut self, before: &FixtureDef, window: &mut Window, cx: &mut Context<Self>) {
        let def = self.draft.read(cx).def().clone();
        put(&self.manufacturer, &def.manufacturer, window, cx);
        put(&self.model, &def.model, window, cx);
        put(&self.author, &def.author, window, cx);
        show(&self.kind, &def.kind, window, cx);
        self.tab = if before.channels != def.channels {
            // That page shows a part of the channels.
            if self.tab == ALIASES { ALIASES } else { CHANNELS }
        } else if before.modes != def.modes {
            MODES
        } else if before.physical != def.physical {
            PHYSICAL
        } else {
            GENERAL
        };
        self.physical.update(cx, |form, cx| form.show(def.physical, window, cx));
        cx.notify();
    }

    /// Goes to the field that is missing, as in QLC+.
    fn go_to_problem(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.was_tried = true;
        let field = match self.draft.read(cx).def().problems().first() {
            Some(DefProblem::NoManufacturer) => Some(self.manufacturer.clone()),
            Some(DefProblem::NoModel) => Some(self.model.clone()),
            _ => None,
        };
        if let Some(field) = field {
            self.tab = GENERAL;
            start(&field, window, cx);
        }
        cx.notify();
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let draft = self.draft.read(cx);
        if self.is_saving {
            return;
        }
        if draft.problem().is_some() {
            return self.go_to_problem(window, cx);
        }
        let definition = Arc::new(draft.def().clone().trimmed());
        let replaces = draft.replaces().cloned();
        if draft.is_saved() {
            window.close_dialog(cx);
            return;
        }
        self.is_saving = true;
        let request = Request::SaveDefinition { definition: definition.clone(), replaces };
        let answer = self.session.update(cx, |session, cx| session.question(request, cx));
        self._saves = cx.spawn_in(window, async move |this, cx| {
            let is_saved = matches!(answer.await, Ok(Answer::Done));
            _ = this.update_in(cx, |this, window, cx| {
                this.is_saving = false;
                // Otherwise the user was told why.
                if is_saved {
                    window.close_dialog(cx);
                    (this.then.clone())(definition, window, cx);
                }
                cx.notify();
            });
        });
        cx.notify();
    }

    /// Gives whether the window can close at once.
    fn may_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.is_saving {
            return false;
        }
        if !self.draft.read(cx).is_changed() {
            return true;
        }
        const ANSWERS: &[&str] = &[text!("Save"), text!("Don't save"), text!("Cancel")];
        let question = tr!("The fixture definition has unsaved changes");
        let answer = choose(question, None, (ANSWERS, 2), window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await;
            _ = this.update_in(cx, |this, window, cx| match answer {
                Ok(0) => this.save(window, cx),
                Ok(1) => window.close_dialog(cx),
                _ => {}
            });
        })
        .detach();
        false
    }

    /// Writes it into a file for somebody else.
    fn export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let draft = self.draft.read(cx);
        if draft.def().problems().is_empty() {
            let definition = Arc::new(draft.def().clone().trimmed());
            let name = format!("{}-{}.qxf", definition.manufacturer, definition.model);
            let name = name.replace([' ', '/', '\\', ':'], "-");
            let chosen = cx.prompt_for_new_path(&PathBuf::new(), Some(&name));
            let session = self.session.clone();
            cx.spawn(async move |_, cx| {
                if let Ok(Ok(Some(path))) = chosen.await {
                    let request = Request::WriteDefinition { path, definition };
                    session.update(cx, |session, cx| session.ask(request, cx));
                }
            })
            .detach();
        } else {
            self.go_to_problem(window, cx);
        }
    }

    fn go(&mut self, forward: bool, cx: &mut Context<Self>) {
        cx.stop_propagation();
        go(&self.draft, forward, cx);
    }

    fn general(&self, cx: &App) -> Div {
        let kind = Select::new(&self.kind).id("def-type").accessibility_label(tr!("Type"));
        v_flex()
            .max_w(rems(36.0))
            .gap_2()
            .child(line(
                tr!("Manufacturer"),
                input("def-manufacturer", tr!("Manufacturer"), &self.manufacturer),
                cx,
            ))
            .child(line(tr!("Model"), input("def-model", tr!("Model"), &self.model), cx))
            .child(line(tr!("Type"), kind, cx))
            .child(line(tr!("Author"), input("def-author", tr!("Author"), &self.author), cx))
    }
}

impl Render for DefinitionEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = colours(cx);
        let tabs = TabBar::new("def-tabs")
            .segmented()
            .selected_index(self.tab)
            .children(TABS.map(translate))
            .on_click(cx.listener(|this, open: &usize, _, cx| {
                this.tab = *open;
                cx.notify();
            }));
        let rem = window.rem_size();
        let room = window.viewport_size().height - rems(HEAD_AND_FOOT).to_pixels(rem);
        let height = room.min(rems(PAGE).to_pixels(rem)).max(rems(10.0).to_pixels(rem));
        // At its edges it cuts off what is outside, so focus rings need some room.
        let page = div().id("def-page").h(height).mx_neg_1().px_1();
        let page = match self.tab {
            GENERAL => page.overflow_y_scroll().child(self.general(cx)),
            PHYSICAL => page.overflow_y_scroll().child(self.physical.clone()),
            CHANNELS => page.child(self.channels.clone()),
            MODES => page.child(self.modes.clone()),
            _ => page.child(self.aliases.clone()),
        };
        let draft = self.draft.read(cx);
        let note = match draft.problem() {
            Some(problem) if self.was_tried || draft.is_taken() => Some((problem, look.danger_ink)),
            None if draft.hides_another() => {
                let name = draft.def().title();
                Some((tr!("Save replaces another {name} in the library.", name), look.ink_muted))
            }
            _ => None,
        };
        // Always there, so that nothing moves.
        let note = div().h_5().text_sm().children(note.map(|(text, colour)| {
            div().id("def-note").test_support().truncate().text_color(colour).child(text)
        }));
        let back = |id: &'static str, icon, name: &'static str, enabled: bool, forward| {
            let button = Button::new(id).ghost().icon(icon).tooltip(name).accessibility_label(name);
            button.disabled(!enabled).on_click(cx.listener(move |this, _, window, cx| {
                // The button may be off after this, and would keep the keyboard.
                this.focus.focus(window, cx);
                go(&this.draft, forward, cx);
            }))
        };
        let steps = h_flex()
            .gap_1()
            .child(back("undo-definition", IconName::Undo2, tr!("Undo"), draft.can_undo(), false))
            .child(back("redo-definition", IconName::Redo2, tr!("Redo"), draft.can_redo(), true));
        // Before the fields hear them, which only know their own text.
        v_flex()
            .track_focus(&self.focus)
            .key_context(CONTEXT)
            .capture_action(cx.listener(|this, _: &Undo, _, cx| this.go(false, cx)))
            .capture_action(cx.listener(|this, _: &Redo, _, cx| this.go(true, cx)))
            .capture_action(cx.listener(|this, _: &kit_input::Undo, _, cx| this.go(false, cx)))
            .capture_action(cx.listener(|this, _: &kit_input::Redo, _, cx| this.go(true, cx)))
            .gap_3()
            .child(h_flex().justify_between().child(tabs).child(steps))
            .child(page)
            .child(note)
    }
}

/// Opens the window. `known` are the types that exist. `then` gets the definition after it was saved.
pub fn edit_definition(
    session: Entity<Session>,
    begin: Start,
    known: BTreeSet<DefKey>,
    window: &mut Window,
    cx: &mut App,
    then: impl Fn(Arc<FixtureDef>, &mut Window, &mut App) + 'static,
) {
    let draft = Draft::new(begin, known);
    let editor = cx.new(|cx| DefinitionEditor::new(session, draft, Rc::new(then), window, cx));
    let first = editor.read(cx).manufacturer.clone();
    window.open_dialog(cx, move |dialog, window, cx| {
        let (exports, offers) = (editor.clone(), editor.clone());
        let (saves, closes) = (editor.clone(), editor.clone());
        let is_saving = editor.read(cx).is_saving;
        let name = editor.read(cx).draft.read(cx).def().title();
        let title = match name.trim() {
            "" => tr!("Fixture definition editor").into(),
            name => SharedString::from(tr!("Fixture definition editor: {name}", name)),
        };
        let footer = DialogFooter::new()
            .child(Button::new("export-definition").label(tr!("Export…")).on_click(
                move |_, window, cx| exports.update(cx, |editor, cx| editor.export(window, cx)),
            ))
            .child(Button::new("offer-definition").label(tr!("Offer to QLC+…")).on_click(
                move |_, window, cx| {
                    let editor = offers.read(cx);
                    let def = editor.draft.read(cx).def().clone().trimmed();
                    offer(editor.session.clone(), def, window, cx);
                },
            ))
            .child(div().flex_1())
            .child(div().child(DialogClose::new().trigger(|button| button.label(tr!("Cancel")))))
            .child(div().child(DialogAction::new().child(
                Button::new("save-definition").primary().label(tr!("Save")).disabled(is_saving),
            )));
        let buttons = DialogButtonProps::default()
            .on_ok(move |_, window, cx| {
                saves.update(cx, |editor, cx| editor.save(window, cx));
                // It closes when it is saved.
                false
            })
            .on_cancel(move |_, window, cx| {
                closes.update(cx, |editor, cx| editor.may_close(window, cx))
            });
        dialog
            .bg(colours(cx).surface)
            .w(rems(WIDTH).to_pixels(window.rem_size()))
            .overlay_closable(false)
            .title(title)
            .child(editor.clone())
            .button_props(buttons)
            .footer(footer)
    });
    start(&first, window, cx);
}
