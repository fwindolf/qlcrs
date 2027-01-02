mod common;

use std::process::{Child, Command as Program, Stdio};

use common::*;
use serde_json::{Value, json};

const VERSION: &str = "io.modelcontextprotocol/protocolVersion";

#[test]
fn clients_of_all_versions_get_the_tools() {
    let mut agent = Agent::start(&socket("versions"));
    let found = agent.request("server/discover", json!({ "_meta": { VERSION: "2026-07-28" } }));
    assert_eq!(found["result"]["supportedVersions"], json!(["2026-07-28"]));
    assert_eq!(found["result"]["resultType"], "complete");
    let unknown = agent.request("tools/list", json!({ "_meta": { VERSION: "2030-01-01" } }));
    assert_eq!(unknown["error"]["code"], -32022);
    assert_eq!(unknown["error"]["data"]["supported"], json!(["2026-07-28"]));

    for (wanted, given) in [("2025-06-18", "2025-06-18"), ("1999-01-01", "2025-11-25")] {
        let hello = json!({ "protocolVersion": wanted, "capabilities": {}, "clientInfo": {} });
        assert_eq!(agent.request("initialize", hello)["result"]["protocolVersion"], given);
    }
    agent.write(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
    let tools = agent.request("tools/list", json!({}));
    let names = tools["result"]["tools"].as_array().unwrap().iter().map(|tool| &tool["name"]);
    let expected = [
        "show_overview",
        "find",
        "get",
        "check_show",
        "read_output",
        "look_at_scan",
        "locate",
        "measure_surface",
        "describe",
        "edit",
        "build_effects",
        "changes",
    ];
    assert_eq!(names.collect::<Vec<_>>(), expected);
    assert!(agent.leave());
}

#[test]
fn what_is_no_request_does_not_end_the_program() {
    let mut agent = Agent::start(&socket("mistakes"));
    agent.write("{");
    assert_eq!(agent.read()["error"]["code"], -32700);
    agent.write("[]");
    assert_eq!(agent.read()["error"]["code"], -32600);
    assert_eq!(agent.request("prompts/list", json!({}))["error"]["code"], -32601);
    let unknown = agent.request("tools/call", json!({ "name": "explode" }));
    assert_eq!(unknown["error"]["code"], -32602);
    assert_eq!(agent.request("ping", json!({}))["result"]["resultType"], "complete");
}

const ENGINE: &str = "QLCRS_TEST_ENGINE";

/// An engine that can go away, which takes a process of its own.
fn engine_process(socket: &str) -> Child {
    let mut program = Program::new(std::env::current_exe().unwrap());
    let args = ["--exact", "an_engine_of_its_own", "--ignored"];
    program.args(args).env(ENGINE, socket).stdout(Stdio::null()).spawn().unwrap()
}

#[test]
#[ignore = "another test starts it"]
fn an_engine_of_its_own() {
    // Somebody runs all ignored tests otherwise.
    if let Ok(socket) = std::env::var(ENGINE) {
        run_engine(&socket);
    }
}

#[test]
fn the_engine_can_come_late_and_go_away() {
    let socket = socket("late");
    let mut agent = Agent::start(&socket);
    let is_gone = |agent: &mut Agent| {
        agent.send_call("show_overview", json!({}));
        let (content, is_error) = Agent::result(&agent.read());
        is_error && content["error"].as_str().unwrap().contains("QLCrs is not running")
    };
    assert!(is_gone(&mut agent));
    agent.call("describe", json!({ "kind": "scene" }));

    let mut engine = engine_process(&socket);
    while is_gone(&mut agent) {
        assert!(engine.try_wait().unwrap().is_none(), "the engine ended");
    }
    engine.kill().unwrap();
    engine.wait().unwrap();
    while !is_gone(&mut agent) {}

    let mut engine = engine_process(&socket);
    let news = loop {
        agent.send_call("show_overview", json!({}));
        if let (content, false) = Agent::result(&agent.read()) {
            break content["news"].clone();
        }
        assert!(engine.try_wait().unwrap().is_none(), "the engine ended");
    };
    assert!(news.as_str().unwrap().contains("was lost"), "{news}");
    engine.kill().unwrap();
    engine.wait().unwrap();
}

#[test]
fn a_wait_ends_in_time_or_is_cancelled() {
    let (_user, mut agent) = start("waits");
    let change = json!({ "new_task": "Name", "operations": [
        { "change": "function:3", "to": { "name": "Cosy" } },
    ]});
    agent.call("edit", change);
    let now = agent.call("changes", json!({ "wait": 0 }));
    assert_eq!(now["tasks"][0]["waiting"][0]["items"], json!(["function:3 (Warm)"]));
    assert_eq!(now.get("decisions"), None);

    let wait = agent.send_call("changes", json!({ "wait": 600 }));
    let cancel = json!({
        "jsonrpc": "2.0", "method": "notifications/cancelled", "params": { "requestId": wait },
    });
    agent.write(&cancel.to_string());
    // The next message is the answer to this one.
    let answer: Value = agent.call("changes", json!({ "withdraw": null }));
    assert_eq!(answer["tasks"][0]["name"], "Name");
}
