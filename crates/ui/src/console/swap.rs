//! The window that lets two sets of lamps change places on the whole console, or two blocks of widgets.

use std::collections::BTreeSet;
use std::sync::Arc;

use gpui_kit::component::h_flex;
use gpui_kit::component::radio::{Radio, RadioGroup};
use gpui_kit::*;
use qlcrs_core::{FixtureGroup, FixtureId, Halves, Meanings, Show, Swap, WidgetId};
use qlcrs_language::{count, tr};

use super::Console;
use super::picture::{Comparison, Mark, Marks, choices_width, dialog_width};
use crate::session::Session;
use crate::shared::dialog::{ask_when, tell};
use crate::shared::form::group;
use crate::theme::colours;

/// In rems.
const GAP: f32 = 1.0;

/// What changes places.
enum Subject {
    /// With others that the user chooses.
    Lamps(BTreeSet<FixtureId>),
    /// The two halves of these.
    Widgets(BTreeSet<WidgetId>),
}

/// One way to swap.
struct Way {
    name: SharedString,
    about: Option<SharedString>,
    swap: Swap,
}

struct SwapForm {
    session: Entity<Session>,
    /// [`Session::opened`] of the project that it is about.
    opened: u64,
    subject: Subject,
    ways: Vec<Way>,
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

/// How many widgets of either side stay. Nothing if all change places.
fn left_over(swap: &Swap) -> Option<SharedString> {
    let count = swap.count_alone();
    let text = count!(
        count,
        "One widget has no partner and stays as it is",
        "{count} widgets have no partner and stay as they are"
    );
    (count > 0).then(|| text.into())
}

fn partners(show: &Show, lamps: &BTreeSet<FixtureId>) -> Vec<Way> {
    let meanings = Meanings::of(show);
    let is_ours = |id: &&WidgetId| meanings.widget(**id).is_some_and(|it| it.lamps == *lamps);
    let all = show.console.keys().filter(is_ours).count();
    let partner = |(lamps, swap): (_, Swap)| {
        let about = left_over(&swap).unwrap_or_else(|| {
            count!(all, "It has a partner", "All {count} have a partner").into()
        });
        Way { name: lamps_name(show, &lamps).into(), about: Some(about), swap }
    };
    Swap::partners(show, &meanings, lamps).into_iter().map(partner).collect()
}

fn halves(show: &Show, ids: &BTreeSet<WidgetId>) -> Vec<Way> {
    let way = |(halves, swap)| {
        let name = match halves {
            Halves::LeftAndRight => tr!("Left and right"),
            Halves::TopAndBottom => tr!("Top and bottom"),
        };
        Way { name: name.into(), about: left_over(&swap), swap }
    };
    Swap::halves(show, ids).into_iter().map(way).collect()
}

/// Before the change, or after it: what stays keeps the colour of its side.
fn marks(swap: &Swap, is_after: bool) -> Marks {
    let (one, other) = match is_after {
        false => (Mark::One, Mark::Other),
        true => (Mark::Other, Mark::One),
    };
    let mut marks = Marks::new();
    for (ids, mark) in swap.alone.iter().zip([Mark::One, Mark::Other]) {
        marks.extend(ids.iter().map(|id| (*id, mark)));
    }
    marks.extend(swap.pairs.iter().flat_map(|&(a, b)| [(a, one), (b, other)]));
    marks
}

impl SwapForm {
    fn new(session: Entity<Session>, subject: Subject, cx: &mut Context<Self>) -> Self {
        let followed = cx.observe(&session, |this, _, cx| this.follow(cx));
        let now = session.read(cx);
        let (opened, before) = (now.opened, now.now().show.clone());
        let mut this = Self {
            session,
            opened,
            subject,
            ways: Vec::new(),
            chosen: 0,
            before,
            comparison: cx.new(|_| Comparison::new()),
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

    /// Finds the ways, and keeps the one that is chosen.
    fn look(&mut self, cx: &mut Context<Self>) {
        let chosen = self.ways.get(self.chosen).map(|way| way.name.clone());
        self.ways = match &self.subject {
            Subject::Lamps(lamps) => partners(&self.before, lamps),
            Subject::Widgets(ids) => halves(&self.before, ids),
        };
        let same = self.ways.iter().position(|way| Some(&way.name) == chosen.as_ref());
        let has_choices = self.has_choice();
        self.comparison.update(cx, |comparison, _| comparison.has_choices = has_choices);
        self.choose(same.unwrap_or(0), cx);
    }

    /// The other lamps are worth telling also if there are only one, and so is what stays.
    fn has_choice(&self) -> bool {
        matches!(self.subject, Subject::Lamps(_))
            || self.ways.len() > 1
            || self.ways.iter().any(|way| way.about.is_some())
    }

    fn choose(&mut self, way: usize, cx: &mut Context<Self>) {
        self.chosen = way;
        let mut after = self.before.clone();
        if let Some(Way { swap, .. }) = self.ways.get(way) {
            // It only replaces widgets that are there.
            _ = Arc::make_mut(&mut after).apply(&swap.commands(&self.before));
        }
        let swap = self.ways.get(way).map(|way| &way.swap);
        let marks =
            [false, true].map(|is_after| swap.map_or_else(Marks::new, |it| marks(it, is_after)));
        let shows = [self.before.clone(), after];
        let names = match (&self.subject, self.ways.get(way)) {
            (Subject::Lamps(lamps), Some(other)) => {
                Some([lamps_name(&self.before, lamps).into(), other.name.clone()])
            }
            _ => None,
        };
        self.comparison.update(cx, |comparison, cx| {
            comparison.names = names;
            comparison.set(shows, marks);
            cx.notify();
        });
    }

    fn can_swap(&self, cx: &App) -> bool {
        let session = self.session.read(cx);
        session.opened == self.opened && !self.ways.is_empty()
    }

    fn choices(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let muted = colours(cx).ink_muted;
        let choices = self.ways.iter().enumerate().map(|(at, way)| {
            let about = way.about.clone();
            Radio::new(at)
                .label(way.name.clone())
                .children(about.map(|about| div().text_sm().text_color(muted).child(about)))
        });
        let choices = RadioGroup::vertical("swap-with")
            .children(choices)
            .selected_index(Some(self.chosen))
            .on_change(cx.listener(|this, index: &usize, _, cx| {
                this.choose(*index, cx);
                cx.notify();
            }));
        let title = match self.subject {
            Subject::Lamps(_) => tr!("Swap with"),
            Subject::Widgets(_) => tr!("Swap"),
        };
        group(title).child(
            // The kit lets a long name run over the edge by the width of the radio button.
            div()
                .id("ways")
                .test_support()
                .p_1()
                .pr_6()
                .max_h_full()
                .overflow_y_scroll()
                .child(choices),
        )
    }
}

impl Render for SwapForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = choices_width(window);
        let choices = self
            .has_choice()
            .then(|| div().w(width).h_full().flex_shrink_0().child(self.choices(cx)));
        h_flex().items_stretch().gap(rems(GAP)).children(choices).child(self.comparison.clone())
    }
}

impl Console {
    /// The widget that was selected last, or what is in it if it is a frame.
    fn last_selected(&self, cx: &App) -> Vec<WidgetId> {
        let show = &self.session.read(cx).now().show;
        let last = self.editing.selected.last().copied();
        last.map_or_else(Vec::new, |id| {
            if show.console.get(&id).is_some_and(|it| it.frame().is_some()) {
                show.widgets_inside(id)
            } else {
                vec![id]
            }
        })
    }

    /// The lamps of it. Empty if it has none, or not all the same.
    fn lamps_to_swap(&self, cx: &App) -> BTreeSet<FixtureId> {
        let meanings = Meanings::of(&self.session.read(cx).now().show);
        let all = self.last_selected(cx);
        let lamps = all.iter().filter_map(|id| Some(&meanings.widget(*id)?.lamps));
        let mut lamps: BTreeSet<_> = lamps.filter(|lamps| !lamps.is_empty()).collect();
        let first = lamps.pop_first().filter(|_| lamps.is_empty());
        first.cloned().unwrap_or_default()
    }

    /// Without looking what its functions do, so that the menu opens at once.
    pub(super) fn can_swap_lamps(&self, cx: &App) -> bool {
        let console = &self.session.read(cx).now().show.console;
        let all = self.last_selected(cx);
        let mut widgets = all.iter().filter_map(|id| console.get(id));
        widgets.any(|it| it.functions().next().is_some() || it.channels().next().is_some())
    }

    pub(super) fn swap_lamps(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let lamps = self.lamps_to_swap(cx);
        if lamps.is_empty() {
            let text = tr!("What is selected belongs to no fixtures, or to several sets of them.");
            return tell(tr!("Nothing to swap with"), vec![text.into()], window, cx);
        }
        let name = lamps_name(&self.session.read(cx).now().show, &lamps);
        let form = cx.new(|cx| SwapForm::new(self.session.clone(), Subject::Lamps(lamps), cx));
        if form.read(cx).ways.is_empty() {
            let text = tr!("No other fixtures have their widgets arranged like {name}.", name);
            return tell(tr!("Nothing to swap with"), vec![text], window, cx);
        }
        let title = tr!("Swap fixtures: {name}", name);
        let label = move |other: &str| tr!("Swap {one} and {other}", one = name, other);
        self.ask_about_swap(title, form, label, window, cx);
    }

    pub(super) fn can_swap_places(&self, cx: &App) -> bool {
        let ids = self.editing.selected.iter().copied().collect();
        !Swap::halves(&self.session.read(cx).now().show, &ids).is_empty()
    }

    pub(super) fn swap_places(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ids = self.editing.selected.iter().copied().collect();
        let form = cx.new(|cx| SwapForm::new(self.session.clone(), Subject::Widgets(ids), cx));
        let title = tr!("Swap places").to_owned();
        self.ask_about_swap(title, form, |_| tr!("Swap places").to_owned(), window, cx);
    }

    /// `label` names the edit, from the name of the way that was chosen.
    fn ask_about_swap(
        &self,
        title: String,
        form: Entity<SwapForm>,
        label: impl Fn(&str) -> String + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (ready, take, this) = (form.clone(), form.clone(), cx.entity());
        let ready = move |cx: &App| ready.read(cx).can_swap(cx);
        let width = dialog_width(window);
        ask_when(title, form, (tr!("Swap"), ready), width, window, cx, move |_, cx| {
            let form = take.read(cx);
            let Some(way) = form.ways.get(form.chosen).filter(|_| form.can_swap(cx)) else {
                return false;
            };
            let (label, commands) = (label(&way.name), way.swap.commands(&form.before));
            this.update(cx, |this, cx| this.edit(label, commands, cx));
            true
        });
    }
}

#[cfg(test)]
mod tests {
    use qlcrs_core::{
        Area, Button, ButtonAction, FixtureId, Function, FunctionId, FunctionKind, Scene, Show,
        Widget, WidgetId, WidgetKind,
    };

    use super::super::picture::Mark::{One, Other};
    use super::{Swap, marks, partners};

    #[test]
    fn a_button_that_stays_on_the_other_side_is_told() {
        let mut show = Show::default();
        let mut add = |lamp: u32, x, y| {
            let values = [(FixtureId(lamp), [(0, 255)].into())].into();
            let kind = FunctionKind::Scene(Scene { values, ..Scene::default() });
            show.functions.insert(
                FunctionId(lamp),
                Function {
                    name: "Blue".into(),
                    folder: String::new(),
                    hidden: false,
                    speed: Default::default(),
                    tempo: Default::default(),
                    blend: Default::default(),
                    kind,
                },
            );
            let action = ButtonAction::Toggle { function: Some(FunctionId(lamp)), level: None };
            let kind =
                WidgetKind::Button(Button { action, trigger: Default::default(), icon: None });
            let area = Area { x, y, width: 50, height: 50 };
            let id = WidgetId(show.console.len() as u32 + 1);
            let widget = Widget {
                parent: None,
                page: 0,
                layer: 0,
                caption: "Blue".into(),
                area,
                style: Default::default(),
                kind,
            };
            show.console.insert(id, widget);
            partners(&show, &[FixtureId(1)].into()).pop().and_then(|way| way.about)
        };
        add(1, 0, 0);
        add(1, 0, 100);
        add(2, 300, 0);
        assert_eq!(add(2, 300, 100).unwrap(), "All 2 have a partner");
        assert_eq!(add(2, 300, 200).unwrap(), "One widget has no partner and stays as it is");
        assert_eq!(add(2, 300, 300).unwrap(), "2 widgets have no partner and stay as they are");
    }

    #[test]
    fn only_what_changes_places_changes_its_colour() {
        let [a, b, c, d] = [1, 2, 3, 4].map(WidgetId);
        let swap = Swap { pairs: vec![(a, b)], alone: [[c].into(), [d].into()] };
        assert_eq!(marks(&swap, false), [(a, One), (b, Other), (c, One), (d, Other)].into());
        assert_eq!(marks(&swap, true), [(a, Other), (b, One), (c, One), (d, Other)].into());
    }
}
