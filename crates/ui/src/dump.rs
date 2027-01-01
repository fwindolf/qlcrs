//! Keeps what is on stage in a scene, as "Dump DMX values to a function" of QLC+ does.

use std::collections::BTreeSet;
use std::ops::Range;
use std::sync::Arc;

use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::radio::Radio;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_api::{Answer, Request};
use qlcrs_core::{Dump, FixtureId, FunctionId, FunctionKind, Show, WidgetId, WidgetKind};
use qlcrs_language::{count, tr};

use crate::console::widget_title;
use crate::icons::QlcIcon;
use crate::session::Session;
use crate::shared::channel_ticks::ChannelTicks;
use crate::shared::dialog::ask_when;
use crate::shared::form::group;
use crate::shared::function_picker::{Pick, pick_functions};
use crate::shared::function_tree::name_of;
use crate::shared::parts::{empty, form_line, tool};
use crate::shared::tree::search_field;
use crate::theme::{colours, sizes};

/// In rems.
const WIDTH: f32 = 54.0;
const TARGETS: f32 = 20.0;
/// As many as fit beside the channels.
const LIST: f32 = 14.0;

/// What gets the scene.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Target {
    #[default]
    Chaser,
    Button,
    Slider,
}

/// What the next dump starts with, as in QLC+.
#[derive(Clone, Default)]
struct Memory {
    /// [`Session::opened`] of the project that the channels and chasers belong to.
    opened: u64,
    /// Not all channels, but the ticked ones.
    some: bool,
    only_lit: bool,
    channels: BTreeSet<(FixtureId, u16)>,
    target: Target,
    chasers: BTreeSet<FunctionId>,
}

impl Global for Memory {}

struct DumpForm {
    session: Entity<Session>,
    show: Arc<Show>,
    name: Entity<InputState>,
    /// The scene to overwrite.
    scene: Option<FunctionId>,
    channels: Entity<ChannelTicks>,
    /// How much "all channels" is.
    all: SharedString,
    search: Entity<InputState>,
    /// What can get the scene, with the names that fit the search.
    targets: Arc<[(u32, SharedString)]>,
    widgets: BTreeSet<WidgetId>,
    choice: Memory,
}

impl DumpForm {
    fn new(session: Entity<Session>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let now = session.read(cx);
        let (opened, show) = (now.opened, now.ahead());
        let memory = cx.default_global::<Memory>().clone();
        let mut choice = match memory.opened == opened {
            true => memory,
            // The same numbers mean other fixtures and functions now.
            false => {
                Memory { opened, channels: BTreeSet::new(), chasers: BTreeSet::new(), ..memory }
            }
        };
        choice.chasers.retain(|id| show.functions.contains_key(id));
        choice.channels.retain(|(id, channel)| {
            let fixture = show.fixtures.get(id);
            fixture.is_some_and(|it| usize::from(*channel) < show.channel_count(it))
        });
        let name = cx.new(|cx| InputState::new(window, cx).default_value(new_name(&show)));
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("Search")));
        cx.subscribe(&search, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.list_targets(cx);
            }
        })
        .detach();
        let ticked = choice.channels.clone();
        let channels = cx.new(|cx| ChannelTicks::by_universe(show.clone(), ticked, window, cx));
        // "OK" waits for a tick.
        cx.observe(&channels, |_, _, cx| cx.notify()).detach();
        let universes: BTreeSet<_> = show.fixtures.values().map(|it| it.universe).collect();
        let all: usize = show.fixtures.values().map(|it| show.channel_count(it)).sum();
        let all = tr!(
            "Dump all channels ({universes}, {fixtures}, {channels})",
            universes = count!(universes.len(), "{count} universe", "{count} universes"),
            fixtures = count!(show.fixtures.len(), "{count} fixture", "{count} fixtures"),
            channels = count!(all, "{count} channel", "{count} channels")
        );
        let mut this = Self {
            session,
            show,
            name,
            scene: None,
            channels,
            all: all.into(),
            search,
            targets: [].into(),
            widgets: BTreeSet::new(),
            choice,
        };
        this.list_targets(cx);
        this
    }

    fn is_ready(&self, cx: &App) -> bool {
        match self.choice.some {
            true => !self.channels.read(cx).chosen().is_empty(),
            false => !self.show.fixtures.is_empty(),
        }
    }

    /// Ticks the channels of the scene, as in QLC+.
    fn overwrite(&mut self, scene: FunctionId, window: &mut Window, cx: &mut Context<Self>) {
        // It can be newer than this window.
        let show = self.session.read(cx).ahead();
        let Some(function) = show.functions.get(&scene) else { return };
        let Some(values) = function.scene().map(|scene| &scene.values) else { return };
        let channels =
            values.iter().flat_map(|(&id, values)| values.keys().map(move |&at| (id, at)));
        let channels = channels.collect();
        let name = name_of(scene, function);
        self.scene = Some(scene);
        self.choice.some = true;
        self.channels.update(cx, |ticks, cx| ticks.choose(channels, cx));
        self.name.update(cx, |field, cx| field.set_value(name, window, cx));
        cx.notify();
    }

    fn start_new(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.scene = None;
        let name = new_name(&self.show);
        self.name.update(cx, |field, cx| field.set_value(name, window, cx));
        cx.notify();
    }

    fn choose_scene(&self, window: &mut Window, cx: &mut Context<Self>) {
        let pick = Pick {
            session: self.session.clone(),
            title: tr!("Select a scene to overwrite").into(),
            several: false,
            fits: |kind| matches!(kind, FunctionKind::Scene(_)),
            without: BTreeSet::new(),
            extra: None,
        };
        let this = cx.weak_entity();
        pick_functions(pick, window, cx, move |chosen, window, cx| {
            // The window behind may be closed by now.
            _ = this.update(cx, |this, cx| this.overwrite(chosen[0], window, cx));
        });
    }

    fn list_targets(&mut self, cx: &mut Context<Self>) {
        let show = &self.show;
        let widgets = |fits: fn(&WidgetKind) -> bool| {
            let all = show.console.iter().filter(|(_, it)| fits(&it.kind) && Dump::fits(it));
            all.map(|(&id, _)| (id.0, widget_title(show, id))).collect()
        };
        let mut all: Vec<_> = match self.choice.target {
            Target::Chaser => {
                let all = show.functions.iter();
                let all = all.filter(|(_, it)| matches!(it.kind, FunctionKind::Chaser(_)));
                all.map(|(&id, function)| (id.0, name_of(id, function))).collect()
            }
            Target::Button => widgets(|kind| matches!(kind, WidgetKind::Button(_))),
            Target::Slider => widgets(|kind| matches!(kind, WidgetKind::Slider(_))),
        };
        let search = self.search.read(cx).value().to_lowercase();
        all.retain(|(_, name)| {
            search.split_whitespace().all(|it| name.to_lowercase().contains(it))
        });
        // What is ticked already must not wait unseen below the others.
        all.sort_by_cached_key(|(id, name)| (!self.has(*id), name.to_lowercase(), *id));
        self.targets = all.into_iter().map(|(id, name)| (id, name.into())).collect();
        cx.notify();
    }

    fn aim_at(&mut self, target: Target, cx: &mut Context<Self>) {
        if self.choice.target == target {
            return;
        }
        self.choice.target = target;
        // A button that is not listed any more must not get the scene.
        self.widgets.clear();
        self.list_targets(cx);
    }

    /// How many get the scene, also those that the search hides.
    fn ticked(&self) -> usize {
        match self.choice.target {
            Target::Chaser => self.choice.chasers.len(),
            Target::Button | Target::Slider => self.widgets.len(),
        }
    }

    fn has(&self, target: u32) -> bool {
        match self.choice.target {
            Target::Chaser => self.choice.chasers.contains(&FunctionId(target)),
            Target::Button | Target::Slider => self.widgets.contains(&WidgetId(target)),
        }
    }

    fn tick(&mut self, target: u32, on: bool, cx: &mut Context<Self>) {
        match (self.choice.target, on) {
            (Target::Chaser, true) => _ = self.choice.chasers.insert(FunctionId(target)),
            (Target::Chaser, false) => _ = self.choice.chasers.remove(&FunctionId(target)),
            (Target::Button | Target::Slider, true) => _ = self.widgets.insert(WidgetId(target)),
            (Target::Button | Target::Slider, false) => _ = self.widgets.remove(&WidgetId(target)),
        }
        cx.notify();
    }

    fn take(&mut self, cx: &mut Context<Self>) {
        self.choice.channels = self.channels.read(cx).chosen().clone();
        let choice = self.choice.clone();
        cx.set_global(choice.clone());
        let adds_to_chasers = choice.target == Target::Chaser;
        let (name, scene) = (self.name.read(cx).value().trim().to_owned(), self.scene);
        let widgets = self.widgets.clone();
        let answer =
            self.session.update(cx, |session, cx| session.question(Request::StageValues, cx));
        let session = self.session.downgrade();
        cx.spawn(async move |_, cx| {
            // Without an answer, the user was told.
            let Ok(Answer::StageValues(stage)) = answer.await else { return };
            _ = session.update(cx, |session, cx| {
                if session.opened != choice.opened {
                    return;
                }
                let show = session.ahead();
                let dump = Dump {
                    scene: scene.unwrap_or_else(|| show.next_function_id()),
                    name: scene.is_none().then_some(name),
                    channels: choice.some.then_some(choice.channels),
                    only_lit: choice.only_lit,
                    chasers: if adds_to_chasers { choice.chasers } else { BTreeSet::new() },
                    widgets,
                };
                match dump.commands(&show, &stage) {
                    Some(commands) => session.edit(tr!("Dump DMX values").into(), commands, cx),
                    None => session.tell(tr!("The scene is not there any more."), cx),
                }
            });
        })
        .detach();
    }

    fn target_list(&self, cx: &mut Context<Self>) -> AnyElement {
        let targets = self.targets.clone();
        if targets.is_empty() {
            let searching = !self.search.read(cx).value().trim().is_empty();
            let text = match (searching, self.choice.target) {
                (true, _) => tr!("No name fits"),
                (false, Target::Chaser) => tr!("No chasers"),
                (false, Target::Button) => tr!("No buttons for functions"),
                (false, Target::Slider) => tr!("No sliders for functions"),
            };
            return empty(text, None, cx).into_any_element();
        }
        let length = targets.len();
        let height = sizes(cx).row_sm;
        let rows = cx.processor(move |this, range: Range<usize>, _, cx| {
            let row = |(id, name): &(u32, SharedString)| {
                let (id, full) = (*id, name.clone());
                let tick = Checkbox::new(("dump-target", id as usize))
                    .accessibility_label(name.clone())
                    .w_full()
                    .child(div().truncate().child(name.clone()))
                    .checked(this.has(id))
                    .on_change(cx.listener(move |this, &on, _, cx| this.tick(id, on, cx)));
                h_flex()
                    .id(("target", id as usize))
                    .w_full()
                    .h(height)
                    .px_2()
                    .child(tick)
                    .tooltip(move |window, cx| Tooltip::new(full.clone()).build(window, cx))
            };
            targets[range].iter().map(row).collect::<Vec<_>>()
        });
        uniform_list("dump-targets", length, rows).size_full().into_any_element()
    }
}

impl Render for DumpForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let some = self.choice.some;
        let which = |id: &'static str, label: SharedString, value: bool| {
            Radio::new(id).label(label).checked(some == value).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.choice.some = value;
                    cx.notify();
                },
            ))
        };
        let which = [
            which("dump-all", self.all.clone(), false),
            which("dump-some", tr!("Dump selected channels").into(), true),
        ];
        let target = self.choice.target;
        let to = |id: &'static str, label: &'static str, value: Target| {
            Radio::new(id)
                .label(label)
                .checked(target == value)
                .on_click(cx.listener(move |this, _, _, cx| this.aim_at(value, cx)))
        };
        let to = [
            to("add-to-chaser", tr!("Chaser"), Target::Chaser),
            to("add-to-button", tr!("Button"), Target::Button),
            to("add-to-slider", tr!("Slider"), Target::Slider),
        ];
        let only_lit = Checkbox::new("only-lit")
            .label(tr!("Dump only non-zero values"))
            .checked(self.choice.only_lit)
            .on_change(cx.listener(|this, &on, _, cx| {
                this.choice.only_lit = on;
                cx.notify();
            }));
        let overwrites = self.scene.is_some();
        let name = Input::new(&self.name).aria_label(tr!("Scene name")).disabled(overwrites);
        let name = h_flex()
            .gap_2()
            .child(div().id("dump-name").test_support().flex_1().child(name))
            .when(overwrites, |line| {
                line.child(
                    tool("dump-new", QlcIcon::New, tr!("A new scene instead"), true)
                        .on_click(cx.listener(|this, _, window, cx| this.start_new(window, cx))),
                )
            })
            .child(
                tool(
                    "dump-over",
                    QlcIcon::Scene,
                    tr!("Select an existing scene to overwrite"),
                    true,
                )
                .on_click(cx.listener(|this, _, window, cx| this.choose_scene(window, cx))),
            );
        let list = div()
            .h(rems(LIST))
            .border_1()
            .border_color(colours(cx).line)
            .rounded(cx.theme().radius)
            .overflow_hidden()
            .child(self.target_list(cx));
        let ticked = self.ticked();
        let targets = v_flex()
            .gap_2()
            .child(
                h_flex().flex_wrap().gap_x_4().text_sm().child(tr!("Add to:")).children(to).when(
                    ticked > 0,
                    |line| {
                        let ticked = tr!("{ticked} selected", ticked);
                        line.child(div().id("dump-ticked").test_support().child(ticked))
                    },
                ),
            )
            .child(search_field(&self.search))
            .child(list);
        v_flex()
            .gap_3()
            .child(form_line(
                if overwrites { tr!("Overwrite") } else { tr!("Scene name") },
                name,
                cx,
            ))
            .child(group(tr!("Dump options")).children(which).child(only_lit))
            .child(
                h_flex()
                    .items_start()
                    .gap_4()
                    .when(some, |line| {
                        line.child(div().flex_1().min_w_0().child(self.channels.clone()))
                    })
                    .child(targets.when_else(
                        some,
                        |targets| targets.w(rems(TARGETS)).flex_shrink_0(),
                        |targets| targets.flex_1(),
                    )),
            )
    }
}

fn new_name(show: &Show) -> String {
    tr!("New Scene From Live {number}", number = show.next_function_id().0)
}

/// Asks what of the stage goes into which scene.
pub fn ask_about_dump(session: Entity<Session>, window: &mut Window, cx: &mut App) {
    let form = cx.new(|cx| DumpForm::new(session, window, cx));
    let (shown, filled) = (form.clone(), form.clone());
    let ready = move |cx: &App| filled.read(cx).is_ready(cx);
    let width = rems(WIDTH).to_pixels(window.rem_size());
    let name = form.read(cx).name.clone();
    ask_when(tr!("Dump DMX values"), form, (tr!("OK"), ready), width, window, cx, move |_, cx| {
        let is_ready = shown.read(cx).is_ready(cx);
        if is_ready {
            shown.update(cx, |form, cx| form.take(cx));
        }
        is_ready
    });
    name.update(cx, |name, cx| {
        name.focus(window, cx);
        name.select_all(window, cx);
    });
}
