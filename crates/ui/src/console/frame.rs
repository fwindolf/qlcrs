//! The window with the properties of a frame.

use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::select::Select;
use gpui_kit::component::tab::TabBar;
use gpui_kit::component::{Disableable as _, h_flex, v_flex};
use gpui_kit::*;
use qlcrs_core::{Elsewhere, Frame, Page, Pages, Trigger, Widget, WidgetId};
use qlcrs_language::{count, text, tr};

use super::button::{PROPERTIES, name_line, tab_page};
use super::edits::{MOST, change_frame, clones, count_behind};
use super::{Console, editing::names};
use crate::session::Session;
use crate::shared::choice::{Choice, Choices, choices, show};
use crate::shared::dialog::ask;
use crate::shared::feedback::States;
use crate::shared::form::{LABEL, group, number};
use crate::shared::number_field::{Chosen, NumberField};
use crate::shared::trigger::{TriggerChanged, TriggerField};
use crate::theme::{colours, sizes};

const MOST_PAGES: u32 = 100;

/// The name in QLC+ of a page that nobody named.
fn new_page(number: usize) -> Page {
    Page { name: tr!("Page: {number}", number = number + 1), open: Trigger::default() }
}

struct FrameForm {
    session: Entity<Session>,
    id: WidgetId,
    /// What the ticks change. Pages and triggers are in the fields below.
    frame: Frame,
    /// The second tab.
    on_pages: bool,
    caption: Entity<InputState>,
    enable: Entity<TriggerField>,
    paged: bool,
    /// Kept while the frame has no pages.
    pages: Pages,
    /// Only a frame that had one page so far can take it over to the others.
    can_clone: bool,
    clone: bool,
    count: Entity<NumberField>,
    next: Entity<TriggerField>,
    previous: Entity<TriggerField>,
    /// The page that the fields below are about.
    page: usize,
    choice: Entity<Choices<usize>>,
    page_name: Entity<InputState>,
    open: Entity<TriggerField>,
    _chosen: Subscription,
}

impl FrameForm {
    fn new(
        session: Entity<Session>,
        id: WidgetId,
        widget: &Widget,
        frame: &Frame,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut pages = frame.pages.clone().unwrap_or_default();
        let can_clone = pages.pages.len() < 2;
        if pages.pages.is_empty() {
            pages.pages.push(new_page(0));
        }
        let mut field = |id, title, trigger: &Trigger| {
            let (session, trigger) = (session.clone(), trigger.clone());
            cx.new(|cx| TriggerField::new(session, id, title, trigger, States::Other, cx))
        };
        let enable = field("enable-input", tr!("External input - Enable"), &frame.enable);
        let next = field("next-input", tr!("External input - Next page"), &pages.next);
        let previous =
            field("previous-input", tr!("External input - Previous page"), &pages.previous);
        let open = field("page-input", tr!("External input - This page"), &pages.pages[0].open);
        cx.subscribe(&open, |this, open, _: &TriggerChanged, cx| {
            this.pages.pages[this.page].open = open.read(cx).trigger().clone();
        })
        .detach();
        let count =
            number(text!("Number of pages"), pages.pages.len() as u32, 1..=MOST_PAGES, window, cx);
        cx.observe(&count, |_, _, cx| cx.notify()).detach();
        cx.subscribe_in(&count, window, |this, _, Chosen(count), window, cx| {
            this.set_count(*count as usize, window, cx);
        })
        .detach();
        let (choice, chosen) =
            choices(Vec::new(), window, cx, |this: &mut Self, page, window, cx| {
                this.show_page(page, window, cx);
            });
        let page_name = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe_in(&page_name, window, |this, field, event, window, cx| {
            if matches!(event, InputEvent::Change) {
                let name = field.read(cx).value().to_string();
                if this.pages.pages[this.page].name != name {
                    this.pages.pages[this.page].name = name;
                    this.list_pages(window, cx);
                }
            }
        })
        .detach();
        let mut this = Self {
            caption: cx.new(|cx| InputState::new(window, cx).default_value(&widget.caption)),
            session,
            id,
            frame: frame.clone(),
            on_pages: false,
            enable,
            paged: frame.pages.is_some(),
            pages,
            can_clone,
            clone: false,
            count,
            next,
            previous,
            page: 0,
            choice,
            page_name,
            open,
            _chosen: chosen,
        };
        this.show_page(0, window, cx);
        this
    }

    fn set_count(&mut self, count: usize, window: &mut Window, cx: &mut Context<Self>) {
        let pages = &mut self.pages.pages;
        pages.truncate(count);
        pages.extend((pages.len()..count).map(new_page));
        self.show_page(self.page.min(count - 1), window, cx);
    }

    fn list_pages(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pages = self.pages.pages.iter().enumerate();
        let pages = pages.map(|(value, page)| Choice { value, title: page.name.clone().into() });
        let pages = pages.collect();
        self.choice.update(cx, |field, cx| field.set_items(pages, window, cx));
        show(&self.choice, &self.page, window, cx);
        cx.notify();
    }

    fn show_page(&mut self, page: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.page = page;
        let Page { name, open } = self.pages.pages[page].clone();
        self.page_name.update(cx, |field, cx| field.set_value(name, window, cx));
        self.open.update(cx, |field, cx| field.set(open, cx));
        self.list_pages(window, cx);
    }

    fn frame(&self, cx: &App) -> Frame {
        let trigger = |field: &Entity<TriggerField>| field.read(cx).trigger().clone();
        let mut pages = self.pages.clone();
        // A number may still be in the field.
        let count = self.count.read(cx).value(cx) as usize;
        pages.pages.truncate(count);
        pages.pages.extend((pages.pages.len()..count).map(new_page));
        for (number, page) in pages.pages.iter_mut().enumerate() {
            if page.name.is_empty() {
                page.name = new_page(number).name;
            }
        }
        pages.first = pages.first.min(count as u16 - 1);
        (pages.next, pages.previous) = (trigger(&self.next), trigger(&self.previous));
        Frame {
            enable: trigger(&self.enable),
            show_header: self.frame.show_header || self.paged,
            pages: self.paged.then_some(pages),
            ..self.frame.clone()
        }
    }

    fn clones(&self, cx: &App) -> usize {
        let count = self.count.read(cx).value(cx) as usize;
        let clones = || clones(&self.session.read(cx).ahead(), self.id, count);
        if self.paged && self.can_clone && self.clone { clones() } else { 0 }
    }

    fn tick(
        &self,
        id: &'static str,
        name: &'static str,
        now: bool,
        set: fn(&mut Self, bool),
        cx: &Context<Self>,
    ) -> Checkbox {
        let set = cx.listener(move |this, on, _, cx| {
            set(this, *on);
            cx.notify();
        });
        Checkbox::new(id)
            .label(name)
            .checked(now)
            .min_h(sizes(cx).control_sm)
            .items_center()
            .on_change(set)
    }

    fn general(&self, cx: &Context<Self>) -> Div {
        let Frame { allows_widgets, allows_resizing, show_header, show_enable_button, .. } =
            self.frame;
        // Solo frames of QLC+ 4 always let them go on, and its files cannot keep anything else.
        let excludes = self.frame.solo.and_then(|solo| match solo.elsewhere {
            Elsewhere::GoesOn => None,
            Elsewhere::OnlyStartupStops => Some(true),
            Elsewhere::Stops => Some(false),
        });
        let form = v_flex()
            .pb_2()
            .gap_1()
            .child(name_line(tr!("Frame name"), &self.caption, cx))
            .child(self.tick(
                "allows-widgets",
                tr!("Accept child widgets"),
                allows_widgets,
                |this, on| this.frame.allows_widgets = on,
                cx,
            ))
            .child(self.tick(
                "allows-resizing",
                tr!("Allow resizing"),
                allows_resizing,
                |this, on| this.frame.allows_resizing = on,
                cx,
            ))
            .child(
                self.tick(
                    "show-header",
                    tr!("Show header"),
                    show_header || self.paged,
                    |this, on| this.frame.show_header = on,
                    cx,
                )
                .disabled(self.paged),
            )
            .child(self.tick(
                "show-enable-button",
                tr!("Show enable button"),
                show_enable_button,
                |this, on| this.frame.show_enable_button = on,
                cx,
            ))
            .children(self.frame.solo.map(|solo| {
                self.tick(
                    "mixing",
                    tr!("Mix sliders in playback mode"),
                    solo.mixing,
                    |this, on| {
                        if let Some(solo) = &mut this.frame.solo {
                            solo.mixing = on;
                        }
                    },
                    cx,
                )
            }))
            .children(excludes.map(|excludes| {
                self.tick(
                    "exclude-monitored",
                    tr!("Exclude monitored functions"),
                    excludes,
                    |this, on| {
                        if let Some(solo) = &mut this.frame.solo {
                            solo.elsewhere =
                                if on { Elsewhere::OnlyStartupStops } else { Elsewhere::Stops };
                        }
                    },
                    cx,
                )
            }));
        v_flex().gap_3().child(form).child(self.enable.clone())
    }

    /// What the new number of pages does to the widgets, if nobody would expect it.
    fn warning(&self, cx: &App) -> Option<(String, bool)> {
        let clones = self.clones(cx);
        if clones > MOST as usize {
            return Some((
                tr!("{clones} clones, but {most} are the most", clones, most = MOST),
                true,
            ));
        }
        let pages = if self.paged { self.count.read(cx).value(cx) as usize } else { 1 };
        let hidden = count_behind(&self.session.read(cx).ahead(), self.id, pages);
        let text = match self.paged {
            true => count!(
                hidden,
                "No page shows {count} widget then",
                "No page shows {count} widgets then"
            ),
            false => count!(
                hidden,
                "OK deletes {count} widget on the other pages",
                "OK deletes {count} widgets on the other pages"
            ),
        };
        (hidden > 0).then_some((text, false))
    }

    fn pages(&self, cx: &Context<Self>) -> Div {
        let look = colours(cx);
        let form = group(tr!("Pages"))
            .child(self.tick("paged", tr!("Enable"), self.paged, |this, on| this.paged = on, cx))
            .children(self.paged.then(|| self.count.clone()))
            .children(self.paged.then(|| {
                self.tick(
                    "clone",
                    tr!("Clone first page widgets"),
                    self.clone,
                    |this, on| this.clone = on,
                    cx,
                )
                .disabled(!self.can_clone)
            }))
            .children(self.paged.then(|| {
                self.tick(
                    "wrap",
                    tr!("Pages circular scrolling"),
                    self.pages.wrap,
                    |this, on| this.pages.wrap = on,
                    cx,
                )
            }))
            .children(self.warning(cx).map(|(text, is_wrong)| {
                let colour = if is_wrong { look.danger_ink } else { look.ink };
                div().text_sm().text_color(colour).child(text)
            }));
        let line = |name: &'static str, id: &'static str, field: AnyElement| {
            let name = div().w(LABEL).text_sm().text_color(look.ink_muted).child(name);
            h_flex().gap_2().child(name).child(div().id(id).test_support().flex_1().child(field))
        };
        let choice = Select::new(&self.choice).accessibility_label(tr!("Page"));
        let name = Input::new(&self.page_name).aria_label(tr!("Page name"));
        let shortcuts = group(tr!("Shortcuts"))
            .child(line(tr!("Page"), "page", choice.into_any_element()))
            .child(line(tr!("Page name"), "page-name", name.into_any_element()));
        let column = || v_flex().gap_3().flex_1().min_w(rems(22.0));
        h_flex()
            .items_start()
            .flex_wrap()
            .gap_3()
            .child(
                column()
                    .child(form)
                    .children(self.paged.then_some(shortcuts))
                    .children(self.paged.then(|| self.open.clone())),
            )
            .child(
                column().children(
                    [&self.next, &self.previous].into_iter().filter(|_| self.paged).cloned(),
                ),
            )
    }
}

impl Render for FrameForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = if self.on_pages { self.pages(cx) } else { self.general(cx) };
        let tabs = TabBar::new("frame-tabs")
            .segmented()
            .selected_index(self.on_pages.into())
            .children([tr!("General"), tr!("Pages")])
            .on_click(cx.listener(|this, open: &usize, _, cx| {
                this.on_pages = *open == 1;
                cx.notify();
            }));
        // As high for each tab, so that the tabs and buttons stay where they are.
        v_flex().gap_3().child(h_flex().child(tabs)).child(tab_page(page, window))
    }
}

impl Console {
    pub(super) fn ask_about_frame(
        &mut self,
        id: WidgetId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let session = self.session.clone();
        let show = session.read(cx).ahead();
        let Some(widget) = show.console.get(&id) else { return };
        let Some(frame) = widget.frame() else { return };
        self.has_asked = true;
        let form = cx.new(|cx| FrameForm::new(session, id, widget, frame, window, cx));
        let (shown, caption) = (form.clone(), form.read(cx).caption.clone());
        let this = cx.weak_entity();
        let title = tr!("Frame properties: {names}", names = names(&show, &[id]));
        ask(title, form, tr!("OK"), PROPERTIES, window, cx, move |_, cx| {
            let form = shown.read(cx);
            let clones = form.clones(cx);
            if clones > MOST as usize {
                return false;
            }
            let caption = form.caption.read(cx).value().to_string();
            let frame = form.frame(cx);
            // The console may be closed by now.
            _ = this.update(cx, |this, cx| {
                let show = &this.session.read(cx).ahead();
                let commands = change_frame(show, id, &caption, &frame, clones > 0);
                let label = tr!("Properties: {names}", names = names(show, &[id]));
                this.edit(label, commands, cx);
            });
            true
        });
        caption.update(cx, |caption, cx| {
            caption.focus(window, cx);
            caption.select_all(window, cx);
        });
    }
}
