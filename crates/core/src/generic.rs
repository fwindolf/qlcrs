//! The fixtures that QLC+ makes up instead of reading them from a definition: dimmers with any
//! number of channels, and rows of RGB panels.

use std::sync::Arc;

use crate::{ChannelDef, ChannelGroup, Colour, FixtureDef, FixtureMode, Physical};

/// A mode that brings its own channels, in heads of the same size.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GenericMode {
    pub name: String,
    pub channels: Vec<ChannelDef>,
    head_size: usize,
    physical: Option<Physical>,
}

/// The orders of colours that QLC+ offers for a panel.
pub const PIXEL_ORDERS: [&str; 7] = ["RGB", "BGR", "BRG", "GBR", "GRB", "RBG", "RGBW"];

fn intensity(name: String, colour: Option<Colour>, fine: bool) -> ChannelDef {
    let group = ChannelGroup::Intensity;
    ChannelDef { name, group, colour, fine, ..ChannelDef::default() }
}

/// The letters of the colours, and whether each byte of one is the fine one.
fn pixel(mode: &str) -> (&'static str, &'static [bool]) {
    let (order, bits) = mode.split_once(' ').unwrap_or((mode, ""));
    let order = PIXEL_ORDERS.into_iter().find(|known| *known == order).unwrap_or("RGB");
    (order, if bits == "16bit" { &[false, true] } else { &[false] })
}

impl GenericMode {
    pub fn dimmers(count: usize) -> Self {
        let channels = (1..=count).map(|at| intensity(format!("Dimmer {at}"), None, false));
        Self {
            name: format!("{count} channels"),
            channels: channels.collect(),
            head_size: 1,
            physical: None,
        }
    }

    /// As many whole pixels as fit into `count` channels. `mode` is the order of the colours, such
    /// as `RGB`, `GRB` or `RGBW 16bit`.
    pub fn pixels_in(mode: &str, count: usize) -> Self {
        let (order, bytes) = pixel(mode);
        Self::pixels(mode, count / (order.len() * bytes.len()))
    }

    pub fn pixels(mode: &str, pixels: usize) -> Self {
        let (order, bytes) = pixel(mode);
        let head_size = order.len() * bytes.len();
        let mut channels = Vec::new();
        for pixel in 1..=pixels {
            for letter in order.chars() {
                let (name, colour) = match letter {
                    'R' => ("Red", Colour::Red),
                    'G' => ("Green", Colour::Green),
                    'B' => ("Blue", Colour::Blue),
                    _ => ("White", Colour::White),
                };
                for &fine in bytes {
                    let suffix = if fine { " fine" } else { "" };
                    channels.push(intensity(format!("{name}{suffix} {pixel}"), Some(colour), fine));
                }
            }
        }
        Self { name: format!("{mode}, {pixels} pixels"), channels, head_size, physical: None }
    }

    /// In millimetres. Modes of other sizes are other modes.
    pub fn with_size(mut self, width: u32, height: u32) -> Self {
        self.name = format!("{}, {width} x {height} mm", self.name);
        let heads = (self.channels.len() / self.head_size) as u16;
        self.physical = Some(Physical {
            width_mm: width,
            height_mm: height,
            depth_mm: height,
            layout: Some((heads, 1)),
            ..Physical::default()
        });
        self
    }

    /// Adds the mode with its channels, unless the definition has it.
    pub fn add_to(self, def: &mut Arc<FixtureDef>) {
        if def.mode(&self.name).is_some() {
            return;
        }
        let def = Arc::make_mut(def);
        let first = def.channels.len();
        let heads: Vec<u16> = (0..self.channels.len() as u16).collect();
        let heads = heads.chunks(self.head_size).map(<[u16]>::to_vec).collect();
        def.channels.extend(self.channels);
        let channels = (first..def.channels.len()).collect();
        let (name, physical) = (self.name, self.physical);
        def.modes.push(FixtureMode { name, channels, heads, physical, ..FixtureMode::default() });
    }
}

impl FixtureDef {
    /// Without channels and modes, which come from [`GenericMode::add_to`].
    pub fn generic(manufacturer: &str, model: &str) -> Self {
        Self {
            manufacturer: manufacturer.into(),
            model: model.into(),
            kind: "Dimmer".into(),
            ..Self::default()
        }
    }
}
