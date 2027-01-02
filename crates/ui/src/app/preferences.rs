//! The settings on a page of their own, in the modern look. What is chosen there counts at once.

use gpui_kit::component::Selectable as _;
use qlcrs_language::{text, tr, translate};

use super::languages::LanguageForm;
use super::*;
use crate::agents::AgentForm;
use crate::console::{Changed, Console, Settings as ConsoleSettings};
use crate::functions::inspector::segments;
use crate::shared::panel::panel;
use crate::shared::spot::{Spot, Spotted as _};
use crate::theme::change_skin;

/// Of the list on the left.
const LIST: Rems = rems(18.0);
/// Longer lines are hard to read.
const TEXT: Rems = rems(40.0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Chapter {
    Console,
    Pads,
    Agents,
    Look,
    Language,
    About,
}

impl Chapter {
    const OF_SHOW: &[Self] = &[Self::Console, Self::Pads, Self::Agents];
    const OF_COMPUTER: &[Self] = &[Self::Look, Self::Language, Self::About];

    /// The id and the name.
    fn names(self) -> (&'static str, &'static str) {
        match self {
            Self::Console => ("settings-console", text!("Virtual Console")),
            Self::Pads => ("settings-pads", text!("Pads")),
            Self::Agents => ("settings-agents", text!("Agents")),
            Self::Look => ("settings-look", text!("Look")),
            Self::Language => ("settings-language", text!("Language")),
            Self::About => ("settings-about", text!("About QLCrs")),
        }
    }
}

pub(super) struct Preferences {
    session: Entity<Session>,
    console: Entity<Console>,
    chapter: Chapter,
    /// Made again when somebody else changes the same in the show.
    of_console: Entity<ConsoleSettings>,
    kept: Subscription,
    agents: Entity<AgentForm>,
    language: Entity<LanguageForm>,
    focus: FocusHandle,
}

/// The user is done.
pub(super) struct Closed;

impl EventEmitter<Closed> for Preferences {}

/// Another language was chosen.
pub(super) struct Spoken(pub Entity<LanguageForm>);

impl EventEmitter<Spoken> for Preferences {}

impl Preferences {
    fn new(
        session: Entity<Session>,
        console: Entity<Console>,
        chapter: Chapter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (of_console, kept) = Self::ask(&console, window, cx);
        let agents = cx.new(|cx| AgentForm::new(session.clone(), cx));
        cx.observe(&agents, |_, agents, cx| agents.update(cx, |agents, cx| agents.take(cx)))
            .detach();
        let language = cx.new(LanguageForm::new);
        cx.observe(&language, |_, language, cx| cx.emit(Spoken(language))).detach();
        cx.observe_in(&session, window, |this, _, window, cx| this.follow(window, cx)).detach();
        let focus = cx.focus_handle();
        Self { session, console, chapter, of_console, kept, agents, language, focus }
    }

    fn ask(
        console: &Entity<Console>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Entity<ConsoleSettings>, Subscription) {
        let form = console.update(cx, |console, cx| console.settings(window, cx));
        let kept = cx.subscribe(&form, |this, form, _: &Changed, cx| {
            this.keep(&form, cx);
        });
        (form, kept)
    }

    fn keep(&self, form: &Entity<ConsoleSettings>, cx: &mut Context<Self>) {
        self.console.update(cx, |console, cx| console.keep_settings(form, cx));
    }

    pub(super) fn finish_typing(&self, cx: &mut Context<Self>) {
        // While the show is operated, it refuses them.
        if self.is_open(Chapter::Console, cx) {
            self.keep(&self.of_console, cx);
        }
    }

    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.console.read(cx).is_up_to_date(&self.of_console, cx) {
            (self.of_console, self.kept) = Self::ask(&self.console, window, cx);
        }
        if !self.is_open(self.chapter, cx) {
            self.chapter = Chapter::Look;
        }
        cx.notify();
    }

    pub(super) fn chapter(&self) -> Chapter {
        self.chapter
    }

    /// The show cannot be changed while it is operated.
    fn is_open(&self, chapter: Chapter, cx: &gpui_kit::App) -> bool {
        let operating = self.session.read(cx).now().live.operating;
        !(operating && matches!(chapter, Chapter::Console | Chapter::Pads))
    }

    fn list(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let has_agents = are_known(self.session.read(cx));
        let colours = colours(cx);
        let title =
            |name| div().px_2().pt_3().pb_1().text_xs().text_color(colours.ink_muted).child(name);
        let line = |&chapter: &Chapter| {
            let (id, name) = chapter.names();
            let is_shown = self.chapter == chapter;
            Button::new(id)
                .ghost()
                .toggled(is_shown)
                .disabled(!self.is_open(chapter, cx))
                .accessibility_label(translate(name))
                .w_full()
                .justify_start()
                // The kit would let the pointer hide which one is shown.
                .selected(is_shown)
                .when(is_shown, |line| line.bg(colours.edit_soft))
                .child(div().w_full().truncate().child(translate(name)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.chapter = chapter;
                    cx.notify();
                }))
                .into_any_element()
        };
        let of_show = Chapter::OF_SHOW.iter();
        let of_show = of_show.filter(|chapter| has_agents || **chapter != Chapter::Agents);
        v_flex()
            .w(LIST)
            .flex_shrink_0()
            .p_2()
            .border_r_1()
            .border_color(colours.line)
            .bg(colours.surface)
            .child(title(tr!("This show")))
            .children(of_show.map(line))
            .child(title(tr!("This computer")))
            .children(Chapter::OF_COMPUTER.iter().map(line))
    }

    fn look(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let options =
            |names: [(&'static str, &'static str); 2]| names.map(|(id, name)| (id.into(), name));
        let looks = options([("look-modern", text!("Modern")), ("look-classic", text!("Classic"))]);
        let shades = options([("colours-dark", text!("Dark")), ("colours-light", text!("Light"))]);
        let is_dark = cx.theme().is_dark();
        let look = segments("looks", tr!("Look"), looks, Some(0), cx, |_, index, cx| {
            if index == 1 {
                change_skin(Skin::Classic, cx);
                // There, they are in dialogs.
                cx.emit(Closed);
            }
        });
        let shade = usize::from(!is_dark);
        let shade =
            segments("shades", tr!("Colors"), shades, Some(shade), cx, move |_, index, cx| {
                if (index == 0) != is_dark {
                    theme::toggle(cx);
                }
            });
        v_flex().w(sizes(cx).inspector).gap_4().child(look).child(shade)
    }
}

impl Render for Preferences {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let name = translate(self.chapter.names().1);
        let content = match self.chapter {
            Chapter::Console => self.of_console.read(cx).console().into_any_element(),
            Chapter::Pads => self.of_console.read(cx).pads().into_any_element(),
            Chapter::Agents => self.agents.clone().into_any_element(),
            Chapter::Look => self.look(cx).into_any_element(),
            Chapter::Language => self.language.clone().into_any_element(),
            Chapter::About => {
                v_flex().max_w(TEXT).gap_3().children(super::help::about()).into_any_element()
            }
        };
        let close = Button::new("close-settings")
            .ghost()
            .icon(IconName::X)
            .tooltip(tr!("Close"))
            .on_click(cx.listener(|_, _, _, cx| cx.emit(Closed)));
        let head = h_flex()
            .flex_shrink_0()
            .px_4()
            .py_2()
            .border_b_1()
            .border_color(colours(cx).line)
            .child(div().flex_1().font_semibold().child(name))
            .child(close);
        let content = div()
            .id("settings-chapter")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(div().p_4().child(content));
        h_flex()
            .spot(Spot::Settings)
            .id("preferences")
            .test_support()
            .track_focus(&self.focus)
            .size_full()
            .items_stretch()
            .gap(sizes(cx).page_gap)
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.emit(Closed);
                }
            }))
            .child(panel(self.list(cx), cx).w(LIST).flex_shrink_0())
            .child(panel(v_flex().size_full().child(head).child(content), cx).flex_1().min_w_0())
    }
}

impl App {
    pub(super) fn show_settings(
        &mut self,
        chapter: Chapter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_menu(cx);
        self.finish_typing(cx);
        self.close_topics(cx);
        let (session, console) = (self.session.clone(), self.console.read(cx).shown().clone());
        let settings = cx.new(|cx| Preferences::new(session, console, chapter, window, cx));
        cx.subscribe_in(&settings, window, |this, _, _: &Closed, window, cx| {
            this.close_settings(cx);
            this.focus_page(window, cx);
        })
        .detach();
        cx.subscribe_in(&settings, window, |this, _, spoken: &Spoken, window, cx| {
            this.take_language(&spoken.0, window, cx);
        })
        .detach();
        settings.read(cx).focus.clone().focus(window, cx);
        self.settings = Some(settings);
        cx.notify();
    }

    pub(super) fn close_settings(&mut self, cx: &mut Context<Self>) {
        if let Some(settings) = self.settings.take() {
            settings.update(cx, |settings, cx| settings.finish_typing(cx));
            cx.notify();
        }
    }
}
