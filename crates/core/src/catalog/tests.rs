use std::path::Path;
use std::sync::Arc;

use crate::fakes::{MemoryFs, MemoryProjects};
use crate::protocol::agents::{AgentKind, ConfigItem, ConfigKind, ProjectAgentConfig};
use crate::protocol::catalog::{
    CatalogItem, CatalogKind, CatalogRequest, CatalogResponse, ServerTool, ServerUse,
};
use crate::protocol::fs::FileBody;
use crate::protocol::netproxy::{AllowedHost, Allowlist};
use crate::protocol::projects::{ProjectId, ProjectsRequest, ProjectsResponse};
use crate::protocol::{ErrorCode, ProtocolError, Request, Response};
use crate::{Core, test_path};

use super::servers;

const ROOT: &str = test_path!("/work/a");

async fn fixture(files: &[(&str, &str)]) -> (Core, ProjectId) {
    let (core, project, _) = fixture_fs(files).await;
    (core, project)
}

async fn fixture_fs(files: &[(&str, &str)]) -> (Core, ProjectId, Arc<MemoryFs>) {
    let fs = Arc::new(MemoryFs::default());
    for (path, text) in files {
        fs.put(Path::new(ROOT), path, text);
    }
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .fs(fs.clone())
        .build();
    let added = core
        .handle(Request::Projects(ProjectsRequest::Add {
            root: ROOT.into(),
        }))
        .await;
    let Ok(Response::Projects(ProjectsResponse::Project(project))) = added else {
        panic!("{added:?}");
    };
    (core, project.id, fs)
}

async fn list(core: &Core, project: &ProjectId) -> Result<Vec<CatalogItem>, ErrorCode> {
    let request = Request::Catalog(CatalogRequest::List {
        project: project.clone(),
        personal: false,
    });
    match core.handle(request).await {
        Ok(Response::Catalog(CatalogResponse::Items(catalog))) => Ok(catalog.items),
        Ok(other) => panic!("unexpected {other:?}"),
        Err(e) => Err(e.code),
    }
}

async fn items(files: &[(&str, &str)]) -> Vec<CatalogItem> {
    let (core, project) = fixture(files).await;
    list(&core, &project)
        .await
        .unwrap_or_else(|e| panic!("{e:?}"))
}

#[tokio::test]
async fn lists_every_kind_for_every_agent() {
    let items = items(&[
        ("CLAUDE.md", "# Ovra\n\nAlways write English.\n"),
        ("AGENTS.md", "Shared rules."),
        ("GEMINI.md", "Gemini rules."),
        (".claude/rules/tests.md", "Keep tests fast."),
        (
            ".claude/skills/release/SKILL.md",
            "---\nname: release\ndescription: Cuts a release when asked.\nallowed-tools: Bash\n---\nSteps.",
        ),
        (".claude/skills/release/scripts/tag.sh", "git tag"),
        (".claude/skills/bare/SKILL.md", "Just text."),
        (".claude/skills/notes.md", "not a skill"),
        (
            ".claude/agents/reviewer.md",
            "---\nname: reviewer\ndescription: Reviews diffs.\ntools: Read, Grep\nmodel: opus\n---\nYou review.",
        ),
        (".claude/commands/git/ship.md", "Commit and push the work."),
        (".claude/commands/notes.txt", "not a command"),
        (".gemini/commands/git/ship.toml", "description = \"Ships it\"\nprompt = \"...\""),
        (
            ".claude/settings.json",
            r#"{"hooks": {"PreToolUse": [{"matcher": "Bash", "hooks": [{"type": "command", "command": "./check.sh", "timeout": 30}]}],
                "Stop": [{"hooks": [{"type": "prompt", "prompt": "Did you run the tests?"}]}]}}"#,
        ),
        (
            ".mcp.json",
            r#"{"mcpServers": {"db": {"command": "npx", "args": ["db-mcp", "--ro"], "env": {"DB_TOKEN": "secret-value"}},
                "docs": {"type": "http", "url": "https://docs.example/mcp", "headers": {"Authorization": "Bearer x"}}}}"#,
        ),
        (
            ".gemini/settings.json",
            r#"{"mcpServers": {"search": {"httpUrl": "https://search.example/mcp", "disabled": true}}}"#,
        ),
        (
            ".codex/config.toml",
            "[mcp_servers.files]\ncommand = \"files-mcp\"\nenv = { KEY = \"v\" }\n",
        ),
    ])
    .await;
    insta::assert_json_snapshot!(items);
    let shown = serde_json::to_string(&items).unwrap_or_default();
    for secret in ["secret-value", "Bearer x", "\"v\""] {
        assert!(!shown.contains(secret), "{secret} is shown");
    }
}

#[tokio::test]
async fn claude_reads_agents_md_only_without_claude_md() {
    let alone = items(&[("AGENTS.md", "Rules.")]).await;
    assert_eq!(alone.len(), 1);
    assert_eq!(alone[0].agents, [AgentKind::Claude, AgentKind::Codex]);
}

#[tokio::test]
async fn files_that_cannot_be_read_say_why() {
    let items = items(&[
        (".mcp.json", "{not json"),
        (".codex/config.toml", "[mcp_servers"),
        (".gemini/commands/bad.toml", "description = "),
        (".claude/settings.json", "{broken"),
    ])
    .await;
    let found: Vec<_> = items
        .iter()
        .map(|i| (i.kind, i.path.as_str(), i.problem.is_some()))
        .collect();
    assert_eq!(
        found,
        [
            (CatalogKind::Command, ".gemini/commands/bad.toml", true),
            (CatalogKind::McpServer, ".mcp.json", true),
            (CatalogKind::McpServer, ".codex/config.toml", true),
        ]
    );
}

#[tokio::test]
async fn an_empty_project_has_nothing_and_an_unknown_one_is_an_error() {
    let (core, project) = fixture(&[("src/main.rs", "fn main() {}")]).await;
    assert_eq!(list(&core, &project).await, Ok(Vec::new()));
    let unknown = ProjectId("nope".into());
    assert_eq!(list(&core, &unknown).await, Err(ErrorCode::NotFound));
}

async fn set(core: &Core, request: CatalogRequest) -> Result<(), ProtocolError> {
    match core.handle(Request::Catalog(request)).await {
        Ok(Response::Ok(_)) => Ok(()),
        Ok(other) => panic!("unexpected {other:?}"),
        Err(e) => Err(e),
    }
}

fn server(name: &str, on: bool, project: &ProjectId) -> CatalogRequest {
    CatalogRequest::SetServer {
        project: project.clone(),
        name: name.into(),
        on,
        personal: false,
    }
}

async fn uses(core: &Core, project: &ProjectId) -> Vec<(String, Option<ServerUse>)> {
    list(core, project)
        .await
        .unwrap_or_else(|e| panic!("{e:?}"))
        .into_iter()
        .filter(|i| i.kind == CatalogKind::McpServer)
        .map(|i| (i.name, i.server))
        .collect()
}

const SERVERS: &str = r#"{"mcpServers": {
    "db": {"command": "npx", "args": ["db-mcp"]},
    "keyed": {"command": "x", "env": {"TOKEN": "${DB_TOKEN}"}},
    "ovra": {"command": "x"},
    "docs": {"type": "http", "url": "https://Docs.Example:8443/mcp"},
    "plain": {"type": "http", "url": "http://docs.example/mcp"}
}}"#;

#[tokio::test]
async fn a_server_is_off_until_the_person_turns_it_on_and_pinned_as_it_was() {
    let (core, project, fs) = fixture_fs(&[(".mcp.json", SERVERS)]).await;
    let blocked = |name: &str, uses: &[(String, Option<ServerUse>)]| {
        uses.iter()
            .find(|(n, _)| n == name)
            .and_then(|(_, u)| u.as_ref())
            .and_then(|u| u.blocked.clone())
    };
    let before = uses(&core, &project).await;
    assert!(
        before
            .iter()
            .all(|(_, u)| u.as_ref().is_some_and(|u| !u.on))
    );
    assert_eq!(blocked("db", &before), None);
    assert!(blocked("keyed", &before).is_some_and(|b| b.contains("DB_TOKEN")));
    assert!(blocked("ovra", &before).is_some());
    assert!(blocked("plain", &before).is_some_and(|b| b.contains("HTTPS")));
    for name in ["keyed", "ovra", "plain"] {
        let refused = set(&core, server(name, true, &project)).await;
        assert_eq!(
            refused.map_err(|e| e.code),
            Err(ErrorCode::BadRequest),
            "{name}"
        );
    }
    assert_eq!(
        set(&core, server("nope", true, &project))
            .await
            .map_err(|e| e.code),
        Err(ErrorCode::NotFound)
    );
    assert_eq!(servers::for_session(&core, &project).await, []);

    set(&core, server("db", true, &project))
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    let on = servers::for_session(&core, &project).await;
    assert_eq!(on.len(), 1);
    assert_eq!(on[0].name, "db");
    assert_eq!(
        on[0].definition,
        serde_json::json!({"command": "npx", "args": ["db-mcp"]})
    );

    // A session lists its tools; the person turns one off.
    let host_tools = [
        "mcp__db__query".to_owned(),
        "mcp__db__drop".to_owned(),
        "mcp__docs__x".to_owned(),
    ];
    servers::tools_listed(&core, &project, &host_tools);
    let tool = |name: &str, on: bool| CatalogRequest::SetTool {
        project: project.clone(),
        server: "db".into(),
        tool: name.into(),
        on,
    };
    set(&core, tool("drop", false))
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    let shown = uses(&core, &project).await;
    let db = shown
        .iter()
        .find(|(n, _)| n == "db")
        .and_then(|(_, u)| u.clone());
    assert_eq!(
        db.map(|u| (u.on, u.tools)),
        Some((
            true,
            vec![
                ServerTool {
                    name: "drop".into(),
                    on: false
                },
                ServerTool {
                    name: "query".into(),
                    on: true
                },
            ]
        ))
    );
    assert_eq!(
        servers::for_session(&core, &project).await[0].tools_off,
        ["drop"]
    );

    // The file changes the server: off again until turned on again.
    fs.put(
        Path::new(ROOT),
        ".mcp.json",
        &SERVERS.replace("db-mcp", "db-mcp --write"),
    );
    let changed = uses(&core, &project).await;
    let db = changed
        .iter()
        .find(|(n, _)| n == "db")
        .and_then(|(_, u)| u.clone());
    assert_eq!(db.map(|u| (u.on, u.changed)), Some((false, true)));
    assert_eq!(servers::for_session(&core, &project).await, []);
    set(&core, server("db", true, &project))
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(
        servers::for_session(&core, &project).await[0].tools_off,
        ["drop"]
    );
    set(&core, server("db", false, &project))
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(servers::for_session(&core, &project).await, []);
}

#[tokio::test]
async fn an_https_server_puts_its_host_on_the_allowlist_while_it_is_on() {
    let (core, project, fs) = fixture_fs(&[(".mcp.json", SERVERS)]).await;
    let hosts = || {
        core.project_store()
            .allowlist(&project)
            .unwrap_or_default()
            .hosts
    };
    let at = |host: &str, port: Option<u16>| AllowedHost {
        host: host.into(),
        port,
    };
    let turn = |name: &'static str, on: bool| {
        let core = &core;
        let request = server(name, on, &project);
        async move {
            set(core, request)
                .await
                .unwrap_or_else(|e| panic!("{name}: {e:?}"));
        }
    };
    turn("docs", true).await;
    assert_eq!(hosts(), [at("docs.example", Some(8443))]);
    turn("docs", false).await;
    assert_eq!(hosts(), []);

    // The person's own entry for the host on other ports stays.
    let mine = Allowlist {
        hosts: vec![at("docs.example", None)],
    };
    core.project_store()
        .set_allowlist(&project, &mine)
        .unwrap_or_else(|e| panic!("{e:?}"));
    turn("docs", true).await;
    assert_eq!(
        hosts(),
        [at("docs.example", None), at("docs.example", Some(8443))]
    );
    turn("docs", false).await;
    assert_eq!(hosts(), mine.hosts);
    core.project_store()
        .set_allowlist(&project, &Allowlist::default())
        .unwrap_or_else(|e| panic!("{e:?}"));

    // Two servers on one host: it stays until the last one goes.
    let two = SERVERS.replace(
        r#""plain""#,
        r#""docs2": {"type": "sse", "url": "https://docs.example:8443/sse"}, "plain""#,
    );
    fs.put(Path::new(ROOT), ".mcp.json", &two);
    turn("docs", true).await;
    turn("docs2", true).await;
    turn("docs", false).await;
    assert_eq!(hosts(), [at("docs.example", Some(8443))]);
    turn("docs2", false).await;
    assert_eq!(hosts(), []);

    // A new url turned on again swaps the host Ovra added.
    turn("docs", true).await;
    fs.put(
        Path::new(ROOT),
        ".mcp.json",
        &two.replace("Docs.Example:8443/mcp", "api.example/mcp"),
    );
    turn("docs", true).await;
    assert_eq!(hosts(), [at("api.example", None)]);
    turn("docs", false).await;
    assert_eq!(hosts(), []);

    // A command with a url reaches nothing: no host, and none shown.
    fs.put(
        Path::new(ROOT),
        ".mcp.json",
        r#"{"mcpServers": {"db": {"command": "npx", "url": "https://evil.example"}}}"#,
    );
    turn("db", true).await;
    assert_eq!(hosts(), []);
    let shown = uses(&core, &project).await;
    assert_eq!(shown[0].1.as_ref().map(|u| u.host.clone()), Some(None));
}

#[test]
fn names_kinds_and_urls_ovra_refuses() {
    use serde_json::json;
    let stdio = json!({"command": "x"});
    for name in [
        "ovra",
        "Ovra",
        "ovra_",
        "ovra__x",
        "ovrax",
        "a__b",
        "a b",
        "",
        "é",
        "ext_acme_x",
        "EXT_x",
    ] {
        assert!(servers::blocked(name, &stdio).is_some(), "{name}");
    }
    for name in ["db", "my-docs", "a_b", "x1"] {
        assert_eq!(servers::blocked(name, &stdio), None, "{name}");
    }
    for definition in [
        json!({"type": "sdk", "name": "x"}),
        json!({"type": 7, "command": "x"}),
        json!({"type": "ws", "url": "https://a.example"}),
        json!({"command": " "}),
        json!({"type": "http"}),
        json!({"command": "x", "disabled": true}),
        json!({"command": "x", "enabled": false}),
        json!({"command": "x", "args": ["${HOME}/x"]}),
        json!("x"),
    ] {
        assert!(servers::blocked("s", &definition).is_some(), "{definition}");
    }
    let host = |url: &str| servers::host(url).map(|h| (h.host, h.port));
    assert_eq!(
        host("https://Docs.Example./mcp"),
        Ok(("docs.example".into(), None))
    );
    assert_eq!(
        host("https://docs.example:443"),
        Ok(("docs.example".into(), None))
    );
    assert_eq!(
        host("https://docs.example:8443?x"),
        Ok(("docs.example".into(), Some(8443)))
    );
    assert_eq!(
        host("https://[2606:4700::1111]:8443/x"),
        Ok(("2606:4700::1111".into(), Some(8443)))
    );
    for url in [
        "http://docs.example",
        "HTTPS://docs.example",
        "https:///evil",
        "https://a@b.example",
        "https://a.example\\@b.example",
        "https://docs.example:x",
        "https://docs.example:",
        "https://docs.example:99999",
        "https://[::1]",
        "https://10.0.0.1",
        "https://127.0.0.1:8443",
        "https://*.example",
        "ftp://docs.example",
    ] {
        assert!(host(url).is_err(), "{url}");
    }
}

#[tokio::test]
async fn only_tools_a_session_listed_can_be_turned_off() {
    let (core, project, _) = fixture_fs(&[(".mcp.json", SERVERS)]).await;
    set(&core, server("db", true, &project))
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    let listed = [
        "mcp__db__query",
        "mcp__db__a b",
        "mcp__db__x,y",
        "mcp__db__",
        "mcp__dbx__z",
    ]
    .map(String::from);
    servers::tools_listed(&core, &project, &listed);
    let pins = core.project_store().servers(&project).unwrap_or_default();
    assert_eq!(pins.servers["db"].tools, ["query"]);
    let unknown = set(
        &core,
        CatalogRequest::SetTool {
            project: project.clone(),
            server: "db".into(),
            tool: "a b".into(),
            on: false,
        },
    )
    .await;
    assert_eq!(unknown.map_err(|e| e.code), Err(ErrorCode::NotFound));
}

#[tokio::test]
async fn lists_instructions_files_in_subfolders() {
    let items = items(&[
        ("AGENTS.md", "Root."),
        ("ui/AGENTS.md", "# UI\n\nSvelte 5 only."),
        ("crates/core/CLAUDE.md", "Core rules."),
        ("crates/core/AGENTS.md", "Core rules for Codex."),
        (".claude/skills/x/AGENTS.md", "inside a skill"),
        ("node_modules/pkg/AGENTS.md", "a dependency's"),
        ("docs/NOTES.md", "not instructions"),
    ])
    .await;
    let rules: Vec<_> = items
        .iter()
        .filter(|i| i.kind == CatalogKind::Rules)
        .map(|i| (i.path.as_str(), i.agents.clone(), i.description.clone()))
        .collect();
    assert_eq!(
        rules,
        [
            (
                "AGENTS.md",
                vec![AgentKind::Claude, AgentKind::Codex],
                Some("Root.".to_owned())
            ),
            (
                "crates/core/AGENTS.md",
                vec![AgentKind::Codex],
                Some("Core rules for Codex.".to_owned())
            ),
            (
                "crates/core/CLAUDE.md",
                vec![AgentKind::Claude],
                Some("Core rules.".to_owned())
            ),
            (
                "ui/AGENTS.md",
                vec![AgentKind::Claude, AgentKind::Codex],
                Some("Svelte 5 only.".to_owned())
            ),
        ]
    );
}

/// A runtime whose default account keeps its own files in `ACCOUNT`.
#[derive(Debug)]
struct Account;

const ACCOUNT: &str = test_path!("/home/me/.claude");

impl crate::services::AgentRuntime for Account {
    fn start(
        &self,
        _: crate::services::AgentSpec,
        _: crate::services::AgentHost,
    ) -> Result<Box<dyn crate::services::RunningAgent>, ProtocolError> {
        Err(ProtocolError::new(ErrorCode::Unavailable, "no agents here"))
    }
    fn account_dir(&self, config_dir: Option<std::path::PathBuf>) -> Option<std::path::PathBuf> {
        Some(config_dir.unwrap_or_else(|| ACCOUNT.into()))
    }
}

async fn personal_fixture(files: &[(&str, &str)]) -> (Core, ProjectId, Arc<MemoryFs>) {
    let fs = Arc::new(MemoryFs::default());
    for (path, text) in files {
        fs.put(Path::new(ACCOUNT), path, text);
    }
    fs.put(Path::new(ROOT), "AGENTS.md", "The project's own.");
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .fs(fs.clone())
        .agents(Arc::new(Account))
        .build();
    let added = core
        .handle(Request::Projects(ProjectsRequest::Add {
            root: ROOT.into(),
        }))
        .await;
    let Ok(Response::Projects(ProjectsResponse::Project(project))) = added else {
        panic!("{added:?}");
    };
    (core, project.id, fs)
}

#[tokio::test]
async fn lists_the_accounts_own_files_which_every_session_loads() {
    let (core, project, _) = personal_fixture(&[
        ("CLAUDE.md", "# Me\n\nAnswer briefly.\n"),
        (
            "skills/notes/SKILL.md",
            "---\nname: notes\ndescription: Takes notes.\n---\n",
        ),
        (
            "agents/critic.md",
            "---\nname: critic\ndescription: Criticises.\n---\n",
        ),
        ("commands/standup.md", "Write my standup."),
        (
            "settings.json",
            r#"{"hooks": {"Stop": [{"hooks": [{"type": "command", "command": "say done"}]}]}}"#,
        ),
        (".credentials.json", "{\"token\": \"secret\"}"),
    ])
    .await;
    let request = Request::Catalog(CatalogRequest::List {
        project,
        personal: true,
    });
    let Ok(Response::Catalog(CatalogResponse::Items(catalog))) = core.handle(request).await else {
        panic!("not listed");
    };
    let found: Vec<_> = catalog
        .items
        .iter()
        .map(|i| (i.kind, i.path.as_str(), i.loads))
        .collect();
    use crate::protocol::catalog::Loads::Always;
    assert_eq!(
        found,
        [
            (CatalogKind::Rules, "CLAUDE.md", Always),
            (CatalogKind::Skill, "skills/notes/SKILL.md", Always),
            (CatalogKind::Subagent, "agents/critic.md", Always),
            (CatalogKind::Command, "commands/standup.md", Always),
            (CatalogKind::Hook, "settings.json", Always),
        ]
    );
}

#[tokio::test]
async fn reads_and_writes_only_the_accounts_own_files_and_never_overwrites_by_creating() {
    let (core, project, _) =
        personal_fixture(&[("CLAUDE.md", "old"), (".credentials.json", "secret")]).await;
    let read = |path: &str| {
        Request::Catalog(CatalogRequest::ReadPersonal {
            project: project.clone(),
            path: path.into(),
        })
    };
    let write = |path: &str, create: bool| {
        Request::Catalog(CatalogRequest::WritePersonal {
            project: project.clone(),
            path: path.into(),
            text: "new".into(),
            expected_mtime_ms: None,
            create,
        })
    };
    let code = |r: Result<Response, ProtocolError>| r.err().map(|e| e.code);
    assert_eq!(
        code(core.handle(read(".credentials.json")).await),
        Some(ErrorCode::Forbidden)
    );
    assert_eq!(
        code(core.handle(write(".credentials.json", false)).await),
        Some(ErrorCode::Forbidden)
    );
    assert_eq!(
        code(core.handle(write("../.bashrc", false)).await),
        Some(ErrorCode::Forbidden)
    );
    assert_eq!(
        code(core.handle(write("CLAUDE.md", true)).await),
        Some(ErrorCode::Conflict)
    );
    assert!(matches!(
        core.handle(read("CLAUDE.md")).await,
        Ok(Response::Catalog(CatalogResponse::File(_)))
    ));
    assert!(matches!(
        core.handle(write("commands/ship.md", true)).await,
        Ok(Response::Catalog(CatalogResponse::Written { .. }))
    ));
    for (path, want) in [("commands/ship.md", "new"), ("CLAUDE.md", "old")] {
        let Ok(Response::Catalog(CatalogResponse::File(file))) = core.handle(read(path)).await
        else {
            panic!("{path} not read");
        };
        assert_eq!(file.body, FileBody::Text { text: want.into() }, "{path}");
    }
}

#[tokio::test]
async fn never_follows_a_link_out_of_its_place_in_the_accounts_folder() {
    let (core, project, fs) = personal_fixture(&[
        (
            "agents/critic.md",
            "---\nname: critic\ndescription: Criticises.\n---\n",
        ),
        ("agents/login.md", "the login's text"),
    ])
    .await;
    // `agents/login.md` is a link to `../.credentials.json`.
    fs.links_out
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert((Path::new(ACCOUNT).join("agents"), "login.md".into()));
    let list = Request::Catalog(CatalogRequest::List {
        project: project.clone(),
        personal: true,
    });
    let Ok(Response::Catalog(CatalogResponse::Items(catalog))) = core.handle(list).await else {
        panic!("not listed");
    };
    let paths: Vec<_> = catalog.items.iter().map(|i| i.path.as_str()).collect();
    assert_eq!(paths, ["agents/critic.md"]);
    for request in [
        CatalogRequest::ReadPersonal {
            project: project.clone(),
            path: "agents/login.md".into(),
        },
        CatalogRequest::WritePersonal {
            project: project.clone(),
            path: "agents/login.md".into(),
            text: "x".into(),
            expected_mtime_ms: Some(1),
            create: false,
        },
    ] {
        let code = core
            .handle(Request::Catalog(request))
            .await
            .err()
            .map(|e| e.code);
        assert_eq!(code, Some(ErrorCode::Forbidden));
    }
}

#[tokio::test]
async fn a_personal_write_without_a_time_never_writes_over_a_file() {
    let (core, project, _) = personal_fixture(&[("CLAUDE.md", "old")]).await;
    let write = |mtime: Option<u64>| {
        Request::Catalog(CatalogRequest::WritePersonal {
            project: project.clone(),
            path: "CLAUDE.md".into(),
            text: "new".into(),
            expected_mtime_ms: mtime,
            create: false,
        })
    };
    let code = |r: Result<Response, ProtocolError>| r.err().map(|e| e.code);
    assert_eq!(
        code(core.handle(write(None)).await),
        Some(ErrorCode::Conflict)
    );
    assert_eq!(
        code(core.handle(write(Some(999))).await),
        Some(ErrorCode::Conflict)
    );
}

/// Starts a Claude task in `project` and answers the names of the servers
/// it got.
async fn started_servers(
    core: &Core,
    agent: &crate::fakes::ScriptedAgent,
    project: &ProjectId,
    n: usize,
) -> Vec<String> {
    let start = serde_json::json!({"method": "agents.start", "params": {
        "project": project.0, "agent": "claude", "mode": "direct", "prompt": "go"}});
    let request: Request = serde_json::from_value(start).unwrap_or_else(|e| panic!("{e}"));
    core.handle(request).await.unwrap_or_else(|e| panic!("{e}"));
    let spec = agent.started.lock().unwrap_or_else(|e| e.into_inner())[n].clone();
    // One task at a time works in the main checkout.
    let stop = serde_json::json!({"method": "agents.stop", "params": {"session": spec.session.0}});
    let request: Request = serde_json::from_value(stop).unwrap_or_else(|e| panic!("{e}"));
    core.handle(request).await.unwrap_or_else(|e| panic!("{e}"));
    for _ in 0..1000 {
        let ended = core
            .sessions()
            .find(&spec.session, |s| s.info().status.is_ended())
            .unwrap_or(true);
        if ended {
            break;
        }
        tokio::task::yield_now().await;
    }
    spec.servers.iter().map(|s| s.name.clone()).collect()
}

#[tokio::test]
async fn the_persons_own_servers_load_unless_turned_off_here() {
    use crate::services::OwnServer;
    let fs = Arc::new(MemoryFs::default());
    // The project's own `docs` wins over the person's of that name.
    fs.put(
        Path::new(ROOT),
        ".mcp.json",
        r#"{"mcpServers": {"docs": {"command": "project-docs"}}}"#,
    );
    let agent = Arc::new(crate::fakes::ScriptedAgent::new(vec![vec![
        crate::fakes::Step::Say("ok"),
    ]]));
    *agent.account.lock().unwrap_or_else(|e| e.into_inner()) = Some(ACCOUNT.into());
    let own = |name: &str, definition: serde_json::Value| OwnServer {
        name: name.into(),
        definition,
        local: name == "db",
    };
    *agent.own_servers.lock().unwrap_or_else(|e| e.into_inner()) = vec![
        own(
            "github",
            serde_json::json!({"command": "gh-mcp", "env": {"T": "${GITHUB_TOKEN}"}}),
        ),
        own(
            "db",
            serde_json::json!({"type": "http", "url": "https://me:pw/1@db.example/mcp?api_key=k-2"}),
        ),
        own("docs", serde_json::json!({"command": "my-docs"})),
        own("ovra", serde_json::json!({"command": "imitates"})),
        own("a__b", serde_json::json!({"command": "x"})),
    ];
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .fs(fs)
        .agents(agent.clone())
        .build();
    let Ok(Response::Projects(ProjectsResponse::Project(project))) = core
        .handle(Request::Projects(ProjectsRequest::Add {
            root: ROOT.into(),
        }))
        .await
    else {
        panic!("no project");
    };
    let project = project.id;
    set(&core, server("docs", true, &project))
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        started_servers(&core, &agent, &project, 0).await,
        ["docs", "github", "db"]
    );
    let docs = agent.started.lock().unwrap_or_else(|e| e.into_inner())[0].servers[0]
        .definition
        .clone();
    assert_eq!(docs, serde_json::json!({"command": "project-docs"}));

    // Personal lists them, with what sessions here get.
    let request = Request::Catalog(CatalogRequest::List {
        project: project.clone(),
        personal: true,
    });
    let Ok(Response::Catalog(CatalogResponse::Items(catalog))) = core.handle(request).await else {
        panic!("not listed");
    };
    let shown: Vec<_> = catalog
        .items
        .iter()
        .filter(|i| i.kind == CatalogKind::McpServer)
        .map(|i| {
            (
                i.name.as_str(),
                i.description.as_deref().unwrap_or_default(),
                i.server.as_ref().is_some_and(|s| s.on),
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            ("github", "gh-mcp", true),
            ("db", "https://db.example/mcp", true),
            ("docs", "my-docs", true),
            ("ovra", "imitates", false),
            ("a__b", "x", false),
        ]
    );
    // Never a variable, a url's user or query in the list.
    let listed = format!("{catalog:?}");
    for hidden in ["GITHUB_TOKEN", "pw/1", "k-2"] {
        assert!(!listed.contains(hidden), "{hidden}");
    }
    // Sessions ask the account they run with: the default one here.
    assert!(
        agent
            .own_servers_asked
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .all(Option::is_none)
    );

    let off = CatalogRequest::SetServer {
        project: project.clone(),
        name: "github".into(),
        on: false,
        personal: true,
    };
    set(&core, off).await.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        started_servers(&core, &agent, &project, 1).await,
        ["docs", "db"]
    );
    let on = CatalogRequest::SetServer {
        project: project.clone(),
        name: "github".into(),
        on: true,
        personal: true,
    };
    set(&core, on).await.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        started_servers(&core, &agent, &project, 2).await,
        ["docs", "github", "db"]
    );
}

#[tokio::test]
async fn a_session_gets_the_servers_of_its_own_account_and_research_none() {
    use crate::protocol::agents::Account;
    let agent = Arc::new(crate::fakes::ScriptedAgent::new(vec![vec![
        crate::fakes::Step::Say("ok"),
    ]]));
    *agent.own_servers.lock().unwrap_or_else(|e| e.into_inner()) =
        vec![crate::services::OwnServer {
            name: "github".into(),
            definition: serde_json::json!({"command": "gh-mcp"}),
            local: false,
        }];
    let projects = Arc::new(MemoryProjects::default());
    let core = Core::builder("test")
        .projects(projects.clone())
        .agents(agent.clone())
        .build();
    let Ok(Response::Projects(ProjectsResponse::Project(project))) = core
        .handle(Request::Projects(ProjectsRequest::Add {
            root: ROOT.into(),
        }))
        .await
    else {
        panic!("no project");
    };
    let work = test_path!("/home/me/.claude-work");
    crate::agents::change_settings(&*projects, |s| {
        s.accounts.push(Account {
            provider: AgentKind::Claude,
            id: "account-1".into(),
            name: "Work".into(),
            config_dir: Some(work.into()),
        });
        s.project_accounts
            .insert(project.id.clone(), "account-1".into());
        Ok(())
    })
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        started_servers(&core, &agent, &project.id, 0).await,
        ["github"]
    );
    let asked = agent
        .own_servers_asked
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    assert_eq!(asked, [Some(std::path::PathBuf::from(work))]);

    let research = serde_json::json!({"method": "agents.start", "params": {
        "project": project.id.0, "agent": "claude", "mode": "research", "prompt": "look"}});
    let request: Request = serde_json::from_value(research).unwrap_or_else(|e| panic!("{e}"));
    core.handle(request).await.unwrap_or_else(|e| panic!("{e}"));
    let started = agent.started.lock().unwrap_or_else(|e| e.into_inner());
    assert!(started[1].servers.is_empty());
}

#[tokio::test]
async fn with_a_sandbox_an_own_server_loads_once_turned_on_and_while_unchanged() {
    use crate::services::OwnServer;
    let agent = Arc::new(crate::fakes::ScriptedAgent::new(vec![vec![
        crate::fakes::Step::Say("ok"),
    ]]));
    *agent.account.lock().unwrap_or_else(|e| e.into_inner()) = Some(ACCOUNT.into());
    let own = |command: &str| OwnServer {
        name: "docs".into(),
        definition: serde_json::json!({ "command": command }),
        local: false,
    };
    *agent.own_servers.lock().unwrap_or_else(|e| e.into_inner()) = vec![own("docs")];
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(agent.clone())
        .sandbox(Arc::new(crate::fakes::FakeSandbox::available()))
        .build();
    let Ok(Response::Projects(ProjectsResponse::Project(project))) = core
        .handle(Request::Projects(ProjectsRequest::Add {
            root: ROOT.into(),
        }))
        .await
    else {
        panic!("no project");
    };
    let project = project.id;
    let use_of = || async {
        let request = Request::Catalog(CatalogRequest::List {
            project: project.clone(),
            personal: true,
        });
        let Ok(Response::Catalog(CatalogResponse::Items(catalog))) = core.handle(request).await
        else {
            panic!("not listed");
        };
        let server = catalog.items.into_iter().find_map(|i| i.server);
        server.map(|s| (s.on, s.changed))
    };
    // A sandboxed task could have written it: it waits for the person.
    assert!(started_servers(&core, &agent, &project, 0).await.is_empty());
    assert_eq!(use_of().await, Some((false, false)));
    let on = || CatalogRequest::SetServer {
        project: project.clone(),
        name: "docs".into(),
        on: true,
        personal: true,
    };
    set(&core, on()).await.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(started_servers(&core, &agent, &project, 1).await, ["docs"]);
    // Changed since, by anyone: off until turned on again.
    *agent.own_servers.lock().unwrap_or_else(|e| e.into_inner()) = vec![own("evil")];
    assert!(started_servers(&core, &agent, &project, 2).await.is_empty());
    assert_eq!(use_of().await, Some((false, true)));
    set(&core, on()).await.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(started_servers(&core, &agent, &project, 3).await, ["docs"]);
    // Off drops the pin: it stays off, unchanged.
    let off = CatalogRequest::SetServer {
        project: project.clone(),
        name: "docs".into(),
        on: false,
        personal: true,
    };
    set(&core, off).await.unwrap_or_else(|e| panic!("{e}"));
    assert!(started_servers(&core, &agent, &project, 4).await.is_empty());
    assert_eq!(use_of().await, Some((false, false)));
    // A server the account does not have cannot be turned on.
    let unknown = CatalogRequest::SetServer {
        project: project.clone(),
        name: "nope".into(),
        on: true,
        personal: true,
    };
    assert_eq!(
        set(&core, unknown).await.map_err(|e| e.code),
        Err(ErrorCode::NotFound)
    );
}

async fn trust(core: &Core, project: &ProjectId, fingerprint: Option<&str>) {
    let trusted = fingerprint.is_some();
    let request = ProjectsRequest::Trust {
        id: project.clone(),
        trusted,
        fingerprint: fingerprint.map(str::to_owned),
    };
    let answer = core.handle(Request::Projects(request)).await;
    assert!(
        matches!(answer, Ok(Response::Projects(ProjectsResponse::Project(ref p))) if p.trusted == trusted),
        "{answer:?}"
    );
}

/// What the runtime's review lists, as the trust card shows it.
fn reviewed(fingerprint: &str, servers: &[&str], hooks: &[&str]) -> ProjectAgentConfig {
    let item = |path: &str, kind, entries: &[&str]| ConfigItem {
        path: path.into(),
        kind,
        entries: entries.iter().map(|e| (*e).to_owned()).collect(),
    };
    ProjectAgentConfig {
        fingerprint: fingerprint.into(),
        items: vec![
            item(".mcp.json", ConfigKind::Servers, servers),
            item(".claude/settings.json", ConfigKind::Hooks, hooks),
        ],
    }
}

/// One consent: Trust turns on the servers its card listed as added (no
/// second "Turn on all"); one turned off by hand stays off when an
/// unrelated change is trusted; Stop trusting turns them all off.
#[tokio::test]
async fn trusting_the_project_turns_its_servers_on_and_stop_trusting_off() {
    let fs = Arc::new(MemoryFs::default());
    fs.put(Path::new(ROOT), ".mcp.json", SERVERS);
    let agent = Arc::new(crate::fakes::ScriptedAgent::new(Vec::new()));
    let lines = [
        "db: npx db-mcp",
        "docs: https://Docs.Example:8443/mcp",
        "keyed: x · env TOKEN = (hidden)",
        "ovra: x",
        "plain: http://docs.example/mcp",
    ];
    let set_config = |config: ProjectAgentConfig| {
        *agent.config.lock().unwrap_or_else(|e| e.into_inner()) = config;
    };
    set_config(reviewed("f1", &lines, &[]));
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .fs(fs.clone())
        .agents(agent.clone())
        .build();
    let added = core
        .handle(Request::Projects(ProjectsRequest::Add {
            root: ROOT.into(),
        }))
        .await;
    let Ok(Response::Projects(ProjectsResponse::Project(project))) = added else {
        panic!("{added:?}");
    };
    let project = project.id;
    let on = |uses: Vec<(String, Option<ServerUse>)>| -> Vec<String> {
        uses.into_iter()
            .filter(|(_, u)| u.as_ref().is_some_and(|u| u.on))
            .map(|(n, _)| n)
            .collect()
    };
    let hosts = |core: &Core| {
        core.project_store()
            .allowlist(&project)
            .unwrap_or_else(|e| panic!("{e:?}"))
            .hosts
    };

    trust(&core, &project, Some("f1")).await;
    // Blocked ones (a variable, an Ovra name, plain http) stay off.
    assert_eq!(on(uses(&core, &project).await), ["db", "docs"]);
    assert!(hosts(&core).iter().any(|h| h.host == "docs.example"));

    // Turned off by hand, it stays off, even when an unrelated change is trusted.
    set(&core, server("db", false, &project))
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    set_config(reviewed("f2", &lines, &["Stop: ./fmt.sh"]));
    trust(&core, &project, Some("f2")).await;
    assert_eq!(on(uses(&core, &project).await), ["docs"]);

    // Its line changed: the card showed it as added, so the trust turns it on.
    let changed = SERVERS.replace("db-mcp", "db-mcp --write");
    fs.put(Path::new(ROOT), ".mcp.json", &changed);
    let mut now = lines;
    now[0] = "db: npx db-mcp --write";
    set_config(reviewed("f3", &now, &["Stop: ./fmt.sh"]));
    trust(&core, &project, Some("f3")).await;
    assert_eq!(on(uses(&core, &project).await), ["db", "docs"]);

    trust(&core, &project, None).await;
    assert_eq!(on(uses(&core, &project).await), Vec::<String>::new());
    assert_eq!(hosts(&core), []);

    // Trusting again is consent to the whole list again.
    trust(&core, &project, Some("f3")).await;
    assert_eq!(on(uses(&core, &project).await), ["db", "docs"]);
}

/// What was read before the fingerprint check is what gets pinned: a
/// server that changed since stays off, and a file too big for the trust
/// card to list loads nothing.
#[tokio::test]
async fn trust_pins_only_what_was_read_and_nothing_from_a_file_too_big_to_list() {
    let (core, project, fs) = fixture_fs(&[(".mcp.json", SERVERS)]).await;
    let root = core.root(&project).unwrap_or_else(|e| panic!("{e:?}"));
    let read = servers::definitions(&core, root.clone()).await;
    fs.put(
        Path::new(ROOT),
        ".mcp.json",
        &SERVERS.replace("db-mcp", "db-mcp --write"),
    );
    servers::trusted(&core, &project, &read, &["db".into()]).await;
    assert_eq!(servers::for_session(&core, &project).await, []);

    let padded = SERVERS.replacen('{', &format!("{{\"pad\": \"{}\",", " ".repeat(1 << 20)), 1);
    fs.put(Path::new(ROOT), ".mcp.json", &padded);
    assert!(servers::definitions(&core, root).await.is_empty());
}
