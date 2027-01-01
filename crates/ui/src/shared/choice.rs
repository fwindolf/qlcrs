//! A field where one of several things is chosen.

use gpui_kit::component::IndexPath;
use gpui_kit::component::searchable_list::{
    SearchableListDelegate, SearchableListItem, SearchableVec,
};
use gpui_kit::component::select::{SelectEvent, SelectState};
use gpui_kit::*;
use qlcrs_language::translate;

#[derive(Clone)]
pub struct Choice<T> {
    pub value: T,
    pub title: SharedString,
}

impl<T: Clone + PartialEq> SearchableListItem for Choice<T> {
    type Value = T;

    fn title(&self) -> SharedString {
        self.title.clone()
    }

    fn value(&self) -> &T {
        &self.value
    }
}

pub type Choices<T> = SelectState<Vec<Choice<T>>>;

/// Of so many things that the user rather types a part of the name.
pub type ManyChoices<T> = SelectState<SearchableVec<Choice<T>>>;

/// Makes the field. `then` hears what the user chooses, not what is shown with [`show`].
pub fn choices<V: 'static, T: Clone + PartialEq + 'static>(
    all: Vec<Choice<T>>,
    window: &mut Window,
    cx: &mut Context<V>,
    then: impl Fn(&mut V, T, &mut Window, &mut Context<V>) + 'static,
) -> (Entity<Choices<T>>, Subscription) {
    let field = cx.new(|cx| SelectState::new(all, None::<IndexPath>, window, cx));
    let chosen = hear(&field, window, cx, then);
    (field, chosen)
}

/// The same with a search.
pub fn many_choices<V: 'static, T: Clone + PartialEq + 'static>(
    all: Vec<Choice<T>>,
    window: &mut Window,
    cx: &mut Context<V>,
    then: impl Fn(&mut V, T, &mut Window, &mut Context<V>) + 'static,
) -> (Entity<ManyChoices<T>>, Subscription) {
    let all = SearchableVec::new(all);
    let field = cx.new(|cx| SelectState::new(all, None, window, cx).searchable(true));
    let chosen = hear(&field, window, cx, then);
    (field, chosen)
}

fn hear<V, T, D>(
    field: &Entity<SelectState<D>>,
    window: &mut Window,
    cx: &mut Context<V>,
    then: impl Fn(&mut V, T, &mut Window, &mut Context<V>) + 'static,
) -> Subscription
where
    V: 'static,
    T: Clone + PartialEq + 'static,
    D: SearchableListDelegate<Item = Choice<T>> + 'static,
{
    cx.subscribe_in(field, window, move |this, _, event, window, cx| {
        if let SelectEvent::Confirm(Some(value)) = event {
            then(this, value.clone(), window, cx);
        }
    })
}

pub fn show<T, D>(field: &Entity<SelectState<D>>, value: &T, window: &mut Window, cx: &mut App)
where
    T: Clone + PartialEq + 'static,
    D: SearchableListDelegate<Item = Choice<T>> + 'static,
{
    if field.read(cx).selected_value() != Some(value) {
        field.update(cx, |field, cx| field.set_selected_value(value, window, cx));
    }
}

pub fn named<T: Copy>(all: &[(T, &'static str)]) -> Vec<Choice<T>> {
    all.iter().map(|&(value, title)| Choice { value, title: translate(title).into() }).collect()
}
