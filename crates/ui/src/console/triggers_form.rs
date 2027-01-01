//! The window with the properties of audio triggers.

use std::collections::BTreeSet;

use gpui_kit::component::button::Button;
use gpui_kit::component::input::InputState;
use gpui_kit::component::select::Select;
use gpui_kit::component::tab::TabBar;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::*;
use qlcrs_core::{
    AudioBar, AudioTriggers, BandScale, BarDrives, MOST_BANDS, Show, Trigger, Widget, WidgetId,
    WidgetKind,
};
use qlcrs_language::{count, text, tr, translate};

use super::Console;
use super::button::{PROPERTIES, name_line, tab_page};
use super::editing::{kind_name, names};
use crate::fixtures::channel_choice::pick_channels;
use crate::session::Session;
use crate::shared::choice::{Choice, Choices, ManyChoices, choices, many_choices, named, show};
use crate::shared::dialog::{ask, ask_when};
use crate::shared::feedback::States;
use crate::shared::form::number;
use crate::shared::function_picker::{Pick, pick_functions};
use crate::shared::function_tree::name_of;
use crate::shared::number_field::{Chosen, NumberField};
use crate::shared::trigger::TriggerField;
use crate::theme::colours;

const TABS: [&str; 2] = [text!("Triggers"), text!("Input")];
/// The thresholds of a new bar in QLC+, 20% and 80%.
const LOW: u8 = 51;
const HIGH: u8 = 204;
const MOST_DIVISOR: u32 = 64;

const NAME: Rems = rems(10.5);
const KIND: Rems = rems(7.0);
const ASSIGN: Rems = rems(5.0);
const FIELD: Rems = rems(7.0);
/// As high with number fields as without them.
const ROW: Rems = rems(2.25);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    None,
    Channels,
    Function,
    Widget,
}

const KINDS: [(Kind, &str); 4] = [
    (Kind::None, text!("None")),
    (Kind::Channels, text!("DMX")),
    (Kind::Function, text!("Function")),
    (Kind::Widget, text!("VC Widget")),
];

fn kind_of(drives: Option<&BarDrives>) -> Kind {
    match drives {
        None => Kind::None,
        Some(BarDrives::Channels(_)) => Kind::Channels,
        Some(BarDrives::Function(_)) => Kind::Function,
        Some(BarDrives::Widget(_)) => Kind::Widget,
    }
}

/// A threshold in percent.
fn percent(value: u8) -> u32 {
    (f32::from(value) / 2.55).round() as u32
}

/// The other way round. What the user did not change stays as exact as it was.
fn threshold(typed: u32, before: u8) -> u8 {
    if typed == percent(before) { before } else { (typed * 255 / 100).min(255) as u8 }
}

/// A bar, and the fields for it.
struct Line {
    drives: Option<BarDrives>,
    low: u8,
    high: u8,
    kind: Entity<Choices<Kind>>,
    /// When it is quiet, when it is loud, and the divisor.
    fields: [Entity<NumberField>; 3],
    _kind: Subscription,
}

struct TriggersForm {
    session: Entity<Session>,
    tab: usize,
    caption: Entity<InputState>,
    bands: Entity<NumberField>,
    scale: BandScale,
    /// The volume, and then the bands.
    lines: Vec<Line>,
    toggle: Entity<TriggerField>,
    volume: Entity<TriggerField>,
    _bands: Subscription,
}

impl TriggersForm {
    fn new(
        session: Entity<Session>,
        widget: &Widget,
        triggers: &AudioTriggers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut field = |id, title, trigger: &Trigger, states| {
            let (session, trigger) = (session.clone(), trigger.clone());
            cx.new(|cx| TriggerField::new(session, id, title, trigger, states, cx))
        };
        let toggle = field("toggle", tr!("Enable control"), &triggers.toggle, States::Other);
        let volume = field("volume", tr!("Input volume"), &triggers.volume, States::Slider);
        volume.update(cx, |field, _| {
            field.hide_key();
            field.hide_feedback();
        });
        let bands = number(
            tr!("Number of spectrum bars"),
            triggers.bands.into(),
            1..=MOST_BANDS.into(),
            window,
            cx,
        );
        let _bands = cx.subscribe(&bands, |_, _, _: &Chosen, cx| cx.notify());
        let lines =
            (0..=MOST_BANDS).map(|bar| Self::line(bar, triggers.bars.get(&bar), window, cx));
        let lines = lines.collect();
        Self {
            caption: cx.new(|cx| InputState::new(window, cx).default_value(&widget.caption)),
            session,
            tab: 0,
            bands,
            scale: triggers.scale,
            lines,
            toggle,
            volume,
            _bands,
        }
    }

    fn line(
        number: u8,
        bar: Option<&AudioBar>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Line {
        let (kind, _kind) =
            choices(named(&KINDS), window, cx, move |this: &mut Self, kind, _, cx| {
                let line = &mut this.lines[usize::from(number)];
                if kind != kind_of(line.drives.as_ref()) {
                    line.drives = match kind {
                        Kind::None => None,
                        Kind::Channels => Some(BarDrives::Channels(Vec::new())),
                        Kind::Function => Some(BarDrives::Function(None)),
                        Kind::Widget => Some(BarDrives::Widget(None)),
                    };
                    cx.notify();
                }
            });
        let drives = bar.map(|bar| bar.drives.clone());
        show(&kind, &kind_of(drives.as_ref()), window, cx);
        let (low, high) = bar.map_or((LOW, HIGH), |bar| (bar.low, bar.high));
        let divisor = bar.map_or(1, |bar| u32::from(bar.divisor));
        let mut field = |name, value, range| {
            cx.new(|cx| NumberField::new(name, name, value, range, window, cx).without_label())
        };
        let fields = [
            field(tr!("Disable threshold in percent"), percent(low), 0..=100),
            field(tr!("Enable threshold in percent"), percent(high), 0..=100),
            field(tr!("Divisor"), divisor, 1..=MOST_DIVISOR.max(divisor)),
        ];
        Line { drives, low, high, kind, fields, _kind }
    }

    fn bands(&self, cx: &App) -> u8 {
        self.bands.read(cx).value(cx) as u8
    }

    /// As QLC+ calls them, with the frequencies of the band.
    fn name(&self, number: u8, cx: &App) -> String {
        if number == 0 {
            return tr!("Volume Bar").into();
        }
        let bands = f64::from(self.bands(cx));
        let edge = |band: u8| self.scale.frequency(f64::from(band) / bands);
        tr!(
            "#{number} ({from}Hz - {to}Hz)",
            number,
            from = format!("{:.0}", edge(number - 1)),
            to = format!("{:.0}", edge(number))
        )
    }

    fn triggers(&self, cx: &App) -> AudioTriggers {
        let trigger = |field: &Entity<TriggerField>| field.read(cx).trigger().clone();
        let bands = self.bands(cx);
        let bars = (0..=bands).zip(&self.lines).filter_map(|(number, line)| {
            let [low, high, divisor] = line.fields.each_ref().map(|it| it.read(cx).value(cx));
            let bar = AudioBar {
                name: self.name(number, cx),
                low: threshold(low, line.low),
                high: threshold(high, line.high),
                divisor: divisor as u16,
                drives: line.drives.clone()?,
            };
            Some((number, bar))
        });
        AudioTriggers {
            bands,
            scale: self.scale,
            toggle: trigger(&self.toggle),
            volume: trigger(&self.volume),
            bars: bars.collect(),
        }
    }

    /// Asks what a bar drives.
    fn assign(&mut self, line: usize, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        // The window behind may be closed when something was chosen.
        let set = move |drives, cx: &mut App| {
            _ = this.update(cx, |this, cx| {
                this.lines[line].drives = Some(drives);
                cx.notify();
            });
        };
        let session = self.session.clone();
        match &self.lines[line].drives {
            None => {}
            Some(BarDrives::Channels(channels)) => {
                let chosen = channels.iter().copied().collect();
                pick_channels(
                    session,
                    tr!("Select channels"),
                    chosen,
                    window,
                    cx,
                    move |all, _, cx| {
                        set(BarDrives::Channels(all), cx);
                    },
                );
            }
            Some(BarDrives::Function(_)) => {
                let pick = Pick {
                    session,
                    title: tr!("Select function").into(),
                    several: false,
                    fits: |_| true,
                    without: BTreeSet::new(),
                    extra: None,
                };
                pick_functions(pick, window, cx, move |chosen, _, cx| {
                    set(BarDrives::Function(chosen.first().copied()), cx);
                });
            }
            Some(BarDrives::Widget(chosen)) => {
                let show = session.read(cx).now().show.clone();
                pick_widget(&show, *chosen, window, cx, move |widget, cx| {
                    set(BarDrives::Widget(Some(widget)), cx);
                });
            }
        }
    }

    fn info(&self, line: &Line, show: &Show) -> String {
        match &line.drives {
            None => String::new(),
            Some(BarDrives::Channels(channels)) => match channels.len() {
                0 => tr!("No channels").into(),
                some => count!(some, "{count} channel", "{count} channels"),
            },
            Some(BarDrives::Function(function)) => {
                let function = function.and_then(|id| Some((id, show.functions.get(&id)?)));
                function.map_or(tr!("No function").into(), |(id, it)| name_of(id, it).to_string())
            }
            Some(BarDrives::Widget(widget)) => {
                let widget = widget.filter(|id| show.console.contains_key(id));
                widget.map_or(tr!("No widget").into(), |id| names(show, &[id]))
            }
        }
    }

    fn bars(&self, cx: &mut Context<Self>) -> Div {
        let muted = colours(cx).ink_muted;
        let row = || h_flex().w_full().gap_2().text_sm();
        let titles = row()
            .pt_2()
            .text_color(muted)
            .child(div().w(NAME).child(tr!("Name")))
            .child(div().w(KIND).child(tr!("Type")))
            .child(div().w(ASSIGN).child(tr!("Assign")))
            .child(div().flex_1().child(tr!("Info")))
            .child(div().w(FIELD).child(tr!("Disable at %")))
            .child(div().w(FIELD).child(tr!("Enable at %")))
            .child(div().w(FIELD).child(tr!("Divisor")));
        let show = self.session.read(cx).now().show.clone();
        let count = usize::from(self.bands(cx)) + 1;
        let lines: Vec<_> = (0_u8..)
            .zip(self.lines.iter().take(count))
            .map(|(number, line)| {
                let at = usize::from(number);
                let name = self.name(number, cx);
                let counts = match &line.drives {
                    Some(BarDrives::Widget(Some(widget))) => {
                        let kind = show.console.get(widget).map(|widget| &widget.kind);
                        matches!(kind, Some(WidgetKind::SpeedDial(_) | WidgetKind::CueList(_)))
                    }
                    _ => false,
                };
                let switches =
                    matches!(line.drives, Some(BarDrives::Function(_) | BarDrives::Widget(_)));
                let fields = ["low", "high", "divisor"].into_iter().zip(&line.fields);
                let fields = fields.map(|(key, field)| {
                    let is_used = if key == "divisor" { counts } else { switches };
                    let field = is_used.then(|| field.clone());
                    div().id((key, at)).test_support().w(FIELD).children(field)
                });
                let kind = Select::new(&line.kind)
                    .small()
                    .accessibility_label(tr!("Type of {name}", name));
                let assign = Button::new(("assign", at))
                    .outline()
                    .small()
                    .label("…")
                    .accessibility_label(tr!("Assign {name}", name))
                    .disabled(line.drives.is_none())
                    .on_click(cx.listener(move |this, _, window, cx| this.assign(at, window, cx)));
                let text = SharedString::from(self.info(line, &show));
                let whole = text.clone();
                let info = div()
                    .id(("info", at))
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(text)
                    .tooltip(move |window, cx| Tooltip::new(whole.clone()).build(window, cx));
                row()
                    .h(ROW)
                    .child(div().w(NAME).truncate().child(name))
                    .child(div().id(("kind", at)).test_support().w(KIND).child(kind))
                    .child(div().w(ASSIGN).child(assign))
                    .child(info)
                    .children(fields)
            })
            .collect();
        v_flex().child(self.bands.clone()).child(titles).children(lines)
    }
}

impl Render for TriggersForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = match self.tab {
            0 => self.bars(cx),
            _ => v_flex().gap_3().child(self.toggle.clone()).child(self.volume.clone()),
        };
        let tabs = TabBar::new("triggers-tabs")
            .segmented()
            .selected_index(self.tab)
            .children(TABS.map(translate))
            .on_click(cx.listener(|this, open: &usize, _, cx| {
                this.tab = *open;
                cx.notify();
            }));
        v_flex()
            .gap_3()
            .child(name_line(tr!("Widget name"), &self.caption, cx))
            .child(h_flex().child(tabs))
            .child(tab_page(page, window))
    }
}

struct WidgetChoice {
    field: Entity<ManyChoices<WidgetId>>,
    _chosen: Subscription,
}

impl Render for WidgetChoice {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let field = Select::new(&self.field)
            .search_placeholder(tr!("Search"))
            .accessibility_label(tr!("Widget"));
        div().id("widget-choice").test_support().child(field)
    }
}

/// With the frame around the widget and its page there, to tell widgets with the same name apart.
pub fn with_place(show: &Show, widget: &Widget, name: String) -> String {
    let frame = widget.parent.and_then(|id| Some((id, show.console.get(&id)?)));
    let Some((id, frame)) = frame.filter(|(_, frame)| !frame.is_page()) else { return name };
    let around = names(show, &[id]);
    match frame.frame().is_some_and(|frame| frame.pages.is_some()) {
        true => {
            tr!("{name} in {frame}, page {number}", name, frame = around, number = widget.page + 1)
        }
        false => tr!("{name} in {frame}", name, frame = around),
    }
}

/// Asks for a widget that audio triggers can use.
fn pick_widget(
    all: &Show,
    chosen: Option<WidgetId>,
    window: &mut Window,
    cx: &mut App,
    then: impl Fn(WidgetId, &mut App) + 'static,
) {
    let fits = |kind: &WidgetKind| {
        use WidgetKind::{Button, CueList, Slider, SpeedDial};
        matches!(kind, Button(_) | Slider(_) | SpeedDial(_) | CueList(_))
    };
    let widgets = all.console.iter().filter(|(_, widget)| fits(&widget.kind));
    let widgets = widgets.map(|(&id, widget)| {
        let title = format!(
            "{} ({})",
            names(all, &[id]),
            with_place(all, widget, kind_name(&widget.kind).into())
        );
        Choice { value: id, title: title.into() }
    });
    let mut widgets: Vec<_> = widgets.collect();
    widgets.sort_by_key(|widget| widget.title.to_lowercase());
    let choice = cx.new(|cx| {
        let (field, _chosen) = many_choices(widgets, window, cx, |_, _, _, cx| cx.notify());
        WidgetChoice { field, _chosen }
    });
    let field = choice.read(cx).field.clone();
    if let Some(chosen) = chosen {
        show(&field, &chosen, window, cx);
    }
    let (filled, first) = (field.clone(), field.clone());
    let ready = move |cx: &App| filled.read(cx).selected_value().is_some();
    ask_when(
        tr!("Select widget"),
        choice,
        (tr!("OK"), ready),
        px(420.0),
        window,
        cx,
        move |_, cx| {
            let Some(&widget) = field.read(cx).selected_value() else { return false };
            then(widget, cx);
            true
        },
    );
    first.update(cx, |field, cx| field.focus(window, cx));
}

impl Console {
    pub(super) fn ask_about_triggers(
        &mut self,
        id: WidgetId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let session = self.session.clone();
        let show = session.read(cx).ahead();
        let Some(widget) = show.console.get(&id) else { return };
        let WidgetKind::AudioTriggers(triggers) = &widget.kind else { return };
        self.has_asked = true;
        let form = cx.new(|cx| TriggersForm::new(session, widget, triggers, window, cx));
        let shown = form.clone();
        let this = cx.weak_entity();
        let title = tr!("Audio triggers properties: {names}", names = names(&show, &[id]));
        ask(title, form, tr!("OK"), PROPERTIES, window, cx, move |_, cx| {
            let form = shown.read(cx);
            let caption = form.caption.read(cx).value().to_string();
            let triggers = form.triggers(cx);
            let set = |widget: &mut Widget| {
                widget.kind = WidgetKind::AudioTriggers(triggers.clone());
                widget.caption.clone_from(&caption);
            };
            // The console may be closed by now.
            _ = this.update(cx, |this, cx| this.change_all(tr!("Properties"), &[id], set, cx));
            true
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{HIGH, LOW, percent, threshold};

    #[test]
    fn thresholds_keep_their_exact_value_until_they_are_changed() {
        assert_eq!([LOW, HIGH].map(percent), [20, 80]);
        assert_eq!([20, 80].map(|typed| threshold(typed, 0)), [LOW, HIGH]);
        for value in 0..=255 {
            assert_eq!(threshold(percent(value), value), value);
        }
        assert_eq!(threshold(100, 0), 255);
    }
}
