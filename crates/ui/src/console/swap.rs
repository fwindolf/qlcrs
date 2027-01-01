//! The window that lets two sets of lamps change places on the whole console.

use std::collections::BTreeSet;
use std::sync::Arc;

use gpui_kit::component::h_flex;
use gpui_kit::component::radio::{Radio, RadioGroup};
use gpui_kit::*;
use qlcrs_core::{FixtureGroup, FixtureId, Meanings, Show, Swap, WidgetId};
use qlcrs_language::{count, tr};

use super::Console;
use super::picture::{Comparison, Mark, Marks, dialog_width};
use crate::session::Session;
use crate::shared::dialog::{ask_when, tell};
use crate::shared::form::group;
use crate::theme::colours;

/// In rems.
const CHOICES: f32 = 18.0;
const GAP: f32 = 1.0;

/// Other lamps that these could change places with.
struct Partner {
    name: SharedString,
    swap: Swap,
    count: usize,
}

struct SwapForm {
    session: Entity<Session>,
    /// [`Session::opened`] of the project that it is about.
    opened: u64,
    lamps: BTreeSet<FixtureId>,
    /// Widgets that are for these lamps.
    amount: usize,
    partners: Vec<Partner>,
    chosen: usize,
    before: Arc<Show>,
    comparison: Entity<Comparison>,
    _followed: Subscription,
}

/// The name of the group with exactly these lamps, or their own names.
fn lamps_name(show: &Show, lamps: &BTreeSet<FixtureId>) -> String {
    let is_group = |group: &&FixtureGroup| {
        let fixtures: BTreeSet<_> = group.heads.iter().map(|head| head.fixture).collect();
        fixtures == *lamps && !group.name.is_empty()
    };
    if let Some(group) = show.groups.values().find(is_group) {
        return group.name.clone();
    }
    let names = lamps.iter().filter_map(|id| show.fixtures.get(id)).map(|it| &*it.name);
    names.collect::<Vec<_>>().join(", ")
}

impl SwapForm {
    fn new(session: Entity<Session>, lamps: BTreeSet<FixtureId>, cx: &mut Context<Self>) -> Self {
        let followed = cx.observe(&session, |this, _, cx| this.follow(cx));
        let now = session.read(cx);
        let (opened, before) = (now.opened, now.now().show.clone());
        let mut this = Self {
            session,
            opened,
            lamps,
            amount: 0,
            partners: Vec::new(),
            chosen: 0,
            before,
            comparison: cx.new(|_| Comparison::new(CHOICES + GAP)),
            _followed: followed,
        };
        this.look(cx);
        this
    }

    fn follow(&mut self, cx: &mut Context<Self>) {
        let session = self.session.read(cx);
        if session.opened == self.opened && !Arc::ptr_eq(&self.before, &session.now().show) {
            self.before = session.now().show.clone();
            self.look(cx);
        }
        cx.notify();
    }

    /// Finds the partners, and keeps the one that is chosen.
    fn look(&mut self, cx: &mut Context<Self>) {
        let show = &self.before;
        let meanings = Meanings::of(show);
        let is_ours =
            |id: &&WidgetId| meanings.widget(**id).is_some_and(|it| it.lamps == self.lamps);
        self.amount = show.console.keys().filter(is_ours).count();
        let chosen = self.partners.get(self.chosen).map(|partner| partner.name.clone());
        let partners = Swap::partners(show, &meanings, &self.lamps).into_iter();
        let partner = |(lamps, swap): (_, Swap)| Partner {
            name: lamps_name(show, &lamps).into(),
            count: swap.count(&meanings),
            swap,
        };
        self.partners = partners.map(partner).collect();
        let same = self.partners.iter().position(|partner| Some(&partner.name) == chosen.as_ref());
        self.choose(same.unwrap_or(0), cx);
    }

    fn choose(&mut self, partner: usize, cx: &mut Context<Self>) {
        self.chosen = partner;
        let mut after = self.before.clone();
        if let Some(Partner { swap, .. }) = self.partners.get(partner) {
            // It only replaces widgets that are there.
            _ = Arc::make_mut(&mut after).apply(&swap.commands(&self.before));
        }
        let marks = [self.marks(false), self.marks(true)];
        let shows = [self.before.clone(), after];
        self.comparison.update(cx, |comparison, cx| {
            comparison.set(shows, marks);
            cx.notify();
        });
    }

    fn can_swap(&self, cx: &App) -> bool {
        let session = self.session.read(cx);
        session.opened == self.opened && !self.partners.is_empty()
    }

    /// Before the change, or after it.
    fn marks(&self, is_after: bool) -> Marks {
        let mut marks = Marks::new();
        let Some(Partner { swap, .. }) = self.partners.get(self.chosen) else { return marks };
        let (one, other) = match is_after {
            false => (Mark::One, Mark::Other),
            true => (Mark::Other, Mark::One),
        };
        marks.extend(swap.alone.iter().map(|id| (*id, Mark::Plain)));
        marks.extend(swap.pairs.iter().flat_map(|&(a, b)| [(a, one), (b, other)]));
        marks
    }

    fn choices(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let muted = colours(cx).ink_muted;
        let choices = self.partners.iter().enumerate().map(|(at, partner)| {
            let about = match partner.count == self.amount {
                true => count!(self.amount, "It has a partner", "All {count} have a partner"),
                false => {
                    tr!("{some} of {all} have a partner", some = partner.count, all = self.amount)
                }
            };
            Radio::new(at)
                .label(partner.name.clone())
                .child(div().text_sm().text_color(muted).child(about))
        });
        let choices = RadioGroup::vertical("swap-with")
            .children(choices)
            .selected_index(Some(self.chosen))
            .on_change(cx.listener(|this, index: &usize, _, cx| {
                this.choose(*index, cx);
                cx.notify();
            }));
        group(tr!("Swap with")).child(
            // The kit lets a long name run over the edge by the width of the radio button.
            div()
                .id("partners")
                .test_support()
                .pr_6()
                .max_h_full()
                .overflow_y_scroll()
                .child(choices),
        )
    }
}

impl Render for SwapForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let choices = div().w(rems(CHOICES)).h_full().flex_shrink_0().child(self.choices(cx));
        h_flex().items_stretch().gap(rems(GAP)).child(choices).child(self.comparison.clone())
    }
}

impl Console {
    /// The lamps of the widget that was selected last. Empty if it has none.
    fn lamps_to_swap(&self, cx: &App) -> BTreeSet<FixtureId> {
        let show = &self.session.read(cx).now().show;
        let last = self.editing.selected.last();
        let meanings = Meanings::of(show);
        let meaning = last.and_then(|id| meanings.widget(*id));
        meaning.map(|meaning| meaning.lamps.clone()).unwrap_or_default()
    }

    /// Without looking what its functions do, because this is asked for every frame.
    pub(super) fn can_swap_lamps(&self, cx: &App) -> bool {
        let console = &self.session.read(cx).now().show.console;
        let last = self.editing.selected.last().and_then(|id| console.get(id));
        last.is_some_and(|it| it.functions().next().is_some() || it.channels().next().is_some())
    }

    pub(super) fn swap_lamps(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let lamps = self.lamps_to_swap(cx);
        let show = self.session.read(cx).now().show.clone();
        let name = lamps_name(&show, &lamps);
        let form = cx.new(|cx| SwapForm::new(self.session.clone(), lamps, cx));
        if form.read(cx).partners.is_empty() {
            let text = tr!(
                "No other fixtures have widgets that are arranged like those of the fixtures of this one."
            );
            return tell(tr!("Nothing to swap with"), vec![text.into()], window, cx);
        }
        let (ready, take, this) = (form.clone(), form.clone(), cx.entity());
        let width = dialog_width(window);
        ask_when(
            tr!("Swap fixtures: {name}", name),
            form,
            (tr!("Swap"), move |cx: &App| ready.read(cx).can_swap(cx)),
            width,
            window,
            cx,
            move |_, cx| {
                let form = take.read(cx);
                let Some(partner) = form.partners.get(form.chosen).filter(|_| form.can_swap(cx))
                else {
                    return false;
                };
                let label = tr!("Swap {one} and {other}", one = name, other = partner.name);
                let commands = partner.swap.commands(&form.before);
                this.update(cx, |this, cx| this.edit(label, commands, cx));
                true
            },
        );
    }
}
