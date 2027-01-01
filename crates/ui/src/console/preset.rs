//! Asks for a pattern and its settings, for a button of an animation.

use std::collections::BTreeMap;
use std::sync::Arc;

use gpui_kit::component::searchable_list::SearchableVec;
use gpui_kit::component::select::Select;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::PatternRef;
use qlcrs_language::tr;
use qlcrs_patterns::Patterns;

use crate::session::Session;
use crate::shared::choice::{ManyChoices, many_choices};
use crate::shared::dialog::ask_when;
use crate::shared::form::{LABEL, group};
use crate::shared::patterns;
use crate::shared::script_field::ScriptField;
use crate::theme::colours;

/// What was chosen.
pub(super) struct Preset {
    pub pattern: PatternRef,
    pub settings: BTreeMap<String, String>,
    /// Of the pattern, if it has one.
    pub script: Option<Arc<str>>,
}

struct PresetForm {
    session: Entity<Session>,
    field: Entity<ManyChoices<PatternRef>>,
    patterns: Patterns,
    /// Reads the script of the pattern.
    reading: Option<Task<()>>,
    script: Option<Arc<str>>,
    settings: Vec<ScriptField>,
    _asking: Task<()>,
    _chosen: Subscription,
}

impl PresetForm {
    fn new(session: Entity<Session>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (field, _chosen) =
            many_choices(Vec::new(), window, cx, |this: &mut Self, pattern, window, cx| {
                this.take(&pattern, window, cx);
            });
        let names = patterns::names(&session, cx);
        let _asking = cx.spawn_in(window, async move |this, cx| {
            let names = names.await;
            // The window may be closed by now.
            _ = this.update_in(cx, |this, window, cx| {
                let show = this.session.read(cx).now().show.clone();
                let mut all = patterns::all(&show, names.as_ref());
                // A project has no place for its file, so the button would only make it dark.
                all.retain(|choice| !matches!(choice.value, PatternRef::Picture(_)));
                let items = SearchableVec::new(all);
                this.field.update(cx, |field, cx| field.set_items(items, window, cx));
                cx.notify();
            });
        });
        Self {
            session,
            field,
            patterns: patterns::drawing(),
            reading: None,
            script: None,
            settings: Vec::new(),
            _asking,
            _chosen,
        }
    }

    fn take(&mut self, pattern: &PatternRef, window: &mut Window, cx: &mut Context<Self>) {
        (self.script, self.reading) = (None, None);
        self.settings.clear();
        cx.notify();
        let PatternRef::Script(name) = pattern else { return };
        let (name, session, patterns) = (name.clone(), self.session.clone(), self.patterns.clone());
        let known = session.read(cx).now().show.scripts.get(&name).cloned();
        self.reading = Some(cx.spawn_in(window, async move |this, cx| {
            let script = match known {
                Some(script) => Some(script),
                None => patterns::script(&session, &name, cx).await,
            };
            let Some(script) = script else { return };
            let read = script.clone();
            let describe = async move { patterns.describe(&read, &BTreeMap::new()) };
            let description = cx.background_spawn(describe).await;
            // The window may be closed by now.
            _ = this.update_in(cx, |this, window, cx| {
                let properties = description.map(|it| it.properties).unwrap_or_default();
                let field = |property| {
                    ScriptField::new(property, window, cx, |_: &mut Self, _, cx| cx.notify())
                };
                this.settings = properties.iter().map(field).collect();
                this.script = Some(script);
                cx.notify();
            });
        }));
    }

    /// `None` while it is not complete.
    fn preset(&self, cx: &App) -> Option<Preset> {
        let pattern = self.field.read(cx).selected_value()?.clone();
        if matches!(pattern, PatternRef::Script(_)) && self.script.is_none() {
            return None;
        }
        let setting = |field: &ScriptField| Some((field.property.name.clone(), field.value(cx)?));
        let settings = self.settings.iter().map(setting).collect::<Option<_>>()?;
        Some(Preset { pattern, settings, script: self.script.clone() })
    }
}

impl Render for PresetForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = colours(cx).ink_muted;
        let line = |name: SharedString, field: AnyElement| {
            h_flex()
                .gap_2()
                .child(div().w(LABEL).text_sm().text_color(muted).child(name.clone()))
                .child(div().id(name).test_support().flex_1().min_w_0().child(field))
        };
        let pattern = Select::new(&self.field)
            .search_placeholder(tr!("Search"))
            .accessibility_label(tr!("Pattern"))
            .into_any_element();
        let settings = self.settings.iter();
        let settings = settings.map(|it| line(it.property.label.clone().into(), it.element()));
        let settings: Vec<_> = settings.collect();
        v_flex()
            .gap_4()
            .child(line(tr!("Pattern").into(), pattern))
            .when(!settings.is_empty(), |all| {
                all.child(group(tr!("Properties")).children(settings))
            })
    }
}

pub(super) fn ask_for_preset(
    session: Entity<Session>,
    window: &mut Window,
    cx: &mut App,
    then: impl Fn(Preset, &mut App) + 'static,
) {
    let form = cx.new(|cx| PresetForm::new(session, window, cx));
    let (filled, chosen) = (form.clone(), form.clone());
    let first = form.read(cx).field.clone();
    let ready = move |cx: &App| filled.read(cx).preset(cx).is_some();
    let title = tr!("Select an animation preset");
    ask_when(title, form, (tr!("OK"), ready), px(460.0), window, cx, move |_, cx| {
        let preset = chosen.read(cx).preset(cx);
        preset.map(|preset| then(preset, cx)).is_some()
    });
    first.update(cx, |field, cx| field.focus(window, cx));
}
