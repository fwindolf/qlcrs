//! All functions as cards. A click starts or stops one.

use std::collections::BTreeMap;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::{Function, FunctionId, FunctionKind, Show};

use crate::look::{Light, Look, colours_of};
use crate::parts::{chip, count, empty, focus_ring, title};
use crate::session::Session;
use crate::theme::{colours, sizes};

const CARD_WIDTH: f32 = 230.0;
const GAP: f32 = 12.0;
/// Room around the rows for the focus ring, which the list would cut off otherwise.
const RING: f32 = 4.0;

pub struct Functions {
    session: Entity<Session>,
    search: Entity<InputState>,
    kind: Option<&'static str>,
    /// What the list below was made from.
    show: Arc<Show>,
    /// By name, only what the filters let through.
    listed: Vec<FunctionId>,
    colours: BTreeMap<FunctionId, Vec<Light>>,
    scroll: UniformListScrollHandle,
}

struct Kind {
    name: &'static str,
    plural: &'static str,
    icon: IconName,
}

fn kind_of(kind: &FunctionKind) -> Kind {
    let (name, plural, icon) = match kind {
        FunctionKind::Scene(_) => ("Scene", "Scenes", IconName::Lightbulb),
        FunctionKind::Collection(_) => ("Collection", "Collections", IconName::Layers),
        FunctionKind::Chaser(_) => ("Chaser", "Chasers", IconName::ListOrdered),
        FunctionKind::Sequence(_) => ("Sequence", "Sequences", IconName::ListVideo),
        FunctionKind::Efx(_) => ("Effect", "Effects", IconName::Orbit),
        FunctionKind::Matrix(_) => ("RGB matrix", "RGB matrices", IconName::Grid3x3),
    };
    Kind { name, plural, icon }
}

/// In the order of the filters.
const KINDS: [&str; 6] = ["Scene", "Collection", "Chaser", "Sequence", "Effect", "RGB matrix"];

fn content_of(function: &Function, show: &Show) -> String {
    match &function.kind {
        FunctionKind::Scene(scene) => count(scene.values.len(), "fixture"),
        FunctionKind::Collection(functions) => count(functions.len(), "function"),
        FunctionKind::Chaser(chaser) => count(chaser.steps.len(), "step"),
        FunctionKind::Sequence(sequence) => count(sequence.steps.len(), "step"),
        FunctionKind::Efx(efx) => count(efx.fixtures.len(), "fixture"),
        FunctionKind::Matrix(matrix) => {
            let group = matrix.group.and_then(|group| show.groups.get(&group));
            group.map_or("no group".into(), |group| group.name.clone())
        }
    }
}

impl Functions {
    pub fn new(session: Entity<Session>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search functions"));
        cx.subscribe(&search, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.list(cx);
            }
        })
        .detach();
        cx.observe(&session, |this, session, cx| {
            if !Arc::ptr_eq(&this.show, &session.read(cx).now().show) {
                this.load(cx);
                this.list(cx);
            }
            cx.notify();
        })
        .detach();
        let mut this = Self {
            session,
            search,
            kind: None,
            show: Arc::default(),
            listed: Vec::new(),
            colours: BTreeMap::new(),
            scroll: UniformListScrollHandle::new(),
        };
        this.load(cx);
        this.list(cx);
        this
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        self.show = self.session.read(cx).now().show.clone();
        let show = &self.show;
        let looks = (show.fixtures.iter())
            .map(|(&id, fixture)| (id, Look::new(show, fixture)))
            .collect::<BTreeMap<_, _>>();
        self.colours =
            show.functions.keys().map(|&id| (id, colours_of(show, &looks, id))).collect();
    }

    fn list(&mut self, cx: &mut Context<Self>) {
        let search = self.search.read(cx).value().to_lowercase();
        let mut listed: Vec<_> = (self.show.functions.iter())
            .filter(|(_, function)| {
                self.kind.is_none_or(|kind| kind_of(&function.kind).name == kind)
            })
            .map(|(&id, function)| (function.name.to_lowercase(), id))
            .filter(|(name, _)| search.split_whitespace().all(|word| name.contains(word)))
            .collect();
        listed.sort();
        self.listed = listed.into_iter().map(|(_, id)| id).collect();
        cx.notify();
    }

    fn filters(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut filters = vec![(None, "All", self.show.functions.len())];
        for kind in KINDS {
            let mut of_kind =
                self.show.functions.values().map(|f| kind_of(&f.kind)).filter(|k| k.name == kind);
            if let Some(first) = of_kind.next() {
                filters.push((Some(kind), first.plural, of_kind.count() + 1));
            }
        }
        h_flex().flex_wrap().gap_2().children(filters.into_iter().map(|(kind, label, count)| {
            chip(label, count, self.kind == kind, cx).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.kind = kind;
                    this.scroll.scroll_to_item(0, ScrollStrategy::Top);
                    this.list(cx);
                },
            ))
        }))
    }

    fn card(&self, id: FunctionId, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let function = self.show.functions.get(&id)?;
        let active = self.session.read(cx).is_active(id);
        let Kind { name, icon, .. } = kind_of(&function.kind);
        let label = match function.name.trim() {
            "" => format!("{name} {}", id.0),
            name => name.to_owned(),
        };
        let theme = cx.theme();
        let tokens = colours(cx);
        let shown = self.colours.get(&id).map_or(&[][..], Vec::as_slice);
        let session = self.session.clone();
        let card = h_flex()
            .id(("function", id.0 as usize))
            .role(Role::Button)
            .aria_label(label.clone())
            .aria_toggled(if active { Toggled::True } else { Toggled::False })
            .tab_index(0)
            .test_support()
            .w_full()
            .h(sizes().row_lg)
            .px_2()
            .gap_3()
            .rounded(theme.radius)
            .border_2()
            .border_color(if active { tokens.live_ink } else { tokens.surface })
            .bg(if active { tokens.live_soft } else { tokens.surface })
            .when(!active, |card| {
                card.hover(|style| style.bg(theme.muted).border_color(theme.muted))
            })
            .focus_visible(|style| style.shadow(focus_ring(cx)))
            .tooltip({
                let label = SharedString::from(label.clone());
                move |window, cx| Tooltip::new(label.clone()).build(window, cx)
            })
            .child(
                h_flex()
                    .size_10()
                    .flex_shrink_0()
                    .items_stretch()
                    .overflow_hidden()
                    .rounded(sizes().radius_sm)
                    .bg(tokens.well)
                    .text_color(tokens.ink_muted)
                    .children(
                        shown.iter().map(|&[r, g, b]| div().flex_1().bg(Rgba { r, g, b, a: 1.0 })),
                    )
                    .when(shown.is_empty(), |square| {
                        let icon = Icon::new(icon).size_5();
                        square.items_center().justify_center().child(icon)
                    }),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().font_medium().child(label))
                    .child(
                        h_flex()
                            .gap_1()
                            .text_xs()
                            .text_color(tokens.ink_muted)
                            .when(!shown.is_empty(), |line| line.child(Icon::new(icon).xsmall()))
                            .child(
                                div()
                                    .flex_1()
                                    .truncate()
                                    .child(format!("{name}, {}", content_of(function, &self.show))),
                            )
                            .child(div().size_4().flex_shrink_0().when(active, |place| {
                                let sign = Icon::new(IconName::Play).small();
                                place.child(sign.text_color(tokens.live_ink))
                            })),
                    ),
            )
            .on_click(move |_, _, cx| session.update(cx, |session, cx| session.toggle(id, cx)));
        Some(card)
    }

    fn row(&self, row: usize, columns: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let first = row * columns;
        h_flex().w_full().gap(px(GAP)).p(px(RING)).pb(px(GAP - RING)).children(
            (first..first + columns).map(|index| {
                let card = self.listed.get(index).and_then(|&id| self.card(id, cx));
                // An empty place keeps the cards of the last row as wide as the others.
                div().flex_1().min_w_0().children(card)
            }),
        )
    }
}

impl Render for Functions {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = f32::from(window.viewport_size().width) - crate::app::AROUND_CONTENT;
        let columns = (((width + GAP) / (CARD_WIDTH + GAP)) as usize).max(1);
        let rows = self.listed.len().div_ceil(columns);
        v_flex()
            .size_full()
            .gap_4()
            .child(
                h_flex().justify_between().gap_4().child(title("Functions")).child(
                    div().id("search").test_support().w(px(280.0)).child(
                        Input::new(&self.search)
                            .prefix(Icon::new(IconName::Search).small())
                            .cleanable(true)
                            .bg(cx.theme().colors.list),
                    ),
                ),
            )
            .child(self.filters(cx))
            .child(match rows {
                0 if self.show.functions.is_empty() => {
                    empty("No functions", None, cx).into_any_element()
                }
                0 => empty("No function fits", None, cx).into_any_element(),
                _ => uniform_list(
                    "functions",
                    rows,
                    cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                        range.map(|row| this.row(row, columns, cx)).collect::<Vec<_>>()
                    }),
                )
                .track_scroll(&self.scroll)
                .m(px(-RING))
                .mb_0()
                .flex_1()
                .min_h_0()
                .into_any_element(),
            })
    }
}
