//! Live drafts (ADR 0031, amendment 2026-12-06; `docs/specs/extensions.md`,
//! "Live extensions"): a worker builds an extension in its own copy and
//! tries it without Ovra restarting. `ext_check` reads a draft, `ext_try`
//! makes it live after the person's Allow and runs one of its tools or
//! commands, `ext_logs` gives the end of its runs. A draft never takes the
//! id of an extension the person added, and is on only in its project.

use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use serde_json::Value;

use super::{AcceptedExt, Draft, Manifest, adds_reach, sentences};
use crate::Core;
use crate::agents::{AgentHost, ToolRequest};
use crate::path::RelPath;
use crate::protocol::agents::{AgentKind, SessionId, ToolCall, ToolKind};
use crate::protocol::ext::ExtEvent;
use crate::protocol::permissions::{Decision, PermissionReason};
use crate::protocol::projects::ProjectId;
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::{ExtFolder, ToolCaller, ToolRole};

type Result<T> = std::result::Result<T, ProtocolError>;

/// Runs kept per extension for `ext_logs`.
const KEPT_RUNS: usize = 10;
/// The end of each run's output kept.
const KEPT_OUTPUT: usize = 8 * 1024;

/// The last runs of each extension's tools and commands, newest last.
#[derive(Debug, Default)]
pub(crate) struct Recent(Mutex<BTreeMap<(ProjectId, String), VecDeque<Ran>>>);

#[derive(Debug, Clone)]
struct Ran {
    what: String,
    code: Option<i32>,
    output: String,
}

/// Keeps the end of a run of the draft `id`'s `what` in `project`.
pub(super) fn ran(
    core: &Core,
    project: &ProjectId,
    id: &str,
    what: &str,
    output: &str,
    code: Option<i32>,
) {
    let mut start = output.len().saturating_sub(KEPT_OUTPUT);
    while !output.is_char_boundary(start) {
        start += 1;
    }
    let mut recent = core
        .ext()
        .recent
        .0
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let runs = recent.entry((project.clone(), id.to_owned())).or_default();
    runs.push_back(Ran {
        what: what.to_owned(),
        code,
        output: output[start..].to_owned(),
    });
    while runs.len() > KEPT_RUNS {
        runs.pop_front();
    }
}

fn bad(message: &str) -> ProtocolError {
    ProtocolError::new(ErrorCode::BadRequest, message)
}

fn conflict(message: &str) -> ProtocolError {
    ProtocolError::new(ErrorCode::Conflict, message)
}

/// Where a draft is: its folder, the worker's own folder that holds it,
/// and its project.
struct Place {
    folder: PathBuf,
    root: PathBuf,
    project: ProjectId,
}

/// The draft folder `folder` names for a worker: relative to its own
/// folder, inside it. Its project, which must be trusted.
fn resolve(core: &Core, caller: &ToolCaller, folder: &str) -> Result<Place> {
    if caller.role != ToolRole::Worker {
        return Err(ProtocolError::new(
            ErrorCode::Forbidden,
            "only a worker makes extension drafts, in its own copy",
        ));
    }
    let rel = RelPath::parse(folder.trim_end_matches('/')).map_err(|_| {
        bad("folder is a path relative to your folder, such as .ovra/extensions/acme.firebase")
    })?;
    if rel.is_root() {
        return Err(bad("folder names the draft's folder, not your own"));
    }
    let cwd = core
        .sessions()
        .find(&caller.session, |s| {
            let live = !s.stopping() && !s.status().is_ended();
            live.then(|| s.launch().map(|l| l.cwd)).flatten()
        })
        .ok()
        .flatten()
        .ok_or_else(|| conflict("the session is not running"))?;
    let trusted = core
        .project_store()
        .get(&caller.project)
        .is_ok_and(|p| p.trusted);
    if !trusted {
        return Err(ProtocolError::new(
            ErrorCode::Forbidden,
            "extension drafts run only in a project the person trusts",
        ));
    }
    Ok(Place {
        folder: rel.under(&cwd),
        root: cwd,
        project: caller.project.clone(),
    })
}

/// Reads the draft at `place` off the async threads: its manifest checked
/// as Add checks it, and its hash. A link on the way, or what a draft
/// cannot bring yet, is refused.
async fn inspect(core: &Core, place: &Place) -> Result<ExtFolder> {
    let worker = core.clone();
    let (root, folder) = (place.root.clone(), place.folder.clone());
    let read =
        tokio::task::spawn_blocking(move || worker.ext().service().inspect_draft(&root, &folder))
            .await
            .map_err(|_| ProtocolError::new(ErrorCode::Internal, "reading the draft stopped"))??;
    let m = &read.manifest;
    // Background commands, screens and log sources read Ovra's copy of an
    // extension; a draft gets them with ext_event and ext_screen.
    if m.background.is_some()
        || !m.viewers.is_empty()
        || m.side_tab.is_some()
        || !m.log_sources.is_empty()
    {
        return Err(bad(
            "a draft cannot bring background, viewers, side_tab or log_sources yet; \
             leave them out to try the rest",
        ));
    }
    Ok(read)
}

/// The sentences of `m`, each on its own line.
fn said(m: &Manifest) -> String {
    let lines = sentences(m);
    if lines.is_empty() {
        "It brings nothing yet.".to_owned()
    } else {
        lines
            .iter()
            .map(|l| format!("- {l}"))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// Whether `ext` is the live draft at `folder` that `session` made.
fn ours(ext: &AcceptedExt, folder: &std::path::Path, session: &SessionId) -> bool {
    ext.draft
        .as_ref()
        .is_some_and(|d| d.folder == folder && d.session == *session)
}

/// Whether `m` may stand for `ext` in `project` without asking: it is on
/// there and brings nothing more.
fn quiet(ext: &AcceptedExt, project: &ProjectId, m: &Manifest) -> bool {
    ext.on && !ext.off_in.contains(project) && !adds_reach(&ext.manifest, m)
}

impl Core {
    /// `ext_check`: the checks Add makes, and the sentences the person will
    /// read. Nothing runs.
    pub async fn ext_check(&self, caller: &ToolCaller, folder: &str) -> Result<String> {
        let place = resolve(self, caller, folder)?;
        let read = inspect(self, &place).await.map_err(|e| {
            bad(&format!(
                "The draft does not pass Ovra's checks: {}",
                e.message
            ))
        })?;
        let m = &read.manifest;
        let taken = self
            .ext()
            .service()
            .accepted()?
            .extensions
            .get(&m.id)
            .is_some_and(|e| e.draft.is_none());
        let warning = if taken {
            "\nThe person added an extension with this id: give the draft another id."
        } else {
            ""
        };
        Ok(format!(
            "{} {} ({}) passes Ovra's checks: {} files. The person will read:\n{}{warning}",
            m.name,
            m.version,
            m.id,
            read.files,
            said(m)
        ))
    }

    /// `ext_try`: makes the draft at `folder` live in the caller's project
    /// (asking the person first when it is new, brings more than they
    /// allowed, or they turned it off here), then runs its tool `tool`
    /// with `input`, or its palette command titled `command`, as the
    /// caller's own call would run.
    pub async fn ext_try(
        &self,
        caller: &ToolCaller,
        folder: &str,
        tool: Option<&str>,
        command: Option<&str>,
        input: Value,
    ) -> Result<String> {
        if tool.is_some() && command.is_some() {
            return Err(bad("give tool or command, not both"));
        }
        let place = resolve(self, caller, folder)?;
        let read = inspect(self, &place).await?;
        let id = read.manifest.id.clone();
        let earlier = self.ext().service().accepted()?.extensions.remove(&id);
        if earlier.as_ref().is_some_and(|e| e.draft.is_none()) {
            return Err(conflict(
                "the person added an extension with this id; give the draft another id",
            ));
        }
        let ours = earlier
            .as_ref()
            .filter(|e| ours(e, &place.folder, &caller.session));
        let allowed = ours.is_some_and(|e| quiet(e, &place.project, &read.manifest));
        let host = AgentHost::new(
            caller.session.clone(),
            place.project.clone(),
            self.sessions().clone(),
            self.sink(),
        );
        if !allowed {
            ask(
                &host,
                &read.manifest,
                &place.folder,
                ours.map(|e| &e.manifest),
            )
            .await?;
        }
        let draft = Draft {
            folder: place.folder.clone(),
            root: place.root.clone(),
            project: place.project.clone(),
            session: caller.session.clone(),
        };
        self.make_live(&read, draft, !allowed).await?;
        let m = &read.manifest;
        match (tool, command) {
            (Some(tool), _) => self.try_tool(&host, caller, m, tool, input).await,
            (None, Some(title)) => self.try_command(&host, caller, m, title).await,
            (None, None) => Ok(format!(
                "{} (draft) is live in this project. Run its agent tools with ext_try tool \
                 (they reach no other session), its palette commands with ext_try command.",
                m.name
            )),
        }
    }

    /// Records the draft as live, unless its files changed since the
    /// person read them. Without `asked`, only while the record still
    /// allows it unasked: on, not off here, nothing more.
    pub(crate) async fn make_live(
        &self,
        read: &ExtFolder,
        draft: Draft,
        asked: bool,
    ) -> Result<()> {
        let worker = self.clone();
        let read = read.clone();
        let changed = tokio::task::spawn_blocking(move || {
            let state = worker.ext();
            let _changing = state.lock_changing();
            let now = state.service().inspect_draft(&draft.root, &draft.folder)?;
            if now.hash != read.hash {
                return Err(conflict(
                    "the draft changed while the person read it; call ext_try again",
                ));
            }
            let mut accepted = state.service().accepted()?;
            let id = read.manifest.id.clone();
            let earlier = accepted.extensions.remove(&id);
            if earlier.as_ref().is_some_and(|e| e.draft.is_none()) {
                return Err(conflict(
                    "the person added an extension with this id; give the draft another id",
                ));
            }
            let ours = earlier.filter(|e| ours(e, &draft.folder, &draft.session));
            if ours.is_none() {
                // Another draft took the id here: its runs are not this one's.
                state
                    .recent
                    .0
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .remove(&(draft.project.clone(), read.manifest.id.clone()));
            }
            if !asked
                && !ours
                    .as_ref()
                    .is_some_and(|e| quiet(e, &draft.project, &read.manifest))
            {
                return Err(conflict(
                    "the person changed the draft's switch meanwhile; call ext_try again",
                ));
            }
            let (values, off_in) = ours
                .map(|e| {
                    let mut off_in = e.off_in;
                    off_in.remove(&draft.project);
                    (e.values, off_in)
                })
                .unwrap_or_default();
            accepted.extensions.insert(
                id,
                AcceptedExt {
                    hash: read.hash,
                    manifest: read.manifest,
                    on: true,
                    off_in,
                    unsandboxed: false,
                    failures: 0,
                    values,
                    draft: Some(draft),
                },
            );
            state.service().set_accepted(&accepted)
        })
        .await
        .map_err(|_| ProtocolError::new(ErrorCode::Internal, "saving the draft stopped"))?;
        changed?;
        self.emit(ExtEvent::Changed);
        Ok(())
    }

    /// Runs the draft's tool `name` as an agent's call of it: asked or not
    /// by the task's access, like the call through its server.
    async fn try_tool(
        &self,
        host: &AgentHost,
        caller: &ToolCaller,
        m: &Manifest,
        name: &str,
        input: Value,
    ) -> Result<String> {
        if !m.agent_tools.iter().any(|t| t.name == name) {
            return Err(bad(&format!("the draft has no tool {name}")));
        }
        let server = super::agent_side::server_name(&m.id);
        let full = format!("{}{server}__{name}", crate::policy::MCP_PREFIX);
        let call = self
            .agent_runtime()
            .tool_call(AgentKind::Claude, &full, &input);
        let request = ToolRequest {
            name: full,
            input: input.clone(),
            call,
            written: None,
        };
        let answer = host.ask(request, None, None).await;
        if answer.decision == Decision::Deny {
            return Err(ProtocolError::new(
                ErrorCode::Forbidden,
                answer
                    .message
                    .unwrap_or_else(|| "The tool was not allowed.".to_owned()),
            ));
        }
        super::agent_side::call(
            self,
            &caller.session,
            &caller.project,
            &server,
            name,
            &input,
        )
        .await
        .map_err(|text| ProtocolError::new(ErrorCode::Unavailable, text))
    }

    /// Runs the draft's palette command titled `title` as the caller's own
    /// shell call would run, its output back to the agent (the person's
    /// press opens a terminal instead).
    async fn try_command(
        &self,
        host: &AgentHost,
        caller: &ToolCaller,
        m: &Manifest,
        title: &str,
    ) -> Result<String> {
        let Some(command) = m.commands.iter().find(|c| c.title == title) else {
            return Err(bad(&format!("the draft has no command titled {title}")));
        };
        let line = super::words::line(&command.run.program, &command.run.args);
        let request = ToolRequest {
            name: "Bash".to_owned(),
            input: serde_json::json!({"command": line, "description": title}),
            call: ToolCall {
                kind: ToolKind::Execute,
                command: Some(line.clone()),
                ..ToolCall::default()
            },
            written: None,
        };
        let answer = host.ask(request, None, None).await;
        if answer.decision == Decision::Deny {
            return Err(ProtocolError::new(
                ErrorCode::Forbidden,
                answer
                    .message
                    .unwrap_or_else(|| "The command was not allowed.".to_owned()),
            ));
        }
        let args = command.run.args.iter().map(Into::into).collect();
        let (code, output, cut) =
            super::agent_side::run(self, &caller.session, &command.run.program, args, false)
                .await?;
        ran(
            self,
            &caller.project,
            &m.id,
            &format!("command {title}"),
            &output,
            code,
        );
        let cut = if cut {
            "Only the end of its output is shown.\n"
        } else {
            ""
        };
        Ok(format!(
            "`{line}` exited with {}.\n{cut}{}",
            code.map_or_else(
                || "no code (stopped or cut off)".to_owned(),
                |c| c.to_string()
            ),
            crate::untrusted::untrusted(&format!("{} {title}", m.name), &output)
        ))
    }

    /// `ext_logs`: the end of the last runs of the draft's tools and
    /// commands, newest last.
    pub async fn ext_logs(&self, caller: &ToolCaller, folder: &str) -> Result<String> {
        let place = resolve(self, caller, folder)?;
        let read = inspect(self, &place).await?;
        // Only the runs of this draft, live from this folder in this
        // project: never another extension's that took the same id.
        let live = self
            .ext()
            .service()
            .accepted()?
            .extensions
            .get(&read.manifest.id)
            .and_then(|e| e.draft.as_ref())
            .is_some_and(|d| d.folder == place.folder && d.project == place.project);
        if !live {
            return Ok("The draft is not live in this project: call ext_try first.".to_owned());
        }
        let key = (place.project.clone(), read.manifest.id.clone());
        let runs: Vec<Ran> = self
            .ext()
            .recent
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&key)
            .map(|r| r.iter().cloned().collect())
            .unwrap_or_default();
        if runs.is_empty() {
            return Ok("Nothing of this draft ran yet.".to_owned());
        }
        Ok(runs
            .iter()
            .map(|r| {
                let code = r.code.map_or_else(|| "none".to_owned(), |c| c.to_string());
                format!(
                    "{} (exit {code}):\n{}",
                    r.what,
                    crate::untrusted::untrusted(&read.manifest.name, &r.output)
                )
            })
            .collect::<Vec<_>>()
            .join("\n\n"))
    }
}

/// Puts the draft to the person: what it would do, or only what it does
/// beyond `before`, the sentences they allowed. Never a rule, never by
/// policy or access level: only the person allows a draft.
async fn ask(
    host: &AgentHost,
    m: &Manifest,
    folder: &std::path::Path,
    before: Option<&Manifest>,
) -> Result<()> {
    let before = before.map(sentences);
    let all = sentences(m);
    let new: Vec<String> = all
        .iter()
        .filter(|s| before.as_ref().is_none_or(|b| !b.contains(s)))
        .cloned()
        .collect();
    let title = if before.is_some() {
        format!("{} (draft) now also wants to", m.name)
    } else {
        format!("{} (draft) wants to", m.name)
    };
    // More reach in the same words (a tool's description or line
    // changed): everything it brings, so the person reads what it is now.
    let text = match (new.is_empty(), all.is_empty()) {
        (false, _) => new.join("\n"),
        (true, false) => format!("What it brings changed. It now:\n{}", all.join("\n")),
        (true, true) => "Run as it is now, in this project only.".to_owned(),
    };
    let request = ToolRequest {
        name: format!("{}ext_try", crate::orchestration::IDE_TOOL_PREFIX),
        input: serde_json::json!({"folder": folder.to_string_lossy(), "extension": m.id}),
        call: ToolCall {
            kind: ToolKind::Other,
            ..ToolCall::default()
        },
        written: None,
    };
    let reason = PermissionReason { text, kind: None };
    let answer = host
        .ask_person(&request, Some(title), Some(reason), |_, _| {
            Default::default()
        })
        .await;
    match answer.decision {
        Decision::Allow => Ok(()),
        Decision::Deny => Err(ProtocolError::new(
            ErrorCode::Forbidden,
            answer
                .message
                .unwrap_or_else(|| "The person did not allow the draft.".to_owned()),
        )),
    }
}
