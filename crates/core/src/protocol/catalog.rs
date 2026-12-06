//! `catalog.*`: what a project gives its agents, read from its own files:
//! rules files, skills, subagents, slash commands, hooks and MCP servers,
//! for Claude, Gemini and Codex. It only reads them; the files are opened
//! with `fs.read_file` like any other. The person turns the servers of
//! `.mcp.json` on for Ovra's agents one by one (`docs/specs/project-mcp.md`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::agents::AgentKind;
use super::fs::FileContent;
use super::netproxy::AllowedHost;
use super::projects::ProjectId;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum CatalogRequest {
    /// Everything the project's files give its agents, or with `personal`
    /// what the folder of the Claude account the project's sessions run
    /// with gives every session (`~/.claude`): its `CLAUDE.md`, skills,
    /// subagents, commands and hooks, paths relative to that folder.
    /// Answers `catalog.items`.
    #[serde(rename = "catalog.list")]
    List {
        project: ProjectId,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        personal: bool,
    },
    /// Reads one file of the account's folder of the kind `catalog.list`
    /// with `personal` lists: `CLAUDE.md`, `settings.json` (its hooks), a
    /// skill's files under `skills/`, Markdown under `agents/` and
    /// `commands/`. Nothing else in it, such as its login or transcripts,
    /// is ever reached. Answers `catalog.file`.
    #[serde(rename = "catalog.read_personal")]
    ReadPersonal { project: ProjectId, path: String },
    /// Writes one such file, only on the person's press. With `create`,
    /// refused with `conflict` when it is there already; otherwise, with
    /// `expected_mtime_ms`, refused with `conflict` when it changed since.
    /// Answers `catalog.written`.
    #[serde(rename = "catalog.write_personal")]
    WritePersonal {
        project: ProjectId,
        path: String,
        text: String,
        expected_mtime_ms: Option<u64>,
        #[serde(default)]
        create: bool,
    },
    /// Turns a server of the project's `.mcp.json` on or off for Ovra's
    /// agents. On pins its definition as written now; a server that needs
    /// what Ovra does not pass ([`ServerUse::blocked`]) is refused. Answers
    /// `ok`.
    /// With `personal`, a server of the person's own account
    /// (`~/.claude.json`) instead, which is on until turned off here.
    #[serde(rename = "catalog.set_server")]
    SetServer {
        project: ProjectId,
        name: String,
        on: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        personal: bool,
    },
    /// Turns one tool of a server that is on off or on again. Answers `ok`.
    #[serde(rename = "catalog.set_tool")]
    SetTool {
        project: ProjectId,
        server: String,
        tool: String,
        on: bool,
    },
    /// Turns an installed Claude plugin on or off for Ovra's agents in this
    /// project (`docs/specs/plugins.md`): off narrows one the person's own
    /// settings turn on, on widens to one they keep off. Answers `ok`.
    #[serde(rename = "catalog.set_plugin")]
    SetPlugin {
        project: ProjectId,
        id: String,
        on: bool,
    },
    /// Plugins of the marketplaces Ovra installs from whose name or
    /// description holds `query` (all for an empty one), at most a page.
    /// Answers `catalog.market`.
    #[serde(rename = "catalog.market")]
    Market { project: ProjectId, query: String },
    /// Installs a plugin of [`Market`](Self::Market) with the person's own
    /// `claude`, off in their settings and on here. Answers `ok`.
    /// `command` is the [`MarketPlugin::command`] the person saw: the press
    /// accepts that command and no other (`conflict` when it changed).
    #[serde(rename = "catalog.install")]
    Install {
        project: ProjectId,
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        command: Option<String>,
    },
    /// Adds a marketplace the project names ([`NamedMarketplace`]) to the
    /// person's `claude`. Answers `ok`.
    #[serde(rename = "catalog.add_marketplace")]
    /// `source` is the one the person saw; a different one is refused.
    AddMarketplace {
        project: ProjectId,
        name: String,
        source: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum CatalogResponse {
    #[serde(rename = "catalog.items")]
    Items(Catalog),
    #[serde(rename = "catalog.file")]
    File(FileContent),
    #[serde(rename = "catalog.written")]
    Written { mtime_ms: u64 },
    #[serde(rename = "catalog.market")]
    Market(Market),
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Catalog {
    /// By kind, then by path and name.
    pub items: Vec<CatalogItem>,
    /// The plugins the agents' own accounts have installed, by agent and
    /// name.
    #[serde(default)]
    pub plugins: Vec<Plugin>,
}

/// One installed plugin (Claude, Codex) or extension (Gemini).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plugin {
    pub agent: AgentKind,
    /// `name@marketplace` (Claude, Codex) or the extension's name (Gemini).
    pub id: String,
    pub name: String,
    pub marketplace: Option<String>,
    pub version: Option<String>,
    pub description: Option<String>,
    /// On in the person's own settings for the agent.
    pub yours: bool,
    pub brings: PluginBrings,
    /// It runs code by itself, outside any tool call the person decides:
    /// hooks, language servers or monitors, or files Ovra could not read
    /// well enough to tell.
    #[serde(default)]
    pub runs_code: bool,
    /// Why it may not load as listed: a manifest that could not be read.
    pub problem: Option<String>,
    /// What Ovra's agents get of it in this project; `None` for agents
    /// whose plugins Ovra cannot turn on or off yet.
    #[serde(default)]
    pub here: Option<PluginHere>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginBrings {
    pub skills: Vec<String>,
    /// With their `/`.
    pub commands: Vec<String>,
    pub subagents: Vec<String>,
    pub hooks: Vec<PluginHook>,
    pub servers: Vec<PluginServer>,
    /// The rest in words: language servers, commands put on `PATH`.
    pub other: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginHook {
    /// `PreToolUse`, `SessionStart`, ...
    pub event: String,
    pub matcher: Option<String>,
    /// The command it runs, or the prompt or URL of another kind of hook.
    pub command: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginServer {
    pub name: String,
    /// The command and arguments, or the URL.
    pub description: String,
    /// The host an HTTP server reaches.
    pub host: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginHere {
    /// Ovra's task sessions of this project get it.
    pub on: bool,
}

/// What [`CatalogRequest::Market`] found.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Market {
    pub plugins: Vec<MarketPlugin>,
    /// How many matched, of which `plugins` holds the first page.
    pub total: usize,
    /// Marketplaces the project names that the person's `claude` does not
    /// know yet; none until the person trusts the project.
    pub named: Vec<NamedMarketplace>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketPlugin {
    /// `name@marketplace`.
    pub id: String,
    pub name: String,
    pub marketplace: String,
    pub description: Option<String>,
    pub version: Option<String>,
    /// Where its files come from: a repository or package, as written.
    pub source: Option<String>,
    /// The command its install runs on this computer, as its marketplace
    /// declares it (`docs/specs/auto-level.md`, default 11).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    pub installed: bool,
    /// Why Ovra does not install it, in words.
    pub blocked: Option<String>,
}

/// A marketplace the project's `.claude/settings.json` names.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NamedMarketplace {
    pub name: String,
    /// `owner/repo` or the URL.
    pub source: String,
    /// Why Ovra does not add it, in words.
    pub blocked: Option<String>,
}

/// One rules file, skill, subagent, command, hook or server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogItem {
    pub kind: CatalogKind,
    /// What the agent calls it: `review`, `/ship`, `PreToolUse`, `CLAUDE.md`.
    pub name: String,
    /// What it says it is for: the frontmatter's `description`, a rules
    /// file's first line of text, a hook's command, a server's command.
    pub description: Option<String>,
    /// The file it is written in, relative to the project root.
    pub path: String,
    /// The agents that read it.
    pub agents: Vec<AgentKind>,
    pub loads: Loads,
    /// Its other settings, as written: frontmatter fields (`tools`,
    /// `model`), a hook's `matcher`, a server's `url`.
    pub fields: Vec<CatalogField>,
    /// A skill's other files (scripts, references), relative to the
    /// project root.
    pub files: Vec<String>,
    /// Why it may not work as written: a file that could not be read or
    /// parsed, a skill without a description.
    pub problem: Option<String>,
    /// For a server of `.mcp.json`: whether Ovra's agents get it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<ServerUse>,
}

/// Whether Ovra's agents get one server of `.mcp.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerUse {
    /// The person turned it on, and it is as it was then.
    pub on: bool,
    /// The person turned it on, but `.mcp.json` changed it since: it is off
    /// until they turn it on again.
    pub changed: bool,
    /// Why Ovra cannot give it to agents yet, in words; `None` if it can.
    pub blocked: Option<String>,
    /// The host it reaches, which turning it on adds to the project's
    /// netproxy allowlist.
    pub host: Option<String>,
    /// Its tools, as the last session that had it listed them.
    pub tools: Vec<ServerTool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerTool {
    /// The server's own name for it, without `mcp__<server>__`.
    pub name: String,
    pub on: bool,
}

/// The servers of a project's `.mcp.json` the person turned on, as Ovra
/// stores them (not sent over the wire).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerPins {
    pub servers: BTreeMap<String, ServerPin>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub plugins: PluginChoices,
    /// The person's own servers (`~/.claude.json`) turned off in this
    /// project; the others are on (`docs/specs/person-env.md`).
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub own_off: std::collections::BTreeSet<String>,
    /// The person's own servers turned on here, with their definition then
    /// as compact JSON: where the computer has a working sandbox, only
    /// these load, and only while unchanged.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub own_on: BTreeMap<String, String>,
}

fn is_default(choices: &PluginChoices) -> bool {
    *choices == PluginChoices::default()
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ServerPin {
    /// Its definition when it was turned on, as compact JSON: a session
    /// gets the server only while `.mcp.json` still says exactly this.
    pub definition: String,
    /// Its tools, as the last session that had it listed them.
    pub tools: Vec<String>,
    /// Tools the person turned off.
    pub tools_off: Vec<String>,
    /// The host Ovra added to the allowlist for it, removed with it.
    pub added_host: Option<AllowedHost>,
}

/// The installed Claude plugins the person turned on or off for Ovra's
/// agents in one project (`docs/specs/plugins.md`), stored with the
/// project's server pins.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PluginChoices {
    /// On in their own settings, off here.
    pub off: std::collections::BTreeSet<String>,
    /// Off in their own settings, on here.
    pub on: std::collections::BTreeSet<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CatalogKind {
    /// Instructions every session reads (`CLAUDE.md`, `AGENTS.md`, ...).
    Rules,
    /// A folder with a `SKILL.md`, which the agent uses when it fits.
    Skill,
    /// A helper agent with its own instructions and tools.
    Subagent,
    /// A prompt saved under a `/name`.
    Command,
    /// A command that runs on an agent event.
    Hook,
    /// An MCP server that gives the agent more tools.
    McpServer,
}

/// When Claude sessions in Ovra load it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Loads {
    /// In every session.
    Always,
    /// Only once the person trusts the project (`agents.project_config`).
    WhenTrusted,
    /// Never: Ovra gives agents its own tools only.
    NotInOvra,
    /// Up to the agent; Ovra does not decide it.
    Agent,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogField {
    pub name: String,
    pub value: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{Request, Response};

    #[test]
    fn wire_format_is_stable() {
        let item = CatalogItem {
            kind: CatalogKind::Skill,
            name: "release".into(),
            description: Some("Cuts a release".into()),
            path: ".claude/skills/release/SKILL.md".into(),
            agents: vec![AgentKind::Claude],
            loads: Loads::WhenTrusted,
            fields: vec![CatalogField {
                name: "allowed-tools".into(),
                value: "Bash".into(),
            }],
            files: vec![".claude/skills/release/run.sh".into()],
            problem: None,
            server: None,
        };
        let server = CatalogItem {
            kind: CatalogKind::McpServer,
            name: "docs".into(),
            description: Some("npx -y docs-server".into()),
            path: ".mcp.json".into(),
            agents: vec![AgentKind::Claude],
            loads: Loads::NotInOvra,
            fields: Vec::new(),
            files: Vec::new(),
            problem: None,
            server: Some(ServerUse {
                on: true,
                changed: false,
                blocked: None,
                host: None,
                tools: vec![ServerTool {
                    name: "search".into(),
                    on: false,
                }],
            }),
        };
        insta::assert_json_snapshot!(serde_json::json!({
            "request": Request::Catalog(CatalogRequest::List { project: ProjectId("p1".into()), personal: false }),
            "response": Response::Catalog(CatalogResponse::Items(Catalog { items: vec![item], plugins: Vec::new() })),
        }));
        insta::assert_json_snapshot!(
            "personal",
            serde_json::json!({
                "list": Request::Catalog(CatalogRequest::List { project: ProjectId("p1".into()), personal: true }),
                "read": Request::Catalog(CatalogRequest::ReadPersonal {
                    project: ProjectId("p1".into()),
                    path: "CLAUDE.md".into(),
                }),
                "write": Request::Catalog(CatalogRequest::WritePersonal {
                    project: ProjectId("p1".into()),
                    path: "skills/notes/SKILL.md".into(),
                    text: "Takes notes.".into(),
                    expected_mtime_ms: None,
                    create: true,
                }),
                "written": Response::Catalog(CatalogResponse::Written { mtime_ms: 7 }),
            })
        );
        insta::assert_json_snapshot!(
            "server_use",
            serde_json::json!({
                "set_server": Request::Catalog(CatalogRequest::SetServer {
                    project: ProjectId("p1".into()),
                    name: "docs".into(),
                    on: true,
                    personal: false,
                }),
                "set_tool": Request::Catalog(CatalogRequest::SetTool {
                    project: ProjectId("p1".into()),
                    server: "docs".into(),
                    tool: "search".into(),
                    on: false,
                }),
                "item": server,
            })
        );
        insta::assert_json_snapshot!(
            "plugins",
            serde_json::json!({
                "set_plugin": Request::Catalog(CatalogRequest::SetPlugin {
                    project: ProjectId("p1".into()),
                    id: "lint@acme".into(),
                    on: false,
                }),
                "market": Request::Catalog(CatalogRequest::Market {
                    project: ProjectId("p1".into()),
                    query: "lint".into(),
                }),
                "install": Request::Catalog(CatalogRequest::Install {
                    project: ProjectId("p1".into()),
                    id: "lint@acme".into(),
                    command: Some("make plugin".into()),
                }),
                "add_marketplace": Request::Catalog(CatalogRequest::AddMarketplace {
                    project: ProjectId("p1".into()),
                    name: "acme".into(),
                    source: "acme/plugins".into(),
                }),
                "plugin": Plugin {
                    agent: AgentKind::Claude,
                    id: "lint@acme".into(),
                    name: "lint".into(),
                    marketplace: Some("acme".into()),
                    version: Some("1.0.0".into()),
                    description: Some("Lints".into()),
                    yours: false,
                    brings: PluginBrings {
                        skills: vec!["fix".into()],
                        commands: vec!["/lint".into()],
                        subagents: Vec::new(),
                        hooks: vec![PluginHook {
                            event: "PostToolUse".into(),
                            matcher: Some("Edit".into()),
                            command: "npx lint".into(),
                        }],
                        servers: vec![PluginServer {
                            name: "docs".into(),
                            description: "https://docs.example.com/mcp".into(),
                            host: Some("docs.example.com".into()),
                        }],
                        other: Vec::new(),
                    },
                    runs_code: true,
                    problem: None,
                    here: Some(PluginHere { on: true }),
                },
                "market_response": Response::Catalog(CatalogResponse::Market(Market {
                    plugins: vec![MarketPlugin {
                        id: "lint@acme".into(),
                        name: "lint".into(),
                        marketplace: "acme".into(),
                        description: None,
                        version: None,
                        source: Some("acme/lint".into()),
                        command: Some("make plugin".into()),
                        installed: false,
                        blocked: None,
                    }],
                    total: 1,
                    named: vec![NamedMarketplace {
                        name: "acme".into(),
                        source: "acme/plugins".into(),
                        blocked: None,
                    }],
                })),
            })
        );
    }
}
