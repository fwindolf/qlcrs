//! What users ask agents for, from the start to the end.

mod common;

use common::*;
use qlcrs_api::{AgentMode, Request, WaitingChange};
use qlcrs_core::*;
use qlcrs_qlc::{Library, read_look, read_profile};
use serde_json::{Value, json};

const WARM: FunctionId = FunctionId(3);
const PALETTES: FunctionId = FunctionId(23);
const FRAME: WidgetId = WidgetId(0);

fn par(name: &str, address: Option<u32>) -> Value {
    let mut fields = json!({
        "kind": "fixture", "name": name, "type": "Acme/PAR 4", "mode": "4 channels", "universe": 1,
    });
    if let Some(address) = address {
        fields["address"] = address.into();
    }
    json!({ "add": fields })
}

#[test]
fn new_fixtures_with_scenes_and_buttons_come_at_once() {
    let (mut user, mut agent) = start("fixtures");
    let channel = |name: &str| json!({ "name": name, "group": "Intensity", "colour": name });
    let mut operations = vec![json!({ "add": {
        "kind": "fixture_type", "manufacturer": "Acme", "model": "PAR 4", "type": "Color Changer",
        "channels": [channel("Red"), channel("Green"), channel("Blue"), channel("White")],
        "modes": [{ "name": "4 channels", "channels": ["Red", "Green", "Blue", "White"] }],
    }})];
    // Another fixture is at 101.
    operations.push(par("PAR 1", Some(100)));
    operations.extend(["PAR 2", "PAR 3", "PAR 4"].map(|name| par(name, None)));
    let lit = |channel: &str| {
        let pars = ["PAR 1", "PAR 2", "PAR 3", "PAR 4"];
        serde_json::Map::from_iter(pars.map(|par| (par.to_owned(), json!({ channel: "100%" }))))
    };
    for (at, channel) in (0..).zip(["Red", "White"]) {
        let scene = format!("PARs {channel}");
        operations
            .push(json!({ "add": { "kind": "scene", "name": scene, "values": lit(channel) }}));
        operations.push(json!({ "add": {
            "kind": "button", "caption": channel, "frame": "Songs", "x": 10 + 60 * at, "y": 150,
            "function": scene,
        }}));
    }
    let edit =
        |operations: &[Value]| json!({ "new_task": "Four new PARs", "operations": operations });

    let refused = agent.fail("edit", edit(&operations));
    assert!(refused.contains("fixture:2 (Laser)"), "{refused}");
    let free = refused.split("fit from address ").nth(1).unwrap().split(' ').next().unwrap();
    operations[1] = par("PAR 1", Some(free.parse().unwrap()));
    let answer = agent.call("edit", edit(&operations));
    assert_eq!((&answer["applied"], &answer["waiting"]), (&json!(9), &json!(0)), "{answer}");

    user.until(|now| now.show.fixtures.len() == 7);
    let show = &user.now().show;
    let red = show.functions.values().find(|function| function.name == "PARs Red").unwrap();
    assert_eq!(red.folder, "Agent/Four new PARs");
    assert_eq!(red.scene().unwrap().values.len(), 4);
    let new = answer["new"].as_array().unwrap();
    assert_eq!(new.len(), 9);
    let button = new.iter().find(|item| item.as_str().unwrap().contains("(White)")).unwrap();
    let got = agent.call("get", json!({ "items": [button] }));
    assert!(got["items"][0]["fields"]["function"].as_str().unwrap().contains("(PARs White)"));
}

#[test]
fn the_user_rejects_one_scene_and_gets_a_new_version() {
    let (mut user, mut agent) = start("scenes");
    let warmer = |name: &str, level: &str| {
        let values = json!({ "fixture:0": { "Dimmer 4": level } });
        json!({ "change": name, "to": { "values": values } })
    };
    let both = [warmer("function:3", "60%"), warmer("Palettes", "60%")];
    let answer = agent.call("edit", json!({ "new_task": "Warmer scenes", "operations": both }));
    assert_eq!((&answer["applied"], &answer["waiting"]), (&json!(0), &json!(2)), "{answer}");
    assert_eq!(answer["reasons"][0]["why"], "the user has made it");

    let wait = agent.send_call("changes", json!({ "wait": 600 }));
    // Meanwhile it can look at something else.
    let found = agent.call("find", json!({ "text": "warm", "kind": "scene" }));
    assert_eq!(found["total"], 1);
    user.decide(&["Warm"]);
    let (mut decided, mut answer) = (Vec::new(), agent.read());
    assert_eq!(answer["id"], wait);
    loop {
        let (content, _) = Agent::result(&answer);
        decided.extend(content["decisions"].as_array().cloned().unwrap_or_default());
        if decided.len() == 2 {
            break;
        }
        agent.send_call("changes", json!({ "wait": 600 }));
        answer = agent.read();
    }
    assert_eq!(decided[0]["decision"], "accepted");
    assert_eq!(decided[0]["items"], json!(["function:3 (Warm)"]));
    assert_eq!(decided[1]["decision"], "rejected");

    let task = decided[1]["task"].clone();
    let again = json!({ "task": task, "operations": [warmer("Palettes", "40%")] });
    assert_eq!(agent.call("edit", again)["waiting"], 1);
    user.until(|now| !now.agents.waiting.is_empty());
    user.decide(&["Palettes"]);
    let values = &user.now().show.functions[&PALETTES].scene().unwrap().values;
    assert!(values.values().any(|channels| channels.values().any(|level| *level == 102)));
}

#[test]
fn unused_functions_go_in_one_deletion() {
    let (mut user, mut agent) = start("unused");
    user.ask(Request::SetAgentMode(AgentMode::HandsOff)).unwrap();
    let unused = agent.call("check_show", json!({}))["unused_functions"].clone();
    let unused = unused.as_array().unwrap();
    assert!(!unused.is_empty());
    let operations: Vec<_> = unused.iter().map(|item| json!({ "delete": item })).collect();
    let before = user.now().show.functions.len();
    let tidy = json!({ "new_task": "Tidy up", "operations": operations });
    let answer = agent.call("edit", tidy);
    assert_eq!(answer["applied"], unused.len(), "{answer}");
    user.until(|now| now.show.functions.len() == before - unused.len());
    assert_eq!(agent.call("check_show", json!({}))["unused_functions"], json!([]));

    agent.call("changes", json!({ "undo": answer["task"] }));
    user.until(|now| now.show.functions.len() == before);
}

#[test]
fn everything_waits_as_soon_as_the_show_is_operated() {
    let (mut user, mut agent) = start("operated");
    let add = |name: &str| json!([{ "add": { "kind": "scene", "name": name } }]);
    let first = agent.call("edit", json!({ "new_task": "Scenes", "operations": add("First") }));
    assert_eq!(first["applied"], 1);
    user.ask(Request::Act(LiveAction::Operate(true))).unwrap();
    let second = json!({ "task": first["task"], "operations": add("Second") });
    let second = agent.call("edit", second);
    assert_eq!(second["waiting"], 1);
    assert_eq!(second["reasons"][0]["why"], "the show is operated");
    let has = |user: &User, name: &str| {
        user.now().show.functions.values().any(|function| function.name == name)
    };
    user.waiting();
    assert!(has(&user, "First") && !has(&user, "Second"));
    // The agent can build on what waits.
    let third = json!({ "task": first["task"], "operations": [
        { "add": { "kind": "collection", "name": "Both", "functions": ["First", "Second"] } },
    ]});
    assert_eq!(agent.call("edit", third)["waiting"], 1);
}

#[test]
fn a_change_can_be_withdrawn() {
    let (mut user, mut agent) = start("withdrawn");
    let edit = json!({
        "new_task": "Better name",
        "operations": [{ "change": "Warm", "to": { "name": "Cosy" } }],
    });
    // The button and the slider have the same name.
    assert!(agent.fail("edit", edit.clone()).contains("function:3 (Warm)"));
    let mut edit = edit;
    edit["operations"][0]["change"] = "function:3".into();
    let waiting = agent.call("edit", edit);
    user.waiting();
    let left = agent.call("changes", json!({ "withdraw": waiting["change"] }));
    assert_eq!(left["tasks"][0]["waiting"], json!([]));
    user.until(|now| now.agents.waiting.is_empty());
    assert_eq!(user.now().show.functions[&WARM].name, "Warm");
}

#[test]
fn a_user_who_was_faster_is_not_overwritten() {
    let (mut user, mut agent) = start("faster");
    agent.call("get", json!({ "items": ["function:3"] }));
    let mut scene = user.now().show.functions[&WARM].clone();
    scene.name = "Mine".into();
    user.edit(vec![Command::PutFunction(WARM, scene)]);
    let edit = json!({
        "new_task": "Better name",
        "operations": [{ "change": "function:3", "to": { "name": "Cosy" } }],
    });
    let answer = agent.call("edit", edit.clone());
    assert_eq!(answer["now"]["name"], "Mine", "{answer}");
    // Now it has seen it.
    assert_eq!(agent.call("edit", edit)["waiting"], 1);
}

#[test]
fn two_rows_of_pads_are_swapped_in_one_step() {
    let (mut user, mut agent) = start("rows");
    let pad = |row: u32, column: u32| {
        let mut lights = Feedback::default();
        lights.off.value = if row == 0 { 3 } else { 45 };
        let control = Control { universe: 0, channel: 300 + 8 * row + column, feedback: lights };
        let function = Some(if row == 0 { WARM } else { PALETTES });
        let button = Button {
            action: ButtonAction::Toggle { function, level: None },
            trigger: Trigger { control: Some(control), ..Trigger::default() },
            icon: None,
        };
        let widget = Widget {
            parent: Some(FRAME),
            page: 0,
            layer: 0,
            caption: format!("{} {column}", ["Outer", "Inner"][row as usize]),
            area: Area { x: column as i32 * 50, y: row as i32 * 50, width: 50, height: 50 },
            style: Style::default(),
            kind: WidgetKind::Button(button),
        };
        Command::PutWidget(WidgetId(900 + 8 * row + column), widget)
    };
    let pads = (0..2).flat_map(|row| (0..8).map(move |column| (row, column)));
    user.edit(pads.map(|(row, column)| pad(row, column)).collect());
    agent.catch_up();
    let before = user.now().show.clone();

    let row = |agent: &mut Agent, text: &str| {
        let found = agent.call("find", json!({ "kind": "button", "text": text }));
        let mut found = found["found"].as_array().unwrap().clone();
        found.sort_by_key(|line| line["x"].as_i64());
        let items: Vec<_> = found.iter().map(|line| &line["item"]).collect();
        agent.call("get", json!({ "items": items }))["items"].as_array().unwrap().clone()
    };
    let (outer, inner) = (row(&mut agent, "Outer"), row(&mut agent, "Inner"));
    assert_eq!((outer.len(), inner.len()), (8, 8));
    let give = |to: &Value, from: &Value| {
        let keys = ["caption", "function", "lights"];
        let fields = keys.map(|key| (key.to_owned(), from["fields"][key].clone()));
        json!({ "change": to["item"], "to": serde_json::Map::from_iter(fields) })
    };
    let swap = outer.iter().zip(&inner).flat_map(|(a, b)| [give(a, b), give(b, a)]);
    let swap: Vec<_> = swap.collect();
    // The agent can look at several variants before the user sees one.
    let mut edit = json!({ "new_task": "Swap the rows", "dry_run": true, "operations": swap });
    agent.call("edit", edit.clone());
    assert!(user.now().agents.waiting.is_empty());
    edit["dry_run"] = false.into();
    assert_eq!(agent.call("edit", edit)["waiting"], 16);

    user.waiting();
    let WaitingChange { id, parts, .. } = user.now().agents.waiting[0].clone();
    user.ask(Request::AcceptChange { change: id, parts, always: false }).unwrap();
    for column in 0..8 {
        let look = |show: &Show, row: u32| {
            let widget = &show.console[&WidgetId(900 + 8 * row + column)];
            let light = widget.pad().unwrap().off.value;
            (widget.caption.clone(), widget.function(), light)
        };
        let now = &user.now().show;
        assert_eq!((look(now, 0), look(now, 1)), (look(&before, 1), look(&before, 0)));
    }
    let task = *user.now().agents.tasks.keys().next().unwrap();
    user.ask(Request::UndoTask(task)).unwrap();
    assert_eq!(user.now().show, before);
}

#[test]
fn lamps_are_swapped_by_what_they_mean() {
    let (mut user, mut agent) = start("swap");
    // Two lamps of their own, so that nothing else in the show is for them.
    let lamp = user.now().show.fixtures[&FixtureId(0)].clone();
    let (outer, inner) = (FixtureId(900), FixtureId(901));
    let mut setup = Vec::new();
    for (id, name) in [(outer, "Outer"), (inner, "Inner")] {
        let (universe, address) = (20 + id.0 as u16 - 900, 0);
        setup.push(Command::PutFixture(
            id,
            Fixture { name: name.into(), universe, address, ..lamp.clone() },
        ));
    }
    let warm = user.now().show.functions[&WARM].clone();
    let button = |lamp: u32, row: u32| {
        let id = 900 + 10 * lamp + row;
        let values = [(FixtureId(900 + lamp), [(0, 255)].into())].into();
        let scene = Scene { values, ..Scene::default() };
        let name = format!("{} {row}", ["Outer", "Inner"][lamp as usize]);
        let scene =
            Function { name: name.clone(), kind: FunctionKind::Scene(scene), ..warm.clone() };
        let button = Button {
            action: ButtonAction::Toggle { function: Some(FunctionId(id)), level: None },
            trigger: Trigger::default(),
            icon: None,
        };
        let widget = Widget {
            parent: Some(FRAME),
            page: 0,
            layer: 0,
            caption: name,
            area: Area { x: 2000 + lamp as i32 * 100, y: row as i32 * 50, width: 50, height: 50 },
            style: Style::default(),
            kind: WidgetKind::Button(button),
        };
        [Command::PutFunction(FunctionId(id), scene), Command::PutWidget(WidgetId(id), widget)]
    };
    setup.extend(
        [(0, 0), (0, 1), (1, 0), (1, 1), (1, 2)].into_iter().flat_map(|(a, b)| button(a, b)),
    );
    user.edit(setup);

    let got = agent.call("get", json!({ "items": ["widget:900"] }))["items"][0].clone();
    assert_eq!(got["does"]["lamps"], json!(["fixture:900 (Outer)"]), "{got}");
    let like = agent.call("find", json!({ "like": "widget:900" }))["found"].clone();
    let like: Vec<_> = like.as_array().unwrap().iter().collect();
    let other = like.iter().find(|line| line["item"] == "widget:901 (Outer 1)").unwrap();
    assert!(texts(&other["same"]).contains(&"lamps"), "{other}");

    // A lamp by its name, and a widget that is for the other one.
    let edit = json!({ "new_task": "Swap", "operations": [{ "swap_lamps": ["fixture:900", "widget:911"] }] });
    let answer = agent.call("edit", edit);
    assert_eq!(
        texts(&answer["notes"]),
        ["widget:912 (Inner 2) has no partner and stays as it is."]
    );
    let waiting = user.waiting();
    assert_eq!(waiting.parts.len(), 4);
    user.ask(Request::AcceptChange { change: waiting.id, parts: waiting.parts, always: false })
        .unwrap();
    let show = &user.now().show;
    let captions = [900, 901, 910, 911, 912].map(|id| &*show.console[&WidgetId(id)].caption);
    assert_eq!(captions, ["Inner 0", "Inner 1", "Outer 0", "Outer 1", "Inner 2"]);

    for (both, hint) in [
        (["fixture:900", "widget:910"], "cannot change places with itself"),
        (["fixture:900", "widget:0"], "has no lamps"),
    ] {
        let edit = json!({ "new_task": "Swap", "operations": [{ "swap_lamps": both }] });
        let refused = agent.fail("edit", edit);
        assert!(refused.contains(hint), "{refused}");
    }

    // By their places, whatever they are for.
    let rows = json!([["widget:900", "widget:901"], ["widget:910", "widget:911", "widget:912"]]);
    let edit = json!({ "new_task": "Rows", "operations": [{ "swap_places": rows }] });
    let answer = agent.call("edit", edit);
    assert_eq!(
        texts(&answer["notes"]),
        ["widget:912 (Inner 2) has no partner and stays as it is."]
    );
    assert_eq!(user.waiting().parts.len(), 4);
    // The second one is the frame around the first one.
    let both = json!([["widget:900"], ["widget:0"]]);
    let edit = json!({ "new_task": "Rows", "operations": [{ "swap_places": both }] });
    let refused = agent.fail("edit", edit);
    assert!(refused.contains("in both blocks"), "{refused}");
}

#[test]
fn a_new_lamp_does_what_its_neighbour_does() {
    let (mut user, mut agent) = start("like-the-other");
    let old = agent.call("get", json!({ "items": ["fixture:0"] }))["items"][0].clone();
    let users = agent.call("find", json!({ "uses": "fixture:0", "kind": "scene" }));
    let scenes: Vec<_> = users["found"].as_array().unwrap().iter().map(|it| &it["item"]).collect();
    assert!(scenes.len() > 1);
    let mut operations = vec![json!({ "add": {
        "kind": "fixture", "name": "Lamp 2",
        "type": old["fields"]["type"], "mode": old["fields"]["mode"],
    }})];
    let scenes = agent.call("get", json!({ "items": scenes }))["items"].clone();
    for scene in scenes.as_array().unwrap() {
        // Others light it with palettes.
        let Some(values) = scene["fields"]["values"].get(old["item"].as_str().unwrap()) else {
            continue;
        };
        let change = json!({ "values": { "Lamp 2": values } });
        operations.push(json!({ "change": scene["item"], "to": change }));
    }
    let count = operations.len();
    let edit = json!({ "new_task": "A second lamp", "operations": operations });
    assert_eq!(agent.call("edit", edit)["waiting"], count);
    user.waiting();
    let WaitingChange { id, parts, .. } = user.now().agents.waiting[0].clone();
    user.ask(Request::AcceptChange { change: id, parts, always: false }).unwrap();
    let show = &user.now().show;
    let (new, _) = show.fixtures.iter().find(|(_, lamp)| lamp.name == "Lamp 2").unwrap();
    for scene in show.functions.values().filter_map(Function::scene) {
        assert_eq!(scene.values.get(new), scene.values.get(&FixtureId(0)));
    }
}

#[test]
fn a_script_names_what_it_starts_and_tells_each_mistake() {
    let (_user, mut agent) = start("script");
    let operations = json!([
        { "add": { "kind": "scene", "name": "Intro" } },
        { "add": {
            "kind": "script", "name": "Evening",
            "text": "startfunction:{new:Intro}\nwait:1s\nsetfixture:0 ch:0 val:255 // on",
        } },
    ]);
    let answer = agent.call("edit", json!({ "new_task": "Script", "operations": operations }));
    let script = answer["new"][1].clone();
    let intro = answer["new"][0].as_str().unwrap().to_owned();
    let number = intro.strip_prefix("function:").and_then(|it| it.split(' ').next()).unwrap();
    let got = agent.call("get", json!({ "items": [script] }))["items"][0].clone();
    let text = format!("startfunction:{number}\nwait:1s\nsetfixture:0 ch:0 val:255 // on");
    assert_eq!(got["fields"]["text"], text);
    assert!(texts(&got["info"]["names"]).contains(&&*intro), "{got}");
    assert_eq!(got["info"]["mistakes"], json!([]));

    let wrong = "wait:1s\nstartfuncton:5\nstartfunction:99999\nsetfixture:0 ch:900 val:3\njump:nowhere\n\
                 startfunction:{Nobody}\nEngine.startFunction(3);";
    let edit = json!({ "task": answer["task"], "operations": [{ "change": script, "to": { "text": wrong } }] });
    let refused = agent.fail("edit", edit);
    for (line, hint) in [
        (2, "no command"),
        (3, "There is no function 99999"),
        (4, "has no channel 900"),
        (5, "no such label"),
        (6, "Nobody"),
        (7, "not in JavaScript"),
    ] {
        let found = refused.lines().find(|it| it.contains(&format!("Line {line},")));
        assert!(found.is_some_and(|it| it.contains(hint)), "{line}: {refused}");
    }
    assert!(!refused.contains("Line 1,"), "{refused}");

    // QLC+ takes the old line ends, too.
    let old = "wait:1s\rstartfunction:99999\rwait:2s";
    let edit = json!({ "task": answer["task"], "operations": [{ "change": script, "to": { "text": old } }] });
    let refused = agent.fail("edit", edit);
    assert!(refused.contains("Line 2,") && !refused.contains("Line 3,"), "{refused}");
}

#[test]
fn old_mistakes_in_a_script_do_not_stop_an_edit() {
    let (mut user, mut agent) = start("old-script");
    let warm = user.now().show.functions[&WARM].clone();
    let old = FunctionKind::Script(Script::new("dance:1\nwait:1s"));
    let id = FunctionId(900);
    user.edit(vec![Command::PutFunction(id, Function { name: "Old".into(), kind: old, ..warm })]);
    let problems = agent.call("check_show", json!({}))["functions_with_problems"].clone();
    assert!(problems.to_string().contains("Line 1, `dance:1`"), "{problems}");
    let operations = json!([{ "change": "function:900", "to": { "text": "dance:1\nwait:2s" } }]);
    agent.call("edit", json!({ "new_task": "Longer", "operations": operations }));
    assert_eq!(user.waiting().parts, [Part::Function(id)].into());
}

#[test]
fn many_buttons_get_the_same_in_one_step() {
    let (mut user, mut agent) = start("same");
    let button = |caption: &str| {
        json!({ "add": {
            "kind": "button", "caption": caption, "frame": "Songs", "x": 10, "y": 150,
            "function": "Warm",
        }})
    };
    agent.call(
        "edit",
        json!({ "new_task": "Buttons", "operations": [button("Left"), button("Right")] }),
    );
    let same = |names: Value| {
        json!({
            "new_task": "Blue",
            "operations": [{ "change": names, "to": { "background": "#0000ff" } }],
        })
    };
    // One that does not exist stops all.
    let refused = agent.fail("edit", same(json!(["Left", "Nowhere"])));
    assert!(refused.contains("Nowhere"), "{refused}");
    let answer = agent.call("edit", same(json!(["Left", "Right"])));
    assert_eq!(answer["applied"], 1, "{answer}");
    let blue = |widget: &Widget| {
        ["Left", "Right"].contains(&widget.caption.as_str())
            && widget.style.background.is_some_and(|colour| colour & 0xff_ffff == 0xff)
    };
    user.until(|now| now.show.console.values().filter(|widget| blue(widget)).count() == 2);
}

#[test]
fn a_new_lamp_joins_its_neighbours_and_asks_where_they_differ() {
    let (mut user, mut agent) = start("join");
    let old = agent.call("get", json!({ "items": ["fixture:0"] }))["items"][0]["fields"].clone();
    let lamp = |name: &str| {
        json!({ "add": {
            "kind": "fixture", "name": name, "type": old["type"], "mode": old["mode"],
        }})
    };
    let scene = |name: &str, one: u8, two: u8| {
        json!({ "add": {
            "kind": "scene", "name": name,
            "values": { "Lamp 1": { "1": one }, "Lamp 2": { "1": two } },
        }})
    };
    let operations = [
        lamp("Lamp 1"),
        lamp("Lamp 2"),
        scene("Alike", 9, 9),
        scene("Apart", 1, 2),
        lamp("Lamp 3"),
    ];
    let edit = json!({ "new_task": "A third lamp", "operations": operations });
    let task = agent.call("edit", edit)["task"].clone();
    let mut join =
        |step: Value| agent.call("edit", json!({ "task": task, "operations": [{ "join": step }] }));
    let answer = join(json!({ "lamp": "Lamp 3", "like": ["Lamp 1", "Lamp 2"] }));
    let notes = answer["notes"].to_string();
    assert!(notes.contains("Question 1") && notes.contains("Apart"), "{answer}");
    assert!(!notes.contains("Alike"), "{answer}");
    let follow = json!({ "1": "Lamp 2" });
    let answer = join(json!({ "lamp": "Lamp 3", "like": ["Lamp 1", "Lamp 2"], "follow": follow }));
    assert_eq!(answer["notes"], json!([]), "{answer}");
    user.until(|now| {
        let id = |name: &str| now.show.fixtures.iter().find(|(_, it)| it.name == name);
        let Some((new, _)) = id("Lamp 3") else { return false };
        let value = |name: &str| {
            let scene = now.show.functions.values().find(|it| it.name == name)?.scene()?;
            scene.values.get(new)?.values().next().copied()
        };
        (value("Alike"), value("Apart")) == (Some(9), Some(2))
    });
}

#[test]
fn effects_for_lamps_come_as_one_change() {
    let (mut user, mut agent) = start("effects");
    let before = user.now().show.functions.len();
    let wanted = json!({
        "new_task": "Effects for the first lamp",
        "folder": "New/Effects",
        "groups": { "First": ["fixture:0"] },
        "colours": [{ "name": "Warm", "colour": "#ff8800" }],
    });
    let mut dry = wanted.clone();
    dry["dry_run"] = true.into();
    let tried = agent.call("build_effects", dry);
    assert!(!tried["would_change"].as_array().unwrap().is_empty(), "{tried}");
    assert_eq!(user.now().show.functions.len(), before);

    let answer = agent.call("build_effects", wanted.clone());
    assert!(answer["applied"].as_u64().is_some_and(|count| count > 1), "{answer}");
    assert!(!texts(&answer["new"]).is_empty(), "{answer}");
    user.until(|now| now.show.functions.len() > before);
    let after = user.now().show.clone();
    assert!(after.functions.values().any(|it| it.folder.starts_with("New/Effects/First")));
    // All of it goes together.
    user.ask(Request::UndoTask(answer["task"].as_u64().unwrap())).unwrap();
    user.until(|now| now.show.functions.len() == before);

    let mut wrong = wanted;
    wrong["groups"] = json!({ "First": ["Nowhere"] });
    assert!(agent.fail("build_effects", wrong).contains("Nowhere"));
}

/// A fixture type for the library.
fn bar() -> FixtureDef {
    FixtureDef {
        manufacturer: "Maker".into(),
        model: "Bar".into(),
        kind: "Dimmer".into(),
        channels: vec![ChannelDef { name: "Dimmer".into(), ..ChannelDef::default() }],
        modes: vec![FixtureMode { name: "One".into(), channels: vec![0], ..Default::default() }],
        ..FixtureDef::default()
    }
}

#[test]
fn a_lamp_is_put_on_the_stage_and_moved() {
    let mut library = Library::default();
    library.add(bar());
    let (mut user, mut agent) = start_with("places", library);
    let place =
        json!({ "from_left": 1.5, "from_back": 2.0, "height": 3.25, "tilted": 30, "rolled": 10 });
    let lamp = json!({ "add": {
        "kind": "fixture", "name": "Hanging", "type": "Maker/Bar", "mode": "One", "place": place,
    }});
    let answer = agent.call("edit", json!({ "new_task": "Hang it", "operations": [lamp] }));
    assert_eq!(answer["waiting"], 0, "{answer}");
    let read = |agent: &mut Agent| {
        let got = agent.call("get", json!({ "items": ["Hanging"] }));
        got["items"][0]["fields"]["place"].clone()
    };
    let got = read(&mut agent);
    for field in ["from_left", "from_back", "height", "tilted", "rolled"] {
        assert_eq!(got[field].as_f64(), place[field].as_f64(), "{got}");
    }
    // What is not named stays.
    let step = |place: Value| json!([{ "change": "Hanging", "to": { "place": place } }]);
    let higher = json!({ "task": answer["task"], "operations": step(json!({ "height": 4 })) });
    agent.call("edit", higher);
    let got = read(&mut agent);
    assert_eq!((got["height"].as_f64(), got["from_left"].as_f64()), (Some(4.0), Some(1.5)));

    // To give a place to a lamp of the user does not change the lamp, but the user decides.
    let old = json!({ "change": "Dimmers", "to": { "place": { "from_left": 1, "from_back": 1 } } });
    let tried = json!({ "task": answer["task"], "dry_run": true, "operations": [old] });
    let tried = agent.call("edit", tried);
    assert_eq!(texts(&tried["would_change"]), ["the place of fixture 1"]);
    assert_eq!(tried["would_wait"].as_array().map(Vec::len), Some(1), "{tried}");

    // What the user has locked stays where it is.
    user.until(|now| now.show.places.values().flatten().any(|it| it.position[2] == 4000.0));
    let show = user.now().show.clone();
    let (&id, _) = show.fixtures.iter().find(|(_, it)| it.name == "Hanging").unwrap();
    let mut places = show.places[&id].clone();
    places[0].is_locked = true;
    user.edit(vec![Command::PutPlaces(id, places)]);
    agent.catch_up();
    let away = json!({ "new_task": "Take it down", "operations": step(json!("")) });
    let error = agent.fail("edit", away);
    assert!(error.contains("locked"), "{error}");
}

#[test]
fn what_is_read_of_a_place_can_be_sent_back() {
    let (mut user, mut agent) = start("places_back");
    let show = user.now().show.clone();
    let (&id, _) = show.fixtures.iter().find(|(_, it)| it.name == "Dimmers").unwrap();
    let place = Place {
        position: [1234.5678, 2000.0, 0.0],
        rotation: [33.333_332, 0.0, 0.0],
        ..Place::default()
    };
    let put = |is_locked| vec![Command::PutPlaces(id, vec![Place { is_locked, ..place.clone() }])];
    user.edit(put(true));
    agent.catch_up();
    let got = agent.call("get", json!({ "items": ["Dimmers"] }));
    let back = &got["items"][0]["fields"]["place"];
    assert!(back.get("height").is_none(), "{back}");
    let edit = |to: Value| json!({ "new_task": "Move it", "operations": [{ "change": "Dimmers", "to": to }] });
    agent.call("edit", edit(json!({ "name": "Front", "place": back })));
    let reject = |user: &mut User| {
        let WaitingChange { id, parts, commands, .. } = user.waiting();
        user.ask(Request::RejectChange { change: id, parts }).unwrap();
        user.until(|now| now.agents.waiting.is_empty());
        commands
    };
    assert!(matches!(&reject(&mut user)[..], [Command::PutFixture(..)]));
    agent.catch_up();
    let error = agent.fail("edit", edit(json!({ "place": { "height": 2 } })));
    assert!(error.contains("locked"), "{error}");

    // The stage shows a lamp of unknown height at its top, here 3 m. To say so is a change.
    user.edit(put(false));
    agent.catch_up();
    for (fields, height) in [(json!({ "from_left": 2 }), 0.0), (json!({ "height": 3 }), 3000.0)] {
        agent.call("edit", edit(json!({ "place": fields })));
        let commands = reject(&mut user);
        agent.catch_up();
        let [Command::PutPlaces(_, places)] = &commands[..] else { panic!("{commands:?}") };
        assert_eq!(places[0].position[2], height);
    }
}

#[test]
fn a_fixture_gets_another_type_and_a_place_at_once() {
    let mut other = bar();
    other.model = "Other".into();
    let mut library = Library::default();
    library.add(bar());
    library.add(other);
    let (mut user, mut agent) = start_with("types", library);
    let add = json!({ "kind": "fixture", "name": "Bar 1", "type": "Maker/Bar", "mode": "One" });
    agent.call("edit", json!({ "new_task": "A bar", "operations": [{ "add": add }] }));
    let place = json!({ "from_left": 1, "from_back": 1 });
    for (wanted, place) in [("Maker/Other", None), ("Maker/Bar", Some(place))] {
        let mut to = json!({ "type": wanted });
        if let Some(place) = place {
            to["place"] = place;
        }
        let step = json!({ "change": "Bar 1", "to": to });
        agent.call("edit", json!({ "new_task": wanted, "operations": [step] }));
        user.until(|now| {
            now.show.fixtures.values().any(|it| it.name == "Bar 1" && it.def.0 == wanted)
        });
    }
}

#[test]
fn a_new_type_brings_its_look_along() {
    let (mut library, lamp) = (Library::default(), bar());
    let key = DefKey::of(&lamp);
    library.add(lamp);
    let look = r#"{ "maker": "Maker", "model": "Bar", "case": [{ "box": [400, 300, 90] }] }"#;
    library.add_look(read_look(look).unwrap());
    let (mut user, mut agent) = start_with("looks", library);
    let add = json!({ "kind": "fixture", "name": "Bar 1", "type": "Maker/Bar", "mode": "One" });
    agent.call("edit", json!({ "new_task": "A bar", "operations": [{ "add": add }] }));
    user.until(|now| now.show.looks.contains_key(&key));
}

#[test]
fn a_drawing_with_mistakes_is_refused_with_all_of_them() {
    let (mut user, mut agent) = start("drawing");
    let profile = r#"<InputProfile><Manufacturer>Maker</Manufacturer><Model>Two</Model>
        <Channel Number="0"><Name>Pad</Name><Type>Button</Type></Channel>
        <Channel Number="1"><Name>Fader</Name><Type>Slider</Type></Channel></InputProfile>"#;
    user.edit(vec![Command::PutProfile(read_profile(profile).unwrap().into())]);
    agent.catch_up();
    let pad = json!({ "first": 0, "at": [10, 10], "shape": "round", "size": [8, 8] });
    let fader = json!({ "first": 1, "at": [40, 20], "shape": "fader", "size": [8, 30] });
    let wrong = json!({ "first": 7, "at": [30, 30], "shape": "round", "size": [8, 8] });
    let add = |controls: Value| {
        let drawing = json!({
            "kind": "controller", "profile": "Maker Two", "size": [60, 40], "controls": controls,
        });
        json!({ "new_task": "Draw it", "operations": [{ "add": drawing }] })
    };
    let error = agent.fail("edit", add(json!([pad, wrong])));
    for mistake in ["Channel 7 is not in", "Channel 1 has no place"] {
        assert!(error.contains(mistake), "{error}");
    }
    // Controllers wait for the user.
    let answer = agent.call("edit", add(json!([pad, fader])));
    assert_eq!(answer["waiting"], 1, "{answer}");
    let change = user.waiting();
    let parts = change.parts;
    user.ask(Request::AcceptChange { change: change.id, parts, always: false }).unwrap();
    user.until(|now| now.show.layouts.contains_key("Maker Two"));
    agent.catch_up();
    let wider = json!([{ "change": "controller:Maker Two", "to": { "size": [70, 40] } }]);
    agent.call("edit", json!({ "task": answer["task"], "operations": wider }));
    let commands = user.waiting().commands;
    let Some(Command::PutLayout(layout)) = commands.first() else { panic!("{commands:?}") };
    assert_eq!((layout.size, layout.controls.len()), ([70.0, 40.0], 2));
}
