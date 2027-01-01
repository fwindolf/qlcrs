//! An area in a window of its own, as QLC+ 4 opens it with a double click on its tab. It talks to the engine by
//! itself, so what an area shows or has selected does not depend on the main window.

use std::collections::BTreeSet;

use gpui_kit::*;
use qlcrs_api::Request;
use qlcrs_core::FunctionId;
use qlcrs_language::{tr, translate};

use super::{App, Page};
use crate::launch::Launch;
use crate::session::Session;

const SIZE: Size<Pixels> = size(px(1000.0), px(700.0));
const SMALLEST: Size<Pixels> = size(px(720.0), px(480.0));

/// The functions in the list, and the show on the timeline.
type Selected = (BTreeSet<FunctionId>, Option<FunctionId>);

/// A window of this program and what is in it.
#[derive(Clone)]
pub(super) struct Place {
    pub(super) window: AnyWindowHandle,
    pub(super) app: WeakEntity<App>,
}

impl Place {
    /// Later, because the windows can ask something of each other at the same time.
    pub(super) fn then(
        self,
        cx: &mut gpui_kit::App,
        act: impl FnOnce(&mut App, &mut Window, &mut Context<App>) + 'static,
    ) {
        cx.defer(move |cx| {
            // It may be closed by now.
            _ = self.window.update(cx, |_, window, cx| {
                _ = self.app.update(cx, |app, cx| act(app, window, cx));
            });
        });
    }
}

impl App {
    /// Only this area, without what belongs to the whole show.
    fn alone(
        session: Entity<Session>,
        (page, main): (Page, Place),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut app = Self::build(session, page, window, cx);
        app.main = Some(main);
        let this = cx.weak_entity();
        window.on_window_should_close(cx, move |_, cx| {
            _ = this.update(cx, |this, cx| this.let_go(cx));
            true
        });
        // The main window can end the program, and must know before whether there are unsaved changes.
        cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.finish_typing(cx);
            }
        })
        .detach();
        app.show_page(page, window, cx);
        app
    }

    /// Before an area goes away, with its window or to another one.
    pub(super) fn let_go(&mut self, cx: &mut Context<Self>) {
        self.finish_typing(cx);
        self.console.update(cx, |console, cx| console.let_go(cx));
        self.desk.update(cx, |desk, cx| desk.let_go(cx));
    }

    pub(super) fn is_detached(&self, page: Page) -> bool {
        self.detached.iter().any(|(other, _)| *other == page)
    }

    /// Brings the window of an area to the front, if it has one.
    pub(super) fn show_detached(&self, page: Page, cx: &mut Context<Self>) -> bool {
        let window = self.detached.iter().find(|(other, _)| *other == page);
        if let Some((_, Some(Place { window, .. }))) = window {
            // One that closes right now is taken off the list by itself.
            _ = window.update(cx, |_, window, _| window.activate_window());
        }
        window.is_some()
    }

    /// The main window goes on with the area beside it, and always keeps one.
    /// Without bounds, its window goes to the middle of the screen.
    pub(super) fn detach(
        &mut self,
        page: Page,
        bounds: Option<WindowBounds>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let selected = self.selected(cx);
        self.detach_with(selected, page, bounds, window, cx);
    }

    /// The same, but the new window shows other functions or another show.
    fn detach_with(
        &mut self,
        selected: Selected,
        page: Page,
        bounds: Option<WindowBounds>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = Page::ALL.iter().position(|other| *other == page).unwrap_or_default();
        let (before, after) = Page::ALL.split_at(at);
        let mut others = after.iter().skip(1).chain(before.iter().rev());
        let next = others.find(|other| !self.is_detached(**other));
        let Some(&next) = next.filter(|_| !self.is_detached(page)) else { return };
        self.let_go(cx);
        if self.page == page {
            self.show_page(next, window, cx);
        }
        self.detached.push((page, None));
        let main = self.own.clone();
        // Two engines could start at once after one has ended.
        let launch = Launch { only_joins: true, ..self.session.read(cx).launch.clone() };
        let options = WindowOptions {
            window_bounds: bounds.or_else(|| Some(WindowBounds::centered(None, SIZE, cx))),
            window_min_size: Some(SMALLEST),
            titlebar: Some(TitlebarOptions {
                title: Some(translate(page.look().0).into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let opening = gpui_kit::open_window(options, cx, move |window, cx| {
            window.observe_window_appearance(|_, cx| crate::theme::apply(cx)).detach();
            let session = cx.new(|cx| Session::new(launch, None, cx));
            cx.new(|cx| {
                let app = Self::alone(session, (page, main), window, cx);
                app.bring(selected, window, cx);
                app
            })
        });
        cx.spawn(async move |this, cx| {
            let opened = opening.await;
            let window = opened.as_ref().ok().map(|(window, _)| *window);
            let kept = this.update(cx, |this, cx| match opened {
                Ok((window, view)) => {
                    let place = Place { window, app: view.downgrade() };
                    let places = this.detached.iter_mut();
                    places
                        .filter(|(other, _)| *other == page)
                        .for_each(|it| it.1 = Some(place.clone()));
                    cx.observe_release(&view, move |this, app, cx| {
                        let (functions, show) = app.selected(cx);
                        this.attach(page, cx);
                        this.own.clone().then(cx, move |this, window, cx| match page {
                            Page::Functions => this.functions.update(cx, |page, cx| {
                                page.bring(functions, window, cx);
                            }),
                            Page::Shows => {
                                this.shows.update(cx, |page, cx| page.bring(show, window, cx));
                            }
                            _ => {}
                        });
                    })
                    .detach();
                }
                Err(error) => {
                    this.attach(page, cx);
                    this.session.update(cx, |session, cx| {
                        session.tell(tr!("The window could not be opened: {error}", error), cx);
                    });
                }
            });
            // The main window was closed in between.
            if let (Err(_), Some(window)) = (kept, window) {
                _ = window.update(cx, |_, window, _| window.remove_window());
            }
        })
        .detach();
        cx.notify();
    }

    /// Does something with the main window, which this can be.
    pub(super) fn in_main(
        &mut self,
        cx: &mut Context<Self>,
        act: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        self.main.as_ref().unwrap_or(&self.own).clone().then(cx, act);
    }

    /// The same, once the engine has the edits of this window.
    pub(super) fn after_edits(
        &mut self,
        cx: &mut Context<Self>,
        act: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        if self.main.is_none() {
            return self.in_main(cx, act);
        }
        self.finish_typing(cx);
        // It answers in the order of the questions.
        let asked = Request::StageValues;
        let answer = self.session.update(cx, |session, cx| session.question(asked, cx));
        cx.spawn(async move |this, cx| {
            if answer.await.is_ok() {
                // The window may be closed by now.
                _ = this.update(cx, |this, cx| this.in_main(cx, act));
            }
        })
        .detach();
    }

    /// Takes the light of all editors away, in every window.
    pub(super) fn go_blind(&mut self, cx: &mut Context<Self>) {
        self.functions.update(cx, |functions, cx| functions.go_blind(cx));
        self.shows.update(cx, |shows, cx| shows.go_blind(cx));
        for place in self.detached.iter().filter_map(|(_, place)| place.clone()) {
            place.then(cx, |app, _, cx| app.go_blind(cx));
        }
    }

    pub(super) fn selected(&self, cx: &gpui_kit::App) -> Selected {
        (self.functions.read(cx).selected(), self.shows.read(cx).chosen())
    }

    pub(super) fn bring(
        &self,
        (functions, show): Selected,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.functions.update(cx, |page, cx| page.bring(functions, window, cx));
        self.shows.update(cx, |page, cx| page.bring(show, window, cx));
    }

    /// Opens functions in the window of that area, which appears if it isn't there.
    pub(super) fn edit_beside(
        &mut self,
        functions: BTreeSet<FunctionId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.show_detached(Page::Functions, cx) {
            let places = self.detached.iter().filter(|(page, _)| *page == Page::Functions);
            for place in places.filter_map(|(_, place)| place.clone()) {
                let functions = functions.clone();
                place.then(cx, |app, window, cx| {
                    app.functions.update(cx, |page, cx| page.bring(functions, window, cx));
                });
            }
            return;
        }
        if self.page == Page::Functions {
            return self.functions.update(cx, |page, cx| page.bring(functions, window, cx));
        }
        let selected = (functions, self.selected(cx).1);
        self.detach_with(selected, Page::Functions, None, window, cx);
    }

    fn attach(&mut self, page: Page, cx: &mut Context<Self>) {
        self.detached.retain(|(other, _)| *other != page);
        cx.notify();
    }

    /// The areas that have their own window, and where these are.
    pub(super) fn places(&self, cx: &mut Context<Self>) -> Vec<(Page, Option<WindowBounds>)> {
        let bounds = |place: &Place, cx: &mut Context<Self>| {
            place.window.update(cx, |_, window, _| window.window_bounds()).ok()
        };
        let places = self.detached.iter();
        places.map(|(page, place)| (*page, place.as_ref().and_then(|it| bounds(it, cx)))).collect()
    }

    /// Without the main window, they would keep the program running.
    pub(super) fn close_detached(&mut self, cx: &mut Context<Self>) {
        for (_, place) in std::mem::take(&mut self.detached) {
            // The user may have closed it.
            _ = place.map(|place| place.window.update(cx, |_, window, _| window.remove_window()));
        }
    }
}
