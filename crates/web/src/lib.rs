//! The web page of QLCrs: a client of the engine that lets browsers operate the show. It speaks the web socket
//! protocol of QLC+, so pages and programs that were made for that work here, too.

mod command;
mod http;
mod page;
mod server;
mod setup;
mod talk;
#[cfg(any(test, feature = "test-support"))]
pub mod testing;
#[cfg(test)]
mod tests;
mod told;
mod upload;
mod users;

pub use self::server::{Found, Settings, WebError, found, serve};
pub use self::users::{Level, Users};

/// The port of QLC+.
pub const DEFAULT_PORT: u16 = 9999;
/// The names among the clients of the engine, for the page itself and for each browser.
const PAGE: &str = qlcrs_api::WEB_CLIENTS[0];
const BROWSER: &str = qlcrs_api::WEB_CLIENTS[1];
