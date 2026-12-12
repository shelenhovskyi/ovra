//! Answers to an agent's calls of Ovra's own tools (`mcp__ovra__*`). They
//! are never put to a person: the caller's role and its task's limits
//! decide (`docs/specs/orchestration.md`). The tools check the same again
//! when they run.

use super::{ide, tasks};
use crate::Core;
use crate::protocol::agents::SessionId;
use crate::protocol::permissions::PermissionAnswer;
use crate::services::ToolRole;

/// How Claude Code names the tools of the in-process `ovra` MCP server.
pub(crate) const IDE_TOOL_PREFIX: &str = "mcp__ovra__";

/// Tools only a coordinator may call.
const COORDINATOR_TOOLS: [&str; 10] = [
    "spawn_agent",
    "set_steps",
    "list_agents",
    "read_output",
    "send_message",
    "stop_agent",
    "settle_review",
    "list_tasks",
    "read_task",
    "message_task",
];

/// Tools every session with IDE tools may call; the board's act on the
/// caller's own task, the `server_*` ones on the caller's own work dir
/// only, the `browser_*` ones on its own session's browser.
const SHARED_TOOLS: [&str; 54] = [
    "request_review",
    "show_image",
    "about_ovra",
    "react",
    "request_settings_change",
    "propose_agreement",
    "start_task",
    "push",
    "claim",
    "release",
    "ask",
    "answer",
    "post",
    "read_board",
    "reply_on_pr",
    "open_in_ui",
    "server_list",
    "server_start",
    "server_stop",
    "server_restart",
    "server_logs",
    "browser_open",
    "browser_navigate",
    "browser_click",
    "browser_type",
    "browser_press_key",
    "browser_wait_for",
    "browser_close",
    "browser_snapshot",
    "browser_console",
    "browser_network",
    "browser_screenshot",
    "browser_inspect",
    "browser_hover",
    "browser_tap",
    "browser_scroll",
    "browser_drag",
    "browser_select",
    "browser_point",
    "browser_resize",
    "browser_sizes",
    "browser_metrics",
    "browser_record",
    "browser_diff",
    "browser_audit",
    "browser_route",
    "browser_eval",
    "browser_request",
    "browser_har",
    "browser_conditions",
    "browser_storage",
    "browser_profile",
    "logs_read",
    "clean_up_copies",
];

/// The iOS Simulator's tools (ADR 0023): workers only, a coordinator hands
/// such work out. `Core::simulator_*` checks the project and device.
const SIMULATOR_TOOLS: [&str; 20] = [
    "simulator_list",
    "simulator_boot",
    "simulator_shutdown",
    "simulator_screenshot",
    "simulator_tap",
    "simulator_swipe",
    "simulator_type",
    "simulator_key",
    "simulator_home",
    "simulator_install",
    "simulator_launch",
    "simulator_type_password",
    "simulator_logs",
    "simulator_crashes",
    "simulator_ui",
    "simulator_set",
    "simulator_privacy",
    "simulator_push",
    "simulator_open_url",
    "simulator_profile",
];

/// The work dir's databases (`docs/specs/databases.md`): workers only, like
/// the simulator's. `Core::db_*` checks each statement and asks the person
/// before remote work.
const DB_TOOLS: [&str; 6] = [
    "db_list",
    "db_schema",
    "db_query",
    "db_exec",
    "db_snapshot",
    "db_restore",
];

/// Other tools only a worker may call: a coordinator runs no commands,
/// long ones (`docs/specs/long-runs.md`) and ones in a terminal neither,
/// makes no extension drafts (`docs/specs/extensions.md`, "Live
/// extensions"), opens no public links (`docs/specs/tunnels.md`), launches no
/// desktop apps (`docs/specs/desktop-apps.md`) and debugs nothing
/// (`docs/specs/debugger.md`), and has no worktree to commit or merge
/// from (`docs/specs/task-git.md`).
const WORKER_TOOLS: [&str; 30] = [
    "commit",
    "merge",
    "run_code",
    "find_api",
    "run_long",
    "profile_run",
    "term_open",
    "term_send",
    "term_screen",
    "term_close",
    "app_reload",
    "app_devtools",
    "ext_check",
    "ext_try",
    "ext_logs",
    "browser_components",
    "tunnel_open",
    "tunnel_close",
    "desktop_launch",
    "desktop_snapshot",
    "desktop_click",
    "desktop_type",
    "desktop_key",
    "desktop_screenshot",
    "desktop_close",
    "debug_start",
    "debug_break",
    "debug_continue",
    "debug_stack",
    "debug_eval",
];

/// Ovra's tools that only read Ovra's own state, write its board, or talk
/// to or show the person. Ovra decides each call by the caller's role and
/// its task's limits ([`decide`], and again when the tool runs), and
/// Claude's permission check has nothing to judge in them: the settings
/// Ovra passes allow them for the roles that have them ([`ovra_decides`]).
const OVRA_RUNS: [&str; 18] = [
    "list_agents",
    "read_output",
    "set_steps",
    "list_tasks",
    "read_task",
    "request_review",
    "claim",
    "release",
    "ask",
    "answer",
    "post",
    "read_board",
    "show_image",
    "about_ovra",
    "react",
    "open_in_ui",
    "request_settings_change",
    "propose_agreement",
];

/// Ovra's tools that direct other agents or act on the project's work
/// without a command: Claude's check judges them (owner, 2026-12-11), and
/// when it stops one the person may run it once or always allow it in
/// the project (`agents::blocked`), a rule Ovra then passes to Claude
/// ([`always_allowable`]). Tools that carry a command or act on the
/// computer are never always allowed: a rule would let any command by.
const ALWAYS_ALLOWABLE: [&str; 7] = [
    "spawn_agent",
    "send_message",
    "stop_agent",
    "message_task",
    "settle_review",
    "start_task",
    "clean_up_copies",
];

/// Whether the person may always allow Ovra's tool `tool` (Claude's
/// name, `mcp__ovra__<name>`) in a project ([`ALWAYS_ALLOWABLE`]).
pub(crate) fn always_allowable(tool: &str) -> bool {
    tool.strip_prefix(IDE_TOOL_PREFIX)
        .is_some_and(|name| ALWAYS_ALLOWABLE.contains(&name))
}

/// Claude's names (`mcp__ovra__<tool>`) of the tools of [`OVRA_RUNS`]
/// that `role` may call: what the settings of its sessions allow, so
/// Claude's own check (its auto mode classifier, a permission prompt)
/// never stops Ovra's own work. A person's own Claude deny rule still
/// wins over them, as it does in Claude.
pub fn ovra_decides(role: ToolRole) -> Vec<String> {
    OVRA_RUNS
        .iter()
        .filter(|name| refused_for(role, name).is_none())
        .map(|name| format!("{IDE_TOOL_PREFIX}{name}"))
        .collect()
}

/// The tools a session of `role` gets past Claude's own check
/// ([`crate::services::AgentSpec::allowed_tools`]): [`ovra_decides`], and
/// each of [`ALWAYS_ALLOWABLE`] the role may call that the person always
/// allowed in the project's `policy` (an `auto` rule for the whole tool).
pub(crate) fn allowed_tools(
    role: ToolRole,
    policy: &crate::protocol::policy::Policy,
) -> Vec<String> {
    let mut tools = ovra_decides(role);
    for rule in &policy.rules {
        let always = rule.action == crate::protocol::policy::PolicyAction::Auto
            && rule.pattern.is_none()
            && always_allowable(&rule.tool);
        let name = rule.tool.trim_start_matches(IDE_TOOL_PREFIX);
        if always && refused_for(role, name).is_none() && !tools.contains(&rule.tool) {
            tools.push(rule.tool.clone());
        }
    }
    tools
}

/// Why `role` may never call Ovra's tool `name`, whatever its task.
fn refused_for(role: ToolRole, name: &str) -> Option<String> {
    let coordinator_only = COORDINATOR_TOOLS.contains(&name);
    let worker_only =
        SIMULATOR_TOOLS.contains(&name) || DB_TOOLS.contains(&name) || WORKER_TOOLS.contains(&name);
    if !coordinator_only && !worker_only && !SHARED_TOOLS.contains(&name) {
        return Some(format!("Ovra has no tool named {name}"));
    }
    match role {
        ToolRole::Worker if coordinator_only => {
            Some(format!("only the task's coordinator may use {name}"))
        }
        ToolRole::Worker => None,
        ToolRole::Coordinator if worker_only => Some(format!(
            "only a worker may use {name}; hand the work to one"
        )),
        ToolRole::Coordinator if name == "push" => {
            Some("a coordinator has no changes of its own; a worker pushes its work".to_owned())
        }
        ToolRole::Coordinator => None,
    }
}

/// Decides a call of the IDE tool `name` (without the prefix) by `session`.
pub(crate) fn decide(
    core: &Core,
    session: &SessionId,
    name: &str,
    input: &serde_json::Value,
) -> PermissionAnswer {
    let role = core
        .sessions()
        .find(session, |s| s.launch().and_then(|l| l.tools))
        .ok()
        .flatten();
    match decide_for(core, session, role, name, input) {
        Ok(()) => PermissionAnswer::allow(),
        Err(reason) => PermissionAnswer::deny(reason),
    }
}

fn decide_for(
    core: &Core,
    session: &SessionId,
    role: Option<ToolRole>,
    name: &str,
    input: &serde_json::Value,
) -> Result<(), String> {
    let Some(role) = role else {
        return Err("this session has no Ovra tools".to_owned());
    };
    if let Some(reason) = refused_for(role, name) {
        return Err(reason);
    }
    if name == "open_in_ui" {
        shown_inside(input)?;
    }
    match role {
        ToolRole::Worker if name == "request_review" && input.get("agent_id").is_some() => {
            Err("a worker may ask for a review of its own work only".to_owned())
        }
        ToolRole::Worker => Ok(()),
        ToolRole::Coordinator => {
            let task = tasks::of_coordinator(core, session).map_err(|e| e.message)?;
            let max = super::pace::task_parts(core, &task);
            let (asked, settled) = {
                let state = core.orchestration_state();
                let state = state.lock();
                (
                    tasks::asked_for_review(&state.reviews),
                    tasks::settled(&state.changed, &state.reviews),
                )
            };
            match tasks::spawn_blocked(core, &task, &asked, &settled, max) {
                Some(reason) if name == "spawn_agent" => Err(reason),
                _ => Ok(()),
            }
        }
    }
}

/// Refuses an `open_in_ui` call whose `path` does not surely name a file
/// inside the project. Anything that could be read as a home folder, a
/// variable, a drive, a share or a way out is refused, never allowed.
pub(super) fn shown_inside(input: &serde_json::Value) -> Result<(), String> {
    match input.get("path") {
        None => Ok(()),
        Some(serde_json::Value::String(path)) => ide::shown_file(path).map(drop).map_err(|e| {
            format!(
                "open_in_ui shows files inside the project only: {}",
                e.message
            )
        }),
        Some(_) => Err("open_in_ui takes the path as a string".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every tool the MCP server offers is known here, so none is refused
    /// as unknown (the server's lists live in `ovra-mcp-server`).
    #[test]
    fn every_offered_tool_is_known() {
        let tools: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../../../mcp-server/src/tools.json"))
                .unwrap_or_else(|e| panic!("{e}"));
        for tool in tools {
            let name = tool["name"].as_str().unwrap_or("");
            assert!(
                COORDINATOR_TOOLS.contains(&name)
                    || SHARED_TOOLS.contains(&name)
                    || SIMULATOR_TOOLS.contains(&name)
                    || DB_TOOLS.contains(&name)
                    || WORKER_TOOLS.contains(&name),
                "{name}"
            );
        }
    }

    /// Each of Ovra's tools is put on one side: allowed at once (it only
    /// reads Ovra's state or talks to the person), judged by Claude's check
    /// with Always allow on its card, or acting and judged as a Bash call.
    /// A new tool, or a new group, must be placed. Claude's auto mode once
    /// stopped a lead's `spawn_agent` and the lead asked the person to edit
    /// Claude's settings (owner, 2026-12-11).
    #[test]
    fn every_tool_is_ovra_s_own_work_or_claude_s_to_judge() {
        // Groups of tools that run Ovra's own work: each is allowed at once
        // or may be always allowed when Claude's check stops it.
        const OWN_GROUPS: [&str; 4] = ["lead", "tasks", "board", "ovra"];
        const ACTING_GROUPS: [&str; 14] = [
            "git",
            "servers",
            "browser",
            "logs",
            "shell",
            "simulator",
            "terminal",
            "app",
            "database",
            "extensions",
            "profiler",
            "tunnel",
            "desktop",
            "debugger",
        ];
        let tools: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../../../mcp-server/src/tools.json"))
                .unwrap_or_else(|e| panic!("{e}"));
        let names: Vec<&str> = tools.iter().filter_map(|t| t["name"].as_str()).collect();
        for name in OVRA_RUNS.iter().chain(&ALWAYS_ALLOWABLE) {
            assert!(names.contains(name), "{name} is not one of Ovra's tools");
        }
        for tool in &tools {
            let name = tool["name"].as_str().unwrap_or("");
            let group = tool["group"].as_str().unwrap_or("");
            let own = OVRA_RUNS.contains(&name);
            let allowable = ALWAYS_ALLOWABLE.contains(&name);
            if OWN_GROUPS.contains(&group) {
                assert_ne!(
                    own, allowable,
                    "{name}: put it in OVRA_RUNS or ALWAYS_ALLOWABLE"
                );
            } else {
                assert!(
                    ACTING_GROUPS.contains(&group),
                    "{name}: group {group} is new; say whether its tools act"
                );
                assert!(!own && !allowable, "{name} acts: Claude's check judges it");
            }
        }
    }

    /// What the settings allow for a role is exactly Ovra's own tools that
    /// role may call: the lead gets all of them, a worker the board's and
    /// those that talk to the person, never a lead's.
    #[test]
    fn each_role_is_allowed_its_own_work_tools() {
        let lead = ovra_decides(ToolRole::Coordinator);
        assert_eq!(lead.len(), OVRA_RUNS.len());
        assert!(lead.contains(&"mcp__ovra__list_agents".to_owned()));
        assert!(!lead.contains(&"mcp__ovra__spawn_agent".to_owned()));
        let worker = ovra_decides(ToolRole::Worker);
        for name in OVRA_RUNS {
            let full = format!("{IDE_TOOL_PREFIX}{name}");
            assert_eq!(
                worker.contains(&full),
                !COORDINATOR_TOOLS.contains(&name),
                "{name}"
            );
        }
        assert!(worker.contains(&"mcp__ovra__ask".to_owned()));
    }

    /// What the person always allowed joins what Ovra decides, for the
    /// roles that may call it: a worker never gets a lead's tool, and a
    /// rule with a match or for another tool adds nothing.
    #[test]
    fn the_person_s_always_allow_joins_for_the_roles_that_have_the_tool() {
        use crate::protocol::policy::{Policy, PolicyAction, PolicyRule};
        let rule = |tool: &str, pattern: Option<&str>| PolicyRule {
            tool: tool.to_owned(),
            pattern: pattern.map(str::to_owned),
            action: PolicyAction::Auto,
            exact: false,
            from_approval: false,
            added_ms: None,
        };
        let policy = Policy {
            rules: vec![
                rule("mcp__ovra__spawn_agent", None),
                rule("mcp__ovra__message_task", Some("x")),
                rule("mcp__ovra__run_long", None),
                rule("Bash", None),
            ],
            ..Policy::default()
        };
        let lead = allowed_tools(ToolRole::Coordinator, &policy);
        assert_eq!(lead.len(), ovra_decides(ToolRole::Coordinator).len() + 1);
        assert!(lead.contains(&"mcp__ovra__spawn_agent".to_owned()));
        assert_eq!(
            allowed_tools(ToolRole::Worker, &policy),
            ovra_decides(ToolRole::Worker)
        );
    }

    #[test]
    fn simulator_tools_are_for_workers() {
        let core = Core::new("test");
        let session = SessionId("s1".into());
        let call =
            |role, name| decide_for(&core, &session, Some(role), name, &serde_json::json!({}));
        assert_eq!(call(ToolRole::Worker, "simulator_tap"), Ok(()));
        assert_eq!(call(ToolRole::Worker, "simulator_list"), Ok(()));
        assert!(call(ToolRole::Coordinator, "simulator_screenshot").is_err());
        assert_eq!(call(ToolRole::Worker, "run_long"), Ok(()));
        assert!(call(ToolRole::Coordinator, "run_long").is_err());
        assert_eq!(call(ToolRole::Worker, "term_send"), Ok(()));
        assert!(call(ToolRole::Coordinator, "term_open").is_err());
        assert_eq!(call(ToolRole::Worker, "app_reload"), Ok(()));
        assert!(call(ToolRole::Coordinator, "app_reload").is_err());
        assert!(call(ToolRole::Coordinator, "app_devtools").is_err());
        for name in ["ext_check", "ext_try", "ext_logs"] {
            assert_eq!(call(ToolRole::Worker, name), Ok(()));
            assert!(call(ToolRole::Coordinator, name).is_err());
        }
        assert_eq!(call(ToolRole::Worker, "profile_run"), Ok(()));
        assert!(call(ToolRole::Coordinator, "profile_run").is_err());
        for name in ["debug_start", "debug_eval", "debug_continue"] {
            assert_eq!(call(ToolRole::Worker, name), Ok(()));
            assert!(call(ToolRole::Coordinator, name).is_err());
        }
    }

    #[test]
    fn only_a_lead_sets_its_task_s_steps() {
        let core = Core::new("test");
        let session = SessionId("s1".into());
        let call =
            |role, name| decide_for(&core, &session, Some(role), name, &serde_json::json!({}));
        assert_eq!(
            call(ToolRole::Worker, "set_steps"),
            Err("only the task's coordinator may use set_steps".to_owned())
        );
    }
}
