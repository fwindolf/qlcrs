//! Runs the JavaScript of QLC+ with the interface that it gives them: the patterns of RGB matrices, and scripts.

mod process;
mod running;

use std::collections::BTreeMap;
use std::sync::mpsc::{Sender, channel};
use std::thread;

use boa_engine::object::builtins::JsArray;
use boa_engine::{Context, JsObject, JsString, JsValue, Source};
use qlcrs_core::{Pattern, Pixels};

pub use crate::process::{MOST_MEMORY, check_in_program, main};
pub use crate::running::{Running, Scripts, check};

/// A script that loops for longer than this is stuck. It also holds up the playback until then.
const MAX_ITERATIONS: u64 = 1_000_000;

type Job = Box<dyn FnOnce(&mut Machine) + Send>;

/// All scripts run on one thread of their own, because the JavaScript engine cannot move
/// between threads.
#[derive(Clone, Debug)]
pub struct JavaScript {
    jobs: Sender<Job>,
}

impl JavaScript {
    pub fn new() -> Self {
        let (jobs, queue) = channel::<Job>();
        thread::spawn(move || {
            let mut machine = Machine::default();
            machine.context.runtime_limits_mut().set_loop_iteration_limit(MAX_ITERATIONS);
            for job in queue {
                job(&mut machine);
            }
        });
        Self { jobs }
    }
}

impl Default for JavaScript {
    fn default() -> Self {
        Self::new()
    }
}

impl JavaScript {
    /// `None` if the source is not a valid script.
    pub fn load(&self, source: &str) -> Option<Box<dyn Pattern>> {
        let source = source.to_owned();
        let id = run(&self.jobs, move |machine| machine.load(&source)).flatten()?;
        Some(Box::new(Script { id, jobs: self.jobs.clone() }))
    }

    /// What a user can set, after some of it is set already: that can change how many colours the
    /// script uses. `None` if the source is not a valid script. It waits for scripts that draw at
    /// the moment.
    pub fn describe(&self, source: &str, set: &BTreeMap<String, String>) -> Option<Description> {
        let (source, set) = (source.to_owned(), set.clone());
        run(&self.jobs, move |machine| machine.describe(&source, &set)).flatten()
    }
}

/// What a user can set of a script.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Description {
    /// How many colours it uses.
    pub colours: usize,
    pub properties: Vec<Property>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Property {
    /// What the project calls it.
    pub name: String,
    /// What the user reads.
    pub label: String,
    pub kind: PropertyKind,
    /// What it is set to, or else the script's own choice.
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PropertyKind {
    /// One of these.
    List(Vec<String>),
    /// A whole number from the first to the last.
    Range(i32, i32),
    /// Any number.
    Float,
    Text,
}

/// Waits for the answer. `None` if the thread is gone.
fn run<T: Send + 'static>(
    jobs: &Sender<Job>,
    job: impl FnOnce(&mut Machine) -> T + Send + 'static,
) -> Option<T> {
    let (answer, answers) = channel();
    jobs.send(Box::new(move |machine| _ = answer.send(job(machine)))).ok()?;
    answers.recv().ok()
}

/// A script on the other thread.
#[derive(Debug)]
struct Script {
    id: u64,
    jobs: Sender<Job>,
}

impl Drop for Script {
    fn drop(&mut self) {
        let id = self.id;
        // Fails when the thread is gone, and the script with it.
        _ = self.jobs.send(Box::new(move |machine| _ = machine.scripts.remove(&id)));
    }
}

impl Pattern for Script {
    fn colour_count(&mut self) -> usize {
        let id = self.id;
        run(&self.jobs, move |machine| machine.colour_count(id)).unwrap_or(0)
    }

    fn set_colours(&mut self, colours: &[u32]) {
        let (id, colours) = (self.id, colours.to_vec());
        run(&self.jobs, move |machine| machine.set_colours(id, &colours));
    }

    fn set_property(&mut self, name: &str, value: &str) -> bool {
        let (id, name, value) = (self.id, name.to_owned(), value.to_owned());
        run(&self.jobs, move |machine| machine.set_property(id, &name, &value)).unwrap_or(false)
    }

    fn property(&mut self, name: &str) -> Option<String> {
        let (id, name) = (self.id, name.to_owned());
        run(&self.jobs, move |machine| machine.property(id, &name)).flatten()
    }

    fn colours(&mut self) -> Vec<u32> {
        let id = self.id;
        run(&self.jobs, move |machine| machine.colours(id)).unwrap_or_default()
    }

    fn step_count(&mut self, width: u32, height: u32) -> i32 {
        let id = self.id;
        run(&self.jobs, move |machine| machine.step_count(id, width, height)).unwrap_or(-1)
    }

    fn draw(&mut self, width: u32, height: u32, colour: u32, step: i32) -> Option<Pixels> {
        let id = self.id;
        run(&self.jobs, move |machine| machine.draw(id, width, height, colour, step)).flatten()
    }
}

#[derive(Default)]
struct Machine {
    context: Context,
    scripts: BTreeMap<u64, Loaded>,
    next_id: u64,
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
    fn load(&mut self, source: &str) -> Option<u64> {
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
        self.next_id += 1;
        self.scripts.insert(self.next_id, Loaded { object, version, setters, getters });
        Some(self.next_id)
    }

    fn describe(&mut self, source: &str, set: &BTreeMap<String, String>) -> Option<Description> {
        let id = self.load(source)?;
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

    fn draw(&mut self, id: u64, width: u32, height: u32, colour: u32, step: i32) -> Option<Pixels> {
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
