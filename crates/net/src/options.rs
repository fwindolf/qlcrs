use std::net::Ipv4Addr;
use std::str::FromStr;

use qlcrs_core::Patch;
use qlcrs_device::LineState;

/// Reads the settings of a patch. An empty one counts as missing.
#[derive(Clone, Copy, Debug)]
pub struct Options<'a>(pub &'a Patch);

impl<'a> Options<'a> {
    pub fn text(self, name: &str) -> Option<&'a str> {
        self.0.options.get(name).map(|text| text.trim()).filter(|text| !text.is_empty())
    }

    pub fn number<T: FromStr>(self, name: &str) -> Result<Option<T>, LineState> {
        let parse = |text: &str| {
            text.parse().map_err(|_| LineState::Failed(format!("{text} does not fit for {name}")))
        };
        self.text(name).map(parse).transpose()
    }

    pub fn address(self, name: &str) -> Result<Option<Ipv4Addr>, LineState> {
        let parse = |text: &str| {
            text.parse().map_err(|_| LineState::Failed(format!("{text} is not an IP address")))
        };
        self.text(name).map(parse).transpose()
    }

    /// QLC+ writes a number.
    pub fn switch(self, name: &str) -> Option<bool> {
        self.text(name).map(|text| text != "0")
    }
}
