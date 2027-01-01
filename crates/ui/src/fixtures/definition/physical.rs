//! The page about the device itself: its lamp, lens, size and plug.

use gpui_kit::component::button::Button;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::{Disableable as _, h_flex, v_flex};
use gpui_kit::*;
use qlcrs_core::Physical;
use qlcrs_language::{text, tr, translate};

use super::draft::Copied;
use super::fields::{input, line, offers, put};
use crate::shared::form::group;

/// What a field takes.
#[derive(Clone, Copy)]
enum Takes {
    /// Anything, and these are common.
    Text(&'static [&'static str]),
    Whole {
        least: u32,
        most: u32,
    },
    Decimal {
        most: f64,
        places: usize,
    },
}

/// A property of the device. Everything that is typed goes through here.
struct Property {
    id: &'static str,
    label: &'static str,
    takes: Takes,
    get: fn(&Physical) -> String,
    /// The text is one that [`Takes::read`] gave.
    set: fn(&mut Physical, &str),
}

const BULBS: &[&str] = &[
    "CDM 70W",
    "CDM 150W",
    "CP29 5000W",
    "CP41 2000W",
    "CP60 1000W",
    "CP61 1000W",
    "CP62 1000W",
    "CP86 500W",
    "CP87 500W",
    "CP88 500W",
    "EFP 100W",
    "EFP 150W",
    "EFR 100W",
    "EFR 150W",
    "ELC 250W",
    "HMI 150W",
    "HMI 250W",
    "HMI 400W",
    "HMI 575W",
    "HMI 700W",
    "HMI 1200W",
    "HMI 4000W",
    "HSD 150W",
    "HSD 200W",
    "HSD 250W",
    "HSD 575W",
    "HTI 150W",
    "HTI 250W",
    "HTI 300W",
    "HTI 400W",
    "HTI 575W",
    "HTI 700W",
    "HTI 1200W",
    "HTI 2500W",
    "LED",
    "MSD 200W",
    "MSD 250W",
    "MSD 275W",
    "MSD Platinum 15 R 300W",
    "MSD 575W",
    "MSR 575W",
    "MSR 700W",
    "MSR 1200W",
];

const MOVEMENTS: &[&str] = &["Fixed", "Head", "Mirror", "Barrel"];

const CONNECTORS: &[&str] = &[
    "3-pin",
    "5-pin",
    "3-pin and 5-pin",
    "3-pin IP65",
    "5-pin IP65",
    "3.5 mm stereo jack",
    "Other",
];

const fn whole(most: u32) -> Takes {
    Takes::Whole { least: 0, most }
}

const DEGREES: Takes = Takes::Decimal { most: 360.0, places: 1 };

/// So many groups are in the left column.
const LEFT: usize = 3;

/// In the groups, with the words and the limits of QLC+.
const GROUPS: &[(&str, &[Property])] = &[
    (
        text!("Bulb"),
        &[
            Property {
                id: "bulb",
                label: text!("Type"),
                takes: Takes::Text(BULBS),
                get: |it| it.bulb.clone(),
                set: |it, text| it.bulb = text.into(),
            },
            Property {
                id: "lumens",
                label: text!("Lumens"),
                takes: whole(999_999),
                get: |it| it.lumens.to_string(),
                set: |it, text| it.lumens = number(text),
            },
            Property {
                id: "colour-temperature",
                label: text!("Colour temp (K)"),
                takes: whole(99_999),
                get: |it| it.colour_temperature.to_string(),
                set: |it, text| it.colour_temperature = number(text),
            },
        ],
    ),
    (
        text!("Lens"),
        &[
            Property {
                id: "lens",
                label: text!("Name"),
                takes: Takes::Text(&["Other", "PC", "Fresnel"]),
                get: |it| it.lens.clone(),
                set: |it, text| it.lens = text.into(),
            },
            Property {
                id: "least-degrees",
                label: text!("Min degrees"),
                takes: DEGREES,
                get: |it| it.beam_degrees.0.to_string(),
                set: |it, text| it.beam_degrees.0 = number(text),
            },
            Property {
                id: "most-degrees",
                label: text!("Max degrees"),
                takes: DEGREES,
                get: |it| it.beam_degrees.1.to_string(),
                set: |it, text| it.beam_degrees.1 = number(text),
            },
        ],
    ),
    (
        text!("Electrical"),
        &[
            Property {
                id: "watts",
                label: text!("Power (W)"),
                takes: whole(99_999),
                get: |it| it.watts.to_string(),
                set: |it, text| it.watts = number(text),
            },
            Property {
                id: "connector",
                label: text!("DMX connector"),
                takes: Takes::Text(CONNECTORS),
                get: |it| it.connector.clone(),
                set: |it, text| it.connector = text.into(),
            },
        ],
    ),
    (
        text!("Head(s)"),
        &[
            Property {
                id: "movement",
                label: text!("Type"),
                takes: Takes::Text(MOVEMENTS),
                get: |it| it.movement.clone(),
                set: |it, text| it.movement = text.into(),
            },
            Property {
                id: "pan-degrees",
                label: text!("Pan max degrees"),
                takes: whole(999),
                get: |it| it.pan_degrees.to_string(),
                set: |it, text| it.pan_degrees = number(text),
            },
            Property {
                id: "tilt-degrees",
                label: text!("Tilt max degrees"),
                takes: whole(999),
                get: |it| it.tilt_degrees.to_string(),
                set: |it, text| it.tilt_degrees = number(text),
            },
            Property {
                id: "layout-columns",
                label: text!("Layout columns"),
                takes: Takes::Whole { least: 1, most: 999 },
                get: |it| it.layout.unwrap_or((1, 1)).0.to_string(),
                set: |it, text| set_layout(it, |layout| layout.0 = number(text)),
            },
            Property {
                id: "layout-rows",
                label: text!("Layout rows"),
                takes: Takes::Whole { least: 1, most: 999 },
                get: |it| it.layout.unwrap_or((1, 1)).1.to_string(),
                set: |it, text| set_layout(it, |layout| layout.1 = number(text)),
            },
        ],
    ),
    (
        text!("Dimensions"),
        &[
            Property {
                id: "weight",
                label: text!("Weight (kg)"),
                takes: Takes::Decimal { most: 999.99, places: 2 },
                get: |it| it.weight_kg.to_string(),
                set: |it, text| it.weight_kg = number(text),
            },
            Property {
                id: "width",
                label: text!("Width (mm)"),
                takes: whole(9999),
                get: |it| it.width_mm.to_string(),
                set: |it, text| it.width_mm = number(text),
            },
            Property {
                id: "height",
                label: text!("Height (mm)"),
                takes: whole(9999),
                get: |it| it.height_mm.to_string(),
                set: |it, text| it.height_mm = number(text),
            },
            Property {
                id: "depth",
                label: text!("Depth (mm)"),
                takes: whole(9999),
                get: |it| it.depth_mm.to_string(),
                set: |it, text| it.depth_mm = number(text),
            },
        ],
    ),
];

fn number<T: std::str::FromStr + Default>(text: &str) -> T {
    text.parse().unwrap_or_default()
}

/// One head has no layout in the file.
fn set_layout(physical: &mut Physical, set: impl FnOnce(&mut (u16, u16))) {
    let mut layout = physical.layout.unwrap_or((1, 1));
    set(&mut layout);
    physical.layout = (layout != (1, 1)).then_some(layout);
}

impl Takes {
    /// What is typed, as it is kept. `None` if it cannot be that.
    fn read(self, typed: &str) -> Option<String> {
        match self {
            Self::Text(_) => Some(typed.to_owned()),
            Self::Whole { least, .. } if typed.trim().is_empty() => Some(least.to_string()),
            Self::Whole { least, most } => {
                typed.trim().parse().ok().map(|it: u32| it.clamp(least, most).to_string())
            }
            Self::Decimal { .. } if typed.trim().is_empty() => Some("0".into()),
            Self::Decimal { most, places } => {
                let typed: f64 = typed.trim().replace(',', ".").parse().ok()?;
                let typed = typed.is_finite().then(|| typed.clamp(0.0, most))?;
                let rounded: f64 = format!("{typed:.places$}").parse().ok()?;
                Some(rounded.to_string())
            }
        }
    }
}

fn properties() -> impl Iterator<Item = &'static Property> {
    GROUPS.iter().flat_map(|(_, properties)| *properties)
}

/// The user changed something.
pub struct Changed {
    pub now: Physical,
    /// Where it was typed.
    pub field: Option<&'static str>,
}

pub struct PhysicalForm {
    now: Physical,
    /// In the order of [`properties`].
    fields: Vec<Entity<InputState>>,
}

impl EventEmitter<Changed> for PhysicalForm {}

impl PhysicalForm {
    pub fn new(now: Physical, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let fields = properties().map(|property| {
            let text = (property.get)(&now);
            let field = cx.new(|cx| InputState::new(window, cx).default_value(text));
            cx.subscribe_in(&field, window, |this, field, event: &InputEvent, window, cx| {
                match event {
                    InputEvent::Change => {
                        let typed = field.read(cx).value();
                        if let Some(text) = property.takes.read(&typed) {
                            let before = this.now.clone();
                            (property.set)(&mut this.now, &text);
                            if this.now != before {
                                cx.emit(Changed {
                                    now: this.now.clone(),
                                    field: Some(property.id),
                                });
                            }
                        }
                    }
                    // What was taken, if that is not what was typed.
                    InputEvent::PressEnter { .. } | InputEvent::Blur => {
                        put(field, &(property.get)(&this.now), window, cx);
                    }
                    InputEvent::Focus => {}
                }
            })
            .detach();
            field
        });
        let fields = fields.collect();
        cx.observe_global::<Copied>(|_, cx| cx.notify()).detach();
        Self { now, fields }
    }

    /// Shows those of another mode.
    pub fn show(&mut self, now: Physical, window: &mut Window, cx: &mut Context<Self>) {
        self.now = now;
        for (property, field) in properties().zip(&self.fields) {
            put(field, &(property.get)(&self.now), window, cx);
        }
        cx.notify();
    }
}

impl Render for PhysicalForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut fields = self.fields.iter();
        let groups = GROUPS.iter().map(|(name, properties)| {
            let lines = properties.iter().zip(fields.by_ref()).map(|(property, field)| {
                let Property { id, label, .. } = *property;
                let label = translate(label);
                let field = match property.takes {
                    Takes::Text(all) => offers(id, label, field, all).into_any_element(),
                    _ => input(id, label, field).into_any_element(),
                };
                line(label, field, cx)
            });
            group(translate(name)).children(lines)
        });
        let mut left: Vec<_> = groups.collect();
        let right = left.split_off(LEFT);
        let can_paste = cx.try_global::<Copied>().is_some_and(|it| it.physical.is_some());
        let tools = h_flex()
            .gap_2()
            .child(Button::new("copy-physical").outline().label(tr!("Copy")).on_click(cx.listener(
                |this, _, _, cx| {
                    cx.default_global::<Copied>().physical = Some(this.now.clone());
                    cx.notify();
                },
            )))
            .child(
                Button::new("paste-physical")
                    .outline()
                    .label(tr!("Paste"))
                    .disabled(!can_paste)
                    .on_click(cx.listener(|this, _, window, cx| {
                        let copied = cx.default_global::<Copied>().physical.clone();
                        if let Some(copied) = copied {
                            this.show(copied.clone(), window, cx);
                            cx.emit(Changed { now: copied, field: None });
                        }
                    })),
            );
        let column = || v_flex().flex_1().min_w_0().gap_2();
        h_flex()
            .items_start()
            .gap_4()
            .child(column().children(left))
            .child(column().children(right).child(tools))
    }
}

#[cfg(test)]
mod tests {
    use qlcrs_core::Physical;

    use super::{Takes, properties, whole};

    #[test]
    fn what_is_typed_is_kept_within_the_limits_of_qlc() {
        assert_eq!(whole(999).read("1200"), Some("999".into()));
        assert_eq!(whole(999).read(""), Some("0".into()));
        assert_eq!(whole(999).read("-3"), None);
        let degrees = Takes::Decimal { most: 360.0, places: 1 };
        assert_eq!(degrees.read("12,5"), Some("12.5".into()));
        assert_eq!(degrees.read("400"), Some("360".into()));
        assert_eq!(degrees.read("NaN"), None);
    }

    #[test]
    fn every_field_shows_what_it_sets() {
        for property in properties() {
            let mut physical = Physical::default();
            let text = match property.takes {
                Takes::Text(all) => *all.last().unwrap(),
                _ => "7",
            };
            (property.set)(&mut physical, text);
            assert_eq!((property.get)(&physical), text, "{}", property.id);
            assert_ne!(physical, Physical::default(), "{}", property.id);
        }
    }

    #[test]
    fn one_head_has_no_layout() {
        let mut physical = Physical::default();
        for text in ["4", "1"] {
            let columns = properties().find(|it| it.id == "layout-columns").unwrap();
            (columns.set)(&mut physical, text);
        }
        assert_eq!(physical.layout, None);
    }
}
