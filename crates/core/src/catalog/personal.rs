//! The account level of Skills and instructions: what the folder of the
//! Claude account a project's sessions run with (`~/.claude`, or the
//! account's `CLAUDE_CONFIG_DIR`) gives every session: its `CLAUDE.md`,
//! skills, subagents, commands and hooks. Claude loads them in every
//! session (`--setting-sources user`). Only those files are read or
//! written, and only on the person's request: never the account's login,
//! transcripts or anything else in the folder. Agents cannot write it (the
//! sandbox protects the folder), and the phone cannot reach `catalog.*`.

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::{Reader, hooks, markdown, skills};
use crate::Core;
use crate::agents::accounts;
use crate::path::RelPath;
use crate::protocol::agents::AgentKind;
use crate::protocol::catalog::{CatalogItem, CatalogKind, CatalogResponse, Loads};
use crate::protocol::fs::EntryKind;
use crate::protocol::projects::ProjectId;
use crate::protocol::{ErrorCode, ProtocolError, Response};
use crate::services::FsService;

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

/// Whether `path` (already [`allowed`]), followed through links, stays in
/// its own place: `CLAUDE.md` and `settings.json` are plain files of the
/// folder, a skill's files stay in its own folder, a subagent or command
/// in `agents/` or `commands/`, and those folders are not links. A link
/// that leads to the login or a transcript is refused, not followed.
async fn contained(fs: &dyn FsService, root: &Path, path: &RelPath) -> Result<bool, ProtocolError> {
    let parts: Vec<&str> = path.as_str().split('/').collect();
    // The folders that must be real folders, and the box the rest stays in.
    let (folders, rest) = match parts.as_slice() {
        [file] => (0, *file),
        ["skills", _, ..] => (2, ""),
        [_, ..] => (1, ""),
        [] => return Ok(false),
    };
    if folders == 0 {
        return Ok(kind(fs, root, "", rest).await? != Some(EntryKind::Symlink));
    }
    let mut dir = String::new();
    for part in &parts[..folders] {
        match kind(fs, root, &dir, part).await? {
            Some(EntryKind::Dir) => {}
            // Made fresh by this write, so nothing in it can be a link.
            None => return Ok(true),
            Some(_) => return Ok(false),
        }
        dir = if dir.is_empty() {
            (*part).to_owned()
        } else {
            format!("{dir}/{part}")
        };
    }
    let inner = RelPath::parse(&parts[folders..].join("/"))?;
    fs.stay_inside(root.join(&dir), vec![inner]).await
}

/// The kind of `name` in the folder `dir`; `None` when it is not there.
async fn kind(
    fs: &dyn FsService,
    root: &Path,
    dir: &str,
    name: &str,
) -> Result<Option<EntryKind>, ProtocolError> {
    match fs.list_dir(root.to_path_buf(), RelPath::parse(dir)?).await {
        Ok(listing) => Ok(listing
            .entries
            .into_iter()
            // Names match ignoring case: on macOS and Windows `Skills` is `skills`.
            .find(|e| e.name.eq_ignore_ascii_case(name))
            .map(|e| e.kind)),
        Err(e) if e.code == ErrorCode::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// `path` checked to be one of this level's files, in its own place.
async fn checked(fs: &dyn FsService, root: &Path, path: &str) -> Result<RelPath, ProtocolError> {
    let rel = allowed(path)?;
    if contained(fs, root, &rel).await? {
        Ok(rel)
    } else {
        Err(ProtocolError::new(
            ErrorCode::Forbidden,
            format!("{path:?} is a link that leads out of its place"),
        ))
    }
}

/// Whether a listed path may be shown: one of this level's files, in its own place.
async fn shown(fs: &dyn FsService, root: &Path, path: &str) -> bool {
    match allowed(path) {
        Ok(rel) => contained(fs, root, &rel).await.unwrap_or(false),
        Err(_) => false,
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
    let (fs, root) = (reader.fs, reader.root.clone());
    let mut items = Vec::new();
    let claude_md = shown(fs, &root, "CLAUDE.md").await;
    if let Some(text) = reader.text("CLAUDE.md").await.filter(|_| claude_md) {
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
    if shown(fs, &root, "settings.json").await
        && let Some(Ok(text)) = reader.text("settings.json").await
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
    // What a link carried out of its place is left out, not shown.
    let mut kept = Vec::new();
    for mut item in items {
        if !shown(fs, &root, &item.path).await {
            continue;
        }
        let mut files = Vec::new();
        for file in std::mem::take(&mut item.files) {
            if shown(fs, &root, &file).await {
                files.push(file);
            }
        }
        item.files = files;
        item.loads = Loads::Always;
        kept.push(item);
    }
    let mut items = kept;
    items.sort_by_key(|item| item.kind);
    Ok(items)
}

pub(super) async fn read(
    core: &Core,
    project: &ProjectId,
    path: &str,
) -> Result<Response, ProtocolError> {
    let root = folder(core, project)?;
    let rel = checked(core.fs_service(), &root, path).await?;
    let file = core.fs_service().read_file(root, rel).await?;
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
    let root = folder(core, project)?;
    let fs = core.fs_service();
    let rel = checked(fs, &root, path).await?;
    // Without a time, only a new file: an existing one is never written over.
    let expected = match (create, expected_mtime_ms) {
        (false, Some(mtime)) => mtime,
        _ => {
            // Refused with `conflict` when it is there.
            fs.create(root.clone(), rel.clone(), false).await?;
            fs.read_file(root.clone(), rel.clone()).await?.mtime_ms
        }
    };
    let expected = Some(expected);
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
