//! Tool-schema tokens per role stay within `tool-budget.json`
//! (`docs/specs/tool-groups.md`): what loads into an agent's context at
//! start, and everything it could load. The snapshot shows each change.

use std::fmt::Write as _;

use ovra_core::services::ToolRole;
use serde_json::{Value, json};

use crate::{GROUPS, IdeServer, TOOLS};

const BUDGET: &str = include_str!("../tool-budget.json");

/// Claude's tokens for a tool definition, estimated from its JSON as the
/// CLI sends it: about 2.9 characters a token, measured with Claude Code
/// 2.1.337 (all 62 tools: 14,229 tokens).
fn tokens(text: &str) -> u64 {
    (text.len() as u64 * 10).div_ceil(29)
}

fn tool_tokens(tool: &Value) -> u64 {
    let name = tool["name"].as_str().unwrap_or("");
    let sent = json!({
        "name": format!("mcp__ovra__{name}"),
        "description": tool["description"],
        "input_schema": tool["inputSchema"],
    });
    tokens(&sent.to_string())
}

fn upfront(tool: &Value) -> bool {
    tool["_meta"]["anthropic/alwaysLoad"] == true
}

#[test]
fn every_tool_is_in_a_group_with_one_short_line() {
    let tools: Vec<Value> = serde_json::from_str(TOOLS).unwrap_or_else(|e| panic!("{e}"));
    let groups: Vec<Value> = serde_json::from_str(GROUPS).unwrap_or_else(|e| panic!("{e}"));
    let budget: Value = serde_json::from_str(BUDGET).unwrap_or_else(|e| panic!("{e}"));
    for (at, group) in groups.iter().enumerate() {
        let name = group["name"].as_str().unwrap_or("");
        assert!(
            !groups[..at].iter().any(|g| g["name"] == name),
            "{name} twice"
        );
        let about = group["about"].as_str().unwrap_or("");
        assert!(!about.is_empty() && about.len() <= 110, "{name}: {about}");
        assert!(!about.contains('\n'), "{name}");
        assert!(
            tools.iter().any(|t| t["group"] == name),
            "{name} has no tool"
        );
        if let Some(prefix) = group["prefix"].as_str() {
            for tool in tools.iter().filter(|t| t["group"] == name) {
                let tool_name = tool["name"].as_str().unwrap_or("");
                assert!(tool_name.starts_with(prefix), "{tool_name} in {name}");
            }
        }
    }
    for tool in &tools {
        let name = tool["name"].as_str().unwrap_or("");
        assert!(
            groups.iter().any(|g| g["name"] == tool["group"]),
            "{name} has no known group"
        );
        let description = tool["description"].as_str().unwrap_or("");
        assert!(
            description.len() as u64 <= budget["description_chars"].as_u64().unwrap_or(0),
            "{name}: description too long"
        );
        assert!(
            tool_tokens(tool) <= budget["tool_tokens"].as_u64().unwrap_or(0),
            "{name}: {} tokens",
            tool_tokens(tool)
        );
        // Only the two keys Claude reads, nothing that could hide text.
        if let Some(meta) = tool.get("_meta") {
            assert_eq!(meta, &json!({"anthropic/alwaysLoad": true}), "{name}");
        }
    }
}

#[test]
fn tool_tokens_per_role_stay_within_the_budget() {
    let server = IdeServer::new();
    let budget: Value = serde_json::from_str(BUDGET).unwrap_or_else(|e| panic!("{e}"));
    let mut table = String::new();
    for (role, key) in [
        (ToolRole::Coordinator, "lead"),
        (ToolRole::Worker, "worker"),
    ] {
        let instructions = tokens(&server.instructions(role));
        let listed = server.tools_for(role);
        assert!(listed.iter().all(|t| t.get("group").is_none()), "{key}");
        let mut at_start = instructions;
        let mut all = instructions;
        let _ = writeln!(table, "{key}: instructions {instructions}");
        for group in server.groups.iter().filter_map(|g| g["name"].as_str()) {
            let tools: Vec<&Value> = server
                .grouped_for(role)
                .filter(|t| t["group"] == group)
                .collect();
            if tools.is_empty() {
                continue;
            }
            let up: u64 = tools
                .iter()
                .filter(|t| upfront(t))
                .map(|t| tool_tokens(t))
                .sum();
            let later: u64 = tools
                .iter()
                .filter(|t| !upfront(t))
                .map(|t| tool_tokens(t))
                .sum();
            // A deferred tool still puts its name in the context at start
            // (estimated like the rest, not measured on its own).
            let names: u64 = tools
                .iter()
                .filter(|t| !upfront(t))
                .map(|t| {
                    tokens(&format!(
                        "mcp__ovra__{}\n",
                        t["name"].as_str().unwrap_or("")
                    ))
                })
                .sum();
            at_start += up + names;
            all += up + later;
            let _ = writeln!(
                table,
                "  {group}: tools {}, at start {}, on search {later}",
                tools.len(),
                up + names
            );
        }
        let _ = writeln!(table, "  total at start {at_start}, all {all}");
        let cap = |what: &str| budget[key][what].as_u64().unwrap_or(0);
        assert!(
            at_start <= cap("at_start"),
            "{key} at start: {at_start} > {}",
            cap("at_start")
        );
        assert!(all <= cap("all"), "{key} all: {all} > {}", cap("all"));
    }
    insta::assert_snapshot!(table);
}
