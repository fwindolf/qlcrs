//! What the function wizard makes for made-up fixtures.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use qlcrs_core::{
    Capability, ChannelDef, ChannelGroup, ClickAndGo, Colour, Command, DefKey, Fixture, FixtureDef,
    FixtureId, FixtureMode, Function, FunctionKind, PatternRef, Show, SliderDrives, Widget,
    WidgetKind,
};

use qlcrs_qlc::{Library, Original, read_project};

use super::plan::{COLOURS, Choice, Kind};
use super::ticks::Node;
use super::widgets::{self, Look};

const FADER: ChannelGroup = ChannelGroup::Intensity;

fn channel(name: &str, group: ChannelGroup, colour: Option<Colour>) -> ChannelDef {
    ChannelDef { name: name.into(), group, colour, ..ChannelDef::default() }
}

fn range(name: &str, min: u8, max: u8) -> Capability {
    Capability { min, max, name: name.into(), ..Capability::default() }
}

/// "Bar" has two heads with red, green, blue and white. "Spot" can move and has a gobo wheel, which is on another
/// channel in its second mode.
fn show() -> Show {
    let mut bar = vec![channel("Dimmer", FADER, None)];
    for head in ["1", "2"] {
        for colour in [Colour::Red, Colour::Green, Colour::Blue, Colour::White] {
            bar.push(channel(&format!("{} {head}", colour.name()), FADER, Some(colour)));
        }
    }
    let mode = |name: &str, channels: Vec<usize>, heads| FixtureMode {
        name: name.into(),
        channels,
        heads,
        ..FixtureMode::default()
    };
    let mut gobo = channel("Gobo wheel", ChannelGroup::Gobo, None);
    gobo.capabilities = vec![range("Open", 0, 9), range("Stars", 10, 20), range("Open", 21, 255)];
    let spot = vec![
        channel("Pan", ChannelGroup::Pan, None),
        channel("Tilt", ChannelGroup::Tilt, None),
        gobo,
        channel("Dimmer", FADER, None),
    ];
    let def = |model: &str, channels, modes| {
        Command::PutDefinition(Arc::new(FixtureDef {
            manufacturer: "Maker".into(),
            model: model.into(),
            channels,
            modes,
            ..FixtureDef::default()
        }))
    };
    let heads = vec![vec![1, 2, 3, 4], vec![5, 6, 7, 8]];
    let fixture = |id: u32, model: &str, mode: &str| {
        let fixture = Fixture {
            name: format!("{model} {id}"),
            def: DefKey::new("Maker", model),
            mode: mode.into(),
            universe: 0,
            address: (id * 20) as u16,
            merge: BTreeMap::new(),
            no_fade: BTreeSet::new(),
            modifiers: BTreeMap::new(),
        };
        Command::PutFixture(FixtureId(id), fixture)
    };
    let mut show = Show::default();
    show.apply(&[
        def("Bar", bar, vec![mode("All", (0..9).collect(), heads)]),
        def(
            "Spot",
            spot,
            vec![mode("Large", (0..4).collect(), vec![]), mode("Small", vec![3, 2], vec![])],
        ),
        fixture(1, "Bar", "All"),
        fixture(2, "Bar", "All"),
        fixture(3, "Spot", "Large"),
        fixture(4, "Spot", "Small"),
    ])
    .unwrap();
    show
}

fn choice(fixtures: &[u32], kinds: &[(&str, Kind)]) -> Choice {
    Choice {
        fixtures: fixtures.iter().copied().map(FixtureId).collect(),
        kinds: kinds.iter().map(|(model, kind)| (DefKey::new("Maker", model), *kind)).collect(),
        odd_even: BTreeSet::new(),
        colours: BTreeSet::new(),
        patterns: vec!["Stripes".into(), "Waves".into()],
        without: BTreeSet::new(),
        widgets: BTreeSet::new(),
        look: Look::default(),
    }
}

fn made(show: &Show, choice: &Choice) -> Show {
    let mut after = show.clone();
    let scripts = ["Stripes", "Waves"].map(|name| (name.to_owned(), Arc::from("(script)")));
    let wanted = choice.missing_patterns(show);
    let scripts = scripts.into_iter().filter(|(name, _)| wanted.contains(name)).collect();
    after.apply(&choice.make(show, &scripts).commands).unwrap();
    after
}

fn named<'a>(show: &'a Show, name: &str) -> &'a Function {
    let mut functions = show.functions.values();
    functions.find(|it| it.name == name).unwrap_or_else(|| panic!("there is no {name}"))
}

/// What a scene sets, as fixture, channel and value.
fn values(show: &Show, name: &str) -> Vec<(u32, u16, u8)> {
    let scene = named(show, name).scene().unwrap();
    let values = scene.values.iter();
    values.flat_map(|(id, all)| all.iter().map(|(at, value)| (id.0, *at, *value))).collect()
}

/// The keys of everything that can be ticked.
fn entries(nodes: &[Node]) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for node in nodes {
        match node.inside.is_empty() {
            true => _ = found.insert(node.key.clone()),
            false => found.extend(entries(&node.inside)),
        }
    }
    found
}

fn with_all_widgets(mut choice: Choice, show: &Show) -> Choice {
    let items = widgets::items(&choice, show, &choice.wanted(show));
    choice.widgets = entries(&items.iter().map(|item| item.node()).collect::<Vec<_>>());
    choice
}

fn widget<'a>(show: &'a Show, caption: &str) -> &'a Widget {
    let mut widgets = show.console.values();
    widgets.find(|it| it.caption == caption).unwrap_or_else(|| panic!("there is no {caption}"))
}

#[test]
fn each_type_offers_what_it_can_do() {
    let types = choice(&[1, 3, 4], &[]).types(&show());
    let kinds: Vec<_> = types.iter().map(|of| (of.model.as_str(), of.kinds.clone())).collect();
    // A bar alone has two heads for an animation already.
    let bar = vec![Kind::Colours, Kind::Animations];
    assert_eq!(kinds, [("Bar", bar), ("Spot", vec![Kind::Gobos])]);
}

#[test]
fn colours_become_scenes_and_a_chaser() {
    let mut choice = choice(&[1], &[("Bar", Kind::Colours)]);
    let show = made(&show(), &choice);
    assert_eq!(show.functions.len(), 9, "eight usual colours and their chaser");
    // 255, 85 and 0 is amber. White light of its own stays off.
    let amber = [(1, 1, 255), (1, 2, 85), (1, 3, 0), (1, 4, 0)];
    let amber = amber.into_iter().chain([(1, 5, 255), (1, 6, 85), (1, 7, 0), (1, 8, 0)]);
    assert_eq!(values(&show, "Bar - Amber scene"), amber.collect::<Vec<_>>());
    let white = [(1, 1, 0), (1, 2, 0), (1, 3, 0), (1, 4, 255)];
    assert_eq!(values(&show, "Bar - White scene")[..4], white);
    let chaser = named(&show, "Bar - Colours chaser");
    assert_eq!((chaser.children().len(), chaser.folder.as_str()), (8, "Bar"));
    assert_eq!((chaser.speed.fade_in, chaser.speed.duration), (3000, 10_000));

    // Without red, and with orange, which is not usual.
    let position = |name| COLOURS.iter().position(|(colour, _)| *colour == name).unwrap();
    let def = DefKey::new("Maker", "Bar");
    choice.colours = ["Red", "Orange"].map(|name| (def.clone(), position(name))).into();
    let palettes = choice.palettes(&show);
    let names: Vec<_> = palettes[0].functions.iter().map(|it| it.short.as_str()).collect();
    assert!(names.contains(&"Orange scene") && !names.contains(&"Red scene"), "{names:?}");
}

#[test]
fn odd_and_even_heads_get_scenes_of_their_own() {
    let mut choice = choice(&[1, 2], &[("Bar", Kind::Colours)]);
    choice.odd_even.clone_from(&choice.kinds);
    let show = made(&show(), &choice);
    let on = |name: &str| {
        let values = values(&show, name).into_iter();
        values.filter(|(.., value)| *value > 0).map(|(id, at, _)| (id, at)).collect::<Vec<_>>()
    };
    assert_eq!(on("Bar - Red scene"), [(1, 1), (1, 5), (2, 1), (2, 5)]);
    assert_eq!(on("Bar - Red scene (Odd)"), [(1, 1), (2, 1)]);
    assert_eq!(on("Bar - Red scene (Even)"), [(1, 5), (2, 5)]);
}

#[test]
fn ranges_become_scenes_in_every_mode() {
    let show = made(&show(), &choice(&[3, 4], &[("Spot", Kind::Gobos)]));
    // The middle of 10 to 20. The wheel is the second channel of the small mode.
    assert_eq!(values(&show, "Spot - Gobo wheel - Stars"), [(3, 2, 15), (4, 1, 15)]);
    // Of two ranges with one name, the first one counts.
    assert_eq!(values(&show, "Spot - Gobo wheel - Open"), [(3, 2, 4), (4, 1, 4)]);
    assert_eq!(show.functions.len(), 3);
}

#[test]
fn what_is_not_wanted_is_left_out() {
    let mut choice = choice(&[3], &[("Spot", Kind::Gobos)]);
    let before = show();
    let palettes = choice.palettes(&before);
    let scenes = || palettes[0].functions.iter().filter(|it| it.short.contains("wheel"));
    choice.without = scenes().take(1).map(|it| it.key.clone()).collect();
    let show = made(&before, &choice);
    assert_eq!(named(&show, "Spot - Gobo macros chaser").children().len(), 1);
    // A chaser without steps is of no use.
    choice.without = scenes().map(|it| it.key.clone()).collect();
    assert_eq!(made(&before, &choice).functions.len(), 0);
}

#[test]
fn animations_get_a_group_and_their_scripts() {
    let show = made(&show(), &choice(&[1, 2], &[("Bar", Kind::Animations)]));
    let group = show.groups.values().next().unwrap();
    assert_eq!((group.name.as_str(), group.width, group.height), ("Bar - RGB Group", 4, 1));
    let FunctionKind::Matrix(matrix) = &named(&show, "Bar - Animation Waves").kind else {
        panic!("it is a matrix");
    };
    assert_eq!(matrix.pattern, PatternRef::Script("Waves".into()));
    assert_eq!(matrix.group.as_ref(), show.groups.keys().next());
    assert!(show.scripts.contains_key("Waves"));
}

#[test]
fn widgets_stand_side_by_side_below_the_others() {
    let before = made(&show(), &with_all_widgets(choice(&[3], &[]), &show()));
    let lowest = |show: &Show| {
        let on_page = show.console.values().filter(|it| it.parent.is_some_and(|id| id.0 == 1));
        on_page.map(|it| it.area.y + it.area.height as i32).max().unwrap()
    };
    let end = lowest(&before);
    let choice = choice(&[1], &[("Bar", Kind::Colours)]);
    let show = made(&before, &with_all_widgets(choice, &before));
    let frame = widget(&show, "Colours - Bar");
    assert_eq!((frame.area.x, frame.area.y), (10, end + 10));
    let solo = widget(&show, "Presets solo frame");
    assert!(solo.frame().unwrap().solo.is_some());
    // Lines of four buttons of 90 pixels, with 10 around each.
    let at = |name: &str| (widget(&show, name).area.x, widget(&show, name).area.y);
    assert_eq!((at("White"), at("Magenta"), at("Blue")), ((10, 40), (310, 40), (10, 100)));
    assert_eq!((solo.area.width, solo.area.height), (410, 160));
    let WidgetKind::Slider(slider) = &widget(&show, "Click & Go RGB").kind else {
        panic!("it is a slider");
    };
    let SliderDrives::Level(level) = &slider.drives else { panic!("it sets channels") };
    assert_eq!(level.colour, ClickAndGo::Rgb);
    // White light would make every colour pale.
    let id = FixtureId(1);
    assert_eq!(level.channels, [1, 2, 3, 5, 6, 7].map(|at| (id, at)));
    // Nothing covers anything else in the same frame and on the same page.
    for (id, one) in &show.console {
        for (other, two) in show.console.range(id..).skip(1) {
            let (a, b) = (one.area, two.area);
            let apart = a.x + a.width as i32 <= b.x
                || b.x + b.width as i32 <= a.x
                || a.y + a.height as i32 <= b.y
                || b.y + b.height as i32 <= a.y;
            let together = (one.parent, one.page) == (two.parent, two.page);
            assert!(apart || !together, "{id:?} and {other:?} overlap");
        }
    }
}

#[test]
fn frames_for_channels_have_a_page_for_all_and_one_for_each() {
    let mut choice = choice(&[1, 2], &[]);
    choice.look.each_head = true;
    let show = made(&show(), &with_all_widgets(choice, &show()));
    let frame = widget(&show, "Channels - Bar");
    let pages = &frame.frame().unwrap().pages.as_ref().unwrap().pages;
    let names: Vec<_> = pages.iter().map(|page| page.name.as_str()).collect();
    let single = ["Bar 1, Head 1", "Bar 1, Head 2", "Bar 2, Head 1", "Bar 2, Head 2"];
    assert_eq!(names, [&["All"][..], &single].concat());
    let mixes = show.console.values().filter(|it| it.caption == "RGB");
    let channels = mixes.map(|it| {
        let WidgetKind::Slider(slider) = &it.kind else { panic!("it is a slider") };
        let SliderDrives::Level(level) = &slider.drives else { panic!("it sets channels") };
        let channels: Vec<_> = level.channels.iter().map(|(id, at)| (id.0, *at)).collect();
        (it.page, channels, level.follows.is_some())
    });
    let all: Vec<_> = [1, 2].iter().flat_map(|id| [1, 5, 2, 6, 3, 7].map(|at| (*id, at))).collect();
    let mut channels: Vec<_> = channels.collect();
    channels[0].1.sort_unstable();
    let mut sorted = all;
    sorted.sort_unstable();
    assert_eq!(channels[0], (0, sorted, false));
    assert_eq!(channels[4], (4, vec![(2, 5), (2, 6), (2, 7)], true));
}

/// A show with one fixture, whose only mode has these channels and no heads.
fn lamp(colours: &[Colour]) -> Show {
    let channels = colours.iter().enumerate();
    let channels: Vec<_> =
        channels.map(|(at, colour)| channel(&format!("{at}"), FADER, Some(*colour))).collect();
    let mut show = show();
    let def = Arc::make_mut(show.definitions.get_mut(&DefKey::new("Maker", "Bar")).unwrap());
    def.modes[0].channels = (0..channels.len()).collect();
    def.modes[0].heads.clear();
    def.channels = channels;
    show
}

fn levels(show: &Show, name: &str) -> Vec<u8> {
    values(show, name).into_iter().map(|(.., value)| value).collect()
}

/// Many bars have several sets of colours and no heads.
#[test]
fn every_set_of_colours_lights_up_without_heads() {
    use Colour::{Blue, Green, Red};
    let before = lamp(&[Red, Green, Blue, Red, Green, Blue]);
    let choice = choice(&[1], &[("Bar", Kind::Colours)]);
    let show = made(&before, &with_all_widgets(choice, &before));
    assert_eq!(levels(&show, "Bar - Red scene"), [255, 0, 0, 255, 0, 0]);
    for name in ["RGB", "Click & Go RGB"] {
        let WidgetKind::Slider(slider) = &widget(&show, name).kind else {
            panic!("it is a slider")
        };
        let SliderDrives::Level(level) = &slider.drives else { panic!("it sets channels") };
        assert_eq!(level.channels.len(), 6, "{name}");
    }
}

#[test]
fn filters_take_away_the_other_colours() {
    use Colour::{Cyan, Magenta, White, Yellow};
    let choice = choice(&[1], &[("Bar", Kind::Colours)]);
    let show = made(&lamp(&[Cyan, Magenta, Yellow]), &choice);
    assert_eq!(levels(&show, "Bar - Red scene"), [0, 255, 255]);
    assert_eq!(levels(&show, "Bar - White scene"), [0, 0, 0]);
    // Amber is 255, 85 and 0.
    assert_eq!(levels(&show, "Bar - Amber scene"), [0, 170, 255]);
    let show = made(&lamp(&[Cyan, Magenta, Yellow, White]), &choice);
    assert_eq!(levels(&show, "Bar - Red scene"), [0, 255, 255, 0]);
    assert_eq!(levels(&show, "Bar - White scene"), [255, 255, 255, 255]);
}

/// Otherwise the dimmer on the page of one head would dim all of them.
#[test]
fn pages_of_heads_only_have_what_is_theirs() {
    let mut choice = choice(&[1], &[]);
    choice.look.each_head = true;
    let show = made(&show(), &with_all_widgets(choice, &show()));
    let on = |page| {
        let widgets =
            show.console.values().filter(move |it| it.page == page && it.frame().is_none());
        widgets.map(|it| it.caption.as_str()).collect::<Vec<_>>()
    };
    assert_eq!(
        (on(0), on(1), on(2)),
        (vec!["RGB", "White 1", "Dimmer"], vec!["RGB", "White 1"], vec!["RGB", "White 1"])
    );
}

#[test]
fn a_pad_moves_all_heads() {
    let show = made(&show(), &with_all_widgets(choice(&[3], &[]), &show()));
    let WidgetKind::XyPad(pad) = &widget(&show, "XY pad").kind else { panic!("it is a pad") };
    let heads: Vec<_> = pad.heads.iter().map(|head| (head.fixture.0, head.head)).collect();
    assert_eq!(heads, [(3, 0)]);
}

/// Somebody can go back to QLC+ with what the wizard made.
#[test]
fn a_saved_project_keeps_everything() {
    let mut choice = choice(&[1, 2, 3, 4], &[("Bar", Kind::Colours), ("Spot", Kind::Gobos)]);
    choice.look.each_head = true;
    let show = made(&show(), &with_all_widgets(choice, &show()));
    let mut library = Library::default();
    for def in show.definitions.values() {
        library.add((**def).clone());
    }
    let file = Original::default().write(&show);
    let read = read_project(&file, &library).unwrap().show;
    assert_eq!(read.functions, show.functions);
    assert_eq!(read.console.len(), show.console.len());
    // The frame around everything has no place for a header in the file.
    for (id, widget) in show.console.iter().filter(|(_, widget)| widget.parent.is_some()) {
        let found = &read.console[id];
        // Reading numbers the layers anew, in the same order.
        assert_eq!(&Widget { layer: widget.layer, ..found.clone() }, widget);
    }
}
