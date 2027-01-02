//! The fields for the selected fixtures beside the picture.

use std::collections::BTreeSet;
use std::ops::RangeInclusive;

use gpui_kit::component::button::Button;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::tab::TabBar;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, IconName, Sizable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::{FixtureId, Place, StagePlan};
use qlcrs_language::tr;
use qlcrs_stage::{Vector, corner, put_corner, stage_size};

use super::{HIGHEST, Space, rig};
use crate::monitor::places::{change_places, named_all, place_of};
use crate::monitor::plan;
use crate::shared::number_field::{Chosen, NumberField, Stepped};
use crate::theme::colours;

/// Always there, or the picture would move under the mouse with the first click.
const WIDTH: Rems = rems(18.5);
pub(super) const LABEL: Rems = rems(8.0);

/// How the fixture is fixed, as the rotation around its width.
const MOUNTINGS: [f32; 3] = [0.0, 180.0, 90.0];

/// What a field is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum About {
    Across,
    Depth,
    Height,
    Turned,
    Tilted,
    Beam,
}

use About::{Across, Beam, Depth, Height, Tilted, Turned};

pub struct Panel {
    ids: BTreeSet<FixtureId>,
    /// What the ranges of the fields come from.
    plan: StagePlan,
    fields: Vec<(About, Entity<NumberField>)>,
    _chosen: Vec<Subscription>,
}

impl Panel {
    pub fn fields(&self) -> impl Iterator<Item = &Entity<NumberField>> {
        self.fields.iter().map(|(_, field)| field)
    }
}

/// Metres in one of the unit of the stage.
pub(super) fn unit(plan: &StagePlan) -> f32 {
    plan::unit(plan) / 1000.0
}

/// In parts of a metre or a foot.
pub(super) fn thousandths(metres: f32, plan: &StagePlan) -> u32 {
    // Casting takes what is left of the stage for 0.
    (metres / unit(plan) * 1000.0).round() as u32
}

fn degrees(angle: f32) -> u32 {
    angle.rem_euclid(360.0).round() as u32 % 360
}

/// Says what is wrong in the column.
pub(super) fn problem_line(
    id: &'static str,
    text: &'static str,
    cx: &App,
) -> impl IntoElement + use<> {
    let sign = Icon::new(IconName::TriangleAlert).small().text_color(colours(cx).danger_ink);
    let line = h_flex().id(id).test_support().items_start().gap_2().child(sign);
    line.child(div().flex_1().min_w_0().child(text))
}

impl About {
    fn is_length(self) -> bool {
        matches!(self, Across | Depth | Height)
    }

    fn id(self) -> &'static str {
        match self {
            Across => "space-across",
            Depth => "space-depth",
            Height => "space-height",
            Turned => "space-turned",
            Tilted => "space-tilted",
            Beam => "space-beam",
        }
    }

    fn name(self, is_in_feet: bool) -> &'static str {
        match (self, is_in_feet) {
            (Across, false) => tr!("From the left (m)"),
            (Across, true) => tr!("From the left (ft)"),
            (Depth, false) => tr!("From the back (m)"),
            (Depth, true) => tr!("From the back (ft)"),
            (Height, false) => tr!("Height (m)"),
            (Height, true) => tr!("Height (ft)"),
            (Turned, _) => tr!("Turned (°)"),
            (Tilted, _) => tr!("Tilted (°)"),
            (Beam, _) => tr!("Beam angle (°)"),
        }
    }

    fn range(self, plan: &StagePlan, size: Vector) -> RangeInclusive<u32> {
        let stage = stage_size(plan);
        match self {
            Across => 0..=thousandths(stage.x - size.x, plan),
            Depth => 0..=thousandths(stage.z - size.z, plan),
            Height => 0..=thousandths(HIGHEST, plan),
            Turned | Tilted => 0..=359,
            Beam => 1..=170,
        }
    }

    /// `beam` is the angle without one of its own.
    fn read(self, plan: &StagePlan, place: &Place, size: Vector, beam: f32) -> u32 {
        let corner = corner(plan, place, size);
        match self {
            Across => thousandths(corner.x, plan),
            Depth => thousandths(corner.z, plan),
            Height => thousandths(corner.y, plan),
            Turned => degrees(place.rotation[1]),
            Tilted => degrees(place.rotation[0]),
            Beam => place.zoom.map_or(beam.round() as u32, u32::from),
        }
    }

    fn write(self, plan: &StagePlan, place: &mut Place, size: Vector, value: u32) {
        let length = value as f32 / 1000.0 * unit(plan);
        let before = corner(plan, place, size);
        match self {
            Across => put_corner(plan, place, Vector { x: length, ..before }),
            Depth => put_corner(plan, place, Vector { z: length, ..before }),
            Height => put_corner(plan, place, Vector { y: length, ..before }),
            Turned => place.rotation[1] = value as f32,
            Tilted => place.rotation[0] = value as f32,
            // The range of the field ends long before.
            Beam => place.zoom = Some(value as u16),
        }
    }

    fn label(self) -> &'static str {
        match self {
            Across | Depth | Height => tr!("Move"),
            Turned | Tilted => tr!("Turn"),
            Beam => tr!("Change the beam of"),
        }
    }
}

impl Space {
    /// What a field shows for the selected ones, and whether they differ.
    fn value(&self, about: About) -> Option<(u32, bool)> {
        let values = self.selected.iter().filter_map(|id| {
            let (lamp, place) = (self.lamps.get(id)?, place_of(&self.show, *id)?);
            let (plan, size, beam) = (&self.show.stage, rig::size(lamp), lamp.beam(&[]));
            let way = self.way_of(*id);
            if way == Vector::default() {
                return Some(about.read(plan, place, size, beam));
            }
            let mut dragged = place.clone();
            put_corner(plan, &mut dragged, corner(plan, place, size) + way);
            Some(about.read(plan, &dragged, size, beam))
        });
        let first = values.clone().next()?;
        Some((first, values.clone().any(|other| other != first)))
    }

    /// Shows the fields with what is true now.
    pub(super) fn show_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let plan = self.show.stage.clone();
        let size = self.selected.first().and_then(|id| self.lamps.get(id)).map(rig::size);
        let Some(size) = size else { return self.replace_panel(None, cx) };
        if let Some(panel) = &self.panel
            && panel.ids == self.selected
            && panel.plan == plan
        {
            for (about, field) in &panel.fields {
                let Some((value, is_mixed)) = self.value(*about) else { continue };
                field.update(cx, |field, cx| {
                    field.follow_mixed(is_mixed, window, cx);
                    field.follow(value, window, cx);
                });
            }
            return;
        }
        let all: &[About] = match self.selected.len() {
            1 => &[Across, Depth, Height, Turned, Tilted, Beam],
            // All of them on one spot would hide each other.
            _ => &[Depth, Height, Turned, Tilted, Beam],
        };
        let (mut fields, mut chosen) = (Vec::new(), Vec::new());
        for &about in all {
            let Some((value, is_mixed)) = self.value(about) else { continue };
            let (name, range) = (about.name(plan.is_in_feet), about.range(&plan, size));
            let field = cx.new(|cx| {
                let new = if about.is_length() { NumberField::decimal } else { NumberField::new };
                let mut field = new(about.id(), name, value, range, window, cx).aligned_to(LABEL);
                field.follow_mixed(is_mixed, window, cx);
                field.disable(self.is_operating, window, cx);
                field
            });
            let ids = self.selected.clone();
            chosen.push(cx.subscribe(&field, move |this, _, event: &Chosen, cx| {
                this.change(about, &ids, cx, |_| event.0);
            }));
            let ids = self.selected.clone();
            chosen.push(cx.subscribe(&field, move |this, _, event: &Stepped, cx| {
                this.change(about, &ids, cx, |before| before.saturating_add_signed(event.0));
            }));
            fields.push((about, field));
        }
        let ids = self.selected.clone();
        self.replace_panel(Some(Panel { ids, plan, fields, _chosen: chosen }), cx);
    }

    fn change(
        &mut self,
        about: About,
        ids: &BTreeSet<FixtureId>,
        cx: &mut Context<Self>,
        value: impl Fn(u32) -> u32,
    ) {
        let lamps = &self.lamps;
        change_places(&self.session, about.label(), ids, cx, &mut |plan, id, place| {
            let Some(lamp) = lamps.get(&id) else { return };
            let size = rig::size(lamp);
            let before = about.read(plan, place, size, lamp.beam(&[]));
            let range = about.range(plan, size);
            about.write(plan, place, size, value(before).clamp(*range.start(), *range.end()));
        });
    }

    fn replace_panel(&mut self, panel: Option<Panel>, cx: &mut Context<Self>) {
        // Somebody still has to hear what was typed there last.
        let before = std::mem::replace(&mut self.panel, panel);
        cx.defer(move |_| drop(before));
    }

    /// The column beside the picture.
    pub(super) fn side(&self, cx: &mut Context<Self>) -> Div {
        let side = v_flex()
            .w(WIDTH)
            .flex_shrink_0()
            .p_3()
            .gap_2()
            .border_l_1()
            .border_color(colours(cx).line)
            .bg(colours(cx).surface);
        if self.measure.is_some() {
            return self.measuring(side, cx);
        }
        if self.scanned.fitting.is_some() {
            return self.fitting(side, cx);
        }
        let Some(panel) = &self.panel else {
            let text = div().text_color(colours(cx).ink_muted);
            let hint = (!self.lamps.is_empty()).then(|| tr!("Select a fixture to place it"));
            let scan = self.about_scan(cx).pt_2();
            let content = v_flex().gap_2().children(hint.map(|hint| text.child(hint))).child(scan);
            let scrolls = content.size_full().overflow_y_scrollbar();
            return side.child(div().flex_1().min_h_0().child(scrolls));
        };
        let names = named_all(&self.show, &panel.ids);
        let title = div().id("space-title").font_semibold().truncate().child(names.clone());
        let title = title.tooltip(move |window, cx| Tooltip::new(names.clone()).build(window, cx));
        let fields = |is_wanted: fn(About) -> bool| {
            let fields = panel.fields.iter().filter(move |(about, _)| is_wanted(*about));
            fields.map(|(_, field)| field.clone()).collect::<Vec<_>>()
        };
        let tilted = self.value(Tilted).filter(|(_, is_mixed)| !is_mixed);
        let mounting = MOUNTINGS.iter().position(|at| Some(degrees(*at)) == tilted.map(|it| it.0));
        let mountings = TabBar::new("space-mounting")
            .segmented()
            .when_some(mounting, |tabs, at| tabs.selected_index(at))
            .children([tr!("Hangs"), tr!("Stands"), tr!("On a wall")])
            .on_click(cx.listener(|this, at: &usize, _, cx| {
                let degrees = degrees(MOUNTINGS[(*at).min(MOUNTINGS.len() - 1)]);
                this.change(Tilted, &this.selected.clone(), cx, |_| degrees);
            }));
        let measurable = self.measurable();
        let find = (!measurable.is_empty()).then(|| {
            div().pt_2().child(Button::new("space-measure").label(tr!("Find the place…")).on_click(
                cx.listener(move |this, _, window, cx| {
                    this.start_measuring(measurable.clone(), window, cx);
                }),
            ))
        });
        side.child(title)
            .children(fields(About::is_length))
            .child(h_flex().child(mountings))
            .children(fields(|about| !about.is_length()))
            .children(find)
    }
}
