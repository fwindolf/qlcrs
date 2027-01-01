//! The commands that build the console: as buttons, shortcuts and a menu, all as in QLC+ 4.

use gpui_kit::component::menu::PopupMenu;
use gpui_kit::*;
use qlcrs_core::{Border, Button, Style, Widget, WidgetId, WidgetKind};

use super::Console;
use super::edits::New;
use crate::icons::QlcIcon;
use crate::main_key;
use crate::session::Status;
use crate::shared::parts::{divider, tool, toolbar};
use crate::theme::sizes;

/// Where the shortcuts work: in the whole window, while it shows the console in design mode.
pub const CONTEXT: &str = "ConsoleEditor";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Do {
    Add(New),
    AddButtons,
    AddSliders,
    Cut,
    Copy,
    Paste,
    Delete,
    Rename,
    Properties,
    Settings,
    ToFront,
    ToBack,
    Background,
    Picture,
    NoBackground,
    TextColour,
    NoTextColour,
    Font,
    NoFont,
    Border(Border),
    Icon,
    NoIcon,
    /// By steps of the grid.
    Move(i32, i32),
    SelectAll,
    Cancel,
}

#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = console, no_json)]
pub struct Edit(pub Do);

pub fn bindings() -> Vec<KeyBinding> {
    let keys = [
        (main_key!("shift-b"), Do::Add(New::Button)),
        (main_key!("shift-m"), Do::AddButtons),
        // Elsewhere, this is "Save as". Here, it is the key that QLC+ has for a slider.
        (main_key!("shift-s"), Do::Add(New::Slider)),
        (main_key!("shift-i"), Do::AddSliders),
        (main_key!("shift-k"), Do::Add(New::Knob)),
        (main_key!("shift-d"), Do::Add(New::Dial)),
        (main_key!("shift-x"), Do::Add(New::Pad)),
        (main_key!("shift-c"), Do::Add(New::Cues)),
        (main_key!("shift-f"), Do::Add(New::Frame)),
        (main_key!("shift-o"), Do::Add(New::SoloFrame)),
        (main_key!("shift-l"), Do::Add(New::Label)),
        (main_key!("shift-t"), Do::Add(New::Clock)),
        (main_key!("shift-a"), Do::Add(New::Triggers)),
        (main_key!("x"), Do::Cut),
        (main_key!("c"), Do::Copy),
        (main_key!("v"), Do::Paste),
        ("delete", Do::Delete),
        ("f2", Do::Rename),
        ("shift-up", Do::ToFront),
        ("shift-down", Do::ToBack),
        ("shift-b", Do::Background),
        ("shift-i", Do::Picture),
        ("shift-alt-b", Do::NoBackground),
        ("shift-f", Do::TextColour),
        ("shift-alt-f", Do::NoTextColour),
        ("shift-o", Do::Font),
        ("shift-alt-o", Do::NoFont),
        ("left", Do::Move(-1, 0)),
        ("right", Do::Move(1, 0)),
        ("up", Do::Move(0, -1)),
        ("down", Do::Move(0, 1)),
        (main_key!("e"), Do::Properties),
        (main_key!("a"), Do::SelectAll),
        ("escape", Do::Cancel),
    ];
    keys.map(|(key, what)| KeyBinding::new(key, Edit(what), Some(CONTEXT))).into()
}

impl Console {
    fn can(&self, what: Do, cx: &App) -> bool {
        let session = self.session.read(cx);
        let any = !self.editing.selected.is_empty();
        self.is_designing()
            && session.status == Status::Connected
            && match what {
                Do::Add(_) | Do::AddButtons | Do::AddSliders | Do::Settings => true,
                Do::SelectAll | Do::Cancel => true,
                Do::Paste => !self.editing.copied.is_empty(),
                Do::Background | Do::Picture | Do::Font => !self.looked_at().is_empty(),
                Do::Properties => self.has_properties(cx),
                Do::NoBackground => {
                    self.has_look(cx, |style| style.background.is_some() || style.picture.is_some())
                }
                Do::NoTextColour => self.has_look(cx, |style| style.foreground.is_some()),
                Do::NoFont => self.has_look(cx, |style| style.font.is_some()),
                Do::Icon => self.has_button(cx, |_| true),
                Do::NoIcon => self.has_button(cx, |button| button.icon.is_some()),
                _ => any,
            }
    }

    fn has_look(&self, cx: &App, has: impl Fn(&Style) -> bool) -> bool {
        let console = &self.session.read(cx).now().show.console;
        self.looked_at().iter().filter_map(|id| console.get(id)).any(|widget| has(&widget.style))
    }

    fn has_button(&self, cx: &App, has: impl Fn(&Button) -> bool) -> bool {
        let console = &self.session.read(cx).now().show.console;
        self.editing
            .selected
            .iter()
            .filter_map(|id| console.get(id))
            .any(|widget| matches!(&widget.kind, WidgetKind::Button(button) if has(button)))
    }

    /// Like in QLC+, the window is about the widget that was selected last.
    fn has_properties(&self, cx: &App) -> bool {
        let console = &self.session.read(cx).now().show.console;
        let last = self.editing.selected.last().and_then(|id| console.get(id));
        last.is_some_and(|last| {
            use WidgetKind::{
                AudioTriggers, Clock, CueList, Frame, Label, Slider, SpeedDial, XyPad,
            };
            matches!(
                last.kind,
                WidgetKind::Button(_)
                    | Slider(_)
                    | SpeedDial(_)
                    | XyPad(_)
                    | CueList(_)
                    | Clock(_)
                    | AudioTriggers(_)
                    | Frame(_)
                    | Label
            )
        })
    }

    pub(super) fn ask_about_properties(
        &mut self,
        id: WidgetId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.session.read(cx).status != Status::Connected {
            return;
        }
        let console = &self.session.read(cx).now().show.console;
        match console.get(&id).map(|widget| &widget.kind) {
            Some(WidgetKind::Button(_)) => self.ask_about_button(id, window, cx),
            Some(WidgetKind::Slider(_)) => self.ask_about_slider(id, window, cx),
            Some(WidgetKind::SpeedDial(_)) => self.ask_about_dial(id, window, cx),
            Some(WidgetKind::XyPad(_)) => self.ask_about_pad(id, window, cx),
            Some(WidgetKind::CueList(_)) => self.ask_about_cues(id, window, cx),
            Some(WidgetKind::Clock(_)) => self.ask_about_clock(id, window, cx),
            Some(WidgetKind::AudioTriggers(_)) => self.ask_about_triggers(id, window, cx),
            Some(WidgetKind::Frame(_)) => self.ask_about_frame(id, window, cx),
            // It only has a caption.
            Some(WidgetKind::Label) => self.rename_these(vec![id], window, cx),
            _ => {}
        }
    }

    /// Gives whether it was for the console.
    pub fn act(&mut self, what: Do, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.can(what, cx) {
            return false;
        }
        match what {
            Do::Add(kind) => self.add(kind, cx),
            Do::AddButtons => self.ask_for_buttons(window, cx),
            Do::AddSliders => self.ask_for_sliders(window, cx),
            Do::Cut => self.copy(true, cx),
            Do::Copy => self.copy(false, cx),
            Do::Paste => self.paste(cx),
            Do::Delete => self.delete_selected(cx),
            Do::Rename => self.rename(window, cx),
            Do::Properties => {
                if let Some(&id) = self.editing.selected.last() {
                    self.ask_about_properties(id, window, cx);
                }
            }
            Do::Settings => self.ask_for_settings(window, cx),
            Do::ToFront => self.stack_selected(true, cx),
            Do::ToBack => self.stack_selected(false, cx),
            Do::Background => self.choose_background(window, cx),
            Do::Picture => self.choose_picture(window, cx),
            Do::TextColour => self.choose_text_colour(window, cx),
            Do::Font => self.choose_font(window, cx),
            Do::NoBackground => {
                let reset = |widget: &mut Widget| {
                    (widget.style.background, widget.style.picture) = (None, None);
                };
                self.change_all("Default background", &self.looked_at(), reset, cx);
            }
            Do::NoTextColour => {
                let reset = |widget: &mut Widget| widget.style.foreground = None;
                self.change_all("Default font colour", &self.looked_at(), reset, cx);
            }
            Do::NoFont => {
                let reset = |widget: &mut Widget| widget.style.font = None;
                self.change_all("Default font", &self.looked_at(), reset, cx);
            }
            Do::Border(border) => {
                let set = |widget: &mut Widget| widget.style.border = border;
                self.change_all("Border", &self.editing.selected.clone(), set, cx);
            }
            Do::Icon => self.choose_icon(window, cx),
            Do::NoIcon => self.set_icon(&self.editing.selected.clone(), None, cx),
            Do::Move(x, y) => self.nudge((x, y), cx),
            Do::SelectAll => self.select_all(cx),
            Do::Cancel => return self.cancel(cx),
        }
        cx.notify();
        true
    }

    pub(super) fn tools(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let button = |id: &'static str, icon, name: &'static str, what: Do| {
            tool(id, icon, name, self.can(what, cx))
                .tooltip_with_action(name, &Edit(what), Some(CONTEXT))
                .on_click(cx.listener(move |this, _, window, cx| _ = this.act(what, window, cx)))
                .into_any_element()
        };
        let later = |id: &'static str, icon, name: &'static str| {
            tool(id, icon, name, false).into_any_element()
        };
        let line = || divider(cx).into_any_element();
        let add = |kind| Do::Add(kind);
        // In a small window, it needs a second line.
        toolbar(cx).h_auto().min_h(sizes(cx).row).flex_wrap().gap_0().children([
            button("new-button", QlcIcon::Button, "New button", add(New::Button)),
            button("new-buttons", QlcIcon::ButtonMatrix, "New button matrix", Do::AddButtons),
            button("new-slider", QlcIcon::Slider, "New slider", add(New::Slider)),
            button("new-sliders", QlcIcon::Desk, "New slider matrix", Do::AddSliders),
            button("new-knob", QlcIcon::Knob, "New knob", add(New::Knob)),
            button("new-dial", QlcIcon::Speed, "New speed dial", add(New::Dial)),
            button("new-pad", QlcIcon::XyPad, "New XY pad", add(New::Pad)),
            button("new-cues", QlcIcon::CueList, "New cue list", add(New::Cues)),
            later("new-animation", QlcIcon::Animation, "New animation: not in QLCrs yet"),
            button("new-frame", QlcIcon::Frame, "New frame", add(New::Frame)),
            button("new-solo", QlcIcon::SoloFrame, "New solo frame", add(New::SoloFrame)),
            button("new-label", QlcIcon::Label, "New label", add(New::Label)),
            button(
                "new-triggers",
                QlcIcon::AudioTriggers,
                "New audio triggers",
                add(New::Triggers),
            ),
            button("new-clock", QlcIcon::Clock, "New clock", add(New::Clock)),
            line(),
            button("cut", QlcIcon::Cut, "Cut", Do::Cut),
            button("copy", QlcIcon::Copy, "Copy", Do::Copy),
            button("paste", QlcIcon::Paste, "Paste", Do::Paste),
            line(),
            button("delete", QlcIcon::Delete, "Delete", Do::Delete),
            line(),
            button("properties", QlcIcon::Edit, "Widget properties", Do::Properties),
            button("rename", QlcIcon::Rename, "Rename widget", Do::Rename),
            line(),
            button("to-front", QlcIcon::Up, "Bring to front", Do::ToFront),
            button("to-back", QlcIcon::Down, "Send to back", Do::ToBack),
            line(),
            button("background", QlcIcon::Colour, "Background colour", Do::Background),
            button("picture", QlcIcon::Picture, "Background image", Do::Picture),
            button("text-colour", QlcIcon::TextColour, "Font colour", Do::TextColour),
            button("font", QlcIcon::Font, "Font", Do::Font),
            line(),
            later("wizard", QlcIcon::Wizard, "Fixture widget wizard: not in QLCrs yet"),
            button("settings", QlcIcon::Maintenance, "Virtual Console settings", Do::Settings),
        ])
    }

    /// Without entries it does not open.
    pub(super) fn menu(
        this: &Entity<Self>,
        menu: PopupMenu,
        window: &mut Window,
        cx: &mut Context<PopupMenu>,
    ) -> PopupMenu {
        if !this.read(cx).is_designing() {
            return menu;
        }
        let with = |names: &'static [(&'static str, Do)], cx: &App| {
            let can: Vec<_> = names.iter().map(|(_, what)| this.read(cx).can(*what, cx)).collect();
            move |menu: PopupMenu, _: &mut Window, _: &mut Context<PopupMenu>| {
                names.iter().zip(&can).fold(menu, |menu, ((name, what), can)| {
                    menu.menu_with_disabled(*name, Box::new(Edit(*what)), !can)
                })
            }
        };
        const ADD: &[(&str, Do)] = &[
            ("New button", Do::Add(New::Button)),
            ("New button matrix", Do::AddButtons),
            ("New slider", Do::Add(New::Slider)),
            ("New slider matrix", Do::AddSliders),
            ("New knob", Do::Add(New::Knob)),
            ("New speed dial", Do::Add(New::Dial)),
            ("New XY pad", Do::Add(New::Pad)),
            ("New cue list", Do::Add(New::Cues)),
            ("New frame", Do::Add(New::Frame)),
            ("New solo frame", Do::Add(New::SoloFrame)),
            ("New label", Do::Add(New::Label)),
            ("New clock", Do::Add(New::Clock)),
            ("New audio triggers", Do::Add(New::Triggers)),
        ];
        const EDIT: &[(&str, Do)] =
            &[("Cut", Do::Cut), ("Copy", Do::Copy), ("Paste", Do::Paste), ("Delete", Do::Delete)];
        const OWN: &[(&str, Do)] =
            &[("Widget properties", Do::Properties), ("Rename widget", Do::Rename)];
        const BACKGROUND: &[(&str, Do)] = &[
            ("Background colour", Do::Background),
            ("Background image", Do::Picture),
            ("Default", Do::NoBackground),
        ];
        const FOREGROUND: &[(&str, Do)] =
            &[("Font colour", Do::TextColour), ("Default", Do::NoTextColour)];
        const FONT: &[(&str, Do)] = &[("Font", Do::Font), ("Default", Do::NoFont)];
        const ORDER: &[(&str, Do)] =
            &[("Bring to front", Do::ToFront), ("Send to back", Do::ToBack)];
        const BORDER: &[(&str, Do)] = &[
            ("Sunken", Do::Border(Border::Sunken)),
            ("Raised", Do::Border(Border::Raised)),
            ("None", Do::Border(Border::None)),
        ];
        const ICON: &[(&str, Do)] = &[("Choose…", Do::Icon), ("None", Do::NoIcon)];
        // The menus beside it are gone when what was chosen there begins.
        let menu = menu.action_context(this.read(cx).focus.clone());
        let menu = with(EDIT, cx)(menu, window, cx).separator();
        let menu = with(OWN, cx)(menu, window, cx).separator();
        let below = [
            ("Background", BACKGROUND),
            ("Foreground", FOREGROUND),
            ("Font", FONT),
            ("Border", BORDER),
            ("Stacking order", ORDER),
        ];
        let has_icon = this.read(cx).can(Do::Icon, cx);
        let below = below.into_iter().chain(has_icon.then_some(("Icon", ICON)));
        let menu = below.fold(menu, |menu, (name, items)| {
            let items = with(items, cx);
            menu.submenu(name, window, cx, items)
        });
        let add = with(ADD, cx);
        menu.separator().submenu("Add", window, cx, add)
    }
}
