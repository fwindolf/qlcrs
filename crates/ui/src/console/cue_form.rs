//! The window with the properties of a cue list.

use std::collections::BTreeSet;

use gpui_kit::component::input::InputState;
use gpui_kit::component::radio::{Radio, RadioGroup};
use gpui_kit::component::select::Select;
use gpui_kit::component::tab::TabBar;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;
use qlcrs_core::{
    CueList, FunctionId, FunctionKind, PlayButtons, SideFader, SkipWhenStopped, Trigger, Widget,
    WidgetId, WidgetKind,
};
use qlcrs_language::{text, tr, translate};

use super::Console;
use super::button::{PROPERTIES, function_line, name_line, tab_page};
use super::editing::names;
use crate::session::Session;
use crate::shared::choice::{Choices, choices, named, show};
use crate::shared::dialog::ask;
use crate::shared::feedback::States;
use crate::shared::form::group;
use crate::shared::function_picker::{Pick, pick_functions};
use crate::shared::trigger::TriggerField;

const TABS: [&str; 5] = [
    text!("Cue List"),
    text!("Playback"),
    text!("Next Cue"),
    text!("Previous Cue"),
    text!("Side Fader"),
];

const BUTTONS: [(PlayButtons, &str); 2] = [
    (PlayButtons::PlayPause, text!("Play/Pause + Stop")),
    (PlayButtons::PlayStop, text!("Play/Stop + Pause")),
];

const SKIPS: [(SkipWhenStopped, &str); 4] = [
    (SkipWhenStopped::PlayFirst, text!("Run chaser from first/last step (default)")),
    (SkipWhenStopped::PlayNext, text!("Run chaser from next/previous step")),
    (SkipWhenStopped::Select, text!("Select next/previous step")),
    (SkipWhenStopped::Nothing, text!("Do nothing")),
];

const FADERS: [(SideFader, &str); 3] = [
    (SideFader::None, text!("None")),
    (SideFader::Crossfade, text!("Crossfade")),
    (SideFader::Steps, text!("Steps")),
];

struct CueForm {
    session: Entity<Session>,
    tab: usize,
    caption: Entity<InputState>,
    function: Option<FunctionId>,
    buttons: PlayButtons,
    skip: SkipWhenStopped,
    skips: Entity<Choices<SkipWhenStopped>>,
    side_fader: SideFader,
    play: Entity<TriggerField>,
    stop: Entity<TriggerField>,
    next: Entity<TriggerField>,
    previous: Entity<TriggerField>,
    fader: Entity<TriggerField>,
    _skip: Subscription,
}

impl CueForm {
    fn new(
        session: Entity<Session>,
        widget: &Widget,
        list: &CueList,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut field = |id, title, trigger: &Trigger, states| {
            let (session, trigger) = (session.clone(), trigger.clone());
            cx.new(|cx| TriggerField::new(session, id, title, trigger, states, cx))
        };
        let play = field("play", "", &list.play, States::Other);
        let stop = field("stop", "", &list.stop, States::Other);
        let next = field("next", tr!("Next Cue control"), &list.next, States::Other);
        let previous =
            field("previous", tr!("Previous Cue control"), &list.previous, States::Other);
        let fader = field("fader", tr!("External Input"), &list.fader, States::Slider);
        fader.update(cx, |field, _| {
            field.hide_key();
            field.hide_feedback();
        });
        let (skips, _skip) = choices(named(&SKIPS), window, cx, |this: &mut Self, skip, _, _| {
            this.skip = skip;
        });
        show(&skips, &list.skip, window, cx);
        let this = Self {
            caption: cx.new(|cx| InputState::new(window, cx).default_value(&widget.caption)),
            session,
            tab: 0,
            function: list.function,
            buttons: list.buttons,
            skip: list.skip,
            skips,
            side_fader: list.side_fader,
            play,
            stop,
            next,
            previous,
            fader,
            _skip,
        };
        this.name_buttons(cx);
        this
    }

    fn name_buttons(&self, cx: &mut Context<Self>) {
        let (play, stop) = match self.buttons {
            PlayButtons::PlayPause => (tr!("Play/Pause control"), tr!("Stop control")),
            PlayButtons::PlayStop => (tr!("Play/Stop control"), tr!("Pause control")),
        };
        self.play.update(cx, |field, cx| field.set_title(play, cx));
        self.stop.update(cx, |field, cx| field.set_title(stop, cx));
    }

    fn cues(&self, cx: &App) -> CueList {
        let trigger = |field: &Entity<TriggerField>| field.read(cx).trigger().clone();
        CueList {
            function: self.function,
            buttons: self.buttons,
            skip: self.skip,
            side_fader: self.side_fader,
            play: trigger(&self.play),
            stop: trigger(&self.stop),
            next: trigger(&self.next),
            previous: trigger(&self.previous),
            fader: trigger(&self.fader),
        }
    }

    fn attach(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pick = Pick {
            session: self.session.clone(),
            title: tr!("Select chaser").into(),
            several: false,
            fits: |kind| matches!(kind, FunctionKind::Chaser(_) | FunctionKind::Sequence(_)),
            without: BTreeSet::new(),
            extra: None,
        };
        let this = cx.weak_entity();
        pick_functions(pick, window, cx, move |chosen, _, cx| {
            // The window behind may be closed by now.
            _ = this.update(cx, |this, cx| {
                this.function = chosen.first().copied();
                cx.notify();
            });
        });
    }

    fn list(&self, cx: &mut Context<Self>) -> Div {
        let function = function_line(
            &self.session.read(cx).now().show,
            self.function,
            true,
            cx.listener(|this, _, window, cx| this.attach(window, cx)),
            cx.listener(|this, _, _, cx| {
                this.function = None;
                cx.notify();
            }),
            cx,
        );
        let buttons = radios(text!("Playback buttons layout"), &BUTTONS, self.buttons).on_change(
            cx.listener(|this, index: &usize, _, cx| {
                this.buttons = BUTTONS[*index].0;
                this.name_buttons(cx);
                cx.notify();
            }),
        );
        let skips = Select::new(&self.skips).accessibility_label(tr!("Next and previous"));
        v_flex()
            .gap_3()
            .child(group(tr!("Chaser")).child(function))
            .child(group(tr!("Playback buttons layout")).child(buttons))
            .child(
                group(tr!("Next and previous buttons while the chaser is not active"))
                    .child(div().id("skips").test_support().max_w(rems(24.0)).child(skips)),
            )
    }

    fn fader(&self, cx: &mut Context<Self>) -> Div {
        let kinds = radios(text!("Side fader"), &FADERS, self.side_fader).on_change(cx.listener(
            |this, index: &usize, _, cx| {
                this.side_fader = FADERS[*index].0;
                cx.notify();
            },
        ));
        v_flex()
            .gap_3()
            .child(group(tr!("Behaviour")).child(kinds))
            .children((self.side_fader != SideFader::None).then(|| self.fader.clone()))
    }
}

fn radios<T: Copy + PartialEq>(
    name: &'static str,
    all: &[(T, &'static str)],
    now: T,
) -> RadioGroup {
    RadioGroup::vertical(name)
        .children(all.iter().map(|(_, name)| Radio::new(*name).label(translate(name))))
        .selected_index(all.iter().position(|(one, _)| *one == now))
}

impl Render for CueForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = match self.tab {
            0 => self.list(cx),
            1 => v_flex().gap_3().child(self.play.clone()).child(self.stop.clone()),
            2 => v_flex().child(self.next.clone()),
            3 => v_flex().child(self.previous.clone()),
            _ => self.fader(cx),
        };
        let tabs = TabBar::new("cue-tabs")
            .segmented()
            .selected_index(self.tab)
            .children(TABS.map(translate))
            .on_click(cx.listener(|this, open: &usize, _, cx| {
                this.tab = *open;
                cx.notify();
            }));
        v_flex()
            .gap_3()
            .child(name_line(tr!("Cue list name"), &self.caption, cx))
            .child(h_flex().child(tabs))
            .child(tab_page(page, window))
    }
}

impl Console {
    pub(super) fn ask_about_cues(
        &mut self,
        id: WidgetId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let session = self.session.clone();
        let show = session.read(cx).ahead();
        let Some(widget) = show.console.get(&id) else { return };
        let WidgetKind::CueList(list) = &widget.kind else { return };
        self.has_asked = true;
        let form = cx.new(|cx| CueForm::new(session, widget, list, window, cx));
        let (shown, caption) = (form.clone(), form.read(cx).caption.clone());
        let this = cx.weak_entity();
        let title = tr!("Cue list properties: {names}", names = names(&show, &[id]));
        ask(title, form, tr!("OK"), PROPERTIES, window, cx, move |_, cx| {
            let form = shown.read(cx);
            let caption = form.caption.read(cx).value().to_string();
            let list = form.cues(cx);
            let set = |widget: &mut Widget| {
                widget.kind = WidgetKind::CueList(list.clone());
                widget.caption.clone_from(&caption);
            };
            // The console may be closed by now.
            _ = this.update(cx, |this, cx| this.change_all(tr!("Properties"), &[id], set, cx));
            true
        });
        caption.update(cx, |caption, cx| {
            caption.focus(window, cx);
            caption.select_all(window, cx);
        });
    }
}
