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
const SHARED_TOOLS: [&str; 53] = [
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
    let coordinator_only = COORDINATOR_TOOLS.contains(&name);
    let worker_only =
        SIMULATOR_TOOLS.contains(&name) || DB_TOOLS.contains(&name) || WORKER_TOOLS.contains(&name);
    if !coordinator_only && !worker_only && !SHARED_TOOLS.contains(&name) {
        return Err(format!("Ovra has no tool named {name}"));
    }
    if name == "open_in_ui" {
        shown_inside(input)?;
    }
    match role {
        ToolRole::Worker if coordinator_only => {
            Err(format!("only the task's coordinator may use {name}"))
        }
        ToolRole::Worker if name == "request_review" && input.get("agent_id").is_some() => {
            Err("a worker may ask for a review of its own work only".to_owned())
        }
        ToolRole::Worker => Ok(()),
        ToolRole::Coordinator if worker_only => Err(format!(
            "only a worker may use {name}; hand the work to one"
        )),
        ToolRole::Coordinator if name == "push" => {
            Err("a coordinator has no changes of its own; a worker pushes its work".to_owned())
        }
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
