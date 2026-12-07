//! `ext.*`: what the person added, switched and removed. The folders are
//! the [`Extensions`] service's; the decisions are made here.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use super::{AcceptedExt, Manifest, adds_reach, sentences};
use crate::Core;
use crate::protocol::ext::{
    ExtBackground, ExtEvent, ExtRequest, ExtResponse, ExtRow, ExtState, Inspected,
};
use crate::protocol::projects::ProjectId;
use crate::protocol::terminals::TerminalsResponse;
use crate::protocol::{ErrorCode, OkResponse, ProtocolError, Response};
use crate::services::{ExtFolder, ExtListed, Extensions, NetProxy};

#[derive(Debug)]
pub(crate) struct State {
    service: Arc<dyn Extensions>,
    /// Held while the person's choices are read, changed and written back.
    changing: Mutex<Removed>,
    /// The screens open now (`screens.rs`).
    pub(super) screens: Mutex<super::screens::Screens>,
    /// Background runs and the events waiting for them.
    pub(super) background: super::background::State,
    /// Runs of agent tools so far, for their log names.
    pub(super) runs: std::sync::atomic::AtomicU64,
    /// The last runs of each extension, for `ext_logs`.
    pub(super) recent: super::drafts::Recent,
    /// Each draft tool ever let run unasked, by session and full name: a
    /// call of that name runs only a Python tool that only reads, so a
    /// draft changed between the decision and the call runs nothing more.
    unasked: Mutex<Unasked>,
}

/// See [`State::unasked`].
pub(super) type Unasked = std::collections::BTreeSet<(crate::protocol::agents::SessionId, String)>;

/// What `ext.remove` dropped in this run, for `ext.undo_remove`: the
/// record, or `None` for a folder Ovra never added.
type Removed = BTreeMap<String, Option<AcceptedExt>>;

impl State {
    pub(crate) fn new(service: Arc<dyn Extensions>, netproxy: Option<Arc<dyn NetProxy>>) -> Self {
        Self {
            service,
            changing: Mutex::new(BTreeMap::new()),
            screens: Mutex::default(),
            background: super::background::State::new(netproxy),
            runs: std::sync::atomic::AtomicU64::new(0),
            recent: super::drafts::Recent::default(),
            unasked: Mutex::default(),
        }
    }

    pub(super) fn service(&self) -> &dyn Extensions {
        self.service.as_ref()
    }

    /// See the `unasked` field.
    pub(super) fn unasked(&self) -> std::sync::MutexGuard<'_, Unasked> {
        self.unasked.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Held while the accepted record is read, changed and written back.
    pub(super) fn lock_changing(&self) -> std::sync::MutexGuard<'_, Removed> {
        self.changing.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub(crate) async fn handle(core: &Core, request: ExtRequest) -> Result<Response, ProtocolError> {
    let request = match request {
        ExtRequest::Format {
            project,
            path,
            text,
        } => {
            let formatted = super::run::format(core, &project, &path, &text).await?;
            return Ok(Response::Ext(ExtResponse::Formatted(formatted)));
        }
        ExtRequest::Lint {
            project,
            path,
            text,
        } => {
            let found = super::run::lint(core, &project, &path, &text).await?;
            return Ok(Response::Ext(ExtResponse::Linted(found)));
        }
        ExtRequest::Viewers { project, path } => {
            let offered = super::screens::viewers(core, &project, &path).await?;
            return Ok(Response::Ext(ExtResponse::Viewers(offered)));
        }
        ExtRequest::Commands { project } => {
            let listed = super::commands::commands(core, &project).await;
            return Ok(Response::Ext(ExtResponse::Commands(listed)));
        }
        ExtRequest::Run {
            project,
            ext,
            index,
            line,
            size,
        } => {
            let id = super::commands::run(core, &project, &ext, index, &line, size).await?;
            return Ok(Response::Terminals(TerminalsResponse::Opened { id }));
        }
        request => request,
    };
    let removing = match &request {
        ExtRequest::Remove { id } => Some(id.clone()),
        _ => None,
    };
    let worker = core.clone();
    // Reading and copying folders blocks; each request does it on its own
    // thread.
    let (response, changed) = tokio::task::spawn_blocking(move || answer(&worker, request))
        .await
        .map_err(|_| ProtocolError::new(ErrorCode::Internal, "the extension call stopped"))??;
    if changed {
        core.emit(ExtEvent::Changed);
        crate::lsp::stop_turned_off(core).await;
        super::background::stop_off(core).await;
    }
    if let Some(id) = removing {
        core.language_servers().forget_ext(&id);
    }
    Ok(response)
}

fn ok() -> Response {
    Response::Ok(OkResponse::Ok)
}

/// The answer, and whether anything changed.
fn answer(core: &Core, request: ExtRequest) -> Result<(Response, bool), ProtocolError> {
    let state = core.ext();
    let service = state.service.as_ref();
    let mut removed = state
        .changing
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    match request {
        ExtRequest::List { project } => {
            let screens = core.screens_here();
            let (rows, reloaded) = list(service, project.as_ref(), Bare::of(core), screens)?;
            Ok((Response::Ext(ExtResponse::List(rows)), reloaded))
        }
        ExtRequest::Inspect { folder } => {
            let bare = Bare::of(core);
            let read = service.inspect(absolute(&folder)?)?;
            // A draft's reach was allowed for one project: adding it for
            // every project asks again.
            let prior = service
                .accepted()?
                .extensions
                .remove(&read.manifest.id)
                .filter(|p| p.draft.is_none());
            let m = &read.manifest;
            Ok((
                Response::Ext(ExtResponse::Inspected(Inspected {
                    id: m.id.clone(),
                    name: m.name.clone(),
                    version: m.version.clone(),
                    description: m.description.clone(),
                    sentences: sentences(m),
                    hash: read.hash.clone(),
                    replaces: prior.as_ref().map(|p| p.manifest.version.clone()),
                    asks: prior.is_none_or(|p| adds_reach(&p.manifest, m)),
                    needs_sandbox: bare.needs(m),
                    background: background(m),
                })),
                false,
            ))
        }
        ExtRequest::Add {
            folder,
            hash,
            unsandboxed,
        } => {
            let added = service.add(absolute(&folder)?, &hash)?;
            let mut accepted = service.accepted()?;
            let id = added.manifest.id.clone();
            // An update keeps where the person turned it off; one that
            // brings more was read and pressed again, so it keeps them too.
            // "Run without the sandbox" is asked again with more reach.
            // Settings values stay; those the update no longer fits read
            // as its defaults.
            // A draft's choices were for one project: the person's Add
            // starts afresh.
            let prior = accepted
                .extensions
                .remove(&id)
                .filter(|p| p.draft.is_none());
            let (on, off_in, unsandboxed, values) = prior.map_or(
                (true, Default::default(), unsandboxed, Default::default()),
                |p| {
                    let kept = p.unsandboxed && !adds_reach(&p.manifest, &added.manifest);
                    (p.on, p.off_in, unsandboxed || kept, p.values)
                },
            );
            accepted.extensions.insert(
                id.clone(),
                AcceptedExt {
                    hash: added.hash,
                    manifest: added.manifest,
                    on,
                    off_in,
                    unsandboxed,
                    failures: 0,
                    values,
                    draft: None,
                },
            );
            service.set_accepted(&accepted)?;
            removed.remove(&id);
            Ok((ok(), true))
        }
        ExtRequest::Remove { id } => {
            let mut accepted = service.accepted()?;
            // A draft's folder is the task's: nothing to move aside.
            if accepted
                .extensions
                .get(&id)
                .is_none_or(|r| r.draft.is_none())
            {
                service.remove(&id)?;
            }
            let record = accepted.extensions.remove(&id);
            if record.is_some() {
                service.set_accepted(&accepted)?;
            }
            removed.insert(id, record);
            Ok((ok(), true))
        }
        ExtRequest::UndoRemove { id } => {
            let Some(record) = removed.get(&id).cloned() else {
                return Err(ProtocolError::new(
                    ErrorCode::NotFound,
                    format!("{id} was not removed"),
                ));
            };
            if record.as_ref().is_none_or(|r| r.draft.is_none()) {
                service.undo_remove(&id)?;
            }
            if let Some(record) = record {
                let mut accepted = service.accepted()?;
                accepted.extensions.insert(id.clone(), record);
                service.set_accepted(&accepted)?;
            }
            removed.remove(&id);
            Ok((ok(), true))
        }
        ExtRequest::Set { id, on } => {
            change(service, &id, !on, |ext| {
                ext.on = on;
                ext.failures = 0;
                Ok(())
            })?;
            Ok((ok(), true))
        }
        ExtRequest::SetUnsandboxed { id, on } => {
            change(service, &id, false, |ext| {
                ext.unsandboxed = on;
                Ok(())
            })?;
            Ok((ok(), true))
        }
        ExtRequest::SetHere { id, project, on } => {
            change(service, &id, !on, |ext| {
                if on {
                    ext.off_in.remove(&project);
                } else {
                    ext.off_in.insert(project);
                }
                Ok(())
            })?;
            Ok((ok(), true))
        }
        ExtRequest::SetSetting { id, key, value } => {
            change(service, &id, false, |ext| {
                super::settings::set(&ext.manifest, &mut ext.values, &key, value)
            })?;
            Ok((ok(), true))
        }
        ExtRequest::Format { .. }
        | ExtRequest::Lint { .. }
        | ExtRequest::Viewers { .. }
        | ExtRequest::Commands { .. }
        | ExtRequest::Run { .. } => Err(ProtocolError::new(
            ErrorCode::Internal,
            "this request is answered before it reaches here",
        )),
    }
}

fn absolute(folder: &str) -> Result<&Path, ProtocolError> {
    let path = Path::new(folder);
    if path.is_absolute() {
        Ok(path)
    } else {
        Err(ProtocolError::new(
            ErrorCode::BadRequest,
            "the folder must be a full path",
        ))
    }
}

/// Changes the person's choices for a `ready` extension, a live draft's
/// change taken first. `turning_off` a draft needs no fresh files: the
/// person can always turn one off.
fn change(
    service: &dyn Extensions,
    id: &str,
    turning_off: bool,
    edit: impl FnOnce(&mut AcceptedExt) -> Result<(), ProtocolError>,
) -> Result<(), ProtocolError> {
    let (mut accepted, listed, _) = fresh(service).ok_or_else(|| {
        ProtocolError::new(ErrorCode::Unavailable, "Ovra cannot read its extensions")
    })?;
    let listed = listed.into_iter().find(|l| l.id == id);
    let Some(ext) = accepted.extensions.get_mut(id) else {
        return Err(ProtocolError::new(
            ErrorCode::NotFound,
            format!("{id} was not added"),
        ));
    };
    let off_anyway = turning_off && ext.draft.is_some();
    if !off_anyway && state_of(listed.as_ref().map(|l| &l.read), Some(ext)) != ExtState::Ready {
        return Err(ProtocolError::new(
            ErrorCode::Conflict,
            "its files changed since it was added; add it again first",
        ));
    }
    edit(ext)?;
    service.set_accepted(&accepted)
}

fn state_of(read: Option<&Result<ExtFolder, String>>, accepted: Option<&AcceptedExt>) -> ExtState {
    match (read, accepted) {
        (Some(Err(_)), _) => ExtState::Unreadable,
        (Some(Ok(folder)), Some(a)) if folder.hash == a.hash => ExtState::Ready,
        _ => ExtState::Changed,
    }
}

/// Where no sandbox can hold an extension's programs now: its language
/// servers, formatters and linters, or its background command.
#[derive(Debug, Clone, Copy)]
struct Bare {
    tools: bool,
    background: bool,
}

impl Bare {
    fn of(core: &Core) -> Self {
        let service = core.language_servers();
        Self {
            tools: service.sandbox().is_none(),
            background: service.background_sandbox().is_none(),
        }
    }

    /// Whether some of `m`'s programs run only by the person's "Run
    /// without the sandbox".
    fn needs(self, m: &Manifest) -> bool {
        let tools = !m.languages.is_empty() || !m.formatters.is_empty() || !m.linters.is_empty();
        (self.tools && tools) || (self.background && m.background.is_some())
    }
}

/// What `m`'s background command gets and where it may send it.
fn background(m: &Manifest) -> Option<ExtBackground> {
    m.background.as_ref().map(|b| ExtBackground {
        events: b.events.clone(),
        hosts: b.hosts.clone(),
    })
}

fn list(
    service: &dyn Extensions,
    project: Option<&ProjectId>,
    bare: Bare,
    screens: super::screens::ScreensHere,
) -> Result<(Vec<ExtRow>, bool), ProtocolError> {
    let (all, listed, reloaded) = fresh(service).ok_or_else(|| {
        ProtocolError::new(ErrorCode::Unavailable, "Ovra cannot read its extensions")
    })?;
    let accepted = all.extensions;
    let rows = listed
        .into_iter()
        .map(|ExtListed { id, read }| {
            let record = accepted.get(&id);
            let state = state_of(Some(&read), record);
            let off_here = record
                .zip(project)
                .is_some_and(|(r, p)| r.off_in.contains(p));
            let on = state == ExtState::Ready && record.is_some_and(|r| r.on);
            match read {
                Ok(folder) => {
                    let m = folder.manifest;
                    let settings = record
                        .map(|r| super::settings::form(&m, &r.values))
                        .unwrap_or_default();
                    ExtRow {
                        draft: record.is_some_and(|r| r.draft.is_some()),
                        background: background(&m),
                        needs_sandbox: bare.needs(&m),
                        unsandboxed: record.is_some_and(|r| r.unsandboxed),
                        screens_off: screens.off().filter(|_| !m.viewers.is_empty()),
                        sentences: sentences(&m),
                        id,
                        name: m.name,
                        version: m.version,
                        description: m.description,
                        on,
                        off_here,
                        state,
                        problem: None,
                        settings,
                    }
                }
                Err(problem) => ExtRow {
                    draft: record.is_some_and(|r| r.draft.is_some()),
                    name: record.map_or_else(|| id.clone(), |r| r.manifest.name.clone()),
                    version: record
                        .map(|r| r.manifest.version.clone())
                        .unwrap_or_default(),
                    id,
                    description: String::new(),
                    sentences: Vec::new(),
                    on,
                    off_here,
                    state,
                    needs_sandbox: false,
                    unsandboxed: record.is_some_and(|r| r.unsandboxed),
                    screens_off: None,
                    problem: Some(problem),
                    settings: Vec::new(),
                    background: None,
                },
            }
        })
        .collect();
    Ok((rows, reloaded))
}

/// What Ovra's extensions folder holds, then each live draft as read
/// from its own folder now; a draft whose id changed reads as unreadable.
fn listing(service: &dyn Extensions, accepted: &super::Accepted) -> Vec<ExtListed> {
    let mut listed = service.list();
    for (id, ext) in &accepted.extensions {
        let Some(draft) = &ext.draft else { continue };
        listed.retain(|l| &l.id != id);
        let read = service
            .inspect_draft(&draft.root, &draft.folder)
            .map_err(|e| e.message)
            .and_then(|f| {
                if &f.manifest.id == id {
                    Ok(f)
                } else {
                    Err(format!("its id is now {}", f.manifest.id))
                }
            });
        listed.push(ExtListed {
            id: id.clone(),
            read,
        });
    }
    listed
}

/// The person's choices and what is in each extension's folder now,
/// read once. Takes each live draft's change that adds no reach (ADR
/// 0031, amendment 2026-12-06): its new files and manifest stand for the
/// accepted ones. One that adds reach stays as it was, off until the
/// person allows it again. Whether any changed. The caller holds
/// `changing`.
fn fresh(service: &dyn Extensions) -> Option<(super::Accepted, Vec<ExtListed>, bool)> {
    let mut accepted = service.accepted().ok()?;
    let listed = listing(service, &accepted);
    let mut changed = false;
    for (id, ext) in accepted
        .extensions
        .iter_mut()
        .filter(|(_, e)| e.draft.is_some())
    {
        let Some(Ok(folder)) = listed.iter().find(|l| &l.id == id).map(|l| &l.read) else {
            continue;
        };
        if folder.hash != ext.hash && !adds_reach(&ext.manifest, &folder.manifest) {
            ext.hash = folder.hash.clone();
            ext.manifest = folder.manifest.clone();
            changed = true;
        }
    }
    let changed = changed && service.set_accepted(&accepted).is_ok();
    Some((accepted, listed, changed))
}

/// [`fresh`] with `changing` held; tells the front end of a reload.
fn reload(core: &Core) -> Option<(super::Accepted, Vec<ExtListed>)> {
    let state = core.ext();
    let (accepted, listed, changed) = {
        let _changing = state.lock_changing();
        fresh(state.service())?
    };
    if changed {
        core.emit(ExtEvent::Changed);
    }
    Some((accepted, listed))
}

/// The extensions on in `project` now: their switch is on, they are not
/// off there, their files are the ones the person added and the project
/// is trusted. Levels 2 and 3 and background runs ask this. It hashes
/// every extension's files: call it off the async threads.
pub(crate) fn on_in(core: &Core, project: &ProjectId) -> Vec<AcceptedExt> {
    if !core.project_store().get(project).is_ok_and(|p| p.trusted) {
        return Vec::new();
    }
    on_here(core, project)
}

/// Extension `id` when it is on and its files are the ones the person
/// added, whatever the project. It hashes the extension's files: call it
/// off the async threads.
pub(super) fn ready(core: &Core, id: &str) -> Option<AcceptedExt> {
    let (accepted, listed) = reload(core)?;
    let listed = listed.into_iter().find(|l| l.id == id)?;
    let ext = accepted.extensions.get(id)?.clone();
    let hash = listed.read.ok()?.hash;
    (ext.on && hash == ext.hash).then_some(ext)
}

/// Counts one more failure of `id`'s background command in a row, or
/// clears the count; the fifth turns it off. Returns whether it did.
pub(super) fn count_failure(core: &Core, id: &str, failed: bool) -> bool {
    let state = core.ext();
    let _changing = state
        .changing
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let Ok(mut accepted) = state.service.accepted() else {
        return false;
    };
    let Some(ext) = accepted.extensions.get_mut(id) else {
        return false;
    };
    ext.failures = if failed { ext.failures + 1 } else { 0 };
    let turned_off = ext.on && ext.failures >= super::background::MAX_FAILURES;
    if turned_off {
        ext.on = false;
    }
    let _ = state.service.set_accepted(&accepted);
    turned_off
}

/// [`on_in`] for any project, trusted or not: for screens (level 4),
/// which see only the one file they opened.
pub(crate) fn on_here(core: &Core, project: &ProjectId) -> Vec<AcceptedExt> {
    let Some((accepted, listed)) = reload(core) else {
        return Vec::new();
    };
    let hashes: BTreeMap<String, String> = listed
        .into_iter()
        .filter_map(|l| l.read.ok().map(|f| (l.id, f.hash)))
        .collect();
    accepted
        .extensions
        .into_iter()
        .filter(|(id, ext)| {
            ext.on
                && !ext.off_in.contains(project)
                && ext.draft.as_ref().is_none_or(|d| d.project == *project)
                && hashes.get(id) == Some(&ext.hash)
        })
        .map(|(_, ext)| ext)
        .collect()
}

#[cfg(test)]
mod tests;
