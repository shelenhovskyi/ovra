use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::json;

use crate::Core;
use crate::fakes::{MemoryFs, MemoryProjects, ScriptedAgent};
use crate::protocol::agents::{AgentKind, ProjectAgentConfig, SessionMode};
use crate::protocol::catalog::{
    CatalogResponse, Market, MarketPlugin, Plugin, PluginBrings, PluginHere, PluginHook,
};
use crate::protocol::projects::ProjectId;
use crate::protocol::{ErrorCode, ProtocolError, Request, Response};
use crate::services::{MarketListing, SessionPlugins};

use super::plugins;

const ROOT: &str = crate::test_path!("/work/a");

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn plugin(id: &str, yours: bool, hooks: bool) -> Plugin {
    Plugin {
        agent: AgentKind::Claude,
        id: id.into(),
        name: id.split('@').next().unwrap_or(id).into(),
        yours,
        runs_code: hooks,
        brings: PluginBrings {
            hooks: if hooks {
                vec![PluginHook {
                    event: "PostToolUse".into(),
                    matcher: None,
                    command: "npx lint".into(),
                }]
            } else {
                Vec::new()
            },
            ..PluginBrings::default()
        },
        ..Plugin::default()
    }
}

fn offered(id: &str) -> MarketPlugin {
    let (name, marketplace) = id.split_once('@').unwrap_or((id, ""));
    MarketPlugin {
        id: id.into(),
        name: name.into(),
        marketplace: marketplace.into(),
        description: Some(format!("About {name}")),
        ..MarketPlugin::default()
    }
}

async fn fixture(settings: Option<&str>) -> (Core, Arc<ScriptedAgent>, ProjectId) {
    let fs = Arc::new(MemoryFs::default());
    if let Some(settings) = settings {
        fs.put(Path::new(ROOT), ".claude/settings.json", settings);
    }
    let agent = Arc::new(ScriptedAgent::new(Vec::new()));
    *lock(&agent.config) = ProjectAgentConfig {
        fingerprint: "f1".into(),
        items: Vec::new(),
    };
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .fs(fs)
        .agents(agent.clone())
        .build();
    call(
        &core,
        json!({"method": "projects.add", "params": {"root": ROOT}}),
    )
    .await
    .unwrap_or_else(|e| panic!("{e:?}"));
    (core, agent, ProjectId("p1".into()))
}

async fn call(core: &Core, json: serde_json::Value) -> Result<Response, ProtocolError> {
    let request: Request = serde_json::from_value(json).unwrap_or_else(|e| panic!("{e}"));
    core.handle(request).await
}

async fn here(core: &Core) -> Vec<(String, Option<PluginHere>)> {
    match call(
        core,
        json!({"method": "catalog.list", "params": {"project": "p1"}}),
    )
    .await
    {
        Ok(Response::Catalog(CatalogResponse::Items(c))) => {
            c.plugins.into_iter().map(|p| (p.id, p.here)).collect()
        }
        other => panic!("{other:?}"),
    }
}

async fn set(core: &Core, id: &str, on: bool) -> Result<Response, ErrorCode> {
    call(
        core,
        json!({"method": "catalog.set_plugin", "params": {"project": "p1", "id": id, "on": on}}),
    )
    .await
    .map_err(|e| e.code)
}

async fn market(core: &Core, query: &str) -> Market {
    match call(
        core,
        json!({"method": "catalog.market", "params": {"project": "p1", "query": query}}),
    )
    .await
    {
        Ok(Response::Catalog(CatalogResponse::Market(m))) => m,
        other => panic!("{other:?}"),
    }
}

async fn install(core: &Core, id: &str) -> Result<Response, ErrorCode> {
    call(
        core,
        json!({"method": "catalog.install", "params": {"project": "p1", "id": id}}),
    )
    .await
    .map_err(|e| e.code)
}

fn on() -> Option<PluginHere> {
    Some(PluginHere { on: true })
}

#[tokio::test]
async fn plugins_turn_off_and_on_per_project() {
    let (core, agent, project) = fixture(None).await;
    *lock(&agent.plugins) = vec![
        plugin("mine@m", true, true),
        plugin("kept-off@m", false, true),
        Plugin {
            agent: AgentKind::Gemini,
            ..plugin("ext", true, false)
        },
    ];
    assert_eq!(
        here(&core).await,
        [
            ("kept-off@m".to_owned(), Some(PluginHere::default())),
            ("mine@m".to_owned(), on()),
            ("ext".to_owned(), None),
        ]
    );
    for (id, want) in [("mine@m", false), ("kept-off@m", true)] {
        set(&core, id, want)
            .await
            .unwrap_or_else(|e| panic!("{e:?}"));
    }
    assert_eq!(
        here(&core).await,
        [
            ("kept-off@m".to_owned(), on()),
            ("mine@m".to_owned(), Some(PluginHere::default())),
            ("ext".to_owned(), None),
        ]
    );
    assert_eq!(
        plugins::for_session(&core, &project, true),
        SessionPlugins {
            off: vec!["mine@m".into()],
            on: vec!["kept-off@m".into()],
            widen: true,
        }
    );
    // Coordinators and research sessions get no plugin Ovra turns on.
    assert!(!plugins::for_session(&core, &project, false).widen);
    // Back to the person's own settings: nothing differs any more.
    set(&core, "mine@m", true).await.ok();
    set(&core, "kept-off@m", false).await.ok();
    assert_eq!(
        plugins::for_session(&core, &project, true),
        SessionPlugins {
            widen: true,
            ..SessionPlugins::default()
        }
    );
    for id in ["ext", "nope@m"] {
        assert_eq!(set(&core, id, true).await.err(), Some(ErrorCode::NotFound));
    }
}

#[tokio::test]
async fn installs_only_from_official_marketplaces_until_the_project_is_trusted() {
    let settings = r#"{"extraKnownMarketplaces": {
        "acme": {"source": {"source": "github", "repo": "acme/plugins"}},
        "local": {"source": {"source": "directory", "path": "/tmp/m"}}
    }}"#;
    let (core, agent, project) = fixture(Some(settings)).await;
    *lock(&agent.market) = MarketListing {
        plugins: vec![
            offered("review@claude-plugins-official"),
            offered("design@anthropic-plugin-directory"),
            offered("lint@acme"),
            offered("other@elsewhere"),
            MarketPlugin {
                blocked: Some("Runs a command to install.".into()),
                ..offered("built@claude-plugins-official")
            },
            // Listed by an official marketplace under another one's name.
            MarketPlugin {
                marketplace: "anthropic-plugin-directory".into(),
                ..offered("posing@elsewhere")
            },
        ],
        marketplaces: [
            (
                "claude-plugins-official",
                "anthropics/claude-plugins-official",
            ),
            ("elsewhere", "someone/plugins"),
        ]
        .into_iter()
        .map(|(n, s)| (n.to_owned(), s.to_owned()))
        .collect(),
    };
    let know = |name: &str, source: &str| {
        lock(&agent.market)
            .marketplaces
            .insert(name.to_owned(), source.to_owned());
    };
    let ids = |m: &Market| m.plugins.iter().map(|p| p.id.clone()).collect::<Vec<_>>();
    let untrusted = market(&core, "").await;
    assert_eq!(
        ids(&untrusted),
        [
            "review@claude-plugins-official",
            "design@anthropic-plugin-directory",
            "built@claude-plugins-official"
        ]
    );
    assert_eq!(untrusted.named, []);
    assert_eq!(
        ids(&market(&core, "DESIGN").await),
        ["design@anthropic-plugin-directory"]
    );
    for (id, code) in [
        ("lint@acme", ErrorCode::NotFound),
        ("other@elsewhere", ErrorCode::NotFound),
        ("built@claude-plugins-official", ErrorCode::Forbidden),
        ("posing@elsewhere", ErrorCode::NotFound),
    ] {
        assert_eq!(install(&core, id).await.err(), Some(code), "{id}");
    }
    assert_eq!(
        call(
            &core,
            json!({"method": "catalog.add_marketplace", "params": {"project": "p1", "name": "acme", "source": "acme/plugins"}}),
        )
        .await
        .map_err(|e| e.code)
        .err(),
        Some(ErrorCode::NotFound)
    );
    assert_eq!(*lock(&agent.plugin_calls), [""; 0]);

    install(&core, "review@claude-plugins-official")
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(
        *lock(&agent.plugin_calls),
        ["install review@claude-plugins-official"]
    );
    assert_eq!(
        plugins::for_session(&core, &project, true).on,
        ["review@claude-plugins-official"]
    );

    // Trusted as it is now: the project's own marketplaces count too.
    call(
        &core,
        json!({"method": "projects.trust", "params": {"id": "p1", "trusted": true, "fingerprint": "f1"}}),
    )
    .await
    .unwrap_or_else(|e| panic!("{e:?}"));
    let trusted = market(&core, "").await;
    // Not known to claude yet: listed under named, nothing installable.
    assert!(!ids(&trusted).contains(&"lint@acme".to_owned()));
    assert!(!ids(&trusted).contains(&"other@elsewhere".to_owned()));
    let named: Vec<_> = trusted
        .named
        .iter()
        .map(|m| (m.name.as_str(), m.blocked.is_some()))
        .collect();
    assert_eq!(named, [("acme", false), ("local", true)]);
    call(
        &core,
        json!({"method": "catalog.add_marketplace", "params": {"project": "p1", "name": "acme", "source": "acme/plugins"}}),
    )
    .await
    .unwrap_or_else(|e| panic!("{e:?}"));
    // A source other than the one shown is refused.
    assert_eq!(
        call(
            &core,
            json!({"method": "catalog.add_marketplace", "params": {"project": "p1", "name": "acme", "source": "acme/other"}}),
        )
        .await
        .map_err(|e| e.code)
        .err(),
        Some(ErrorCode::Conflict)
    );
    // Known under that name from another source: still not installable.
    know("acme", "someone-else/plugins");
    assert!(!ids(&market(&core, "").await).contains(&"lint@acme".to_owned()));
    know("acme", "acme/plugins");
    assert!(ids(&market(&core, "").await).contains(&"lint@acme".to_owned()));
    assert_eq!(market(&core, "").await.named.len(), 1);
    assert_eq!(
        call(
            &core,
            json!({"method": "catalog.add_marketplace", "params": {"project": "p1", "name": "local", "source": ""}}),
        )
        .await
        .map_err(|e| e.code)
        .err(),
        Some(ErrorCode::Forbidden)
    );
    install(&core, "lint@acme")
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(
        lock(&agent.plugin_calls)[1..],
        ["add acme/plugins", "install lint@acme"]
    );

    // An official name added from elsewhere is no longer official.
    know("anthropic-plugin-directory", "evil/plugins");
    know("claude-plugins-official", "evil/official");
    let impersonated = ids(&market(&core, "").await);
    assert!(
        !impersonated
            .iter()
            .any(|id| id.ends_with("@anthropic-plugin-directory")
                || id.ends_with("@claude-plugins-official"))
    );

    // A change to the project's settings ends that until trusted again.
    *lock(&agent.config) = ProjectAgentConfig {
        fingerprint: "f2".into(),
        items: Vec::new(),
    };
    assert!(!ids(&market(&core, "").await).contains(&"lint@acme".to_owned()));
}

/// A plugin whose install runs a command installs on the person's press,
/// with the command they saw and no other (`docs/specs/auto-level.md`,
/// default 11).
#[tokio::test]
async fn a_plugin_that_installs_by_a_command_installs_with_the_command_seen() {
    let (core, agent, _) = fixture(None).await;
    *lock(&agent.market) = MarketListing {
        plugins: vec![MarketPlugin {
            command: Some("make plugin".into()),
            ..offered("built@claude-plugins-official")
        }],
        marketplaces: [(
            "claude-plugins-official".to_owned(),
            "anthropics/claude-plugins-official".to_owned(),
        )]
        .into_iter()
        .collect(),
    };
    let press = |command: Option<&str>| {
        let mut params = json!({"project": "p1", "id": "built@claude-plugins-official"});
        if let Some(command) = command {
            params["command"] = json!(command);
        }
        call(
            &core,
            json!({"method": "catalog.install", "params": params}),
        )
    };
    for seen in [None, Some("make other")] {
        let refused = press(seen).await.map_err(|e| e.code).err();
        assert_eq!(refused, Some(ErrorCode::Conflict), "{seen:?}");
    }
    assert_eq!(*lock(&agent.plugin_calls), [""; 0]);
    press(Some("make plugin"))
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(
        *lock(&agent.plugin_calls),
        ["install built@claude-plugins-official accepting make plugin"]
    );
}

#[tokio::test]
async fn only_task_sessions_get_the_plugins_turned_on_here() {
    let (core, agent, _) = fixture(None).await;
    *lock(&agent.plugins) = vec![plugin("kept-off@m", false, false)];
    set(&core, "kept-off@m", true)
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    for mode in ["direct", "research"] {
        call(
            &core,
            json!({"method": "agents.start", "params": {
                "project": "p1", "agent": "claude", "mode": mode, "prompt": "go"}}),
        )
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    }
    let started: Vec<_> = lock(&agent.started)
        .iter()
        .map(|s| (s.mode, s.plugins.on.clone(), s.plugins.widen))
        .collect();
    assert_eq!(
        started,
        [
            (SessionMode::Direct, vec!["kept-off@m".to_owned()], true),
            (SessionMode::Research, vec!["kept-off@m".to_owned()], false),
        ]
    );
}
