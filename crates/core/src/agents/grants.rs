//! `agents.grant` and `agents.revoke`: the person lets a task use a folder
//! or file beyond its boundary (`docs/specs/task-boundary.md`, "Grants").
//! The sandbox adds the task's grants to each command from the next one
//! on, and holds its own line on what they reach
//! (`SandboxProfile::grants`); the core refuses here what it can tell by
//! the path alone, so the person hears it at once.

use std::path::{Component, Path, PathBuf};

use super::requests::Ctx;
use crate::protected::{AGENT_STATE_IN_HOME, COPIES_DIR, KEYS_IN_HOME, RUNS_AS_PERSON_IN_HOME};
use crate::protocol::agents::{Agreed, BoundaryGrant, SessionId};
use crate::protocol::audit::{AuditEvent, DecidedBy};
use crate::protocol::{ErrorCode, ProtocolError};

/// The most grants a task holds: each is a folder of the profile.
const MAX_GRANTS: usize = 32;

/// Gives `path` to `session`'s task, writable with `write`, or with
/// `None` takes it back; on every session of the task, as
/// `agents.set_access` sets its level.
pub(super) fn change(
    ctx: &Ctx<'_>,
    session: &SessionId,
    path: &str,
    write: Option<bool>,
    by: &DecidedBy,
) -> Result<(), ProtocolError> {
    let sessions = ctx.sessions;
    let core = sessions
        .core()
        .ok_or_else(|| ProtocolError::new(ErrorCode::Unavailable, "Ovra is shutting down"))?;
    // Known, or `not_found`.
    let project = sessions.find(session, |s| s.info().project)?;
    let path = clean(path)?;
    if let Some(write) = write {
        if !core.sandbox_contains_commands() {
            return Err(bad(
                "only a task whose commands run in the sandbox can be given folders".to_owned(),
            ));
        }
        let root = core.root(&project)?;
        checked(&path, write, core.data_dir(), &root)?;
    }
    let path = path.to_string_lossy().into_owned();
    // Read and written with the task list held, so two changes at once
    // both count, and a part set up meanwhile either is listed here or
    // takes the grants when it joins.
    let told = crate::orchestration::with_task_sessions(&core, session, |task| {
        let mut grants = sessions.find(session, |s| s.info().grants)?;
        grants.retain(|g| g.path != path);
        if let Some(write) = write {
            if grants.len() >= MAX_GRANTS {
                return Err(bad(format!(
                    "a task holds at most {MAX_GRANTS} folders beyond its boundary"
                )));
            }
            grants.push(BoundaryGrant {
                path: path.clone(),
                write,
            });
        }
        Ok(task
            .iter()
            .filter_map(|id| {
                sessions
                    .find(id, |s| {
                        s.set_grants(&grants)
                            .then(|| (id.clone(), s.told(s.status().clone())))
                    })
                    .ok()
                    .flatten()
            })
            .collect::<Vec<_>>())
    })?;
    let event = match write {
        Some(write) => AuditEvent::Granted {
            path: path.clone(),
            write,
            phone: by.phone(),
        },
        None => AuditEvent::Revoked {
            path: path.clone(),
            phone: by.phone(),
        },
    };
    // One line for the task, on the session the person changed it from.
    if !told.is_empty() {
        crate::audit::record(&core, &project, Some(session), event);
    }
    for (_, event) in told {
        ctx.sink.emit(event);
    }
    Ok(())
}

/// Adds `item` of an agreement the person accepted to `session`'s task,
/// on every session of it, as [`change`] adds a grant.
pub(super) fn agree(
    ctx: &Ctx<'_>,
    session: &SessionId,
    item: Agreed,
    by: &DecidedBy,
) -> Result<(), ProtocolError> {
    let sessions = ctx.sessions;
    let core = sessions
        .core()
        .ok_or_else(|| ProtocolError::new(ErrorCode::Unavailable, "Ovra is shutting down"))?;
    let project = sessions.find(session, |s| s.info().project)?;
    let told = crate::orchestration::with_task_sessions(&core, session, |task| {
        let mut agreed = sessions.find(session, |s| s.info().agreed)?;
        if !agreed.contains(&item) {
            agreed.push(item);
        }
        Ok(task
            .iter()
            .filter_map(|id| {
                sessions
                    .find(id, |s| {
                        s.set_agreed(&agreed).then(|| s.told(s.status().clone()))
                    })
                    .ok()
                    .flatten()
            })
            .collect::<Vec<_>>())
    })?;
    if !told.is_empty() {
        crate::audit::record(
            &core,
            &project,
            Some(session),
            AuditEvent::Agreed {
                item,
                phone: by.phone(),
            },
        );
    }
    for event in told {
        ctx.sink.emit(event);
    }
    Ok(())
}

/// `path` without `.`, a doubled or last separator; refused when not
/// absolute, with `..`, or the whole disk.
pub(crate) fn clean(path: &str) -> Result<PathBuf, ProtocolError> {
    let given = Path::new(path);
    if !given.is_absolute() || given.components().any(|c| c == Component::ParentDir) {
        return Err(bad(format!("{path} is not an absolute path")));
    }
    let clean: PathBuf = given.components().collect();
    if clean.parent().is_none() {
        return Err(bad("a task cannot be given the whole disk".to_owned()));
    }
    Ok(clean)
}

/// Refuses what the path alone shows a grant must not reach: keys and
/// logins anywhere, a repository's git folder, Ovra's data `data`, and,
/// to write, what runs as the person, task copies, and the project `root`.
pub(crate) fn checked(
    path: &Path,
    write: bool,
    data: Option<&Path>,
    root: &Path,
) -> Result<(), ProtocolError> {
    let shown = path.display();
    let names: Vec<String> = path
        .components()
        .filter_map(|c| match c {
            Component::Normal(name) => Some(name.to_string_lossy().to_lowercase()),
            _ => None,
        })
        .collect();
    let holds = |list: &[&str]| {
        list.iter().any(|entry| {
            let parts: Vec<String> = entry.split('/').map(str::to_lowercase).collect();
            names.windows(parts.len()).any(|w| w == parts.as_slice())
        })
    };
    // An account's own folder too (`.claude-work`).
    let agent_state = names
        .iter()
        .any(|n| AGENT_STATE_IN_HOME.iter().any(|s| n.starts_with(s)));
    if agent_state || holds(&KEYS_IN_HOME) || crate::context::names_secret(&path.to_string_lossy())
    {
        return Err(bad(format!(
            "{shown} holds keys or passwords: a task never gets it"
        )));
    }
    if names.iter().any(|n| n == ".git") {
        return Err(bad(format!("{shown} is a repository's own git folder")));
    }
    if data.is_some_and(|data| path.starts_with(data) || data.starts_with(path)) {
        return Err(bad(format!("{shown} holds Ovra's own data")));
    }
    if write {
        if holds(&RUNS_AS_PERSON_IN_HOME) {
            return Err(bad(format!(
                "{shown} runs as you outside the sandbox: a task never changes it"
            )));
        }
        if names.iter().any(|n| n == COPIES_DIR) || path.starts_with(root) || root.starts_with(path)
        {
            return Err(bad(format!(
                "{shown} is the project's own folder: tasks change it through their copies"
            )));
        }
    }
    Ok(())
}

fn bad(why: String) -> ProtocolError {
    ProtocolError::new(ErrorCode::BadRequest, why)
}
