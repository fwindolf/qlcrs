//! The page with the channels, and the fields for the one that is selected.

use gpui_kit::component::input::InputState;
use gpui_kit::component::select::Select;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;
use qlcrs_core::{ChannelDef, ChannelGroup, Colour, channel_presets};
use qlcrs_language::{text, tr};

use super::capabilities::CapabilityList;
use super::draft::{Copied, Draft, Went, edit, first_change, type_in};
use super::fields::{Picks, input, line, listed, put, row, start, text};

use crate::icons::QlcIcon;
use crate::session::Session;
use crate::shared::channel_mark::{channel_mark, name_of_kind};
use crate::shared::choice::{Choice, Choices, ManyChoices, choices, many_choices, named, show};
use crate::shared::number_field::{Chosen, NumberField};
use crate::shared::parts::{empty, tool};
use crate::theme::sizes;

/// What a channel does. A colour is a kind of intensity.
type Kind = (ChannelGroup, Option<Colour>);

pub struct ChannelPage {
    draft: Entity<Draft>,
    selected: Option<usize>,
    scroll: UniformListScrollHandle,
    name: Entity<InputState>,
    /// The ID of the preset, or nothing for one of the user's own.
    preset: Entity<ManyChoices<&'static str>>,
    kind: Entity<Choices<Kind>>,
    fine: Entity<Choices<bool>>,
    default: Entity<NumberField>,
    capabilities: Entity<CapabilityList>,
    _heard: Vec<Subscription>,
}

/// As in QLC+: the groups, with the colours after the intensity.
fn kinds() -> Vec<Choice<Kind>> {
    let kinds = ChannelGroup::ALL.into_iter().flat_map(|group| {
        let colours = Colour::ALL.into_iter().filter(move |_| group == ChannelGroup::Intensity);
        let colours = colours.map(move |it| ((group, Some(it)), it.name()));
        std::iter::once(((group, None), group.name())).chain(colours)
    });
    kinds.map(|(value, title)| Choice { value, title: name_of_kind(title).into() }).collect()
}

fn presets() -> Vec<Choice<&'static str>> {
    let custom = Choice { value: "", title: tr!("Custom").into() };
    let known = channel_presets()
        .map(|it| Choice { value: it.id, title: format!("{} ({})", it.name, it.id).into() });
    std::iter::once(custom).chain(known).collect()
}

impl ChannelPage {
    pub fn new(
        session: Entity<Session>,
        draft: Entity<Draft>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (name, on_name) = text("", window, cx, |this: &mut Self, name, cx| {
            this.type_in("channel-name", |channel| channel.name = name, cx);
        });
        let (preset, on_preset) =
            many_choices(presets(), window, cx, |this: &mut Self, id: &'static str, window, cx| {
                let preset = channel_presets().find(|preset| preset.id == id);
                this.change(|channel| channel.set_preset(preset.as_ref()), cx);
                this.show(window, cx);
            });
        let (kind, on_kind) =
            choices(kinds(), window, cx, |this: &mut Self, (group, colour), _, cx| {
                this.change(|channel| (channel.group, channel.colour) = (group, colour), cx);
            });
        let roles = named(&[(false, text!("Coarse (MSB)")), (true, text!("Fine (LSB)"))]);
        let (fine, on_fine) = choices(roles, window, cx, |this: &mut Self, fine, _, cx| {
            this.change(|channel| channel.fine = fine, cx);
        });
        let default = cx.new(|cx| {
            NumberField::new("channel-default", tr!("Default value"), 0, 0..=255, window, cx)
                .aligned_to(rems(8.0))
        });
        let on_default = cx.subscribe(&default, |this, _, Chosen(value), cx| {
            let value = u8::try_from(*value).unwrap_or(u8::MAX);
            this.type_in("channel-default", |channel| channel.default = value, cx);
        });
        let on_draft = cx.observe(&draft, |_, _, cx| cx.notify());
        let on_went = cx.subscribe_in(&draft, window, |this, draft, Went(before), window, cx| {
            let now = &draft.read(cx).def().channels;
            let last = now.len().checked_sub(1);
            let changed = first_change(&before.channels, now).or(this.selected);
            this.selected = last.map(|last| changed.unwrap_or(0).min(last));
            this.show(window, cx);
        });
        let capabilities = cx.new(|cx| CapabilityList::new(session, draft.clone(), window, cx));
        let has_any = !draft.read(cx).def().channels.is_empty();
        let mut this = Self {
            draft,
            selected: has_any.then_some(0),
            scroll: UniformListScrollHandle::new(),
            name,
            preset,
            kind,
            fine,
            default,
            capabilities,
            _heard: vec![on_name, on_preset, on_kind, on_fine, on_default, on_draft, on_went],
        };
        this.show(window, cx);
        this
    }

    fn channel<'a>(&self, cx: &'a App) -> Option<&'a ChannelDef> {
        self.draft.read(cx).def().channels.get(self.selected?)
    }

    fn change(&self, change: impl FnOnce(&mut ChannelDef), cx: &mut App) {
        if let Some(at) = self.selected {
            edit(&self.draft, cx, |def| def.change_channel(at, change));
        }
    }

    fn type_in(&self, field: &'static str, change: impl FnOnce(&mut ChannelDef), cx: &mut App) {
        if let Some(at) = self.selected {
            type_in(&self.draft, (field, Some(at), None), cx, |def| def.change_channel(at, change));
        }
    }

    /// Fills the fields for the selected channel.
    fn show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let channel = self.channel(cx).cloned().unwrap_or_default();
        put(&self.name, &channel.name, window, cx);
        let preset = channel_presets().find(|preset| preset.id == channel.preset);
        show(&self.preset, &preset.map_or("", |preset| preset.id), window, cx);
        show(&self.kind, &(channel.group, channel.colour), window, cx);
        show(&self.fine, &channel.fine, window, cx);
        let default = channel.default.into();
        self.default.update(cx, |field, cx| field.set(default, window, cx));
        let at = self.selected;
        self.capabilities.update(cx, |list, cx| list.follow(at, window, cx));
        cx.notify();
    }

    fn add(&mut self, channel: ChannelDef, window: &mut Window, cx: &mut Context<Self>) {
        let mut at = 0;
        edit(&self.draft, cx, |def| at = def.add_channel(channel));
        self.pick(at, window, cx);
        start(&self.name, window, cx);
    }

    fn remove(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(at) = self.selected else { return };
        edit(&self.draft, cx, |def| def.remove_channel(at));
        let last = self.draft.read(cx).def().channels.len().checked_sub(1);
        self.selected = last.map(|last| at.min(last));
        self.show(window, cx);
    }

    fn tools(&self, cx: &mut Context<Self>) -> Div {
        let any = self.selected.is_some();
        let can_paste = cx.try_global::<Copied>().is_some_and(|it| it.channel.is_some());
        v_flex()
            .gap_1()
            .child(tool("add-channel", QlcIcon::Add, tr!("Add channel"), true).on_click(
                cx.listener(|this, _, window, cx| {
                    let name = tr!("New channel").into();
                    // As in QLC+.
                    let group = ChannelGroup::Intensity;
                    this.add(ChannelDef { name, group, ..ChannelDef::default() }, window, cx);
                }),
            ))
            .child(
                tool("remove-channel", QlcIcon::Remove, tr!("Remove channel"), any)
                    .on_click(cx.listener(|this, _, window, cx| this.remove(window, cx))),
            )
            .child(tool("copy-channel", QlcIcon::Copy, tr!("Copy channel"), any).on_click(
                cx.listener(|this, _, _, cx| {
                    cx.default_global::<Copied>().channel = this.channel(cx).cloned();
                    cx.notify();
                }),
            ))
            .child(tool("paste-channel", QlcIcon::Paste, tr!("Paste channel"), can_paste).on_click(
                cx.listener(|this, _, window, cx| {
                    if let Some(channel) = cx.default_global::<Copied>().channel.clone() {
                        this.add(channel, window, cx);
                    }
                }),
            ))
    }

    fn list(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let many = self.draft.read(cx).def().channels.len();
        let list = listed("def-channels", tr!("Channels"), many, cx).w(rems(17.0)).h_full();
        if many == 0 {
            return list.child(empty(tr!("No channels"), None, cx));
        }
        let rows = uniform_list("def-channel-rows", many, cx.processor(Self::rows));
        list.child(rows.track_scroll(&self.scroll).flex_1().min_h_0())
    }

    fn rows(
        &mut self,
        range: std::ops::Range<usize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let channels = self.draft.read(cx).def().channels.get(range.clone()).unwrap_or_default();
        let channels = channels.to_vec();
        let rows = range.zip(channels).map(|(at, channel)| {
            let name = SharedString::from(channel.name.clone());
            row(("def-channel", at), name.clone(), self.selected == Some(at), cx)
                .child(channel_mark(&channel, cx))
                .child(div().flex_1().min_w_0().truncate().child(name))
                .on_click(cx.listener(move |this, _, window, cx| this.pick(at, window, cx)))
                .into_any_element()
        });
        rows.collect()
    }

    fn fields(&self, channel: &ChannelDef, cx: &App) -> Stateful<Div> {
        // It says everything else.
        let has_preset = !channel.preset.is_empty();
        let preset = Select::new(&self.preset)
            .search_placeholder(tr!("Search"))
            .id("channel-preset")
            .accessibility_label(tr!("Preset"))
            .search_placeholder(tr!("Search presets"));
        let kind = Select::new(&self.kind).id("channel-type").accessibility_label(tr!("Type"));
        let fine = Select::new(&self.fine).id("channel-role").accessibility_label(tr!("Role"));
        let half = || div().flex_1().min_w_0();
        v_flex()
            .id("channel-fields")
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            // For the focus rings of the fields at the edges.
            .px_1()
            .gap_2()
            .child(line(tr!("Name"), input("channel-name", tr!("Name"), &self.name), cx))
            .child(line(tr!("Preset"), preset, cx))
            .child(
                h_flex()
                    .gap_4()
                    .child(half().child(line(tr!("Type"), kind.disabled(has_preset), cx)))
                    .child(half().child(line(tr!("Role"), fine.disabled(has_preset), cx))),
            )
            .child(self.default.clone())
            .child(self.capabilities.clone())
    }
}

impl Picks for ChannelPage {
    fn picked(&self) -> Option<usize> {
        self.selected
    }

    fn pick(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.selected = Some(at);
        self.scroll.scroll_to_item(at, ScrollStrategy::Nearest);
        self.show(window, cx);
    }

    fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.remove(window, cx);
    }
}

impl Render for ChannelPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let channel = self.channel(cx).cloned();
        let beside = channel.map(|channel| self.fields(&channel, cx));
        h_flex()
            .size_full()
            .items_start()
            .gap_2()
            .min_h(sizes(cx).row)
            .child(self.list(cx))
            .child(self.tools(cx))
            .children(beside)
    }
}
