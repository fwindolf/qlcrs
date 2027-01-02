//! Which devices a universe is connected with. All devices are listed by their kind, each with a tick for input,
//! output and feedback.

use std::collections::BTreeSet;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::tree::{TreeEntry, TreeEvent, TreeItem, TreeState, tree};
use gpui_kit::component::{Disableable as _, Icon, Sizable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_api::{AdapterState, Request};
use qlcrs_core::{Node, Role, Show};
use qlcrs_language::{device_name, heard, tr, translate};

use super::lines::{
    DeviceLine, ROLES, Use, connect, full_name, lines, patches, sent_to, universe, used_by,
};
use super::role_name;
use super::settings::ask_for_settings;
use crate::session::Session;
use crate::shared::parts::universe_name;
use crate::shared::tree::{folder_sign, tree_row};
use crate::theme::{colours, sizes};

/// The widths of the columns behind the name of a device, in rems.
const TICK: f32 = 5.5;

pub struct Mapping {
    session: Entity<Session>,
    /// What the list was made from.
    show: Arc<Show>,
    devices: qlcrs_api::Devices,
    universe: u16,
    kinds: Vec<(String, Vec<DeviceLine>)>,
    tree: Entity<TreeState>,
    /// Passes the focus on to the tree.
    way_in: FocusHandle,
    /// The kinds whose devices are hidden.
    closed: BTreeSet<SharedString>,
    /// The row whose details are shown. It stays when others come and go.
    chosen: Option<SharedString>,
    /// The universes that had several outputs here, and the show that they belong to. They can have
    /// several again.
    several: (u64, BTreeSet<u16>),
}

fn kind_row(kind: &str) -> SharedString {
    format!("kind-{kind}").into()
}

fn device_row(line: &DeviceLine) -> SharedString {
    format!("device-{}-{}", line.adapter, line.key).into()
}

fn nodes_row(kind: &str) -> SharedString {
    format!("nodes-{kind}").into()
}

fn node_row(kind: &str, node: &Node) -> SharedString {
    format!("node-{kind}-{}", node.address).into()
}

impl Mapping {
    pub fn new(session: Entity<Session>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&session, |this, session, cx| {
            let now = session.read(cx).now();
            if !Arc::ptr_eq(&this.show, &now.show) || this.devices != now.devices {
                this.list(cx);
            }
        })
        .detach();
        let tree = cx.new(|cx| TreeState::new(cx));
        // The tree itself cannot be reached with Tab.
        let way_in = cx.focus_handle().tab_stop(true);
        cx.on_focus(&way_in, window, |this, window, cx| {
            this.tree.update(cx, |tree, cx| {
                if tree.selected_item().is_none() {
                    tree.set_selected_index(Some(0), cx);
                }
                tree.focus(window, cx);
            });
        })
        .detach();
        cx.subscribe(&tree, |this, _, event: &TreeEvent, _| {
            match event {
                TreeEvent::Expanded(kind) => this.closed.remove(kind),
                TreeEvent::Collapsed(kind) => this.closed.insert(kind.clone()),
            };
        })
        .detach();
        cx.observe(&tree, |this, tree, cx| {
            let chosen = tree.read(cx).selected_item().map(|item| item.id.clone());
            if chosen.is_some() && this.chosen != chosen {
                this.chosen = chosen;
                // The details take room from the list.
                this.scroll_to_chosen(cx);
                cx.notify();
            }
        })
        .detach();
        let mut this = Self {
            show: Arc::default(),
            devices: qlcrs_api::Devices::default(),
            universe: 0,
            kinds: Vec::new(),
            tree,
            way_in,
            closed: BTreeSet::new(),
            chosen: None,
            several: Default::default(),
            session,
        };
        this.list(cx);
        this
    }

    pub fn show(&mut self, universe: u16, cx: &mut Context<Self>) {
        if self.universe != universe {
            self.universe = universe;
            self.chosen = None;
            self.list(cx);
        }
    }

    fn list(&mut self, cx: &mut Context<Self>) {
        let now = self.session.read(cx).now();
        (self.show, self.devices) = (now.show.clone(), now.devices.clone());
        self.kinds = lines(&self.show, &self.devices, self.universe);
        let items = self.kinds.iter().map(|(kind, devices)| {
            let devices =
                devices.iter().map(|line| TreeItem::new(device_row(line), line.name.clone()));
            let nodes = self.devices.nodes.get(kind).map_or(&[][..], |nodes| nodes);
            let heading = (!nodes.is_empty()).then(|| nodes_row(kind));
            let heading = heading.map(|row| TreeItem::new(row, tr!("Nodes")).disabled(true));
            let nodes =
                nodes.iter().map(|node| TreeItem::new(node_row(kind, node), node.name.clone()));
            let inside = devices.chain(heading).chain(nodes);
            let row = kind_row(kind);
            let is_open = !self.closed.contains(&row);
            TreeItem::new(row, kind.clone()).expanded(is_open).children(inside)
        });
        let items: Vec<_> = items.collect();
        let chosen = self.chosen.clone();
        self.tree.update(cx, |tree, cx| {
            tree.set_items(items, cx);
            let at = chosen.and_then(|row| tree.index_of(&row));
            tree.set_selected_index(at, cx);
        });
        cx.notify();
    }

    fn scroll_to_chosen(&self, cx: &mut Context<Self>) {
        self.tree.update(cx, |tree, _| {
            if let Some(at) = tree.selected_index() {
                tree.scroll_to_item(at, ScrollStrategy::Nearest);
            }
        });
    }

    fn tick(&mut self, line: &DeviceLine, role: Role, on: bool, cx: &mut Context<Self>) {
        let session = self.session.read(cx);
        let show = session.ahead();
        // What was drawn may be older than the last click.
        let all = lines(&show, &session.now().devices, self.universe);
        let mut all = all.iter().flat_map(|(_, lines)| lines);
        let line = all.find(|now| now.adapter == line.adapter && now.key == line.key);
        if self.several.0 != session.opened {
            self.several = (session.opened, BTreeSet::new());
        }
        if universe(&show, self.universe).outputs.len() > 1 {
            self.several.1.insert(self.universe);
        }
        let several = self.several.1.contains(&self.universe);
        let commands = line.and_then(|line| connect(&show, self.universe, line, role, on, several));
        if let Some(commands) = commands {
            let universe = universe_name(&show, self.universe);
            let role = translate(role_name(role));
            let label = match on {
                true => tr!("Connect {role} of {universe}", role, universe),
                false => tr!("Disconnect {role} of {universe}", role, universe),
            };
            self.session.update(cx, |session, cx| session.edit(label, commands, cx));
        }
    }

    fn device(&self, line: &DeviceLine, cx: &Context<Self>) -> AnyElement {
        let look = colours(cx);
        let row = device_row(line);
        let id = |what: &str| SharedString::from(format!("{what}-{}-{}", line.adapter, line.key));
        let ticks = ROLES.iter().zip(line.uses).map(|(&role, used)| {
            // The tick keeps its own width, so that a click beside it only selects the row.
            let cell = h_flex().w(rems(TICK)).flex_shrink_0();
            let why = match used {
                Use::Never => return cell.into_any_element(),
                Use::Free | Use::Here(_) => None,
                Use::Elsewhere(other) => {
                    Some(tr!("In use by {universe}", universe = universe_name(&self.show, other)))
                }
                Use::OtherRole if role == Role::Output => Some(tr!("In use for feedback").into()),
                Use::OtherRole => Some(tr!("In use as the output").into()),
            };
            let line = line.clone();
            let name = format!("{}, {}", translate(role_name(role)), device_name(&line.name));
            let tick = Checkbox::new(id(role_name(role)))
                .checked(matches!(used, Use::Here(_)))
                .disabled(why.is_some())
                .accessibility_label(name)
                .on_change(
                    cx.listener(move |this, &on: &bool, _, cx| this.tick(&line, role, on, cx)),
                );
            cell.id(id(&format!("{}-cell", role_name(role))))
                .child(tick)
                .when_some(why, |cell, why| {
                    cell.tooltip(move |window, cx| Tooltip::new(why.clone()).build(window, cx))
                })
                .into_any_element()
        });
        let ticks: Vec<_> = ticks.collect();
        let whole = match &line.place {
            Some(place) => format!("{}, {place}", device_name(&line.name)),
            None => device_name(&line.name),
        };
        let place = line.place.clone().map(|place| {
            div().min_w_0().truncate().text_sm().text_color(look.ink_muted).child(place)
        });
        let name = h_flex()
            .id(id("name"))
            .flex_1()
            .min_w_0()
            .pl_6()
            .gap_2()
            .child(div().min_w_0().truncate().child(device_name(&line.name)))
            .children(place)
            .tooltip(move |window, cx| Tooltip::new(whole.clone()).build(window, cx));
        let bad = line.problem.as_ref().map(|text| {
            let text = heard(text);
            div()
                .id(id("problem"))
                .max_w(relative(0.3))
                .truncate()
                .text_sm()
                .text_color(look.danger_ink)
                .child(text.clone())
                .tooltip(move |window, cx| Tooltip::new(text.clone()).build(window, cx))
        });
        h_flex()
            .id(row)
            .test_support()
            .w_full()
            .gap_2()
            .child(name)
            .children(bad)
            .children(ticks)
            .into_any_element()
    }

    fn kind(&self, entry: &TreeEntry, kind: &str, cx: &Context<Self>) -> AnyElement {
        let look = colours(cx);
        let state = self.devices.adapters.get(kind);
        let bad = match state {
            Some(AdapterState::Restarting { reason }) => {
                Some(tr!("Restarts: {reason}", reason = heard(reason)))
            }
            Some(AdapterState::Unsupported) => Some(tr!("Not supported by QLCrs yet").into()),
            _ => None,
        };
        let can_set = patches_of_kind(&self.show, kind) > 0;
        let configured = kind.to_owned();
        let universe = self.universe;
        let configure = Button::new(SharedString::from(format!("configure-{kind}")))
            .ghost()
            .small()
            .icon(IconName::Settings)
            .tooltip(if can_set { tr!("Configure") } else { tr!("Nothing is connected") })
            .accessibility_label(tr!("Configure {kind}", kind))
            .disabled(!can_set)
            .on_click(cx.listener(move |this, _, window, cx| {
                // The row would open or close.
                cx.stop_propagation();
                ask_for_settings(this.session.clone(), &configured, universe, window, cx);
            }));
        let can_restart =
            !matches!(state, None | Some(AdapterState::Starting | AdapterState::Unsupported));
        let restarted = kind.to_owned();
        let restart = Button::new(SharedString::from(format!("restart-{kind}")))
            .ghost()
            .small()
            .icon(IconName::RotateCw)
            .tooltip(match state {
                Some(AdapterState::Unsupported) => tr!("Not supported by QLCrs yet").into(),
                _ => tr!("Restart all {kind} devices", kind),
            })
            .accessibility_label(tr!("Restart all {kind} devices", kind))
            .disabled(!can_restart)
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                let request = Request::RestartAdapter(restarted.clone());
                this.session.update(cx, |session, cx| _ = session.ask(request, cx));
            }));
        let is_empty = !entry.is_folder() && bad.is_none();
        h_flex()
            .id(entry.item().id.clone())
            .test_support()
            .w_full()
            .gap_2()
            .child(match entry.is_folder() {
                true => folder_sign(entry, cx).into_any_element(),
                false => div().size_4().flex_shrink_0().into_any_element(),
            })
            .child(div().font_medium().child(kind.to_owned()))
            .child(configure)
            .child(restart)
            .children(is_empty.then(|| {
                div().text_color(look.ink_muted).child(tr!("nothing in a list" => "None"))
            }))
            .children(bad.map(|text| {
                h_flex()
                    .id(SharedString::from(format!("problem-{kind}")))
                    .test_support()
                    .min_w_0()
                    .gap_2()
                    .text_sm()
                    .text_color(look.danger_ink)
                    .child(Icon::new(IconName::TriangleAlert).small())
                    .child(div().min_w_0().truncate().child(text.clone()))
                    .tooltip(move |window, cx| Tooltip::new(text.clone()).build(window, cx))
            }))
            .into_any_element()
    }

    /// Another device in the network, and which universe of the show it gets.
    fn node(&self, kind: &str, node: &Node, cx: &App) -> AnyElement {
        let look = colours(cx);
        let gets = sent_to(&self.show, &self.devices, kind, node);
        let (got, numbers): (Vec<_>, Vec<_>) =
            gets.into_iter().map(|(id, number)| (universe_name(&self.show, id), number)).unzip();
        // Nothing of the show is sent to these, and their numbers help to find out why.
        let open: Vec<_> =
            node.universes.iter().filter(|number| !numbers.contains(number)).collect();
        let open = match open[..] {
            [] => String::new(),
            [number] => tr!("Art-Net universe {number}", number),
            _ => {
                let numbers: Vec<_> = open.iter().map(ToString::to_string).collect();
                tr!("Art-Net universes {numbers}", numbers = numbers.join(", "))
            }
        };
        let missing = match !got.is_empty() && !open.is_empty() {
            true => tr!("Nothing is sent to {open}", open),
            false => String::new(),
        };
        let gets = if got.is_empty() { open } else { got.join(", ") };
        let name = [&node.name, &node.description].into_iter().find(|name| !name.is_empty());
        let shown = name.cloned().unwrap_or_else(|| tr!("No name").into());
        let whole = [&shown, &node.description, &gets, &missing].map(String::as_str);
        let mut whole = whole.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>();
        whole.dedup();
        let whole = whole.join("\n");
        let row = node_row(kind, node);
        let silent = node.is_silent.then(|| {
            div()
                .id(SharedString::from(format!("silent-{row}")))
                .test_support()
                .flex_shrink_0()
                .text_color(look.danger_ink)
                .child(tr!("No answer"))
        });
        h_flex()
            .id(row)
            .test_support()
            .w_full()
            .pl_10()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .when(name.is_none(), |it| it.text_color(look.ink_muted))
                    .child(shown),
            )
            .child(
                div()
                    .w(rems(7.5))
                    .flex_shrink_0()
                    .text_color(look.ink_muted)
                    .child(node.address.to_string()),
            )
            // Twice as wide as the name.
            .child(
                h_flex()
                    .flex_1()
                    .flex_grow(2.0)
                    .min_w_0()
                    .gap_4()
                    .child(div().min_w_0().truncate().text_color(look.ink_muted).child(gets))
                    .children(silent),
            )
            .tooltip(move |window, cx| Tooltip::new(whole.clone()).build(window, cx))
            .into_any_element()
    }

    fn row(&self, entry: &TreeEntry, cx: &Context<Self>) -> AnyElement {
        let row = &entry.item().id;
        for (kind, devices) in &self.kinds {
            if kind_row(kind) == *row {
                return self.kind(entry, kind, cx);
            }
            if let Some(line) = devices.iter().find(|line| device_row(line) == *row) {
                return self.device(line, cx);
            }
            if nodes_row(kind) == *row {
                let text = div().pl_6().text_sm().text_color(colours(cx).ink_muted);
                return text.child(tr!("Nodes")).into_any_element();
            }
            let mut nodes = self.devices.nodes.get(kind).into_iter().flatten();
            if let Some(node) = nodes.find(|node| node_row(kind, node) == *row) {
                return self.node(kind, node, cx);
            }
        }
        div().into_any_element()
    }

    /// Where the device is used.
    fn details(&self, line: &DeviceLine, cx: &App) -> AnyElement {
        let look = colours(cx);
        let used = used_by(&self.show, &self.devices, line).into_iter();
        let mut used: Vec<_> = used
            .map(|(id, role)| {
                let universe = universe_name(&self.show, id);
                tr!("{role} of {universe}", role = translate(role_name(role)), universe)
            })
            .collect();
        if used.is_empty() {
            used.push(tr!("Not used").into());
        }
        let name = full_name(&line.adapter, &device_name(&line.name));
        v_flex()
            .id("device-details")
            .test_support()
            .max_h(rems(11.0))
            .flex_shrink_0()
            .overflow_y_scroll()
            .px_4()
            .py_3()
            .gap_1()
            .border_t_1()
            .border_color(look.line)
            .text_sm()
            .child(div().min_w_0().truncate().text_base().font_semibold().child(name))
            .children(
                line.problem
                    .as_deref()
                    .map(|text| div().text_color(look.danger_ink).child(heard(text))),
            )
            .children(used)
            .into_any_element()
    }
}

fn patches_of_kind(show: &Show, kind: &str) -> usize {
    let all = show.universes.iter().flat_map(|(&id, universe)| patches(id, universe));
    all.filter(|(_, _, patch)| patch.adapter == kind).count()
}

impl Render for Mapping {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = colours(cx);
        let titles =
            h_flex()
                .h(sizes(cx).row_sm)
                .flex_shrink_0()
                .px_2()
                .gap_2()
                .border_b_1()
                .border_color(look.line)
                .text_sm()
                .text_color(look.ink_muted)
                .child(div().flex_1().child(tr!("Device")))
                .children(ROLES.map(|role| {
                    div().w(rems(TICK)).flex_shrink_0().child(translate(role_name(role)))
                }));
        let this = cx.entity();
        let list = tree(&self.tree, move |row, entry, is_selected, _, cx| {
            tree_row(row, is_selected, cx).child(this.update(cx, |this, cx| this.row(entry, cx)))
        });
        let mut all = self.kinds.iter().flat_map(|(_, devices)| devices);
        let chosen = all.find(|line| Some(device_row(line)) == self.chosen);
        let details = chosen.map(|line| self.details(line, cx));
        v_flex()
            .size_full()
            .child(titles)
            .child(
                div()
                    // Shift and Tab would come back to the tree otherwise.
                    .when(!self.tree.focus_handle(cx).contains_focused(window, cx), |list| {
                        list.track_focus(&self.way_in)
                    })
                    .flex_1()
                    .min_h_0()
                    .child(list),
            )
            .children(details)
    }
}
