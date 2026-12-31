//! The window: navigation on the left, what affects the whole show on top.

use std::path::PathBuf;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState, SliderValue};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, Sizable as _, StyledExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_api::Request;
use qlcrs_core::LiveAction;

use crate::devices::{Devices, problems};
use crate::fixtures::Fixtures;
use crate::functions::Functions;
use crate::parts::{empty, focus_ring, number};
use crate::session::{Session, Status};
use crate::theme::{colours, sizes};
use crate::{launch, theme};

actions!(qlcrs, [OpenProject, Undo, Redo, Quit]);

const RAIL: f32 = 88.0;
const PADDING: f32 = 24.0;
/// The part of the window's width that the content cannot use.
pub const AROUND_CONTENT: f32 = RAIL + 2.0 * PADDING;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Fixtures,
    Functions,
    Devices,
}

pub struct App {
    session: Entity<Session>,
    page: Page,
    fixtures: Entity<Fixtures>,
    functions: Entity<Functions>,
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
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        Self {
            page: Page::Functions,
            fixtures: cx.new(|cx| Fixtures::new(session.clone(), cx)),
            functions: cx.new(|cx| Functions::new(session.clone(), window, cx)),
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

    pub fn show_page(&mut self, page: Page, cx: &mut Context<Self>) {
        self.page = page;
        self.session.update(cx, |session, cx| session.watch(page == Page::Fixtures, cx));
        cx.notify();
    }

    fn act(&mut self, action: LiveAction, cx: &mut Context<Self>) {
        self.session.update(cx, |session, cx| session.act(action, cx));
    }

    fn ask(&mut self, request: Request, cx: &mut Context<Self>) {
        self.session.update(cx, |session, cx| session.ask(request, cx));
    }

    fn choose_project(&mut self, cx: &mut Context<Self>) {
        self.choose(false, "Open a QLC+ project", cx, |session, path, cx| session.open(path, cx));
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

    fn rail(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let colours = colours(cx);
        let waiting = problems(self.session.read(cx).now());
        let entry = |page, label: &'static str, icon| {
            let on = self.page == page;
            v_flex()
                .id(label)
                .role(Role::Tab)
                .aria_label(match (page, waiting) {
                    (Page::Devices, 1..) => format!("{label}, needs attention: {waiting}"),
                    _ => label.into(),
                })
                .aria_selected(on)
                .tab_index(0)
                .test_support()
                .relative()
                .w(px(RAIL - 16.0))
                .py_2()
                .gap_1()
                .items_center()
                .rounded(theme.radius)
                .text_xs()
                .text_color(if on { colours.edit_ink } else { colours.ink_muted })
                .when(on, |entry| entry.bg(colours.edit_soft))
                .when(!on, |entry| entry.hover(|style| style.bg(theme.muted)))
                .focus_visible(|style| style.shadow(focus_ring(cx)))
                .child(Icon::new(icon).size_5())
                .child(label)
                .when(page == Page::Devices && waiting > 0, |entry| {
                    let sign = Icon::new(IconName::TriangleAlert).xsmall();
                    let sign = sign.text_color(colours.danger_ink);
                    entry.child(div().absolute().top_1().right_4().child(sign))
                })
                .on_click(cx.listener(move |this, _, _, cx| this.show_page(page, cx)))
        };
        v_flex()
            .w(px(RAIL))
            .flex_shrink_0()
            .h_full()
            .py_3()
            .gap_1()
            .items_center()
            .border_r_1()
            .border_color(theme.border)
            .bg(theme.sidebar)
            .child(entry(Page::Fixtures, "Fixtures", IconName::LampCeiling))
            .child(entry(Page::Functions, "Functions", IconName::LayoutGrid))
            .child(entry(Page::Devices, "Devices", IconName::Cable))
            .child(div().flex_1())
            .child(
                Button::new("theme")
                    .ghost()
                    .icon(if theme.is_dark() { IconName::Sun } else { IconName::Moon })
                    .tooltip(if theme.is_dark() { "Light colours" } else { "Dark colours" })
                    .on_click(|_, _, cx| theme::toggle(cx)),
            )
    }

    fn bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let colours = colours(cx);
        let session = self.session.read(cx);
        let now = session.now();
        let connected = session.status == Status::Connected;
        let project = now.project.as_deref().and_then(|path| path.file_stem());
        let name = project.map_or("QLCrs".into(), |name| name.to_string_lossy().into_owned());
        let running = now.live.active.len();
        let master = f32::from(now.live.grand_master) / 255.0 * 100.0;
        let blackout = now.live.blackout;
        let undo =
            now.history.undo.as_ref().map_or("Nothing to undo".into(), |l| format!("Undo: {l}"));
        let redo =
            now.history.redo.as_ref().map_or("Nothing to redo".into(), |l| format!("Redo: {l}"));
        h_flex()
            .h(sizes().bar)
            .flex_shrink_0()
            .px_4()
            .gap_2()
            .border_b_1()
            .border_color(theme.border)
            .bg(theme.title_bar)
            .child(
                Button::new("open")
                    .label("Open")
                    .icon(IconName::FolderOpen)
                    .disabled(!connected)
                    .loading(session.is_opening())
                    .on_click(cx.listener(|this, _, _, cx| this.choose_project(cx))),
            )
            .child(
                Button::new("undo")
                    .ghost()
                    .icon(IconName::Undo2)
                    .tooltip(undo)
                    .disabled(!connected || now.history.undo.is_none())
                    .on_click(cx.listener(|this, _, _, cx| this.ask(Request::Undo, cx))),
            )
            .child(
                Button::new("redo")
                    .ghost()
                    .icon(IconName::Redo2)
                    .tooltip(redo)
                    .disabled(!connected || now.history.redo.is_none())
                    .on_click(cx.listener(|this, _, _, cx| this.ask(Request::Redo, cx))),
            )
            .child(div().flex_1().min_w_0().truncate().px_2().font_semibold().child(name))
            .child(
                h_flex()
                    .gap_3()
                    .mr_2()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child("Grand master")
                    .child(
                        div()
                            .id("grand-master")
                            .test_support()
                            .w(px(150.0))
                            .relative()
                            .child(Slider::new(&self.grand_master).disabled(!connected))
                            .children(beside_the_thumb(master / 100.0)),
                    )
                    .child(
                        number(format!("{master:.0}%"))
                            .w_10()
                            .text_right()
                            .when(master < 100.0, |text| {
                                text.font_semibold().text_color(colours.ink)
                            }),
                    ),
            )
            .child(
                Button::new("blackout")
                    .h(sizes().control_lg)
                    // As wide as the longer label, so that the grand master stays where it is.
                    .w_40()
                    .label(if blackout { "Blackout is on" } else { "Blackout" })
                    .icon(IconName::EyeOff)
                    .when(blackout, |button| {
                        // The kit's own danger look is a pale tint, too weak for this.
                        let look = ButtonCustomVariant::new(cx)
                            .color(colours.danger.into())
                            .foreground(colours.on_danger.into())
                            .hover(colours.danger_ink.into())
                            .active(colours.danger_ink.into());
                        button.custom(look).bg(colours.danger)
                    })
                    .aria_selected(blackout)
                    .disabled(!connected)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.act(LiveAction::Blackout(!blackout), cx)
                    })),
            )
            .child(
                Button::new("stop-all")
                    .h(sizes().control_lg)
                    .w(rems(9.0))
                    .label(match running {
                        0 => "Stop all".into(),
                        _ => format!("Stop all ({running})"),
                    })
                    .icon(IconName::Square)
                    .disabled(!connected || running == 0)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.act(LiveAction::StopAll { fade_out: 0 }, cx)
                    })),
            )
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
        let parts = session.unsupported.clone();
        let unsupported = (!parts.is_empty()).then(|| {
            let open = self.details_open;
            let count = parts.len();
            let line = line(colours.raised, colours.ink)
                .child(text(format!("QLCrs does not support {count} parts of this project yet.")))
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
                .child(close("dismiss-unsupported").on_click(cx.listener(|this, _, _, cx| {
                    this.details_open = false;
                    this.session.update(cx, |session, cx| session.dismiss_unsupported(cx));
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
        v_flex().flex_shrink_0().children(lost).children(notice).children(unsupported)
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
                    .child(
                        button("open-first", "Open project")
                            .mt_2()
                            .loading(opening)
                            .on_click(cx.listener(|this, _, _, cx| this.choose_project(cx))),
                    )
                    .into_any_element()
            }
            _ => match self.page {
                Page::Fixtures => self.fixtures.clone().into_any_element(),
                Page::Functions => self.functions.clone().into_any_element(),
                Page::Devices => self.devices.clone().into_any_element(),
            },
        }
    }
}

impl Render for App {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        v_flex()
            .track_focus(&self.focus)
            .key_context("QLCrs")
            .on_action(cx.listener(|this, _: &OpenProject, _, cx| this.choose_project(cx)))
            .on_action(cx.listener(|this, _: &Undo, _, cx| this.ask(Request::Undo, cx)))
            .on_action(cx.listener(|this, _: &Redo, _, cx| this.ask(Request::Redo, cx)))
            .on_action(cx.listener(|this, _: &Quit, window, cx| {
                if may_close(&this.session, window, cx) {
                    cx.quit();
                }
            }))
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(self.bar(cx))
            .child(
                h_flex().flex_1().min_h_0().items_stretch().child(self.rail(cx)).child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(
                            v_flex()
                                .flex_1()
                                .min_h_0()
                                .px(px(PADDING))
                                .pt(px(PADDING))
                                .child(self.content(cx)),
                        )
                        .child(self.notices(cx)),
                ),
            )
    }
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

/// Closing the window ends the engine too, but never a running show without a question.
pub fn may_close(session: &Entity<Session>, window: &mut Window, cx: &mut gpui_kit::App) -> bool {
    let running = session.read(cx).now().live.active.len();
    let connected = session.read(cx).status == Status::Connected;
    if !connected {
        return true;
    }
    if running == 0 {
        session.update(cx, |session, cx| session.ask(Request::Shutdown, cx));
        return true;
    }
    let answer = window.prompt(
        PromptLevel::Warning,
        "The show is still running",
        Some("It can go on without this window."),
        &["Keep playing", "End the show", "Cancel"],
        cx,
    );
    let session = session.clone();
    cx.spawn(async move |cx| {
        let answer = answer.await;
        cx.update(|cx| {
            match answer {
                Ok(0) => {}
                Ok(1) => {
                    session.update(cx, |session, cx| session.ask(Request::Shutdown, cx));
                }
                _ => return,
            }
            cx.quit();
        })
    })
    .detach();
    false
}

/// The options of the command line.
pub struct Options {
    pub launch: launch::Launch,
    pub project: Option<PathBuf>,
}
