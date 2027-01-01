//! The types in the repository of QLC+, as a list to search in.

use std::ops::Range;
use std::sync::Arc;

use gpui_kit::*;
use qlcrs_api::OnlineType;

use crate::theme::{colours, sizes};
use qlcrs_language::heard;

/// What is known of the repository. Nothing asks it before the user does.
#[derive(Default)]
pub enum Online {
    #[default]
    Unasked,
    Asked,
    Here(Vec<OnlineType>),
}

pub fn title_of(it: &OnlineType) -> String {
    format!("{} {}", it.manufacturer, it.model)
}

/// Whether every word of `search`, which is in lower case, is in the name.
pub fn fits(name: &str, search: &str) -> bool {
    let name = name.to_lowercase();
    search.split_whitespace().all(|word| name.contains(word))
}

/// Why something did not work, in the window that asked for it.
pub fn problem_line(id: &'static str, problem: &SharedString, cx: &App) -> AnyElement {
    let problem = heard(problem);
    let line = div().id(id).test_support().role(Role::Label);
    let line = line.aria_label(problem.clone()).text_sm().text_color(colours(cx).danger_ink);
    line.child(problem).into_any_element()
}

/// The rows that the keyboard goes through. A row that gets the focus comes into sight.
#[derive(Default)]
pub struct FocusedRows {
    handles: Vec<FocusHandle>,
    last: Option<usize>,
}

impl FocusedRows {
    /// To call when the list is drawn. Gives the row that got the focus, and the one before it.
    pub fn follow(
        &mut self,
        rows: usize,
        window: &Window,
        cx: &mut App,
    ) -> Option<(usize, Option<usize>)> {
        self.handles.resize_with(rows, || cx.focus_handle());
        let now = self.handles.iter().position(|it| it.contains_focused(window, cx));
        let before = std::mem::replace(&mut self.last, now);
        now.filter(|_| now != before).map(|now| (now, before))
    }

    pub fn handles(&self) -> &[FocusHandle] {
        &self.handles
    }
}

/// A list of names. `after` gives what stands at the right end of a row.
pub fn type_list(
    id: &'static str,
    types: Vec<OnlineType>,
    after: impl Fn(usize, &OnlineType) -> Option<AnyElement> + 'static,
) -> UniformList {
    let types = Arc::new(types);
    uniform_list(id, types.len(), move |range: Range<usize>, _, cx| {
        let row = |(at, it): (usize, &OnlineType)| {
            let name = SharedString::from(title_of(it));
            div()
                .id(SharedString::from(format!("online {}", it.file)))
                .test_support()
                .flex()
                .items_center()
                .w_full()
                .h(sizes(cx).row_sm)
                .px_2()
                .gap_2()
                .child(div().flex_1().min_w_0().truncate().child(name))
                .children(after(at, it))
        };
        range.clone().zip(&types[range]).map(row).collect::<Vec<_>>()
    })
}
