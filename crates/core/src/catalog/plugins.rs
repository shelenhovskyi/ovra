//! Plugins from the agents' own stores (`docs/specs/plugins.md`): what the
//! person installed, turned off or on for Ovra's agents per project, and
//! installed with their own `claude` from the official marketplaces and
//! the ones a trusted project names.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use serde_json::Value;

use super::servers::pins_held;
use crate::Core;
use crate::path::RelPath;
use crate::protocol::agents::AgentKind;
use crate::protocol::catalog::{Market, MarketPlugin, NamedMarketplace, Plugin, PluginHere};
use crate::protocol::fs::FileBody;
use crate::protocol::projects::ProjectId;
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::{PluginAccount, SessionPlugins};

type Result<T> = std::result::Result<T, ProtocolError>;

/// The marketplaces Ovra installs from in every project.
pub(crate) const OFFICIAL: [&str; 2] = ["claude-plugins-official", "anthropic-plugin-directory"];
/// The one official marketplace the account keeps a copy of, and where it
/// must come from; the other is built into `claude` and never listed.
const OFFICIAL_SOURCE: (&str, &str) = (
    "claude-plugins-official",
    "anthropics/claude-plugins-official",
);
/// Market plugins sent per page.
const PAGE: usize = 50;
const SETTINGS: &str = ".claude/settings.json";

/// The Claude installation and account sessions of `project` use.
fn account(core: &Core, project: &ProjectId) -> Result<PluginAccount> {
    let settings = core.project_store().agent_settings()?;
    let chosen = crate::agents::accounts::choose(&settings, project, None)?;
    Ok(PluginAccount {
        executable: chosen.executable.map(PathBuf::from),
        config_dir: chosen.config_dir.map(PathBuf::from),
    })
}

/// Every installed plugin, with what Ovra's agents get of Claude's here.
pub(crate) async fn list(core: &Core, project: &ProjectId) -> Vec<Plugin> {
    let Ok(account) = account(core, project) else {
        return Vec::new();
    };
    let choices = core
        .project_store()
        .servers(project)
        .unwrap_or_default()
        .plugins;
    let mut plugins = core.agents_ctx().runtime.plugins(account.config_dir).await;
    for plugin in &mut plugins {
        if plugin.agent == AgentKind::Claude {
            let on = if plugin.yours {
                !choices.off.contains(&plugin.id)
            } else {
                choices.on.contains(&plugin.id)
            };
            plugin.here = Some(PluginHere { on });
        }
    }
    plugins.sort_by(|a, b| (a.agent, &a.name, &a.id).cmp(&(b.agent, &b.name, &b.id)));
    plugins
}

/// `catalog.set_plugin`: turns an installed Claude plugin on or off for
/// Ovra's agents in `project`.
pub(crate) async fn set(core: &Core, project: &ProjectId, id: &str, on: bool) -> Result<()> {
    let dir = account(core, project)?.config_dir;
    let plugins = core.agents_ctx().runtime.plugins(dir).await;
    let Some(plugin) = plugins
        .iter()
        .find(|p| p.agent == AgentKind::Claude && p.id == id)
    else {
        return Err(ProtocolError::new(
            ErrorCode::NotFound,
            format!("no Claude plugin {id:?} is installed"),
        ));
    };
    choose(core, project, id, plugin.yours, on)
}

fn choose(core: &Core, project: &ProjectId, id: &str, yours: bool, on: bool) -> Result<()> {
    let _held = pins_held();
    let store = core.project_store();
    let mut pins = store.servers(project)?;
    let choices = &mut pins.plugins;
    // Whatever the person's settings say now, only the choice that differs
    // from them is kept.
    choices.off.remove(id);
    choices.on.remove(id);
    match (yours, on) {
        (true, false) => {
            choices.off.insert(id.to_owned());
        }
        (false, true) => {
            choices.on.insert(id.to_owned());
        }
        _ => {}
    }
    store.set_servers(project, &pins)
}

/// What a session of `project` gets beyond the person's settings: their
/// plugins turned off here always, the ones turned on here only for
/// `widen` (not coordinators or research sessions).
pub(crate) fn for_session(core: &Core, project: &ProjectId, widen: bool) -> SessionPlugins {
    let choices = core
        .project_store()
        .servers(project)
        .unwrap_or_default()
        .plugins;
    SessionPlugins {
        off: choices.off.into_iter().collect(),
        on: choices.on.into_iter().collect(),
        widen,
    }
}

/// `catalog.market`.
pub(crate) async fn market(core: &Core, project: &ProjectId, query: &str) -> Result<Market> {
    let account = account(core, project)?;
    let named = named(core, project).await?;
    let listing = core
        .agents_ctx()
        .runtime
        .market(AgentKind::Claude, account)
        .await?;
    let allowed = allowed(&named, &listing.marketplaces);
    let query = query.trim().to_lowercase();
    let found: Vec<MarketPlugin> = listing
        .plugins
        .into_iter()
        .filter(|p| from(p, &allowed))
        .filter(|p| {
            query.is_empty()
                || p.name.to_lowercase().contains(&query)
                || p.description
                    .as_deref()
                    .is_some_and(|d| d.to_lowercase().contains(&query))
        })
        .collect();
    let total = found.len();
    Ok(Market {
        plugins: found.into_iter().take(PAGE).collect(),
        total,
        named: named
            .into_iter()
            .filter(|m| !listing.marketplaces.contains_key(&m.name))
            .collect(),
    })
}

/// The marketplaces Ovra installs from, by name, only where the account
/// knows them from the source that makes them so: an official name from
/// Anthropic's repository (or not added at all, for the built-in one),
/// a project's from exactly the source the project names.
fn allowed<'a>(
    named: &'a [NamedMarketplace],
    known: &BTreeMap<String, String>,
) -> BTreeSet<&'a str> {
    let official = OFFICIAL.into_iter().filter(|name| match known.get(*name) {
        None => *name != OFFICIAL_SOURCE.0,
        Some(source) => (*name, source.as_str()) == OFFICIAL_SOURCE,
    });
    let projects = named
        .iter()
        .filter(|m| m.blocked.is_none() && known.get(&m.name) == Some(&m.source))
        .map(|m| m.name.as_str());
    official.chain(projects).collect()
}

/// Whether `plugin` comes from one of `allowed`, under its own name.
fn from(plugin: &MarketPlugin, allowed: &BTreeSet<&str>) -> bool {
    allowed.contains(plugin.marketplace.as_str())
        && plugin
            .id
            .strip_suffix(plugin.marketplace.as_str())
            .is_some_and(|rest| rest.ends_with('@'))
}

/// `catalog.install`: only a plugin the market lists from a marketplace
/// Ovra installs from, then on in `project`. A plugin whose install runs a
/// command installs only with `seen`, the command the person saw, and only
/// while it is still the one its marketplace declares.
pub(crate) async fn install(
    core: &Core,
    project: &ProjectId,
    id: &str,
    seen: Option<&str>,
) -> Result<()> {
    let account = account(core, project)?;
    let named = named(core, project).await?;
    let runtime = core.agents_ctx().runtime;
    let listing = runtime.market(AgentKind::Claude, account.clone()).await?;
    let allowed = allowed(&named, &listing.marketplaces);
    let Some(plugin) = listing
        .plugins
        .iter()
        .find(|p| p.id == id && from(p, &allowed))
    else {
        return Err(ProtocolError::new(
            ErrorCode::NotFound,
            format!("{id:?} is not in a marketplace Ovra installs from"),
        ));
    };
    if let Some(why) = &plugin.blocked {
        return Err(ProtocolError::new(ErrorCode::Forbidden, why.clone()));
    }
    if plugin.command.as_deref() != seen {
        return Err(ProtocolError::new(
            ErrorCode::Conflict,
            format!("{id} now installs differently; look at it again"),
        ));
    }
    if !plugin.installed {
        let accept = plugin.command.clone();
        runtime
            .install_plugin(AgentKind::Claude, account, id.to_owned(), accept)
            .await?;
    }
    choose(core, project, id, false, true)
}

/// `catalog.add_marketplace`: one the trusted project names, from a source
/// Ovra adds, and the source the person saw.
pub(crate) async fn add_marketplace(
    core: &Core,
    project: &ProjectId,
    name: &str,
    source: &str,
) -> Result<()> {
    let account = account(core, project)?;
    let named = named(core, project).await?;
    let Some(marketplace) = named.into_iter().find(|m| m.name == name) else {
        return Err(ProtocolError::new(
            ErrorCode::NotFound,
            format!("this project names no marketplace {name:?}, or is not trusted"),
        ));
    };
    if let Some(why) = marketplace.blocked {
        return Err(ProtocolError::new(ErrorCode::Forbidden, why));
    }
    if marketplace.source != source {
        return Err(ProtocolError::new(
            ErrorCode::Conflict,
            format!("the project now names {name:?} from another source; look again"),
        ));
    }
    core.agents_ctx()
        .runtime
        .add_marketplace(AgentKind::Claude, account, marketplace.source)
        .await
}

/// The marketplaces the project's `.claude/settings.json` names
/// (`extraKnownMarketplaces`), once the person trusts the project as it is
/// now; none before.
async fn named(core: &Core, project: &ProjectId) -> Result<Vec<NamedMarketplace>> {
    if !trusted_now(core, project).await {
        return Ok(Vec::new());
    }
    let root = core.root(project)?;
    let Ok(file) = core
        .fs_service()
        .read_file(root, RelPath::parse(SETTINGS)?)
        .await
    else {
        return Ok(Vec::new());
    };
    let FileBody::Text { text } = file.body else {
        return Ok(Vec::new());
    };
    let Ok(json) = serde_json::from_str::<Value>(&text) else {
        return Ok(Vec::new());
    };
    let Some(marketplaces) = json
        .get("extraKnownMarketplaces")
        .and_then(Value::as_object)
    else {
        return Ok(Vec::new());
    };
    Ok(marketplaces
        .iter()
        .filter(|(name, _)| !OFFICIAL.contains(&name.as_str()))
        .map(|(name, entry)| named_one(name, entry.get("source")))
        .collect())
}

/// `{source: "github", repo}`, `{source: "git", url}` or `{source: "url",
/// url}`; the others point at this computer's files or a package.
fn named_one(name: &str, source: Option<&Value>) -> NamedMarketplace {
    let text = |key: &str| source.and_then(|s| s.get(key)).and_then(Value::as_str);
    let found = match text("source") {
        Some("github") => text("repo").filter(|r| repo(r)).map(str::to_owned),
        Some("git" | "url") => text("url")
            .filter(|u| {
                u.starts_with("https://") && !u.contains('@') && !u.contains(char::is_whitespace)
            })
            .map(str::to_owned),
        _ => None,
    };
    let valid_name = !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    let blocked = match (&found, valid_name) {
        (_, false) => Some("Its name is not one Ovra passes on.".to_owned()),
        (None, _) => {
            Some("Ovra adds marketplaces only from GitHub, git or https sources.".to_owned())
        }
        _ => None,
    };
    NamedMarketplace {
        name: name.to_owned(),
        source: found.unwrap_or_default(),
        blocked,
    }
}

/// `owner/repo`, nothing else.
fn repo(text: &str) -> bool {
    let mut parts = text.split('/');
    let part = |p: Option<&str>| {
        p.is_some_and(|p| {
            !p.is_empty()
                && !p.starts_with('.')
                && p.chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        })
    };
    part(parts.next()) && part(parts.next()) && parts.next().is_none()
}

/// The person trusts the project and its agent settings are as they were
/// then.
async fn trusted_now(core: &Core, project: &ProjectId) -> bool {
    let store = core.project_store();
    let (Ok(project_info), Ok(Some(trusted))) = (store.get(project), store.trusted_config(project))
    else {
        return false;
    };
    if !project_info.trusted {
        return false;
    }
    let root = PathBuf::from(project_info.root);
    core.agents_ctx()
        .runtime
        .project_config(root)
        .await
        .is_ok_and(|now| now.fingerprint == trusted.fingerprint)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_remote_sources_are_added() {
        let github = serde_json::json!({"source": "github", "repo": "acme/plugins"});
        assert_eq!(named_one("acme", Some(&github)).source, "acme/plugins");
        assert!(named_one("acme", Some(&github)).blocked.is_none());
        for source in [
            serde_json::json!({"source": "github", "repo": "../x"}),
            serde_json::json!({"source": "github", "repo": "a/b/c"}),
            serde_json::json!({"source": "git", "url": "http://x.example/m.git"}),
            serde_json::json!({"source": "url", "url": "https://u:p@x.example/m.json"}),
            serde_json::json!({"source": "directory", "path": "/tmp/m"}),
            serde_json::json!({"source": "npm", "package": "m"}),
        ] {
            assert!(
                named_one("acme", Some(&source)).blocked.is_some(),
                "{source}"
            );
        }
        assert!(named_one("a b", Some(&github)).blocked.is_some());
    }
}
