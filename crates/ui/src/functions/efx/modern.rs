//! The editor of an effect in the modern look: the shapes to choose from, the preview and the
//! heads below each other, and everything else beside them.

use std::sync::LazyLock;

use gpui_kit::component::{StyledExt as _, h_flex, v_flex};
use gpui_kit::*;
use qlcrs_core::{Efx, EfxPreview, Shape, Speed};
use qlcrs_language::{text, tr, translate};

use super::preview::{Place, STEPS};
use super::{EfxEditor, SHAPES, SPREADS};
use crate::functions::form::{label, order_segments};
use crate::functions::inspector::{has_inspector, inspector, segments, tile};
use crate::shared::parts::{test_switch, toolbar};
use crate::theme::colours;

/// Of the heads, in rems. The shape gets the rest.
const HEADS: f32 = 16.0;

/// In the order of [`SHAPES`].
static OUTLINES: LazyLock<[Vec<Place>; SHAPES.len()]> = LazyLock::new(|| {
    SHAPES.map(|(shape, _)| {
        EfxPreview::new(Efx { shape, ..Efx::default() }, Speed::default()).outline()
    })
});

impl EfxEditor {
    pub fn stand_beside(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stands_beside = true;
        self.arrange(window, cx);
    }

    pub(super) fn arrange(&mut self, window: &Window, cx: &mut Context<Self>) {
        let has_inspector = has_inspector(window, cx) && !self.stands_beside;
        if has_inspector == self.has_inspector {
            return;
        }
        self.has_inspector = has_inspector;
        self.speeds.update(cx, |speeds, cx| speeds.stand_upright(has_inspector, cx));
        self.play(cx);
        cx.notify();
    }

    pub(super) fn modern(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let runs = self.tester.read(cx).is_running(cx);
        let can_test = !self.session.read(cx).now().live.operating;
        let bar = toolbar(cx).child(div().flex_1().min_w_0().child(self.name.clone())).child(
            test_switch(can_test, runs, cx)
                .on_click(cx.listener(move |this, _, _, cx| this.test(runs, cx))),
        );
        let heads = self.head_list(window, cx).h(rems(HEADS)).flex_shrink_0();
        let work = v_flex()
            .flex_1()
            .min_w_0()
            .child(bar)
            .child(self.shapes(cx))
            .child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .px_3()
                    .pb_2()
                    .gap_2()
                    .child(self.stage(cx).flex_1())
                    .child(self.aiming(cx)),
            )
            .child(heads.border_t_1().border_color(colours(cx).line));
        h_flex().size_full().items_stretch().child(work).child(self.beside(cx))
    }

    fn shapes(&self, cx: &mut Context<Self>) -> Div {
        let chosen = self.efx().map(|efx| efx.shape);
        let shape = |(index, &(shape, name)): (usize, &(Shape, &'static str))| {
            let is_chosen = chosen == Some(shape);
            let colour = if is_chosen { colours(cx).edit_ink } else { colours(cx).ink_muted };
            let paint = move |area: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
                let side = area.size.width.min(area.size.height);
                let start = area.center() - point(side / 2.0, side / 2.0);
                let at = |&(x, y): &Place| start + point(side * (x / STEPS), side * (y / STEPS));
                let mut line = PathBuilder::stroke(px(1.5));
                line.add_polygon(&OUTLINES[index].iter().map(at).collect::<Vec<_>>(), true);
                if let Ok(line) = line.build() {
                    window.paint_path(line, colour);
                }
            };
            let picture = canvas(|_, _, _| (), paint).w_full().h(rems(2.0));
            tile(("shape-of", index), translate(name), is_chosen, picture, cx).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.change(tr!("Change the pattern"), cx, |efx| efx.shape = shape);
                }),
            )
        };
        let shapes: Vec<_> = SHAPES.iter().enumerate().map(shape).collect();
        h_flex().flex_shrink_0().px_3().py_2().gap_1().children(shapes)
    }

    fn beside(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let heading = |title: &'static str| div().font_semibold().child(title);
        let parameters = v_flex()
            .gap_3()
            .child(heading(tr!("Parameters")))
            .children(self.pairs(cx))
            .children(self.checks(cx));
        let spreads = SPREADS.map(|(_, name)| (SharedString::from(name), name));
        let order = v_flex()
            .gap_3()
            .child(segments(
                "fixture-order",
                tr!("Fixture order"),
                spreads,
                self.spread(),
                cx,
                Self::change_spread,
            ))
            .child(order_segments(
                self.efx().map(|efx| (efx.order, efx.backward)),
                cx,
                |this, order, cx| {
                    this.change(tr!("Change the run order"), cx, |efx| efx.order = order);
                },
                |this, backward, cx| {
                    this.change(tr!("Change the direction"), cx, |efx| efx.backward = backward);
                },
            ));
        let steps = text!("DMX steps per s");
        let speed = v_flex()
            .gap_3()
            .child(heading(tr!("Speed")))
            .child(self.speeds.clone())
            .child(
                h_flex()
                    .gap_2()
                    .child(label(translate(steps), cx).flex_1())
                    .child(div().id(steps).test_support().w_32().child(self.steps_field())),
            )
            .child(self.keep_pace(cx));
        let parts = [parameters.into_any_element(), speed.into_any_element()];
        inspector(parts.into_iter().chain([order.into_any_element()]), cx)
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;
    use qlcrs_core::{Command, Efx, FunctionId, FunctionKind, RunOrder, Shape, Spread};

    use crate::testing::open;

    const EFFECT: FunctionId = FunctionId(900);

    #[gpui_kit::test]
    fn everything_about_an_effect_is_in_sight(cx: &mut TestAppContext) {
        let (screen, _) = open("effect-modern", cx);
        screen.session.update(cx, |session, cx| {
            let mut function = session.now().show.functions[&FunctionId(23)].clone();
            function.kind = FunctionKind::Efx(Efx::default());
            session.edit("Add".into(), vec![Command::PutFunction(EFFECT, function)], cx);
        });
        screen.settle(cx);
        screen.show_modern(cx);
        screen.click(("function", EFFECT.0 as usize), cx);
        screen.click(("shape-of", 8_usize), cx);
        screen.click("Serial", cx);
        screen.click("Ping Pong", cx);
        screen.click("relative", cx);
        screen.click("Width", cx);
        screen.press(&["main-a"], cx);
        screen.write("40", cx);
        screen.press(&["enter"], cx);
        let wanted = Efx {
            shape: Shape::Leaf,
            spread: Spread::Serial,
            order: RunOrder::PingPong,
            relative: true,
            width: 40,
            ..Efx::default()
        };
        screen.wait(cx, |session| {
            let function = session.now().show.functions.get(&EFFECT);
            function.is_some_and(|it| it.kind == FunctionKind::Efx(wanted.clone()))
        });
    }
}
