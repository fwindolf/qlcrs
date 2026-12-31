//! The programs that talk to devices, and what is connected.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::*;
use qlcrs_api::{AdapterState, Connection, ConnectionState, Request, Snapshot};
use qlcrs_core::Patch;

use crate::parts::{empty, panel, title};
use crate::session::Session;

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
            (Some(device), _) | (None, Some(device)) => format!("{} · {device}", patch.adapter),
            _ => patch.adapter.clone(),
        }
    });
    (format!("{name} · {what}"), device)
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
        let row = |name: String, text: String, state: String, colour: Hsla| {
            h_flex()
                .min_h(px(56.0))
                .px_4()
                .py_2()
                .gap_3()
                .border_b_1()
                .border_color(theme.border)
                .child(div().size(px(9.0)).flex_shrink_0().rounded_full().bg(colour))
                .child(v_flex().flex_1().min_w_0().child(div().truncate().child(name)).child(
                    div().truncate().text_xs().text_color(theme.muted_foreground).child(text),
                ))
                .child(
                    div()
                        .max_w(relative(0.5))
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child(state),
                )
        };
        let adapters = now.devices.adapters.iter().map(|(name, state)| {
            let (text, colour) = match state {
                AdapterState::Starting => ("Starting".into(), theme.yellow),
                AdapterState::Running => ("Running".into(), theme.green),
                AdapterState::Restarting { reason } => (format!("Restarts: {reason}"), theme.red),
                AdapterState::Unsupported => ("Not supported by QLCrs yet".into(), theme.red),
            };
            let restart = {
                let (session, name) = (self.session.clone(), name.clone());
                Button::new(SharedString::from(format!("restart-{name}")))
                    .label("Restart")
                    .icon(IconName::RotateCw)
                    .small()
                    .ghost()
                    .tooltip("Lights keep their last values")
                    .disabled(*state == AdapterState::Unsupported)
                    .on_click(move |_, _, cx| {
                        let request = Request::RestartAdapter(name.clone());
                        session.update(cx, |session, cx| session.ask(request, cx));
                    })
            };
            row(name.clone(), "Can restart alone while the show goes on".into(), text, colour)
                .child(restart)
        });
        let connections = now.devices.connections.iter().map(|(connection, state)| {
            let (text, colour) = match state {
                ConnectionState::Connected => ("Connected".into(), theme.green),
                ConnectionState::Missing => {
                    ("Not plugged in. It connects as soon as it is.".into(), theme.yellow)
                }
                ConnectionState::Ambiguous(names) => {
                    (format!("Several devices fit: {}", names.join(", ")), theme.yellow)
                }
                ConnectionState::Failed(reason) => (reason.clone(), theme.red),
            };
            let (name, device) = describe(now, *connection);
            row(name, device, text, colour)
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
