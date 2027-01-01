//! The JavaScript of matrix patterns, as the program runs it.

use std::collections::BTreeMap;

use boa_engine::object::builtins::JsArray;
use boa_engine::{Context, JsObject, JsString, JsValue, Source};
use qlcrs_core::Pixels;
use serde::{Deserialize, Serialize};

use crate::{Description, Property, PropertyKind};

/// A script that loops for longer than this is stuck. It also holds up the playback until then.
const MAX_ITERATIONS: u64 = 1_000_000;

/// What the playback asks of a pattern, which it has given this number.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Question {
    pub id: u64,
    pub ask: Ask,
}

/// All are answered in their order, but `Forget` and `SetColours` have no answer.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) enum Ask {
    /// Whether this is a valid script, which the other questions are about then.
    Load(String),
    Forget,
    /// A script with these settings, which is forgotten at once.
    Describe(String, BTreeMap<String, String>),
    ColourCount,
    SetColours(Vec<u32>),
    SetProperty(String, String),
    Property(String),
    Colours,
    StepCount(u32, u32),
    Draw(Picture),
}

/// What a pattern draws: width, height, colour and step.
pub(crate) type Picture = (u32, u32, u32, i32);

fn json(answer: &impl Serialize) -> String {
    serde_json::to_string(answer).expect("numbers and texts can always be written")
}

/// Draws the patterns of matrices.
pub(crate) struct Machine {
    context: Context,
    scripts: BTreeMap<u64, Loaded>,
}

struct Loaded {
    object: JsObject,
    version: i32,
    /// The names of the functions that set the properties.
    setters: BTreeMap<String, String>,
    /// The same for those that read them.
    getters: BTreeMap<String, String>,
}

impl Machine {
    pub fn new() -> Self {
        let mut context = Context::default();
        context.runtime_limits_mut().set_loop_iteration_limit(MAX_ITERATIONS);
        Self { context, scripts: BTreeMap::new() }
    }

    /// As JSON.
    pub fn answer(&mut self, Question { id, ask }: Question) -> Option<String> {
        Some(match ask {
            Ask::Load(source) => json(&self.load(id, &source)),
            Ask::Describe(source, set) => json(&self.describe(id, &source, &set)),
            Ask::Forget => {
                self.scripts.remove(&id);
                return None;
            }
            Ask::SetColours(colours) => {
                self.set_colours(id, &colours);
                return None;
            }
            Ask::ColourCount => json(&self.colour_count(id)),
            Ask::SetProperty(name, value) => json(&self.set_property(id, &name, &value)),
            Ask::Property(name) => json(&self.property(id, &name)),
            Ask::Colours => json(&self.colours(id)),
            Ask::StepCount(width, height) => json(&self.step_count(id, width, height)),
            Ask::Draw(picture) => json(&self.draw(id, picture)),
        })
    }

    /// Returns whether it is a valid script.
    fn load(&mut self, id: u64, source: &str) -> bool {
        let loaded = self.read(source);
        let is_valid = loaded.is_some();
        self.scripts.extend(loaded.map(|loaded| (id, loaded)));
        is_valid
    }

    fn read(&mut self, source: &str) -> Option<Loaded> {
        let object = self.context.eval(Source::from_bytes(source)).ok()?.as_object()?;
        let version = self.get(&object, "apiVersion").to_i32(&mut self.context).ok()?;
        let mut functions = vec!["rgbMap", "rgbMapStepCount"];
        if version >= 3 {
            functions.push("rgbMapSetColors");
        }
        if version <= 0 || !functions.iter().all(|name| self.get(&object, name).is_callable()) {
            return None;
        }
        let (mut setters, mut getters) = (BTreeMap::new(), BTreeMap::new());
        if version >= 2 {
            let properties = self.get(&object, "properties").as_object()?;
            for property in self.items(&properties)? {
                let property = property.to_string(&mut self.context).ok()?;
                let property = property.to_std_string_lossy();
                setters.extend(accessor(&property, "write"));
                getters.extend(accessor(&property, "read"));
            }
        }
        Some(Loaded { object, version, setters, getters })
    }

    fn describe(
        &mut self,
        id: u64,
        source: &str,
        set: &BTreeMap<String, String>,
    ) -> Option<Description> {
        if !self.load(id, source) {
            return None;
        }
        for (name, value) in set {
            self.set_property(id, name, value);
        }
        let object = self.scripts[&id].object.clone();
        let mut properties = Vec::new();
        if self.scripts[&id].version >= 2 {
            let items = self.get(&object, "properties").as_object();
            for item in items.and_then(|items| self.items(&items)).unwrap_or_default() {
                let Ok(text) = item.to_string(&mut self.context) else { continue };
                let text = text.to_std_string_lossy();
                let Some(property) = property(&text) else { continue };
                let read = field(&text, "read").and_then(|name| self.call(id, name.trim(), &[]));
                let value = read.and_then(|value| value.to_string(&mut self.context).ok());
                let value = value.map_or_else(String::new, |value| value.to_std_string_lossy());
                properties.push(Property { value, ..property });
            }
        }
        let colours = self.colour_count(id);
        self.scripts.remove(&id);
        Some(Description { colours, properties })
    }

    fn colour_count(&mut self, id: u64) -> usize {
        let object = self.scripts[&id].object.clone();
        let count = self.get(&object, "acceptColors");
        if count.is_undefined() {
            return 2;
        }
        count.to_i32(&mut self.context).map_or(0, |count| count.max(0) as usize)
    }

    fn set_colours(&mut self, id: u64, colours: &[u32]) {
        if self.scripts[&id].version >= 3 {
            let colours = colours.iter().map(|&colour| JsValue::from(colour));
            let colours = JsArray::from_iter(colours, &mut self.context);
            self.call(id, "rgbMapSetColors", &[colours.into()]);
        }
    }

    fn set_property(&mut self, id: u64, name: &str, value: &str) -> bool {
        let Some(setter) = self.scripts[&id].setters.get(name).cloned() else { return false };
        self.call(id, &setter, &[JsString::from(value).into()]).is_some()
    }

    fn property(&mut self, id: u64, name: &str) -> Option<String> {
        let getter = self.scripts[&id].getters.get(name).cloned()?;
        let value = self.call(id, &getter, &[])?.to_string(&mut self.context).ok()?;
        Some(value.to_std_string_lossy())
    }

    /// Those that the script has stored, or none if it cannot tell.
    fn colours(&mut self, id: u64) -> Vec<u32> {
        if self.scripts[&id].version < 3 {
            return Vec::new();
        }
        let colours = self.call(id, "rgbMapGetColors", &[]).and_then(|colours| colours.as_object());
        let colours = colours.and_then(|colours| self.items(&colours)).unwrap_or_default();
        colours.iter().map(|colour| pixel(colour) & 0xff_ffff).collect()
    }

    fn step_count(&mut self, id: u64, width: u32, height: u32) -> i32 {
        let count = self.call(id, "rgbMapStepCount", &[width.into(), height.into()]);
        let count = count.filter(JsValue::is_number);
        count.and_then(|count| count.to_i32(&mut self.context).ok()).unwrap_or(-1)
    }

    fn draw(&mut self, id: u64, (width, height, colour, step): Picture) -> Option<Pixels> {
        let arguments = [width.into(), height.into(), colour.into(), step.into()];
        let rows = self.call(id, "rgbMap", &arguments)?.as_object()?;
        if !rows.is_array() {
            return None;
        }
        let mut pixels = Pixels::new();
        for row in self.items(&rows)? {
            let row = row.as_object().and_then(|row| self.items(&row)).unwrap_or_default();
            pixels.push(row.iter().map(pixel).collect());
        }
        Some(pixels)
    }

    fn call(&mut self, id: u64, function: &str, arguments: &[JsValue]) -> Option<JsValue> {
        let object = self.scripts[&id].object.clone();
        let function = self.get(&object, function).as_callable()?;
        // QLC+ calls them without `this` as well.
        function.call(&JsValue::undefined(), arguments, &mut self.context).ok()
    }

    fn get(&mut self, object: &JsObject, name: &str) -> JsValue {
        object.get(JsString::from(name), &mut self.context).unwrap_or_default()
    }

    /// The items of an array. Holes are undefined.
    fn items(&mut self, array: &JsObject) -> Option<Vec<JsValue>> {
        let length = self.get(array, "length").to_length(&mut self.context).ok()?;
        (0..length).map(|index| array.get(index, &mut self.context).ok()).collect()
    }
}

/// Finds a field in the description of a property, such as
/// `name:orientation|type:list|values:Horizontal,Vertical|write:setOrientation|read:getOrientation`.
fn field<'a>(property: &'a str, wanted: &str) -> Option<&'a str> {
    let mut fields = property.split('|').filter_map(|field| field.split_once(':'));
    fields.find(|(name, _)| name.trim() == wanted).map(|(_, value)| value)
}

/// The name of a property and of the function that sets or reads it.
fn accessor(property: &str, which: &str) -> Option<(String, String)> {
    Some((field(property, "name")?.to_owned(), field(property, which)?.trim().to_owned()))
}

/// Without its value.
fn property(text: &str) -> Option<Property> {
    let values = field(text, "values").unwrap_or_default().split(',');
    let kind = match field(text, "type")? {
        "list" => PropertyKind::List(values.map(str::to_owned).collect()),
        "range" => {
            let mut limits = values.map(|value| value.trim().parse().unwrap_or(0));
            let (least, most) = (limits.next()?, limits.next().unwrap_or(0));
            PropertyKind::Range(least, most.max(least))
        }
        "float" => PropertyKind::Float,
        "string" => PropertyKind::Text,
        _ => return None,
    };
    let name = field(text, "name").filter(|name| !name.is_empty())?.to_owned();
    let label = field(text, "display").map_or(name.clone(), |label| label.trim().to_owned());
    Some(Property { name, label, kind, value: String::new() })
}

/// Scripts calculate with signed 32-bit numbers and with fractions. QLC+ rounds the fractions.
fn pixel(value: &JsValue) -> u32 {
    value.as_number().map_or(0, |number| number.round() as i64 as u32)
}
