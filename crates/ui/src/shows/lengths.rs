//! Asks the engine how long the functions are that only it can measure, such as matrices.

use std::collections::BTreeMap;
use std::time::Duration;

use gpui_kit::{App, Entity, Task};
use qlcrs_api::{Answer, Request};
use qlcrs_core::FunctionId;

use crate::session::Session;

/// Asks again as long as the pattern of a matrix is loading.
pub fn measure(
    session: &Entity<Session>,
    ids: Vec<FunctionId>,
    cx: &App,
) -> Task<Option<BTreeMap<FunctionId, u32>>> {
    const TIMES: usize = 50;
    const PAUSE: Duration = Duration::from_millis(200);
    let session = session.downgrade();
    cx.spawn(async move |cx| {
        for _ in 0..TIMES {
            let request = Request::Lengths(ids.clone());
            let answer = session.update(cx, |session, cx| session.question(request, cx)).ok()?;
            let Ok(Answer::Lengths(lengths)) = answer.await else { return None };
            if let Some(lengths) = lengths.into_iter().collect::<Option<Vec<_>>>() {
                return Some(ids.into_iter().zip(lengths).collect());
            }
            cx.background_executor().timer(PAUSE).await;
        }
        None
    })
}
