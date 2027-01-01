//! The editor of a script: its text, and a menu that writes commands into it.

mod commands;

use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{
    Copy, Cut, Editor, EditorState, Input, InputEvent, InputState, Paste, Redo, Undo,
};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::v_flex;
use gpui_kit::*;
use qlcrs_core::{Command, FunctionId, FunctionKind, Script, ScriptLanguage};

use self::commands::Change;

use super::form::{label, problem};
use super::player::problems_of;
use super::tester::Tester;
use crate::fixtures::pick_channels;
use crate::icons::QlcIcon;
use crate::session::Session;
use crate::shared::dialog::{ask, tell};
use crate::shared::duration;
use crate::shared::file::pick_file;
use crate::shared::form::{Form, number};
use crate::shared::function_picker::{Pick, pick_functions};
use crate::shared::function_tree::name_of;
use crate::shared::name_field::{NameField, Named};
use crate::shared::parts::{divider, form_line, test_switch, tool, toolbar};
use crate::theme::colours;

/// What is typed becomes an edit once the hand rests this long.
const REST: Duration = Duration::from_millis(500);
const DIALOG: Rems = rems(26.0);

/// The commands of the menu, in the order of QLC+.
#[derive(Clone, Copy, PartialEq)]
enum Add {
    Start,
    Stop,
    Blackout,
    Fixture,
    System,
    Wait,
    Comment,
    Random,
    Path,
}

impl Add {
    const ALL: [&'static [Self]; 3] = [
        &[Self::Start, Self::Stop, Self::Blackout, Self::Fixture, Self::System],
        &[Self::Wait],
        &[Self::Comment, Self::Random, Self::Path],
    ];

    fn look(self) -> (QlcIcon, &'static str) {
        match self {
            Self::Start => (QlcIcon::Function, "Start function…"),
            Self::Stop => (QlcIcon::Close, "Stop function…"),
            Self::Blackout => (QlcIcon::Blackout, "Blackout…"),
            Self::Fixture => (QlcIcon::Efx, "Set fixture…"),
            Self::System => (QlcIcon::Play, "System command…"),
            Self::Wait => (QlcIcon::Speed, "Wait…"),
            Self::Comment => (QlcIcon::Label, "Comment…"),
            Self::Random => (QlcIcon::Other, "Random number…"),
            Self::Path => (QlcIcon::Open, "File path…"),
        }
    }
}

pub struct ScriptEditor {
    session: Entity<Session>,
    id: FunctionId,
    pub name: Entity<NameField>,
    tester: Entity<Tester>,
    text: Entity<EditorState>,
    /// What stands in the field unless somebody types.
    shown: String,
    /// The script that `shown` is. Empty lines at its end are not part of it.
    script: Script,
    /// Makes an edit of what was typed.
    resting: Option<Task<()>>,
}

impl ScriptEditor {
    pub fn new(
        session: Entity<Session>,
        id: FunctionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = cx.new(|cx| {
            NameField::new(session.clone(), Named::Function(id), "Script name", window, cx)
        });
        let tester = cx.new(|cx| Tester::new(session.clone(), id, cx));
        let text = cx.new(|cx| {
            EditorState::new(window, cx)
                .line_number(true)
                .folding(false)
                .auto_close(false)
                .searchable(false)
                // As in QLC+, Tab writes a tab.
                .indent_with_tab(false)
        });
        cx.observe_in(&session, window, |this, _, window, cx| this.follow(window, cx)).detach();
        cx.subscribe(&text, |this, _, event, cx| match event {
            InputEvent::Change => this.rest(cx),
            InputEvent::Blur => this.take(cx),
            _ => {}
        })
        .detach();
        cx.observe(&text, |_, _, cx| cx.notify()).detach();
        let (shown, script) = Default::default();
        let mut this = Self { session, id, name, tester, text, shown, script, resting: None };
        this.follow(window, cx);
        // As in QLC+, the first command does not go before all others.
        this.text.update(cx, |text, cx| {
            let end = text.value().len();
            text.set_selected_range(end..end, cx);
        });
        this
    }

    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        let Some(script) = self.session.read(cx).draft(self.id).and_then(script_of) else { return };
        let is_typing = self.text.read(cx).value() != self.shown;
        if is_typing || *script == self.script {
            return;
        }
        (self.script, self.shown) = (script.clone(), script.text().to_owned());
        let shown = self.shown.clone();
        self.text.update(cx, |text, cx| {
            let cursor = text.cursor().min(shown.len());
            text.set_value(shown, window, cx);
            text.set_selected_range(cursor..cursor, cx);
        });
    }

    fn language(&self) -> ScriptLanguage {
        self.script.language()
    }

    fn rest(&mut self, cx: &mut Context<Self>) {
        self.resting = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(REST).await;
            // The editor may be closed by now.
            _ = this.update(cx, |this, cx| this.take(cx));
        }));
    }

    fn take(&mut self, cx: &mut Context<Self>) {
        self.resting = None;
        let typed = self.text.read(cx).value().to_string();
        if typed == self.shown {
            return;
        }
        let script = Script::of(self.language(), &typed);
        (self.script, self.shown) = (script.clone(), typed);
        let Some(old) = self.session.read(cx).draft(self.id) else { return };
        if script_of(old).is_none_or(|old| *old == script) {
            return;
        }
        let label = format!("Change the script of {}", name_of(self.id, old));
        let mut new = old.clone();
        new.kind = FunctionKind::Script(script);
        let command = Command::PutFunction(self.id, new);
        self.session.update(cx, |session, cx| session.edit(label, vec![command], cx));
    }

    pub fn finish_typing(&mut self, cx: &mut Context<Self>) {
        self.take(cx);
        self.name.update(cx, |name, cx| name.finish(cx));
    }

    /// Writes whole lines before the line of the cursor, as QLC+ does.
    fn insert_lines(&mut self, lines: String, window: &mut Window, cx: &mut Context<Self>) {
        self.text.update(cx, |text, cx| {
            let start = text.value()[..text.cursor()].rfind('\n').map_or(0, |end| end + 1);
            text.set_selected_range(start..start, cx);
        });
        self.insert(lines, window, cx);
    }

    fn insert(&mut self, words: String, window: &mut Window, cx: &mut Context<Self>) {
        self.text.update(cx, |text, cx| {
            text.insert(words, window, cx);
            text.focus(window, cx);
        });
        self.take(cx);
    }

    fn add(&mut self, add: Add, window: &mut Window, cx: &mut Context<Self>) {
        match add {
            Add::Start => self.ask_for_functions(Change::Start, "Start function", window, cx),
            Add::Stop => self.ask_for_functions(Change::Stop, "Stop function", window, cx),
            Add::Blackout => self.ask_for_blackout(window, cx),
            Add::Fixture => self.ask_for_channels(window, cx),
            Add::System => self.ask_for_program(window, cx),
            Add::Wait => self.ask_for_time(window, cx),
            Add::Comment => self.ask_for_comment(window, cx),
            Add::Random => self.ask_for_random(window, cx),
            Add::Path => {
                pick_file("Select file", window, cx, |this: &mut Self, path, window, cx| {
                    this.insert(
                        commands::path(this.language(), &path.to_string_lossy()),
                        window,
                        cx,
                    );
                })
            }
        }
    }

    fn ask_for_functions(
        &self,
        change: Change,
        title: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pick = Pick {
            session: self.session.clone(),
            title: title.into(),
            several: true,
            fits: |_| true,
            without: [self.id].into(),
            extra: None,
        };
        let this = cx.weak_entity();
        pick_functions(pick, window, cx, move |functions, window, cx| {
            _ = this.update(cx, |this, cx| {
                let show = this.session.read(cx).now().show.clone();
                let lines = commands::with_functions(this.language(), change, &functions, &show);
                this.insert_lines(lines, window, cx);
            });
        });
    }

    fn ask_for_channels(&self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        pick_channels(
            self.session.clone(),
            "Set fixture",
            window,
            cx,
            move |channels, window, cx| {
                _ = this.update(cx, |this, cx| {
                    let show = this.session.read(cx).now().show.clone();
                    this.insert_lines(
                        commands::set_fixtures(this.language(), &channels, &show),
                        window,
                        cx,
                    );
                });
            },
        );
    }

    /// A small window with fields. `take` writes the command, or gives `false` if the fields are wrong.
    fn ask(
        &self,
        title: &'static str,
        form: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
        take: impl Fn(&mut Self, &mut Window, &mut Context<Self>) -> bool + 'static,
    ) {
        let this = cx.weak_entity();
        let form = cx.new(|_| Form::new(form));
        let width = DIALOG.to_pixels(window.rem_size());
        ask(title, form, "OK", width, window, cx, move |window, cx| {
            // There is nothing to write into without the editor.
            this.update(cx, |this, cx| take(this, window, cx)).unwrap_or(true)
        });
    }

    fn ask_for_blackout(&self, window: &mut Window, cx: &mut Context<Self>) {
        let on = Rc::new(Cell::new(true));
        let chosen = on.clone();
        // Enter confirms, and would change the tick if that had the focus.
        let focus = cx.focus_handle();
        let first = focus.clone();
        let form = move |_: &mut Window, _: &mut App| {
            let set = on.clone();
            let tick = Checkbox::new("blackout-state")
                .label("Blackout state")
                .checked(on.get())
                .on_change(move |on, window, _| {
                    set.set(*on);
                    window.refresh();
                });
            div().track_focus(&focus).child(tick).into_any_element()
        };
        self.ask("Blackout", form, window, cx, move |this, window, cx| {
            this.insert_lines(commands::blackout(this.language(), chosen.get()), window, cx);
            true
        });
        window.defer(cx, move |window, cx| first.focus(window, cx));
    }

    fn ask_for_time(&self, window: &mut Window, cx: &mut Context<Self>) {
        let field = text_field("1s", window, cx);
        let typed = field.clone();
        let is_wrong = Rc::new(Cell::new(false));
        let (wrong, line) = (is_wrong.clone(), form_of_field("Time", field));
        let form = move |window: &mut Window, cx: &mut App| {
            let hint = wrong.get().then(|| {
                let hint = div().id("no-time").test_support().text_sm();
                hint.text_color(colours(cx).danger_ink)
                    .child("This is no time. Write it like 1s500ms.")
            });
            v_flex().gap_2().child(line(window, cx)).children(hint).into_any_element()
        };
        self.ask("Wait", form, window, cx, move |this, window, cx| {
            let time = duration::read(&typed.read(cx).value());
            let Some(time) = time else {
                is_wrong.set(true);
                window.refresh();
                return false;
            };
            this.insert_lines(commands::wait(this.language(), time), window, cx);
            true
        });
    }

    fn ask_for_comment(&self, window: &mut Window, cx: &mut Context<Self>) {
        let field = text_field("", window, cx);
        let typed = field.clone();
        let form = form_of_field("Comment", field);
        self.ask("Add comment", form, window, cx, move |this, window, cx| {
            let comment = typed.read(cx).value();
            this.insert(format!("// {comment}"), window, cx);
            true
        });
    }

    fn ask_for_random(&self, window: &mut Window, cx: &mut Context<Self>) {
        let least = number("Minimum value", 0, 0..=999, window, cx);
        let most = number("Maximum value", 255, 0..=999, window, cx);
        let (from, to) = (least.clone(), most.clone());
        let form = move |_: &mut Window, _: &mut App| {
            v_flex().gap_2().child(least.clone()).child(most.clone()).into_any_element()
        };
        let first = from.clone();
        self.ask("Random number", form, window, cx, move |this, window, cx| {
            let (from, to) = (from.read(cx).value(cx), to.read(cx).value(cx));
            this.insert(commands::random(this.language(), from, to), window, cx);
            true
        });
        first.update(cx, |field, cx| field.focus(window, cx));
    }

    fn ask_for_program(&self, window: &mut Window, cx: &mut Context<Self>) {
        pick_file("Open executable file", window, cx, |this: &mut Self, path, window, cx| {
            if !is_program(&path) {
                let text = format!("{} is not a program that can be started.", path.display());
                return tell("Invalid executable", vec![text], window, cx);
            }
            let field = text_field("", window, cx);
            let typed = field.clone();
            let form = form_of_field("Arguments", field);
            this.ask("System command", form, window, cx, move |this, window, cx| {
                let arguments = typed.read(cx).value();
                let line = commands::system(this.language(), &path.to_string_lossy(), &arguments);
                this.insert_lines(line, window, cx);
                true
            });
        });
    }

    fn check(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.take(cx);
        let text = self.text.read(cx).value().to_string();
        const TITLE: &str = "Script check results";
        match self.language() {
            ScriptLanguage::Commands => tell(TITLE, commands::check(&text), window, cx),
            ScriptLanguage::JavaScript => {
                let results =
                    cx.background_spawn(async move { commands::check_java_script(&text) });
                let told = cx.spawn_in(window, async move |_, cx| {
                    let results = results.await;
                    // The window may be closed by now.
                    _ = cx.update(|window, cx| tell(TITLE, results, window, cx));
                });
                told.detach();
            }
        }
    }

    fn test(&mut self, runs: bool, cx: &mut Context<Self>) {
        self.finish_typing(cx);
        self.tester.update(cx, |tester, cx| if runs { tester.stop(cx) } else { tester.start(cx) });
    }

    /// Does in the text what its shortcut does.
    fn act(&self, action: &dyn Action, window: &mut Window, cx: &mut Context<Self>) {
        self.text.update(cx, |text, cx| text.focus(window, cx));
        window.dispatch_action(action.boxed_clone(), cx);
    }

    fn tools(&self, cx: &mut Context<Self>) -> Div {
        let this = cx.weak_entity();
        let menu = move |mut menu: PopupMenu, _: &mut Window, _: &mut Context<PopupMenu>| {
            for (at, group) in Add::ALL.into_iter().enumerate() {
                if at > 0 {
                    menu = menu.separator();
                }
                for &add in group {
                    let (icon, name) = add.look();
                    let this = this.clone();
                    let item = PopupMenuItem::element(move |_, _| {
                        component::h_flex().gap_2().child(icon.image()).child(name)
                    });
                    menu = menu.item(item.on_click(move |_, window, cx| {
                        _ = this.update(cx, |this, cx| this.add(add, window, cx));
                    }));
                }
            }
            menu
        };
        let any = !self.text.read(cx).selected_range().is_empty();
        let edit = |id, icon, name, action: Box<dyn Action>, cx: &mut Context<Self>| {
            tool(id, icon, name, any || !matches!(id, "cut" | "copy"))
                .on_click(cx.listener(move |this, _, window, cx| this.act(&*action, window, cx)))
        };
        v_flex()
            .flex_shrink_0()
            .p_1()
            .gap_1()
            .border_l_1()
            .border_color(colours(cx).line)
            .bg(colours(cx).surface)
            .child(
                tool("add-command", QlcIcon::Add, "Add new command to cursor position", true)
                    .dropdown_menu(menu),
            )
            .child(edit(
                "cut",
                QlcIcon::Cut,
                "Cut selected text to clipboard",
                Cut.boxed_clone(),
                cx,
            ))
            .child(edit(
                "copy",
                QlcIcon::Copy,
                "Copy selected text to clipboard",
                Copy.boxed_clone(),
                cx,
            ))
            .child(edit(
                "paste",
                QlcIcon::Paste,
                "Paste text from clipboard at cursor",
                Paste.boxed_clone(),
                cx,
            ))
            .child(edit("undo-text", QlcIcon::Undo, "Undo typing", Undo.boxed_clone(), cx))
            .child(
                tool("check-script", QlcIcon::Check, "Check the syntax of this script", true)
                    .on_click(cx.listener(|this, _, window, cx| this.check(window, cx))),
            )
    }
}

fn script_of(function: &qlcrs_core::Function) -> Option<&Script> {
    if let FunctionKind::Script(script) = &function.kind { Some(script) } else { None }
}

fn text_field(text: &'static str, window: &mut Window, cx: &mut App) -> Entity<InputState> {
    let field = cx.new(|cx| InputState::new(window, cx).default_value(text));
    // The dialog takes the focus when it opens.
    let later = field.clone();
    window.defer(cx, move |window, cx| {
        later.update(cx, |field, cx| {
            field.focus(window, cx);
            field.select_all(window, cx);
        });
    });
    field
}

fn form_of_field(
    name: &'static str,
    field: Entity<InputState>,
) -> impl Fn(&mut Window, &mut App) -> AnyElement {
    move |_, cx| {
        let field = div().id("field").test_support().child(Input::new(&field).aria_label(name));
        form_line(name, field, cx).into_any_element()
    }
}

#[cfg(unix)]
fn is_program(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    path.metadata().is_ok_and(|it| it.is_file() && it.permissions().mode() & 0o111 != 0)
}

/// Any file, as in QLC+.
#[cfg(not(unix))]
fn is_program(path: &Path) -> bool {
    path.is_file()
}

impl Render for ScriptEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let runs = self.tester.read(cx).is_running(cx);
        let session = self.session.read(cx).now();
        let can_test = !session.live.operating;
        let is_java_script = self.language() == ScriptLanguage::JavaScript;
        let problems = problems_of(&session.devices, self.id);
        let problems: Vec<_> = problems.into_iter().map(|text| problem(text, cx)).collect();
        let text = Editor::new(&self.text).aria_label("Script").bordered(false).size_full();
        let text = div().id("script-text").test_support().flex_1().min_h_0().w_full().child(text);
        // The text passes them on once it has nothing to undo, and then they would be for all functions.
        let text = text.on_action(|_: &Undo, _, _| {}).on_action(|_: &Redo, _, _| {});
        v_flex()
            .size_full()
            .child(
                toolbar(cx)
                    .child(
                        test_switch(can_test, runs, cx)
                            .on_click(cx.listener(move |this, _, _, cx| this.test(runs, cx))),
                    )
                    .child(divider(cx))
                    .child(self.name.clone())
                    .children(is_java_script.then(|| label("JavaScript", cx))),
            )
            .child(
                component::h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    // Beside the buttons, which stay where they are when a mistake shows.
                    .child(v_flex().flex_1().min_w_0().h_full().children(problems).child(text))
                    .child(self.tools(cx)),
            )
    }
}
