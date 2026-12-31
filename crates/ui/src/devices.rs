//! The programs that talk to devices, and what is connected.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::*;
use qlcrs_api::{AdapterState, Connection, ConnectionState, Request, Snapshot};
use qlcrs_core::Patch;

use crate::parts::{empty, panel, title};
use crate::session::Session;
use crate::theme::{colours, sizes};

pub struct Devices {
    session: Entity<Session>,
}

impl Devices {
    pub fn new(session: Entity<Session>, cx: &mut Context<Self>) -> Self {
        cx.observe(&session, |_, _, cx| cx.notify()).detach();
        Self { session }
    }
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

fn patch_of(now: &Snapshot, connection: Connection) -> Option<&Patch> {
    let universe = |id| now.show.universes.get(&id);
    match connection {
        Connection::Output(id, index) => universe(id)?.outputs.get(usize::from(index)),
        Connection::Input(id) => universe(id)?.input.as_ref(),
        Connection::Feedback(id) => universe(id)?.feedback.as_ref(),
    }
}

/// The adapter of the connection, if QLCrs has no program for it.
fn unsupported(now: &Snapshot, connection: Connection) -> Option<&str> {
    let adapter = &patch_of(now, connection)?.adapter;
    let state = now.devices.adapters.get(adapter)?;
    (*state == AdapterState::Unsupported).then_some(adapter)
}

fn describe(now: &Snapshot, connection: Connection) -> (String, String) {
    let (universe, what) = match connection {
        Connection::Output(universe, _) => (universe, "Output"),
        Connection::Input(universe) => (universe, "Input"),
        Connection::Feedback(universe) => (universe, "Feedback"),
    };
    let name = match now.show.universes.get(&universe) {
        Some(universe) if !universe.name.is_empty() => universe.name.clone(),
        _ => format!("Universe {}", universe + 1),
    };
    let device = patch_of(now, connection).map_or(String::new(), |patch| {
        match (&patch.device.name, &patch.device.id) {
            (Some(device), _) | (None, Some(device)) => format!("{}, {device}", patch.adapter),
            _ => patch.adapter.clone(),
        }
    });
    (format!("{name}, {what}"), device)
}

impl Render for Devices {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let now = self.session.read(cx).now();
        let content = v_flex().size_full().gap_4().child(title("Devices"));
        if now.devices.adapters.is_empty() {
            let text = "This project sends to no devices and listens to none.";
            return content.child(empty("No devices", text, cx)).into_any_element();
        }
        let colours = colours(cx);
        let good = (IconName::Check, colours.ok_ink);
        let waits = (IconName::LoaderCircle, colours.ink_muted);
        let question = (IconName::TriangleAlert, colours.ink);
        let missing = (IconName::Unplug, colours.danger_ink);
        let failed = (IconName::TriangleAlert, colours.danger_ink);
        let row = |name: String, text: Option<String>, state: String, look: (IconName, Rgba)| {
            let (icon, colour) = look;
            h_flex()
                .min_h(sizes().row_lg)
                .px_4()
                .py_2()
                .gap_3()
                .border_b_1()
                .border_color(theme.border)
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(div().truncate().font_medium().child(name))
                        .children(text.map(|text| {
                            div()
                                .truncate()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(text)
                        })),
                )
                .child(
                    h_flex()
                        .max_w(relative(0.5))
                        .gap_2()
                        .text_sm()
                        .text_color(colour)
                        .child(Icon::new(icon).small())
                        .child(div().min_w_0().child(state)),
                )
        };
        let adapters = now.devices.adapters.iter().map(|(name, state)| {
            let (text, look) = match state {
                AdapterState::Starting => ("Starting".into(), waits),
                AdapterState::Running => ("Running".into(), good),
                AdapterState::Restarting { reason } => (format!("Restarts: {reason}"), failed),
                AdapterState::Unsupported => ("Not supported by QLCrs yet".into(), question),
            };
            let restart = (*state != AdapterState::Unsupported).then(|| {
                let (session, name) = (self.session.clone(), name.clone());
                Button::new(SharedString::from(format!("restart-{name}")))
                    .label("Restart")
                    .icon(IconName::RotateCw)
                    .small()
                    .ghost()
                    .tooltip("The rest of the show goes on, and lights keep their last values")
                    .on_click(move |_, _, cx| {
                        let request = Request::RestartAdapter(name.clone());
                        session.update(cx, |session, cx| session.ask(request, cx));
                    })
            });
            row(name.clone(), None, text, look).children(restart)
        });
        let connections = now.devices.connections.iter().map(|(connection, state)| {
            let (text, look) = match state {
                _ if let Some(adapter) = unsupported(now, *connection) => {
                    (format!("Not used, because QLCrs cannot use {adapter} yet"), question)
                }
                ConnectionState::Connected => ("Connected".into(), good),
                ConnectionState::Missing => {
                    ("Not plugged in. It connects as soon as it is.".into(), missing)
                }
                ConnectionState::Ambiguous(names) => {
                    (format!("Several devices fit: {}", names.join(", ")), question)
                }
                ConnectionState::Failed(reason) => (reason.clone(), failed),
            };
            let (name, device) = describe(now, *connection);
            row(name, Some(device), text, look)
        });
        content
            .child(
                v_flex()
                    .id("devices")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .gap_4()
                    .child(panel(cx).flex_shrink_0().children(adapters))
                    .child(panel(cx).flex_shrink_0().children(connections)),
            )
            .into_any_element()
    }
}
