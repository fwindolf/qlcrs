//! The universes, and the devices that their values go to and come from.

mod audio;
mod mapping;
mod profile_draft;
mod profile_editor;
mod profile_forms;
mod profiles;
mod settings;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::resizable::{h_resizable, resizable_panel};
use gpui_kit::component::select::Select;
use gpui_kit::component::tab::TabBar;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::tree::{TreeItem, TreeState, tree};
use gpui_kit::component::{Icon, Sizable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_api::{AdapterState, ConnectionState, Snapshot};
use qlcrs_core::{Command, Control, Feedback, Passthrough, Role, Show};

use self::audio::Audio;
use self::mapping::Mapping;
use self::profiles::Profiles;
use crate::functions::inspector::{has_inspector, redraw_with_room};
use crate::icons::QlcIcon;
use crate::session::{ControlUsed, Session};
use crate::shared::choice::{Choices, choices, named, show};
use crate::shared::name_field::{NameField, Named};
use crate::shared::panel::{after, before, panel, split};
use crate::shared::parts::{divider, tool, toolbar, universe_name};
use crate::shared::spot::{Spot, Spotted as _};
use crate::shared::tree::{id_of, item_of, tree_row};
use crate::shared::trigger::names_of;
use crate::theme::{colours, sizes};
use qlcrs_api::lines::{self, full_name, name_of, patches, problem};
use qlcrs_language::{count, device_name, heard, text, tr, translate};

/// Of the universes in the modern look.
const LIST_WIDTH: Rems = rems(26.0);

/// How long a signal stays in sight, as in QLC+.
const SIGNAL: Duration = Duration::from_millis(300);

pub fn bindings() -> Vec<KeyBinding> {
    profiles::bindings()
}

/// What came from a controller just now.
struct Signal {
    channel: u32,
    _ends: Task<()>,
}

/// What is open beside the universes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    Mapping,
    Profile,
    Audio,
}

pub struct Devices {
    session: Entity<Session>,
    /// What the list was made from.
    show: Arc<Show>,
    opened: u64,
    passthrough: (Entity<Choices<Option<Passthrough>>>, Subscription),
    tree: Entity<TreeState>,
    /// Passes the focus on to the tree.
    way_in: FocusHandle,
    selected: u16,
    /// Selected as soon as the engine has made it.
    awaited: Option<u16>,
    /// The name of the selected universe.
    name: Entity<NameField>,
    signals: BTreeMap<u16, Signal>,
    tab: Tab,
    audio: Entity<Audio>,
    profiles: Entity<Profiles>,
    mapping: Entity<Mapping>,
    /// What was said about fixtures whose universe was deleted.
    told: Option<(u16, String)>,
    /// Without this, a signal does not have to be drawn.
    is_open: bool,
}

/// How many devices need attention.
pub fn problems(now: &Snapshot) -> usize {
    let bad_adapters = now.devices.adapters.values().filter(|state| {
        matches!(state, AdapterState::Restarting { .. } | AdapterState::Unsupported)
    });
    let bad_connections =
        now.devices.connections.iter().filter(|(_, state)| *state != ConnectionState::Connected);
    bad_adapters.count() + bad_connections.count()
}

/// Only QLC+ 5 knows all of them.
const PASSTHROUGH: &[(Option<Passthrough>, &str)] = &[
    (None, text!("Off")),
    (Some(Passthrough::Highest), text!("HTP")),
    (Some(Passthrough::Latest), text!("LTP")),
    (Some(Passthrough::Input), text!("Overwrite")),
];

impl Devices {
    pub fn new(session: Entity<Session>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        redraw_with_room(window, cx);
        cx.observe_in(&session, window, |this, session, window, cx| {
            let session = session.read(cx);
            if this.opened != session.opened {
                // The same numbers mean other universes now.
                this.opened = session.opened;
                this.signals.clear();
                this.awaited = None;
                this.select(0, window, cx);
            }
            if !Arc::ptr_eq(&this.show, &this.session.read(cx).now().show) {
                this.load(window, cx);
            }
            cx.notify();
        })
        .detach();
        cx.subscribe(&session, |this, _, used: &ControlUsed, cx| this.take_signal(used, cx))
            .detach();
        let tree = cx.new(|cx| TreeState::new(cx));
        // The tree itself cannot be reached with Tab.
        let way_in = cx.focus_handle().tab_stop(true);
        cx.on_focus(&way_in, window, |this, window, cx| this.focus(window, cx)).detach();
        cx.observe_in(&tree, window, |this, tree, window, cx| {
            let item = tree.read(cx).selected_item().and_then(|item| id_of(&item.id));
            if let Some(id) = item.map(|id| id as u16).filter(|id| *id != this.selected) {
                this.select(id, window, cx);
            }
        })
        .detach();
        let passthrough = choices(named(PASSTHROUGH), window, cx, |this, mode, _, cx| {
            this.pass_through(mode, cx);
        });
        let mut this = Self {
            passthrough,
            show: session.read(cx).now().show.clone(),
            opened: session.read(cx).opened,
            tree,
            way_in,
            selected: 0,
            awaited: None,
            name: name_field(&session, 0, window, cx),
            signals: BTreeMap::new(),
            tab: Tab::Mapping,
            audio: cx.new(|cx| Audio::new(session.clone(), cx)),
            profiles: cx.new(|cx| Profiles::new(session.clone(), window, cx)),
            mapping: cx.new(|cx| Mapping::new(session.clone(), window, cx)),
            told: None,
            is_open: false,
            session,
        };
        this.load(window, cx);
        this
    }

    fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show = self.session.read(cx).now().show.clone();
        let all = self.show.universe_range();
        let last = all.end - 1;
        // What is still on its way to the engine counts, too: the universe may only be about to go.
        let ahead = self.session.read(cx).ahead().universe_range();
        if let Some((_, text)) = self.told.take_if(|(id, _)| ahead.contains(id)) {
            self.session.update(cx, |session, cx| {
                if session.notice.as_ref() == Some(&text) {
                    session.dismiss_notice(cx);
                }
            });
        }
        let items: Vec<_> = all
            .map(|id| TreeItem::new(item_of(id.into()), universe_name(&self.show, id)))
            .collect();
        self.tree.update(cx, |tree, cx| tree.set_items(items, cx));
        let awaited = self.awaited.take_if(|id| *id <= last);
        self.select(awaited.unwrap_or(self.selected).min(last), window, cx);
    }

    fn select(&mut self, id: u16, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected != id {
            self.finish_typing(cx);
            self.selected = id;
            self.name = name_field(&self.session, id, window, cx);
        }
        show(&self.passthrough.0, &lines::universe(&self.show, id).passthrough, window, cx);
        self.mapping.update(cx, |mapping, cx| mapping.show(id, cx));
        self.profiles.update(cx, |profiles, cx| profiles.show(id, cx));
        self.tree.update(cx, |tree, cx| {
            if tree.selected_index() != Some(id.into()) {
                tree.set_selected_index(Some(id.into()), cx);
                tree.scroll_to_item(id.into(), ScrollStrategy::Nearest);
            }
        });
        cx.notify();
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.tree.update(cx, |tree, cx| tree.focus(window, cx));
    }

    pub fn finish_typing(&mut self, cx: &mut Context<Self>) {
        self.name.update(cx, |name, cx| name.finish(cx));
    }

    /// Looks for devices only as long as somebody looks at them.
    pub fn open(&mut self, is_open: bool, cx: &mut Context<Self>) {
        self.is_open = is_open;
        self.signals.clear();
        self.session.update(cx, |session, cx| session.watch_devices(is_open, cx));
        self.profiles.update(cx, |profiles, cx| profiles.open(is_open, cx));
        self.audio.update(cx, |audio, cx| audio.monitor(false, cx));
    }

    fn take_signal(&mut self, used: &ControlUsed, cx: &mut Context<Self>) {
        if !self.is_open {
            return;
        }
        let universe = used.universe;
        let ends = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SIGNAL).await;
            // The window may be closed by now.
            _ = this.update(cx, |this, cx| {
                this.signals.remove(&universe);
                cx.notify();
            });
        });
        self.signals.insert(universe, Signal { channel: used.channel, _ends: ends });
        cx.notify();
    }

    fn edit(&mut self, label: String, commands: Vec<Command>, cx: &mut Context<Self>) {
        self.session.update(cx, |session, cx| session.edit(label, commands, cx));
    }

    fn add(&mut self, cx: &mut Context<Self>) {
        let show = self.session.read(cx).ahead();
        if let Some((id, commands)) = show.add_universe() {
            self.edit(tr!("Add {universe}", universe = universe_name(&show, id)), commands, cx);
            self.awaited = Some(id);
        }
    }

    /// Not in the middle of a show, because its lights would go out.
    fn can_delete(&self, cx: &App) -> bool {
        let last = self.show.universe_range().end - 1;
        self.selected == last && last > 0 && !self.session.read(cx).now().live.operating
    }

    /// Only the last one, as in QLC+, because the others have their number from their position.
    fn delete(&mut self, cx: &mut Context<Self>) {
        if !self.can_delete(cx) {
            return;
        }
        // It would be too late for the name afterwards.
        self.finish_typing(cx);
        let show = self.session.read(cx).ahead();
        let last = show.universe_range().end - 1;
        let Some(commands) = show.delete_last_universe().filter(|_| self.selected == last) else {
            return;
        };
        let name = universe_name(&show, last);
        let fixtures = show.fixtures.values().filter(|fixture| fixture.universe == last).count();
        self.edit(tr!("Delete {name}", name), commands, cx);
        if fixtures > 0 {
            let text = count!(
                fixtures,
                "{name} is deleted. {count} fixture still has an address there.",
                "{name} is deleted. {count} fixtures still have an address there.",
                name
            );
            self.session.update(cx, |session, cx| session.tell(text.clone(), cx));
            self.told = Some((last, text));
        }
    }

    fn pass_through(&mut self, mode: Option<Passthrough>, cx: &mut Context<Self>) {
        let show = self.session.read(cx).ahead();
        if lines::universe(&show, self.selected).passthrough == mode {
            return;
        }
        let commands = show.change_universe(self.selected, |universe| universe.passthrough = mode);
        let name = universe_name(&show, self.selected);
        let label = match mode {
            Some(_) => tr!("Turn on passthrough of {name}", name),
            None => tr!("Turn off passthrough of {name}", name),
        };
        self.edit(label, commands, cx);
    }

    /// QLC+ 4 can only turn it on and off.
    fn passthrough_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let now = self.session.read(cx).now();
        let mode = lines::universe(&self.show, self.selected).passthrough;
        if now.is_qlc5 {
            let field = Select::new(&self.passthrough.0).accessibility_label(tr!("Passthrough"));
            let field = div().id("passthrough").test_support().w(rems(10.0)).child(field);
            return h_flex()
                .gap_2()
                .text_sm()
                .child(div().text_color(colours(cx).ink_muted).child(tr!("Passthrough")))
                .child(field)
                .into_any_element();
        }
        Checkbox::new("passthrough")
            .label(tr!("Passthrough"))
            .checked(mode.is_some())
            .on_change(cx.listener(|this, &on: &bool, _, cx| {
                this.pass_through(on.then_some(Passthrough::Highest), cx);
            }))
            .into_any_element()
    }

    fn universe_row(&self, id: u16, cx: &App) -> AnyElement {
        let look = colours(cx);
        let now = self.session.read(cx).now();
        let universe = lines::universe(&self.show, id);
        let fact = |name: &'static str, value: String, problem: Option<String>| {
            let whole = match &problem {
                Some(problem) => format!("{value}: {problem}"),
                None => value.clone(),
            };
            let sign = Icon::new(IconName::TriangleAlert).small().text_color(look.danger_ink);
            h_flex()
                .id(SharedString::from(format!("{name} {id}")))
                .w(relative(0.5))
                .min_w_0()
                .pr_2()
                .text_sm()
                .text_color(look.ink_muted)
                .child(
                    div().w_24().flex_shrink_0().truncate().child(format!("{}:", translate(name))),
                )
                .children(problem.is_some().then_some(sign))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .when(problem.is_some(), |value| value.text_color(look.danger_ink).pl_1())
                        .child(value),
                )
                .tooltip(move |window, cx| Tooltip::new(whole.clone()).build(window, cx))
        };
        let connected = |role: Role| {
            let all = patches(id, &universe).filter(|(_, other, _)| *other == role);
            let (names, problems): (Vec<_>, Vec<_>) = all
                .map(|(connection, _, patch)| {
                    let name = full_name(&patch.adapter, &device_name(&name_of(patch)));
                    (name, problem(&now.devices, connection, patch).map(|it| heard(&it)))
                })
                .unzip();
            let names = if names.is_empty() { tr!("None").into() } else { names.join(", ") };
            fact(role_name(role), names, problems.into_iter().flatten().next())
        };
        let profile = universe.profile.clone().unwrap_or_else(|| tr!("None").into());
        let signal = self.signals.get(&id).map(|signal| {
            let feedback = Feedback::default();
            let control = Control { universe: id, channel: signal.channel, feedback };
            let (_, name) = names_of(&self.show, Some(control));
            h_flex()
                .id(("signal", usize::from(id)))
                .test_support()
                .flex_shrink_0()
                .max_w(relative(0.5))
                .gap_2()
                .child(QlcIcon::Input.image())
                .child(div().min_w_0().truncate().child(match name.parse::<u32>() {
                    Ok(channel) => tr!("Channel {channel}", channel),
                    Err(_) => name,
                }))
        });
        let name = format!("{}: {}", u32::from(id) + 1, universe_name(&self.show, id));
        v_flex()
            .id(("universe", usize::from(id)))
            .test_support()
            .w_full()
            .child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .child(div().flex_1().min_w_0().truncate().font_medium().child(name))
                    .children(signal),
            )
            .child(h_flex().child(connected(Role::Input)).child(connected(Role::Output)))
            .child(
                h_flex()
                    .child(fact(text!("Profile"), profile, None))
                    .child(connected(Role::Feedback)),
            )
            .into_any_element()
    }
}

/// Marked for translation, and the id of its elements.
pub fn role_name(role: Role) -> &'static str {
    match role {
        Role::Input => text!("Input"),
        Role::Output => text!("Output"),
        Role::Feedback => text!("Feedback"),
    }
}

fn name_field(
    session: &Entity<Session>,
    id: u16,
    window: &mut Window,
    cx: &mut Context<Devices>,
) -> Entity<NameField> {
    let (session, named) = (session.clone(), Named::Universe(id));
    cx.new(|cx| NameField::new(session, named, tr!("Universe name"), window, cx))
}

impl Render for Devices {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let last = self.show.universe_range().end - 1;
        let why_not = match (self.selected == last, last) {
            (_, 0) => tr!("The last universe stays"),
            (false, _) => tr!("Only the last universe can be deleted"),
            _ if self.session.read(cx).now().live.operating => tr!("Not in operate mode"),
            (true, _) => tr!("Delete universe"),
        };
        let can_delete = self.can_delete(cx);
        let is_modern = has_inspector(window, cx);
        let delete = tool("delete-universe", QlcIcon::Remove, why_not, can_delete)
            .on_click(cx.listener(|this, _, _, cx| this.delete(cx)));
        let name = div().id("universe-name").test_support().w(rems(16.0)).child(self.name.clone());
        let rows = cx.entity();
        let list = tree(&self.tree, move |row, entry, is_selected, _, cx| {
            let id = id_of(&entry.item().id).unwrap_or(0) as u16;
            tree_row(row, is_selected, cx)
                .h(rems(4.75))
                .py_1()
                .child(rows.read(cx).universe_row(id, cx))
        });
        let list = div()
            // Shift and Tab would come back to the tree otherwise.
            .when(!self.tree.focus_handle(cx).contains_focused(window, cx), |list| {
                list.track_focus(&self.way_in)
            })
            .size_full()
            .child(list);
        let tabs = TabBar::new("device-tabs")
            .segmented()
            .selected_index(self.tab as usize)
            .children([tr!("Mapping"), tr!("Profile"), tr!("Audio")])
            .on_click(cx.listener(|this, &tab: &usize, _, cx| {
                this.tab = [Tab::Mapping, Tab::Profile, Tab::Audio][tab.min(2)];
                if this.tab != Tab::Audio {
                    this.audio.update(cx, |audio, cx| audio.monitor(false, cx));
                }
                cx.notify();
            }));
        let beside = match self.tab {
            Tab::Mapping => self.mapping.clone().into_any_element(),
            Tab::Profile => self.profiles.clone().into_any_element(),
            Tab::Audio => self.audio.clone().into_any_element(),
        };
        if is_modern {
            let add = Button::new("add-universe").icon(IconName::Plus).label(tr!("Universe"));
            let foot = h_flex()
                .flex_shrink_0()
                .p_2()
                .border_t_1()
                .border_color(colours(cx).line)
                .child(add.on_click(cx.listener(|this, _, _, cx| this.add(cx))))
                .child(div().flex_1())
                .child(delete);
            let list = div().flex_1().min_h_0().pt_2().child(list);
            let list = v_flex().size_full().child(list).child(foot);
            let bar = h_flex()
                .flex_shrink_0()
                .p_2()
                .gap_3()
                .child(name)
                .child(self.passthrough_view(cx))
                .child(div().flex_1())
                .child(div().child(tabs).spot(Spot::DeviceTabs));
            let width = LIST_WIDTH.to_pixels(window.rem_size());
            let (beside, about) = match self.tab {
                Tab::Profile => {
                    let (rem, all) = (window.rem_size(), window.viewport_size());
                    let wide = all.width - width - (sizes(cx).inspector + rems(4.0)).to_pixels(rem);
                    let room = size(wide, all.height - rem * 11.0);
                    let [work, list] =
                        self.profiles.update(cx, |profiles, cx| profiles.wide(room, window, cx));
                    (work.into_any_element(), Some(list))
                }
                _ => (beside, None),
            };
            let beside =
                v_flex().size_full().child(bar).child(div().flex_1().min_h_0().child(beside));
            let beside = match about {
                Some(list) => crate::shared::panel::beside(beside, list, cx),
                None => div().size_full().child(panel(beside, cx)),
            };
            return split("devices-modern", Axis::Horizontal)
                .child(resizable_panel().size(width).child(before(
                    panel(list, cx),
                    Axis::Horizontal,
                    cx,
                )))
                .child(resizable_panel().child(after(beside, Axis::Horizontal, cx)))
                .into_any_element();
        }
        let bar = toolbar(cx)
            .child(
                tool("add-universe", QlcIcon::Add, tr!("Add universe"), true)
                    .on_click(cx.listener(|this, _, _, cx| this.add(cx))),
            )
            .child(delete)
            .child(divider(cx))
            .child(name)
            .child(divider(cx))
            .child(self.passthrough_view(cx));
        let beside = v_flex()
            .size_full()
            .child(h_flex().flex_shrink_0().p_2().child(div().child(tabs).spot(Spot::DeviceTabs)))
            .child(div().flex_1().min_h_0().child(beside));
        let width = (window.viewport_size().width * 0.42).min(px(600.0));
        v_flex()
            .size_full()
            .child(bar)
            .child(
                div().flex_1().min_h_0().child(
                    h_resizable("devices-beside")
                        .child(resizable_panel().size(width).child(list))
                        .child(resizable_panel().child(beside)),
                ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{AppContext, TestAppContext};
    use qlcrs_api::{Change, Event, FromEngine};
    use qlcrs_core::{Command, Fixture};

    use crate::session::{Session, Status};
    use crate::testing::open_with;

    #[gpui_kit::test]
    fn all_devices_are_looked_for_while_the_page_is_open(cx: &mut TestAppContext) {
        // The show has no OSC. Its program fails, which is enough to see that the engine has tried it.
        let find = |name: &str| (name == "OSC").then(|| "no-such-program".into());
        let (screen, _) = open_with("watch-devices", find, cx);
        let looks = |session: &Session| session.now().devices.adapters.contains_key("OSC");
        screen.settle(cx);
        assert!(!screen.session.read_with(cx, |session, _| looks(session)));
        screen.click("Inputs/Outputs", cx);
        screen.wait(cx, looks);
        // The engine forgets a client that is gone.
        screen.session.update(cx, |session, cx| session.reconnect(cx));
        screen.wait(cx, |session| session.status == Status::Connected);
        screen.settle(cx);
        screen.wait(cx, looks);
        screen.click("Fixtures", cx);
        screen.wait(cx, |session| !looks(session));
    }

    #[gpui_kit::test]
    fn another_change_does_not_take_the_notice_about_fixtures(cx: &mut TestAppContext) {
        let (screen, _) = open_with("universe-notice", |_| None, cx);
        screen.click("Inputs/Outputs", cx);
        screen.session.update(cx, |session, cx| {
            let show = session.ahead();
            let (&id, fixture) = show.fixtures.first_key_value().unwrap();
            let moved = Fixture { universe: 2, ..fixture.clone() };
            session.edit("Move".into(), vec![Command::PutFixture(id, moved)], cx);
        });
        screen.settle(cx);
        screen.click(("universe", 2_usize), cx);
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            window.click("delete-universe", cx);
        })
        .unwrap();
        // The engine has not answered yet, and something else changes first.
        screen.session.update(cx, |session, cx| {
            assert!(session.notice.is_some());
            let now = session.now();
            let commands = now.show.change_universe(0, |universe| universe.name = "First".into());
            let change = Change { number: now.number + 1, commands, history: now.history.clone() };
            session.take(vec![FromEngine::Event(Event::Changed(change))], cx).unwrap();
        });
        assert!(screen.session.read_with(cx, |session, _| session.notice.is_some()));
    }
}
