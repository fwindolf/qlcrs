//! The desktop user interface of QLCrs. It joins the engine or starts it.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::env;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::*;
use qlcrs_api::own_folder;
use qlcrs_ui::app::App;
use qlcrs_ui::arguments::{self, Ended};
use qlcrs_ui::session::Session;
use qlcrs_ui::{init, settings, theme, without_window};

fn main() {
    let mut options = match arguments::parse(env::args_os().skip(1)) {
        Ok(options) => options,
        Err(Ended::Told(text)) => return println!("{text}"),
        Err(Ended::Failed(text)) => {
            eprintln!("{text}");
            std::process::exit(2);
        }
    };
    options.check_log();
    if options.without_window {
        let stops = Arc::new(AtomicBool::new(false));
        let stop = stops.clone();
        let ended = ctrlc::set_handler(move || stop.store(true, Ordering::Relaxed))
            .map_err(|error| format!("Ctrl+C cannot be used: {error}"))
            .and_then(|()| without_window::run(options, &stops));
        if let Err(error) = ended {
            eprintln!("{error}");
            std::process::exit(1);
        }
        return;
    }
    gpui_kit::application().with_assets(gpui_kit::assets::AllAssets).run(move |cx| {
        init(cx);
        settings::load(own_folder().map(|folder| folder.join("window.json")), cx);
        theme::apply(cx);
        cx.on_app_quit(settings::finish).detach();
        let usual = WindowBounds::centered(None, size(px(1280.0), px(820.0)), cx);
        let window_options = WindowOptions {
            window_bounds: Some(match options.is_full_screen {
                true => WindowBounds::Fullscreen(usual.get_bounds()),
                false => usual,
            }),
            window_min_size: Some(size(px(860.0), px(520.0))),
            titlebar: Some(TitlebarOptions { title: Some("QLCrs".into()), ..Default::default() }),
            ..Default::default()
        };
        gpui_kit::open_window(window_options, cx, move |window, cx| {
            window.observe_window_appearance(|_, cx| theme::apply(cx)).detach();
            let session = cx.new(|cx| {
                let launch = options.launch.clone();
                let mut session = Session::new(options.launch, options.project, cx);
                session.set_operate(options.operate);
                session.notice = options.notice;
                if let Some(page) = options.web {
                    session.open_to_browsers(&launch, &page, cx);
                }
                session
            });
            cx.new(|cx| {
                let app = App::new(session, window, cx);
                app.place_close_button(options.close_button, cx);
                app
            })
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
