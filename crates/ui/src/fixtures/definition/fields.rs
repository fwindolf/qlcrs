//! The parts that the pages of the editor are made of.

use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{Disableable as _, IconName, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_language::tr;

use crate::theme::{colours, sizes};

/// How wide the labels are.
const LABEL: Rems = rems(8.0);

/// A text field. `then` hears what the user types.
pub fn text<V: 'static>(
    value: &str,
    window: &mut Window,
    cx: &mut Context<V>,
    then: impl Fn(&mut V, String, &mut Context<V>) + 'static,
) -> (Entity<InputState>, Subscription) {
    let field = cx.new(|cx| InputState::new(window, cx).default_value(value.to_owned()));
    let typed = cx.subscribe(&field, move |this, field, event: &InputEvent, cx| {
        if matches!(event, InputEvent::Change) {
            then(this, field.read(cx).value().to_string(), cx);
        }
    });
    (field, typed)
}

/// Shows another text, but leaves alone one that is already there, so that the cursor stays.
pub fn put(field: &Entity<InputState>, text: &str, window: &mut Window, cx: &mut App) {
    if field.read(cx).value() != text {
        field.update(cx, |field, cx| field.set_value(text.to_owned(), window, cx));
    }
}

/// The cursor in the field, with everything selected, so that typing replaces it.
pub fn start(field: &Entity<InputState>, window: &mut Window, cx: &mut App) {
    field.update(cx, |field, cx| {
        field.focus(window, cx);
        field.select_all(window, cx);
    });
}

/// What can be styled, filled and clicked. Tests see it as another type than the program.
pub trait Part: StatefulInteractiveElement + ParentElement + Styled + IntoElement {}

impl<T: StatefulInteractiveElement + ParentElement + Styled + IntoElement> Part for T {}

/// A field with a name that tests find.
pub fn input(
    id: &'static str,
    label: &'static str,
    field: &Entity<InputState>,
) -> impl Part + use<> {
    div().id(id).test_support().min_w_0().child(Input::new(field).aria_label(label))
}

/// A label and a field beside it.
pub fn line(label: &'static str, field: impl IntoElement, cx: &App) -> Div {
    let text = div().w(LABEL).flex_shrink_0().text_sm().text_color(colours(cx).ink_muted);
    h_flex().gap_2().child(text.child(label)).child(div().flex_1().min_w_0().child(field))
}

type Chosen = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// A field that opens a menu. It asks for the entries only then, because there can be many.
pub fn menu(
    id: impl Into<ElementId>,
    label: &'static str,
    now: Option<SharedString>,
    entries: impl Fn(&App) -> Vec<SharedString> + 'static,
    then: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let then: Chosen = Rc::new(then);
    let shown = now.clone().unwrap_or_else(|| tr!("Choose…").into());
    let name = format!("{label}: {shown}");
    Button::new(id)
        .outline()
        .w_full()
        .label(shown)
        .accessibility_label(name)
        .dropdown_caret(true)
        .dropdown_menu(move |menu, _, cx| {
            let entries = entries(cx).into_iter().enumerate();
            entries
                .fold(menu, |menu, (at, entry)| {
                    let (then, is_now) = (then.clone(), now.as_ref() == Some(&entry));
                    let item = PopupMenuItem::new(entry).checked(is_now);
                    menu.item(item.on_click(move |_, window, cx| then(at, window, cx)))
                })
                .scrollable(true)
        })
}

/// A text field that also offers what QLC+ has in its list.
pub fn offers(
    id: &'static str,
    label: &'static str,
    field: &Entity<InputState>,
    all: &'static [&'static str],
) -> impl Part + use<> {
    let typed = field.clone();
    let open = Button::new(SharedString::from(format!("{id}-list")))
        .ghost()
        .xsmall()
        .icon(IconName::ChevronDown)
        .accessibility_label(tr!("{label}: list", label))
        .dropdown_menu(move |menu, _, _| {
            let items = all.iter().fold(menu, |menu, text| {
                let field = typed.clone();
                menu.item(PopupMenuItem::new(*text).on_click(move |_, window, cx| {
                    field.update(cx, |field, cx| {
                        field.set_value("", window, cx);
                        field.insert(*text, window, cx);
                    });
                }))
            });
            items.scrollable(true)
        });
    let input = Input::new(field).aria_label(label).suffix(open);
    div().id(id).test_support().min_w_0().child(input)
}

/// One of several things in a list.
pub fn row<I, N>(id: I, name: N, on: bool, cx: &App) -> impl Part + use<I, N>
where
    I: Into<ElementId>,
    N: Into<SharedString>,
{
    let look = colours(cx);
    h_flex()
        .id(id)
        .test_support()
        .role(Role::ListBoxOption)
        .aria_label(name)
        .aria_selected(on)
        .w_full()
        .h(sizes(cx).row_sm)
        .flex_shrink_0()
        .px_2()
        .gap_2()
        .text_sm()
        .cursor_pointer()
        .map(|row| match on {
            true => row.bg(look.edit_soft),
            false => row.hover(|row| row.bg(look.hover)),
        })
}

/// What keeps a list with one selected thing, so that the up and down keys can move to the next one.
pub trait Picks: Sized + 'static {
    fn picked(&self) -> Option<usize>;
    fn pick(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>);
    /// What the Delete key does.
    fn delete(&mut self, _: &mut Window, _: &mut Context<Self>) {}
}

/// Around a list: the keyboard gets there and steps through its `many` entries.
pub fn listed<V: Picks>(
    id: &'static str,
    label: &'static str,
    many: usize,
    cx: &mut Context<V>,
) -> impl Part + use<V> {
    let look = colours(cx);
    v_flex()
        .id(id)
        .test_support()
        .role(Role::ListBox)
        .aria_label(label)
        .tab_index(0)
        .border_1()
        .border_color(look.line)
        .rounded_md()
        .focus_visible(|list| list.border_color(look.edit_ink))
        .on_key_down(cx.listener(move |this: &mut V, event: &KeyDownEvent, window, cx| {
            let to = match (event.keystroke.key.as_str(), this.picked()) {
                _ if event.keystroke.modifiers.modified() => return,
                ("delete", Some(_)) => return this.delete(window, cx),
                ("down", at) => at.map_or(0, |at| at + 1),
                ("up", Some(at)) if at > 0 => at - 1,
                _ => return,
            };
            if to < many {
                cx.stop_propagation();
                this.pick(to, window, cx);
            }
        }))
}

/// A button with words beside the heading of a list.
pub fn small(id: &'static str, label: &'static str, enabled: bool) -> Button {
    Button::new(id).outline().small().label(label).disabled(!enabled)
}
