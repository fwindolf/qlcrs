//! Dragging functions and folders into other folders.

use std::time::Duration;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::*;
use qlcrs_language::tr;

use super::Functions;
use super::folders::path_of;
use crate::shared::function_rows::function_of;
use crate::shared::steady::steady;
use crate::theme::colours;

/// How long the pointer stays on a closed folder until it opens.
const OPENS_AFTER: Duration = Duration::from_millis(500);
const SCROLLS_EVERY: Duration = Duration::from_millis(80);
/// In rems, how near to an edge the list scrolls, and how far each time.
const EDGE: f32 = 1.5;

/// A row on its way into a folder. With it goes what is selected together with it.
#[derive(Clone)]
pub struct Dragged(SharedString);

/// What the pointer carries, and where it took the row.
struct Carried(SharedString, Point<Pixels>);

impl Render for Carried {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = colours(cx);
        // It is drawn outside the page, whose font it does not get.
        let card = div().px_2().py_1().text_sm().font_family(cx.theme().font_family.clone());
        let card = card.bg(look.raised).text_color(look.ink).border_1().border_color(look.edge);
        // Beside the pointer, so that the row below it can be read.
        div().pl(self.1.x + px(14.0)).pt(self.1.y + px(10.0)).child(card.child(self.0.clone()))
    }
}

/// Where a drag stays.
#[derive(Clone, PartialEq)]
pub enum Held {
    On(SharedString),
    AtTop,
    AtBottom,
}

impl Functions {
    /// Makes a row something to drag and to drop on.
    pub(super) fn draggable(
        this: &Entity<Self>,
        line: Stateful<Div>,
        (item, label): (SharedString, SharedString),
        cx: &App,
    ) -> Stateful<Div> {
        let page = this.read(cx);
        if page.session.read(cx).now().live.operating {
            return line;
        }
        // On a function, it goes into the same folder.
        let target: SharedString = match function_of(&item) {
            Some(id) => page.rows.show.functions.get(&id).map(path_of).unwrap_or_default().into(),
            None => item.clone(),
        };
        let edge = colours(cx).edit_ink;
        let (carries, asks, drops, holds) =
            (this.clone(), this.clone(), this.clone(), this.clone());
        let (row, into) = (item.clone(), target.clone());
        line.relative()
            .child(steady())
            .on_drag(Dragged(item), move |dragged, from, _, cx| {
                let many = carries.read(cx).moved_with(&dragged.0, cx).count();
                let text = if many < 2 { label.clone() } else { tr!("{many} items", many).into() };
                cx.new(|_| Carried(text, from))
            })
            .can_drop(move |dragged, _, cx| {
                let page = asks.read(cx);
                dragged.downcast_ref::<Dragged>().is_some_and(|dragged| {
                    page.moved_with(&dragged.0, cx).fits(&page.rows.show, &into)
                })
            })
            .drag_over::<Dragged>(move |style, _, _, _| style.border_2().border_color(edge))
            .on_drop(move |dragged: &Dragged, _, cx| {
                drops.update(cx, |this, cx| {
                    let moved = this.moved_with(&dragged.0, cx);
                    this.move_to(&moved, &target, cx);
                });
            })
            .on_drag_move(move |event: &DragMoveEvent<Dragged>, window, cx| {
                if event.bounds.contains(&event.event.position) {
                    holds.update(cx, |this, cx| {
                        let is_at_edge =
                            matches!(this.held, Some((Held::AtTop | Held::AtBottom, _)));
                        let is_closed = this.rows.folders.contains_key(&row)
                            && !this.folders.open.contains(&row);
                        if !is_at_edge {
                            this.hold(is_closed.then(|| Held::On(row.clone())), window, cx);
                        }
                    });
                }
            })
    }

    /// Scrolls the list while something is held near its edges.
    pub(super) fn scrolls_for_drag(list: Div, cx: &mut Context<Self>) -> Div {
        let listener = |this: &mut Self,
                        event: &DragMoveEvent<Dragged>,
                        window: &mut Window,
                        cx: &mut Context<Self>| {
            let (bounds, at) = (event.bounds, event.event.position);
            let edge = rems(EDGE).to_pixels(window.rem_size());
            let held = match bounds.contains(&at) {
                true if at.y < bounds.top() + edge => Some(Held::AtTop),
                true if at.y > bounds.bottom() - edge => Some(Held::AtBottom),
                _ => None,
            };
            let was_at_edge = matches!(this.held, Some((Held::AtTop | Held::AtBottom, _)));
            if held.is_some() || was_at_edge || !bounds.contains(&at) {
                this.hold(held, window, cx);
            }
        };
        list.on_drag_move(cx.listener(listener))
    }

    /// The drag stays there from now on.
    fn hold(&mut self, held: Option<Held>, window: &Window, cx: &mut Context<Self>) {
        if self.held.as_ref().map(|(held, _)| held) == held.as_ref() {
            return;
        }
        self.held = held.map(|held| {
            let step = rems(EDGE).to_pixels(window.rem_size());
            let task = match held.clone() {
                Held::On(folder) => cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(OPENS_AFTER).await;
                    // The window may be closed by now.
                    _ = this.update(cx, |this, cx| {
                        if cx.has_active_drag() {
                            this.folders.open.insert(folder);
                            this.list(cx);
                        }
                    });
                }),
                Held::AtTop => Self::keep_scrolling(step, cx),
                Held::AtBottom => Self::keep_scrolling(-step, cx),
            };
            (held, task)
        });
    }

    fn keep_scrolling(step: Pixels, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(SCROLLS_EVERY).await;
                let goes_on = this.update(cx, |this, cx| {
                    let list = this.tree.read(cx).scroll_handle().0.borrow().base_handle.clone();
                    let offset = list.offset();
                    let y = (offset.y + step).clamp(-list.max_offset().y, px(0.0));
                    list.set_offset(point(offset.x, y));
                    cx.notify();
                    cx.has_active_drag()
                });
                if !goes_on.unwrap_or(false) {
                    return;
                }
            }
        })
    }

    /// Ends a drag without a drop. Gives whether there was one.
    pub(super) fn cancel_drag(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.held = None;
        cx.stop_active_drag(window)
    }
}
