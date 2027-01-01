//! The page with the modes: which channels each has, how they belong to heads, and its own device data.

use gpui_kit::component::input::InputState;
use gpui_kit::component::radio::Radio;
use gpui_kit::component::tab::TabBar;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;
use qlcrs_core::FixtureMode;
use qlcrs_language::{text, tr, translate};

use super::draft::{Draft, Went, edit, first_change, type_in};
use super::fields::{Picks, input, line, listed, put, row, start, text};
use super::heads::HeadList;
use super::mode_channels::ModeChannels;
use super::physical::{Changed, PhysicalForm};
use crate::icons::QlcIcon;
use crate::shared::parts::{empty, number, tool};
use crate::theme::colours;

const TABS: [&str; 3] = [text!("Channels"), text!("Heads"), text!("Physical")];

pub struct ModePage {
    draft: Entity<Draft>,
    selected: Option<usize>,
    tab: usize,
    name: Entity<InputState>,
    channels: Entity<ModeChannels>,
    heads: Entity<HeadList>,
    physical: Entity<PhysicalForm>,
    _heard: Vec<Subscription>,
}

impl ModePage {
    pub fn new(draft: Entity<Draft>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (name, on_name) = text("", window, cx, |this: &mut Self, name, cx| {
            if let Some(at) = this.selected {
                let field = ("mode-name", Some(at), None);
                type_in(&this.draft, field, cx, |def| def.rename_mode(at, &name));
            }
        });
        let general = draft.read(cx).def().physical.clone();
        let physical = cx.new(|cx| PhysicalForm::new(general, window, cx));
        let on_physical = cx.subscribe(&physical, |this, _, change: &Changed, cx| {
            let set = |mode: &mut FixtureMode| mode.physical = Some(change.now.clone());
            match (change.field, this.selected) {
                (Some(field), Some(at)) => {
                    type_in(&this.draft, (field, Some(at), None), cx, |def| {
                        _ = def.modes.get_mut(at).map(set);
                    })
                }
                _ => this.change(set, cx),
            }
        });
        let on_went = cx.subscribe_in(&draft, window, |this, draft, Went(before), window, cx| {
            let now = &draft.read(cx).def().modes;
            let last = now.len().checked_sub(1);
            let changed = first_change(&before.modes, now).or(this.selected);
            this.selected = last.map(|last| changed.unwrap_or(0).min(last));
            this.show(window, cx);
        });
        let on_draft = cx.observe(&draft, |_, _, cx| cx.notify());
        let has_any = !draft.read(cx).def().modes.is_empty();
        let channels = cx.new(|cx| ModeChannels::new(draft.clone(), cx));
        let heads = cx.new(|cx| HeadList::new(draft.clone(), cx));
        let mut this = Self {
            draft,
            selected: has_any.then_some(0),
            tab: 0,
            name,
            channels,
            heads,
            physical,
            _heard: vec![on_name, on_physical, on_draft, on_went],
        };
        this.show(window, cx);
        this
    }

    fn mode<'a>(&self, cx: &'a App) -> Option<&'a FixtureMode> {
        self.draft.read(cx).def().modes.get(self.selected?)
    }

    fn change(&self, change: impl FnOnce(&mut FixtureMode), cx: &mut App) {
        if let Some(at) = self.selected {
            edit(&self.draft, cx, |def| {
                if let Some(mode) = def.modes.get_mut(at) {
                    change(mode);
                }
            });
        }
    }

    fn show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mode = self.mode(cx).cloned().unwrap_or_default();
        put(&self.name, &mode.name, window, cx);
        let physical = mode.physical.unwrap_or_else(|| self.draft.read(cx).def().physical.clone());
        self.physical.update(cx, |form, cx| form.show(physical, window, cx));
        let at = self.selected;
        self.channels.update(cx, |channels, cx| channels.follow(at, cx));
        self.heads.update(cx, |heads, cx| heads.follow(at, cx));
        cx.notify();
    }

    fn add(&mut self, mode: FixtureMode, window: &mut Window, cx: &mut Context<Self>) {
        let mut at = 0;
        edit(&self.draft, cx, |def| at = def.add_mode(mode));
        self.pick(at, window, cx);
        start(&self.name, window, cx);
    }

    fn remove(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(at) = self.selected else { return };
        edit(&self.draft, cx, |def| def.remove_mode(at));
        let last = self.draft.read(cx).def().modes.len().checked_sub(1);
        self.selected = last.map(|last| at.min(last));
        self.show(window, cx);
    }

    fn tools(&self, cx: &mut Context<Self>) -> Div {
        let any = self.selected.is_some();
        v_flex()
            .gap_1()
            .child(tool("add-mode", QlcIcon::Add, tr!("Add mode"), true).on_click(cx.listener(
                |this, _, window, cx| {
                    let name = tr!("New mode").into();
                    this.add(FixtureMode { name, ..FixtureMode::default() }, window, cx);
                },
            )))
            .child(
                tool("remove-mode", QlcIcon::Remove, tr!("Remove mode"), any)
                    .on_click(cx.listener(|this, _, window, cx| this.remove(window, cx))),
            )
            .child(tool("clone-mode", QlcIcon::Copy, tr!("Clone mode"), any).on_click(cx.listener(
                |this, _, window, cx| {
                    if let Some(mode) = this.mode(cx).cloned() {
                        let name = tr!("Copy of {name}", name = mode.name);
                        this.add(FixtureMode { name, ..mode }, window, cx);
                    }
                },
            )))
    }

    fn list(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let modes = self.draft.read(cx).def().modes.iter();
        let modes: Vec<_> = modes.map(|mode| (mode.name.clone(), mode.channels.len())).collect();
        let list = listed("def-modes", tr!("Modes"), modes.len(), cx).w(rems(17.0)).h_full();
        if modes.is_empty() {
            return list.child(empty(tr!("No modes"), None, cx));
        }
        let rows = modes.into_iter().enumerate().map(|(at, (name, channels))| {
            let name = SharedString::from(name);
            row(("def-mode", at), name.clone(), self.selected == Some(at), cx)
                .child(div().flex_1().min_w_0().truncate().child(name))
                .child(number(channels.to_string()).text_color(colours(cx).ink_muted))
                .on_click(cx.listener(move |this, _, window, cx| this.pick(at, window, cx)))
        });
        list.overflow_y_scroll().children(rows.collect::<Vec<_>>())
    }

    fn device(&self, mode: &FixtureMode, cx: &mut Context<Self>) -> Stateful<Div> {
        let has_own = mode.physical.is_some();
        let choice = |id: &'static str, label: &'static str, own: bool, cx: &mut Context<Self>| {
            Radio::new(id).label(label).checked(has_own == own).on_click(cx.listener(
                move |this, _, window, cx| {
                    let general = this.draft.read(cx).def().physical.clone();
                    let set = |mode: &mut FixtureMode| {
                        mode.physical = own.then(|| mode.physical.take().unwrap_or(general));
                    };
                    this.change(set, cx);
                    this.show(window, cx);
                },
            ))
        };
        v_flex()
            .id("mode-device")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap_2()
            .child(
                h_flex()
                    .gap_4()
                    .child(choice("global-physical", tr!("Use global settings"), false, cx))
                    .child(choice("own-physical", tr!("Override global settings"), true, cx)),
            )
            .children(has_own.then(|| self.physical.clone()))
    }
}

impl Picks for ModePage {
    fn picked(&self) -> Option<usize> {
        self.selected
    }

    fn pick(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.selected = Some(at);
        self.show(window, cx);
    }

    fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.remove(window, cx);
    }
}

impl Render for ModePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let beside = self.mode(cx).cloned().map(|mode| {
            let tabs = TabBar::new("mode-tabs")
                .segmented()
                .selected_index(self.tab)
                .children(TABS.map(translate))
                .on_click(cx.listener(|this, open: &usize, _, cx| {
                    this.tab = *open;
                    cx.notify();
                }));
            let page = match self.tab {
                0 => self.channels.clone().into_any_element(),
                1 => self.heads.clone().into_any_element(),
                _ => self.device(&mode, cx).into_any_element(),
            };
            v_flex()
                .id("mode-fields")
                .flex_1()
                .min_w_0()
                .h_full()
                .overflow_y_scroll()
                // For the focus rings of the fields at the edges.
                .px_1()
                .gap_2()
                .child(line(tr!("Mode name"), input("mode-name", tr!("Mode name"), &self.name), cx))
                .child(h_flex().child(tabs))
                .child(page)
        });
        h_flex()
            .size_full()
            .items_start()
            .gap_2()
            .child(self.list(cx))
            .child(self.tools(cx))
            .children(beside)
    }
}
