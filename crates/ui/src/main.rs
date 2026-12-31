//! The desktop user interface of QLCrs. It joins the engine or starts it.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod devices;
mod fixtures;
mod functions;
mod launch;
mod look;
mod parts;
mod session;
#[cfg(test)]
mod tests;
mod theme;

use std::env;
use std::path::{Path, PathBuf, absolute};

use app::{Options, may_close};
use gpui_kit::*;
use launch::{Launch, has_fixtures, installed_resources};
use session::Session;

const USAGE: &str = "usage: qlcrs [--socket <name>] [--resources <QLC+ folder>] [<project.qxw>]";

fn options() -> Result<Options, String> {
    let mut args = env::args_os().skip(1);
    let mut options = Options {
        launch: Launch { socket: qlcrs_api::DEFAULT_SOCKET.into(), resources: None },
        project: None,
    };
    let path = |path: &Path| absolute(path).map_err(|error| error.to_string());
    while let Some(arg) = args.next() {
        if arg == "--socket" {
            let name = args.next().and_then(|name| name.into_string().ok());
            options.launch.socket = name.ok_or(USAGE)?;
        } else if arg == "--resources" {
            let folder = PathBuf::from(args.next().ok_or(USAGE)?);
            if !has_fixtures(&folder) {
                return Err(format!("{} has no folder with fixtures", folder.display()));
            }
            options.launch.resources = Some(path(&folder)?);
        } else if arg.to_string_lossy().starts_with("--") || options.project.is_some() {
            return Err(USAGE.into());
        } else {
            // The engine may run in another folder.
            options.project = Some(path(Path::new(&arg))?);
        }
    }
    options.launch.resources = options.launch.resources.or_else(installed_resources);
    Ok(options)
}

fn main() {
    let options = options().unwrap_or_else(|error| {
        eprintln!("{error}");
        std::process::exit(2);
    });
    gpui_kit::application().with_assets(gpui_kit::assets::AllAssets).run(|cx| {
        init(cx);
        let window_options = WindowOptions {
            window_bounds: Some(WindowBounds::centered(None, size(px(1280.0), px(820.0)), cx)),
            window_min_size: Some(size(px(860.0), px(520.0))),
            titlebar: Some(TitlebarOptions { title: Some("QLCrs".into()), ..Default::default() }),
            ..Default::default()
        };
        gpui_kit::open_window(window_options, cx, |window, cx| {
            window.observe_window_appearance(|_, cx| theme::follow_system(cx)).detach();
            let session = cx.new(|cx| Session::new(options.launch, options.project, cx));
            let closing = session.clone();
            window.on_window_should_close(cx, move |window, cx| may_close(&closing, window, cx));
            cx.new(|cx| app::App::new(session, window, cx))
        })
        .detach_and_log_err(cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        cx.activate(true);
    });
}

/// Command on a Mac, Ctrl elsewhere.
macro_rules! main_key {
    ($key:literal) => {
        if cfg!(target_os = "macos") { concat!("cmd-", $key) } else { concat!("ctrl-", $key) }
    };
}

fn init(cx: &mut App) {
    gpui_kit::init(cx);
    theme::init(cx);
    cx.bind_keys([
        KeyBinding::new(main_key!("o"), app::OpenProject, None),
        KeyBinding::new(main_key!("z"), app::Undo, Some("QLCrs")),
        KeyBinding::new(main_key!("shift-z"), app::Redo, Some("QLCrs")),
        KeyBinding::new(main_key!("q"), app::Quit, None),
    ]);
}
