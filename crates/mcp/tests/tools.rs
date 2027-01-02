mod common;

use common::*;
use qlcrs_api::{AgentMode, Request, WaitingChange};
use qlcrs_core::{
    ButtonAction, Capability, ChannelDef, ChannelGroup, Command, DefKey, Fixture, FixtureDef,
    FixtureId, FixtureMode, Function, FunctionId, FunctionKind, LiveAction, Part, RoomScan, Scope,
    Show, Shows, SpareConsole, Widget, WidgetId, WidgetKind,
};
use qlcrs_qlc::{Library, read_layout, read_profile};
use serde_json::{Value, json};

/// Other kinds need those before them.
const KINDS: [&str; 24] = [
    "fixture_type",
    "fixture",
    "group",
    "palette",
    "central_colour",
    "universe",
    "controller",
    "surface",
    "scene",
    "collection",
    "chaser",
    "sequence",
    "efx",
    "rgb_matrix",
    "audio",
    "video",
    "script",
    "frame",
    "solo_frame",
    "button",
    "slider",
    "cue_list",
    "label",
    "show",
];

/// The controller of the example.
const PADS: &str = r#"<InputProfile><Manufacturer>Maker</Manufacturer><Model>Pads</Model>
    <Channel Number="0"><Name>Pad 1</Name><Type>Button</Type></Channel>
    <Channel Number="1"><Name>Pad 2</Name><Type>Button</Type></Channel>
    <Channel Number="2"><Name>Pad 3</Name><Type>Button</Type></Channel>
    <Channel Number="3"><Name>Pad 4</Name><Type>Button</Type></Channel>
    <Channel Number="4"><Name>Fader</Name><Type>Slider</Type></Channel></InputProfile>"#;

#[test]
fn each_example_works_and_reads_as_it_is_described() {
    let (mut user, mut agent) = start("examples");
    let profile = Command::PutProfile(read_profile(PADS).unwrap().into());
    let turn = [0.0, 0.6, 0.0, 0.8];
    let scan = RoomScan { file: "room.ply".into(), scale: 0.7, turn, at: [1.0, 0.2, 3.0] };
    user.edit(vec![profile, Command::SetScan(Some(scan))]);
    agent.catch_up();
    let kinds = agent.call("describe", json!({}))["kinds"].clone();
    assert_eq!(kinds.as_array().unwrap().len(), KINDS.len() + 1, "{kinds}");
    for kind in KINDS {
        let description = agent.call("describe", json!({ "kind": kind }))["description"].clone();
        let Some(example) = description.get("example") else { continue };
        let edit = json!({ "new_task": format!("Example of {kind}"), "operations": example });
        let answer = agent.call("edit", edit);
        for item in answer["new"].as_array().unwrap() {
            let got = agent.call("get", json!({ "items": [item] }))["items"][0].clone();
            let mut fields = got["fields"].clone();
            let read = fields.as_object().unwrap_or_else(|| panic!("{got}"));
            let described = description["fields"].as_object().unwrap();
            let unknown = read.keys().find(|key| *key != "kind" && !described.contains_key(*key));
            assert_eq!(unknown, None, "of {kind}");
            // What is read can be sent back.
            fields.as_object_mut().unwrap().remove("kind");
            let same = json!({
                "task": answer["task"], "dry_run": true, "operations": [{ "change": item, "to": fields }],
            });
            agent.call("edit", same);
        }
    }
}

#[test]
fn every_item_of_a_project_can_be_read_and_sent_back() {
    let (mut user, mut agent) = start("items");
    user.ask(Request::SetAgentMode(AgentMode::HandsOff)).unwrap();
    let before = user.now().show.clone();
    let found = agent.call("find", json!({}));
    let found = found["found"].as_array().unwrap().iter();
    // Files can have types with mistakes, which an edit has to repair.
    for line in found.filter(|line| line["kind"] != "fixture_type") {
        let item = &line["item"];
        let fields = agent.call("get", json!({ "items": [item] }))["items"][0]["fields"].clone();
        let operations = [json!({ "change": item, "to": fields })];
        agent.call("edit", json!({ "new_task": "Same", "operations": operations }));
        // Those that wait even now.
        let waiting = user.now().agents.waiting.clone();
        for WaitingChange { id, parts, .. } in waiting {
            user.ask(Request::AcceptChange { change: id, parts, always: false }).unwrap();
        }
        assert_eq!(user.now().show, before, "after {item}");
    }
}

#[test]
fn the_overview_tells_what_there_is() {
    let (mut user, mut agent) = start("overview");
    user.ask(Request::Act(LiveAction::Operate(true))).unwrap();
    let overview = agent.call("show_overview", json!({}));
    assert_eq!(overview["project"], "show.qxw");
    assert_eq!(overview["counts"]["fixture"], 3);
    assert_eq!(overview["counts"]["button"], 3, "{overview}");
    assert_eq!(overview["live"]["is_operated"], true);
    assert_eq!(overview["universes"][0]["item"].as_str().map(|it| &it[..10]), Some("universe:1"));
}

#[test]
fn items_are_found_by_what_uses_them() {
    let (mut user, mut agent) = start("uses");
    let copy = SpareConsole { widgets: user.now().show.console.clone(), ..SpareConsole::default() };
    user.edit(vec![Command::SetSpare(Some(Box::new(copy)))]);
    agent.catch_up();
    let users = agent.call("find", json!({ "uses": "function:3" }));
    let users: Vec<_> = users["found"].as_array().unwrap().iter().map(|it| &it["item"]).collect();
    assert!(users.contains(&&json!("function:6 (Loop)")), "{users:?}");
    assert!(users.contains(&&json!("widget:4 (Warm)")), "{users:?}");
    assert!(users.contains(&&json!("widget 4 in the second console (Warm)")), "{users:?}");
    let widgets = agent.call("find", json!({ "uses": "function:3", "kind": "widget" }));
    assert!(widgets.to_string().contains("in the second console"), "{widgets}");
    let refused = agent.fail("find", json!({ "uses": "Warmth" }));
    assert!(
        refused.contains("There is no item called \"Warmth\". Similar: function:3"),
        "{refused}"
    );
}

#[test]
fn the_check_finds_what_is_dead() {
    let (mut user, mut agent) = start("check");
    let add = json!({ "new_task": "Mistakes", "operations": [
        { "add": { "kind": "button", "caption": "Dead", "x": 0, "y": 0 } },
        { "add": { "kind": "collection", "name": "Empty", "functions": [] } },
        { "add": { "kind": "scene", "name": "Inner" } },
        { "add": { "kind": "scene", "name": "Prepared" } },
        { "add": { "kind": "collection", "name": "Outer", "functions": ["Inner"] } },
    ]});
    agent.call("edit", add);
    // The console that is not in use needs its functions, too.
    user.until(|now| now.show.functions.values().any(|it| it.name == "Prepared"));
    let mut button = user.now().show.console[&WidgetId(4)].clone();
    let WidgetKind::Button(it) = &mut button.kind else { panic!("{button:?}") };
    let functions = &user.now().show.functions;
    let prepared = functions.iter().find(|(_, function)| function.name == "Prepared").unwrap().0;
    it.action = ButtonAction::Toggle { function: Some(*prepared), level: None };
    let widgets = [(WidgetId(4), Widget { parent: None, ..button })].into();
    let spare = SpareConsole { widgets, ..SpareConsole::default() };
    user.edit(vec![Command::SetSpare(Some(Box::new(spare)))]);
    agent.catch_up();
    let check = agent.call("check_show", json!({}));
    assert!(texts(&check["dead_widgets"]).iter().any(|it| it.ends_with("(Dead)")), "{check}");
    assert!(texts(&check["empty_functions"]).iter().any(|it| it.ends_with("(Empty)")), "{check}");
    let unused = texts(&check["unused_functions"]);
    let place = |name| unused.iter().position(|it| it.ends_with(name)).unwrap();
    assert!(place("(Outer)") < place("(Inner)"), "{unused:?}");
    assert!(!unused.contains(&"function:3 (Warm)"));
    assert!(!unused.iter().any(|it| it.ends_with("(Prepared)")), "{unused:?}");
    assert!(!check["fixtures_without_a_working_output"].as_array().unwrap().is_empty());
}

#[test]
fn a_profile_brings_its_layout_along() {
    let mut library = Library::default();
    let profile = r#"<InputProfile><Manufacturer>Maker</Manufacturer><Model>Pads</Model>
        <Channel Number="0"><Name>Pad</Name><Type>Button</Type></Channel></InputProfile>"#;
    library.add_profile(read_profile(profile).unwrap());
    let layout = r#"{ "profile": "Maker Pads", "size": [50, 40], "controls": [
        { "first": 0, "at": [10, 10], "shape": "round", "size": [8, 8] } ] }"#;
    library.add_layout(read_layout(layout).unwrap());
    let (mut user, mut agent) = start_with("layout", library);
    let change = json!({ "change": "universe:1", "to": { "profile": "Maker Pads" } });
    agent.call("edit", json!({ "new_task": "Pads", "operations": [change] }));
    // Devices wait for the user.
    let change = user.waiting();
    assert!(change.parts.contains(&Part::Layout("Maker Pads".into())), "{:?}", change.parts);
    let accept = Request::AcceptChange { change: change.id, parts: change.parts, always: false };
    user.ask(accept).unwrap();
    user.until(|now| now.show.layouts.contains_key("Maker Pads"));
}

#[test]
fn the_output_shows_what_runs() {
    let (mut user, mut agent) = start("output");
    let dark = agent.call("read_output", json!({ "fixtures": ["Dimmers"] }));
    let dark = dark["fixtures"]["fixture:1 (Dimmers)"].as_object().unwrap().clone();
    assert_eq!(dark.len(), 4);
    let add = json!({ "new_task": "Light", "operations": [
        { "add": { "kind": "scene", "name": "Light", "values": { "Dimmers": { "1": "50%" } } } },
    ]});
    agent.call("edit", add);
    let is_light = |function: &Function| function.name == "Light";
    user.until(|now| now.show.functions.values().any(is_light));
    let functions = &user.now().show.functions;
    let id = *functions.iter().find(|(_, function)| is_light(function)).unwrap().0;
    user.ask(Request::Act(LiveAction::Start(id))).unwrap();
    user.until(|now| now.live.active.contains(&id));
    let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        let lit = agent.call("read_output", json!({}));
        if lit["fixtures"]["fixture:1 (Dimmers)"].to_string().contains(":128") {
            break;
        }
        assert!(std::time::Instant::now() < until, "{lit}");
    }
}

#[test]
fn only_steps_of_a_sequence_have_colours() {
    let (mut user, mut agent) = start("step-colours");
    let values = json!({ "Dimmers": { "1": "50%" } });
    let steps = json!([{ "values": values, "colour": "#ff0000" }, { "values": values }]);
    let add = json!({ "new_task": "Light", "operations": [
        { "add": { "kind": "scene", "name": "Light", "values": values } },
        { "add": { "kind": "sequence", "name": "Parts", "scene": "Light", "steps": steps } },
    ]});
    agent.call("edit", add);
    user.until(|now| now.show.functions.values().any(|function| function.name == "Parts"));
    let show = &user.now().show;
    let parts = show.functions.values().find(|function| function.name == "Parts").unwrap();
    let FunctionKind::Sequence(sequence) = &parts.kind else { panic!("it is a sequence") };
    let colours: Vec<_> = sequence.steps.iter().map(|step| step.colour).collect();
    assert_eq!(colours, [Some(0xff_0000), None]);
    let steps = json!([{ "function": "Light", "colour": "#ff0000" }]);
    let chaser = json!({ "add": { "kind": "chaser", "name": "Chase", "steps": steps } });
    let error = agent.fail("edit", json!({ "new_task": "Chase", "operations": [chaser] }));
    assert!(error.contains("sequence"), "{error}");
}

#[test]
fn long_answers_are_cut_and_lists_have_pages() {
    let (mut user, mut agent) = start("long");
    let scene = user.now().show.functions[&FunctionId(3)].clone();
    let scenes = (1000..3500).map(|id| {
        let function = Function { name: format!("Scene {id}"), ..scene.clone() };
        Command::PutFunction(FunctionId(id), function)
    });
    user.edit(scenes.collect());
    agent.catch_up();
    let page = agent.call("find", json!({ "text": "scene ", "skip": 2450 }));
    assert_eq!((&page["total"], page["found"].as_array().unwrap().len()), (&json!(2500), 50));
    let first = agent.call("find", json!({ "text": "scene " }));
    assert!(first["more"].as_str().unwrap().contains("\"skip\": 100"));
    let check = agent.call("check_show", json!({}));
    assert!(check.to_string().len() < 61_000);
    assert!(check["cut"].is_string());
}

#[test]
fn a_mistake_in_an_edit_names_what_works() {
    let (_user, mut agent) = start("mistakes");
    let mut refused = |operation: Value| {
        let edit = json!({ "new_task": "Mistake", "operations": [operation] });
        agent.fail("edit", edit)
    };
    for (operation, hint) in [
        (json!({ "add": { "kind": "scene", "name": "A", "nme": "B" } }), "unknown field `nme`"),
        (json!({ "add": { "kind": "xy_pad" } }), "`describe` lists what it can"),
        (json!({ "change": "function:3" }), "It has to be"),
        (json!({ "delete": "function:999" }), "There is no function:999"),
        (
            json!({ "change": "function:3", "to": { "values": { "Laser": { "Gobo": 1 } } } }),
            "has no channel \"Gobo\", but: ",
        ),
        (
            json!({ "change": "function:3", "to": { "values": { "Laser": { "1": 256 } } } }),
            "0 to 255",
        ),
        (
            json!({ "add": { "kind": "fixture", "name": "A", "type": "No/Such", "mode": "1" } }),
            "No fixture type is called",
        ),
        (json!({ "delete": "function:3" }), "is still used by"),
    ] {
        let refused = refused(operation);
        assert!(refused.contains(hint), "{refused}");
        assert!(refused.ends_with("Nothing was changed."), "{refused}");
    }
}

#[test]
fn matrices_and_wheels_follow_a_colour() {
    let (mut user, mut agent) = start("wheels");
    let slot = |min: u8, name: &str, rgb| Capability {
        min,
        max: min + 9,
        name: name.into(),
        shows: Some(Shows::Colour(rgb, None)),
        ..Capability::default()
    };
    let wheel = ChannelDef {
        group: ChannelGroup::Colour,
        capabilities: vec![slot(0, "Red", 0xff0000), slot(10, "Blue", 0x0000ff)],
        ..ChannelDef::default()
    };
    let modes = vec![FixtureMode { channels: vec![0], ..FixtureMode::default() }];
    let def = FixtureDef {
        manufacturer: "Test".into(),
        model: "Head".into(),
        channels: vec![wheel],
        modes,
        ..FixtureDef::default()
    };
    let fixture_type = DefKey::of(&def).0;
    let fixture = Fixture {
        name: "Head".into(),
        def: DefKey::of(&def),
        mode: String::new(),
        universe: 0,
        address: 400,
        merge: Default::default(),
        no_fade: Default::default(),
        modifiers: Default::default(),
    };
    user.edit(vec![
        Command::PutDefinition(def.into()),
        Command::PutFixture(FixtureId(400), fixture),
    ]);
    agent.catch_up();
    let edit = |operations: Value| json!({ "new_task": "Colours", "operations": operations });
    let answer = agent.call(
        "edit",
        edit(json!([
            { "add": { "kind": "central_colour", "name": "Colour 1", "colour": "#ff8000" } },
            { "add": {
                "kind": "rgb_matrix", "name": "Plain", "pattern": "Plain Color",
                "colours": [], "follows": { "2": "Colour 1" },
            } },
        ])),
    );
    let (colour, matrix) = (answer["new"][0].clone(), answer["new"][1].clone());
    let get = |agent: &mut Agent, item: &Value| {
        agent.call("get", json!({ "items": [item] }))["items"][0]["fields"].clone()
    };
    assert_eq!(get(&mut agent, &matrix)["colours"], json!(["#ff0000", "#ff8000"]));
    assert_eq!(get(&mut agent, &matrix)["follows"], json!({ "2": colour }));
    let change = |item: &Value, to: Value| edit(json!([{ "change": item, "to": to }]));
    let both = json!({ "colours": ["#ff0000", "#00ff00"], "follows": { "2": "Colour 1" } });
    let refused = agent.fail("edit", change(&matrix, both));
    assert!(refused.contains("another one"), "{refused}");
    agent.call("edit", change(&matrix, json!({ "follows": { "2": null } })));
    assert_eq!(get(&mut agent, &matrix)["colours"][1], "#ff8000");
    assert!(get(&mut agent, &matrix).get("follows").is_none());

    let wheels = |shows| json!({ "wheels": [{ "fixture_type": fixture_type, "colour": "#ff8000", "shows": shows }] });
    agent.call("edit", change(&colour, wheels("Blue")));
    assert_eq!(get(&mut agent, &colour)["wheels"], wheels("Blue")["wheels"]);
    let refused = agent.fail("edit", change(&colour, wheels("Pink")));
    assert!(refused.contains("only has: Red, Blue"), "{refused}");
}

#[test]
fn steps_keep_who_follows_a_colour_in_another_order() {
    let (mut user, mut agent) = start("followers");
    let edit = |operations: Value| json!({ "new_task": "Colours", "operations": operations });
    for kind in ["fixture_type", "fixture"] {
        let description = agent.call("describe", json!({ "kind": kind }))["description"].clone();
        agent.call("edit", edit(description["example"].clone()));
    }
    let values = json!({ "PAR 1": { "Red": 0, "Green": 0, "Blue": 0 } });
    let steps = json!([
        { "values": values, "duration": 500 },
        { "values": {}, "follows": { "PAR 1": "Colour 1" }, "duration": 500 },
    ]);
    let answer = agent.call(
        "edit",
        edit(json!([
            { "add": { "kind": "central_colour", "name": "Colour 1", "colour": "#ff8000" } },
            { "add": { "kind": "scene", "name": "All", "values": values } },
            { "add": { "kind": "sequence", "name": "Coloured", "scene": "All", "steps": steps } },
        ])),
    );
    let item = answer["new"][2].clone();
    let get = |agent: &mut Agent| {
        agent.call("get", json!({ "items": [item] }))["items"][0]["fields"]["steps"].clone()
    };
    let mut steps = get(&mut agent);
    assert_eq!(steps[1]["follows"].as_object().unwrap().len(), 1, "{steps}");
    steps.as_array_mut().unwrap().reverse();
    let change = |steps: &Value| edit(json!([{ "change": item, "to": { "steps": steps } }]));
    agent.call("edit", change(&steps));
    assert_eq!(get(&mut agent), steps);

    steps[0]["values"] = values;
    let refused = agent.fail("edit", change(&steps));
    assert!(refused.contains("other values in a step"), "{refused}");

    // Another colour would change the locked sequence.
    let named = |show: &Show| {
        show.functions.iter().find(|(_, it)| it.name == "Coloured").map(|(id, _)| *id)
    };
    user.until(|now| named(&now.show).is_some());
    let id = named(&user.now().show).unwrap();
    let locks = [Scope::Item(Part::Function(id))].into();
    user.edit(vec![Command::SetLocks(locks)]);
    agent.catch_up();
    let blue = json!([{ "change": "Colour 1", "to": { "colour": "#0000ff" } }]);
    let refused = agent.fail("edit", edit(blue));
    assert!(refused.contains("lock"), "{refused}");
}
