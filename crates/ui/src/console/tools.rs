//! The commands that build the console: as buttons, shortcuts and a menu, all as in QLC+ 4.

use std::collections::BTreeSet;

use gpui_kit::component::menu::PopupMenu;
use gpui_kit::*;
use qlcrs_core::{Border, Button, Likeness, Style, Widget, WidgetId, WidgetKind};
use qlcrs_language::{text, tr, translate};

use super::Console;
use super::edits::{Line, New, arrangeable};
use crate::agents::{are_known, switch_lock};
use crate::functions::inspector::has_inspector;
use crate::icons::QlcIcon;
use crate::main_key;
use crate::session::Status;
use crate::shared::parts::{divider, tool, toolbar};
use crate::theme::{offers_batches, sizes};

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
    Wizard,
    Settings,
    ToFront,
    ToBack,
    /// Aligns or distributes what is selected.
    Arrange(Line),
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
    /// Keeps agents from changing the selected frames, or no longer.
    Lock,
    Unlock,
    /// Lets the lamps of the selected widget change places with others on the whole console.
    SwapLamps,
    /// Lets the two halves of what is selected change places.
    SwapPlaces,
    SelectAll,
    /// What is like the widget that was selected last.
    SelectLike(Likeness),
    Cancel,
}

#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = console, no_json)]
pub struct Edit(pub Do);

/// Asks the window for the function wizard, which also makes widgets.
/// Not `OpenWizard`, because its Ctrl+W is no key of the console.
#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = console, no_json)]
pub struct AskWizard;

/// Shows the settings of the console on a page of their own, if the window has one.
#[derive(Clone, PartialEq, Debug, Default, Action)]
#[action(namespace = console, no_json)]
pub struct AskSettings;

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
        (main_key!("shift-r"), Do::Add(New::Animation)),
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

/// Its id, picture and name, and what it does.
pub(super) type Tool = (&'static str, QlcIcon, &'static str, Do);

/// What can be added. The second name is for a menu that says "Widget" already.
pub(super) const ADD_TOOLS: [(&str, QlcIcon, &str, &str, Do); 14] = [
    ("new-button", QlcIcon::Button, text!("New button"), text!("Button"), Do::Add(New::Button)),
    (
        "new-buttons",
        QlcIcon::ButtonMatrix,
        text!("New button matrix"),
        text!("Button matrix"),
        Do::AddButtons,
    ),
    ("new-slider", QlcIcon::Slider, text!("New slider"), text!("Slider"), Do::Add(New::Slider)),
    (
        "new-sliders",
        QlcIcon::Desk,
        text!("New slider matrix"),
        text!("Slider matrix"),
        Do::AddSliders,
    ),
    ("new-knob", QlcIcon::Knob, text!("New knob"), text!("Knob"), Do::Add(New::Knob)),
    ("new-dial", QlcIcon::Speed, text!("New speed dial"), text!("Speed dial"), Do::Add(New::Dial)),
    ("new-pad", QlcIcon::XyPad, text!("New XY pad"), text!("XY pad"), Do::Add(New::Pad)),
    ("new-cues", QlcIcon::CueList, text!("New cue list"), text!("Cue list"), Do::Add(New::Cues)),
    (
        "new-animation",
        QlcIcon::Animation,
        text!("New animation"),
        text!("Animation"),
        Do::Add(New::Animation),
    ),
    ("new-frame", QlcIcon::Frame, text!("New frame"), text!("Frame"), Do::Add(New::Frame)),
    (
        "new-solo",
        QlcIcon::SoloFrame,
        text!("New solo frame"),
        text!("Solo frame"),
        Do::Add(New::SoloFrame),
    ),
    ("new-label", QlcIcon::Label, text!("New label"), text!("Label"), Do::Add(New::Label)),
    (
        "new-triggers",
        QlcIcon::AudioTriggers,
        text!("New audio triggers"),
        text!("Audio triggers"),
        Do::Add(New::Triggers),
    ),
    ("new-clock", QlcIcon::Clock, text!("New clock"), text!("Clock"), Do::Add(New::Clock)),
];
pub(super) const CLIPBOARD: [Tool; 3] = [
    ("cut", QlcIcon::Cut, text!("Cut"), Do::Cut),
    ("copy", QlcIcon::Copy, text!("Copy"), Do::Copy),
    ("paste", QlcIcon::Paste, text!("Paste"), Do::Paste),
];
pub(super) const DELETE: Tool = ("delete", QlcIcon::Delete, text!("Delete"), Do::Delete);
const OWN_TOOLS: [Tool; 2] = [
    ("properties", QlcIcon::Edit, text!("Widget properties"), Do::Properties),
    ("rename", QlcIcon::Rename, text!("Rename widget"), Do::Rename),
];
pub(super) const STACKING: [Tool; 2] = [
    ("to-front", QlcIcon::Up, text!("Bring to front"), Do::ToFront),
    ("to-back", QlcIcon::Down, text!("Send to back"), Do::ToBack),
];
pub(super) const LOOKS: [Tool; 4] = [
    ("background", QlcIcon::Colour, text!("Background color"), Do::Background),
    ("picture", QlcIcon::Picture, text!("Background image"), Do::Picture),
    ("text-colour", QlcIcon::TextColour, text!("Font color"), Do::TextColour),
    ("font", QlcIcon::Font, text!("Font"), Do::Font),
];
pub(super) const OTHERS: [Tool; 2] = [
    ("wizard", QlcIcon::Wizard, text!("Fixture widget wizard"), Do::Wizard),
    ("settings", QlcIcon::Maintenance, text!("Virtual Console settings"), Do::Settings),
];

impl Console {
    pub(super) fn can(&self, what: Do, cx: &App) -> bool {
        let session = self.session.read(cx);
        let any = !self.editing.selected.is_empty();
        self.is_designing()
            && session.status == Status::Connected
            && match what {
                Do::Add(_) | Do::AddButtons | Do::AddSliders | Do::Settings => true,
                // It adds functions, too.
                Do::Wizard => !session.operates(),
                Do::SelectAll | Do::Cancel => true,
                Do::Lock | Do::Unlock => !self.selected_frames(cx).is_empty(),
                Do::Paste => !self.editing.copied.is_empty(),
                Do::Background | Do::Picture | Do::Font => !self.looked_at().is_empty(),
                Do::Properties => self.has_properties(cx),
                Do::Arrange(line) => {
                    let show = &session.now().show;
                    arrangeable(show, &self.editing.selected).len() >= line.least()
                }
                Do::SelectLike(_) => offers_batches(cx) && any,
                Do::SwapLamps => offers_batches(cx) && self.can_swap_lamps(cx),
                Do::SwapPlaces => offers_batches(cx) && self.can_swap_places(cx),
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
        last.is_some()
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
            Some(WidgetKind::Matrix(_)) => self.ask_about_animation(id, window, cx),
            Some(WidgetKind::Frame(_)) => self.ask_about_frame(id, window, cx),
            // It only has a caption.
            Some(WidgetKind::Label) => self.rename_these(vec![id], window, cx),
            None => {}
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
            Do::Lock | Do::Unlock => switch_lock(&self.session, &self.selected_frames(cx), cx),
            Do::SwapLamps => self.swap_lamps(window, cx),
            Do::SwapPlaces => self.swap_places(window, cx),
            Do::Rename => self.rename(window, cx),
            Do::Properties => {
                if let Some(&id) = self.editing.selected.last() {
                    self.ask_about_properties(id, window, cx);
                }
            }
            Do::Wizard => window.dispatch_action(Box::new(AskWizard), cx),
            Do::Settings if has_inspector(window, cx) => {
                window.dispatch_action(Box::new(AskSettings), cx);
            }
            Do::Settings => self.ask_for_settings(window, cx),
            Do::ToFront => self.stack_selected(true, cx),
            Do::ToBack => self.stack_selected(false, cx),
            Do::Arrange(line) => self.line_up(line, cx),
            Do::Background => self.choose_background(window, cx),
            Do::Picture => self.choose_picture(window, cx),
            Do::TextColour => self.choose_text_colour(window, cx),
            Do::Font => self.choose_font(window, cx),
            Do::NoBackground => {
                let reset = |widget: &mut Widget| {
                    (widget.style.background, widget.style.picture) = (None, None);
                };
                self.change_all(tr!("Default background"), &self.looked_at(), reset, cx);
            }
            Do::NoTextColour => {
                let reset = |widget: &mut Widget| widget.style.foreground = None;
                self.change_all(tr!("Default font color"), &self.looked_at(), reset, cx);
            }
            Do::NoFont => {
                let reset = |widget: &mut Widget| widget.style.font = None;
                self.change_all(tr!("Default font"), &self.looked_at(), reset, cx);
            }
            Do::Border(border) => {
                let set = |widget: &mut Widget| widget.style.border = border;
                self.change_all(tr!("Border"), &self.editing.selected.clone(), set, cx);
            }
            Do::Icon => self.choose_icon(window, cx),
            Do::NoIcon => self.set_icon(&self.editing.selected.clone(), None, cx),
            Do::Move(x, y) => self.nudge((x, y), cx),
            Do::SelectAll => self.select_all(cx),
            Do::SelectLike(likeness) => self.select_like(likeness, cx),
            Do::Cancel => return self.cancel(cx),
        }
        cx.notify();
        true
    }

    /// A button for a command, with its shortcut in the tooltip.
    pub(super) fn edit_tool(
        &self,
        id: &'static str,
        icon: QlcIcon,
        name: &'static str,
        what: Do,
        cx: &mut Context<Self>,
    ) -> gpui_kit::component::button::Button {
        tool(id, icon, translate(name), self.can(what, cx))
            .px_1()
            .tooltip_with_action(translate(name), &Edit(what), Some(CONTEXT))
            .on_click(cx.listener(move |this, _, window, cx| _ = this.act(what, window, cx)))
    }

    pub(super) fn edit_tools(&self, tools: &[Tool], cx: &mut Context<Self>) -> Vec<AnyElement> {
        let tool = |&(id, icon, name, what): &Tool| self.edit_tool(id, icon, name, what, cx);
        tools.iter().map(tool).map(IntoElement::into_any_element).collect()
    }

    pub(super) fn tools(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let add = ADD_TOOLS.map(|(id, icon, name, _, what)| (id, icon, name, what));
        let groups: [&[Tool]; 7] =
            [&add, &CLIPBOARD, &[DELETE], &OWN_TOOLS, &STACKING, &LOOKS, &OTHERS];
        let mut all = Vec::new();
        for (index, group) in groups.into_iter().enumerate() {
            if index > 0 {
                all.push(divider(cx).into_any_element());
            }
            all.extend(self.edit_tools(group, cx));
        }
        // In a small window, it needs a second line.
        toolbar(cx).h_auto().min_h(sizes(cx).row).flex_wrap().gap_0().children(all)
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
                    menu.menu_with_disabled(translate(name), Box::new(Edit(*what)), !can)
                })
            }
        };
        const ADD: &[(&str, Do)] = &[
            (text!("New button"), Do::Add(New::Button)),
            (text!("New button matrix"), Do::AddButtons),
            (text!("New slider"), Do::Add(New::Slider)),
            (text!("New slider matrix"), Do::AddSliders),
            (text!("New knob"), Do::Add(New::Knob)),
            (text!("New speed dial"), Do::Add(New::Dial)),
            (text!("New XY pad"), Do::Add(New::Pad)),
            (text!("New cue list"), Do::Add(New::Cues)),
            (text!("New animation"), Do::Add(New::Animation)),
            (text!("New frame"), Do::Add(New::Frame)),
            (text!("New solo frame"), Do::Add(New::SoloFrame)),
            (text!("New label"), Do::Add(New::Label)),
            (text!("New clock"), Do::Add(New::Clock)),
            (text!("New audio triggers"), Do::Add(New::Triggers)),
        ];
        const EDIT: &[(&str, Do)] = &[
            (text!("Cut"), Do::Cut),
            (text!("Copy"), Do::Copy),
            (text!("Paste"), Do::Paste),
            (text!("Delete"), Do::Delete),
        ];
        const OWN: &[(&str, Do)] =
            &[(text!("Widget properties"), Do::Properties), (text!("Rename widget"), Do::Rename)];
        const SWAP: [&[(&str, Do)]; 2] = [
            &[(text!("Swap places…"), Do::SwapPlaces)],
            &[(text!("Swap fixtures…"), Do::SwapLamps)],
        ];
        const BACKGROUND: &[(&str, Do)] = &[
            (text!("Background color"), Do::Background),
            (text!("Background image"), Do::Picture),
            (text!("Default"), Do::NoBackground),
        ];
        const FOREGROUND: &[(&str, Do)] =
            &[(text!("Font color"), Do::TextColour), (text!("Default"), Do::NoTextColour)];
        const FONT: &[(&str, Do)] = &[(text!("Font"), Do::Font), (text!("Default"), Do::NoFont)];
        const ORDER: &[(&str, Do)] =
            &[(text!("Bring to front"), Do::ToFront), (text!("Send to back"), Do::ToBack)];
        const ALIGN: &[(&str, Do)] = &[
            (text!("Left"), Do::Arrange(Line::Left)),
            (text!("Centered horizontally"), Do::Arrange(Line::Centre)),
            (text!("Right"), Do::Arrange(Line::Right)),
        ];
        const ALIGN_UPRIGHT: &[(&str, Do)] = &[
            (text!("Top"), Do::Arrange(Line::Top)),
            (text!("Centered vertically"), Do::Arrange(Line::Middle)),
            (text!("Bottom"), Do::Arrange(Line::Bottom)),
        ];
        const DISTRIBUTE: &[(&str, Do)] = &[
            (text!("Horizontally"), Do::Arrange(Line::Across)),
            (text!("Vertically"), Do::Arrange(Line::Down)),
        ];
        const BORDER: &[(&str, Do)] = &[
            (text!("Sunken"), Do::Border(Border::Sunken)),
            (text!("Raised"), Do::Border(Border::Raised)),
            (text!("None"), Do::Border(Border::None)),
        ];
        const ICON: &[(&str, Do)] = &[(text!("Choose…"), Do::Icon), (text!("None"), Do::NoIcon)];
        const LOCK: &[(&str, Do)] = &[(text!("Lock for agents"), Do::Lock)];
        const UNLOCK: &[(&str, Do)] = &[(text!("Unlock for agents"), Do::Unlock)];
        // The menus beside it are gone when what was chosen there begins.
        let menu = menu.action_context(this.read(cx).focus.clone());
        // Otherwise a long menu only takes half of the window, and nothing shows that there is more.
        let menu = menu.max_h(window.viewport_size().height);
        let menu = with(EDIT, cx)(menu, window, cx).separator();
        let menu = with(OWN, cx)(menu, window, cx);
        let session = this.read(cx).session.read(cx);
        let frames = match are_known(session) {
            true => this.read(cx).selected_frames(cx),
            false => BTreeSet::new(),
        };
        let menu = match frames.is_subset(&this.read(cx).session.read(cx).now().show.locks) {
            _ if frames.is_empty() => menu,
            true => with(UNLOCK, cx)(menu, window, cx),
            false => with(LOCK, cx)(menu, window, cx),
        };
        let menu = menu.separator();
        let below = [
            (tr!("Background"), BACKGROUND, None),
            (tr!("Foreground"), FOREGROUND, None),
            (tr!("Font"), FONT, None),
            (tr!("Border"), BORDER, None),
            (tr!("Stacking order"), ORDER, None),
            (tr!("Align"), ALIGN, Some(ALIGN_UPRIGHT)),
            (tr!("Distribute"), DISTRIBUTE, None),
        ];
        let has_icon = this.read(cx).can(Do::Icon, cx);
        let below = below.into_iter().chain(has_icon.then_some((tr!("Icon"), ICON, None)));
        let menu = below.fold(menu, |menu, (name, items, more)| {
            let (items, more) = (with(items, cx), more.map(|more| with(more, cx)));
            menu.submenu(name, window, cx, move |menu, window, cx| {
                let menu = items(menu, window, cx);
                match &more {
                    Some(more) => more(menu.separator(), window, cx),
                    None => menu,
                }
            })
        });
        let menu = menu.separator();
        let menu =
            SWAP.into_iter().fold(menu, |menu, entry| match this.read(cx).can(entry[0].1, cx) {
                true => with(entry, cx)(menu, window, cx),
                false => menu,
            });
        let alike = match offers_batches(cx) {
            true => this.read(cx).alike(cx),
            false => Vec::new(),
        };
        let menu = if alike.is_empty() {
            menu
        } else {
            menu.submenu(tr!("Select"), window, cx, move |menu, _, _| {
                alike.iter().fold(menu, |menu, (likeness, ids)| {
                    let count = ids.len();
                    let name = match likeness {
                        Likeness::Lamps => tr!("Same fixtures ({count})", count),
                        Likeness::LampType => tr!("Same type of fixture ({count})", count),
                        Likeness::Colour => tr!("Same color ({count})", count),
                    };
                    menu.menu(name, Box::new(Edit(Do::SelectLike(*likeness))))
                })
            })
        };
        let add = with(ADD, cx);
        menu.separator().submenu(tr!("Add"), window, cx, add)
    }
}
