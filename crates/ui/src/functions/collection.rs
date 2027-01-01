//! The editor of a collection: which functions it starts.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use gpui_kit::base::SelectionKey;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::table::{Column, DataTable, TableDelegate, TableState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{SelectionChange, Sizable as _, Size, h_flex, v_flex};
use gpui_kit::*;
use qlcrs_core::{Command, Function, FunctionId, FunctionKind, Show};
use qlcrs_language::{count, tr};

use super::edits::leading_to;
use super::tester::Tester;
use crate::icons::QlcIcon;
use crate::session::Session;
use crate::shared::function_picker::{Pick, pick_functions};
use crate::shared::function_rows::hint_sign;
use crate::shared::function_tree::{kind_of, name_of};
use crate::shared::look::{Hint, Look, hint_of};
use crate::shared::name_field::{NameField, Named};
use crate::shared::order::{Towards, shift, take};
use crate::shared::parts::{empty, test_switch, tool, toolbar};
use crate::theme::{colours, sizes};

actions!(collection_editor, [RemoveMembers]);

const LIST: &str = "MemberList";

pub fn bindings() -> [KeyBinding; 1] {
    [KeyBinding::new("delete", RemoveMembers, Some(LIST))]
}

pub struct CollectionEditor {
    session: Entity<Session>,
    function: FunctionId,
    pub name: Entity<NameField>,
    tester: Entity<Tester>,
    /// What the list was made from.
    show: Arc<Show>,
    members: Vec<FunctionId>,
    list: Entity<TableState<Members>>,
}

impl CollectionEditor {
    pub fn new(
        session: Entity<Session>,
        function: FunctionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&session, |this, _, cx| this.follow(cx)).detach();
        let name = cx.new(|cx| {
            NameField::new(
                session.clone(),
                Named::Function(function),
                tr!("Collection name"),
                window,
                cx,
            )
        });
        let tester = cx.new(|cx| Tester::new(session.clone(), function, cx));
        let list = cx.new(|cx| {
            let state = TableState::new(Members::default(), window, cx).multiple(true);
            state.col_movable(false).col_resizable(false).col_selectable(false).sortable(false)
        });
        let selection = list.read(cx).selection_events().clone();
        cx.subscribe(&selection, |_, _, _: &SelectionChange, cx| cx.notify()).detach();
        let (show, members) = Default::default();
        let mut this = Self { session, function, name, tester, show, members, list };
        this.follow(cx);
        this
    }

    fn follow(&mut self, cx: &mut Context<Self>) {
        let session = self.session.read(cx);
        let show = &session.now().show;
        let members = match session.draft(self.function).map(|function| &function.kind) {
            Some(FunctionKind::Collection(members)) => &members[..],
            _ => &[],
        };
        if !Arc::ptr_eq(show, &self.show) || members != self.members {
            (self.show, self.members) = (show.clone(), members.to_vec());
            let rows = Members::of(&self.show, &self.members);
            self.list.update(cx, |list, cx| {
                *list.delegate_mut() = rows;
                list.refresh(cx);
            });
        }
        cx.notify();
    }

    fn selected(&self, cx: &App) -> BTreeSet<usize> {
        self.list.read(cx).selected_rows(cx).into_iter().collect()
    }

    fn put(
        &mut self,
        members: Vec<FunctionId>,
        cx: &mut Context<Self>,
        label: impl FnOnce(&str) -> String,
    ) {
        let session = self.session.read(cx);
        let Some(function) = session.draft(self.function) else { return };
        let label = label(&name_of(self.function, function));
        let kind = FunctionKind::Collection(members);
        let command = Command::PutFunction(self.function, Function { kind, ..function.clone() });
        self.session.update(cx, |session, cx| session.edit(label, vec![command], cx));
    }

    /// Adds the functions that are not in it yet.
    fn add(&mut self, functions: Vec<FunctionId>, cx: &mut Context<Self>) {
        let mut members = self.members.clone();
        let before = members.len();
        for function in functions {
            if !members.contains(&function) {
                members.push(function);
            }
        }
        if members.len() > before {
            let added = count!(members.len() - before, "{count} function", "{count} functions");
            self.put(members, cx, |name| tr!("Add {added} to {name}", added, name));
        }
    }

    fn choose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pick = Pick {
            session: self.session.clone(),
            title: tr!("Add functions").into(),
            several: true,
            fits: |_| true,
            without: leading_to(&self.show, self.function),
            extra: None,
        };
        let this = cx.weak_entity();
        pick_functions(pick, window, cx, move |functions, _, cx| {
            // The editor may be closed by now.
            _ = this.update(cx, |this, cx| this.add(functions, cx));
        });
    }

    fn remove(&mut self, cx: &mut Context<Self>) {
        let mut members = self.members.clone();
        let taken = take(&mut members, &self.selected(cx));
        if !taken.is_empty() {
            let taken = count!(taken.len(), "{count} function", "{count} functions");
            self.put(members, cx, |name| tr!("Remove {taken} from {name}", taken, name));
        }
    }

    /// The rows stay selected, because the list knows them by their function.
    fn shift(&mut self, towards: Towards, cx: &mut Context<Self>) {
        let mut members = self.members.clone();
        if shift(&mut members, &self.selected(cx), towards).is_some() {
            self.put(members, cx, |name| tr!("Change the order in {name}", name));
        }
    }

    fn tools(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let runs = self.tester.read(cx).is_running(cx);
        let can_test = !self.session.read(cx).now().live.operating;
        let selected = self.selected(cx);
        let any = !selected.is_empty();
        let up = any && !selected.contains(&0);
        let down = any && !selected.contains(&(self.members.len().saturating_sub(1)));
        v_flex()
            .flex_shrink_0()
            .p_1()
            .gap_1()
            .border_l_1()
            .border_color(colours(cx).line)
            .bg(colours(cx).surface)
            .child(test_switch(can_test, runs, cx).on_click(cx.listener(move |this, _, _, cx| {
                this.tester.update(cx, |tester, cx| match runs {
                    true => tester.stop(cx),
                    false => tester.start(cx),
                });
            })))
            .child(
                tool("add-members", QlcIcon::Add, tr!("Add functions"), true)
                    .on_click(cx.listener(|this, _, window, cx| this.choose(window, cx))),
            )
            .child(
                tool("remove-members", QlcIcon::Remove, tr!("Remove"), any)
                    .on_click(cx.listener(|this, _, _, cx| this.remove(cx))),
            )
            .child(
                tool("member-up", QlcIcon::Up, tr!("Move up"), up)
                    .on_click(cx.listener(|this, _, _, cx| this.shift(Towards::Start, cx))),
            )
            .child(
                tool("member-down", QlcIcon::Down, tr!("Move down"), down)
                    .on_click(cx.listener(|this, _, _, cx| this.shift(Towards::End, cx))),
            )
    }
}

impl Render for CollectionEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let row = sizes(cx).row_sm.to_pixels(window.rem_size());
        let list = match self.members.is_empty() {
            true => empty(tr!("No functions"), None, cx)
                .size_full()
                .child(
                    Button::new("add-first-members")
                        .primary()
                        .label(tr!("Add functions"))
                        .on_click(cx.listener(|this, _, window, cx| this.choose(window, cx))),
                )
                .into_any_element(),
            false => DataTable::new(&self.list)
                .bordered(false)
                .with_size(Size::Size(row))
                .accessibility_label(tr!("Functions of the collection"))
                .into_any_element(),
        };
        v_flex().size_full().child(toolbar(cx).child(self.name.clone())).child(
            h_flex()
                .flex_1()
                .min_h_0()
                .items_stretch()
                .child(
                    div()
                        .key_context(LIST)
                        .on_action(cx.listener(|this, _: &RemoveMembers, _, cx| this.remove(cx)))
                        .flex_1()
                        .min_w_0()
                        .child(list),
                )
                .child(self.tools(cx)),
        )
    }
}

struct Member {
    id: FunctionId,
    icon: Option<QlcIcon>,
    name: SharedString,
    hint: Hint,
}

#[derive(Default)]
struct Members(Vec<Member>);

impl Members {
    fn of(show: &Show, members: &[FunctionId]) -> Self {
        let looks: BTreeMap<_, _> =
            (show.fixtures.iter()).map(|(&id, fixture)| (id, Look::new(show, fixture))).collect();
        let member = |&id: &FunctionId| {
            let function = show.functions.get(&id);
            Member {
                id,
                icon: function.map(|function| kind_of(&function.kind).icon),
                name: function
                    .map_or(tr!("Missing").into(), |function| name_of(id, function).into()),
                hint: hint_of(show, &looks, id),
            }
        };
        Self(members.iter().map(member).collect())
    }
}

impl TableDelegate for Members {
    fn columns_count(&self, _: &App) -> usize {
        1
    }

    fn rows_count(&self, _: &App) -> usize {
        self.0.len()
    }

    fn column(&self, _: usize, _: &App) -> Column {
        Column::new("function", tr!("Function")).paddings(Edges {
            left: px(8.0),
            right: px(8.0),
            ..Edges::default()
        })
    }

    fn fill_column(&self, _: usize, _: &App) -> bool {
        true
    }

    fn row_key(&self, row: usize, _: &App) -> Option<SelectionKey> {
        self.0.get(row).map(|member| u64::from(member.id.0).into())
    }

    fn cell_label(&self, row: usize, _: usize, _: &App) -> Option<SharedString> {
        self.0.get(row).map(|member| member.name.clone())
    }

    fn render_td(
        &mut self,
        row: usize,
        _: usize,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let Some(member) = self.0.get(row) else { return Empty.into_any_element() };
        let name = member.name.clone();
        h_flex()
            .id(("member", member.id.0 as usize))
            .test_support()
            .tooltip(move |window, cx| Tooltip::new(name.clone()).build(window, cx))
            .w_full()
            .gap_2()
            .children(member.icon.map(QlcIcon::image))
            .child(hint_sign(&member.hint, cx))
            .child(div().min_w_0().truncate().child(member.name.clone()))
            .into_any_element()
    }

    fn render_empty(
        &mut self,
        _: &mut Window,
        _: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        Empty
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::test::{ClickOptions, TestWindowExt as _};
    use gpui_kit::{AppContext as _, Modifiers, TestAppContext};
    use qlcrs_core::{Command, Function, FunctionId, FunctionKind};

    use crate::testing::{Screen, open};

    const ALL: FunctionId = FunctionId(900);
    const SCENE: FunctionId = FunctionId(23);
    const LOOP: FunctionId = FunctionId(6);

    fn collection(members: &[FunctionId]) -> Function {
        Function {
            name: "All".into(),
            folder: String::new(),
            hidden: false,
            speed: Default::default(),
            tempo: Default::default(),
            blend: Default::default(),
            kind: FunctionKind::Collection(members.to_vec()),
        }
    }

    fn wait_for(screen: &Screen, members: &[FunctionId], cx: &mut TestAppContext) {
        let wanted = FunctionKind::Collection(members.to_vec());
        screen.wait(cx, |session| {
            session.now().show.functions.get(&ALL).is_some_and(|all| all.kind == wanted)
        });
    }

    fn click_too(screen: &Screen, member: FunctionId, cx: &mut TestAppContext) {
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            let modifiers = Modifiers::secondary_key(cx);
            let options = ClickOptions::new().with_modifiers(modifiers);
            window.click_with_options(("member", member.0 as usize), options, cx);
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn members_are_ordered_and_removed(cx: &mut TestAppContext) {
        let (screen, _) = open("collection", cx);
        let third = screen.session.read_with(cx, |session, _| {
            let mut others = session.now().show.functions.keys();
            *others.find(|id| ![SCENE, LOOP].contains(id)).unwrap()
        });
        screen.session.update(cx, |session, cx| {
            let function = collection(&[SCENE, LOOP, third]);
            session.edit("Add".into(), vec![Command::PutFunction(ALL, function)], cx);
        });
        wait_for(&screen, &[SCENE, LOOP, third], cx);
        screen.click(("function", ALL.0 as usize), cx);

        screen.click(("member", third.0 as usize), cx);
        screen.click("member-up", cx);
        wait_for(&screen, &[SCENE, third, LOOP], cx);
        // The moved one is still selected.
        screen.click("member-up", cx);
        wait_for(&screen, &[third, SCENE, LOOP], cx);
        click_too(&screen, SCENE, cx);
        screen.click("member-down", cx);
        wait_for(&screen, &[LOOP, third, SCENE], cx);
        screen.press(&["delete"], cx);
        wait_for(&screen, &[LOOP], cx);
        screen.click("undo", cx);
        wait_for(&screen, &[LOOP, third, SCENE], cx);
        screen.click(("member", third.0 as usize), cx);
        click_too(&screen, SCENE, cx);
        screen.click("remove-members", cx);
        wait_for(&screen, &[LOOP], cx);
        screen.click("undo", cx);
        wait_for(&screen, &[LOOP, third, SCENE], cx);

        screen.click("test", cx);
        screen.wait(cx, |session| session.is_active(ALL) && session.is_active(LOOP));
        screen.click("test", cx);
        screen.wait(cx, |session| !session.is_active(ALL));
    }
}
