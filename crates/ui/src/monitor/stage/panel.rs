//! The fields for the selected fixtures beside the plan.

use std::collections::BTreeSet;

use gpui_kit::component::button::Button;
use gpui_kit::component::{Disableable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::{FixtureId, StagePlan};
use qlcrs_language::{count, tr};

use super::Stage;
use crate::icons::QlcIcon;
use crate::monitor::places::{change_places, named_all, place_of};
use crate::monitor::plan;
use crate::shared::colour_dialog::pick_colour;
use crate::shared::number_field::{Chosen, NumberField, Stepped};
use crate::shared::panel::has_panels;
use crate::shared::parts::tool;
use crate::theme::{colours, sizes};

/// Always there, or the plan would move under the mouse with the first click.
const WIDTH: Rems = rems(17.5);
const LABEL: Rems = rems(6.5);

pub struct Panel {
    ids: BTreeSet<FixtureId>,
    /// What the ranges of the fields come from.
    plan: StagePlan,
    /// Only for a single fixture.
    spot: Option<[Entity<NumberField>; 2]>,
    turn: Entity<NumberField>,
    _chosen: Vec<Subscription>,
}

impl Panel {
    pub fn fields(&self) -> impl Iterator<Item = &Entity<NumberField>> {
        self.spot.iter().flatten().chain([&self.turn])
    }
}

/// In parts of a metre or a foot.
fn thousandths(millimetres: f32, plan: &StagePlan) -> u32 {
    // Casting takes what is left of the stage for 0.
    (millimetres / plan::unit(plan) * 1000.0).round() as u32
}

impl Stage {
    /// Shows the fields with what is true now.
    pub(super) fn show_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let stage = self.show.stage.clone();
        let places = self.selected.iter().filter_map(|id| place_of(&self.show, *id));
        let turns = places.clone().map(|place| {
            place.rotation[plan::turns(&stage)].rem_euclid(360.0).round() as u32 % 360
        });
        let Some(turn) = turns.clone().next() else {
            return self.replace_panel(None, cx);
        };
        let is_mixed = turns.clone().any(|other| other != turn);
        let only = places.clone().next().filter(|_| self.selected.len() == 1);
        let spot = only.map(|place| plan::spot(&stage, place).map(|way| thousandths(way, &stage)));
        if let Some(panel) = &self.panel
            && panel.ids == self.selected
            && panel.plan == stage
        {
            panel.turn.update(cx, |field, cx| field.follow_mixed(is_mixed, window, cx));
            let values = spot.into_iter().flatten().chain([turn]);
            for (field, value) in panel.fields().zip(values) {
                field.update(cx, |field, cx| field.follow(value, window, cx));
            }
            return;
        }
        let is_operating = self.is_operating;
        let mut chosen = Vec::new();
        let size = self.selected.first().and_then(|id| self.area(*id)).map_or([0.0; 2], |it| it.1);
        let most = plan::limit(&stage, size).map(|way| thousandths(way, &stage));
        let names = match stage.is_in_feet {
            true => [tr!("Horizontal (ft)"), tr!("Vertical (ft)")],
            false => [tr!("Horizontal (m)"), tr!("Vertical (m)")],
        };
        let spot = spot.map(|spot| {
            [(0, "place-horizontal"), (1, "place-vertical")].map(|(axis, id): (usize, _)| {
                let range = 0..=most[axis];
                let field = cx.new(|cx| {
                    let mut field =
                        NumberField::decimal(id, names[axis], spot[axis], range, window, cx)
                            .aligned_to(LABEL);
                    field.disable(is_operating, window, cx);
                    field
                });
                let ids = self.selected.clone();
                chosen.push(cx.subscribe(&field, move |this, _, event: &Chosen, cx| {
                    let way = event.0 as f32 / 1000.0;
                    change_places(&this.session, tr!("Move"), &ids, cx, &mut |stage, _, place| {
                        let mut spot = plan::spot(stage, place);
                        spot[axis] = way * plan::unit(stage);
                        plan::put(stage, place, spot);
                    });
                }));
                field
            })
        });
        let field = cx.new(|cx| {
            let mut field =
                NumberField::new("place-rotation", tr!("Rotation (°)"), turn, 0..=359, window, cx)
                    .aligned_to(LABEL);
            field.follow_mixed(is_mixed, window, cx);
            field.disable(is_operating, window, cx);
            field
        });
        let ids = self.selected.clone();
        chosen.push(cx.subscribe(&field, move |this, _, event: &Chosen, cx| {
            let degrees = event.0 as f32;
            change_places(&this.session, tr!("Turn"), &ids, cx, &mut |stage, _, place| {
                place.rotation[plan::turns(stage)] = degrees;
            });
        }));
        let ids = self.selected.clone();
        chosen.push(cx.subscribe(&field, move |this, _, event: &Stepped, cx| {
            let degrees = event.0 as f32;
            change_places(&this.session, tr!("Turn"), &ids, cx, &mut |stage, _, place| {
                let turn = &mut place.rotation[plan::turns(stage)];
                *turn = (*turn + degrees).rem_euclid(360.0);
            });
        }));
        let ids = self.selected.clone();
        let panel = Panel { ids, plan: stage, spot, turn: field, _chosen: chosen };
        self.replace_panel(Some(panel), cx);
    }

    fn replace_panel(&mut self, panel: Option<Panel>, cx: &mut Context<Self>) {
        // Somebody still has to hear what was typed there last.
        let before = std::mem::replace(&mut self.panel, panel);
        cx.defer(move |_| drop(before));
    }

    /// The column beside the plan.
    pub(super) fn side(&self, cx: &mut Context<Self>) -> Div {
        let side = v_flex()
            .w(WIDTH)
            .flex_shrink_0()
            .p_3()
            .gap_2()
            .border_l_1()
            .border_color(colours(cx).line)
            .bg(colours(cx).surface);
        let Some(panel) = &self.panel else {
            let is_hinted = has_panels(cx) && !self.lamps.is_empty();
            let hint = is_hinted.then(|| tr!("Select a fixture to place it"));
            let text = div().text_color(colours(cx).ink_muted);
            return side
                .children(hint.map(|hint| text.child(hint)))
                .children(self.outside_button(cx));
        };
        let mut gels = panel.ids.iter().filter_map(|id| Some(place_of(&self.show, *id)?.gel));
        let first = gels.next().flatten();
        let has_gel = first.is_some() || gels.clone().any(|gel| gel.is_some());
        let gel = first.filter(|first| gels.all(|gel| gel == Some(*first)));
        let sample = div()
            .size_5()
            .rounded(sizes(cx).radius_sm)
            .border_1()
            .border_color(colours(cx).edge)
            .when_some(gel, |sample, gel| sample.bg(rgb(gel)));
        let muted = || div().text_sm().text_color(colours(cx).ink_muted);
        let edits = !self.is_operating;
        side.child(div().font_semibold().truncate().child(named_all(&self.show, &panel.ids)))
            .children(panel.spot.clone().into_iter().flatten())
            .child(panel.turn.clone())
            .child(
                h_flex()
                    .gap_2()
                    .child(muted().w(LABEL).child(tr!("Gel color")))
                    .child(
                        Button::new("place-gel")
                            .accessibility_label(tr!("Gel color"))
                            .tooltip(tr!("Gel color"))
                            .disabled(!edits)
                            .child(sample)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.choose_gel(gel, window, cx);
                            })),
                    )
                    .child(
                        tool(
                            "place-gel-reset",
                            QlcIcon::Close,
                            tr!("Reset gel color"),
                            edits && has_gel,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.set_gel(&this.selected.clone(), None, cx);
                        })),
                    )
                    .children((has_gel && gel.is_none()).then(|| muted().child(tr!("Mixed")))),
            )
            .children(self.outside_button(cx))
    }

    /// At the lower end, where it moves nothing else.
    fn outside_button(&self, cx: &mut Context<Self>) -> Option<Button> {
        let outside = self.outside.len();
        (outside > 0).then(|| {
            Button::new("stage-outside")
                .mt_auto()
                .label(count!(outside, "Bring back {count} fixture", "Bring back {count} fixtures"))
                .tooltip(tr!("They are outside of the plan"))
                .on_click(cx.listener(|this, _, window, cx| this.bring_back(window, cx)))
        })
    }

    fn choose_gel(&mut self, now: Option<u32>, window: &mut Window, cx: &mut Context<Self>) {
        let (this, ids) = (cx.weak_entity(), self.selected.clone());
        pick_colour(tr!("Gel color"), now.unwrap_or(0xff_ffff), window, cx, move |gel, cx| {
            // The window may be closed by now.
            _ = this.update(cx, |this, cx| this.set_gel(&ids, Some(gel), cx));
        });
    }

    fn set_gel(&mut self, ids: &BTreeSet<FixtureId>, gel: Option<u32>, cx: &mut Context<Self>) {
        change_places(&self.session, tr!("Change the gel of"), ids, cx, &mut |_, _, place| {
            place.gel = gel
        });
    }
}
