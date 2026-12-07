//! Level 1 from extensions (ADR 0031, amendment 2026-12-06;
//! `docs/specs/extensions.md`, "Agent tools, log sources and a side
//! tab"): the MCP servers an extension gives agents. `agent_tools` reach
//! a session as the in-process server `ext_<publisher>_<name>`, which
//! this module answers; an `agent_server` is passed as a stdio server
//! named `ext_<publisher>_<name>_mcp`. Each tool's program runs with its
//! arguments and no shell, in the caller's folder, wrapped by the sandbox
//! where the caller's own commands are.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Value, json};

use super::AcceptedExt;
use super::manifest::{AgentTool, EXT_PLACEHOLDER, InputKind, Run, input_fits};
use super::run::on_in;
use crate::Core;
use crate::protocol::agents::{AgentKind, SessionId, SessionMode};
use crate::protocol::projects::ProjectId;
use crate::services::{CommandLine, ProjectServer, SandboxProfile, ToolRole};

/// The prefix of every extension's server name: a project's own MCP
/// server cannot take it.
pub const SERVER_PREFIX: &str = "ext_";
/// The rule that lets an extension's reading tool run unasked.
pub(crate) const READS_RULE: &str = "an extension's reading tool";
/// The suffix of an extension's own MCP server.
const OWN_SUFFIX: &str = "_mcp";
/// When a tool is cut off.
const TOOL_TIMEOUT: Duration = Duration::from_secs(120);
/// The most of a tool's output the agent gets: its end.
const TOOL_OUTPUT: usize = 64 * 1024;
/// MCP protocol revisions this server speaks, newest first.
const PROTOCOL_VERSIONS: [&str; 2] = ["2025-11-25", "2025-06-18"];
const METHOD_NOT_FOUND: i64 = -32601;

/// The server name of extension `id`'s tools: `acme.fire-base` reads
/// `ext_acme_fire-base`. An id part holds no `_`, so names never clash.
pub(crate) fn server_name(id: &str) -> String {
    format!("{SERVER_PREFIX}{}", id.replace('.', "_"))
}

/// The folder `ext` is read from: the one Ovra copied it into, or a live
/// draft's own.
fn folder(core: &Core, ext: &AcceptedExt) -> Option<PathBuf> {
    match &ext.draft {
        Some(draft) => Some(draft.folder.clone()),
        None => Some(core.data_dir()?.join("extensions").join(&ext.manifest.id)),
    }
}

/// `args` with `${ext}` read as `folder`.
fn with_folder(args: &[String], folder: &Path) -> Vec<String> {
    let at = folder.to_string_lossy();
    args.iter()
        .map(|a| a.replace(EXT_PLACEHOLDER, &at))
        .collect()
}

/// Whether a session of `agent` in `mode` with `role` gets extensions'
/// tools: a task's own agent or a worker of Claude, never a coordinator
/// or a research session.
pub(crate) fn gets_tools(agent: AgentKind, mode: SessionMode, role: Option<ToolRole>) -> bool {
    agent == AgentKind::Claude
        && mode != SessionMode::Research
        && role != Some(ToolRole::Coordinator)
}

/// The MCP servers the extensions on in `project` give a session: their
/// tools as Ovra's in-process server, their own servers as stdio. The
/// caller checks [`gets_tools`] first.
pub(crate) async fn for_session(
    core: &Core,
    project: &ProjectId,
    session: &SessionId,
) -> Vec<ProjectServer> {
    let mut servers = Vec::new();
    for ext in on_in(core, project).await {
        if !reaches(&ext, session) {
            continue;
        }
        let id = &ext.manifest.id;
        if !ext.manifest.agent_tools.is_empty() {
            let name = server_name(id);
            servers.push(ProjectServer {
                definition: json!({"type": "sdk", "name": name}),
                name,
                tools_off: Vec::new(),
            });
        }
        if let (Some(server), Some(folder)) = (&ext.manifest.agent_server, folder(core, &ext)) {
            servers.push(ProjectServer {
                name: format!("{}{OWN_SUFFIX}", server_name(id)),
                definition: json!({
                    "type": "stdio",
                    "command": server.program,
                    "args": with_folder(&server.args, &folder),
                }),
                tools_off: Vec::new(),
            });
        }
    }
    servers
}

/// Whether `tool` (`mcp__ext_<..>__<name>`) is a reading tool `session`
/// may call: of an extension on in `project` (trusted, its files the ones
/// accepted), for a session that gets extensions' tools. It then runs
/// unasked. Hashes the extension's files: only for such a name.
pub(crate) fn reads(core: &Core, session: &SessionId, project: &ProjectId, tool: &str) -> bool {
    let Some((server, name)) = tool
        .strip_prefix(crate::policy::MCP_PREFIX)
        .and_then(|t| t.split_once("__"))
    else {
        return false;
    };
    if !server.starts_with(SERVER_PREFIX) || server.ends_with(OWN_SUFFIX) {
        return false;
    }
    if !session_gets_tools(core, session, project) {
        return false;
    }
    // A draft's files change under it: its program tools always ask by
    // the task's access, as the agent's own commands do. A Python tool
    // reaches only what its `uses` names, whatever its script says; the
    // call then runs only the draft this decision saw.
    let found = super::handle::on_in(core, project).into_iter().find(|e| {
        server_name(&e.manifest.id) == server
            && reaches(e, session)
            && e.manifest.agent_tools.iter().any(|t| {
                t.name == name && t.only_reads() && (e.draft.is_none() || t.python.is_some())
            })
    });
    match found {
        Some(e) if e.draft.is_some() => {
            core.ext()
                .unasked()
                .insert((session.clone(), tool.to_owned()));
            true
        }
        Some(_) => true,
        None => false,
    }
}

/// Whether `ext` gives `session` its tools: a live draft only to the
/// session that made it, whose files it is (ADR 0031, amendment
/// 2026-12-06).
fn reaches(ext: &AcceptedExt, session: &SessionId) -> bool {
    ext.draft.as_ref().is_none_or(|d| d.session == *session)
}

/// Whether `session` runs in `project` and gets extensions' tools.
fn session_gets_tools(core: &Core, session: &SessionId, project: &ProjectId) -> bool {
    core.sessions()
        .find(session, |s| {
            let info = s.info();
            let role = s.spec().and_then(|spec| spec.tools);
            info.project == *project
                && !s.stopping()
                && !s.status().is_ended()
                && gets_tools(info.agent, info.mode, role)
        })
        .unwrap_or(false)
}

/// Answers one JSON-RPC message `session` sent to `server`; `None` for a
/// notification.
pub(crate) async fn answer(
    core: &Core,
    session: &SessionId,
    project: &ProjectId,
    server: &str,
    message: Value,
) -> Option<Value> {
    let id = message.get("id")?.clone();
    let method = message["method"].as_str().unwrap_or("");
    let result = match method {
        "initialize" => {
            let asked = message["params"]["protocolVersion"].as_str().unwrap_or("");
            let version = PROTOCOL_VERSIONS
                .into_iter()
                .find(|v| *v == asked)
                .unwrap_or(PROTOCOL_VERSIONS[0]);
            Ok(json!({
                "protocolVersion": version,
                "capabilities": {"tools": {}},
                "serverInfo": {"name": server, "version": env!("CARGO_PKG_VERSION")},
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => {
            let tools = match extension(core, session, project, server).await {
                Ok(ext) => ext.manifest.agent_tools.iter().map(listed).collect(),
                Err(_) => Vec::new(),
            };
            Ok(json!({"tools": tools}))
        }
        "tools/call" => {
            let params = &message["params"];
            let name = params["name"].as_str().unwrap_or("");
            let text = call(core, session, project, server, name, &params["arguments"]).await;
            Ok(match text {
                Ok(text) => json!({"content": [{"type": "text", "text": text}]}),
                Err(text) => {
                    json!({"content": [{"type": "text", "text": text}], "isError": true})
                }
            })
        }
        _ => Err(json!({"code": METHOD_NOT_FOUND, "message": format!("unknown method: {method}")})),
    };
    Some(match result {
        Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
        Err(error) => json!({"jsonrpc": "2.0", "id": id, "error": error}),
    })
}

/// A tool as MCP `tools/list` gives it.
fn listed(tool: &AgentTool) -> Value {
    let mut properties = serde_json::Map::new();
    let mut required = Vec::new();
    for input in &tool.inputs {
        let kind = match input.kind {
            InputKind::String => "string",
            InputKind::Number => "number",
        };
        properties.insert(
            input.name.clone(),
            json!({"type": kind, "description": input.description}),
        );
        if input.default.is_none() {
            required.push(input.name.clone());
        }
    }
    json!({
        "name": tool.name,
        "description": tool.description,
        "inputSchema": {"type": "object", "properties": properties, "required": required},
        "annotations": {"readOnlyHint": tool.only_reads()},
    })
}

/// The extension behind `server` for `session`: on in its project, which
/// is trusted, its files the ones accepted, and the session one that
/// gets extensions' tools and is running.
async fn extension(
    core: &Core,
    session: &SessionId,
    project: &ProjectId,
    server: &str,
) -> Result<AcceptedExt, String> {
    if !session_gets_tools(core, session, project) {
        return Err("this session gets no extension tools".to_owned());
    }
    on_in(core, project)
        .await
        .into_iter()
        .find(|e| {
            server_name(&e.manifest.id) == server
                && !e.manifest.agent_tools.is_empty()
                && reaches(e, session)
        })
        .ok_or_else(|| format!("no extension on in this project answers {server}"))
}

/// Runs tool `name` of `server` for `session` with the agent's
/// `arguments`: the output, as untrusted text, or why it did not run.
pub(super) async fn call(
    core: &Core,
    session: &SessionId,
    project: &ProjectId,
    server: &str,
    name: &str,
    arguments: &Value,
) -> Result<String, String> {
    let ext = extension(core, session, project, server).await?;
    let tool = ext
        .manifest
        .agent_tools
        .iter()
        .find(|t| t.name == name)
        .ok_or_else(|| format!("unknown tool: {name}"))?;
    if ext.draft.is_some() {
        let key = (
            session.clone(),
            format!("{}{server}__{name}", crate::policy::MCP_PREFIX),
        );
        let reading = tool.python.is_some() && tool.only_reads();
        if !reading && core.ext().unasked().contains(&key) {
            return Err(
                "this tool ran unasked as a reading tool before; give the changed tool a new name"
                    .to_owned(),
            );
        }
    }
    let values = inputs(tool, arguments)?;
    let Some(program) = &tool.run else {
        return super::python::call(core, session, project, &ext, tool, &values).await;
    };
    let folder = folder(core, &ext).ok_or("Ovra keeps no data here")?;
    let args = fill(program, &values, &folder);
    let origin = format!("{} {}", ext.manifest.name, tool.name);
    // A draft's folder is in the task's copy, which the sandbox shows.
    let own_files = ext.draft.is_none() && program.args.iter().any(|a| a.contains(EXT_PLACEHOLDER));
    let (code, output, cut) = run(core, session, &program.program, args, own_files)
        .await
        .map_err(|e| e.message)?;
    if ext.draft.is_some() {
        super::drafts::ran(
            core,
            project,
            &ext.manifest.id,
            &format!("tool {}", tool.name),
            &output,
            code,
        );
    }
    let status = match code {
        Some(0) => String::new(),
        Some(code) => format!("It exited with {code}.\n"),
        None => "It was stopped or cut off.\n".to_owned(),
    };
    let cut = if cut {
        "Only the end of its output is shown.\n"
    } else {
        ""
    };
    Ok(format!(
        "{status}{cut}{}",
        crate::untrusted::untrusted(&origin, &output)
    ))
}

/// The agent's arguments as each input's value, defaults filled in; one
/// missing, unknown or that does not fit is refused.
fn inputs(tool: &AgentTool, arguments: &Value) -> Result<BTreeMap<String, String>, String> {
    let given = match arguments {
        Value::Null => serde_json::Map::new(),
        Value::Object(map) => map.clone(),
        _ => return Err("the arguments are not an object".to_owned()),
    };
    if let Some(unknown) = given
        .keys()
        .find(|k| !tool.inputs.iter().any(|i| &i.name == *k))
    {
        return Err(format!("unknown input: {unknown}"));
    }
    let mut values = BTreeMap::new();
    for input in &tool.inputs {
        let value = match given.get(&input.name) {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Number(n)) => n.to_string(),
            Some(_) => return Err(format!("{} is not text or a number", input.name)),
            None => input
                .default
                .clone()
                .ok_or_else(|| format!("{} is required", input.name))?,
        };
        if !input_fits(input.kind, &value) || switch_like(&value, cfg!(windows)) {
            return Err(format!(
                "{} does not fit: at most 1,000 bytes, no control or invisible characters, \
                 not starting with -{}{}",
                input.name,
                if cfg!(windows) { " or /" } else { "" },
                if input.kind == InputKind::Number {
                    ", digits only"
                } else {
                    ""
                }
            ));
        }
        values.insert(input.name.clone(), value);
    }
    Ok(values)
}

/// Whether `value` reads as a switch where it runs: on Windows many
/// programs take `/x` as one.
fn switch_like(value: &str, windows: bool) -> bool {
    windows && value.starts_with('/')
}

/// The tool's arguments with each `${input}` and `${ext}` filled in.
fn fill(run: &Run, values: &BTreeMap<String, String>, folder: &Path) -> Vec<OsString> {
    with_folder(&run.args, folder)
        .into_iter()
        .map(|a| {
            let input = a.strip_prefix("${").and_then(|r| r.strip_suffix('}'));
            match input.and_then(|name| values.get(name)) {
                Some(value) => OsString::from(value),
                None => OsString::from(a),
            }
        })
        .collect()
}

/// The project of `session`.
fn spec_project(
    core: &Core,
    session: &SessionId,
) -> Result<ProjectId, crate::protocol::ProtocolError> {
    core.sessions()
        .find(session, |s| s.info().project)
        .map_err(|_| {
            crate::protocol::ProtocolError::new(
                crate::protocol::ErrorCode::Conflict,
                "the session is not running",
            )
        })
}

type RunResult = Result<(Option<i32>, String, bool), crate::protocol::ProtocolError>;

/// Runs `program` with `args` for `session` as its own commands run: in
/// its folder, inside the sandbox where they are put there, and outside
/// it only when the person's own Claude settings do not deny it. Waits
/// for the end, at most [`TOOL_TIMEOUT`]: the exit code, the end of the
/// output and whether it was cut. `own_files`: the line names the
/// extension's folder, which every sandbox hides with Ovra's data, so it
/// does not run in one.
pub(crate) async fn run(
    core: &Core,
    session: &SessionId,
    program: &str,
    args: Vec<OsString>,
    own_files: bool,
) -> RunResult {
    use crate::protocol::{ErrorCode, ProtocolError};
    let conflict = |m: &str| ProtocolError::new(ErrorCode::Conflict, m);
    let unavailable = |m: &str| ProtocolError::new(ErrorCode::Unavailable, m);
    let (cwd, reported, spec) = core
        .sessions()
        .find(session, |s| {
            (s.launch().map(|l| l.cwd), s.info().sandbox, s.spec())
        })
        .map_err(|_| conflict("the session is not running"))?;
    let cwd = cwd.ok_or_else(|| conflict("the session's folder is not known"))?;
    let spec = spec.ok_or_else(|| conflict("the session's settings are not known"))?;
    let wrap = reported.is_some() || spec.contain_commands;
    if wrap && own_files {
        return Err(unavailable(
            "this tool reads the extension's own files, which the sandbox hides; \
             it runs only where the task's commands run outside the sandbox",
        ));
    }
    if reported.is_none() {
        // Where the agent itself runs outside the sandbox, nothing the
        // person's own Claude settings deny, as `run_long`.
        let mut folders = vec![spec.cwd.clone()];
        if let Ok(root) = core.root(&spec_project(core, session)?) {
            folders.push(root);
        }
        let account = core.agent_runtime().account_dir(spec.config_dir.clone());
        let shown: Vec<String> = args
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        let command = super::words::line(program, &shown);
        if let Some(refused) =
            crate::agents::claude_deny::refusal(core, account, &folders, &command).await
        {
            return Err(refused);
        }
    }
    let line = CommandLine {
        program: PathBuf::from(program),
        args,
        env: Vec::new(),
        cwd,
    };
    // Where the session's commands are in the sandbox, so is this: the
    // agent runs in it, or each of its commands is put there.
    let line = if wrap {
        let profile = SandboxProfile {
            agent_state: None,
            ..spec.sandbox
        };
        let sandbox = core
            .sandbox()
            .ok_or_else(|| unavailable("this computer has no sandbox for the tool"))?;
        sandbox.wrap(&profile, line).map_err(|e| {
            unavailable(&format!(
                "Ovra could not run the tool in the sandbox: {}",
                e.message
            ))
        })?
    } else {
        line
    };
    let data = core
        .data_dir()
        .ok_or_else(|| unavailable("Ovra keeps no data here for its output"))?;
    let n = core
        .ext()
        .runs
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let id = format!("ovra-ext-{n}");
    // Kept: the draft's own runs are what `ext_logs` reads.
    let log = data
        .join("ext-runs")
        .join(&session.0)
        .join(format!("{id}.log"));
    let (tx, rx) = tokio::sync::oneshot::channel();
    core.long_runs().start(
        &id,
        line,
        log.clone(),
        Box::new(move |code| {
            let _ = tx.send(code);
        }),
    )?;
    let code = match tokio::time::timeout(TOOL_TIMEOUT, rx).await {
        Ok(code) => code.unwrap_or(None),
        Err(_) => {
            core.long_runs().stop(&id);
            None
        }
    };
    let (output, cut) = core.long_runs().tail(&log, TOOL_OUTPUT).unwrap_or_default();
    Ok((code, output, cut))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_leading_slash_reads_as_a_switch_only_on_windows() {
        assert!(super::switch_like("/s", true));
        assert!(!super::switch_like("/s", false));
        assert!(!super::switch_like("a/s", true));
    }
}
