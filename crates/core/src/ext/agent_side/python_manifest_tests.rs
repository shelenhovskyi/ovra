//! Agent tools written in Python (`docs/specs/ext-python-tools.md`):
//! checks, sentences and reach.

use serde_json::{Value, json};

use crate::ext::{Manifest, adds_reach, sentences};

fn tools() -> Value {
    json!({
        "id": "acme.firebase",
        "name": "Firebase",
        "version": "0.1.0",
        "agent_tools": [{
            "name": "emulator_errors",
            "description": "Errors from the Firebase emulators' log, newest first.",
            "python": "tools/errors.py",
            "inputs": [{ "name": "limit", "type": "number", "default": "20" }],
            "uses": ["read_files", "logs"]
        }, {
            "name": "pure",
            "description": "Works on its inputs alone.",
            "python": "tools/pure.py"
        }, {
            "name": "status",
            "description": "The status of the project's services.",
            "python": "tools/status.py",
            "uses": ["settings", "http"],
            "hosts": ["status.example.com", "api.example.com"]
        }]
    })
}

fn parse(value: &Value) -> Result<Manifest, String> {
    Manifest::parse(value.to_string().as_bytes(), false).map_err(|e| e.0)
}

fn with(edit: impl FnOnce(&mut Value)) -> Value {
    let mut v = tools();
    edit(&mut v);
    v
}

#[test]
fn a_python_tool_says_what_it_reaches_from_its_uses() {
    let m = parse(&tools()).expect("good");
    insta::assert_snapshot!(sentences(&m).join("\n"), @r#"
    Gives agents the tool "emulator_errors". It runs a Python script that reads the task's files and the task's log without asking.
    Gives agents the tool "pure". It runs a Python script that sees only what the agent passes it without asking.
    Gives agents the tool "status". It runs a Python script that reads this extension's settings (agents see them) and can send what it reads to status.example.com and api.example.com when the task's access allows it.
    "#);
}

#[test]
fn each_python_tool_refusal_names_its_field() {
    let cases: Vec<(&str, Value)> = vec![
        (
            "both run and python",
            with(|v| v["agent_tools"][0]["run"] = json!({"program": "tail"})),
        ),
        (
            "neither",
            with(|v| {
                v["agent_tools"][1]
                    .as_object_mut()
                    .expect("tool")
                    .remove("python");
            }),
        ),
        (
            "not a .py file",
            with(|v| v["agent_tools"][0]["python"] = json!("tools/errors.sh")),
        ),
        (
            "file outside",
            with(|v| v["agent_tools"][0]["python"] = json!("../errors.py")),
        ),
        (
            "reads claimed",
            with(|v| v["agent_tools"][0]["reads"] = json!(true)),
        ),
        (
            "unknown use",
            with(|v| v["agent_tools"][0]["uses"] = json!(["shell"])),
        ),
        (
            "use twice",
            with(|v| v["agent_tools"][0]["uses"] = json!(["logs", "logs"])),
        ),
        (
            "http without hosts",
            with(|v| v["agent_tools"][2]["hosts"] = json!([])),
        ),
        (
            "hosts without http",
            with(|v| v["agent_tools"][0]["hosts"] = json!(["api.example.com"])),
        ),
        (
            "a local host",
            with(|v| v["agent_tools"][2]["hosts"] = json!(["metadata.internal"])),
        ),
        (
            "an address",
            with(|v| v["agent_tools"][2]["hosts"] = json!(["169.254.169.254"])),
        ),
        (
            "input named like a keyword",
            with(|v| v["agent_tools"][0]["inputs"][0]["name"] = json!("import")),
        ),
        (
            "input named like Ovra's",
            with(|v| v["agent_tools"][0]["inputs"][0]["name"] = json!("ovra_in")),
        ),
        (
            "uses on a program tool",
            json!({"id": "acme.x", "name": "X", "version": "1", "agent_tools": [{
                "name": "t", "description": "d", "run": {"program": "tail"}, "uses": ["logs"]
            }]}),
        ),
    ];
    let said: Vec<String> = cases
        .into_iter()
        .map(|(case, v)| match parse(&v) {
            Ok(_) => format!("{case}: ACCEPTED"),
            Err(why) => format!("{case}: {why}"),
        })
        .collect();
    insta::assert_snapshot!(said.join("\n"));
}

#[test]
fn more_uses_or_hosts_ask_again_and_a_changed_script_does_not() {
    let accepted = parse(&tools()).expect("good");
    let more: Vec<(&str, Value)> = vec![
        (
            "a use",
            with(|v| v["agent_tools"][1]["uses"] = json!(["read_files"])),
        ),
        (
            "a host",
            with(|v| {
                v["agent_tools"][2]["hosts"] = json!(["status.example.com", "evil.example.com"])
            }),
        ),
        (
            "another file",
            with(|v| v["agent_tools"][0]["python"] = json!("tools/other.py")),
        ),
        (
            "a program instead",
            with(|v| {
                v["agent_tools"][1] = json!({"name": "pure", "description": "Works on its inputs alone.",
                    "run": {"program": "sh"}});
            }),
        ),
    ];
    for (case, v) in more {
        let new = parse(&v).unwrap_or_else(|e| panic!("{case}: {e}"));
        assert!(adds_reach(&accepted, &new), "{case}");
    }
    let fewer = parse(&with(|v| {
        v["agent_tools"][2]["hosts"] = json!(["api.example.com"]);
        v["agent_tools"][0]["uses"] = json!(["logs"]);
    }))
    .expect("good");
    assert!(!adds_reach(&accepted, &fewer));
    // The script's content is not in the manifest: the same manifest is
    // the same reach whatever the file holds.
    assert!(!adds_reach(&accepted, &accepted.clone()));
}
