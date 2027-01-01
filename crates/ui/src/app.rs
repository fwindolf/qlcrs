//! The window, arranged as QLC+ 4: what affects the whole show on top, the areas as tabs at the
//! bottom.

mod saving;
#[cfg(test)]
mod tests;

use std::path::PathBuf;

use gpui_kit::assets::IconName;
use gpui_kit::base::TOP_PRIORITY;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState, SliderValue};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, Sizable as _, StyledExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_api::Request;
use qlcrs_core::LiveAction;

use self::saving::{ask_to_save, may_close, save};
use crate::console::{self, Console};
use crate::devices::{Devices, problems};
use crate::fixtures::Fixtures;
use crate::functions::{Functions, NewFunction};
use crate::icons::QlcIcon;
use crate::session::{Losses, Session, Status};
use crate::shared::dialog::choose;
use crate::shared::parts::{divider, empty, focus_ring, number, tool};
use crate::theme::{colours, sizes};
use crate::{launch, main_key, theme};

actions!(
    qlcrs,
    [
        OpenProject,
        SaveProject,
        SaveProjectAs,
        Undo,
        Redo,
        SwitchMode,
        StopAll,
        SwitchFullScreen,
        Quit
    ]
);

/// The shortcuts that work on every page.
pub fn bindings() -> Vec<KeyBinding> {
    let everywhere = Some("QLCrs");
    vec![
        KeyBinding::new(main_key!("o"), OpenProject, None),
        KeyBinding::new(main_key!("s"), SaveProject, everywhere),
        KeyBinding::new(main_key!("shift-s"), SaveProjectAs, everywhere),
        KeyBinding::new(main_key!("z"), Undo, everywhere),
        KeyBinding::new(main_key!("shift-z"), Redo, everywhere),
        KeyBinding::new(main_key!("f12"), SwitchMode, everywhere),
        KeyBinding::new(main_key!("f11"), SwitchFullScreen, everywhere),
        // Also while a dialog has the focus.
        KeyBinding::new(main_key!("shift-escape"), StopAll, None),
        KeyBinding::new(main_key!("q"), Quit, None),
    ]
}

/// Below this width, the top bar has no room for the words "Grand master".
const ROOMY: Pixels = px(1040.0);

/// In milliseconds, as QLC+ offers them.
const FADES: [(u32, &str); 4] = [
    (1000, "Fade 1 second and stop"),
    (5000, "Fade 5 seconds and stop"),
    (10_000, "Fade 10 seconds and stop"),
    (30_000, "Fade 30 seconds and stop"),
];

/// The areas in the order of QLC+.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Fixtures,
    Functions,
    Shows,
    Console,
    Desk,
    Devices,
}

impl Page {
    const ALL: [Self; 6] =
        [Self::Fixtures, Self::Functions, Self::Shows, Self::Console, Self::Desk, Self::Devices];

    fn look(self) -> (&'static str, QlcIcon) {
        match self {
            Self::Fixtures => ("Fixtures", QlcIcon::Fixture),
            Self::Functions => ("Functions", QlcIcon::Function),
            Self::Shows => ("Shows", QlcIcon::Show),
            Self::Console => ("Virtual Console", QlcIcon::Console),
            Self::Desk => ("Simple Desk", QlcIcon::Desk),
            Self::Devices => ("Inputs/Outputs", QlcIcon::InputOutput),
        }
    }

    fn is_built(self) -> bool {
        matches!(self, Self::Fixtures | Self::Functions | Self::Console | Self::Devices)
    }
}

pub struct App {
    session: Entity<Session>,
    page: Page,
    fixtures: Entity<Fixtures>,
    functions: Entity<Functions>,
    console: Entity<Console>,
    devices: Entity<Devices>,
    grand_master: Entity<SliderState>,
    details_open: bool,
    focus: FocusHandle,
}

impl App {
    pub fn new(session: Entity<Session>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let grand_master =
            cx.new(|_| SliderState::new().min(0.0).max(255.0).step(1.0).default_value(255.0));
        cx.subscribe(&grand_master, |this, _, event: &SliderEvent, cx| {
            if let SliderEvent::Change(SliderValue::Single(value)) = event {
                this.act(LiveAction::GrandMaster(*value as u8), cx);
            }
        })
        .detach();
        cx.observe_in(&session, window, |this, session, window, cx| {
            let value = f32::from(session.read(cx).now().live.grand_master);
            this.grand_master.update(cx, |slider, cx| {
                // Another client can move it too.
                if slider.value() != SliderValue::Single(value) {
                    slider.set_value(value, window, cx);
                }
            });
            cx.notify();
        })
        .detach();
        let app = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            let session = app.update(cx, |this, cx| {
                this.finish_typing(cx);
                this.session.clone()
            });
            session.is_ok_and(|session| may_close(&session, window, cx))
        });
        // Dialogs are beside the page, so its shortcuts don't reach from there.
        let app = cx.weak_entity();
        gpui_kit::App::on_action(cx, move |_: &StopAll, cx| {
            // The window may be closed by now.
            _ = app.update(cx, |this, cx| this.act(LiveAction::StopAll { fade_out: 0 }, cx));
        });
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        Self {
            page: Page::Functions,
            fixtures: cx.new(|cx| Fixtures::new(session.clone(), window, cx)),
            functions: cx.new(|cx| Functions::new(session.clone(), window, cx)),
            console: cx.new(|cx| Console::new(session.clone(), window, cx)),
            devices: cx.new(|cx| Devices::new(session.clone(), cx)),
            session,
            grand_master,
            details_open: false,
            focus,
        }
    }

    #[cfg(test)]
    pub fn page(&self) -> Page {
        self.page
    }

    /// Takes what is typed into a field right now, before something depends on it.
    fn finish_typing(&mut self, cx: &mut Context<Self>) {
        self.functions.update(cx, |functions, cx| functions.finish_typing(cx));
        self.fixtures.update(cx, |fixtures, cx| fixtures.finish_typing(cx));
    }

    /// Undo and redo, after what is still on its way, because that is the last edit.
    fn go_back(&mut self, request: Request, cx: &mut Context<Self>) {
        self.finish_typing(cx);
        self.ask(request, cx);
    }

    pub fn show_page(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.page = page;
        self.functions.update(cx, |functions, cx| {
            functions.show_on_stage(page == Page::Functions, cx);
        });
        if page != Page::Console {
            self.console.update(cx, |console, cx| console.let_go(cx));
        }
        match page {
            Page::Functions => {
                self.functions.update(cx, |functions, cx| functions.focus(window, cx));
            }
            Page::Fixtures => self.fixtures.update(cx, |fixtures, cx| fixtures.focus(window, cx)),
            _ => self.focus.focus(window, cx),
        }
        self.session.update(cx, |session, cx| session.watch(page == Page::Fixtures, cx));
        cx.notify();
    }

    fn act(&mut self, action: LiveAction, cx: &mut Context<Self>) {
        let operating = self.session.read(cx).now().live.operating;
        if operating && matches!(action, LiveAction::StopAll { .. }) {
            // In a show, all means all.
            self.functions.update(cx, |functions, cx| functions.go_blind(cx));
        }
        self.session.update(cx, |session, cx| session.act(action, cx));
    }

    fn ask(&mut self, request: Request, cx: &mut Context<Self>) {
        self.session.update(cx, |session, cx| session.ask(request, cx));
    }

    /// Not while the show is operated, as in QLC+.
    fn choose_project(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.session.read(cx).now().live.operating {
            return;
        }
        self.finish_typing(cx);
        let asked = ask_to_save(&self.session, window, cx);
        cx.spawn(async move |this, cx| {
            if asked.await {
                // The window may be closed by now.
                _ = this.update(cx, |this, cx| {
                    this.choose(false, "Open a QLC+ project", cx, |session, path, cx| {
                        session.open(path, cx);
                    });
                });
            }
        })
        .detach();
    }

    fn save(&mut self, as_new: bool, cx: &mut Context<Self>) {
        self.finish_typing(cx);
        save(&self.session, as_new, cx).detach();
    }

    /// Ending to operate stops the show, so it is never done by a slip.
    fn switch_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let live = &self.session.read(cx).now().live;
        if !live.operating || live.active.is_empty() {
            let operating = live.operating;
            return self.act(LiveAction::Operate(!operating), cx);
        }
        let answer = choose(
            "Functions are still running",
            Some("Design mode stops them."),
            (&["Stop and design", "Cancel"], 1),
            window,
            cx,
        );
        cx.spawn(async move |this, cx| {
            if answer.await == Ok(0) {
                // The window may be closed by now.
                _ = this.update(cx, |this, cx| this.act(LiveAction::Operate(false), cx));
            }
        })
        .detach();
    }

    fn choose_resources(&mut self, cx: &mut Context<Self>) {
        self.choose(true, "Choose the folder of QLC+", cx, |session, path, cx| {
            session.use_resources(path, cx)
        });
    }

    fn choose(
        &mut self,
        directories: bool,
        prompt: &'static str,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Session, PathBuf, &mut Context<Session>) + 'static,
    ) {
        let options = PathPromptOptions {
            files: !directories,
            directories,
            multiple: false,
            prompt: Some(prompt.into()),
        };
        let chosen = cx.prompt_for_paths(options);
        let session = self.session.clone();
        cx.spawn(async move |_, cx| {
            if let Ok(Ok(Some(paths))) = chosen.await
                && let Some(path) = paths.into_iter().next()
            {
                session.update(cx, |session, cx| then(session, path, cx));
            }
        })
        .detach();
    }

    fn tabs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let colours = colours(cx);
        let waiting = problems(self.session.read(cx).now());
        let tab = |page: Page| {
            let on = self.page == page;
            let (label, icon) = page.look();
            let tab = h_flex()
                .id(label)
                .role(Role::Tab)
                .aria_label(match (page, waiting) {
                    (Page::Devices, 1..) => format!("{label}, needs attention: {waiting}"),
                    _ => label.into(),
                })
                .aria_selected(on)
                .test_support()
                .h(sizes().control)
                .px_3()
                .gap_2()
                .rounded(theme.radius)
                .text_sm()
                .text_color(if on { colours.edit_ink } else { colours.ink_muted })
                .when(on, |tab| tab.bg(colours.edit_soft))
                .child(icon.image())
                .child(label)
                .when(page == Page::Devices && waiting > 0, |tab| {
                    let sign = Icon::new(IconName::TriangleAlert).xsmall();
                    tab.child(sign.text_color(colours.danger_ink))
                });
            if !page.is_built() {
                return tab
                    .opacity(0.45)
                    .tooltip(|window, cx| Tooltip::new("Not in QLCrs yet").build(window, cx));
            }
            tab.tab_index(0)
                .when(!on, |tab| tab.hover(|style| style.bg(theme.muted)))
                .focus_visible(|style| style.shadow(focus_ring(cx)))
                .on_click(cx.listener(move |this, _, window, cx| this.show_page(page, window, cx)))
        };
        h_flex()
            .h(sizes().bar)
            .flex_shrink_0()
            .px_2()
            .gap_1()
            .border_t_1()
            .border_color(theme.border)
            .bg(theme.sidebar)
            .children(Page::ALL.map(tab))
            .child(div().flex_1())
            .child(
                Button::new("theme")
                    .ghost()
                    .icon(if theme.is_dark() { IconName::Sun } else { IconName::Moon })
                    .tooltip(if theme.is_dark() { "Light colours" } else { "Dark colours" })
                    .on_click(|_, _, cx| theme::toggle(cx)),
            )
    }

    fn bar(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let session = self.session.read(cx);
        let now = session.now();
        let connected = session.status == Status::Connected;
        let operating = now.live.operating;
        let project = now.project.as_deref().and_then(|path| path.file_stem());
        let name = project.map_or("QLCrs".into(), |name| name.to_string_lossy().into_owned());
        let undo =
            now.history.undo.as_ref().map_or("Nothing to undo".into(), |l| format!("Undo: {l}"));
        let redo =
            now.history.redo.as_ref().map_or("Nothing to redo".into(), |l| format!("Redo: {l}"));
        h_flex()
            .h(sizes().bar)
            .flex_shrink_0()
            .px_2()
            .gap_1()
            .border_b_1()
            .border_color(theme.border)
            .bg(theme.title_bar)
            .child(
                tool("open", QlcIcon::Open, "Open", connected && !operating)
                    .loading(session.is_opening())
                    .on_click(cx.listener(|this, _, window, cx| this.choose_project(window, cx))),
            )
            .child(
                tool("save", QlcIcon::Save, "Save", connected)
                    .loading(session.is_saving())
                    .on_click(cx.listener(|this, _, _, cx| this.save(false, cx))),
            )
            .child(
                tool("save-as", QlcIcon::SaveAs, "Save as…", connected)
                    .on_click(cx.listener(|this, _, _, cx| this.save(true, cx))),
            )
            .child(divider(cx))
            .child(
                Button::new("undo")
                    .ghost()
                    .icon(IconName::Undo2)
                    .tooltip(undo)
                    .disabled(!connected || now.history.undo.is_none())
                    .on_click(cx.listener(|this, _, _, cx| this.go_back(Request::Undo, cx))),
            )
            .child(
                Button::new("redo")
                    .ghost()
                    .icon(IconName::Redo2)
                    .tooltip(redo)
                    .disabled(!connected || now.history.redo.is_none())
                    .on_click(cx.listener(|this, _, _, cx| this.go_back(Request::Redo, cx))),
            )
            .child(divider(cx))
            .child(
                tool("full-screen", QlcIcon::FullScreen, "Full screen", true)
                    .on_click(|_, window, _| window.toggle_fullscreen()),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .px_2()
                    .gap_2()
                    .child(div().min_w_0().truncate().font_semibold().child(name))
                    .when(session.has_unsaved(), |line| {
                        let text = div().id("unsaved").test_support().flex_shrink_0().text_sm();
                        line.child(text.text_color(theme.muted_foreground).child("Not saved"))
                    }),
            )
            .child(within_reach(self.master(window, cx), window.has_active_dialog(cx), cx))
            .children(self.emergency(window, cx))
            .child(divider(cx))
            .child(
                Button::new("mode")
                    .ghost()
                    .h(sizes().control_lg)
                    // As wide as the longer word.
                    .w(rems(7.5))
                    .accessibility_label(match operating {
                        true => "Switch to design mode",
                        false => "Switch to operate mode",
                    })
                    .child(match operating {
                        true => QlcIcon::Design.image(),
                        false => QlcIcon::Operate.image(),
                    })
                    .child(if operating { "Design" } else { "Operate" })
                    .disabled(!connected)
                    .on_click(cx.listener(|this, _, window, cx| this.switch_mode(window, cx))),
            )
    }

    fn master(&self, window: &Window, cx: &gpui_kit::App) -> impl IntoElement + use<> {
        let session = self.session.read(cx);
        let connected = session.status == Status::Connected;
        let master = f32::from(session.now().live.grand_master) / 255.0 * 100.0;
        let roomy = window.viewport_size().width >= ROOMY;
        h_flex()
            .gap_2()
            .mr_2()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .when(roomy, |line| line.child("Grand master"))
            .child(
                div()
                    .id("grand-master")
                    .test_support()
                    .w(if roomy { px(130.0) } else { px(80.0) })
                    .relative()
                    .tooltip(|window, cx| Tooltip::new("Grand master").build(window, cx))
                    .child(
                        Slider::new(&self.grand_master)
                            .accessibility_label("Grand master")
                            .disabled(!connected),
                    )
                    .children(beside_the_thumb(master / 100.0)),
            )
            .child(
                number(format!("{master:.0}%"))
                    .w_12()
                    .text_right()
                    .when(master < 100.0, |text| text.font_semibold().text_color(colours(cx).ink)),
            )
    }

    /// What stops the light. An open dialog covers only the menu, which would open behind it.
    fn emergency(&self, window: &mut Window, cx: &mut Context<Self>) -> [AnyElement; 3] {
        let is_behind = window.has_active_dialog(cx);
        let colours = colours(cx);
        let session = self.session.read(cx);
        let connected = session.status == Status::Connected;
        let live = &session.now().live;
        let preview = live.operating && session.is_previewing();
        let running = live.active.len() + usize::from(preview);
        let blackout = session.now().live.blackout;
        let idle = !connected || running == 0;
        let app = cx.entity();
        let stop = tool("stop-all", QlcIcon::StopAll, "Stop all functions", !idle)
            .h(sizes().control_lg)
            // Room for two digits, so that nothing beside it moves.
            .child(number(if idle { String::new() } else { running.to_string() }).w_6())
            .on_click(cx.listener(|this, _, _, cx| {
                this.act(LiveAction::StopAll { fade_out: 0 }, cx);
            }));
        let fade = Button::new("stop-fading")
            .ghost()
            .compact()
            .h(sizes().control_lg)
            .icon(IconName::ChevronDown)
            .tooltip("Fade and stop")
            .disabled(idle || is_behind)
            .dropdown_menu(move |menu, _, _| {
                FADES.iter().fold(menu, |menu, &(fade_out, name)| {
                    let app = app.clone();
                    menu.item(PopupMenuItem::new(name).on_click(move |_, _, cx| {
                        app.update(cx, |app, cx| app.act(LiveAction::StopAll { fade_out }, cx));
                    }))
                })
            });
        let blackout_button = Button::new("blackout")
            .h(sizes().control_lg)
            // As wide as the longer label, so that nothing beside it moves.
            .w_40()
            .child(QlcIcon::Blackout.image())
            .child(if blackout { "Blackout is on" } else { "Blackout" })
            .when(blackout, |button| {
                // The kit's own danger look is a pale tint, too weak for this.
                let look = ButtonCustomVariant::new(cx)
                    .color(colours.danger.into())
                    .foreground(colours.on_danger.into())
                    .hover(colours.danger_ink.into())
                    .active(colours.danger_ink.into());
                button.custom(look).bg(colours.danger)
            })
            .toggled(blackout)
            .disabled(!connected)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.act(LiveAction::Blackout(!blackout), cx);
            }));
        [
            within_reach(stop, is_behind && !idle, cx),
            fade.into_any_element(),
            within_reach(blackout_button, is_behind, cx),
        ]
    }

    /// What the user should know. At the bottom, so that no control moves when it appears.
    fn notices(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let session = self.session.read(cx);
        let colours = colours(cx);
        let line = |back: Rgba, sign: Rgba| {
            h_flex()
                .border_t_1()
                .border_color(colours.line)
                .px_4()
                .py_2()
                .gap_3()
                .text_sm()
                .bg(back)
                .child(Icon::new(IconName::TriangleAlert).small().text_color(sign))
        };
        let lost = match &session.status {
            Status::Lost(reason) => {
                Some(line(colours.danger_soft, colours.danger_ink).child(reason.clone()))
            }
            _ => None,
        };
        let text = |text: String| div().flex_1().min_w_0().child(text);
        let close =
            |id: &'static str| Button::new(id).small().ghost().icon(IconName::X).tooltip("Close");
        let notice = session.notice.clone().map(|notice| {
            line(colours.raised, colours.ink).child(text(notice)).child(
                close("dismiss-notice").on_click(cx.listener(|this, _, _, cx| {
                    this.session.update(cx, |session, cx| session.dismiss_notice(cx));
                })),
            )
        });
        let losses = session.losses.clone().map(|losses| {
            let open = self.details_open;
            let count = losses.parts().len();
            let what = match losses {
                Losses::Opened(_) => {
                    format!("QLCrs does not support {count} parts of this project yet.")
                }
                Losses::Saved(_) => {
                    format!("QLC+ will read {count} parts of the saved project differently.")
                }
            };
            let parts = losses.parts().to_vec();
            let line = line(colours.raised, colours.ink)
                .child(text(what))
                .child(
                    Button::new("details")
                        .small()
                        .ghost()
                        .label(if open { "Hide" } else { "Show" })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.details_open = !this.details_open;
                            cx.notify();
                        })),
                )
                .child(close("dismiss-losses").on_click(cx.listener(|this, _, _, cx| {
                    this.details_open = false;
                    this.session.update(cx, |session, cx| session.dismiss_losses(cx));
                })));
            v_flex().child(line).when(open, |all| {
                all.child(
                    v_flex()
                        .id("notice-details")
                        .test_support()
                        .max_h(px(180.0))
                        .overflow_y_scroll()
                        .px_4()
                        .py_2()
                        .gap_1()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .children(parts),
                )
            })
        });
        v_flex().flex_shrink_0().children(lost).children(notice).children(losses)
    }

    fn content(&self, cx: &mut Context<Self>) -> AnyElement {
        let session = self.session.read(cx);
        let opening = session.is_opening();
        let button = |id: &'static str, label: &'static str| Button::new(id).label(label).primary();
        match &session.status {
            Status::NoResources => {
                let text = "QLCrs uses the fixtures and effects that come with QLC+. \
                            Choose the folder where QLC+ is installed.";
                empty("Where is QLC+?", Some(text), cx)
                    .child(
                        button("choose-resources", "Choose folder")
                            .mt_2()
                            .on_click(cx.listener(|this, _, _, cx| this.choose_resources(cx))),
                    )
                    .into_any_element()
            }
            Status::Connecting => empty("Starting", None, cx).into_any_element(),
            _ if session.now().project.is_none()
                && session.now().show.functions.is_empty()
                && session.now().show.fixtures.is_empty() =>
            {
                empty("Open a show", Some("QLCrs opens .qxw projects of QLC+ 4 and 5."), cx)
                    .child(button("open-first", "Open project").mt_2().loading(opening).on_click(
                        cx.listener(|this, _, window, cx| {
                            this.choose_project(window, cx);
                        }),
                    ))
                    .into_any_element()
            }
            _ => match self.page {
                Page::Fixtures => self.fixtures.clone().into_any_element(),
                Page::Functions => self.functions.clone().into_any_element(),
                Page::Devices => self.devices.clone().into_any_element(),
                Page::Console => self.console.clone().into_any_element(),
                Page::Shows | Page::Desk => div().into_any_element(),
            },
        }
    }
}

impl Render for App {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let mut context = KeyContext::default();
        context.add("QLCrs");
        let designs = !self.session.read(cx).now().live.operating;
        if designs && self.page == Page::Console {
            context.add(console::CONTEXT);
        }
        v_flex()
            .track_focus(&self.focus)
            .key_context(context)
            // After all shortcuts, but before a control that has the focus takes Enter or Space.
            .capture_key_down(cx.listener(|this, event, window, cx| {
                if this.page == Page::Console && !window.has_focused_input(cx) {
                    this.console.update(cx, |console, cx| console.key_down(event, window, cx));
                }
            }))
            .capture_key_up(cx.listener(|this, event, _, cx| {
                this.console.update(cx, |console, cx| console.key_up(event, cx));
            }))
            .on_modifiers_changed(cx.listener(|this, event, _, cx| {
                this.console.update(cx, |console, cx| console.modifiers_changed(event, cx));
            }))
            .on_action(cx.listener(|this, _: &OpenProject, window, cx| {
                this.choose_project(window, cx);
            }))
            .on_action(cx.listener(|this, _: &SaveProject, _, cx| this.save(false, cx)))
            .on_action(cx.listener(|this, _: &SaveProjectAs, _, cx| this.save(true, cx)))
            .on_action(cx.listener(|this, _: &SwitchMode, window, cx| this.switch_mode(window, cx)))
            .on_action(cx.listener(|this, _: &StopAll, _, cx| {
                this.act(LiveAction::StopAll { fade_out: 0 }, cx);
            }))
            // Also right after a click outside the page, as in QLC+.
            .on_action(cx.listener(|this, &NewFunction(new): &NewFunction, window, cx| {
                if this.page == Page::Functions {
                    this.functions
                        .update(cx, |functions, cx| functions.new_function(new, window, cx));
                } else {
                    // The console may use the same key.
                    cx.propagate();
                }
            }))
            // Wherever the focus is, as in QLC+.
            .on_action(cx.listener(|this, edit: &console::Edit, window, cx| {
                if !this.console.update(cx, |console, cx| console.act(edit.0, window, cx)) {
                    cx.propagate();
                }
            }))
            .on_action(|_: &SwitchFullScreen, window, _| window.toggle_fullscreen())
            .on_action(cx.listener(|this, _: &Undo, _, cx| this.go_back(Request::Undo, cx)))
            .on_action(cx.listener(|this, _: &Redo, _, cx| this.go_back(Request::Redo, cx)))
            .on_action(cx.listener(|this, _: &Quit, window, cx| {
                this.finish_typing(cx);
                if may_close(&this.session, window, cx) {
                    cx.quit();
                }
            }))
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(self.bar(window, cx))
            .child(v_flex().flex_1().min_h_0().child(self.content(cx)))
            .child(self.notices(cx))
            .child(self.tabs(cx))
    }
}

/// Draws a control of the bar in front of an open dialog.
fn within_reach(control: impl IntoElement, is_behind: bool, cx: &gpui_kit::App) -> AnyElement {
    if !is_behind {
        return control.into_any_element();
    }
    let back = div().rounded(cx.theme().radius).bg(cx.theme().title_bar).occlude();
    deferred(back.child(control)).with_priority(TOP_PRIORITY).into_any_element()
}

/// Covers the track of a slider on both sides of its thumb, because a slip that only touches the
/// track must not change the light.
fn beside_the_thumb(position: f32) -> [Stateful<Div>; 2] {
    let cover = |id: &'static str| {
        div()
            .id(id)
            .absolute()
            .top_0()
            .bottom_0()
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
    };
    // The thumb is 1 rem wide.
    [
        cover("below-the-thumb").left_0().right(relative(1.0 - position)).mr(rems(0.5)),
        cover("above-the-thumb").right_0().left(relative(position)).ml(rems(0.5)),
    ]
}

/// The options of the command line.
pub struct Options {
    pub launch: launch::Launch,
    pub project: Option<PathBuf>,
}
