//! The servers of a project's `.mcp.json` that the person turns on for
//! Ovra's agents (`docs/specs/project-mcp.md`). A server is off until the
//! person turns it on; that pins its definition as written then, and a
//! session gets it only while `.mcp.json` still says exactly that. Ovra
//! passes the pinned definitions itself (`--mcp-config` with
//! `--strict-mcp-config`), so nothing else in the file loads. An HTTP
//! server's host goes on the project's netproxy allowlist while it is on.

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde_json::{Map, Value};

use crate::Core;
use crate::path::RelPath;
use crate::protocol::catalog::{ServerPin, ServerPins, ServerTool, ServerUse};
use crate::protocol::fs::FileBody;
use crate::protocol::netproxy::AllowedHost;
use crate::protocol::projects::ProjectId;
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::ProjectServer;

pub(crate) const FILE: &str = ".mcp.json";
/// Larger files load nothing: the runtime's trust review lists no bigger
/// file either (`MAX_SETTINGS_BYTES` in agent-runtime's `project.rs`).
const MAX_FILE_BYTES: u64 = 1 << 20;
/// The name of Ovra's own server in a session's `--mcp-config`.
const IDE_SERVER: &str = "ovra";
/// Longer server names are not given to agents.
const MAX_NAME: usize = 64;
/// Tools kept per server.
const MAX_TOOLS: usize = 200;

/// Held while the stored pins are read, changed and written back, so a
/// session listing its tools cannot undo a tool the person turned off.
static PINS: Mutex<()> = Mutex::new(());

pub(super) fn pins_held() -> MutexGuard<'static, ()> {
    PINS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The `mcpServers` of the project's `.mcp.json`; empty when it has none
/// or cannot be read.
pub(crate) async fn definitions(core: &Core, root: PathBuf) -> Map<String, Value> {
    let Ok(path) = RelPath::parse(FILE) else {
        return Map::new();
    };
    let Ok(file) = core.fs_service().read_file(root, path).await else {
        return Map::new();
    };
    // The trust card lists no bigger file (it says it could not be read):
    // none of it may turn on.
    if file.size > MAX_FILE_BYTES {
        return Map::new();
    }
    let FileBody::Text { text } = file.body else {
        return Map::new();
    };
    match serde_json::from_str::<Value>(&text) {
        Ok(Value::Object(mut json)) => match json.remove("mcpServers") {
            Some(Value::Object(servers)) => servers,
            _ => Map::new(),
        },
        _ => Map::new(),
    }
}

/// The definition as Ovra pins and compares it.
fn compact(definition: &Value) -> String {
    definition.to_string()
}

/// Why Ovra does not give this server to agents, in words; `None` if it can.
pub(crate) fn blocked(name: &str, definition: &Value) -> Option<String> {
    blocked_with(name, definition, false)
}

/// [`blocked`], where `own` (a server of the person's own account,
/// `docs/specs/person-env.md`) may name variables of their environment:
/// Claude fills them in from the session's, as in their own sessions.
fn blocked_with(name: &str, definition: &Value, own: bool) -> Option<String> {
    // `__` separates the server from the tool in `mcp__<server>__<tool>`.
    if !plain(name) || name.len() > MAX_NAME || name.contains("__") {
        return Some(
            "Ovra gives agents only servers named with letters, digits, - and single _.".into(),
        );
    }
    // Its tools would look like Ovra's own (`mcp__ovra__...`).
    if name.to_ascii_lowercase().starts_with(IDE_SERVER) {
        return Some("Names that start with ovra are kept for Ovra's own tools.".into());
    }
    // Its tools would look like an extension's (`mcp__ext_<id>__...`).
    if name
        .to_ascii_lowercase()
        .starts_with(crate::ext::agent_side::SERVER_PREFIX)
    {
        return Some("Names that start with ext_ are kept for extensions' tools.".into());
    }
    let Some(server) = definition.as_object() else {
        return Some("Not a server definition.".into());
    };
    if server.get("disabled").and_then(Value::as_bool) == Some(true)
        || server.get("enabled").and_then(Value::as_bool) == Some(false)
    {
        return Some("Turned off in this file.".into());
    }
    let names = variables(&compact(definition));
    if !own && !names.is_empty() {
        return Some(format!(
            "Needs {} from your environment, which Ovra does not give agents yet.",
            names.join(", ")
        ));
    }
    let text = |key: &str| server.get(key).and_then(Value::as_str);
    match kind(definition) {
        Some(Kind::Stdio) if text("command").is_some_and(|c| !c.trim().is_empty()) => None,
        Some(Kind::Remote) if own && text("url").is_some() => None,
        Some(Kind::Remote) => match text("url").map(host) {
            Some(Ok(_)) => None,
            Some(Err(why)) => Some(why.into()),
            None => Some("Has no url.".into()),
        },
        _ => Some("Ovra cannot run this kind of server.".into()),
    }
}

/// Letters, digits, `-` and `_`, and something.
fn plain(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

#[derive(Debug, PartialEq, Eq)]
enum Kind {
    /// A command Claude starts inside the session's sandbox.
    Stdio,
    /// An `http` or `sse` server Claude reaches at its `url`.
    Remote,
}

/// How Claude reaches the server, as it reads `type`: stdio without one
/// when there is a `command`, else `http`. `None` for any other kind.
fn kind(definition: &Value) -> Option<Kind> {
    let server = definition.as_object()?;
    match server.get("type") {
        None if server.contains_key("command") => Some(Kind::Stdio),
        None => Some(Kind::Remote),
        Some(Value::String(t)) if t == "stdio" => Some(Kind::Stdio),
        Some(Value::String(t)) if t == "http" || t == "sse" => Some(Kind::Remote),
        Some(_) => None,
    }
}

/// The host a remote server reaches, as the allowlist keeps it; none for
/// a stdio server, whatever else its definition says.
fn server_host(definition: &Value) -> Option<AllowedHost> {
    if kind(definition) != Some(Kind::Remote) {
        return None;
    }
    host(definition.get("url")?.as_str()?).ok()
}

/// The names in `${NAME}` and `${NAME:-default}`, in order, once each.
fn variables(text: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for part in text.split("${").skip(1) {
        let name: String = part
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        let name = if name.is_empty() {
            "a variable".into()
        } else {
            name
        };
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

/// An HTTPS URL's host and port as the allowlist keeps them.
pub(super) fn host(url: &str) -> Result<AllowedHost, &'static str> {
    let rest = url
        .trim()
        .strip_prefix("https://")
        .ok_or("Ovra reaches servers over HTTPS only.")?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.contains('@') {
        return Err("Ovra does not pass a name and password in the url.");
    }
    let (name, port) = match authority.strip_prefix('[') {
        Some(rest) => {
            let (ip, after) = rest.split_once(']').ok_or("The url's host is not valid.")?;
            (ip, after.strip_prefix(':'))
        }
        None => match authority.split_once(':') {
            Some((name, port)) => (name, Some(port)),
            None => (authority, None),
        },
    };
    let port = match port {
        Some(port) => Some(
            port.parse::<u16>()
                .map_err(|_| "The url's port is not a number.")?,
        ),
        None => None,
    }
    .filter(|p| *p != 443);
    let host =
        crate::netproxy::parse_host(name).map_err(|_| "The url's host cannot be reached.")?;
    Ok(AllowedHost { host, port })
}

/// What the catalog shows for the server `name` of `.mcp.json`.
pub(crate) fn server_use(name: &str, definition: &Value, pins: &ServerPins) -> ServerUse {
    let pin = pins.servers.get(name);
    let blocked = blocked(name, definition);
    let same = pin.is_some_and(|p| p.definition == compact(definition));
    ServerUse {
        on: same && blocked.is_none(),
        changed: pin.is_some() && !same,
        host: server_host(definition).map(|h| match h.port {
            Some(port) => format!("{}:{port}", h.host),
            None => h.host,
        }),
        blocked,
        tools: pin
            .filter(|_| same)
            .map(|p| {
                p.tools
                    .iter()
                    .map(|t| ServerTool {
                        name: t.clone(),
                        on: !p.tools_off.contains(t),
                    })
                    .collect()
            })
            .unwrap_or_default(),
    }
}

/// The servers a session of `project` gets: those turned on and unchanged.
pub(crate) async fn for_session(core: &Core, project: &ProjectId) -> Vec<ProjectServer> {
    let Ok(pins) = core.project_store().servers(project) else {
        return Vec::new();
    };
    if pins.servers.is_empty() {
        return Vec::new();
    }
    let Ok(root) = core.root(project) else {
        return Vec::new();
    };
    let current = definitions(core, root).await;
    pins.servers
        .iter()
        .filter_map(|(name, pin)| {
            let definition = current.get(name)?;
            (compact(definition) == pin.definition && blocked(name, definition).is_none()).then(
                || ProjectServer {
                    name: name.clone(),
                    definition: definition.clone(),
                    tools_off: pin.tools_off.clone(),
                },
            )
        })
        .collect()
}

/// The servers of the person's own Claude account a session of `project`
/// gets (`docs/specs/person-env.md`): those Ovra can pass, but not those
/// turned off here or named like one of `taken` (the project's, which
/// win). Where this computer has a working sandbox, only those the person
/// turned on here, as they were then ([`own_on`]). `config_dir` is the
/// folder of the account the session runs with.
pub(crate) async fn own_for_session(
    core: &Core,
    project: &ProjectId,
    config_dir: Option<PathBuf>,
    taken: &[ProjectServer],
) -> Vec<ProjectServer> {
    let pins = core.project_store().servers(project).unwrap_or_default();
    let Ok(root) = core.root(project) else {
        return Vec::new();
    };
    let pinned = pinned_here(core);
    core.agents_ctx()
        .runtime
        .own_servers(config_dir, root)
        .await
        .into_iter()
        .filter(|s| {
            own_on(&pins, &s.name, &s.definition, pinned)
                && !taken.iter().any(|t| t.name == s.name)
                && blocked_with(&s.name, &s.definition, true).is_none()
        })
        .map(|s| ProjectServer {
            name: s.name,
            definition: s.definition,
            tools_off: Vec::new(),
        })
        .collect()
}

/// Whether own servers wait for the person's press here: this computer has
/// a working sandbox, whose sessions may write Claude's state file
/// (Linux), so a server a sandboxed task wrote there must not load in later
/// tasks, which may run outside it. Without one, agents already run as the
/// person and own servers load as in Claude Code.
fn pinned_here(core: &Core) -> bool {
    core.sandbox()
        .is_some_and(|s| matches!(s.status(), crate::services::SandboxStatus::Available { .. }))
}

/// Whether one of the person's own servers is on in a project: not turned
/// off, and where `pinned`, turned on as it is now.
fn own_on(pins: &ServerPins, name: &str, definition: &Value, pinned: bool) -> bool {
    !pins.own_off.contains(name) && (!pinned || pins.own_on.get(name) == Some(&compact(definition)))
}

/// The person's own servers for sessions of `project`, from the account
/// they run with; none when it cannot be told.
async fn own(core: &Core, project: &ProjectId) -> Vec<crate::services::OwnServer> {
    let Ok(root) = core.root(project) else {
        return Vec::new();
    };
    let Ok(settings) = core.project_store().agent_settings() else {
        return Vec::new();
    };
    let Ok(chosen) = crate::agents::accounts::choose(&settings, project, None) else {
        return Vec::new();
    };
    core.agents_ctx()
        .runtime
        .own_servers(chosen.config_dir.map(PathBuf::from), root)
        .await
}

/// What Skills and instructions, Personal, lists of the person's own
/// servers: each with whether sessions here get it.
pub(crate) async fn own_items(
    core: &Core,
    project: &ProjectId,
) -> Vec<crate::protocol::catalog::CatalogItem> {
    use crate::protocol::agents::AgentKind;
    use crate::protocol::catalog::{CatalogField, CatalogKind, Loads};
    let pins = core.project_store().servers(project).unwrap_or_default();
    let pinned = pinned_here(core);
    own(core, project)
        .await
        .into_iter()
        .map(|s| {
            let blocked = blocked_with(&s.name, &s.definition, true);
            let mut item = super::item(
                CatalogKind::McpServer,
                s.name.clone(),
                ".claude.json",
                vec![AgentKind::Claude],
                Loads::Always,
            );
            item.description = describe(&s.definition);
            if s.local {
                item.fields.push(CatalogField {
                    name: "scope".into(),
                    value: "this project".into(),
                });
            }
            let on = own_on(&pins, &s.name, &s.definition, pinned);
            item.server = Some(ServerUse {
                on: blocked.is_none() && on,
                // Turned on as it was then; it changed since.
                changed: pinned && !on && pins.own_on.contains_key(&s.name),
                blocked,
                ..ServerUse::default()
            });
            item
        })
        .collect()
}

/// The command, or the url's scheme, host, port and path, without the rest
/// of the definition: its arguments, variables, headers, the url's user
/// and query may hold keys.
fn describe(definition: &Value) -> Option<String> {
    let text = |key: &str| definition.get(key).and_then(Value::as_str);
    if let Some(url) = text("url") {
        let (scheme, rest) = url.split_once("://").unwrap_or(("", url));
        // A user part may hold `/`, `?` or `#` unescaped: cut it first.
        let rest = rest.rsplit_once('@').map_or(rest, |(_, after)| after);
        let rest = rest.split(['?', '#']).next().unwrap_or_default();
        let (host, path) = match rest.find('/') {
            Some(at) => rest.split_at(at),
            None => (rest, ""),
        };
        return Some(if scheme.is_empty() {
            format!("{host}{path}")
        } else {
            format!("{scheme}://{host}{path}")
        });
    }
    text("command").map(str::to_owned)
}

/// Turns one of the person's own servers on or off for sessions of
/// `project`. On keeps its definition as it is now (see [`own_on`]);
/// `not_found` when the account has no such server.
pub(crate) async fn set_own(
    core: &Core,
    project: &ProjectId,
    name: &str,
    on: bool,
) -> Result<(), ProtocolError> {
    let definition = if on {
        let found = own(core, project).await;
        let Some(server) = found.into_iter().find(|s| s.name == name) else {
            return Err(ProtocolError::new(
                ErrorCode::NotFound,
                "your Claude account has no such server",
            ));
        };
        Some(compact(&server.definition))
    } else {
        None
    };
    let _held = pins_held();
    let store = core.project_store();
    let mut pins = store.servers(project)?;
    match definition {
        Some(definition) => {
            pins.own_off.remove(name);
            pins.own_on.insert(name.to_owned(), definition);
        }
        None => {
            pins.own_on.remove(name);
            pins.own_off.insert(name.to_owned());
        }
    }
    store.set_servers(project, &pins)
}

/// Turns the server `name` on or off. On pins its definition and puts its
/// host on the allowlist unless the list has it already; the host Ovra
/// added comes off again with the server, unless another turned-on server
/// still reaches it, which then keeps it.
pub(crate) async fn set_server(
    core: &Core,
    project: &ProjectId,
    name: &str,
    on: bool,
) -> Result<(), ProtocolError> {
    set_server_as(core, project, name, on, None).await
}

/// [`set_server`], turning on only when the server is `expected` as read
/// right now, so what is pinned is what the person's press was for.
pub(crate) async fn set_server_as(
    core: &Core,
    project: &ProjectId,
    name: &str,
    on: bool,
    expected: Option<&Value>,
) -> Result<(), ProtocolError> {
    let current = definitions(core, core.root(project)?).await;
    let definition = current.get(name);
    if on {
        let definition = definition.ok_or_else(|| {
            ProtocolError::new(ErrorCode::NotFound, format!("{FILE} has no server {name}"))
        })?;
        if expected.is_some_and(|e| e != definition) {
            return Err(ProtocolError::new(
                ErrorCode::Conflict,
                format!("{FILE}'s server {name} changed meanwhile: look at it in Skills and tools"),
            ));
        }
        if let Some(why) = blocked(name, definition) {
            return Err(ProtocolError::new(ErrorCode::BadRequest, why));
        }
    }
    let store = core.project_store();
    let _held = pins_held();
    let mut pins = store.servers(project)?;
    let old = pins.servers.remove(name);
    if !on && old.is_none() {
        return Ok(());
    }
    let old = old.unwrap_or_default();
    let wanted = definition.filter(|_| on).and_then(server_host);
    let mut added = old.added_host.clone();
    let mut release = None;
    if added.is_some() && added != wanted {
        release = added
            .take()
            .filter(|host| !hand_over(&mut pins, &current, host));
    }
    let mut add = None;
    if let Some(wanted) = wanted
        && added.is_none()
        && !store.allowlist(project)?.hosts.contains(&wanted)
    {
        added = Some(wanted.clone());
        add = Some(wanted);
    }
    if let Some(definition) = definition.filter(|_| on) {
        // A changed server's old tools may be gone; its choices stay for those that are not.
        pins.servers.insert(
            name.to_owned(),
            ServerPin {
                definition: compact(definition),
                tools: old.tools,
                tools_off: old.tools_off,
                added_host: added,
            },
        );
    }
    // The pin first: a host Ovra adds is always one it knows it added.
    store.set_servers(project, &pins)?;
    if add.is_some() || release.is_some() {
        change_hosts(core, project, |hosts| {
            hosts.retain(|h| Some(h) != release.as_ref());
            hosts.extend(add);
        })?;
    }
    Ok(())
}

/// Trusting the project turned on what its trust card listed as added
/// (all of it on a first trust): of `.mcp.json`, the servers `added` names
/// that Ovra can give agents and that are not on as they are, pinned as
/// `reviewed`, the definitions read before the trust was checked against
/// the fingerprint the person reviewed. One that changed since is left
/// off: the trust card asks about the change. A server whose line did not
/// change stays as it was, so one turned off by hand stays off.
pub(crate) async fn trusted(
    core: &Core,
    project: &ProjectId,
    reviewed: &Map<String, Value>,
    added: &[String],
) {
    let pins = core.project_store().servers(project).unwrap_or_default();
    for (name, definition) in reviewed {
        let on = pins
            .servers
            .get(name)
            .is_some_and(|p| p.definition == compact(definition));
        if on || !added.contains(name) || blocked(name, definition).is_some() {
            continue;
        }
        if let Err(e) = set_server_as(core, project, name, true, Some(definition)).await {
            tracing::warn!("{FILE}'s server {name} was not turned on with the trust: {e:?}");
        }
    }
}

/// The names of the servers whose `.mcp.json` lines `now` lists and
/// `before` (the trust held until now, if any) did not: what the trust
/// card showed as added.
pub(crate) fn added(
    before: Option<&crate::protocol::agents::ProjectAgentConfig>,
    now: Option<&crate::protocol::agents::ProjectAgentConfig>,
) -> Vec<String> {
    use crate::protocol::agents::{ConfigKind, ProjectAgentConfig};
    let lines = |config: Option<&ProjectAgentConfig>| -> Vec<String> {
        config
            .into_iter()
            .flat_map(|c| &c.items)
            .filter(|i| i.kind == ConfigKind::Servers && i.path == FILE)
            .flat_map(|i| i.entries.clone())
            .collect()
    };
    let old = lines(before);
    lines(now)
        .into_iter()
        .filter(|line| !old.contains(line))
        .filter_map(|line| line.split_once(": ").map(|(name, _)| name.to_owned()))
        .collect()
}

/// The person stopped trusting the project: every server of its
/// `.mcp.json` goes off, its host off the allowlist with it.
pub(crate) async fn untrusted(core: &Core, project: &ProjectId) -> Result<(), ProtocolError> {
    let names: Vec<String> = core
        .project_store()
        .servers(project)?
        .servers
        .into_keys()
        .collect();
    for name in names {
        set_server(core, project, &name, false).await?;
    }
    Ok(())
}

/// Gives `host` to another turned-on server that reaches it now, which then
/// removes it in its turn; false when none does.
fn hand_over(pins: &mut ServerPins, current: &Map<String, Value>, host: &AllowedHost) -> bool {
    let other = pins.servers.iter_mut().find(|(name, pin)| {
        pin.added_host.is_none()
            && current.get(name.as_str()).and_then(server_host).as_ref() == Some(host)
    });
    match other {
        Some((_, pin)) => {
            pin.added_host = Some(host.clone());
            true
        }
        None => false,
    }
}

pub(crate) fn set_tool(
    core: &Core,
    project: &ProjectId,
    server: &str,
    tool: &str,
    on: bool,
) -> Result<(), ProtocolError> {
    let store = core.project_store();
    let _held = pins_held();
    let mut pins = store.servers(project)?;
    let pin = pins.servers.get_mut(server).ok_or_else(|| {
        ProtocolError::new(ErrorCode::NotFound, format!("{server} is not turned on"))
    })?;
    if !pin.tools.iter().any(|t| t == tool) {
        return Err(ProtocolError::new(
            ErrorCode::NotFound,
            format!("{server} has no tool {tool}"),
        ));
    }
    pin.tools_off.retain(|t| t != tool);
    if !on {
        pin.tools_off.push(tool.to_owned());
    }
    store.set_servers(project, &pins)
}

/// A session listed its tools (`mcp__<server>__<tool>`): each turned-on
/// server keeps its own, so the person can turn one off. Only plain names:
/// `--disallowedTools` splits at commas and spaces.
pub(crate) fn tools_listed(core: &Core, project: &ProjectId, tools: &[String]) {
    let store = core.project_store();
    let _held = pins_held();
    let Ok(mut pins) = store.servers(project) else {
        return;
    };
    let mut changed = false;
    for (name, pin) in &mut pins.servers {
        let prefix = format!("mcp__{name}__");
        let mut listed: Vec<String> = tools
            .iter()
            .filter_map(|t| t.strip_prefix(&prefix))
            .filter(|t| plain(t))
            .map(str::to_owned)
            .take(MAX_TOOLS)
            .collect();
        listed.sort();
        listed.dedup();
        if !listed.is_empty() && listed != pin.tools {
            pin.tools = listed;
            changed = true;
        }
    }
    if changed {
        // Best effort: the next session lists them again.
        let _ = store.set_servers(project, &pins);
    }
}

/// Changes the project's allowlist as `netproxy.set_allowlist` would.
fn change_hosts(
    core: &Core,
    project: &ProjectId,
    change: impl FnOnce(&mut Vec<AllowedHost>),
) -> Result<(), ProtocolError> {
    let mut allowlist = core.project_store().allowlist(project)?;
    change(&mut allowlist.hosts);
    crate::netproxy::replace(core, project, allowlist)
}
