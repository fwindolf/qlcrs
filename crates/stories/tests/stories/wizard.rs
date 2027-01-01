//! Stories of the function wizard.

use std::panic::RefUnwindSafe;
use std::sync::Arc;

use gpui_kit::TestAppContext;
use qlcrs_core::{
    ChannelDef, ChannelGroup, Colour, Command, DefKey, Fixture, FixtureDef, FixtureId, FixtureMode,
    Function, FunctionId, FunctionKind, LiveAction, Show, WidgetKind,
};
use qlcrs_ui::session::Session;
use qlcrs_ui::testing::Screen;

use crate::editors::key;
use crate::window::{CTRL, apply, click_with, in_window, is_there, turn_to, until_there};
use crate::{Test, tests};

pub fn tests() -> Vec<Test> {
    tests![wizard_functions, wizard_odd_even, wizard_widgets]
}

/// A lamp that mixes colours, and another one of the same type.
const LAMPS: [FixtureId; 2] = [FixtureId(0), FixtureId(50)];
const TYPE: &str = "Maker/Lamp";

fn lamp() -> FixtureDef {
    let colours = [Colour::Red, Colour::Green, Colour::Blue, Colour::White].map(Some);
    let channel = |colour: Option<Colour>| ChannelDef {
        name: colour.map_or("Dimmer", Colour::name).into(),
        group: ChannelGroup::Intensity,
        colour,
        ..ChannelDef::default()
    };
    FixtureDef {
        manufacturer: "Maker".into(),
        model: "Lamp".into(),
        channels: colours.into_iter().chain([None]).map(channel).collect(),
        modes: vec![FixtureMode {
            name: "All".into(),
            channels: (0..5).collect(),
            ..FixtureMode::default()
        }],
        ..FixtureDef::default()
    }
}

/// Chooses both lamps in the wizard and opens its page for functions. The console is empty.
fn in_wizard(name: &str, story: impl Fn(&Screen, &mut TestAppContext) + RefUnwindSafe) {
    in_window(name, |screen, cx| {
        let show = screen.session.read_with(cx, |session, _| session.now().show.clone());
        let front = show.fixtures[&LAMPS[0]].clone();
        let front = Fixture { def: DefKey(TYPE.into()), mode: "All".into(), ..front };
        let twin = Fixture { address: 200, ..front.clone() };
        let widgets = show.console.iter().filter(|(_, widget)| widget.parent.is_none());
        let mut commands: Vec<_> = widgets.map(|(id, _)| Command::RemoveWidget(*id)).collect();
        commands.extend([
            Command::PutDefinition(Arc::new(lamp())),
            Command::PutFixture(LAMPS[0], front),
            Command::PutFixture(LAMPS[1], twin),
        ]);
        apply(screen, commands, cx);
        screen.wait(cx, |session| session.now().show.fixtures.contains_key(&LAMPS[1]));
        screen.press(&["main-w"], cx);
        turn_to(screen, "wizard-tabs", 1, cx);
        screen.click("wizard-add", cx);
        screen.click(key("#0"), cx);
        click_with(screen, "#50".into(), CTRL, cx);
        screen.press(&["enter"], cx);
        assert!(is_there(screen, key("row #50"), cx));
        // Enter in the list goes on to the next page.
        screen.click(key("row #50"), cx);
        screen.press(&["enter"], cx);
        story(screen, cx);
    });
}

fn named<'a>(show: &'a Show, name: &str) -> Option<(FunctionId, &'a Function)> {
    let mut functions = show.functions.iter();
    functions.find(|(_, it)| it.name == name).map(|(id, function)| (*id, function))
}

fn has(name: &str) -> impl Fn(&Session) -> bool {
    move |session| named(&session.now().show, name).is_some()
}

/// Everything that the scene changes, by fixture.
fn lit(session: &Session, scene: &str) -> Vec<FixtureId> {
    let (_, function) = named(&session.now().show, scene).unwrap();
    function.scene().unwrap().values.keys().copied().collect()
}

fn wizard_functions() {
    in_wizard("story-wizard-functions", |screen, cx| {
        screen.click(key(format!("kind {TYPE} Colours")), cx);
        screen.click(key(format!("colour {TYPE} Blue")), cx);
        screen.click(key(format!("tick {TYPE} Colours Red scene")), cx);
        // The patterns come from the library.
        screen.settle(cx);
        screen.click(key(format!("kind {TYPE} Animations")), cx);
        until_there(screen, key(format!("tick {TYPE} Animations Animation Rows")), cx);
        screen.click("take", cx);
        screen.wait(cx, has("Lamp - Animation Rows"));
        screen.session.read_with(cx, |session, _| {
            let show = &session.now().show;
            let (_, chaser) = named(show, "Lamp - Colours chaser").unwrap();
            assert_eq!(chaser.children().len(), 6, "eight without blue and red");
            assert_eq!(chaser.folder, "Lamp");
            assert_eq!(lit(session, "Lamp - Amber scene"), LAMPS);
            assert!(!has("Lamp - Blue scene")(session));
            assert!(!has("Lamp - Red scene")(session));
            let (_, rows) = named(show, "Lamp - Animation Rows").unwrap();
            let FunctionKind::Matrix(matrix) = &rows.kind else { panic!("it is a matrix") };
            assert_eq!(show.groups[&matrix.group.unwrap()].heads.len(), 2);
        });
        // All of it is one step.
        screen.click("undo", cx);
        screen.wait(cx, |session| !has("Lamp - Colours chaser")(session));
    });
}

fn wizard_odd_even() {
    in_wizard("story-wizard-odd-even", |screen, cx| {
        // What plays meanwhile does not change what is selected.
        turn_to(screen, "wizard-tabs", 1, cx);
        screen.click(key("row #50"), cx);
        let flash = screen
            .session
            .read_with(cx, |session, _| *session.now().show.functions.keys().next().unwrap());
        screen.session.update(cx, |session, cx| session.act(LiveAction::Start(flash), cx));
        screen.wait(cx, move |session| session.is_active(flash));
        screen.click("wizard-remove", cx);
        assert!(!is_there(screen, key("row #50"), cx));
        screen.click("wizard-add", cx);
        screen.click(key("#50"), cx);
        screen.press(&["enter"], cx);
        turn_to(screen, "wizard-tabs", 2, cx);
        screen.click(key(format!("kind {TYPE} Colours")), cx);
        screen.click(key(format!("halves {TYPE} Colours")), cx);
        screen.click("take", cx);
        screen.wait(cx, has("Lamp - Red scene (Odd)"));
        screen.session.read_with(cx, |session, _| {
            assert_eq!(lit(session, "Lamp - Red scene"), LAMPS);
            assert_eq!(lit(session, "Lamp - Red scene (Odd)"), LAMPS[..1]);
            assert_eq!(lit(session, "Lamp - Red scene (Even)"), LAMPS[1..]);
        });
    });
}

fn wizard_widgets() {
    in_wizard("story-wizard-widgets", |screen, cx| {
        screen.click(key(format!("kind {TYPE} Colours")), cx);
        screen.click("wizard-next", cx);
        screen.click(key(format!("tick {TYPE} Colours")), cx);
        screen.click("take", cx);
        screen.wait(cx, has("Lamp - Red scene"));
        let [red, green] = ["Red scene", "Green scene"].map(|name| {
            screen.session.read_with(cx, |session, _| {
                let show = &session.now().show;
                let button = show
                    .console
                    .iter()
                    .find(|(_, widget)| format!("{} scene", widget.caption) == name);
                let (button, widget) = button.unwrap();
                let solo = show.console[&widget.parent.unwrap()].frame().unwrap().solo;
                assert!(solo.is_some(), "{name} is not in a solo frame");
                let (scene, _) = named(show, &format!("Lamp - {name}")).unwrap();
                (("widget", button.0 as usize), scene)
            })
        });
        screen.session.read_with(cx, |session, _| {
            let mut kinds = session.now().show.console.values().map(|widget| &widget.kind);
            assert!(kinds.any(|kind| matches!(kind, WidgetKind::Slider(_))));
        });
        screen.click("Virtual Console", cx);
        screen.click("mode", cx);
        screen.wait(cx, |session| session.now().live.operating);
        screen.click(red.0, cx);
        screen.wait(cx, |session| session.is_active(red.1));
        screen.click(green.0, cx);
        screen.wait(cx, |session| session.is_active(green.1) && !session.is_active(red.1));
        // The console opens it, too.
        screen.click(green.0, cx);
        screen.wait(cx, |session| !session.is_active(green.1));
        screen.click("mode", cx);
        screen.wait(cx, |session| !session.now().live.operating);
        screen.click("wizard", cx);
        assert!(is_there(screen, "wizard-next", cx));
    });
}
