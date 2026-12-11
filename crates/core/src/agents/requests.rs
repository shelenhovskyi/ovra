//! Handling of `agents.*` and `permissions.*` requests.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::accounts;
use super::transcript::MAX_TEXT_BYTES;
use super::{AgentHost, Launch, Sessions};
use crate::orchestration::Written;
use crate::protocol::agents::{
    AgentKind, AgentMessage, AgentStatus, AgentsRequest, AgentsResponse, DEFAULT_ACCOUNT,
    MessageFrom, NotResumed, ProjectConfigReview, SessionId, SessionInfo, SessionMode,
    SessionTranscript, SetupState, TurnUsage,
};
use crate::protocol::audit::DecidedBy;
use crate::protocol::levels::{Level, LevelPick};
use crate::protocol::permissions::{
    Decision, PermissionAnswer, PermissionsEvent, PermissionsRequest, PermissionsResponse,
};
use crate::protocol::policy::AccessLevel;
use crate::protocol::projects::{Project, ProjectId};
use crate::protocol::review::ChangedBy;
use crate::protocol::{ErrorCode, OkResponse, ProtocolError, Response};
use crate::services::{
    AgentImage, AgentRuntime, AgentSpec, EventSink, ProfileNetwork, ProjectStore, SandboxProfile,
    Secrets, TerminalService, ToolRole,
};

type Result<T> = std::result::Result<T, ProtocolError>;

/// What the agent handlers need from the core.
pub(crate) struct Ctx<'a> {
    pub(crate) sessions: &'a Arc<Sessions>,
    pub(crate) runtime: &'a dyn AgentRuntime,
    pub(crate) projects: &'a dyn ProjectStore,
    pub(crate) secrets: &'a dyn Secrets,
    pub(crate) terminals: &'a dyn TerminalService,
    pub(crate) sink: EventSink,
}

const OK: Response = Response::Ok(OkResponse::Ok);

/// How many sign-ins were started, for their netproxy's id.
static SIGN_INS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The running sign-in; another is refused until it drops.
struct OneSignIn(Arc<std::sync::atomic::AtomicBool>);

impl OneSignIn {
    fn take(flag: &Arc<std::sync::atomic::AtomicBool>) -> Result<Self> {
        use std::sync::atomic::Ordering;
        flag.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map(|_| Self(flag.clone()))
            .map_err(|_| {
                ProtocolError::new(
                    ErrorCode::Conflict,
                    "Another sign-in is still open. Finish it in your browser first.",
                )
            })
    }
}

impl Drop for OneSignIn {
    fn drop(&mut self) {
        self.0.store(false, std::sync::atomic::Ordering::Release);
    }
}

/// `by`: who sends it, for the audit log of what an interrupt refuses.
pub(crate) async fn agents(
    ctx: &Ctx<'_>,
    request: AgentsRequest,
    by: DecidedBy,
) -> Result<Response> {
    let sessions = ctx.sessions;
    match request {
        AgentsRequest::Providers => Ok(Response::Agents(AgentsResponse::Providers(
            super::terminal::providers(ctx.runtime, ctx.projects),
        ))),
        AgentsRequest::Terminal => Ok(Response::Agents(AgentsResponse::Terminal {
            on: super::terminal::get(ctx.projects)?,
        })),
        AgentsRequest::SetTerminal { on } => Ok(Response::Agents(AgentsResponse::Terminal {
            on: super::terminal::set(ctx.projects, &ctx.sink, on)?,
        })),
        AgentsRequest::PersonEnv => Ok(Response::Agents(AgentsResponse::PersonEnv(
            ctx.projects.agent_settings()?.person_env,
        ))),
        AgentsRequest::SetPersonEnv(switches) => {
            super::change_settings(ctx.projects, |s| {
                s.person_env = switches;
                Ok(())
            })?;
            Ok(Response::Agents(AgentsResponse::PersonEnv(switches)))
        }
        AgentsRequest::AccessSwitches => Ok(Response::Agents(AgentsResponse::AccessSwitches(
            ctx.projects.agent_settings()?.access_switches,
        ))),
        AgentsRequest::SetAccessSwitches(change) => {
            let switches = super::change_settings(ctx.projects, |s| {
                let now = &mut s.access_switches;
                now.phone_access = change.phone_access.unwrap_or(now.phone_access);
                now.machine_bypass = change.machine_bypass.unwrap_or(now.machine_bypass);
                now.machine_unsandboxed = change
                    .machine_unsandboxed
                    .unwrap_or(now.machine_unsandboxed);
                Ok(*now)
            })?;
            // A task above what this machine now gives comes down to it at
            // once, as a project's lowered level brings its tasks down.
            if let Some(core) = sessions.core() {
                let cap = core.level_cap();
                // Without its sandbox and with "Run without a sandbox" off,
                // a remote machine runs no agent: those running stop.
                let stop_all = needs_missing_sandbox(&core);
                for project in ctx.projects.list()? {
                    super::access::clamp(ctx, &core, &project.id, cap);
                    if stop_all {
                        stop_project(ctx, &project.id);
                    }
                }
            }
            Ok(Response::Agents(AgentsResponse::AccessSwitches(switches)))
        }
        AgentsRequest::Screen { session } => {
            let (data, seq) = sessions.find(&session, |s| s.screen())?;
            Ok(Response::Agents(AgentsResponse::Screen { data, seq }))
        }
        AgentsRequest::ScreenInput { session, data } => {
            alive(sessions, &session)?.screen_input(&data)?;
            Ok(OK)
        }
        AgentsRequest::ScreenResize { session, size } => {
            alive(sessions, &session)?.screen_resize(size)?;
            Ok(OK)
        }
        AgentsRequest::Setup { agent } => {
            let settings = ctx.projects.agent_settings()?;
            let path = settings.path(agent).map(PathBuf::from);
            let setup = ctx.runtime.setup(agent, path, None).await;
            Ok(Response::Agents(AgentsResponse::Setup(setup)))
        }
        AgentsRequest::SetPath { agent, path } => {
            let path = path.filter(|p| !p.trim().is_empty());
            if path.as_deref().is_some_and(|p| !Path::new(p).is_absolute()) {
                return Err(ProtocolError::new(
                    ErrorCode::BadRequest,
                    "the path must be absolute",
                ));
            }
            let setup = ctx
                .runtime
                .setup(agent, path.clone().map(PathBuf::from), None)
                .await;
            // A path that leads nowhere is not saved: it would only make every
            // later session fail (a typo, or the name of a shell alias).
            if let (Some(path), SetupState::NotFound) = (&path, &setup.state) {
                return Err(ProtocolError::new(
                    ErrorCode::BadRequest,
                    format!(
                        "There is no file at {path}. Choose the {program} program itself; \
                         a shell alias or function cannot be used. \
                         `which {program}` in a terminal prints its path.",
                        program = program(agent),
                    ),
                ));
            }
            super::change_settings(ctx.projects, |s| {
                s.set_path(agent, path);
                Ok(())
            })?;
            Ok(Response::Agents(AgentsResponse::Setup(setup)))
        }
        AgentsRequest::Accounts { project } => {
            let overview = accounts::overview(ctx, project.as_ref()).await?;
            Ok(Response::Agents(AgentsResponse::Accounts(overview)))
        }
        AgentsRequest::SaveAccount { account } => {
            super::change_settings(ctx.projects, |s| accounts::save(s, account))?;
            let overview = accounts::overview(ctx, None).await?;
            Ok(Response::Agents(AgentsResponse::Accounts(overview)))
        }
        AgentsRequest::RemoveAccount { id } => {
            super::change_settings(ctx.projects, |s| accounts::remove(s, &id))?;
            let overview = accounts::overview(ctx, None).await?;
            Ok(Response::Agents(AgentsResponse::Accounts(overview)))
        }
        AgentsRequest::SignIn { account } => {
            let settings = ctx.projects.agent_settings()?;
            let account = accounts::get(&settings, &account)?;
            let _one = OneSignIn::take(&ctx.sessions.signing_in)?;
            let id = SessionId(format!(
                "sign-in-{}",
                SIGN_INS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1
            ));
            let (network, _proxy) = ctx.sessions.net_sign_in(&id, ctx.sink.clone()).await?;
            ctx.runtime
                .sign_in(
                    AgentKind::Claude,
                    settings.claude_path.map(PathBuf::from),
                    account.config_dir.map(PathBuf::from),
                    network,
                )
                .await?;
            let overview = accounts::overview(ctx, None).await?;
            Ok(Response::Agents(AgentsResponse::Accounts(overview)))
        }
        AgentsRequest::SetDefaultAccount { account } => {
            super::change_settings(ctx.projects, |s| accounts::set_default(s, account))?;
            Ok(OK)
        }
        AgentsRequest::SetProjectAccount { project, account } => {
            ctx.projects.get(&project)?;
            let known = accounts::known(ctx)?;
            super::change_settings(ctx.projects, |s| {
                accounts::set_project(s, &project, account)?;
                // The first account the person picks is the one new projects start with.
                accounts::settle(s, &known);
                Ok(())
            })?;
            Ok(OK)
        }
        AgentsRequest::ProjectConfig { project } => {
            let review = review(ctx, &project).await?;
            Ok(Response::Agents(AgentsResponse::ProjectConfig(review)))
        }
        AgentsRequest::List { project } => {
            ctx.projects.get(&project)?;
            Ok(Response::Agents(AgentsResponse::List(
                sessions.list(&project),
            )))
        }
        AgentsRequest::History { query, project } => {
            let names = ctx
                .projects
                .list()?
                .into_iter()
                .map(|p| (p.id, p.name))
                .collect();
            Ok(Response::Agents(AgentsResponse::History(sessions.history(
                &query,
                project.as_ref(),
                &names,
            ))))
        }
        AgentsRequest::Start {
            project,
            agent,
            mode,
            prompt,
            account,
            context,
            no_web,
            model,
            levels,
            plan_first,
            review: reviewed,
            access,
        } => {
            let (level, pick) = levels.with_model(model).first();
            // Other people's text never meets the web (ADR 0013).
            let no_web = no_web || (mode == SessionMode::Research && others_text(&context));
            if let Some(level) = access {
                crate::policy::access::check(ctx.sessions.core().as_ref(), level)?;
            }
            if plan_first && mode != SessionMode::Direct {
                return Err(ProtocolError::new(
                    ErrorCode::BadRequest,
                    "plan first is for one agent in the project or in its own copy",
                ));
            }
            if no_web && mode != SessionMode::Research {
                return Err(ProtocolError::new(
                    ErrorCode::BadRequest,
                    "only a research session can be started without the web",
                ));
            }
            if mode == SessionMode::Isolated {
                return Err(ProtocolError::new(
                    ErrorCode::Unavailable,
                    "isolated sessions are started by a coordinator (orchestration.start)",
                ));
            }
            if reviewed.is_some() && mode != SessionMode::Research {
                return Err(ProtocolError::new(
                    ErrorCode::BadRequest,
                    "only a research session can read a review item",
                ));
            }
            let sees = sees_images(ctx, agent);
            let context = match sessions.core() {
                Some(core) => {
                    crate::context::message(&core, &project, None, &context, sees).await?
                }
                None if context.is_empty() => None,
                None => return Err(shutting_down()),
            };
            let review = match (&reviewed, sessions.core()) {
                (None, _) => None,
                (Some(id), Some(core)) => {
                    let (dir, worker) = crate::orchestration::review_folder(&core, &project, id)?;
                    Some(Reviewing { dir, worker })
                }
                (Some(_), None) => return Err(shutting_down()),
            };
            let new = NewSession {
                project,
                agent,
                mode,
                prompt,
                context,
                cwd: review.as_ref().map(|r| r.dir.clone()),
                review_of_worker: review.is_some_and(|r| r.worker),
                tools: None,
                from: MessageFrom::Person,
                account,
                queued: false,
                preparing: false,
                no_web,
                level,
                pick,
                plan_first,
                schedule: None,
                access,
                title: None,
                about: None,
            };
            let info = start(ctx, new).await?;
            Ok(Response::Agents(AgentsResponse::Session(Box::new(info))))
        }
        AgentsRequest::Resume { session, prompt } => {
            let mut parts = vec![(prompt, MessageFrom::Person)];
            let commands = with_commands(ctx, &session, &mut parts);
            let info = resume(ctx, session.clone(), parts).await;
            commands_settled(ctx, &session, &commands, info.is_ok());
            Ok(Response::Agents(AgentsResponse::Session(Box::new(info?))))
        }
        AgentsRequest::FromTerminal { project } => Ok(Response::Agents(
            AgentsResponse::FromTerminal(super::from_terminal::list(ctx, &project).await?),
        )),
        AgentsRequest::TakeFromTerminal { project, id } => {
            Ok(Response::Agents(AgentsResponse::Session(Box::new(
                super::from_terminal::take(ctx, &project, &id).await?,
            ))))
        }
        AgentsRequest::ContinueInTerminal { session, size } => {
            let terminal = super::from_terminal::continue_in_terminal(ctx, &session, size).await?;
            Ok(Response::Agents(AgentsResponse::InTerminal { terminal }))
        }
        AgentsRequest::ResumeInterrupted { project, session } => {
            let (resumed, left) = resume_interrupted(ctx, &project, session.as_ref()).await?;
            Ok(Response::Agents(AgentsResponse::Resumed { resumed, left }))
        }
        AgentsRequest::Send {
            session,
            text,
            context,
        } => {
            if matches!(by, DecidedBy::Phone { .. }) && is_terminal(ctx, &session)? {
                // A message is typed into the session's terminal, where
                // Claude may be asking: only on the computer.
                return Err(ProtocolError::new(
                    ErrorCode::Forbidden,
                    "this session runs in a terminal: answer it on the computer",
                ));
            }
            // When the person wrote it, before anything is awaited: work that
            // becomes ready meanwhile came after these words (ADR 0030).
            let written = Written::now(matches!(by, DecidedBy::Phone { .. }));
            let (mut parts, images, picks) = person_parts(ctx, &session, text, &context).await?;
            let commands = with_commands(ctx, &session, &mut parts);
            let sent = send_parts(ctx, session.clone(), parts, images, written);
            commands_settled(ctx, &session, &commands, sent.is_ok());
            sent?;
            if let (Some(core), Some(count)) = (sessions.core(), picks) {
                crate::browser::sent(&core, &session, count);
            }
            Ok(OK)
        }
        AgentsRequest::Queue {
            session,
            text,
            context,
        } => {
            if is_terminal(ctx, &session)? {
                // A queued message would go when the session looks idle,
                // which only the agent-writable events file says.
                return Err(ProtocolError::new(
                    ErrorCode::Unavailable,
                    "this session runs in a terminal: type the message on its screen",
                ));
            }
            // When the person wrote it, before anything is awaited: work that
            // becomes ready meanwhile came after these words (ADR 0030).
            let written = Written::now(matches!(by, DecidedBy::Phone { .. }));
            let (parts, images, picks) = person_parts(ctx, &session, text, &context).await?;
            // Picked elements go with the next message the person sends.
            // Picks and commands' output go with the message when it is
            // sent (`send_queued`), so a queued message taken back loses neither.
            let parts = match picks {
                Some(_) => parts[..parts.len() - 1].to_vec(),
                None => parts,
            };
            super::queue::queue(ctx, &session, parts, images, written)?;
            Ok(OK)
        }
        AgentsRequest::Aside { session, question } => {
            let answer = super::aside::ask(ctx, &session, question).await?;
            Ok(Response::Agents(AgentsResponse::Aside { answer }))
        }
        AgentsRequest::Edit {
            project,
            path,
            text,
            from_line,
            to_line,
            ask,
            confirmed,
        } => {
            let edit = super::edit::Edit {
                project,
                path,
                text,
                from_line,
                to_line,
                ask,
                confirmed,
            };
            Ok(Response::Agents(super::edit::edit(ctx, edit).await?))
        }
        AgentsRequest::Context { session } => Ok(Response::Agents(AgentsResponse::Context(
            super::usage::context(ctx, &session).await?,
        ))),
        AgentsRequest::BackgroundOutput { session, job } => Ok(Response::Agents(
            AgentsResponse::BackgroundOutput(super::background::output(ctx, &session, &job).await?),
        )),
        AgentsRequest::StopBackground { session, job } => {
            super::background::stop(ctx, &session, &job)?;
            Ok(OK)
        }
        AgentsRequest::PlanUsage { session, account } => {
            Ok(Response::Agents(AgentsResponse::PlanUsage {
                windows: super::usage::plan(ctx, session.as_ref(), account.as_deref()).await?,
            }))
        }
        AgentsRequest::CancelPlanWait { session } => {
            super::plan_wait::cancel(ctx, &session)?;
            Ok(OK)
        }
        AgentsRequest::Unqueue { session, id } => {
            super::queue::unqueue(ctx, &session, id)?;
            Ok(OK)
        }
        AgentsRequest::ApprovePlan { session } => {
            super::plan::approve(ctx, &session)?;
            Ok(OK)
        }
        AgentsRequest::Rename {
            session,
            title: text,
        } => {
            let text = title(&text);
            if text.is_empty() {
                return Err(ProtocolError::new(
                    ErrorCode::BadRequest,
                    "a task needs a name",
                ));
            }
            sessions.find(&session, |s| s.set_title(text.clone()))?;
            if let Some(core) = sessions.core() {
                crate::orchestration::branch_name::named(&core, &session, &text);
            }
            ctx.sink
                .emit(crate::protocol::agents::AgentsEvent::Renamed {
                    session,
                    title: text,
                });
            Ok(OK)
        }
        AgentsRequest::SetKind { session, kind } => {
            if !crate::protocol::agents::TASK_KINDS.contains(&kind.as_str()) {
                return Err(ProtocolError::new(
                    ErrorCode::BadRequest,
                    "not a kind of task",
                ));
            }
            sessions.find(&session, |s| s.set_kind(kind.clone()))?;
            ctx.sink
                .emit(crate::protocol::agents::AgentsEvent::Kind { session, kind });
            Ok(OK)
        }
        AgentsRequest::GoOn { sessions: asked } => {
            let core = sessions.core().ok_or_else(|| {
                ProtocolError::new(ErrorCode::Unavailable, "Ovra is shutting down")
            })?;
            let (resumed, left) = crate::orchestration::go_on_stopped(&core, &asked).await;
            Ok(Response::Agents(AgentsResponse::Resumed { resumed, left }))
        }
        AgentsRequest::React {
            session,
            seq,
            emoji,
            on,
        } => {
            super::reactions::person(ctx, session, seq, &emoji, on)?;
            Ok(OK)
        }
        AgentsRequest::EditSent { session, seq, text } => {
            super::edits::person(ctx, session, seq, &text)?;
            Ok(OK)
        }
        AgentsRequest::Interrupt { session } => {
            let (process, project, stopping) =
                sessions.find(&session, |s| (s.process(), s.info().project, s.stopping()))?;
            let process = match process {
                Some(process) if !stopping => process,
                Some(_) => return Err(conflict("the session is stopping")),
                None => return Err(conflict("the session has ended")),
            };
            process.interrupt()?;
            // The person interrupted the turn, which refuses what it asked.
            let denied = sessions.permissions.deny_session(
                &session,
                &PermissionAnswer::deny(INTERRUPTED),
                &by,
            );
            AgentHost::new(session, project, sessions.clone(), ctx.sink.clone())
                .resolved(denied, Decision::Deny);
            Ok(OK)
        }
        AgentsRequest::SetAccess {
            session,
            level,
            run_waiting,
        } => {
            super::access::set(ctx, &session, level, &run_waiting, by)?;
            Ok(OK)
        }
        AgentsRequest::Grant {
            session,
            path,
            write,
        } => {
            super::grants::change(ctx, &session, &path, Some(write), &by)?;
            Ok(OK)
        }
        AgentsRequest::Revoke { session, path } => {
            super::grants::change(ctx, &session, &path, None, &by)?;
            Ok(OK)
        }
        AgentsRequest::Agree { session, item } => {
            super::grants::agree(ctx, &session, item, &by)?;
            Ok(OK)
        }
        AgentsRequest::SetLevel { session, level } => {
            super::level::set(ctx, &session, level)?;
            Ok(OK)
        }
        AgentsRequest::Stop { session } => {
            stop(ctx, session)?;
            Ok(OK)
        }
        // Who hears the pieces is the client's (`Client::shows`).
        AgentsRequest::WatchText { sessions: ids } => Ok(Response::Agents(
            AgentsResponse::WatchText(sessions.written(&ids)),
        )),
        AgentsRequest::Transcript { session } => {
            let (messages, seq) = sessions.messages(&session)?;
            Ok(Response::Agents(AgentsResponse::Transcript(
                SessionTranscript { messages, seq },
            )))
        }
        AgentsRequest::Capacity { project } => {
            ctx.projects.get(&project)?;
            let core = sessions.core().ok_or_else(|| {
                ProtocolError::new(ErrorCode::Unavailable, "Ovra is shutting down")
            })?;
            let capacity = crate::orchestration::capacity(&core, &project);
            Ok(Response::Agents(AgentsResponse::Capacity(capacity)))
        }
        AgentsRequest::Limit | AgentsRequest::SetLimit { .. } => {
            let core = sessions.core().ok_or_else(|| {
                ProtocolError::new(ErrorCode::Unavailable, "Ovra is shutting down")
            })?;
            let limit = match request {
                AgentsRequest::SetLimit { limit } => crate::orchestration::set_limit(&core, limit)?,
                _ => crate::orchestration::limit(&core),
            };
            Ok(Response::Agents(AgentsResponse::Limit(limit)))
        }
        AgentsRequest::ResearchLimit | AgentsRequest::SetResearchLimit { .. } => {
            let core = sessions.core().ok_or_else(|| {
                ProtocolError::new(ErrorCode::Unavailable, "Ovra is shutting down")
            })?;
            let limit = match request {
                AgentsRequest::SetResearchLimit { limit } => {
                    crate::orchestration::set_research_limit(&core, limit)?
                }
                _ => crate::orchestration::research_limit(&core),
            };
            Ok(Response::Agents(AgentsResponse::ResearchLimit(limit)))
        }
        AgentsRequest::Checkpoints { session } => {
            let list = super::rewind::checkpoints(ctx, &session).await?;
            Ok(Response::Agents(AgentsResponse::Checkpoints(list)))
        }
        AgentsRequest::GoBack { session, turn } => {
            let (restored, conflicts, can_undo) =
                super::rewind::go_back(ctx, &session, turn).await?;
            Ok(Response::Agents(AgentsResponse::WentBack {
                restored,
                conflicts,
                can_undo,
            }))
        }
        AgentsRequest::UndoGoBack { session } => {
            let (restored, conflicts) = super::rewind::undo(ctx, &session).await?;
            Ok(Response::Agents(AgentsResponse::UndidGoBack {
                restored,
                conflicts,
            }))
        }
    }
}

/// `parts` after the note a go-back left for the agent and the one about
/// background work its last process took with it, if any.
fn with_note(ctx: &Ctx<'_>, session: &SessionId, parts: Parts) -> Parts {
    let note = ctx.sessions.direct.note(session);
    let (cut, reacted) = ctx
        .sessions
        .find(session, |s| (s.take_cut(), s.take_reacted()))
        .unwrap_or_default();
    note.into_iter()
        .chain(cut)
        .chain(reacted)
        .map(|n| (n, MessageFrom::Ovra))
        .chain(parts)
        .collect()
}

/// The coordinator of the task whose part `session` is; `None` for a lead
/// and for a session outside a task.
pub(super) fn leading_part(ctx: &Ctx<'_>, session: &SessionId) -> Option<SessionId> {
    let core = ctx.sessions.core()?;
    crate::orchestration::with_task_sessions(&core, session, |ids| {
        ids.first().filter(|lead| *lead != session).cloned()
    })
}

/// `session`'s last reply to read, by itself, not a subagent.
fn last_reply(ctx: &Ctx<'_>, session: &SessionId) -> Option<String> {
    let all = ctx.sessions.find(session, |s| s.transcript()).ok()?;
    all.into_iter().rev().find_map(|m| match m {
        AgentMessage::AssistantText {
            text, parent: None, ..
        } => Some(text),
        _ => None,
    })
}

/// What was said before the next message to `session`, for the note that
/// keeps its reply in the person's language: its transcript, after its
/// coordinator's when it is a task's part, as a part hears the person only
/// through its coordinator.
fn said_before(ctx: &Ctx<'_>, session: &SessionId) -> Vec<AgentMessage> {
    // Only the person's messages show their language.
    let persons = |id: &SessionId| -> Vec<AgentMessage> {
        let all = ctx
            .sessions
            .find(id, |s| s.transcript())
            .unwrap_or_default();
        all.into_iter()
            .filter(|m| {
                matches!(
                    m,
                    AgentMessage::UserText {
                        from: MessageFrom::Person,
                        ..
                    }
                )
            })
            .collect()
    };
    let own = persons(session);
    if crate::provenance::person_sample(&own).is_some() {
        return own;
    }
    let lead = leading_part(ctx, session)
        .map(|lead| persons(&lead))
        .unwrap_or_default();
    lead.into_iter().chain(own).collect()
}

/// After `session` wrote `text` to another agent: Ovra's note that keeps
/// its next reply in the person's language, given when the call ends
/// ([`crate::provenance::wrote_note`]).
pub(crate) fn wrote_to_agent(ctx: &Ctx<'_>, session: &SessionId, text: &str) {
    let earlier = said_before(ctx, session);
    if let Some(note) = crate::provenance::wrote_note(&earlier, text) {
        let _ = ctx.sessions.find(session, |s| {
            let kept = &mut s.session.stopped_note;
            *kept = Some(match kept.take() {
                Some(other) => format!("{other}\n{note}"),
                None => note,
            });
        });
    }
}

/// `parts` and then what waits for the agent on its task's board, so one
/// message starts the turn with the sender's words first. The entries stay
/// queued until [`delivered`]: a message that would be too long with them
/// goes without them.
pub(super) fn with_board(
    ctx: &Ctx<'_>,
    session: &SessionId,
    parts: Parts,
) -> (Parts, Option<crate::orchestration::BoardWaiting>) {
    let waiting = ctx
        .sessions
        .core()
        .and_then(|core| crate::orchestration::board_waiting(&core, session));
    let Some(waiting) = waiting else {
        return (parts, None);
    };
    let mut with = parts.clone();
    with.push((waiting.text.clone(), MessageFrom::Ovra));
    if joined(&with).is_ok() {
        (with, Some(waiting))
    } else {
        (parts, None)
    }
}

/// The board entries a message carried reached the agent.
pub(super) fn delivered(
    ctx: &Ctx<'_>,
    session: &SessionId,
    waiting: Option<crate::orchestration::BoardWaiting>,
) {
    if let (Some(core), Some(waiting)) = (ctx.sessions.core(), waiting) {
        crate::orchestration::board_delivered(&core, session, waiting);
    }
}

/// `parts`, now in the transcript, start a turn: direct mode takes its
/// before snapshot, and a worker's review its last step's.
fn turn_started(ctx: &Ctx<'_>, session: &SessionId, parts: &Parts) {
    let person = parts.iter().any(|(_, from)| *from == MessageFrom::Person);
    let Ok(turn) = ctx.sessions.find(session, |s| {
        if person {
            s.session.cut.person_spoke();
        }
        s.turn_started()
    }) else {
        return;
    };
    let message = parts
        .iter()
        .find(|(_, from)| *from != MessageFrom::Ovra)
        .or(parts.first())
        .map(|(text, _)| title(text))
        .unwrap_or_default();
    if ctx.sessions.direct.turn_started(session, turn, message) {
        ctx.sessions.record_turns(session);
    } else if let Some(core) = ctx.sessions.core() {
        crate::orchestration::turn_started(&core, session, turn);
    }
}

/// A session to start.
pub(crate) struct NewSession {
    pub(crate) project: ProjectId,
    pub(crate) agent: AgentKind,
    pub(crate) mode: SessionMode,
    pub(crate) prompt: String,
    /// Ovra's message after the prompt, the person's `@` context, and its
    /// images.
    pub(crate) context: Option<crate::context::Context>,
    /// Where it works; `None` for the project root.
    pub(crate) cwd: Option<PathBuf>,
    pub(crate) tools: Option<ToolRole>,
    /// Who wrote `prompt`.
    pub(crate) from: MessageFrom,
    /// The Claude account ([`crate::protocol::agents::Account::id`]);
    /// `None` uses the project's.
    pub(crate) account: Option<String>,
    /// A research session without the web (`WebSearch`, `WebFetch`).
    pub(crate) no_web: bool,
    /// The model, effort and context to ask for; Claude only.
    pub(crate) level: Level,
    /// Who set `level`, and why.
    pub(crate) pick: Option<LevelPick>,
    /// Waits `queued` for [`start_queued`] instead of starting now.
    pub(crate) queued: bool,
    /// Waits `preparing` while its worktree is set up, then
    /// [`start_queued`] starts it; overrides `queued`.
    pub(crate) preparing: bool,
    /// Proposes a plan first and changes no file until the person approves
    /// it (`docs/specs/plan-first.md`).
    pub(crate) plan_first: bool,
    /// The name of the schedule that starts it (ADR 0017).
    pub(crate) schedule: Option<String>,
    /// A research session that reads a worker's worktree for a second
    /// opinion (`docs/specs/second-opinion.md`), in `cwd`.
    pub(crate) review_of_worker: bool,
    /// `SessionInfo::access`.
    pub(crate) access: Option<AccessLevel>,
    /// Its name from the start, as if the person had named it: a part's
    /// title from its coordinator. `None`: the prompt's first sentence,
    /// until the agent names it.
    pub(crate) title: Option<String>,
    /// What the task is for in its Coordinator's words, when the prompt
    /// leans on earlier words ("do both"): its first title and what the
    /// agent names it by (`naming.rs`).
    pub(crate) about: Option<String>,
}

/// The folder a second opinion reads, and whether it is a worker's.
struct Reviewing {
    dir: PathBuf,
    worker: bool,
}

/// Only Claude takes a model, effort or context for now
/// (`docs/specs/task-commands.md`, `docs/specs/model-effort.md`).
pub(crate) fn check_model(agent: AgentKind, level: Level) -> Result<()> {
    if !level.is_default() && agent != AgentKind::Claude {
        return Err(ProtocolError::new(
            ErrorCode::BadRequest,
            "only a Claude session can choose its model",
        ));
    }
    Ok(())
}

/// What a session asks of its provider.
#[derive(Debug, Clone, Copy)]
pub(super) struct Asked<'a> {
    pub(super) agent: AgentKind,
    pub(super) mode: SessionMode,
    pub(super) tools: Option<ToolRole>,
    pub(super) account: Option<&'a str>,
    /// A research session that reads a worker's worktree for a second
    /// opinion.
    pub(super) review_of_worker: bool,
}

/// The running process of `session`; refused once it stops or ended.
fn alive(
    sessions: &Sessions,
    session: &SessionId,
) -> Result<Arc<dyn crate::services::RunningAgent>> {
    let (process, stopping) = sessions.find(session, |s| (s.process(), s.stopping()))?;
    match process {
        Some(process) if !stopping => Ok(process),
        Some(_) => Err(conflict("the session is stopping")),
        None => Err(conflict("the session has ended")),
    }
}

/// Refuses what `asked.agent`'s provider cannot do (ADR 0011): without an
/// enforced policy it works only in its own worktree, without IDE tools and
/// a read-only role it does not coordinate, and without accounts it runs
/// only with its own default sign-in.
/// `terminal`: whether the session starts in a terminal.
fn check_can(ctx: &Ctx<'_>, project: &ProjectId, asked: Asked<'_>, terminal: bool) -> Result<()> {
    // Claude in the cloud is not a provider of its own: the core runs a
    // worker part through the person's `claude --cloud` (ADR 0035).
    if asked.agent == AgentKind::ClaudeCloud {
        let part = asked.mode == SessionMode::Isolated
            && asked.tools == Some(ToolRole::Worker)
            && !terminal;
        return if part {
            check_can(
                ctx,
                project,
                Asked {
                    agent: AgentKind::Claude,
                    ..asked
                },
                false,
            )
        } else {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "Claude in the cloud only does a part of a task in its own copy",
            ))
        };
    }
    let Some(provider) = super::terminal::providers_as(ctx.runtime, terminal)
        .into_iter()
        .find(|p| p.id == asked.agent)
    else {
        return Err(ProtocolError::new(
            ErrorCode::Unavailable,
            format!("Ovra cannot start {} here", program(asked.agent)),
        ));
    };
    let can = provider.capabilities;
    let name = &provider.name;
    let refused = |why: String| Err(ProtocolError::new(ErrorCode::Unavailable, why));
    match (asked.mode, asked.tools) {
        (_, Some(ToolRole::Coordinator)) if !(can.ide_tools && can.read_only_role) => {
            return refused(format!(
                "{name} cannot plan and split a task; choose Separate copy"
            ));
        }
        (SessionMode::Direct, Some(ToolRole::Coordinator)) => {}
        (SessionMode::Direct, _)
            if !can.enforced_policy
                && !(can.folder_when_allowed && folder_allowed(ctx.projects, project)) =>
        {
            return refused(if can.folder_when_allowed {
                format!(
                    "{name} works in your folder only once you allow it for this project: \
                     only its own asking holds it there, not Ovra's rules"
                )
            } else {
                format!(
                    "{name} works only in its own copy of the project, because Ovra cannot \
                     enforce its rules there; choose Separate copy"
                )
            });
        }
        // Only in a worker's own copy, which it cannot write: never the
        // main checkout (`docs/specs/second-opinion.md`).
        (SessionMode::Research, _) if !asked.review_of_worker => {
            return refused(format!(
                "{name} reads only a worker's own copy, for a second opinion on its changes"
            ));
        }
        _ => {}
    }
    if asked.account.is_some_and(|a| a != DEFAULT_ACCOUNT) && !can.accounts {
        return refused(format!(
            "{name} runs only with its own sign-in, not an account"
        ));
    }
    Ok(())
}

/// The project's switch "Let other agents work in the folder": an
/// `AgentsInFolder` auto rule and no deny rule (item 12 of the 2026-12-07
/// list; `docs/specs/more-agents.md`).
pub(crate) fn folder_allowed(projects: &dyn ProjectStore, project: &ProjectId) -> bool {
    let rules = projects
        .policy(project)
        .map(|p| p.rules)
        .unwrap_or_default();
    let has = |action| {
        rules
            .iter()
            .any(|r| r.tool == AGENTS_IN_FOLDER && r.action == action)
    };
    has(crate::protocol::policy::PolicyAction::Auto)
        && !has(crate::protocol::policy::PolicyAction::Deny)
}

/// The project rule that lets an agent whose policy Ovra cannot enforce
/// work in the project's folder, where its runtime can.
pub(crate) const AGENTS_IN_FOLDER: &str = "AgentsInFolder";

/// Plan first is a person's task for one agent; whether its provider
/// holds it is checked once the start read its settings.
fn check_plan_first(new: &NewSession) -> Result<()> {
    let person_task = new.from == MessageFrom::Person
        && match new.tools {
            None => new.mode == SessionMode::Direct,
            Some(role) => role == ToolRole::Worker,
        };
    if !person_task {
        return Err(ProtocolError::new(
            ErrorCode::BadRequest,
            "plan first is for one agent in the project or in its own copy",
        ));
    }
    Ok(())
}

/// Refuses plan first for a provider whose file changes Ovra cannot hold.
pub(crate) fn can_plan_first(ctx: &Ctx<'_>, agent: AgentKind) -> Result<()> {
    let enforced = super::terminal::providers(ctx.runtime, ctx.projects)
        .iter()
        .any(|p| p.id == agent && p.capabilities.enforced_policy);
    if !enforced {
        return Err(ProtocolError::new(
            ErrorCode::Unavailable,
            "plan first needs an agent whose file changes Ovra can refuse",
        ));
    }
    Ok(())
}

/// Whether `agent`'s provider sees images sent with a message.
pub(crate) fn sees_images(ctx: &Ctx<'_>, agent: AgentKind) -> bool {
    super::terminal::providers(ctx.runtime, ctx.projects)
        .iter()
        .any(|p| p.id == agent && p.capabilities.images)
}

/// The program `agent` runs, as people type it.
fn program(agent: AgentKind) -> &'static str {
    match agent {
        AgentKind::Claude | AgentKind::ClaudeCloud => "claude",
        AgentKind::Gemini => "gemini",
        AgentKind::Codex => "codex-acp",
    }
}

/// Starts a session and returns it as it is now.
pub(crate) async fn start(ctx: &Ctx<'_>, new: NewSession) -> Result<SessionInfo> {
    not_read_only(ctx, &new.project)?;
    check_text(&new.prompt)?;
    check_model(new.agent, new.level)?;
    if new.plan_first {
        check_plan_first(&new)?;
    }
    // Coordinators take no place, workers wait for one when asked to; a
    // person's start past the cap waits too (`docs/specs/review-check.md`),
    // a research session's is refused.
    let (place, queued) = match new.tools {
        None => match check_room(ctx, &new.project, new.mode)? {
            Room::Free(place) => (place, new.queued),
            Room::Full => (None, true),
        },
        Some(_) => (None, new.queued),
    };
    let target = prepare(
        ctx,
        None,
        &new.project,
        Asked {
            agent: new.agent,
            mode: new.mode,
            tools: new.tools,
            account: new.account.as_deref(),
            review_of_worker: new.review_of_worker,
        },
    )
    .await?;
    // By the settings this start read: plan first holds only where Ovra
    // refuses the agent's file changes itself.
    let enforced = super::terminal::providers_as(ctx.runtime, target.terminal)
        .iter()
        .any(|p| p.id == new.agent && p.capabilities.enforced_policy);
    if new.plan_first && !enforced {
        return Err(ProtocolError::new(
            ErrorCode::Unavailable,
            "plan first needs an agent whose file changes Ovra can refuse",
        ));
    }
    let launch = Launch {
        cwd: new
            .cwd
            .unwrap_or_else(|| PathBuf::from(&target.project.root)),
        tools: new.tools,
    };
    let id = ctx.sessions.next_id();
    let base = baseline(ctx, &new.project, &id, new.mode, &launch).await?;
    let mut parts = vec![(new.prompt.clone(), new.from)];
    let images = new
        .context
        .as_ref()
        .map(|c| c.images.clone())
        .unwrap_or_default();
    parts.extend(new.context.map(|c| (c.text, MessageFrom::Ovra)));
    if new.plan_first {
        parts.push((super::plan::NOTE.to_owned(), MessageFrom::Ovra));
        joined(&parts)?;
    }
    let waits = queued || new.preparing;
    let (status, first) = if new.preparing {
        (AgentStatus::Preparing, Some(parts.clone()))
    } else if queued {
        (AgentStatus::Queued, Some(parts.clone()))
    } else {
        (AgentStatus::Starting, None)
    };
    // A task keeps the level it starts with (ADR 0019): the project's for
    // new tasks when the client names none, so a later change there never
    // reaches it.
    let access = match new.access {
        Some(level) => level,
        None => {
            let level = crate::policy::access::level(&ctx.projects.policy(&new.project)?);
            // Never above what this machine gives (a remote machine's
            // switch). A scheduled run without its own level gets at most
            // Auto (ADR 0017, amendment 2026-12-07).
            let cap = crate::policy::access::cap(ctx.sessions.core().as_ref());
            let scheduled = if new.schedule.is_some() {
                AccessLevel::Auto
            } else {
                AccessLevel::Bypass
            };
            level.min(cap).min(scheduled)
        }
    };
    // An agent wrote it and the person reads it: characters that reverse or
    // hide text are dropped, as for other agent text shown to the person.
    let named = new
        .title
        .as_deref()
        .map(|t| {
            title(
                &t.chars()
                    .filter(|c| !crate::untrusted::hides_text(*c))
                    .collect::<String>(),
            )
        })
        .filter(|t| !t.is_empty());
    let info = SessionInfo {
        id: id.clone(),
        project: new.project.clone(),
        agent: new.agent,
        mode: new.mode,
        status: status.clone(),
        title: named
            .clone()
            .unwrap_or_else(|| task_title(new.about.as_deref().unwrap_or(&new.prompt))),
        named: named.is_some(),
        kind: None,
        kind_chosen: false,
        usage: TurnUsage::default(),
        resumable: false,
        billing: None,
        sandbox: None,
        sandbox_reported: false,
        account: target.account.id.clone(),
        undone_from: None,
        can_undo_go_back: false,
        no_web: new.no_web,
        model: new.level.model,
        effort: new.level.effort,
        context_size: new.level.context,
        pick: new.pick.clone().map(Box::new),
        started_ms: Some(super::now_ms()),
        active_ms: Some(super::now_ms()),
        status_since_ms: Some(super::now_ms()),
        planning: new.plan_first,
        queue: Vec::new(),
        interrupted: false,
        turn_stopped: false,
        idle_at_quit: false,
        terminal: target.terminal,
        stuck: None,
        plan_wait_ms: None,
        wait_retry: false,
        schedule: new.schedule.as_deref().map(Into::into),
        activity: None,
        access: Some(access),
        background: Vec::new(),
        grants: Vec::new(),
        agreed: Vec::new(),
    };
    // With its folder and role from the start, so that it counts in its
    // role, and its first message if it waits.
    ctx.sessions.insert(info, launch.clone(), first, images);
    if let Some(about) = new.about {
        let _ = ctx.sessions.find(&id, |s| s.set_about(about));
    }
    drop(place);
    if waits {
        // Told before anything can start it.
        if let Some(told) = ctx.sessions.told(&id, status) {
            ctx.sink.emit(told);
        }
        if let Some(core) = ctx.sessions.core() {
            crate::resources::wake(&core);
        }
    }
    review_from(ctx, &new.project, &id, &launch, base).await;
    if waits {
        let info = ctx.sessions.find(&id, |s| s.info());
        // A place may have freed since the person's start found none; a
        // worker's spawn does this once its worktree is set up.
        if queued
            && new.tools.is_none()
            && let Some(core) = ctx.sessions.core()
        {
            crate::orchestration::start_queued(&core, &new.project);
        }
        return info;
    }
    let target = trusted_in(ctx, target, &launch.cwd).await;
    run(ctx, &id, target, launch, parts, None).await
}

/// Starts the waiting session `id`, which [`Sessions::take_waiting`] moved
/// to `starting`, with `parts`, its first message.
pub(crate) async fn start_queued(
    ctx: &Ctx<'_>,
    id: SessionId,
    parts: Parts,
) -> Result<SessionInfo> {
    let started = start_waiting(ctx, &id, parts).await;
    if started.is_err() {
        // A session that did not start keeps no images for a later message.
        let _ = ctx.sessions.find(&id, |s| drop(s.take_images()));
    }
    started
}

async fn start_waiting(ctx: &Ctx<'_>, id: &SessionId, parts: Parts) -> Result<SessionInfo> {
    let id = id.clone();
    let (info, launch) = ctx.sessions.find(&id, |s| (s.info(), s.launch()))?;
    let host = AgentHost::new(
        id.clone(),
        info.project.clone(),
        ctx.sessions.clone(),
        ctx.sink.clone(),
    );
    let tools = launch.as_ref().and_then(|l| l.tools);
    let account = info.account.as_deref().unwrap_or(DEFAULT_ACCOUNT);
    let prepared = prepare(
        ctx,
        Some(&id),
        &info.project,
        Asked {
            agent: info.agent,
            mode: info.mode,
            tools,
            account: Some(account),
            review_of_worker: false,
        },
    )
    .await;
    let (target, launch) = match (prepared, launch) {
        (Ok(target), Some(launch)) => (target, launch),
        (Err(err), _) => {
            host.status(AgentStatus::Failed {
                message: err.message.clone(),
            });
            return Err(err);
        }
        (Ok(_), None) => {
            let err = conflict("the session has no folder to start in");
            host.status(AgentStatus::Failed {
                message: err.message.clone(),
            });
            return Err(err);
        }
    };
    let target = trusted_in(ctx, target, &launch.cwd).await;
    // Stopped while it was being prepared.
    if ctx.sessions.find(&id, |s| s.status().is_ended())? {
        return Err(conflict("the session was stopped before it started"));
    }
    run(ctx, &id, target, launch, parts, None).await
}

/// Takes a place for a person's start, or refuses it while the project has
/// as many agents working as it may: research sessions against their own
/// cap (ADR 0013). Hold the place until the session is in the list with its
/// status, where it counts itself.
fn check_room(ctx: &Ctx<'_>, project: &ProjectId, mode: SessionMode) -> Result<Room> {
    let Some(core) = ctx.sessions.core() else {
        return Ok(Room::Free(None));
    };
    if mode == SessionMode::Research {
        return crate::orchestration::reserve_research(&core, project)
            .map(|place| Room::Free(Some(place)))
            .map_err(|(working, limit)| {
                conflict(&match limit {
                    0 => "research agents are turned off in Settings".to_owned(),
                    _ => format!(
                        "{working} research agents are already working in this project, the \
                         most at once (Settings). Start this when one of them finishes, or stop one."
                    ),
                })
            });
    }
    Ok(match crate::orchestration::reserve(&core, project) {
        Some(place) => Room::Free(Some(place)),
        None => Room::Full,
    })
}

/// A finished folder task gives the folder to the next one: each other
/// direct session of `project` that waits idle with nothing of its agent's
/// left for the person (no changes, or all kept or undone) is stopped, and
/// `agents.resume` continues it later. One with changes that wait keeps
/// the folder.
async fn free_folder(ctx: &Ctx<'_>, project: &ProjectId, besides: Option<&SessionId>) {
    let direct = &ctx.sessions.direct;
    for session in ctx.sessions.idle_writers(project, besides) {
        // Not tracked (no baseline): nothing of its agent's can wait.
        let waits = direct
            .files(&session)
            .await
            .is_ok_and(|files| files.iter().any(|f| f.by != ChangedBy::Outside));
        if waits {
            continue;
        }
        // Checked again under the sessions' lock: a message may have
        // started a turn meanwhile, and that one keeps the folder.
        let stopping = ctx.sessions.find(&session, |s| {
            (*s.status() == AgentStatus::Idle && !s.stopping()).then(|| {
                let denied = s.give_up_folder();
                (s.process(), denied)
            })
        });
        let Ok(Some((process, denied))) = stopping else {
            continue;
        };
        let host = AgentHost::new(
            session.clone(),
            project.clone(),
            ctx.sessions.clone(),
            ctx.sink.clone(),
        );
        host.resolved(denied, Decision::Deny);
        direct.session_ended(&session);
        match process {
            Some(process) => process.stop(),
            None => host.status(AgentStatus::Stopped),
        }
    }
}

/// Whether a person's start found a place.
enum Room {
    /// Hold the place until the session is in the list with its status,
    /// where it counts itself; `None` without orchestration.
    Free(Option<crate::orchestration::Reservation>),
    /// The project has as many agents working as it may: the start waits.
    Full,
}

/// The project a session may start in, with what the runtime needs to know.
pub(super) struct Target {
    pub(super) project: Project,
    pub(super) account: accounts::Chosen,
    pub(super) trusted: bool,
    /// It starts in a terminal (`docs/specs/claude-terminal-fallback.md`).
    pub(super) terminal: bool,
}

/// `account`: the session's own ([`NewSession::account`]); a resume passes
/// the one it ran with, which must still exist. `id`: the session, if it is
/// in the list already (queued), so its own writer lock does not refuse it.
pub(super) async fn prepare(
    ctx: &Ctx<'_>,
    id: Option<&SessionId>,
    project: &ProjectId,
    asked: Asked<'_>,
) -> Result<Target> {
    let Asked {
        agent,
        mode,
        tools,
        account,
        ..
    } = asked;
    let target = ctx.projects.get(project)?;
    let settings = ctx.projects.agent_settings()?;
    // Read once: every check below holds for the start that happens.
    let terminal = super::terminal::starts_in(ctx.runtime, &settings, agent);
    let account = match agent {
        AgentKind::Claude => {
            // In a terminal Claude can do what any agent without an
            // enforced policy can (ADR 0011).
            if terminal {
                check_can(ctx, project, asked, terminal)?;
            }
            accounts::choose(&settings, project, account)?
        }
        other => {
            check_can(ctx, project, asked, terminal)?;
            accounts::Chosen {
                id: None,
                executable: settings.path(other).map(str::to_owned),
                config_dir: None,
            }
        }
    };
    // Settings that changed since the user trusted them (or cannot be read)
    // do not load until the user reviews them again.
    let trusted = target.trusted && review(ctx, project).await.is_ok_and(|r| r.applies());
    // A coordinator only reads the main checkout, so it does not take the
    // direct writer's place (docs/specs/orchestration.md).
    let writes_main = mode == SessionMode::Direct && tools != Some(ToolRole::Coordinator);
    if writes_main {
        free_folder(ctx, project, id).await;
    }
    if writes_main && ctx.sessions.direct_writer(project, id) {
        return Err(conflict(
            "another agent already works in this project's main checkout",
        ));
    }
    Ok(Target {
        project: target,
        account,
        trusted,
        terminal,
    })
}

/// A direct session that writes takes the project's direct-writer lock and
/// records its baseline (ADR 0005), which its review compares against.
/// Without a baseline (not a git repository, worktrees not wired) it still
/// runs and holds the lock, but has nothing to review.
async fn baseline(
    ctx: &Ctx<'_>,
    project: &ProjectId,
    id: &SessionId,
    mode: SessionMode,
    launch: &Launch,
) -> Result<Option<String>> {
    if mode != SessionMode::Direct || launch.tools == Some(ToolRole::Coordinator) {
        return Ok(None);
    }
    let direct = &ctx.sessions.direct;
    match direct.begin(project, id, launch.cwd.clone()).await {
        Ok(base) => Ok(Some(base)),
        Err(refused) if direct.writer(project).as_ref() != Some(id) => Err(refused),
        Err(_) => Ok(None),
    }
}

/// Gives a direct session with a baseline its review item.
async fn review_from(
    ctx: &Ctx<'_>,
    project: &ProjectId,
    id: &SessionId,
    launch: &Launch,
    base: Option<String>,
) {
    if let (Some(base), Some(core)) = (base, ctx.sessions.core()) {
        // Made before git's files are read, so the line it adds to
        // `.git/info/exclude` is not a change this session made (`run`
        // asks again, for sessions without a review).
        if core.root(project).is_ok_and(|root| root == launch.cwd) {
            let _ = core.worktrees().copies_dir(launch.cwd.clone()).await;
        }
        crate::orchestration::direct::review_from(&core, id, launch.cwd.clone(), base).await;
    }
}

/// A message to an agent in parts, each with who wrote it: the agent gets
/// them as one text with each author marked (`provenance`), the transcript
/// shows each part with its author.
pub(crate) type Parts = Vec<(String, MessageFrom)>;

fn joined(parts: &Parts) -> Result<String> {
    let text = parts
        .iter()
        .map(|(text, _)| text.as_str())
        .collect::<Vec<_>>()
        .join("\n\n");
    check_text(&text)?;
    let marked =
        crate::provenance::for_agent(parts.iter().map(|(text, from)| (text.as_str(), *from)));
    check_text(&marked)?;
    Ok(marked)
}

/// Resumes the ended session `session` with `parts` as its next prompt.
pub(crate) async fn resume(ctx: &Ctx<'_>, session: SessionId, parts: Parts) -> Result<SessionInfo> {
    resume_as(ctx, session, parts, false).await
}

/// Refuses work in a project the person set to read only (ADR 0038): no
/// agent starts or goes on in it, at any level.
pub(crate) fn not_read_only(ctx: &Ctx<'_>, project: &ProjectId) -> Result<()> {
    let read_only = ctx
        .projects
        .groups()
        .is_ok_and(|groups| crate::groups::is_read_only(&groups, project));
    if read_only {
        let name = ctx
            .projects
            .get(project)
            .map(|p| p.name)
            .unwrap_or_default();
        return Err(ProtocolError::new(
            ErrorCode::Forbidden,
            format!(
                "{name} is read only: agents only read it. Turn Read only off in its menu to work in it."
            ),
        ));
    }
    Ok(())
}

/// The folders of the projects agents only read (ADR 0038).
/// As [`crate::Core::read_only_roots`], from the store alone: where a
/// session starts there may be no core.
pub(super) fn read_only_roots(projects: &dyn crate::services::ProjectStore) -> Vec<String> {
    let Ok(groups) = projects.groups() else {
        tracing::warn!("the groups could not be read: no project counts as read only");
        return Vec::new();
    };
    groups
        .list
        .iter()
        .flat_map(|g| &g.read_only)
        .filter_map(|id| projects.get(id).ok().map(|p| p.root))
        .collect()
}

/// [`resume`]; `relaunch`: the call of a relaunch under way (`relaunch`),
/// the only one that may go on with it meanwhile.
pub(super) async fn resume_as(
    ctx: &Ctx<'_>,
    session: SessionId,
    parts: Parts,
    relaunch: bool,
) -> Result<SessionInfo> {
    joined(&parts)?;
    let sessions = ctx.sessions;
    let (info, agent_session, launch, relaunching) = sessions.find(&session, |s| {
        (s.info(), s.agent_session(), s.launch(), s.relaunching())
    })?;
    if !info.status.is_ended() {
        return Err(conflict("the session is still running"));
    }
    not_read_only(ctx, &info.project)?;
    if relaunching && !relaunch {
        return Err(conflict("the agent is starting again with its new access"));
    }
    let agent_session = agent_session
        .ok_or_else(|| conflict("the agent did not report how to resume this session"))?;
    if info.mode == SessionMode::Isolated && launch.is_none() {
        return Err(conflict(
            "this worker's worktree is not known since Ovra restarted",
        ));
    }
    let tools = launch.as_ref().and_then(|l| l.tools);
    let place = match tools {
        Some(ToolRole::Coordinator) => None,
        // A resume does not wait: the person picks the moment.
        _ => match check_room(ctx, &info.project, info.mode)? {
            Room::Free(place) => place,
            Room::Full => {
                return Err(conflict(
                    "every agent place in this project is taken. Continue this when one of \
                     them finishes, or stop one. Settings > Claude sets how many may work at once.",
                ));
            }
        },
    };
    // Its conversation lives in its account's folder: no other account
    // can continue it.
    let account = info.account.as_deref().unwrap_or(DEFAULT_ACCOUNT);
    if ctx
        .projects
        .agent_settings()?
        .account(Some(account))
        .is_none()
    {
        return Err(conflict(
            "this session's Claude account was removed; add it again to continue the session",
        ));
    }
    let target = prepare(
        ctx,
        None,
        &info.project,
        Asked {
            agent: info.agent,
            mode: info.mode,
            tools,
            account: Some(account),
            review_of_worker: false,
        },
    )
    .await?;
    let launch = launch.unwrap_or(Launch {
        cwd: PathBuf::from(&target.project.root),
        tools: None,
    });
    let base = baseline(ctx, &info.project, &session, info.mode, &launch).await?;
    review_from(ctx, &info.project, &session, &launch, base).await;
    let restart = || sessions.find(&session, |s| s.restart());
    match sessions.core() {
        // Checked together with the restart, so a worktree being removed
        // is never resumed into.
        Some(core) => crate::orchestration::unless_cleaned(&core, &session, restart)??,
        None => restart()?,
    }
    // Restarted: it counts itself now.
    drop(place);
    let target = trusted_in(ctx, target, &launch.cwd).await;
    run(ctx, &session, target, launch, parts, Some(agent_session)).await
}

/// Starts a sleeping session's agent again in its own conversation with
/// `parts` (`sleep`): as [`resume_as`], but the session never ended, so it
/// keeps its place, its baseline and its review.
pub(super) async fn wake_as(
    ctx: &Ctx<'_>,
    session: SessionId,
    parts: Parts,
    images: Vec<AgentImage>,
) -> Result<SessionInfo> {
    let sessions = ctx.sessions;
    let (info, agent_session, launch) =
        sessions.find(&session, |s| (s.info(), s.agent_session(), s.launch()))?;
    let (Some(agent_session), Some(launch)) = (agent_session, launch) else {
        return Err(conflict(
            "the agent did not report how to resume this session",
        ));
    };
    let target = prepare(
        ctx,
        // Its own folder stays its own.
        Some(&session),
        &info.project,
        Asked {
            agent: info.agent,
            mode: info.mode,
            tools: launch.tools,
            account: Some(info.account.as_deref().unwrap_or(DEFAULT_ACCOUNT)),
            review_of_worker: false,
        },
    )
    .await?;
    // A level that waited for another launch gets it now.
    let relaunched = sessions.find(&session, |s| s.relaunch().take_waits())?;
    let restart = || {
        sessions.find(&session, |s| {
            s.session.images = images;
            s.restart();
        })
    };
    match sessions.core() {
        Some(core) => crate::orchestration::unless_cleaned(&core, &session, restart)??,
        None => restart()?,
    }
    let target = trusted_in(ctx, target, &launch.cwd).await;
    let parts = if relaunched {
        std::iter::once((super::relaunch::NOTE.to_owned(), MessageFrom::Ovra))
            .chain(parts)
            .collect()
    } else {
        parts
    };
    run(ctx, &session, target, launch, parts, Some(agent_session)).await
}

/// How a session's agent runs, as its launch decides it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct RunsAs {
    /// As the person, outside the sandbox.
    pub(super) outside_sandbox: bool,
    /// In Claude's own auto mode (ADR 0032).
    pub(super) auto_mode: bool,
}

/// How a session of `agent` at `access` runs. Full access and bypass run
/// as the person (ADR 0019, 0024), and so does a level that reads as Auto
/// (ADR 0032): only Claude, whose every call the core decides, never a
/// terminal session (its hook knows only the policy) or a research
/// session, and on a remote machine only up to its cap
/// (`Core::level_cap`). In auto mode a task's lead acts itself too
/// (`docs/specs/coordinator-acts.md`).
pub(super) fn runs_as(
    core: Option<&crate::Core>,
    agent: AgentKind,
    terminal: bool,
    mode: SessionMode,
    access: Option<AccessLevel>,
) -> RunsAs {
    let no_sandbox = core.is_some_and(no_working_sandbox);
    let as_auto = access.is_some_and(|l| crate::policy::access::reads_as_auto(l, no_sandbox));
    let outside_sandbox = agent == AgentKind::Claude
        && !terminal
        && mode != SessionMode::Research
        && access.is_some_and(|l| core.is_some_and(|c| c.allows_level(l)))
        && (as_auto || access.is_some_and(AccessLevel::outside_sandbox));
    RunsAs {
        outside_sandbox,
        auto_mode: outside_sandbox && as_auto,
    }
}

/// Why an agent does not start on a remote machine without a sandbox.
const NO_SANDBOX_HERE: &str =
    "This machine has no sandbox. Turn on Run without a sandbox for it in Settings > Access.";

/// A remote machine without a working sandbox whose "Run without a
/// sandbox" is off: no agent starts there.
pub(super) fn needs_missing_sandbox(core: &crate::Core) -> bool {
    core.on_remote_machine()
        && !core.runs_without_sandbox()
        && !core
            .sandbox()
            .is_some_and(|s| matches!(s.status(), crate::services::SandboxStatus::Available { .. }))
}

/// This computer's sandbox cannot hold an agent (a Mac with the sandbox
/// off): Edit files and Work alone then read as Auto too; on a remote
/// machine only with its "Run without a sandbox" switch, else they wait
/// for a sandbox that is not there and do not run. A core built without
/// a sandbox service keeps the levels' own rules. Said of the computer,
/// never of one run: a run outside the sandbox reports none.
pub(crate) fn no_working_sandbox(core: &crate::Core) -> bool {
    core.sandbox()
        .is_some_and(|s| !matches!(s.status(), crate::services::SandboxStatus::Available { .. }))
        && core.runs_without_sandbox()
}

/// What an interrupted session is told when it goes on, in Ovra's words:
/// the first line is the one the person reads in the transcript.
pub(crate) const INTERRUPTED_NOTE: &str = "Continued after Ovra closed in the middle of this turn.\n\
     Your last turn was cut off. Continue the task where you left off: check what is already \
     done first, and do not redo it.";

/// `agents.resume_interrupted`: coordinators first, so that their workers
/// have someone to report to. One that cannot go on stays as it is.
async fn resume_interrupted(
    ctx: &Ctx<'_>,
    project: &ProjectId,
    only: Option<&SessionId>,
) -> Result<(Vec<SessionId>, Vec<NotResumed>)> {
    let sessions = ctx.sessions;
    let mut cut_off: Vec<(SessionId, bool)> = sessions
        .list(project)
        .into_iter()
        .filter(|s| s.interrupted && only.is_none_or(|id| id == &s.id))
        .map(|s| {
            let coordinator = sessions
                .find(&s.id, |v| {
                    v.launch().and_then(|l| l.tools) == Some(ToolRole::Coordinator)
                })
                .unwrap_or(false);
            (s.id, coordinator)
        })
        .collect();
    if let Some(id) = only
        && cut_off.is_empty()
    {
        return Err(conflict(&format!(
            "session {} was not cut off by Ovra closing",
            id.0
        )));
    }
    cut_off.sort_by_key(|(_, coordinator)| !coordinator);
    let mut resumed = Vec::new();
    let mut left = Vec::new();
    for (session, _) in cut_off {
        let note = vec![(INTERRUPTED_NOTE.to_owned(), MessageFrom::Ovra)];
        match resume(ctx, session.clone(), note).await {
            Ok(_) => resumed.push(session),
            Err(err) => left.push(NotResumed {
                session,
                reason: err.message,
            }),
        }
    }
    Ok((resumed, left))
}

/// Whether a session in `cwd` may change its extension drafts
/// (`protected::DRAFTS_IN_WORK_DIR`) although `.ovra` is protected: only a
/// worker in its own task copy (owner, 2026-12-06).
pub(crate) fn writes_drafts(mode: SessionMode, cwd: &Path, root: &Path) -> bool {
    mode == SessionMode::Isolated && cwd != root
}

/// What a session may touch in a sandbox. A worker reads its main
/// repository's git folder, which its worktree's history lives in.
/// `forward`: the ports of its work dir's servers (ADR 0008). The agent's
/// own state is the runtime's to add: it knows its provider's lists, and
/// the account's folder is `AgentSpec::config_dir`.
pub(crate) fn profile(
    project: &Project,
    mode: SessionMode,
    cwd: &Path,
    network: ProfileNetwork,
    forward: Vec<u16>,
) -> SandboxProfile {
    SandboxProfile {
        kind: crate::services::ProfileKind::Agent,
        agent_state: None,
        project: Some(project.id.clone()),
        work_env: None,
        grants: Vec::new(),
        work_dir: cwd.to_path_buf(),
        work_dir_read_only: mode == SessionMode::Research,
        // Its own task copy: where it builds extension drafts.
        drafts: writes_drafts(mode, cwd, Path::new(&project.root)),
        read: match mode {
            SessionMode::Isolated => vec![PathBuf::from(&project.root).join(".git")],
            // A second opinion in a worker's worktree reads its history too.
            SessionMode::Research if cwd != Path::new(&project.root) => {
                vec![PathBuf::from(&project.root).join(".git")]
            }
            SessionMode::Direct | SessionMode::Research => Vec::new(),
        },
        write: Vec::new(),
        more_work_dirs: Vec::new(),
        expose: Vec::new(),
        forward,
        network,
    }
}

/// Starts the runtime for session `id`, which is `starting`, with `parts`.
async fn run(
    ctx: &Ctx<'_>,
    id: &SessionId,
    target: Target,
    launch: Launch,
    parts: Parts,
    resume: Option<String>,
) -> Result<SessionInfo> {
    // After a go-back, the conversation goes on from where it went.
    let (resume, resume_at) = match ctx
        .sessions
        .find(id, |s| super::rewind::pending(&s.transcript()))?
    {
        None => (resume, None),
        Some(None) => (None, None),
        Some(Some(point)) => (Some(point.conversation), Some(point.message)),
    };
    let parts = with_note(ctx, id, parts);
    let (parts, board) = with_board(ctx, id, parts);
    let mut prompt = joined(&parts)?;
    let sessions = ctx.sessions;
    // A resume that carries only Ovra's words keeps the reply in the
    // person's language, as `send` does.
    // A part's first message is its coordinator's, not the person's: it
    // gets the note too when its coordinator heard enough of the person's
    // words to show their language.
    if !target.terminal {
        let earlier = said_before(ctx, id);
        let part_first = resume.is_none()
            && leading_part(ctx, id).is_some()
            && crate::provenance::person_sample(&earlier).is_some();
        // A drift back from English first: its note is the stronger one.
        // A lead's first message: its English brief must not set the language.
        let note = if resume.is_some() {
            crate::provenance::drift_note(&parts, &earlier, last_reply(ctx, id).as_deref())
                .or_else(|| crate::provenance::language_note(&parts, &earlier))
        } else if part_first {
            crate::provenance::language_note(&parts, &earlier)
        } else {
            crate::provenance::first_note(&parts)
        };
        if let Some(note) = note {
            prompt.push_str(&format!("\n\n<ovra-note>\n{note}\n</ovra-note>"));
            check_text(&prompt)?;
        }
    }
    let project = target.project.id.clone();
    // A remote machine without a working sandbox runs no agent, at any
    // level, until the person turns on its "Run without a sandbox"
    // (`docs/specs/ssh-remotes.md`, T8; ADR 0016, amendment 2026-12-07).
    // Said before the run starts anything, so nothing is left Starting.
    if sessions.core().is_some_and(|c| needs_missing_sandbox(&c)) {
        let host = AgentHost::new(id.clone(), project, sessions.clone(), ctx.sink.clone());
        let message = NO_SANDBOX_HERE.to_owned();
        host.status(AgentStatus::Failed {
            message: message.clone(),
        });
        return Err(ProtocolError::new(ErrorCode::Unavailable, message));
    }
    // Its first message's images go with this run only, whatever happens to it.
    let (run, images, told) = sessions.find(id, |s| {
        s.set_launch(launch.clone());
        s.set_trusted(target.trusted);
        s.set_terminal(target.terminal);
        (s.run(), s.take_images(), s.told(AgentStatus::Starting))
    })?;
    ctx.sink.emit(told);
    if let Some(core) = sessions.core() {
        crate::resources::wake(&core);
        crate::orchestration::on_status(&core, id, &AgentStatus::Starting);
    }
    let host = AgentHost::new(
        id.clone(),
        project.clone(),
        sessions.clone(),
        ctx.sink.clone(),
    );
    for (text, from) in parts.clone() {
        host.message(AgentMessage::UserText {
            at_ms: None,
            text,
            from,
        });
    }
    turn_started(ctx, id, &parts);
    let (agent, mode, no_web, level) = sessions.find(id, |s| {
        let info = s.info();
        (info.agent, info.mode, info.no_web, super::level_of(&info))
    })?;
    let network = sessions
        .net_start(
            ctx.projects,
            ctx.secrets,
            &project,
            id,
            run,
            ctx.sink.clone(),
        )
        .await;
    let network = match network {
        Ok(network) => network,
        // Another run owns the session now: leave its state alone.
        Err(err) if sessions.find(id, |s| s.run() != run)? => return Err(err),
        Err(err) => {
            host.status(AgentStatus::Failed {
                message: format!("the session's netproxy did not start: {}", err.message),
            });
            return Err(err);
        }
    };
    let core = sessions.core();
    // A research session has no tool that could reach a server.
    let forward = match &core {
        Some(core) if mode != SessionMode::Research => {
            let worker = (mode == SessionMode::Isolated).then_some(id);
            crate::servers::forward(core, &project, worker, &launch.cwd).await
        }
        _ => Vec::new(),
    };
    if let Some(core) = &core {
        crate::servers::session_started(core, id);
        // A session in the project folder starts with the copies folder
        // made, so its sandbox keeps it read-only: on Linux and Windows
        // only a path that exists can be (`docs/specs/copies-in-project.md`).
        if launch.cwd == Path::new(&target.project.root) {
            let _ = core.worktrees().copies_dir(launch.cwd.clone()).await;
        }
    }
    let config_dir = target.account.config_dir.map(PathBuf::from);
    let mut sandbox = profile(&target.project, mode, &launch.cwd, network, forward);
    // Folders the person let agents read or write (`policy/folders.rs`):
    // the sandbox shows them read-only. Writing there stays the work of a
    // session without a sandbox: an extra work dir fails the whole session
    // when the folder is gone or overlaps a copy, and a deny folder inside
    // it would be writable.
    let policy = core
        .as_ref()
        .and_then(|core| core.project_store().policy(&target.project.id).ok());
    sandbox.read.extend(
        policy
            .as_ref()
            .map(crate::policy::folders::readable)
            .unwrap_or_default(),
    );
    // The files the person pasted or dropped for the project's tasks
    // (`docs/specs/attachments.md`).
    sandbox.read.extend(
        core.as_ref()
            .and_then(|core| crate::context::attachments::readable(core, &target.project.id)),
    );
    // A worker's ports and roots (`docs/specs/worktree-setup.md`).
    sandbox.work_env = core
        .as_ref()
        .and_then(|core| crate::orchestration::work_env(core, &launch.cwd));
    // A worker's copies of linked repositories (`docs/specs/multi-repo.md`):
    // work dirs like its own, each reading its repository's git folder.
    let linked = core
        .as_ref()
        .map(|core| crate::orchestration::linked(core, id))
        .unwrap_or_default();
    for (dir, git) in &linked {
        sandbox.more_work_dirs.push(dir.clone());
        sandbox.read.push(git.clone());
    }
    sessions.find(id, |s| s.set_network(sandbox.network.clone()))?;
    // The project's own MCP servers the person turned on, for a task's
    // lead too (owner 2026-12-07); not for a research session, which only
    // reads (`docs/specs/project-mcp.md`).
    let servers = match &core {
        Some(core) if mode != SessionMode::Research => {
            let mut servers = crate::catalog::servers::for_session(core, &project).await;
            // The person's own, as in their own sessions
            // (`docs/specs/person-env.md`).
            if agent == AgentKind::Claude {
                let own = crate::catalog::servers::own_for_session(
                    core,
                    &project,
                    config_dir.clone(),
                    &servers,
                )
                .await;
                servers.extend(own);
            }
            // Extensions' tools and servers (ADR 0031, amendment
            // 2026-12-06), after the project's: a name both use is the
            // project's, which may not start with `ext_`.
            if crate::ext::agent_side::gets_tools(agent, mode, launch.tools) {
                servers.extend(crate::ext::agent_side::for_session(core, &project, id).await);
            }
            servers
        }
        _ => Vec::new(),
    };
    // Claude plugins: the ones turned off here never load; the ones Ovra
    // turns on only in the sessions that get the project's servers
    // (`docs/specs/plugins.md`).
    let plugins = match &core {
        Some(core) if agent == AgentKind::Claude => {
            crate::catalog::plugins::for_session(core, &project, mode != SessionMode::Research)
        }
        _ => Default::default(),
    };
    // The wall between groups (ADR 0038, amendment 2026-12-10): the
    // projects the person joined to this task stay open to it.
    let joined: Vec<ProjectId> = core
        .as_ref()
        .map(|core| crate::orchestration::linked_projects(core, id))
        .unwrap_or_default()
        .into_iter()
        .map(|(project, _)| project)
        .collect();
    let own_root = ctx
        .projects
        .get(&project)
        .ok()
        .map(|p| PathBuf::from(p.root));
    let walled: Vec<PathBuf> = crate::groups::walled_for(
        ctx.projects,
        &project,
        &own_root.as_deref().into_iter().collect::<Vec<_>>(),
        &joined,
    )
    .into_iter()
    .map(PathBuf::from)
    .collect();
    // The folders the person's own Claude settings add to the project
    // (`docs/specs/claude-folders.md`): passed as `--add-dir`, since a
    // copy of the project has no `.claude/settings.local.json` of its own,
    // readable in the sandbox and open through the wall. Claude's alone.
    let added = match &core {
        Some(core) if agent == AgentKind::Claude => {
            let (account, home) =
                super::claude_dirs::account_and_home(ctx.runtime, config_dir.clone());
            super::claude_dirs::of_project(
                core,
                account,
                home.as_deref(),
                Path::new(&target.project.root),
                target.trusted,
            )
            .await
        }
        _ => Vec::new(),
    };
    let mut walled = walled;
    let claude_dirs = super::claude_dirs::through_wall(&added, &mut walled);
    sandbox.read.extend(claude_dirs.iter().cloned());
    // Other groups' projects are read, never changed (ADR 0038, amendment
    // 2026-12-11).
    sandbox.read.extend(walled.iter().cloned());
    // A terminal session's hook decides from the policy alone; one that
    // cannot be read does not start (`docs/specs/claude-terminal-fallback.md`).
    let policy = if target.terminal {
        let policy = super::claude_dirs::with_dirs(ctx.projects.policy(&project)?, &claude_dirs);
        // Another group's projects are left to Claude's own `Edit` ask
        // rules (`AgentSpec::walled`): the terminal asks the person.
        let kept = read_only_roots(ctx.projects);
        Some(crate::policy::folders::with_read_only(policy, &kept))
    } else {
        None
    };
    let access = sessions.find(id, |s| s.info().access)?;
    let RunsAs {
        outside_sandbox,
        auto_mode,
    } = runs_as(core.as_ref(), agent, target.terminal, mode, access);
    // Auto where a sandbox works: each command runs inside it, so
    // its text need not be read (`docs/specs/task-boundary.md`). Bypass
    // keeps nothing.
    let contain_commands = outside_sandbox
        && access == Some(AccessLevel::Auto)
        && core
            .as_ref()
            .is_some_and(crate::Core::sandbox_contains_commands);
    // Keys as variables only where no netproxy holds the session
    // (`docs/specs/person-env.md`).
    let unsandboxed = (outside_sandbox && !contain_commands)
        || core.as_ref().is_some_and(|c| {
            !c.sandbox().is_some_and(|s| {
                matches!(s.status(), crate::services::SandboxStatus::Available { .. })
            })
        });
    // Not for a research session, which only reads, nor a coordinator,
    // which directs workers: one that acts itself at Auto gets the
    // person's environment without keys, as the project's Coordinator does.
    let tasks = mode != SessionMode::Research && launch.tools != Some(ToolRole::Coordinator);
    let (person_env, key_names) =
        person_env(ctx, core.as_ref(), &project, agent, unsandboxed && tasks).await;
    // What runs beside a task's Claude session: its own subagents and its
    // advisor, by the project's Pace (`docs/specs/coordinator-setup.md` §4).
    let helpers = match &core {
        Some(core) if agent == AgentKind::Claude && !target.terminal => {
            crate::orchestration::pace_helpers(core, &project, mode, launch.tools, level)
        }
        _ => Default::default(),
    };
    // A provider that cannot reach Ovra's IDE tools works without them
    // in its role (`docs/specs/more-agents.md`).
    let tools = launch.tools.filter(|_| {
        (agent == AgentKind::Claude && !target.terminal)
            || super::terminal::providers_as(ctx.runtime, target.terminal)
                .iter()
                .any(|p| p.id == agent && p.capabilities.ide_tools)
    });
    // Ovra's own tools Claude's check lets by: an unreadable policy keeps
    // only those Ovra decides itself.
    let allowed_tools = match tools {
        Some(role) => match ctx.projects.policy(&project) {
            Ok(policy) => crate::orchestration::allowed_tools(role, &policy),
            Err(_) => crate::orchestration::ovra_decides(role),
        },
        None => Vec::new(),
    };
    let spec = AgentSpec {
        session: id.clone(),
        agent,
        mode,
        cwd: launch.cwd,
        add_dirs: linked
            .into_iter()
            .map(|(dir, _)| dir)
            .chain(claude_dirs.iter().cloned())
            .collect(),
        walled,
        hidden: Vec::new(),
        tools,
        allowed_tools,
        prompt,
        executable: target.account.executable.map(PathBuf::from),
        config_dir,
        trusted: target.trusted,
        resume,
        resume_at,
        sandbox,
        // An agent whose policy Ovra cannot enforce is in the folder only
        // by the project's switch (`check_can`), as the person.
        outside_sandbox: outside_sandbox
            || (agent != AgentKind::Claude
                && mode == SessionMode::Direct
                && launch.tools != Some(ToolRole::Coordinator)
                && super::terminal::providers_as(ctx.runtime, target.terminal)
                    .iter()
                    .any(|p| {
                        p.id == agent
                            && p.capabilities.folder_when_allowed
                            && !p.capabilities.enforced_policy
                    })
                && folder_allowed(ctx.projects, &project)),
        contain_commands,
        auto_mode,
        no_web,
        level,
        images,
        servers,
        plugins,
        terminal: target.terminal,
        policy,
        person_env,
        helpers,
    };
    // A side question branches from what this run started with, in the
    // sandbox: it only answers.
    let base = AgentSpec {
        prompt: String::new(),
        images: Vec::new(),
        // `contain_commands` stays as the core decided its calls; without
        // `outside_sandbox` nothing reads it.
        outside_sandbox: false,
        person_env: crate::services::PersonEnv {
            keys: Vec::new(),
            ..spec.person_env.clone()
        },
        ..spec.clone()
    };
    sessions.find(id, |s| {
        s.set_spec(base, key_names, added);
        // How it runs, for a later level that needs another launch.
        s.relaunch().ran(RunsAs {
            outside_sandbox,
            auto_mode,
        });
    })?;
    // A cloud part runs on Anthropic's machines; the core drives it
    // (ADR 0035).
    let started = match (spec.agent, sessions.core()) {
        (AgentKind::ClaudeCloud, Some(core)) => {
            crate::orchestration::start_cloud(&core, spec, host.clone())
        }
        _ => ctx.runtime.start(spec, host.clone()),
    };
    match started {
        Ok(process) => {
            delivered(ctx, id, board);
            sessions.find(id, |s| s.set_process(Arc::from(process)))?;
        }
        Err(err) => {
            host.status(AgentStatus::Failed {
                message: err.message.clone(),
            });
            return Err(err);
        }
    }
    sessions.find(id, |s| s.info())
}

/// What of the person's own environment a session gets when it runs
/// without a sandbox (`docs/specs/person-env.md`): everything unless they
/// hid it, and the project's keys as their variables, unless they keep
/// keys to the netproxy or turned a key off (`UseKey` deny). Keys only for
/// a Claude task session that runs `unsandboxed`; a key that cannot be
/// read is left out.
pub(super) async fn person_env(
    ctx: &Ctx<'_>,
    core: Option<&crate::Core>,
    project: &ProjectId,
    agent: AgentKind,
    unsandboxed: bool,
) -> (crate::services::PersonEnv, Vec<KeyVariable>) {
    let switches = ctx
        .projects
        .agent_settings()
        .map(|s| s.person_env)
        // Unreadable settings: as if hidden, no keys.
        .unwrap_or(crate::protocol::agents::PersonEnvSwitches {
            hide_env: true,
            keys_proxy_only: true,
        });
    let mut env = crate::services::PersonEnv {
        hidden: switches.hide_env,
        keys: Vec::new(),
    };
    let Some(core) = core.filter(|_| unsandboxed && agent == AgentKind::Claude) else {
        return (env, Vec::new());
    };
    let mut names = Vec::new();
    if !switches.keys_proxy_only {
        for (name, value) in key_variables(core, project).await {
            env.keys.push((name.variable.clone(), value));
            names.push(name);
        }
    }
    (env, names)
}

/// The project's keys as their variables, as a Claude session without a
/// sandbox gets them (`docs/specs/person-env.md`): not a key the person
/// turned off, a simulator password, or any key while "Keys only through
/// the proxy" is on (or the settings cannot be read). Its commands that
/// run outside the sandbox (`run_long`) get those of them its agent got
/// (`Session::key_names`).
pub(crate) async fn key_variables(
    core: &crate::Core,
    project: &ProjectId,
) -> Vec<(KeyVariable, crate::protocol::secrets::SecretValue)> {
    let store = core.project_store();
    let proxy_only = store
        .agent_settings()
        .map_or(true, |s| s.person_env.keys_proxy_only);
    let mut keys = Vec::new();
    if proxy_only {
        return keys;
    }
    let Ok(policy) = store.policy(project) else {
        return keys;
    };
    let secrets = core.secrets_store();
    let Ok(bound) = secrets.list(project) else {
        return keys;
    };
    for secret in bound {
        let Some(variable) = secret.variable.clone() else {
            continue;
        };
        let off = matches!(
            crate::policy::keys::decide(&policy, &secret.name, None),
            Some((crate::protocol::policy::PolicyAction::Deny, _))
        );
        if off || secret.simulator {
            continue;
        }
        let store = secrets.clone();
        let (project, name) = (project.clone(), secret.name.clone());
        if let Ok(value) = crate::secrets::blocking(move || store.value(&project, &name)).await {
            let name = KeyVariable {
                key: secret.name,
                variable,
            };
            keys.push((name, value));
        }
    }
    keys
}

/// A key a session gets as a variable: the key's name and the variable's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct KeyVariable {
    pub(crate) key: String,
    pub(crate) variable: String,
}

/// A session outside the project root (a worker's worktree) loads the
/// project's settings only if the copy in its own folder is exactly what the
/// user trusted: an agent could have changed it there.
pub(super) async fn trusted_in(ctx: &Ctx<'_>, mut target: Target, cwd: &Path) -> Target {
    if target.trusted && cwd != Path::new(&target.project.root) {
        let trusted = ctx
            .projects
            .trusted_config(&target.project.id)
            .ok()
            .flatten();
        let here = ctx.runtime.project_config(cwd.to_path_buf()).await.ok();
        target.trusted =
            matches!((trusted, here), (Some(t), Some(h)) if t.fingerprint == h.fingerprint);
    }
    target
}

/// What the project would load now, and what the user trusted.
pub(super) async fn review(ctx: &Ctx<'_>, project: &ProjectId) -> Result<ProjectConfigReview> {
    let root = PathBuf::from(ctx.projects.get(project)?.root);
    let current = ctx.runtime.project_config(root).await?;
    let trusted = ctx.projects.trusted_config(project)?;
    Ok(ProjectConfigReview { current, trusted })
}

/// `projects.trust`: trusting records exactly the configuration the user
/// reviewed, identified by its fingerprint.
pub(crate) async fn trust(
    ctx: &Ctx<'_>,
    project: &ProjectId,
    trusted: bool,
    fingerprint: Option<String>,
) -> Result<Project> {
    if !trusted {
        return ctx.projects.set_trusted(project, None);
    }
    let Some(fingerprint) = fingerprint else {
        return Err(ProtocolError::new(
            ErrorCode::BadRequest,
            "trusting a project needs the fingerprint of what was reviewed",
        ));
    };
    let current = review(ctx, project).await?.current;
    if current.fingerprint != fingerprint {
        return Err(conflict(
            "the project's settings changed while you reviewed them; review them again",
        ));
    }
    ctx.projects.set_trusted(project, Some(current))
}

/// Whether `context` carries text other people wrote (a GitHub issue, a CI
/// log), which a research session reads without the web (ADR 0013).
pub(crate) fn others_text(context: &[crate::protocol::context::ContextItem]) -> bool {
    use crate::protocol::context::ContextWhat;
    context.iter().any(|c| {
        matches!(
            c.what,
            ContextWhat::Issue { .. } | ContextWhat::Check { .. }
        )
    })
}

/// The person's `text` with what they added with `@` and the elements they
/// picked in the session's browser, in Ovra's words, and the images; the
/// number of picks if any went with it (the last part).
async fn person_parts(
    ctx: &Ctx<'_>,
    session: &SessionId,
    text: String,
    context: &[crate::protocol::context::ContextItem],
) -> Result<(Parts, Vec<AgentImage>, Option<usize>)> {
    let sessions = ctx.sessions;
    if others_text(context) {
        sessions.find(session, |s| s.drop_web())?;
    }
    let core = sessions.core();
    let added = match &core {
        Some(core) => {
            let (project, agent) =
                sessions.find(session, |s| (s.info().project, s.info().agent))?;
            let sees = sees_images(ctx, agent);
            crate::context::message(core, &project, Some(session), context, sees).await?
        }
        None if context.is_empty() => None,
        None => return Err(shutting_down()),
    };
    let picks = core
        .as_ref()
        .and_then(|c| crate::browser::pending(c, session));
    let mut parts = vec![(text, MessageFrom::Person)];
    let images = added.as_ref().map(|c| c.images.clone()).unwrap_or_default();
    parts.extend(added.map(|c| (c.text, MessageFrom::Ovra)));
    let count = picks.as_ref().map(|(_, count)| *count);
    parts.extend(picks.map(|(t, _)| (t, MessageFrom::Ovra)));
    Ok((parts, images, count))
}

/// Room the marks around each part take for the agent (`provenance`).
const PART_MARKS: usize = 512;

/// Adds the output of the person's finished `!` commands that waits for
/// their next message (`docs/specs/person-commands.md`) as Ovra's note,
/// cut to the room `parts` leave; the ids to settle once the message went
/// or did not ([`commands_settled`]).
pub(super) fn with_commands(
    ctx: &Ctx<'_>,
    session: &SessionId,
    parts: &mut Parts,
) -> Vec<crate::protocol::shell::RunId> {
    let Some(core) = ctx.sessions.core() else {
        return Vec::new();
    };
    let used: usize = parts.iter().map(|(t, _)| t.len() + PART_MARKS).sum();
    // The board's entries and notes may join too.
    let room = MAX_TEXT_BYTES.saturating_sub(used + 4 * PART_MARKS) / 2;
    let at = crate::protocol::shell::RunsAt::Session {
        session: session.clone(),
    };
    match crate::shell::take(&core, &at, room) {
        Some((note, ids)) => {
            parts.push((note, MessageFrom::Ovra));
            ids
        }
        None => Vec::new(),
    }
}

pub(super) fn commands_settled(
    ctx: &Ctx<'_>,
    session: &SessionId,
    ids: &[crate::protocol::shell::RunId],
    sent: bool,
) {
    if let (Some(core), false) = (ctx.sessions.core(), ids.is_empty()) {
        let at = crate::protocol::shell::RunsAt::Session {
            session: session.clone(),
        };
        crate::shell::settle(&core, &at, ids, sent);
    }
}

/// Refuses `parts` that would make too long a message.
pub(super) fn check_parts(parts: &Parts) -> Result<()> {
    joined(parts).map(drop)
}

/// Sends `parts` as the running session's next message; empty `parts`
/// send only what waits for it on its task's board, if anything.
pub(crate) fn send(ctx: &Ctx<'_>, session: SessionId, parts: Parts) -> Result<()> {
    send_parts(ctx, session, parts, Vec::new(), Written::now(false))
}

/// [`send`] with images, for an agent that sees them; the person's words
/// among `parts` were `written` then and there.
pub(super) fn send_parts(
    ctx: &Ctx<'_>,
    session: SessionId,
    parts: Parts,
    images: Vec<AgentImage>,
    written: Written,
) -> Result<()> {
    let only_board = parts.is_empty();
    if !only_board {
        joined(&parts)?;
    }
    // Started again at a new level: the message waits for the new run.
    if super::relaunch::keeps(ctx, &session, &parts, &images, written)? {
        return Ok(());
    }
    // Its turn runs, and its new level waits for another launch: the
    // message waits for the turn's end, which starts it again.
    if super::relaunch::holds(ctx, &session, &parts, &images, written)? {
        return Ok(());
    }
    let sessions = ctx.sessions;
    let (process, info, stopping) =
        sessions.find(&session, |s| (s.process(), s.info(), s.stopping()))?;
    // Asleep (`sleep`): this message starts it again.
    if process.is_none()
        && !stopping
        && let Some(sent) =
            super::sleep::send(ctx, &session, parts.clone(), images.clone(), written)
    {
        return sent;
    }
    let process = match process {
        Some(process) if !stopping => process,
        Some(_) => return Err(conflict("the session is stopping")),
        None if info.status == AgentStatus::Queued => {
            return Err(conflict(
                "the agent waits for a free place and starts when another agent finishes",
            ));
        }
        None if info.status == AgentStatus::Preparing => {
            return Err(conflict(
                "the agent's worktree is being prepared; it starts when that is done",
            ));
        }
        None => return Err(conflict("the session has ended")),
    };
    if info.terminal {
        // Only the person writes into a terminal session, where Claude may
        // be asking (Ovra's notes may go with their words); the board's
        // entries wait.
        if only_board {
            return Ok(());
        }
        let person = parts.iter().any(|(_, from)| *from == MessageFrom::Person);
        let only_notes = parts
            .iter()
            .all(|(_, from)| matches!(from, MessageFrom::Person | MessageFrom::Ovra));
        if !(person && only_notes) {
            return Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "this session runs in a terminal and takes messages only from the person",
            ));
        }
    }
    let parts = with_note(ctx, &session, parts);
    // A new access level that needs another launch: this message starts
    // the agent again with it (`relaunch`), and the new run takes what
    // waits on its board.
    if !info.terminal && super::relaunch::take(ctx, &session, &parts, &images, written) {
        return Ok(());
    }
    let (parts, board) = if info.terminal {
        (parts, None)
    } else {
        with_board(ctx, &session, parts)
    };
    if only_board && board.is_none() {
        return Ok(());
    }
    let mut text = joined(&parts)?;
    // Not a part: the transcript shows what was said, not this reminder.
    // Never typed into a terminal, where Claude may be asking.
    let note = if info.terminal {
        None
    } else {
        let earlier = said_before(ctx, &session);
        crate::provenance::drift_note(&parts, &earlier, last_reply(ctx, &session).as_deref())
            .or_else(|| crate::provenance::language_note(&parts, &earlier))
    };
    if let Some(note) = note {
        text.push_str("\n\n<ovra-note>\n");
        text.push_str(&note);
        text.push_str("\n</ovra-note>");
        check_text(&text)?;
    }
    let host = AgentHost::new(
        session.clone(),
        info.project,
        sessions.clone(),
        ctx.sink.clone(),
    );
    for (text, from) in parts.clone() {
        host.message_written(
            AgentMessage::UserText {
                at_ms: None,
                text,
                from,
            },
            Some(written),
        );
    }
    turn_started(ctx, &session, &parts);
    host.set_status(AgentStatus::Working);
    process.send_with_images(text, images)?;
    delivered(ctx, &session, board);
    Ok(())
}

/// Denies what the agent waits for and asks it to end; the runtime then
/// reports `stopped`. Stopping an ended session only stops its long runs,
/// so their end does not start it again.
pub(crate) fn stop(ctx: &Ctx<'_>, session: SessionId) -> Result<()> {
    stop_as(ctx, session, false)
}

/// [`stop`] made by the session's task lead (`stop_agent`): the lead may
/// go on with it later. Marked with the stop, under the sessions' lock, and
/// only when no stop is under way or done: another stop is never the
/// lead's, and any stop after this one clears it.
pub(crate) fn stop_by_lead(ctx: &Ctx<'_>, session: SessionId) -> Result<()> {
    stop_as(ctx, session, true)
}

fn stop_as(ctx: &Ctx<'_>, session: SessionId, by_lead: bool) -> Result<()> {
    let sessions = ctx.sessions;
    if let Some(core) = sessions.core() {
        super::long_runs::session_stopped(&core, &session);
        super::term_tools::session_stopped(&core, &session);
        super::debug::session_stopped(&core, &session);
    }
    let (process, project, denied) = sessions.find(&session, |s| {
        if !by_lead {
            s.session.stopped_by_lead = false;
        } else if !s.status().is_ended() && !s.stopping() {
            s.session.stopped_by_lead = true;
        }
        let denied = if s.status().is_ended() {
            Vec::new()
        } else {
            s.begin_stop()
        };
        (s.process(), s.info().project, denied)
    })?;
    let host = AgentHost::new(session, project, sessions.clone(), ctx.sink.clone());
    host.resolved(denied, Decision::Deny);
    match process {
        Some(process) => process.stop(),
        None => host.status(AgentStatus::Stopped),
    }
    Ok(())
}

/// Stops every session of a project that is being removed.
pub(crate) fn stop_project(ctx: &Ctx<'_>, project: &ProjectId) {
    // An ended session's long runs too.
    if let Some(core) = ctx.sessions.core() {
        for info in ctx.sessions.list(project) {
            super::long_runs::session_stopped(&core, &info.id);
            super::term_tools::session_stopped(&core, &info.id);
            super::debug::session_stopped(&core, &info.id);
        }
    }
    for session in ctx.sessions.running(project) {
        // A session that ended meanwhile is fine to skip.
        let _ = stop(ctx, session);
    }
}

/// Prompts and messages must say something and fit in the transcript.
pub(crate) fn check_text(text: &str) -> Result<()> {
    if text.trim().is_empty() {
        return Err(ProtocolError::new(
            ErrorCode::BadRequest,
            "the message is empty",
        ));
    }
    if text.len() > MAX_TEXT_BYTES {
        return Err(ProtocolError::new(
            ErrorCode::BadRequest,
            format!("the message is longer than {} KiB", MAX_TEXT_BYTES / 1024),
        ));
    }
    Ok(())
}

/// Whether `session` runs in a terminal.
fn is_terminal(ctx: &Ctx<'_>, session: &SessionId) -> Result<bool> {
    ctx.sessions.find(session, |s| s.info().terminal)
}

pub(super) fn conflict(message: &str) -> ProtocolError {
    ProtocolError::new(ErrorCode::Conflict, message)
}

/// Why an interrupt denies what the turn asked; a key's answer is not kept
/// from it (`keys.rs`).
pub(crate) const INTERRUPTED: &str = "the turn was interrupted";

/// `by`: who answers, for the audit log.
pub(crate) fn permissions(
    ctx: &Ctx<'_>,
    request: PermissionsRequest,
    by: DecidedBy,
) -> Result<Response> {
    let permissions = &ctx.sessions.permissions;
    match request {
        PermissionsRequest::Pending => {
            let mut pending = permissions.pending();
            if matches!(by, DecidedBy::Phone { .. }) {
                pending.retain(|r| !crate::companion::desktop_only(r));
            }
            Ok(Response::Permissions(PermissionsResponse::Pending(pending)))
        }
        PermissionsRequest::Answer { id, answer, .. } => {
            // A draft extension is allowed at the computer only, where
            // the person can open its folder (ADR 0031, amendment
            // 2026-12-06).
            if matches!(by, DecidedBy::Phone { .. })
                && permissions
                    .pending()
                    .iter()
                    .any(|r| r.id == id && crate::companion::desktop_only(r))
            {
                return Err(ProtocolError::new(
                    ErrorCode::Forbidden,
                    "this is answered on the computer only",
                ));
            }
            let decision = answer.decision;
            if !permissions.answer(&id, answer, by) {
                return Err(ProtocolError::new(
                    ErrorCode::NotFound,
                    format!("permission request {} is not pending", id.0),
                ));
            }
            ctx.sink.emit(PermissionsEvent::Resolved { id, decision });
            Ok(OK)
        }
    }
}

/// The first line of the prompt, at most 80 characters. Without the em
/// spaces that mark a file's name in the box (`ui/src/agents/inline.ts`):
/// in a title they read as a gap.
pub(super) fn title(prompt: &str) -> String {
    let line = first_own_line(prompt);
    let line = line.replace('\u{2003}', "");
    let line = line.trim();
    match line.char_indices().nth(80) {
        Some((cut, _)) => format!("{}…", &line[..cut]),
        None => line.to_owned(),
    }
}

/// The prompt's first non-empty line outside Ovra's own notes (`<ovra-note>` and the like, which Ovra adds to
/// what the person wrote); a note's first line when the prompt holds nothing else; never a tag line.
fn first_own_line(prompt: &str) -> &str {
    let tag = |l: &str| {
        let l = l.trim();
        l.starts_with("<ovra-") || l.starts_with("</ovra-")
    };
    let mut depth = 0usize;
    let mut noted = None;
    for line in prompt.lines() {
        let t = line.trim();
        if tag(t) {
            if t.starts_with("</") {
                depth = depth.saturating_sub(1);
            } else if !t.ends_with("/>") && !t.contains("</") {
                depth += 1;
            }
            continue;
        }
        if t.is_empty() {
            continue;
        }
        if depth == 0 {
            return line;
        }
        noted.get_or_insert(line);
    }
    noted.unwrap_or("")
}

/// How long a task's first title may be, in characters.
const TASK_TITLE: usize = 60;

/// A task's title until the agent names it: the first sentence of the
/// prompt's first line, cut at a word to at most 60 characters. The
/// agent's name replaces it once its answer comes (`naming.rs`).
pub(super) fn task_title(prompt: &str) -> String {
    let line = title(prompt);
    let line = line.trim_end_matches('…');
    // The first sentence: up to a full stop, question or exclamation mark
    // followed by a space and no small letter (not "e.g. a"), after two
    // words at least.
    let sentence = line
        .char_indices()
        .find(|&(at, c)| {
            matches!(c, '.' | '?' | '!' | ';')
                && line[..at].contains(' ')
                && line[at + c.len_utf8()..]
                    .strip_prefix(' ')
                    .and_then(|rest| rest.chars().next())
                    .is_some_and(|next| !next.is_lowercase())
        })
        .map_or(
            line,
            |(at, c)| {
                if c == '?' { &line[..=at] } else { &line[..at] }
            },
        );
    let Some((cut, _)) = sentence.char_indices().nth(TASK_TITLE) else {
        return sentence.trim().to_owned();
    };
    let head = &sentence[..cut];
    let head = head
        .rfind(char::is_whitespace)
        .filter(|&at| at >= TASK_TITLE / 2)
        .map_or(head, |at| &head[..at]);
    format!("{}…", head.trim_end_matches([',', ':', ' ', '-']))
}

fn shutting_down() -> ProtocolError {
    ProtocolError::new(ErrorCode::Unavailable, "Ovra is shutting down")
}

#[cfg(test)]
mod read_only_tests {
    use crate::protocol::projects::{Group, GroupId, Groups};
    use crate::services::ProjectStore;

    #[test]
    fn a_terminal_session_s_policy_refuses_writes_into_a_read_only_project() {
        let store = crate::fakes::MemoryProjects::default();
        let a = store
            .add(std::path::Path::new(crate::test_path!("/spark/app")))
            .expect("add");
        let b = store
            .add(std::path::Path::new(crate::test_path!("/spark/api")))
            .expect("add");
        let groups = Groups {
            next: 1,
            list: vec![Group {
                id: GroupId("g0".into()),
                name: "spark".into(),
                projects: vec![a.id.clone(), b.id.clone()],
                read_only: vec![b.id.clone()],
            }],
        };
        store.set_groups(&groups).expect("groups");
        assert_eq!(
            super::read_only_roots(&store),
            std::slice::from_ref(&b.root)
        );
        let policy = crate::policy::folders::with_read_only(
            store.policy(&a.id).expect("policy"),
            &super::read_only_roots(&store),
        );
        let call = crate::fakes::tool(
            "Write",
            serde_json::json!({"file_path": format!("{}/x.rs", b.root), "content": "x"}),
        )
        .call;
        let decided =
            crate::policy::folders::decide(&policy, &call, std::path::Path::new(&a.root), true);
        assert!(matches!(
            decided,
            Some((crate::protocol::policy::PolicyAction::Deny, _))
        ));
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{task_title, writes_drafts};
    use crate::protocol::agents::SessionMode;

    #[test]
    fn only_a_worker_in_its_own_copy_writes_extension_drafts() {
        let (root, copy) = (Path::new("/p"), Path::new("/p/.ovra-copies/t1"));
        for (mode, cwd, writes) in [
            (SessionMode::Isolated, copy, true),
            (SessionMode::Isolated, root, false),
            (SessionMode::Direct, root, false),
            (SessionMode::Direct, copy, false),
            (SessionMode::Research, root, false),
            (SessionMode::Research, copy, false),
        ] {
            assert_eq!(writes_drafts(mode, cwd, root), writes, "{mode:?} {cwd:?}");
        }
    }

    #[test]
    fn a_task_title_is_the_first_sentence_cut_at_a_word() {
        assert_eq!(
            task_title(
                "Triage the TestFlight feedback. Group it by area and say what to fix first."
            ),
            "Triage the TestFlight feedback"
        );
        assert_eq!(
            task_title("\n  Why does login fail? Look at auth.rs"),
            "Why does login fail?"
        );
        assert_eq!(task_title("Fix the build"), "Fix the build");
        // Ovra's own notes around what the person wrote are never the title.
        assert_eq!(
            task_title(
                "<ovra-note>\nThe person edited their message.\n</ovra-note>\n\nAdd dark mode"
            ),
            "Add dark mode"
        );
        assert_eq!(
            task_title("<ovra-note>\nThe person edited their message: Add dark mode\n</ovra-note>"),
            "The person edited their message: Add dark mode"
        );
        assert_eq!(
            task_title("Look at \u{2003}Screenshot 10.33 and fix it"),
            "Look at Screenshot 10.33 and fix it"
        );
        assert_eq!(task_title("Use e.g. a map here"), "Use e.g. a map here");
        assert_eq!(
            task_title(
                "Go through every screen of the settings window and make the spacing between groups the same everywhere"
            ),
            "Go through every screen of the settings window and make the…"
        );
        assert_eq!(
            task_title("x".repeat(70).as_str()),
            format!("{}…", "x".repeat(60))
        );
    }
}
