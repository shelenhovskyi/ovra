//! The files the person pastes or drops into a message box
//! (`docs/specs/attachments.md`): kept in Ovra's data folder, one folder
//! per project, named in chips as `.ovra-attachments/<name>` and in the
//! agent's message by their full path. Each one counts as used when a
//! message carries it; one unused for a month goes, and so do the least
//! recently used ones while all of them take more than the limit.

use std::path::PathBuf;

use crate::Core;
use crate::path::RelPath;
use crate::protocol::ProtocolError;
use crate::protocol::agents::{ToolCall, ToolKind};
use crate::protocol::context::{ContextItem, ContextResponse, ContextWhat};
use crate::protocol::projects::ProjectId;
use crate::services::AttachmentFile;

type Result<T> = std::result::Result<T, ProtocolError>;

/// What a chip's path starts with when it names an attachment: the name of
/// the folder in the project that held them before
/// (`docs/specs/attachments.md`, "Moving in").
pub(crate) const PREFIX: &str = ".ovra-attachments";

const HOUR_MS: u64 = 60 * 60 * 1000;
const DAY_MS: u64 = 24 * HOUR_MS;
/// An attachment no message used for this long goes.
const UNUSED_MS: u64 = 30 * DAY_MS;
/// All attachments together, at most, before the least recently used go.
const LIMIT: u64 = 2 << 30;
/// Never removed by the limit or by Clean up: a task this fresh may still
/// need its files, and an Undo still bring it back.
const RECENT_MS: u64 = DAY_MS;
/// How often saving an attachment looks for old ones to remove.
const TIDY_EVERY_MS: u64 = HOUR_MS;

/// The rule name an agent's read of its project's attachments runs by,
/// unasked at every level: the person gave them to the task.
pub(crate) const READS_RULE: &str = "the person's attachments";

/// Whether `call` only reads or searches in `project`'s attachments, each
/// path written plainly (no `.` or `..`) and none a link or through one
/// (an agent without a sandbox could leave one there).
pub(crate) fn only_reads(core: &Core, project: &ProjectId, call: &ToolCall) -> bool {
    use std::path::{Component, Path};
    if !matches!(call.kind, ToolKind::Read | ToolKind::Search) || call.paths.is_empty() {
        return false;
    }
    let Some(folder) = core.attachments().folder(project) else {
        return false;
    };
    call.paths.iter().all(|p| {
        let path = Path::new(p);
        path.is_absolute()
            && path
                .components()
                .all(|c| !matches!(c, Component::ParentDir | Component::CurDir))
            && path
                .strip_prefix(&folder)
                .ok()
                .and_then(Path::to_str)
                .and_then(|rest| RelPath::parse(&rest.replace('\\', "/")).ok())
                .is_some_and(|rel| core.attachments().is_plain(project, &rel))
    })
}

/// The attachment a chip's `path` names, as a path in the project's
/// attachments; `None` for a project path.
pub(crate) fn of(path: &str) -> Option<RelPath> {
    let rest = path.strip_prefix(PREFIX)?.strip_prefix('/')?;
    RelPath::parse(rest.trim_end_matches('/'))
        .ok()
        .filter(|p| !p.is_root())
}

/// The full path of the attachment `path` names, as its agent reads it;
/// `None` for a project path or where attachments are not kept.
pub(crate) fn full_path(core: &Core, project: &ProjectId, path: &str) -> Option<PathBuf> {
    let rel = of(path)?;
    let folder = core.attachments().folder(project)?;
    Some(rel.under(&folder))
}

/// The project's attachments folder, made, for an agent's sandbox to show
/// read-only; `None` where none are kept or it cannot be made.
pub(crate) fn readable(core: &Core, project: &ProjectId) -> Option<PathBuf> {
    core.attachments().make_folder(project).ok()?;
    core.attachments().folder(project)
}

/// Saves `bytes` as a new attachment named `name` (already a safe file
/// name), or `name-2.ext` and so on when taken; its chip path.
pub(crate) fn save(core: &Core, project: &ProjectId, name: &str, bytes: &[u8]) -> Result<String> {
    for n in 1..=100 {
        let path = RelPath::parse(&super::numbered(name, n))?;
        match core.attachments().create(project, &path, bytes) {
            Ok(()) => {
                tidy_now_and_then(core);
                return Ok(format!("{PREFIX}/{path}"));
            }
            Err(e) if e.code == crate::protocol::ErrorCode::Conflict => {}
            Err(e) => return Err(e),
        }
    }
    Err(ProtocolError::new(
        crate::protocol::ErrorCode::Conflict,
        format!("too many attachments are named like {name}"),
    ))
}

/// Marks the attachments among `items` used now: a message carries them.
pub(crate) fn used(core: &Core, project: &ProjectId, items: &[ContextItem]) {
    for item in items {
        if let ContextWhat::File { path }
        | ContextWhat::Folder { path }
        | ContextWhat::Image { path } = &item.what
            && let Some(rel) = of(path)
        {
            let _ = core.attachments().touch(project, &rel);
        }
    }
}

/// `context.usage`: what the project's attachments take.
pub(crate) fn usage(core: &Core, project: &ProjectId) -> Result<ContextResponse> {
    let files: Vec<AttachmentFile> = core
        .attachments()
        .list()?
        .into_iter()
        .filter(|f| &f.project == project)
        .collect();
    let now = crate::agents::now_ms();
    Ok(ContextResponse::Usage {
        files: u32::try_from(files.len()).unwrap_or(u32::MAX),
        bytes: files.iter().map(|f| f.bytes).sum(),
        removable: u32::try_from(files.iter().filter(|f| cleanable(f, now)).count())
            .unwrap_or(u32::MAX),
    })
}

/// `context.clean_up`: removes the project's attachments no message used
/// in the last day; answers what is left.
pub(crate) fn clean_up(core: &Core, project: &ProjectId) -> Result<ContextResponse> {
    let now = crate::agents::now_ms();
    let old: Vec<RelPath> = core
        .attachments()
        .list()?
        .into_iter()
        .filter(|f| &f.project == project && cleanable(f, now))
        .map(|f| f.path)
        .collect();
    core.attachments().remove(project, &old)?;
    usage(core, project)
}

fn cleanable(file: &AttachmentFile, now: u64) -> bool {
    file.used_ms.saturating_add(RECENT_MS) <= now
}

/// After a restart: each project's old `.ovra-attachments` folder moves
/// into Ovra's data folder, then old attachments go.
pub(crate) fn after_restart(core: &Core) {
    if let Ok(projects) = core.project_store().list() {
        for project in projects {
            let from = std::path::Path::new(&project.root).join(PREFIX);
            if let Err(e) = core.attachments().adopt(&project.id, &from) {
                tracing::warn!("moving {} in: {}", from.display(), e.message);
            }
        }
    }
    tidy(core, crate::agents::now_ms());
}

/// [`tidy`], at most once an hour.
fn tidy_now_and_then(core: &Core) {
    let now = crate::agents::now_ms();
    {
        let mut last = core
            .attachments_tidied()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if last.is_some_and(|at| now < at.saturating_add(TIDY_EVERY_MS)) {
            return;
        }
        *last = Some(now);
    }
    tidy(core, now);
}

/// Removes what [`old`] picks.
fn tidy(core: &Core, now: u64) {
    let Ok(files) = core.attachments().list() else {
        return;
    };
    let mut by_project: std::collections::BTreeMap<&ProjectId, Vec<RelPath>> =
        std::collections::BTreeMap::new();
    for file in old(&files, now, LIMIT) {
        by_project
            .entry(&file.project)
            .or_default()
            .push(file.path.clone());
    }
    for (project, paths) in by_project {
        if let Err(e) = core.attachments().remove(project, &paths) {
            tracing::warn!("removing old attachments: {}", e.message);
        }
    }
}

/// The attachments to remove at `now`: each one unused for a month, then,
/// while the rest take more than `limit`, the least recently used of them,
/// but never one used in the last day.
fn old(files: &[AttachmentFile], now: u64, limit: u64) -> Vec<&AttachmentFile> {
    let (mut gone, mut kept): (Vec<&AttachmentFile>, Vec<&AttachmentFile>) = files
        .iter()
        .partition(|f| f.used_ms.saturating_add(UNUSED_MS) <= now);
    kept.sort_by_key(|f| f.used_ms);
    let mut total: u64 = kept.iter().map(|f| f.bytes).sum();
    for file in kept {
        if total <= limit || !cleanable(file, now) {
            break;
        }
        total -= file.bytes;
        gone.push(file);
    }
    gone
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, bytes: u64, used_ms: u64) -> AttachmentFile {
        AttachmentFile {
            project: ProjectId("p1".into()),
            path: RelPath::parse(name).unwrap_or_else(|e| panic!("{e}")),
            bytes,
            used_ms,
        }
    }

    fn names(files: Vec<&AttachmentFile>) -> Vec<&str> {
        files.iter().map(|f| f.path.as_str()).collect()
    }

    #[test]
    fn a_chip_names_an_attachment_by_the_old_folder() {
        assert_eq!(
            of(".ovra-attachments/shot.png").map(|p| p.as_str().to_owned()),
            Some("shot.png".into())
        );
        assert_eq!(
            of(".ovra-attachments/dropped/").map(|p| p.as_str().to_owned()),
            Some("dropped".into())
        );
        for project in [
            "src/a.rs",
            ".ovra-attachments",
            ".ovra-attachments/",
            ".ovra-attachmentsx/a",
        ] {
            assert_eq!(of(project), None, "{project}");
        }
        // A name cannot climb out of the folder.
        assert_eq!(of(".ovra-attachments/../secret"), None);
    }

    #[test]
    fn a_month_unused_goes_and_the_limit_takes_the_least_recently_used() {
        let now = 100 * DAY_MS;
        let files = [
            file("month.png", 1, now - UNUSED_MS),
            file("week.png", 60, now - 7 * DAY_MS),
            file("days.png", 30, now - 3 * DAY_MS),
            file("hour.png", 50, now - HOUR_MS),
        ];
        assert_eq!(names(old(&files, now, 1000)), ["month.png"]);
        // Over the limit: the oldest used go first, until the rest fit.
        assert_eq!(names(old(&files, now, 80)), ["month.png", "week.png"]);
        // Never one used in the last day, however far over.
        assert_eq!(
            names(old(&files, now, 0)),
            ["month.png", "week.png", "days.png"]
        );
    }

    #[test]
    fn clean_up_spares_what_a_message_used_today() {
        let now = 10 * DAY_MS;
        assert!(cleanable(&file("a.png", 1, now - DAY_MS), now));
        assert!(!cleanable(&file("a.png", 1, now - DAY_MS + 1), now));
    }
}
