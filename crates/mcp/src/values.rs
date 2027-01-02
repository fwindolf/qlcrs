//! Values as people write them for QLC+.

use qlcrs_core::{FOREVER, Tempo, duration};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// 0 to 255, or a text such as `50%`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Value", into = "u8")]
pub struct Level(pub u8);

impl From<Level> for u8 {
    fn from(level: Level) -> Self {
        level.0
    }
}

impl TryFrom<Value> for Level {
    type Error = String;

    fn try_from(value: Value) -> Result<Self, String> {
        let level = match &value {
            Value::Number(number) => number.as_u64().and_then(|number| u8::try_from(number).ok()),
            Value::String(text) => {
                percent(text).map(|percent| (percent * 255.0 / 100.0).round() as u8)
            }
            _ => None,
        };
        level.map(Self).ok_or_else(|| format!("{value} is no value from 0 to 255 or \"50%\""))
    }
}

/// From 0 to 100.
fn percent(text: &str) -> Option<f64> {
    let percent = text.trim().strip_suffix('%')?.trim_end().parse().ok()?;
    (0.0..=100.0).contains(&percent).then_some(percent)
}

/// A time such as `1s500ms`, or a number of milliseconds or beats.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Time(Value);

impl Time {
    pub fn new(tempo: Tempo, time: u32) -> Self {
        Self(duration::write_in(tempo, time).into())
    }

    pub fn read(&self, tempo: Tempo) -> Result<u32, String> {
        let time = match &self.0 {
            Value::String(text) if matches!(text.as_str(), "infinite" | "\u{221e}") => {
                Some(FOREVER)
            }
            Value::String(text) => duration::read_in(tempo, text),
            Value::Number(number) if tempo == Tempo::Beats => {
                duration::read_in(tempo, &number.to_string())
            }
            Value::Number(number) => number.as_u64().and_then(|number| u32::try_from(number).ok()),
            _ => None,
        };
        let unit = match tempo {
            Tempo::Time => "\"1s500ms\", a number of milliseconds",
            Tempo::Beats => "a number of beats",
        };
        time.ok_or_else(|| format!("{} is no time. Use {unit} or \"infinite\".", self.0))
    }
}

/// `#rrggbb`. An empty text is no colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Rgb(pub Option<u32>);

impl From<Rgb> for String {
    fn from(Rgb(colour): Rgb) -> Self {
        // Files can have bits for the opacity.
        colour.map_or_else(Self::new, |colour| format!("#{:06x}", colour & 0xff_ffff))
    }
}

impl TryFrom<String> for Rgb {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        if text.is_empty() {
            return Ok(Self(None));
        }
        let digits = text.strip_prefix('#').filter(|digits| digits.len() == 6);
        let colour = digits.and_then(|digits| u32::from_str_radix(digits, 16).ok());
        colour.map(Some).map(Self).ok_or_else(|| format!("\"{text}\" is no colour like #ff8800"))
    }
}

/// Numbers count from 1 for the agent.
pub fn from_one<T: TryFrom<u32>>(number: u32, what: &str) -> Result<T, String> {
    let index = number.checked_sub(1).and_then(|index| T::try_from(index).ok());
    index.ok_or_else(|| format!("There is no {what} {number}. They count from 1."))
}

pub fn parse<T: DeserializeOwned>(fields: Map<String, Value>) -> Result<T, String> {
    serde_json::from_value(fields.into()).map_err(|error| format!("{error}."))
}

/// Takes these fields out of the others.
pub fn split(fields: &mut Map<String, Value>, names: &[&str]) -> Map<String, Value> {
    names.iter().filter_map(|name| fields.remove_entry(*name)).collect()
}

/// Without the digits that a shorter number only gets by becoming a longer one.
pub fn to_thousandth(number: f32) -> f64 {
    (f64::from(number) * 1000.0).round() / 1000.0
}

/// Without the fields that are empty.
pub fn write(value: impl Serialize) -> Value {
    fn clean(value: &mut Value) {
        match value {
            Value::Object(fields) => {
                fields.retain(|_, value| !value.is_null());
                fields.values_mut().for_each(clean);
            }
            Value::Array(list) => list.iter_mut().for_each(clean),
            _ => {}
        }
    }
    let mut value = serde_json::to_value(value).expect("it only has what JSON has");
    clean(&mut value);
    value
}

pub fn set<T>(field: &mut T, new: Option<T>) {
    if let Some(new) = new {
        *field = new;
    }
}
