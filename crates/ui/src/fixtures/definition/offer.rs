//! Helps the user to give a type to everybody who uses QLC+.

use std::sync::Arc;

use gpui_kit::component::v_flex;
use gpui_kit::*;
use qlcrs_api::{Answer, Request};
use qlcrs_core::FixtureDef;
use qlcrs_language::{count, heard, tr};

use crate::fixtures::online::problem_line;
use crate::session::Session;
use crate::shared::dialog::ask_when;
use crate::theme::colours;

/// In rems.
const WIDTH: f32 = 38.0;

struct Offer {
    session: Entity<Session>,
    def: Arc<FixtureDef>,
    /// What has to be done before.
    missing: Vec<SharedString>,
    is_opening: bool,
    /// Why the page did not open.
    problem: Option<SharedString>,
    focus: FocusHandle,
    _opens: Task<()>,
}

impl Offer {
    fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        (self.is_opening, self.problem) = (true, None);
        let request = Request::OfferType(self.def.clone());
        let answer =
            self.session.update(cx, |session, cx| session.question_from_window(request, cx));
        self._opens = cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await;
            _ = this.update(cx, |this, cx| {
                this.is_opening = false;
                cx.notify();
                match answer {
                    // The window stays, because it says what to do there.
                    Ok(Answer::Offer { page, content }) => {
                        cx.write_to_clipboard(ClipboardItem::new_string(content));
                        cx.open_url(&page);
                    }
                    other => this.problem = other.err().map(SharedString::from),
                }
            });
        });
        cx.notify();
    }
}

impl Render for Offer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = colours(cx);
        let content = v_flex().track_focus(&self.focus).gap_3();
        if !self.missing.is_empty() {
            let list = v_flex().id("missing").max_h(rems(18.0)).overflow_y_scroll().gap_1();
            let rows = self.missing.iter().map(|it| {
                let row = div().id(it.clone()).test_support();
                row.child(it.clone())
            });
            return content
                .child(tr!("QLC+ only takes complete types. Add this first:"))
                .child(list.children(rows));
        }
        let (channels, modes) = (self.def.channels.len(), self.def.modes.len());
        let about = tr!(
            "{channels}, {modes}, by {author}",
            channels = count!(channels, "{count} channel", "{count} channels"),
            modes = count!(modes, "{count} mode", "{count} modes"),
            author = self.def.author
        );
        let about = div().text_sm().text_color(look.ink_muted).child(about);
        content
            .child(v_flex().child(self.def.title()).child(about))
            .child(
                tr!("Open GitHub, which also copies the file. Replace everything in the large field there with \
                 it, and propose it with your own account. Everybody can see it then."),
            )
            .children(self.problem.as_ref().map(|it| problem_line("offer-problem", it, cx)))
    }
}

/// Opens the window. Nothing is sent from here.
pub fn offer(session: Entity<Session>, def: FixtureDef, window: &mut Window, cx: &mut App) {
    let missing = def.missing_for_qlc().iter().map(|it| heard(it).into()).collect();
    let focus = cx.focus_handle();
    let offer = cx.new(|_| Offer {
        session,
        def: def.into(),
        missing,
        is_opening: false,
        problem: None,
        focus: focus.clone(),
        _opens: Task::ready(()),
    });
    let (opens, filled) = (offer.clone(), offer.clone());
    let ready = move |cx: &App| {
        let offer = filled.read(cx);
        offer.missing.is_empty() && !offer.is_opening
    };
    let width = rems(WIDTH).to_pixels(window.rem_size());
    let action = (tr!("Open GitHub"), ready);
    ask_when(tr!("Offer to QLC+"), offer, action, width, window, cx, move |window, cx| {
        opens.update(cx, |offer, cx| {
            if offer.missing.is_empty() && !offer.is_opening {
                offer.open(window, cx);
            }
        });
        // The user closes it.
        false
    });
    focus.focus(window, cx);
}
