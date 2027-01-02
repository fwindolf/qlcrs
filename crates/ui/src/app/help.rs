//! The manual, and what the program is.

use gpui_kit::*;
use qlcrs_language::tr;

use super::{App, Page};
use crate::shared::dialog::tell;

const MANUAL: &str = "https://docs.qlcplus.org/v4/";

/// Where the manual of QLC+ 4 describes an area.
fn chapter(page: Page) -> &'static str {
    match page {
        Page::Fixtures => "fixture-manager",
        Page::Functions => "function-manager",
        Page::Shows => "show-manager",
        Page::Console => "virtual-console",
        Page::Desk => "simple-desk",
        Page::Devices => "input-output",
    }
}

impl App {
    pub(super) fn open_manual(&self, cx: &mut Context<Self>) {
        cx.open_url(&format!("{MANUAL}{}", chapter(self.page)));
    }
}

pub(super) fn about() -> [String; 4] {
    let version = tr!("Version {number}", number = env!("CARGO_PKG_VERSION"));
    [
        version,
        tr!(
            "After Q Light Controller Plus by Heikki Junnila, Massimo Callegari and contributors, \
         www.qlcplus.org. Its icons are used here."
        )
        .into(),
        tr!("QLCrs and QLC+ are under the Apache License 2.0.").into(),
        tr!(
            "The font Atkinson Hyperlegible Next is under the SIL Open Font License 1.1, the icons of \
         Lucide are under the ISC License, and the library serialport is under the Mozilla Public \
         License 2.0."
        )
        .into(),
    ]
}

pub(super) fn show_about(window: &mut Window, cx: &mut gpui_kit::App) {
    tell("QLCrs", about().into(), window, cx);
}
