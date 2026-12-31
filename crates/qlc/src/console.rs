use std::collections::BTreeSet;

use qlcrs_core::{
    Area, Button, ButtonAction, ClickAndGo, Control, Feedback, FixtureId, Frame, FunctionId, Level,
    Page, Pages, Signal, Slider, SliderDrives, Solo, Style, Trigger, Widget, WidgetId, WidgetKind,
};
use roxmltree::Node;

use crate::project::{Import, Skipped};
use crate::xml::{child, child_text, elements, number, text};

/// QLC+ 4 has one frame around everything, and QLC+ 5 has one for each page of the console.
pub(crate) fn read_console(import: &mut Import, node: Node, skip: &mut impl FnMut(String)) {
    let ids = node.descendants().filter(is_widget).filter_map(id_of).collect();
    let mut reader = Reader { ids, next: 0, import, skip };
    for node in elements(node) {
        match node.tag_name().name() {
            "Properties" => {
                let master = child(node, "GrandMaster").and_then(|node| child(node, "Input"));
                if master.is_some() {
                    (reader.skip)("VirtualConsole/GrandMaster/Input".into());
                }
            }
            _ => reader.read_widget(node, None),
        }
    }
}

struct Reader<'a, F> {
    import: &'a mut Import,
    skip: &'a mut F,
    /// All IDs in the file.
    ids: BTreeSet<u32>,
    /// Where to look for a free ID.
    next: u32,
}

fn is_widget(node: &Node) -> bool {
    child(*node, "WindowState").is_some()
}

fn id_of(node: Node) -> Option<u32> {
    // The highest number stands for none in QLC+.
    node.attribute("ID")?.trim().parse().ok().filter(|&id| id != u32::MAX)
}

fn is_true(node: Node, name: &str) -> bool {
    child_text(node, name) == Some("True")
}

impl<F: FnMut(String)> Reader<'_, F> {
    fn read_widget(&mut self, node: Node, parent: Option<WidgetId>) {
        let kind = match node.tag_name().name() {
            "Frame" | "SoloFrame" => WidgetKind::Frame(read_frame(node)),
            "Button" => WidgetKind::Button(self.read_button(node)),
            "Slider" => WidgetKind::Slider(self.read_slider(node)),
            "Label" => WidgetKind::Label,
            name => return (self.skip)(format!("VirtualConsole/{name}")),
        };
        let is_taken = |id: &u32| self.import.show.console.contains_key(&WidgetId(*id));
        let id = WidgetId(id_of(node).filter(|id| !is_taken(id)).unwrap_or_else(|| self.free_id()));
        for name in ["PIN", "Detached"] {
            if child(node, name).is_some() {
                (self.skip)(format!("VirtualConsole/{}/{name}", node.tag_name().name()));
            }
        }
        let widget = Widget {
            parent,
            page: node.attribute("Page").map_or(0, number) as u16,
            // QLC+ draws them in the order of the file.
            layer: self.import.show.console.len() as u32,
            caption: node.attribute("Caption").unwrap_or_default().into(),
            area: read_area(node),
            style: child(node, "Appearance").map(read_style).unwrap_or_default(),
            kind,
        };
        let is_frame = widget.frame().is_some();
        self.import.show.console.insert(id, widget);
        if is_frame {
            for node in elements(node).filter(is_widget) {
                self.read_widget(node, Some(id));
            }
        }
    }

    fn free_id(&mut self) -> u32 {
        // A file has far fewer widgets than there are numbers.
        while !self.ids.insert(self.next) {
            self.next += 1;
        }
        self.next
    }

    fn function(&mut self, widget: Node, id: &str) -> Option<FunctionId> {
        let id = id.trim().parse().ok().filter(|&id| id != u32::MAX)?;
        let id = FunctionId(id);
        if !self.import.show.functions.contains_key(&id) {
            let widget = name_of(widget);
            self.import.skipped.push(Skipped::WidgetFunction { widget, id });
            return None;
        }
        Some(id)
    }

    fn read_button(&mut self, node: Node) -> Button {
        let function = child(node, "Function").and_then(|node| node.attribute("ID"));
        let function = function.and_then(|id| self.function(node, id));
        let level = child(node, "Intensity")
            .filter(|node| node.attribute("Adjust") == Some("True"))
            .map(|node| number(text(node)).min(100) as u8);
        let action = child(node, "Action");
        let is_set = |name| action.and_then(|node| node.attribute(name)).map(number) == Some(1);
        Button {
            action: match action.map(text) {
                Some("Flash") => ButtonAction::Flash {
                    function,
                    level,
                    force: is_set("ForceLTP"),
                    on_top: is_set("Override"),
                },
                Some("Blackout") => ButtonAction::Blackout,
                Some("StopAll") => {
                    let fade_out = action.and_then(|node| node.attribute("FadeOut"));
                    ButtonAction::StopAll { fade_out: fade_out.map_or(0, number) }
                }
                _ => ButtonAction::Toggle { function, level },
            },
            trigger: read_trigger(node),
            icon: node.attribute("Icon").filter(|icon| !icon.is_empty()).map(Into::into),
        }
    }

    fn read_slider(&mut self, node: Node) -> Slider {
        let mode = child(node, "SliderMode");
        let mode_is = |name, value| mode.and_then(|node| node.attribute(name)) == Some(value);
        let level = child(node, "Level");
        let limit = |name, default| {
            // Like in QLC+, a limit that is left out is 0.
            level.map_or(default, |node| node.attribute(name).map_or(0, number).min(255) as u8)
        };
        let drives = match mode.map(text) {
            Some("Level") => {
                let (low, high) = (limit("LowLimit", 0), limit("HighLimit", 255));
                let show = &self.import.show;
                let channel_of = |node: Node| {
                    let id = FixtureId(node.attribute("Fixture")?.trim().parse().ok()?);
                    let channel: u16 = text(node).trim().parse().ok()?;
                    let count = show.channel_count(show.fixtures.get(&id)?);
                    (usize::from(channel) < count).then_some((id, channel))
                };
                let all: Vec<_> = level.into_iter().flat_map(elements).map(channel_of).collect();
                let count = all.iter().filter(|channel| channel.is_none()).count();
                if count > 0 {
                    let widget = name_of(node);
                    self.import.skipped.push(Skipped::WidgetChannels { widget, count });
                }
                let reset = child(node, "Reset").map(read_trigger).unwrap_or_default();
                SliderDrives::Level(Level {
                    // QLC+ sorts them and drops duplicates too.
                    channels: BTreeSet::from_iter(all.into_iter().flatten()).into_iter().collect(),
                    low: low.min(high),
                    high: high.max(low),
                    value: limit("Value", 0).clamp(low.min(high), high.max(low)),
                    follows: mode_is("Monitor", "true").then_some(reset),
                    colour: match mode.and_then(|node| node.attribute("ClickAndGoType")) {
                        None | Some("None" | "") => ClickAndGo::Nothing,
                        Some("RGB") => ClickAndGo::Rgb,
                        Some("CMY") => ClickAndGo::Cmy,
                        Some("Preset") => ClickAndGo::Preset,
                        Some(_) => ClickAndGo::Single,
                    },
                })
            }
            Some("Playback") | None => {
                let playback = child(node, "Playback");
                let function = playback.and_then(|node| child_text(node, "Function"));
                SliderDrives::Function {
                    function: function.and_then(|id| self.function(node, id)),
                    flash: playback.and_then(|node| child(node, "Flash")).map(read_trigger),
                }
            }
            Some("Submaster") => SliderDrives::Submaster { value: limit("Value", 0) },
            Some(name) => {
                (self.skip)(format!("VirtualConsole/Slider/{name}"));
                SliderDrives::Function { function: None, flash: None }
            }
        };
        Slider {
            drives,
            trigger: read_trigger(node),
            knob: node.attribute("WidgetStyle") == Some("Knob"),
            inverted: node.attribute("InvertedAppearance") == Some("true"),
            percent: mode_is("ValueDisplayStyle", "Percentage"),
            catch: node.has_attribute("CatchValues"),
        }
    }
}

/// For messages to the user.
fn name_of(node: Node) -> String {
    let kind = node.tag_name().name();
    match node.attribute("Caption").map(str::trim) {
        None | Some("") => format!("{kind} without a caption"),
        Some(caption) => format!("{kind} {caption}"),
    }
}

fn read_frame(node: Node) -> Frame {
    let trigger = |name| child(node, name).map(read_trigger).unwrap_or_default();
    let pages = child(node, "Multipage").map(|multipage| {
        let count = multipage.attribute("PagesNum").map_or(1, number).clamp(1, 1000);
        let mut pages: Vec<_> = (1..=count)
            .map(|page| Page { name: format!("Page {page}"), open: Trigger::default() })
            .collect();
        for node in elements(node).filter(|node| node.tag_name().name() == "Shortcut") {
            let page = node.attribute("Page").map_or(0, number) as usize;
            if let Some(page) = pages.get_mut(page) {
                page.open = read_trigger(node);
                if let Some(name) = node.attribute("Name").filter(|name| !name.is_empty()) {
                    page.name = name.into();
                }
            }
        }
        let first = multipage.attribute("CurrentPage").map_or(0, number);
        Pages {
            first: if first < count { first as u16 } else { 0 },
            wrap: is_true(node, "PagesLoop"),
            next: trigger("Next"),
            previous: trigger("Previous"),
            pages,
        }
    });
    Frame {
        solo: (node.tag_name().name() == "SoloFrame")
            .then(|| Solo { mixing: is_true(node, "Mixing") }),
        enabled: !is_true(node, "Disabled"),
        enable: trigger("Enable"),
        show_header: child_text(node, "ShowHeader") != Some("False"),
        show_enable_button: child_text(node, "ShowEnableButton") != Some("False"),
        collapsed: is_true(node, "Collapsed"),
        pages,
    }
}

fn read_area(node: Node) -> Area {
    let state = child(node, "WindowState");
    let value = |name| state.and_then(|node| node.attribute(name)).unwrap_or_default().trim();
    Area {
        x: value("X").parse().unwrap_or(0),
        y: value("Y").parse().unwrap_or(0),
        width: number(value("Width")),
        height: number(value("Height")),
    }
}

fn read_style(node: Node) -> Style {
    let set = |name, default| child_text(node, name).filter(|t| !t.is_empty() && *t != default);
    let colour = |name| {
        // The first byte would be the opacity, but QLC+ ignores it.
        set(name, "Default").map(|colour| number(colour) & 0xff_ffff)
    };
    Style {
        background: colour("BackgroundColor"),
        foreground: colour("ForegroundColor"),
        picture: set("BackgroundImage", "None").map(Into::into),
        font: set("Font", "Default").map(Into::into),
    }
}

/// The `<Input>` and `<Key>` in a widget or in one of its parts.
fn read_trigger(node: Node) -> Trigger {
    // Of several inputs, QLC+ keeps the last.
    let input = elements(node).filter(|node| node.tag_name().name() == "Input").last();
    Trigger {
        control: input.and_then(read_control),
        key: child_text(node, "Key").filter(|key| !key.is_empty()).map(Into::into),
    }
}

fn read_control(node: Node) -> Option<Control> {
    let universe = node.attribute("Universe")?.trim().parse().ok()?;
    let channel: u32 = node.attribute("Channel")?.trim().parse().ok()?;
    let default = Feedback::default();
    let signal = |name: &str, default: Signal| {
        let value = node.attribute(format!("{name}Value").as_str());
        let variant = node.attribute(format!("{name}Params").as_str());
        Signal {
            value: value.map_or(default.value, |value| number(value) as u8),
            variant: variant.and_then(|variant| variant.trim().parse().ok()),
        }
    };
    Some(Control {
        universe,
        // The upper half repeats the page of the widget.
        channel: channel & 0xffff,
        feedback: Feedback {
            off: signal("Lower", default.off),
            on: signal("Upper", default.on),
            elsewhere: signal("Monitor", default.elsewhere),
        },
    })
}
