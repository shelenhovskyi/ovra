//! The account level of Skills and instructions: what the folder of the
//! Claude account a project's sessions run with (`~/.claude`, or the
//! account's `CLAUDE_CONFIG_DIR`) gives every session: its `CLAUDE.md`,
//! skills, subagents, commands and hooks. Claude loads them in every
//! session (`--setting-sources user`). Only those files are read or
//! written, and only on the person's request: never the account's login,
//! transcripts or anything else in the folder. Agents cannot write it (the
//! sandbox protects the folder), and the phone cannot reach `catalog.*`.

use std::path::PathBuf;

use serde_json::Value;

use super::{Reader, hooks, markdown, skills};
use crate::Core;
use crate::agents::accounts;
use crate::path::RelPath;
use crate::protocol::agents::AgentKind;
use crate::protocol::catalog::{CatalogItem, CatalogKind, CatalogResponse, Loads};
use crate::protocol::projects::ProjectId;
use crate::protocol::{ErrorCode, ProtocolError, Response};

/// The account folder of `project`'s sessions.
fn folder(core: &Core, project: &ProjectId) -> Result<PathBuf, ProtocolError> {
    let settings = core.project_store().agent_settings()?;
    let chosen = accounts::choose(&settings, project, None)?;
    core.agent_runtime()
        .account_dir(chosen.config_dir.map(PathBuf::from))
        .ok_or_else(|| {
            ProtocolError::new(
                ErrorCode::Unavailable,
                "there is no Claude account folder on this computer",
            )
        })
}

/// `path` when it is one of the files this level reads and writes.
fn allowed(path: &str) -> Result<RelPath, ProtocolError> {
    let rel = RelPath::parse(path)?;
    let p = rel.as_str();
    let markdown_under = |dir: &str| p.starts_with(dir) && p.ends_with(".md");
    let ok = p == "CLAUDE.md"
        || p == "settings.json"
        // A skill's own files: `skills/<name>/...`.
        || (p.starts_with("skills/") && p.matches('/').count() >= 2)
        || markdown_under("agents/")
        || markdown_under("commands/");
    if ok {
        Ok(rel)
    } else {
        Err(ProtocolError::new(
            ErrorCode::Forbidden,
            format!("{path:?} is not an instructions, skill, subagent, command or settings file"),
        ))
    }
}

pub(super) async fn list(
    core: &Core,
    project: &ProjectId,
) -> Result<Vec<CatalogItem>, ProtocolError> {
    let reader = Reader {
        fs: core.fs_service(),
        root: folder(core, project)?,
    };
    let mut items = Vec::new();
    if let Some(text) = reader.text("CLAUDE.md").await {
        let mut rules = super::item(
            CatalogKind::Rules,
            "CLAUDE.md".into(),
            "CLAUDE.md",
            vec![AgentKind::Claude],
            Loads::Always,
        );
        match text {
            Ok(text) => {
                rules.description =
                    super::frontmatter::first_line(super::frontmatter::split(&text).1);
            }
            Err(problem) => rules.problem = Some(problem),
        }
        items.push(rules);
    }
    skills(&reader, "skills", &mut items).await;
    markdown(&reader, "agents", CatalogKind::Subagent, &mut items).await;
    markdown(&reader, "commands", CatalogKind::Command, &mut items).await;
    if let Some(Ok(text)) = reader.text("settings.json").await
        && let Ok(json) = serde_json::from_str::<Value>(&text)
    {
        hooks(
            "settings.json",
            AgentKind::Claude,
            Loads::Always,
            &json,
            &mut items,
        );
    }
    for item in &mut items {
        item.loads = Loads::Always;
    }
    items.sort_by_key(|item| item.kind);
    Ok(items)
}

pub(super) async fn read(
    core: &Core,
    project: &ProjectId,
    path: &str,
) -> Result<Response, ProtocolError> {
    let rel = allowed(path)?;
    let file = core
        .fs_service()
        .read_file(folder(core, project)?, rel)
        .await?;
    Ok(Response::Catalog(CatalogResponse::File(file)))
}

pub(super) async fn write(
    core: &Core,
    project: &ProjectId,
    path: &str,
    text: String,
    expected_mtime_ms: Option<u64>,
    create: bool,
) -> Result<Response, ProtocolError> {
    let rel = allowed(path)?;
    let root = folder(core, project)?;
    let fs = core.fs_service();
    let expected = if create {
        // Refused with `conflict` when it is there: nothing is overwritten.
        fs.create(root.clone(), rel.clone(), false).await?;
        Some(fs.read_file(root.clone(), rel.clone()).await?.mtime_ms)
    } else {
        expected_mtime_ms
    };
    let mtime_ms = fs.write_file(root, rel, text, expected).await?;
    Ok(Response::Catalog(CatalogResponse::Written { mtime_ms }))
}

#[cfg(test)]
mod tests {
    use super::allowed;

    #[test]
    fn reaches_only_instructions_skills_subagents_commands_and_settings() {
        for ok in [
            "CLAUDE.md",
            "settings.json",
            "skills/release/SKILL.md",
            "skills/release/scripts/tag.sh",
            "agents/reviewer.md",
            "commands/git/ship.md",
        ] {
            assert!(allowed(ok).is_ok(), "{ok}");
        }
        for refused in [
            ".credentials.json",
            "settings.local.json",
            "projects/x/session.jsonl",
            "skills/SKILL.md",
            "agents/notes.txt",
            "../.bashrc",
            "/etc/passwd",
            "",
        ] {
            assert!(allowed(refused).is_err(), "{refused}");
        }
    }
}
