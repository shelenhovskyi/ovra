//! Desktop apps an agent launched and drives (`docs/specs/desktop-apps.md`):
//! what the `desktop_*` tools do, who decides, and the `desktop.*`
//! requests for the person's Stop.
//!
//! An app runs as the person, outside the sandbox, so it starts only after
//! the person's yes: a card on each try until they press Always allow,
//! which saves the project rule `DesktopApps` (the switch). A deny rule
//! wins even under Bypass. An agent reaches only the apps its own session
//! launched.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::Core;
use crate::agents::{AgentHost, ToolRequest, now_ms};
use crate::path::RelPath;
use crate::policy::offer::Offer;
use crate::protocol::agents::{SessionId, SessionMode, ToolCall};
use crate::protocol::audit::AuditEvent;
use crate::protocol::desktop::{
    DesktopAppId, DesktopAppInfo, DesktopEvent, DesktopRequest, DesktopResponse,
};
use crate::protocol::permissions::{Decision, PermissionReason};
use crate::protocol::policy::{AccessLevel, PolicyAction, PolicyRule};
use crate::protocol::projects::ProjectId;
use crate::protocol::{ErrorCode, OkResponse, ProtocolError, Response};
use crate::services::{DesktopAction, ToolCaller};

type Result<T> = std::result::Result<T, ProtocolError>;

/// The card's tool name, and the project rule that is the switch.
pub(crate) const DESKTOP_APPS: &str = "DesktopApps";
/// Apps one session may run at once.
const MAX_APPS: usize = 3;
/// Programs that would run any command they are given: a shell or a
/// script interpreter is not an app to look at.
const NOT_APPS: [&str; 39] = [
    "sh",
    "bash",
    "zsh",
    "fish",
    "dash",
    "ksh",
    "csh",
    "tcsh",
    "busybox",
    "env",
    "cmd",
    "powershell",
    "pwsh",
    "wscript",
    "cscript",
    "mshta",
    "rundll32",
    "python",
    "python3",
    "node",
    "deno",
    "bun",
    "perl",
    "ruby",
    "php",
    "lua",
    "tclsh",
    "osascript",
    "open",
    "xargs",
    "nohup",
    "sudo",
    "doas",
    "nice",
    "timeout",
    "exec",
    "xdg-open",
    "start",
    "script",
];
/// The most words a command has, and the longest word.
const MAX_WORDS: usize = 64;
const MAX_WORD: usize = 4096;

#[derive(Debug, Default)]
pub(crate) struct State {
    inner: Mutex<Inner>,
}

#[derive(Debug, Default)]
struct Inner {
    next: u64,
    apps: Vec<DesktopAppInfo>,
    /// Apps that quit before they were recorded.
    ended: BTreeSet<DesktopAppId>,
}

impl State {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn forbidden(text: impl Into<String>) -> ProtocolError {
    ProtocolError::new(ErrorCode::Forbidden, text)
}

fn bad(text: impl Into<String>) -> ProtocolError {
    ProtocolError::new(ErrorCode::BadRequest, text)
}

fn switch_rule() -> PolicyRule {
    PolicyRule {
        tool: DESKTOP_APPS.to_owned(),
        pattern: None,
        action: PolicyAction::Auto,
        exact: false,
        from_approval: true,
        added_ms: None,
    }
}

/// The program's file name, for the card and the list.
fn name_of(program: &str) -> String {
    let trimmed = program.trim_end_matches(['/', '\\']);
    trimmed
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(trimmed)
        .to_owned()
}

impl Core {
    /// `desktop_launch`: starts `command` in `cwd` (relative to the
    /// caller's work dir). A program named by a relative path is looked up
    /// in the work dir; an absolute path or a bare name is used as given.
    pub async fn desktop_launch(
        &self,
        caller: &ToolCaller,
        command: &[String],
        cwd: Option<&str>,
    ) -> Result<DesktopAppInfo> {
        self.desktop_may_ask(caller)?;
        let Some(program) = command.first() else {
            return Err(bad("command is empty"));
        };
        if command.len() > MAX_WORDS
            || command
                .iter()
                .any(|w| w.len() > MAX_WORD || w.contains('\0'))
        {
            return Err(bad("command is too long"));
        }
        let bare = name_of(program).to_ascii_lowercase();
        // Windows drops a trailing dot or space from a name.
        let bare = bare.trim_end_matches(['.', ' ']);
        let stem = [".exe", ".com", ".bat", ".cmd"]
            .iter()
            .find_map(|ext| bare.strip_suffix(ext))
            .unwrap_or(bare);
        // `python3.12` is `python3`.
        let unversioned = stem.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
        let script = [".bat", ".cmd"].iter().any(|ext| bare.ends_with(ext));
        if script || NOT_APPS.contains(&stem) || NOT_APPS.contains(&unversioned) {
            return Err(forbidden(format!(
                "{bare} runs commands, not an app: launch the app's own program"
            )));
        }
        let dir = crate::servers::place(self, &caller.project, Some(&caller.session))?.dir;
        let cwd = RelPath::parse(cwd.unwrap_or(""))?.under(&dir);
        let mut command = command.to_vec();
        // A drive-relative `C:App` counts as relative too, so it is refused.
        // "Inside" is by name: a link in the work dir may point elsewhere,
        // as an absolute path may.
        let relative = !Path::new(program).is_absolute() && program.contains(['/', '\\', ':']);
        if relative {
            let inside = RelPath::parse(&program.replace('\\', "/"))?.under(&dir);
            command[0] = inside.to_string_lossy().into_owned();
        }
        let too_many = || {
            ProtocolError::new(
                ErrorCode::Conflict,
                format!("{MAX_APPS} apps already run for you: close one with desktop_close"),
            )
        };
        if self.desktop_count(&caller.session) >= MAX_APPS {
            return Err(too_many());
        }
        let name = name_of(&command[0]);
        self.desktop().ready()?;
        self.desktop_decide(caller, &name, &command, &cwd).await?;
        let id = {
            let mut inner = self.desktop_state().lock();
            inner.next += 1;
            DesktopAppId(inner.next.to_string())
        };
        let weak = self.downgrade();
        let ended_id = id.clone();
        let ended = Box::new(move || {
            if let Some(core) = weak.upgrade() {
                core.desktop_ended(&ended_id);
            }
        });
        // Ends the app if this call is dropped before it is recorded.
        let mut unrecorded = Unrecorded {
            core: self,
            id: Some(id.clone()),
        };
        let kind = self.desktop().launch(&id, &command, &cwd, ended).await?;
        let info = DesktopAppInfo {
            id: id.clone(),
            project: caller.project.clone(),
            session: caller.session.clone(),
            name,
            kind,
            started_ms: now_ms(),
        };
        let refused = {
            let mut inner = self.desktop_state().lock();
            // `session_ended` marks the session ended before it takes this
            // lock, so a session that ended meanwhile is seen here.
            let session_live = self
                .sessions()
                .find(&caller.session, |s| !s.stopping() && !s.status().is_ended())
                == Ok(true);
            let mine = inner
                .apps
                .iter()
                .filter(|a| a.session == caller.session)
                .count();
            if inner.ended.remove(&id) {
                Some(ProtocolError::new(
                    ErrorCode::Conflict,
                    format!("{} quit as soon as it started", info.name),
                ))
            } else if !session_live {
                Some(ProtocolError::new(
                    ErrorCode::Conflict,
                    "your session ended while the app started",
                ))
            } else if mine >= MAX_APPS {
                Some(too_many())
            } else {
                inner.apps.push(info.clone());
                None
            }
        };
        unrecorded.id = None;
        if let Some(error) = refused {
            self.desktop().close(&id);
            return Err(error);
        }
        crate::audit::record(
            self,
            &caller.project,
            Some(&caller.session),
            AuditEvent::DesktopAppLaunched {
                app: id.0.clone(),
                name: info.name.clone(),
                command,
                cwd: cwd.to_string_lossy().into_owned(),
            },
        );
        self.emit(DesktopEvent::Changed {
            project: caller.project.clone(),
        });
        Ok(info)
    }

    /// `desktop_snapshot`: the windows and elements of the caller's app.
    pub async fn desktop_snapshot(&self, caller: &ToolCaller, app: &str) -> Result<String> {
        let id = self.desktop_own(caller, app)?;
        self.desktop().snapshot(&id).await
    }

    /// `desktop_click`, `desktop_type`, `desktop_key`.
    pub async fn desktop_act(
        &self,
        caller: &ToolCaller,
        app: &str,
        action: DesktopAction,
    ) -> Result<()> {
        let id = self.desktop_own(caller, app)?;
        self.desktop().act(&id, action).await
    }

    /// `desktop_screenshot`: the app's front window, PNG in base64.
    pub async fn desktop_screenshot(&self, caller: &ToolCaller, app: &str) -> Result<String> {
        let id = self.desktop_own(caller, app)?;
        self.desktop().screenshot(&id).await
    }

    /// `desktop_close`.
    pub fn desktop_close(&self, caller: &ToolCaller, app: &str) -> Result<()> {
        let id = self.desktop_own(caller, app)?;
        self.desktop_end(&id, "agent");
        Ok(())
    }

    fn desktop_count(&self, session: &SessionId) -> usize {
        self.desktop_state()
            .lock()
            .apps
            .iter()
            .filter(|a| &a.session == session)
            .count()
    }

    /// The caller's own running app `app`.
    fn desktop_own(&self, caller: &ToolCaller, app: &str) -> Result<DesktopAppId> {
        self.desktop_state()
            .lock()
            .apps
            .iter()
            .find(|a| a.id.0 == app && a.session == caller.session)
            .map(|a| a.id.clone())
            .ok_or_else(|| {
                ProtocolError::new(
                    ErrorCode::NotFound,
                    format!("no app {app} of yours runs: start one with desktop_launch"),
                )
            })
    }

    /// Research and planning sessions never launch an app.
    fn desktop_may_ask(&self, caller: &ToolCaller) -> Result<()> {
        let (research, planning) = self.sessions().find(&caller.session, |s| {
            let info = s.info();
            (info.mode == SessionMode::Research, info.planning)
        })?;
        if research {
            return Err(forbidden("a research session launches no apps"));
        }
        if planning {
            return Err(forbidden(
                "Plan first: the person has not approved your plan yet, so Ovra launches no app",
            ));
        }
        Ok(())
    }

    /// A `DesktopApps` deny rule refuses, even under Bypass; Bypass or an
    /// allow rule (the switch) without an ask rule launches; otherwise the
    /// person is asked.
    async fn desktop_decide(
        &self,
        caller: &ToolCaller,
        name: &str,
        command: &[String],
        cwd: &Path,
    ) -> Result<()> {
        let host = AgentHost::new(
            caller.session.clone(),
            caller.project.clone(),
            self.sessions().clone(),
            self.sink(),
        );
        let rules = self
            .project_store()
            .policy(&caller.project)
            .map(|p| p.rules)
            .unwrap_or_default();
        let has = |action| {
            rules
                .iter()
                .any(|r| r.tool == DESKTOP_APPS && r.action == action)
        };
        if has(PolicyAction::Deny) {
            return Err(forbidden(
                "the project's policy refuses desktop apps (DesktopApps): ask the person if one is needed",
            ));
        }
        if host.task_level(self) == Some(AccessLevel::Bypass)
            || (!has(PolicyAction::Ask) && has(PolicyAction::Auto))
        {
            return Ok(());
        }
        let tool = ToolRequest {
            name: DESKTOP_APPS.to_owned(),
            input: serde_json::json!({"command": command, "cwd": cwd}),
            call: ToolCall::default(),
            written: None,
        };
        let title = format!("Let the agent run and use {name}?");
        let reason = PermissionReason {
            text: "It runs as you, outside the sandbox, until the agent closes it.".to_owned(),
            kind: None,
        };
        let always = |_: Option<&Path>, _: Option<&_>| Offer::from(Some(switch_rule()));
        let answer = host
            .ask_person(&tool, Some(title), Some(reason), always)
            .await;
        if answer.decision == Decision::Allow {
            Ok(())
        } else {
            Err(forbidden(format!("the person did not let you run {name}")))
        }
    }

    fn desktop_end(&self, id: &DesktopAppId, why: &str) {
        self.desktop().close(id);
        self.desktop_forget(id, why);
    }

    /// The app quit by itself.
    fn desktop_ended(&self, id: &DesktopAppId) {
        let known = {
            let mut inner = self.desktop_state().lock();
            let known = inner.apps.iter().any(|a| &a.id == id);
            if !known {
                inner.ended.insert(id.clone());
            }
            known
        };
        if known {
            self.desktop_forget(id, "quit");
        }
    }

    fn desktop_forget(&self, id: &DesktopAppId, why: &str) {
        let gone = {
            let mut inner = self.desktop_state().lock();
            let at = inner.apps.iter().position(|a| &a.id == id);
            at.map(|at| inner.apps.remove(at))
        };
        if let Some(info) = gone {
            crate::audit::record(
                self,
                &info.project,
                Some(&info.session),
                AuditEvent::DesktopAppClosed {
                    app: info.id.0,
                    name: info.name,
                    why: why.to_owned(),
                },
            );
            self.emit(DesktopEvent::Changed {
                project: info.project,
            });
        }
    }

    fn desktop_list(&self, project: &ProjectId) -> Vec<DesktopAppInfo> {
        self.desktop_state()
            .lock()
            .apps
            .iter()
            .filter(|a| &a.project == project)
            .cloned()
            .collect()
    }
}

/// Closes an app whose launch call was dropped before it was recorded.
struct Unrecorded<'a> {
    core: &'a Core,
    id: Option<DesktopAppId>,
}

impl Drop for Unrecorded<'_> {
    fn drop(&mut self) {
        if let Some(id) = self.id.take() {
            self.core.desktop().close(&id);
        }
    }
}

/// A session ended: the apps it launched close with it.
pub(crate) fn session_ended(core: &Core, session: &SessionId) {
    let ids: Vec<_> = core
        .desktop_state()
        .lock()
        .apps
        .iter()
        .filter(|a| &a.session == session)
        .map(|a| a.id.clone())
        .collect();
    for id in ids {
        core.desktop_end(&id, "session");
    }
}

pub(crate) fn handle(core: &Core, request: DesktopRequest) -> Result<Response> {
    match request {
        DesktopRequest::List { project } => Ok(Response::Desktop(DesktopResponse::List(
            core.desktop_list(&project),
        ))),
        DesktopRequest::Close { project, id } => {
            if !core.desktop_list(&project).iter().any(|a| a.id == id) {
                return Err(ProtocolError::new(ErrorCode::NotFound, "no such app"));
            }
            core.desktop_end(&id, "person");
            Ok(Response::Ok(OkResponse::Ok))
        }
    }
}

#[cfg(test)]
mod tests;
