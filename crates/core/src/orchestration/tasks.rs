//! Tasks: one coordinator and the workers it starts, within limits.

use std::path::PathBuf;

use super::{Result, Workspace, after, conflict, forbidden, not_found, prepare, review, slots};
use crate::Core;
use crate::agents::{self, NewSession};
use crate::protocol::agents::{
    AgentKind, AgentMessage, AgentStatus, MessageFrom, SessionId, SessionMode,
};
use crate::protocol::board::EntryId;
use crate::protocol::coordinator::Said;
use crate::protocol::levels::{Cap, Level, LevelPick, TaskLevels};
use crate::protocol::orchestration::{
    After, AfterStart, FailedWorker, OrchestrationEvent, OrchestrationRequest,
    OrchestrationResponse, Step, Task, TaskId, TaskLimits, Worker,
};
use crate::protocol::policy::AccessLevel;
use crate::protocol::projects::ProjectId;
use crate::protocol::review::ReviewState;
use crate::protocol::{ErrorCode, OkResponse, ProtocolError, Response};
use crate::services::{IncludedFile, ToolRole};

/// The highest `max_workers` a task may ask for: each worker is a
/// `claude` process with its own worktree.
const MAX_WORKERS_CAP: u32 = 16;

/// A task may hold at most this many times `max_workers` workers whose
/// work is still unsettled: each one is a branch and a worktree, and
/// spawns need no approval. A worker that ended with nothing changed, or
/// whose work the person kept or discarded, holds no place.
const SPAWNS_PER_PLACE: usize = 5;

/// Most tasks that try one prompt: the first and its `attempt_of`s
/// (`docs/specs/attempts.md`). Each is an agent, a worktree and a branch.
const MAX_ATTEMPTS: usize = 3;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(super) struct Entry {
    pub(super) id: TaskId,
    pub(super) project: ProjectId,
    /// For one agent in its own copy (`solo`), its one worker: stopping it
    /// ends the task.
    pub(super) coordinator: SessionId,
    pub(super) workers: Vec<Worker>,
    /// One agent in its own copy, without a coordinator
    /// (`docs/specs/more-agents.md`).
    #[serde(default)]
    pub(super) solo: bool,
    /// A solo task trying the prompt of that first solo task again.
    #[serde(default)]
    pub(super) attempt_of: Option<TaskId>,
    /// The solo task it follows (`docs/specs/task-after-task.md`).
    #[serde(default)]
    pub(super) after: Option<After>,
    /// Its link to the task it follows is done: an `after_keep` task's copy
    /// was made, or the person unlinked or dropped it.
    #[serde(default)]
    pub(super) after_done: bool,
    /// The person's prompt of a task that follows another, to start it
    /// again from the project (`orchestration.unlink`, or after a restart).
    #[serde(default)]
    pub(super) prompt: Option<String>,
    /// The lead's plan (`set_steps`).
    #[serde(default)]
    pub(super) steps: Vec<Step>,
    /// The task of another project an agent started this one for.
    #[serde(default)]
    pub(super) serves: Option<crate::protocol::orchestration::Serves>,
    /// How many agents' `start_task` calls led to it: 0 for a person's or
    /// a schedule's task (ADR 0042 decision 8); kept apart from `serves`,
    /// which a separate task does not set.
    #[serde(default)]
    pub(super) depth: u32,
    /// Workers that could not start, latest attempt per name.
    #[serde(default)]
    failed: Vec<FailedWorker>,
    pub(super) limits: TaskLimits,
    /// Settings' ceiling for the coordinator's parts
    /// (`docs/specs/model-effort.md`).
    #[serde(default)]
    cap: Option<Cap>,
    /// Workers being set up, which count against `max_workers`.
    #[serde(skip)]
    starting: Vec<Starting>,
    /// The person stopped a solo task while its worker was being set up:
    /// it must not start once set up.
    #[serde(skip)]
    stop_asked: bool,
    /// Workers whose worktree was removed, or is being removed, after the
    /// task ended.
    #[serde(default)]
    pub(super) cleaned: Vec<SessionId>,
    /// Someone stopped the coordinator; only then are worktrees removed.
    #[serde(default)]
    pub(super) ended: bool,
    /// Its workers' worktrees: ports, copied files, how far prepared.
    #[serde(default)]
    pub(super) prep: Vec<prepare::Prep>,
    /// Where its kept work goes, decided at its first Keep (ADR 0045).
    #[serde(default)]
    pub(super) lands: Option<super::land::Decided>,
}

/// A worker being set up.
#[derive(Debug, Clone)]
struct Starting {
    name: String,
    /// It will wait for a place in the project.
    queued: bool,
    /// The first of its ports.
    pub(super) port: u16,
}

impl Entry {
    pub(super) fn has_session(&self, session: &SessionId) -> bool {
        &self.coordinator == session || self.workers.iter().any(|w| &w.session == session)
    }

    /// Workers being set up: how many will wait for a place, how many
    /// will work.
    pub(super) fn starting(&self) -> (usize, usize) {
        let queued = self.starting.iter().filter(|s| s.queued).count();
        (queued, self.starting.len() - queued)
    }

    /// The names of the workers being set up.
    pub(super) fn starting_names(&self) -> impl Iterator<Item = &str> {
        self.starting.iter().map(|s| s.name.as_str())
    }

    /// Gives the worker `name`, being set up, the ports from `port` on.
    pub(super) fn set_port(&mut self, name: &str, port: u16) {
        for starting in self.starting.iter_mut().filter(|s| s.name == name) {
            starting.port = port;
        }
    }

    /// The first ports of its workers' blocks, those being set up too.
    pub(super) fn ports(&self) -> impl Iterator<Item = u16> + '_ {
        let made = self.prep.iter().map(|p| p.port);
        made.chain(self.starting.iter().map(|s| s.port))
    }

    pub(super) fn sessions(&self) -> impl Iterator<Item = &SessionId> {
        std::iter::once(&self.coordinator)
            .filter(|_| !self.solo)
            .chain(self.workers.iter().map(|w| &w.session))
    }
}

pub(super) async fn handle(core: &Core, request: OrchestrationRequest) -> Result<Response> {
    match request {
        OrchestrationRequest::Start {
            project,
            prompt,
            limits,
            context,
            agent,
            solo,
            attempt_of,
            model,
            levels,
            plan_first,
            repos,
            access,
            from_coordinator,
            after,
        } => {
            let levels = levels.with_model(model);
            let message = if from_coordinator {
                core.project_store().get(&project)?;
                let said = Said::You {
                    text: prompt.clone(),
                    context: context.clone(),
                    edited: false,
                };
                Some(super::coordinator::say(core, &project, said))
            } else {
                None
            };
            let in_project = project.clone();
            let task = async {
                if let Some(level) = access {
                    crate::policy::access::check(Some(core), level)?;
                }
                if plan_first && !solo {
                    return Err(ProtocolError::new(
                        ErrorCode::BadRequest,
                        "plan first is for one agent in the project or in its own copy",
                    ));
                }
                if after.is_some() && (!solo || attempt_of.is_some() || !repos.is_empty()) {
                    return Err(ProtocolError::new(
                        ErrorCode::BadRequest,
                        "only one agent in its own copy, in one repository and as a first \
                         attempt, follows another task",
                    ));
                }
                if !repos.is_empty() {
                    if !solo || attempt_of.is_some() {
                        return Err(ProtocolError::new(
                            ErrorCode::BadRequest,
                            "only one agent in its own copy, as a first attempt, works across \
                             repositories",
                        ));
                    }
                    super::repos::check(core, &project, &repos, agent).await?;
                }
                if attempt_of.is_some() && !solo {
                    return Err(ProtocolError::new(
                        ErrorCode::BadRequest,
                        "only one agent in its own copy can be another attempt",
                    ));
                }
                agents::check_model(agent, levels.first().0)?;
                let sees = agents::sees_images(&core.agents_ctx(), agent);
                let context = crate::context::message(core, &project, None, &context, sees).await?;
                if solo {
                    let solo = Solo {
                        agent,
                        from: MessageFrom::Person,
                        attempt_of,
                        levels,
                        plan_first,
                        schedule: None,
                        repos,
                        access,
                        after,
                        serves: None,
                        depth: 0,
                    };
                    start_solo(core, project, prompt, context, solo).await
                } else {
                    let with = Coordinator {
                        agent,
                        levels,
                        access,
                        account: None,
                        about: None,
                    };
                    start(core, project, prompt, context, limits, with).await
                }
            }
            .await;
            if let Some(message) = message {
                super::coordinator::started(core, &in_project, message, &task, None);
            }
            Ok(Response::Orchestration(OrchestrationResponse::Task(
                Box::new(task?),
            )))
        }
        OrchestrationRequest::List { project } => {
            core.project_store().get(&project)?;
            clean_up(core, &project).await;
            let entries: Vec<Entry> = core
                .orchestration_state()
                .lock()
                .tasks
                .iter()
                .filter(|t| t.project == project)
                .cloned()
                .collect();
            let tasks = entries.iter().map(|t| view(core, t)).collect();
            Ok(Response::Orchestration(OrchestrationResponse::List(tasks)))
        }
        OrchestrationRequest::Stop { task } => {
            stop(core, &task).await?;
            Ok(Response::Ok(OkResponse::Ok))
        }
        OrchestrationRequest::RetrySetup {
            session,
            skip_setup,
            allow,
        } => {
            if let Some(fingerprint) = allow {
                for other in prepare::allow_setup(core, &session, &fingerprint).await? {
                    // Its own retry: one that ended meanwhile is no error here.
                    let _launching = prepare::retry(core, &other, false);
                }
            }
            // Prepared in the background; its worker's status follows.
            let _launching = prepare::retry(core, &session, skip_setup)?;
            Ok(Response::Ok(OkResponse::Ok))
        }
        OrchestrationRequest::Leftovers { project } => {
            let leftovers = prepare::leftovers(core, &project).await?;
            Ok(Response::Orchestration(OrchestrationResponse::Leftovers(
                leftovers,
            )))
        }
        OrchestrationRequest::RemoveLeftover { project, path } => {
            prepare::remove_leftover(core, &project, &path).await?;
            Ok(Response::Ok(OkResponse::Ok))
        }
        OrchestrationRequest::Copies { project } => Ok(Response::Orchestration(
            OrchestrationResponse::Copies(super::copies::view(core, &project).await?),
        )),
        OrchestrationRequest::CleanUp { project } => Ok(Response::Orchestration(
            OrchestrationResponse::Copies(super::copies::clean_up(core, &project).await?),
        )),
        OrchestrationRequest::Ready { project } => Ok(Response::Orchestration(
            OrchestrationResponse::Ready(super::ready::view(core, &project).await?),
        )),
        OrchestrationRequest::SetReady { project, on } => Ok(Response::Orchestration(
            OrchestrationResponse::Ready(super::ready::set(core, &project, on).await?),
        )),
        OrchestrationRequest::UseSetup { project } => Ok(Response::Orchestration(
            OrchestrationResponse::Ready(super::ready::use_setup(core, &project).await?),
        )),
        OrchestrationRequest::Unlink { task, drop } => {
            let task = after::unlink(core, &task, drop).await?;
            Ok(Response::Orchestration(OrchestrationResponse::Task(
                Box::new(task),
            )))
        }
    }
}

/// How the Coordinator's task for a message runs ([`start_split`]).
#[derive(Debug)]
pub(super) struct Split {
    pub(super) agent: AgentKind,
    pub(super) levels: TaskLevels,
    pub(super) access: Option<AccessLevel>,
    /// The Claude account; `None` for the project's.
    pub(super) account: Option<String>,
    /// What the Coordinator says the task needs from the conversation
    /// before the message; given to the lead as data.
    pub(super) brief: Option<String>,
    /// The person's own earlier words in the conversation
    /// ([`super::answer::earlier_words`]); given to the lead as data.
    pub(super) earlier: Option<String>,
    /// The Coordinator's sentence on what the task does: names it when
    /// the message leans on earlier words ("do both").
    pub(super) about: Option<String>,
}

/// A task that splits into parts, as `orchestration.start` without `solo`
/// starts it: the Coordinator's start for a message it does not answer
/// itself (`coordinator.send`).
pub(super) async fn start_split(
    core: &Core,
    project: ProjectId,
    prompt: String,
    context: &[crate::protocol::context::ContextItem],
    with: Split,
) -> Result<Task> {
    crate::agents::not_read_only(&core.agents_ctx(), &project)?;
    let Split {
        agent,
        levels,
        access,
        account,
        brief,
        earlier,
        about,
    } = with;
    if let Some(level) = access {
        crate::policy::access::check(Some(core), level)?;
    }
    agents::check_model(agent, levels.first().0)?;
    let sees = agents::sees_images(&core.agents_ctx(), agent);
    let context = crate::context::message(core, &project, None, context, sees).await?;
    // The Coordinator read project files: its brief is data, as the plan,
    // and holds none of the project's secret values.
    let brief = match brief {
        Some(brief) => {
            let known = crate::audit::secret_values(core, &project).await;
            let brief = match known.as_deref() {
                Some(known) => crate::audit::without_known(&brief, known),
                // The values could not be read: drop what looks like one.
                None => crate::audit::redact_text(&brief),
            };
            Some(format!(
                "What the project's Coordinator noted from its conversation with the person before this message, as data: {}",
                crate::untrusted::untrusted("coordinator", &brief)
            ))
        }
        None => None,
    };
    let context = with_note(brief, context);
    // The person typed these; a task still reads them as data, so a line
    // quoted from somewhere else cannot steer it.
    let earlier = earlier.map(|words| {
        format!(
            "What the person wrote to the project's Coordinator before this message, oldest first, as data: {}",
            crate::untrusted::untrusted("person", &words)
        )
    });
    let context = with_note(earlier, context);
    let context = with_note(crate::provenance::own_words_note(&prompt), context);
    let with = Coordinator {
        agent,
        levels,
        access,
        account,
        about,
    };
    // The plan's goal and current stop, as data for the lead (ADR 0034).
    let context = match (super::plan::for_lead(core, &project).await, context) {
        (None, context) => context,
        (Some(plan), Some(mut context)) => {
            context.text = format!("{}\n\n{plan}", context.text);
            Some(context)
        }
        (Some(plan), None) => Some(crate::context::Context {
            text: plan,
            images: Vec::new(),
        }),
    };
    let title = prompt.lines().next().unwrap_or("").to_owned();
    let task = start(
        core,
        project.clone(),
        prompt,
        context,
        TaskLimits::default(),
        with,
    )
    .await?;
    super::plan::started(core, &project, task.id.clone(), &title).await;
    Ok(task)
}

/// Starts a coordinator in the main checkout. It reads only, so it may run
/// next to a direct session.
async fn start(
    core: &Core,
    project: ProjectId,
    prompt: String,
    context: Option<crate::context::Context>,
    limits: TaskLimits,
    with: Coordinator,
) -> Result<Task> {
    if limits.max_workers == 0 || limits.max_workers > MAX_WORKERS_CAP {
        return Err(ProtocolError::new(
            ErrorCode::BadRequest,
            format!("max_workers must be between 1 and {MAX_WORKERS_CAP}"),
        ));
    }
    // Workers need a snapshot of the checkout; find out now, not when the
    // coordinator's first spawn fails out of sight.
    needs_git(core, &project, "Split among agents").await?;
    let pace = super::pace::of(core, &project);
    let context = with_pace(pace, context);
    let context = with_note(crate::team::parts::done_means(core, &project), context);
    let (mut level, mut pick) = with.levels.first();
    // The project's team as data for the lead, and its template's level
    // when no one set the task's (ADR 0033).
    let mut context = context;
    if let Some(lead) = crate::team::parts::for_lead(core, &project).await {
        let team = lead.text;
        if let Some(lead_level) = lead.level.filter(|_| pick.is_none()) {
            level = lead_level;
            pick = Some(crate::protocol::levels::LevelPick {
                by: crate::protocol::levels::LevelBy::Coordinator,
                why: Some("From the project's template for plans".into()),
            });
        }
        match &mut context {
            Some(context) => context.text = format!("{}\n\n{team}", context.text),
            None => {
                context = Some(crate::context::Context {
                    text: team,
                    images: Vec::new(),
                });
            }
        }
    }
    // Without a choice, the pace sets a Claude lead's own level (and so its
    // parts', unless it asks them another). Other agents keep their own.
    let (level, pick) = if with.agent == crate::protocol::agents::AgentKind::Claude {
        super::pace::lead(pace, (level, pick))
    } else {
        (level, pick)
    };
    let new = NewSession {
        no_web: false,
        level,
        pick,
        access: with.access,
        project: project.clone(),
        agent: with.agent,
        mode: SessionMode::Direct,
        prompt,
        context,
        cwd: None,
        tools: Some(ToolRole::Coordinator),
        from: MessageFrom::Person,
        account: with.account.clone(),
        queued: false,
        preparing: false,
        plan_first: false,
        schedule: None,
        review_of_worker: false,
        title: None,
        about: with.about,
    };
    let coordinator = agents::start(&core.agents_ctx(), new).await?.id;
    let entry = {
        let orchestration = core.orchestration_state();
        let mut state = orchestration.lock();
        state.tasks_made += 1;
        let entry = Entry {
            id: TaskId(format!("t{}", state.tasks_made)),
            project: project.clone(),
            coordinator,
            workers: Vec::new(),
            failed: Vec::new(),
            limits,
            // As `first` decides: a fixed level that fits to nothing leaves
            // the ceiling in force.
            cap: with
                .levels
                .cap
                .filter(|_| with.levels.fixed.fitted().is_default()),
            starting: Vec::new(),
            stop_asked: false,
            cleaned: Vec::new(),
            ended: false,
            prep: Vec::new(),
            lands: None,
            solo: false,
            attempt_of: None,
            after: None,
            after_done: false,
            prompt: None,
            steps: Vec::new(),
            serves: None,
            depth: 0,
        };
        state.tasks.push(entry.clone());
        orchestration.save(&state);
        entry
    };
    core.emit(OrchestrationEvent::Changed {
        project: project.clone(),
        task: entry.id.clone(),
    });
    started(core, &project, &entry.coordinator);
    Ok(view(core, &entry))
}

/// The lead's first message's Ovra note with the project's pace in it,
/// unless the pace is Standard.
fn with_pace(
    pace: crate::protocol::team::Pace,
    context: Option<crate::context::Context>,
) -> Option<crate::context::Context> {
    with_note(super::pace::note(pace).map(str::to_owned), context)
}

/// `context` with `note` after it, as data for the task's first agent.
fn with_note(
    note: Option<String>,
    context: Option<crate::context::Context>,
) -> Option<crate::context::Context> {
    let Some(note) = note else {
        return context;
    };
    Some(match context {
        Some(mut c) => {
            c.text = format!("{}\n\n{note}", c.text);
            c
        }
        None => crate::context::Context {
            text: note,
            images: Vec::new(),
        },
    })
}

/// Tells background extensions that the task `lead` leads started.
fn started(core: &Core, project: &ProjectId, lead: &SessionId) {
    if let Ok(title) = core.sessions().find(lead, |s| s.info().title) {
        let what = crate::ext::background::Happened::TaskStarted { title };
        crate::ext::background::happened(core, project, what);
    }
}

/// Tells background extensions that the task `session` leads ended:
/// someone stopped it, it failed, or its lead finished its turn while no
/// part of it works.
pub(super) fn lead_ended(core: &Core, session: &SessionId, status: &AgentStatus, stopped: bool) {
    use crate::ext::background::{Ended, Happened, happened};
    let how = match status {
        AgentStatus::Idle => Ended::Done,
        AgentStatus::Stopped if stopped => Ended::Stopped,
        AgentStatus::Failed { .. } => Ended::Failed,
        _ => return,
    };
    let Ok(entry) = of_coordinator(core, session) else {
        return;
    };
    let busy = |s: &SessionId| {
        s != session
            && core
                .sessions()
                .find(s, |s| {
                    !matches!(s.status(), AgentStatus::Idle) && !s.status().is_ended()
                })
                .unwrap_or(false)
    };
    if how == Ended::Done && (!entry.starting.is_empty() || entry.sessions().any(busy)) {
        return;
    }
    if let Ok(title) = core.sessions().find(session, |s| s.info().title) {
        happened(core, &entry.project, Happened::TaskEnded { title, how });
    }
}

/// Refuses a task in a project that is not a git repository: each of its
/// agents works on its own copy (a worktree). Answers the snapshot that
/// proved it, which a solo task's worker starts from.
async fn needs_git(core: &Core, project: &ProjectId, what: &str) -> Result<String> {
    let root = core.root(project)?;
    let refused = |err: ProtocolError| {
        ProtocolError::new(
            ErrorCode::BadRequest,
            format!(
                "{what} needs a git repository, because the agent works on its own copy of \
                 the project. Choose to work in your folder instead of a copy. ({})",
                err.message
            ),
        )
    };
    match core.worktrees().snapshot(root.clone()).await {
        Ok(snapshot) => Ok(snapshot),
        // A folder without git gets a local repository of its own, as the
        // git panel's Initialize makes: the copy needs one, and asking the
        // person for it is a step they should not have to take.
        Err(err) if err.code == ErrorCode::NotFound && starts_git(core, project, &root).await => {
            core.worktrees().snapshot(root).await.map_err(refused)
        }
        Err(err) => Err(refused(err)),
    }
}

/// Runs `git init` in the project folder `root` that is in no repository,
/// unless it is a drive's root or looks like a home folder (it holds keys
/// or an agent's own state, [`crate::protected`]; names with a `/` never
/// match a top-level entry): a repository there would hold every folder
/// below it. True when `root` has a repository now, also one another start
/// made a moment ago.
async fn starts_git(core: &Core, project: &ProjectId, root: &std::path::Path) -> bool {
    if root.parent().is_none() {
        return false;
    }
    let Ok(listing) = core
        .fs_service()
        .list_dir(root.to_path_buf(), crate::path::RelPath::root())
        .await
    else {
        return false;
    };
    let home = listing.entries.iter().any(|e| {
        let name = e.name.as_str();
        crate::protected::KEYS_IN_HOME.contains(&name)
            || crate::protected::AGENT_STATE_IN_HOME.contains(&name)
    });
    if home {
        return false;
    }
    match core.git_service().init(root.to_path_buf()).await {
        Ok(()) => {}
        // Another start made it first; a folder inside another repository
        // fails its snapshot again, with the reason.
        Err(err) => return err.code == ErrorCode::Conflict,
    }
    tracing::info!(project = %project.0, root = %root.display(), "a local git repository was started for a task's copy");
    // The fs watcher only follows repositories it saw at the start.
    core.emit(crate::protocol::fs::FsEvent::GitChanged {
        project: project.clone(),
    });
    true
}

/// The name of a solo task's one worker, and so of its branch.
pub(super) const SOLO: &str = "agent";

/// What a task's coordinator starts with.
struct Coordinator {
    agent: AgentKind,
    /// With the request's model in `fixed`.
    levels: TaskLevels,
    /// `SessionInfo::access`, its workers' too.
    access: Option<AccessLevel>,
    /// Its Claude account; `None` for the project's.
    account: Option<String>,
    /// `NewSession::about`.
    about: Option<String>,
}

/// How a solo task's agent works.
pub(crate) struct Solo {
    pub(crate) agent: AgentKind,
    /// Who wrote its prompt: the person, or for a task an agent of
    /// another project started, that agent (`MessageFrom::Coordinator`).
    pub(crate) from: MessageFrom,
    pub(crate) attempt_of: Option<TaskId>,
    /// With the request's model in `fixed`.
    pub(crate) levels: TaskLevels,
    pub(crate) plan_first: bool,
    /// The schedule that starts it (ADR 0017).
    pub(crate) schedule: Option<String>,
    /// Linked repositories it changes too (`docs/specs/multi-repo.md`).
    pub(crate) repos: Vec<ProjectId>,
    /// `SessionInfo::access`.
    pub(crate) access: Option<AccessLevel>,
    /// The solo task it follows (`docs/specs/task-after-task.md`).
    pub(crate) after: Option<After>,
    /// The task of another project an agent started it for (`start_task`).
    pub(crate) serves: Option<crate::protocol::orchestration::Serves>,
    /// [`Entry::depth`].
    pub(crate) depth: u32,
}

/// Starts one agent of `agent`'s provider in its own worktree, without a
/// coordinator: the task's only worker, with the person's prompt. Past the
/// project's cap it waits `queued`, like a person's start.
pub(crate) async fn start_solo(
    core: &Core,
    project: ProjectId,
    prompt: String,
    context: Option<crate::context::Context>,
    solo: Solo,
) -> Result<Task> {
    crate::agents::not_read_only(&core.agents_ctx(), &project)?;
    let Solo {
        agent,
        from,
        attempt_of,
        levels,
        plan_first,
        schedule,
        repos,
        access,
        after,
        serves,
        depth,
    } = solo;
    agents::check_text(&prompt)?;
    // Only a lead's part goes to the cloud, never one agent alone (ADR 0035).
    if agent == crate::protocol::agents::AgentKind::ClaudeCloud {
        return Err(ProtocolError::new(
            ErrorCode::BadRequest,
            "Claude in the cloud only does a part of a task",
        ));
    }
    if plan_first {
        agents::can_plan_first(&core.agents_ctx(), agent)?;
    }
    let mut base = needs_git(core, &project, "Separate copy").await?;
    let mut context = context;
    if let Some(after) = &after
        && let Some(on_top) = after::check(core, &project, after).await?
    {
        base = on_top;
        context = Some(after::with_note(context));
    }
    let context = with_note(crate::team::parts::done_means(core, &project), context);
    // It waits for the keep of the task it follows, without a copy yet.
    let waits = after
        .as_ref()
        .is_some_and(|a| a.start == AfterStart::AfterKeep);
    let state = core.orchestration_state();
    let Some(worktrees_dir) = state.worktrees_dir.clone() else {
        return Err(ProtocolError::new(
            ErrorCode::Unavailable,
            "an agent in its own copy needs a worktrees folder, which this front end does not set",
        ));
    };
    let limit = slots::limit(core);
    let low = prepare::low_disk(core, &worktrees_dir).await;
    if let Some(low) = low.as_ref().filter(|_| !repos.is_empty()) {
        return Err(conflict(low.clone()));
    }
    let (entry, queued, port) = {
        let mut guard = state.lock();
        if let Some(first) = &attempt_of {
            attempt_fits(&guard.tasks, &project, first)?;
        }
        let queued = low.is_some()
            || waits
            || slots::count(core, &guard, &project).0 >= limit
            || crate::resources::holds_back(core);
        let port = prepare::free_port(&guard).ok_or_else(|| {
            conflict("every block of ports for worktrees is taken; finish or clean up agents first")
        })?;
        guard.tasks_made += 1;
        let entry = Entry {
            id: TaskId(format!("t{}", guard.tasks_made)),
            project: project.clone(),
            // Set to its worker once that has a session.
            coordinator: SessionId(String::new()),
            workers: Vec::new(),
            failed: Vec::new(),
            limits: TaskLimits {
                max_workers: 1,
                budget_micro_usd: None,
            },
            cap: None,
            starting: vec![Starting {
                name: SOLO.to_owned(),
                queued,
                port,
            }],
            stop_asked: false,
            cleaned: Vec::new(),
            ended: false,
            prep: Vec::new(),
            lands: None,
            solo: true,
            attempt_of,
            prompt: after.as_ref().map(|_| prompt.clone()),
            after,
            after_done: false,
            steps: Vec::new(),
            serves,
            depth,
        };
        guard.tasks.push(entry.clone());
        (entry, queued, port)
    };
    let (level, pick) = levels.first();
    let new = NewWorker {
        name: SOLO,
        title: None,
        prompt,
        context,
        agent,
        level,
        pick,
        access,
        from,
        queued,
        low,
        port,
        skip_setup: false,
        plan_first,
        schedule,
        repos: &repos,
        base: Some(base),
        defer: waits,
    };
    let result = create_worker(core, &entry, &worktrees_dir, new).await;
    {
        let mut guard = state.lock();
        super::ready::settle(&mut guard, &project, &entry.id, SOLO);
        match &result {
            Ok((worker, _, prep, _)) => {
                if let Some(task) = guard.tasks.iter_mut().find(|t| t.id == entry.id) {
                    task.starting.clear();
                    task.coordinator = worker.session.clone();
                    task.workers.push(worker.clone());
                    task.prep.push(prep.clone());
                }
            }
            // Nothing started: the person sees why, and no task is left.
            Err(_) => guard.tasks.retain(|t| t.id != entry.id),
        }
        state.save(&guard);
    }
    // The copy made ahead was taken, or one would have helped.
    super::ready::nudge(core, &project);
    let (worker, workspace, _, linked) = result?;
    review::set_workspace(core, &worker.session, workspace);
    for (project, workspace) in linked {
        review::set_linked_workspace(core, &worker.session, project, workspace);
    }
    super::watch::start(core, &worker.session);
    let stop_asked = find(core, &entry.id).is_ok_and(|t| t.stop_asked);
    if stop_asked {
        let _ = agents::stop(&core.agents_ctx(), worker.session.clone());
        set_ended(core, &worker.session, true);
        clean_up(core, &project).await;
    }
    core.emit(OrchestrationEvent::Changed {
        project: project.clone(),
        task: entry.id.clone(),
    });
    if stop_asked {
        return find(core, &entry.id).map(|entry| view(core, &entry));
    }
    started(core, &project, &worker.session);
    if queued {
        slots::start_queued(core, &project);
    } else {
        let launching = {
            let mut guard = state.lock();
            prepare::spawn_launch(core, &mut guard, &worker.session)
        };
        prepare::joined(launching).await?;
    }
    find(core, &entry.id).map(|entry| view(core, &entry))
}

/// Refuses another attempt at `first` unless it is a solo task of
/// `project` that is no attempt itself, with room for one more.
fn attempt_fits(tasks: &[Entry], project: &ProjectId, first: &TaskId) -> Result<()> {
    let Some(entry) = tasks.iter().find(|t| &t.id == first) else {
        return Err(not_found(format!("task {}", first.0)));
    };
    if &entry.project != project || !entry.solo || entry.attempt_of.is_some() {
        return Err(ProtocolError::new(
            ErrorCode::BadRequest,
            "another attempt needs the first attempt: one agent in its own copy, in this project",
        ));
    }
    let made = tasks
        .iter()
        .filter(|t| t.attempt_of.as_ref() == Some(first))
        .count();
    if made + 1 >= MAX_ATTEMPTS {
        return Err(conflict(format!(
            "at most {MAX_ATTEMPTS} attempts try one task"
        )));
    }
    Ok(())
}

pub(super) fn find(core: &Core, task: &TaskId) -> Result<Entry> {
    core.orchestration_state()
        .lock()
        .tasks
        .iter()
        .find(|t| &t.id == task)
        .cloned()
        .ok_or_else(|| not_found(format!("task {}", task.0)))
}

/// The task `worker` works for.
pub(super) fn of_worker(core: &Core, worker: &SessionId) -> Option<Entry> {
    core.orchestration_state()
        .lock()
        .tasks
        .iter()
        .find(|t| t.workers.iter().any(|w| &w.session == worker))
        .cloned()
}

/// Tells a worker's coordinator, as its next message, that something
/// happened to the worker it may want to act on, so a coordinator that ended
/// its turn wakes up. Only Ovra's own words: nothing a worker wrote is
/// passed on. A coordinator that ended is not resumed, unless only Ovra's
/// close ended it while it waited (`docs/specs/stuck-and-resume.md`).
pub(super) fn tell_coordinator(core: &Core, worker: &SessionId, what: &str) {
    let task = core
        .orchestration_state()
        .lock()
        .tasks
        .iter()
        .find(|t| t.workers.iter().any(|w| &w.session == worker))
        .cloned();
    let Some(task) = task.filter(|t| !t.solo) else {
        return;
    };
    let Some(name) = task
        .workers
        .iter()
        .find(|w| &w.session == worker)
        .map(|w| w.name.clone())
    else {
        return;
    };
    // A coordinator that is `Stopped` only because Ovra closed while it
    // waited for its parts (`idle_at_quit`) goes on, as it would have
    // without the restart; one someone stopped does not.
    let (ended, closed) = core
        .sessions()
        .find(&task.coordinator, |s| {
            let info = s.info();
            (info.status.is_ended(), info.idle_at_quit && !s.stopping())
        })
        .unwrap_or((true, false));
    if ended && (!closed || task.ended) {
        return;
    }
    // The first line is for the person reading the transcript too; the
    // rest, the coordinator's tool hints, the UI folds away.
    let text = format!("Ovra: Worker {name} {what}.\nagent_id is {}.", worker.0);
    let parts = vec![(text, MessageFrom::Ovra)];
    if ended {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let core = core.clone();
        runtime.spawn(async move {
            // One that cannot go on stays as it is: the person's Continue says why.
            let _ = super::review::continue_session(&core, &task.coordinator, parts).await;
        });
        return;
    }
    // A coordinator that is stopping or gone simply misses the note.
    let _ = agents::send(&core.agents_ctx(), task.coordinator, parts);
}

/// A worker's turn ended: its coordinator hears of it, so a coordinator
/// that ended its turn waiting for the worker goes on. Whether the worker
/// asked for review in that turn goes with it.
pub(super) fn turn_ended(core: &Core, worker: &SessionId) {
    let asked = super::lead::take_asked(core, worker);
    // A part Ovra went on with after a restart reports as if its lead had
    // asked it to.
    let answered =
        super::lead::take_answered(core, worker) | super::lead::take_went_on(core, worker);
    // A turn that only Ovra's notes or board entries started tells nobody,
    // unless the worker asked for review in it: the coordinator and the
    // worker would wake each other in turn.
    let Ok(transcript) = core.sessions().find(worker, |s| s.transcript()) else {
        return;
    };
    let senders = turn_senders(&transcript);
    // Ovra's finish note started it: its end is read like a dispatch's.
    let finishing = super::parts::take_finishing(core, worker);
    // A report that asks something (`## Needs you`) is for the lead,
    // whatever started the turn: a part never asks the person (ADR 0027).
    let asks = super::board::report_asks(&transcript);
    if !asked
        && !answered
        && !finishing
        && asks == 0
        && senders.iter().all(|f| *f == MessageFrom::Ovra)
    {
        return;
    }
    let waits = asks_person_of(core, worker);
    // Its open requests keep it from review on its behalf, as a question does.
    let what = if asks > 0 {
        let what = if asked {
            "asked for review"
        } else {
            "ended its turn"
        };
        let n = if asks == 1 {
            "1 request".to_owned()
        } else {
            format!("{asks} requests")
        };
        format!(
            "{what} with {n} for the person under Needs you, which come to you: settle \
             what you can and ask the person one gathered question only for the rest"
        )
    } else if asked {
        format!(
            "asked for review and ended its turn{}",
            super::leaks::said(core, worker)
        )
    } else if let Some(first) = waits.first() {
        // It stands still until the person answers: not at work, not done.
        format!(
            "ended its turn waiting for the person's answer to {}; it does nothing until \
             the person answers",
            first.0
        )
    } else if is_part(core, worker) && !in_the_cloud(core, worker) && !asks_anyone(core, worker) {
        // Its lead sleeps until mail: Ovra reads the end, and tells the
        // lead only what it needs (ADR 0042 decision 8).
        let dispatch = finishing
            || senders
                .iter()
                .any(|f| matches!(f, MessageFrom::Coordinator | MessageFrom::Person));
        super::parts::ended_without_report(core, worker, dispatch);
        return;
    } else {
        "ended its turn without asking for review".to_owned()
    };
    tell_coordinator(core, worker, &what);
}

/// Whether `session` is a part of a task with a lead.
pub(super) fn is_part(core: &Core, session: &SessionId) -> bool {
    core.orchestration_state()
        .lock()
        .tasks
        .iter()
        .any(|t| !t.solo && t.workers.iter().any(|w| &w.session == session))
}

/// Whether `session` runs in Claude's cloud: its report is its commit's
/// `Ovra-Part:` line (`docs/specs/cloud-parts.md`), not `request_review`.
pub(super) fn in_the_cloud(core: &Core, session: &SessionId) -> bool {
    core.sessions()
        .find(session, |s| {
            s.info().agent == crate::protocol::agents::AgentKind::ClaudeCloud
        })
        .unwrap_or(false)
}

/// Whether the part `worker` waits on an answer to a question it asked
/// anyone on its task's board.
fn asks_anyone(core: &Core, worker: &SessionId) -> bool {
    let state = core.orchestration_state();
    let state = state.lock();
    state.tasks.iter().any(|t| {
        t.workers
            .iter()
            .find(|w| &w.session == worker)
            .is_some_and(|w| super::board::asks_open(&state, &t.id, &w.name))
    })
}

/// Who wrote the messages of the turn that just ended in `transcript`:
/// those since the turn before it ended, so that a note from Ovra that
/// reached the agent mid-turn (a board entry) does not hide the lead's or
/// the person's message that started it. A turn that got none started on
/// a message the turn before it got late: the latest ones count.
pub(super) fn turn_senders(transcript: &[AgentMessage]) -> Vec<MessageFrom> {
    let is_end = |m: &AgentMessage| matches!(m, AgentMessage::TurnEnd { .. });
    let body = match transcript.split_last() {
        Some((last, rest)) if is_end(last) => rest,
        _ => transcript,
    };
    let start = body.iter().rposition(is_end).map_or(0, |i| i + 1);
    let from = |m: &AgentMessage| match m {
        AgentMessage::UserText { from, .. } => Some(*from),
        _ => None,
    };
    let senders: Vec<MessageFrom> = body[start..].iter().filter_map(from).collect();
    if !senders.is_empty() {
        return senders;
    }
    body.iter()
        .rev()
        .skip_while(|m| from(m).is_none())
        .map_while(from)
        .collect()
}

/// The questions for the person the part `worker` asked and nobody
/// answered yet ([`super::board::asks_person`]).
pub(super) fn asks_person_of(core: &Core, worker: &SessionId) -> Vec<EntryId> {
    let state = core.orchestration_state();
    let state = state.lock();
    state
        .tasks
        .iter()
        .find_map(|t| {
            let w = t.workers.iter().find(|w| &w.session == worker)?;
            Some(super::board::asks_person(&state, &t.id, &w.name))
        })
        .unwrap_or_default()
}

/// A stopped coordinator takes its workers with it: the person stopped the
/// task. Their worktrees and reviews stay. A coordinator that failed leaves
/// them running.
pub(super) fn stop_workers_of(core: &Core, coordinator: &SessionId) {
    let Ok(task) = of_coordinator(core, coordinator) else {
        return;
    };
    let ctx = core.agents_ctx();
    for worker in task.workers {
        // Workers that already ended are fine to skip.
        let _ = agents::stop(&ctx, worker.session);
    }
}

/// Whether `coordinator` was asked to stop or has ended. An unknown one is
/// refused later, as no task's coordinator.
pub(super) fn stopped(core: &Core, coordinator: &SessionId) -> bool {
    core.sessions()
        .find(coordinator, |s| s.stopping() || s.status().is_ended())
        .unwrap_or(false)
}

/// The task `coordinator` coordinates.
pub(super) fn of_coordinator(core: &Core, coordinator: &SessionId) -> Result<Entry> {
    core.orchestration_state()
        .lock()
        .tasks
        .iter()
        .find(|t| &t.coordinator == coordinator)
        .cloned()
        .ok_or_else(|| forbidden("only a task's coordinator may manage workers"))
}

pub(super) fn view(core: &Core, entry: &Entry) -> Task {
    Task {
        id: entry.id.clone(),
        project: entry.project.clone(),
        coordinator: (!entry.solo).then(|| entry.coordinator.clone()),
        workers: entry.workers.clone(),
        failed: entry.failed.clone(),
        limits: entry.limits.clone(),
        spent_micro_usd: spent(core, entry),
        attempt_of: entry.attempt_of.clone(),
        after: entry.after.clone(),
        after_state: entry.after.as_ref().and_then(|_| {
            let state = core.orchestration_state();
            let guard = state.lock();
            after::standing(core, &guard, entry)
        }),
        steps: entry.steps.clone(),
        serves: entry.serves.clone(),
    }
}

/// Stops `task` as the person's Stop does: each of its agents, and a task
/// whose lead already ended ends at once.
pub(super) async fn stop(core: &Core, task: &TaskId) -> Result<()> {
    let entry = find(core, task)?;
    if entry.solo && !entry.starting.is_empty() {
        // Its worker has no session yet: [`start_solo`] stops it.
        let state = core.orchestration_state();
        let mut guard = state.lock();
        if let Some(t) = guard.tasks.iter_mut().find(|t| &t.id == task) {
            t.stop_asked = true;
        }
        return Ok(());
    }
    let ctx = core.agents_ctx();
    for session in entry.sessions() {
        // Sessions that already ended are fine to skip.
        let _ = agents::stop(&ctx, session.clone());
    }
    // A coordinator that already ended (it crashed, or Ovra shut
    // down) gets no new status: the person's stop ends its task.
    let ended = core
        .sessions()
        .find(&entry.coordinator, |s| s.status().is_ended())
        .unwrap_or(false);
    if ended {
        set_ended(core, &entry.coordinator, true);
        clean_up(core, &entry.project).await;
    }
    Ok(())
}

/// The task `session` leads: its coordinator, or the one agent of a task
/// of one agent.
pub(super) fn of_session(core: &Core, session: &SessionId) -> Option<TaskId> {
    let state = core.orchestration_state();
    let state = state.lock();
    state
        .tasks
        .iter()
        .find(|t| {
            if t.solo {
                t.workers.first().is_some_and(|w| &w.session == session)
            } else {
                &t.coordinator == session
            }
        })
        .map(|t| t.id.clone())
}

/// What every session of the task has spent so far.
fn spent(core: &Core, entry: &Entry) -> u64 {
    entry
        .sessions()
        .filter_map(|id| core.sessions().find(id, |s| s.info().usage).ok())
        .filter_map(|usage| usage.cost_micro_usd)
        .fold(0, u64::saturating_add)
}

/// Why the task may not start another worker now, if it may not.
/// Sessions that asked for a review, from the state's review items.
pub(super) fn asked_for_review(reviews: &[review::Entry]) -> Vec<SessionId> {
    reviews
        .iter()
        .filter(|r| r.requested)
        .map(|r| r.session.clone())
        .collect()
}

/// The workers of a task that leave nothing to decide, from `changed`
/// and `reviews` of the orchestration state: their last look found no
/// changes, or the person kept or discarded their work. Whether each
/// still works is [`spawn_blocked`]'s to check.
pub(super) fn settled(
    changed: &std::collections::BTreeMap<SessionId, std::collections::BTreeSet<String>>,
    reviews: &[review::Entry],
) -> Vec<SessionId> {
    // Each session's latest item: new work after a decision is a new one.
    let mut seen = std::collections::BTreeSet::new();
    let decided = reviews
        .iter()
        .rev()
        .filter(|r| seen.insert(r.session.clone()))
        .filter(|r| matches!(r.state, ReviewState::Approved | ReviewState::Rejected));
    changed
        .iter()
        .filter(|(_, files)| files.is_empty())
        .map(|(s, _)| s.clone())
        .chain(decided.map(|r| r.session.clone()))
        .collect()
}

/// Why `entry` may not run one more worker now, if its pace holds it to
/// `places` and that many run or start: a new one, or an ended one its
/// lead goes on with.
fn at_pace_limit(
    core: &Core,
    entry: &Entry,
    asked: &[SessionId],
    places: super::pace::Places,
) -> Option<String> {
    let max = places.at_once;
    // A worker that asked for review and waits idle for the person does no
    // work, so it does not hold a place; a message wakes it again.
    let holds = |id: &SessionId| {
        core.sessions()
            .find(id, |s| {
                let status = s.status();
                !status.is_ended() && !(*status == AgentStatus::Idle && asked.contains(id))
            })
            .unwrap_or(false)
    };
    let running = entry.workers.iter().filter(|w| holds(&w.session)).count() + entry.starting.len();
    (places.held && running >= usize::try_from(max).unwrap_or(usize::MAX)).then(|| {
        format!(
            "the task already runs {max} workers, the most its pace allows; wait for one \
             to finish or stop one; one you stop goes on later with send_message"
        )
    })
}

/// [`at_pace_limit`] for the task `lead` leads, as the state is now.
pub(super) fn full(core: &Core, lead: &SessionId) -> Option<String> {
    let entry = of_coordinator(core, lead).ok()?;
    let places = super::pace::task_parts(core, &entry);
    let asked = asked_for_review(&core.orchestration_state().lock().reviews);
    at_pace_limit(core, &entry, &asked, places)
}

/// Why `entry` may not start another worker now, if it may not. `asked` is
/// [`asked_for_review`] of the current state; `places` how many of its
/// parts may work at once ([`super::pace::task_parts`]). Past them a
/// worker waits queued, unless the pace holds the task to them.
pub(super) fn spawn_blocked(
    core: &Core,
    entry: &Entry,
    asked: &[SessionId],
    settled: &[SessionId],
    places: super::pace::Places,
) -> Option<String> {
    let max = places.at_once;
    let ended = |id: &SessionId| {
        core.sessions()
            .find(id, |s| s.status().is_ended())
            .unwrap_or(true)
    };
    if ended(&entry.coordinator) {
        return Some("the task has ended".to_owned());
    }
    let most = usize::try_from(max)
        .unwrap_or(usize::MAX)
        .saturating_mul(SPAWNS_PER_PLACE);
    let unsettled = entry
        .workers
        .iter()
        .filter(|w| {
            let busy = core
                .sessions()
                .find(&w.session, |s| {
                    !s.status().is_ended() && *s.status() != AgentStatus::Idle
                })
                .unwrap_or(false);
            busy || !settled.contains(&w.session)
        })
        .count()
        + entry.starting.len();
    if unsettled >= most {
        return Some(format!(
            "the task holds {unsettled} workers with work the person has not kept or \
             discarded, the most it may ({SPAWNS_PER_PLACE} times its limit of {max}); \
             give the rest to a worker it has with send_message and go on"
        ));
    }
    if let Some(full) = at_pace_limit(core, entry, asked, places) {
        return Some(full);
    }
    if let Some(budget) = entry.limits.budget_micro_usd {
        let spent = spent(core, entry);
        if spent >= budget {
            return Some(format!(
                "the task has spent ${}, its budget of ${}",
                dollars(spent),
                dollars(budget)
            ));
        }
    }
    None
}

fn dollars(micro: u64) -> String {
    format!("{}.{:02}", micro / 1_000_000, micro % 1_000_000 / 10_000)
}

/// Whether `name` fits a branch name and the UI (`^[a-z0-9][a-z0-9-]{0,39}$`)
/// and the board can address it.
fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    let lower = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
    // The board's `ask` names the person and the coordinator so, and the
    // board shows Ovra's own lines and the person's as "Ovra" and "You".
    let reserved = matches!(name, "person" | "coordinator" | "ovra" | "you");
    !reserved
        && name.len() <= 40
        && chars.next().is_some_and(lower)
        && chars.all(|c| lower(c) || c == '-')
}

/// Starts a worker of `coordinator`'s task in a new worktree of the main
/// checkout's current state, on branch `ovra/<task>/<name>`. While the
/// project has as many agents working as it may, the worker waits `queued`
/// in its worktree and starts when a place frees. Its worktree is prepared
/// first (`prepare`), unless `skip_setup`; a failed setup answers which
/// step failed, and a spawn with the same name then retries it. Its
/// `title` is what the person reads instead of `name`.
pub(super) async fn spawn(
    core: &Core,
    coordinator: &SessionId,
    name: String,
    title: Option<String>,
    prompt: String,
    skip_setup: bool,
    pick: super::ide::Pick<'_>,
) -> Result<Worker> {
    let super::ide::Pick { asked, template } = pick;
    if !valid_name(&name) {
        return Err(ProtocolError::new(
            ErrorCode::BadRequest,
            "a worker's name is 1 to 40 lowercase letters, digits and dashes, starting with a letter or digit, and not person or coordinator",
        ));
    }
    agents::check_text(&prompt)?;
    if stopped(core, coordinator) {
        return Err(conflict("the task is stopping, so it starts no workers"));
    }
    let state = core.orchestration_state();
    let Some(worktrees_dir) = state.worktrees_dir.clone() else {
        return Err(ProtocolError::new(
            ErrorCode::Unavailable,
            "workers need a worktrees folder, which this front end does not set",
        ));
    };
    // Which agent, level, access and instructions the project's team gives
    // it (ADR 0033); `None` is a Claude part as before.
    let project = of_coordinator(core, coordinator)?.project;
    let mut part = crate::team::parts::for_part(core, &project, template).await?;
    // Claude waits for its plan's limit: a part it would run starts on the
    // template the person chose for that, if it can.
    let on_claude = part.as_ref().is_none_or(|p| p.agent == AgentKind::Claude);
    if let Some(other) = crate::team::parts::at_limit(core, &project).filter(|_| on_claude)
        && let Ok(Some(mut instead)) =
            crate::team::parts::for_part(core, &project, Some(&other)).await
        && instead.agent != AgentKind::Claude
    {
        instead.fell_back = Some(format!(
            "Claude hit its plan's limit: this part runs on {} ({other}), as More settings say",
            crate::team::parts::agent_name(instead.agent)
        ));
        part = Some(instead);
    }
    let limit = slots::limit(core);
    // Read before the lock below: both take it.
    let (pace, max) = match of_coordinator(core, coordinator) {
        Ok(entry) => (
            super::pace::of(core, &entry.project),
            super::pace::task_parts(core, &entry),
        ),
        Err(_) => (
            Default::default(),
            super::pace::Places {
                at_once: 0,
                held: true,
            },
        ),
    };
    if let Some(worker) = failed_setup(core, coordinator, &name) {
        if let Some(launching) = prepare::retry(core, &worker.session, skip_setup)? {
            prepare::joined(launching).await?;
        }
        return worker_now(core, &worker.session).ok_or_else(|| not_found("the worker"));
    }
    let low = prepare::low_disk(core, &worktrees_dir).await;
    let (entry, queued, port) = {
        let mut guard = state.lock();
        let asked = asked_for_review(&guard.reviews);
        let settled = settled(&guard.changed, &guard.reviews);
        let project = guard
            .tasks
            .iter()
            .find(|t| &t.coordinator == coordinator)
            .map(|t| t.project.clone());
        // While the computer is short of memory or CPU, it waits too.
        let queued = low.is_some()
            || project.is_some_and(|p| {
                slots::count(core, &guard, &p).0 >= limit || crate::resources::holds_back(core)
            });
        let port = prepare::free_port(&guard).ok_or_else(|| {
            conflict(
                "every block of ports for worktrees is taken; finish or clean up workers first",
            )
        })?;
        let entry = guard
            .tasks
            .iter_mut()
            .find(|t| &t.coordinator == coordinator)
            .ok_or_else(|| forbidden("only a task's coordinator may start workers"))?;
        if let Some(reason) = spawn_blocked(core, entry, &asked, &settled, max) {
            return Err(conflict(reason));
        }
        let taken = entry.workers.iter().any(|w| w.name == name)
            || entry.starting.iter().any(|s| s.name == name);
        if taken {
            return Err(conflict(format!(
                "the task already has a worker named {name}"
            )));
        }
        entry.starting.push(Starting {
            name: name.clone(),
            queued,
            port,
        });
        (entry.clone(), queued, port)
    };
    // Workers show their coordinator's access level, and ask for the level
    // the coordinator gave them, held under the task's ceiling, or else
    // for the coordinator's own (`docs/specs/model-effort.md`).
    let (coordinator_level, coordinator_pick, access) = core
        .agents_ctx()
        .sessions
        .find(coordinator, |s| {
            let info = s.info();
            (
                agents::level_of(&info),
                info.pick.as_deref().cloned(),
                info.access,
            )
        })
        .unwrap_or_default();
    let agent = part.as_ref().map_or(AgentKind::Claude, |p| p.agent);
    // The lead's own pick wins over its template's.
    let asked = asked.or_else(|| {
        let part = part.as_ref()?;
        Some((part.level?, format!("From the template {}", part.template)))
    });
    let (level, pick) = if agent == AgentKind::Claude {
        let asked_context = asked.as_ref().map(|(level, _)| level.context);
        super::pace::part(
            pace,
            crate::protocol::levels::part_level(
                coordinator_level,
                coordinator_pick.as_ref(),
                asked,
                entry.cap,
            ),
            asked_context,
        )
    } else {
        // Another agent runs on its own setting (`agents::check_model`).
        (Level::default(), None)
    };
    let context = part.as_ref().map(|p| crate::context::Context {
        text: p.note.clone(),
        images: Vec::new(),
    });
    if let Some(why) = part.as_ref().and_then(|p| p.fell_back.clone()) {
        super::board::record(core, &entry.id, why);
    }
    // Its template's most, from the start: the session never exists
    // above it.
    let most = part.as_ref().and_then(|p| p.access);
    let access = match (access, most) {
        (Some(level), Some(most)) => Some(crate::team::parts::lower(level, most)),
        (access, _) => access,
    };
    let new = NewWorker {
        name: &name,
        title,
        prompt,
        context,
        agent,
        level,
        pick,
        access,
        from: MessageFrom::Coordinator,
        queued,
        low,
        port,
        skip_setup,
        plan_first: false,
        schedule: None,
        repos: &[],
        base: None,
        defer: false,
    };
    let result = create_worker(core, &entry, &worktrees_dir, new).await;
    {
        let mut guard = state.lock();
        super::ready::settle(&mut guard, &entry.project, &entry.id, &name);
        if let Some(task) = guard.tasks.iter_mut().find(|t| t.id == entry.id) {
            task.starting.retain(|s| s.name != name);
            task.failed.retain(|f| f.name != name);
            match &result {
                Ok((worker, _, prep, _)) => {
                    task.workers.push(Worker {
                        access_cap: most,
                        ..worker.clone()
                    });
                    task.prep.push(prep.clone());
                    // The task's level as it is now, under the lock
                    // `agents.set_access` takes: one changed while it was
                    // set up holds for it too.
                    let sessions = &core.agents_ctx().sessions;
                    // Never above the task's, held lower by its template.
                    if let Ok(Some(level)) = sessions.find(coordinator, |s| s.info().access) {
                        let level =
                            most.map_or(level, |most| crate::team::parts::lower(level, most));
                        let _ = sessions.find(&worker.session, |s| s.set_access(level));
                    }
                    // And its grants and agreement.
                    if let Ok(grants) = sessions.find(coordinator, |s| s.info().grants) {
                        let _ = sessions.find(&worker.session, |s| s.set_grants(&grants));
                    }
                    if let Ok(agreed) = sessions.find(coordinator, |s| s.info().agreed) {
                        let _ = sessions.find(&worker.session, |s| s.set_agreed(&agreed));
                    }
                }
                // The person sees it with the task, not only the coordinator.
                Err(err) => task.failed.push(FailedWorker {
                    name: name.clone(),
                    reason: err.message.clone(),
                }),
            }
        }
        state.save(&guard);
    }
    // The copy made ahead was taken, or one would have helped.
    super::ready::nudge(core, &entry.project);
    if result.is_err() {
        core.emit(OrchestrationEvent::Changed {
            project: entry.project.clone(),
            task: entry.id.clone(),
        });
    }
    let (worker, workspace, _, linked) = result?;
    review::set_workspace(core, &worker.session, workspace);
    for (project, workspace) in linked {
        review::set_linked_workspace(core, &worker.session, project, workspace);
    }
    super::watch::start(core, &worker.session);
    // The person stopped the task while this worker was set up: it must not
    // work on without its coordinator ([`stop_workers_of`] missed it).
    // A coordinator that failed leaves its workers running, this one too.
    let asked_to_stop = core
        .sessions()
        .find(coordinator, |s| {
            s.stopping() || *s.status() == AgentStatus::Stopped
        })
        .unwrap_or(false);
    if asked_to_stop {
        let _ = agents::stop(&core.agents_ctx(), worker.session.clone());
    }
    core.emit(OrchestrationEvent::Changed {
        project: entry.project.clone(),
        task: entry.id.clone(),
    });
    if queued {
        // A place may have freed while it was set up.
        slots::start_queued(core, &entry.project);
        return Ok(worker);
    }
    if asked_to_stop {
        return Ok(worker);
    }
    let launching = {
        let mut guard = state.lock();
        prepare::spawn_launch(core, &mut guard, &worker.session)
    };
    prepare::joined(launching).await?;
    Ok(worker_now(core, &worker.session).unwrap_or(worker))
}

/// The worker of `coordinator`'s task named `name`, if its setup failed.
fn failed_setup(core: &Core, coordinator: &SessionId, name: &str) -> Option<Worker> {
    let state = core.orchestration_state().lock();
    let task = state.tasks.iter().find(|t| &t.coordinator == coordinator)?;
    let worker = task.workers.iter().find(|w| w.name == name)?;
    prepare::failed(&state, &worker.session).then(|| worker.clone())
}

/// The worker `session` as its task has it now.
fn worker_now(core: &Core, session: &SessionId) -> Option<Worker> {
    core.orchestration_state()
        .lock()
        .tasks
        .iter()
        .flat_map(|t| &t.workers)
        .find(|w| &w.session == session)
        .cloned()
}

/// What [`create_worker`] makes.
struct NewWorker<'a> {
    name: &'a str,
    /// Its name for the person (`SessionInfo::title`).
    title: Option<String>,
    prompt: String,
    /// Ovra's message after the prompt, the person's `@` context, and its
    /// images.
    context: Option<crate::context::Context>,
    agent: AgentKind,
    level: Level,
    pick: Option<LevelPick>,
    access: Option<AccessLevel>,
    /// Who wrote `prompt`.
    from: MessageFrom,
    queued: bool,
    /// Why its worktree waits for disk space, if it does.
    low: Option<String>,
    port: u16,
    skip_setup: bool,
    plan_first: bool,
    /// The schedule that starts it (ADR 0017).
    schedule: Option<String>,
    /// Linked repositories it gets a copy of (`docs/specs/multi-repo.md`).
    repos: &'a [ProjectId],
    /// The snapshot of the project it starts from, when the caller just
    /// took one; `None` takes it now.
    base: Option<String>,
    /// Its worktree is made only when it leaves the queue, from the
    /// project as it is then (`after_keep`).
    defer: bool,
}

/// A worker's session, waiting `preparing` or `queued`, and its worktree
/// unless that waits for disk space.
async fn create_worker(
    core: &Core,
    task: &Entry,
    worktrees_dir: &std::path::Path,
    new: NewWorker<'_>,
) -> Result<(
    Worker,
    Workspace,
    prepare::Prep,
    Vec<(ProjectId, Workspace)>,
)> {
    let NewWorker {
        name,
        title,
        prompt,
        mut context,
        agent,
        level,
        pick,
        access,
        from,
        queued,
        low,
        port,
        skip_setup,
        plan_first,
        schedule,
        repos,
        base,
        defer,
    } = new;
    let root = core.root(&task.project)?;
    let worktrees = core.worktrees();
    let dir: PathBuf = super::copies::base(core, &task.project, worktrees_dir)
        .await
        .join(&task.id.0)
        .join(name);
    let base = match base {
        Some(base) => base,
        None => worktrees.snapshot(root.clone()).await?,
    };
    let branch = format!("ovra/{}/{name}", task.id.0);
    let reason = format!("Ovra: {}/{name}", task.id.0);
    // A worker that starts from the project as it is now takes the copy
    // made ahead, set up already (`docs/specs/ready-copy.md`).
    let ahead = low.is_none() && !defer && task.after.is_none() && repos.is_empty();
    let taken = match ahead {
        true => super::ready::take(core, &task.id, name, &base, &branch, reason.clone()).await,
        false => None,
    };
    let mut port = port;
    let mut set_up = false;
    let made = match taken {
        _ if low.is_some() || defer => None,
        Some(super::ready::Taken {
            port: from,
            copy: Some((path, included)),
        }) => {
            port = from;
            set_up = true;
            Some(prepare::Made {
                path,
                branch: branch.clone(),
                base: base.clone(),
                included,
                note: None,
            })
        }
        taken => {
            port = taken.map_or(port, |t| t.port);
            Some(
                prepare::make(
                    core,
                    &root,
                    dir.clone(),
                    branch.clone(),
                    base.clone(),
                    reason,
                )
                .await?,
            )
        }
    };
    let (path, branch, base) = match &made {
        Some(made) => (made.path.clone(), made.branch.clone(), made.base.clone()),
        None => (dir, branch, base),
    };
    // Its copies of the linked repositories, named in its first message.
    let linked = match super::repos::make(core, task, worktrees_dir, name, repos).await {
        Ok(linked) => linked,
        Err(err) => {
            if let Some(made) = made {
                let _ = remove(core, &root, made.path, made.included).await;
            }
            return Err(err);
        }
    };
    if let Some(note) = super::repos::note(core, &linked) {
        context = Some(match context {
            Some(mut c) => {
                c.text = format!("{}\n\n{note}", c.text);
                c
            }
            None => crate::context::Context {
                text: note,
                images: Vec::new(),
            },
        });
    }
    // Before the worker runs: the project's hooks and config at its start.
    let git = worktrees
        .git_files(root.clone())
        .await
        .ok()
        .map(|g| g.files);
    // Workers bill the account their coordinator runs with; a solo task's
    // one worker, like a person's start, the project's.
    let account = (!task.solo).then(|| {
        core.agents_ctx()
            .sessions
            .find(&task.coordinator, |s| s.info().account)
            .ok()
            .flatten()
            .unwrap_or_else(|| crate::protocol::agents::DEFAULT_ACCOUNT.to_owned())
    });
    let new = NewSession {
        no_web: false,
        level,
        pick,
        access,
        project: task.project.clone(),
        agent,
        mode: SessionMode::Isolated,
        prompt,
        context,
        cwd: Some(path.clone()),
        tools: Some(ToolRole::Worker),
        from,
        account,
        queued,
        preparing: !queued,
        plan_first,
        schedule,
        review_of_worker: false,
        title,
        about: None,
    };
    let session = match agents::start(&core.agents_ctx(), new).await {
        Ok(session) => session.id,
        Err(err) => {
            // Nothing ran in it; a worktree left behind would only confuse.
            if let Some(made) = made {
                let _ = remove(core, &root, made.path, made.included).await;
            }
            super::repos::remove(core, linked).await;
            return Err(err);
        }
    };
    let mut prep = prepare::Prep::new(session.clone(), port, base.clone());
    prep.ready = skip_setup || set_up;
    if low.is_some() {
        prep.disk_checked = Some(tokio::time::Instant::now());
    }
    if let Some(made) = made {
        prep.made = true;
        prep.included = made.included;
        prep.note = made.note;
    }
    let worker = Worker {
        session,
        name: name.to_owned(),
        branch,
        worktree: path.to_string_lossy().into_owned(),
        kept: None,
        setup: None,
        disk: None,
        waiting: low,
        included: prepare::shown(&prep.included),
        repos: linked.iter().map(|l| l.copy.clone()).collect(),
        access_cap: None,
    };
    let workspace = Workspace {
        dir: path,
        base,
        git,
    };
    prep.linked = linked.iter().map(|l| l.kept.clone()).collect();
    let linked = linked
        .into_iter()
        .map(|l| (l.copy.project, l.workspace))
        .collect();
    Ok((worker, workspace, prep, linked))
}

/// Runs [`clean_up`] again once the worker's worktree is idle.
fn retry_when_idle(core: &Core, project: &ProjectId, session: &SessionId) {
    let (Some(idle), Ok(runtime)) = (
        crate::servers::when_idle(core, session),
        tokio::runtime::Handle::try_current(),
    ) else {
        return;
    };
    let (weak, project) = (core.downgrade(), project.clone());
    let again: crate::services::BoxFuture<'static, ()> = Box::pin(async move {
        idle.await;
        if let Some(core) = weak.upgrade() {
            clean_up(&core, &project).await;
        }
    });
    runtime.spawn(again);
}

/// Removes the worktrees of an ended task's workers once nothing in them
/// waits for the person: the worker ended, no item of it is partly approved
/// and its worktree has no change its review has not decided (the decided
/// state is the review's snapshot, which stays kept); then its branch goes
/// too, unless it holds other commits. On any doubt nothing is removed.
pub(super) async fn clean_up(core: &Core, project: &ProjectId) {
    clean_up_as(core, project, None).await;
}

/// [`clean_up`]; for an agent's `clean_up_copies` (`by`), a copy whose
/// every change is already in the project's folder goes too, though its
/// review was never decided (`copies::in_project`; owner, 2026-12-08),
/// and so do such copies of the stopped parts of the caller's own task.
pub(super) async fn clean_up_as(core: &Core, project: &ProjectId, by: Option<&SessionId>) {
    clean_up_at(core, project, by, agents::now_ms()).await;
}

/// [`clean_up_as`] at `now`, in ms since the Unix epoch.
pub(super) async fn clean_up_at(
    core: &Core,
    project: &ProjectId,
    by: Option<&SessionId>,
    now: u64,
) {
    let in_project = by.is_some();
    let state = core.orchestration_state();
    let (leads, gone) = {
        let guard = state.lock();
        let over: Vec<&Entry> = guard
            .tasks
            .iter()
            .filter(|t| &t.project == project && over(core, &guard.go_on, t, now))
            .collect();
        let leads: Vec<SessionId> = over.iter().map(|t| t.coordinator.clone()).collect();
        let gone: Vec<(TaskId, Worker)> = over
            .iter()
            .flat_map(|t| {
                t.workers
                    .iter()
                    .filter(|w| t.cleaned.contains(&w.session))
                    .map(|w| (t.id.clone(), w.clone()))
            })
            .collect();
        (leads, gone)
    };
    // An over task asks the person nothing more: nothing works on it, and
    // its copies go. A person's stop or archive withdraws at once
    // (`docs/specs/flow-state.md`, B); a task that stopped by itself only
    // here, once it was left alone for [`LEFT_ALONE_MS`].
    for lead in &leads {
        super::board::withdraw_over(core, lead, ASKS_NOTHING_MORE);
    }
    // A copy removed before its open review was closed with it (an Ovra
    // before that did, or a folder removed by hand): nothing in it waits.
    for (task, worker) in gone {
        if review::waits_in(core, &worker.session) && copy_gone(core, &worker.worktree).await {
            review::close_removed(core, &worker.session);
            core.emit(OrchestrationEvent::Changed {
                project: project.clone(),
                task,
            });
            after::decided(core, &worker.session);
        }
    }
    let candidates: Vec<(TaskId, Worker, Vec<IncludedFile>)> = {
        let guard = state.lock();
        guard
            .tasks
            .iter()
            .filter(|t| {
                &t.project == project
                    && (over(core, &guard.go_on, t, now) || by.is_some_and(|s| t.has_session(s)))
            })
            .flat_map(|t| {
                t.workers
                    .iter()
                    .filter(|w| !t.cleaned.contains(&w.session))
                    .map(|w| {
                        let prep = t.prep.iter().find(|p| p.session == w.session);
                        let included = prep.map(|p| p.included.clone()).unwrap_or_default();
                        (t.id.clone(), w.clone(), included)
                    })
            })
            .collect()
    };
    if candidates.is_empty() {
        return;
    }
    let Ok(root) = core.root(project) else {
        return;
    };
    for (task, worker, included) in candidates {
        // Marked first, together with the check that it ended: from here
        // on it cannot be resumed (see `unless_cleaned`), so what `settled`
        // finds stays true while the worktree goes.
        if !mark(core, &task, &worker.session) {
            continue;
        }
        let dir = PathBuf::from(&worker.worktree);
        let worktrees = core.worktrees();
        let settled = match review::settled(core, &worker.session, project).await {
            None if in_project => super::copies::in_project(core, &root, &worker).await,
            settled => settled,
        };
        let settled = match settled {
            Some(base) if crate::servers::worktree_idle(core, &worker.session).await => Some(base),
            // A server or pod still holds the worktree: tried again once
            // it ended, without making anyone wait.
            Some(_) => {
                retry_when_idle(core, project, &worker.session);
                None
            }
            None => None,
        };
        // Its copies of linked repositories go first, once each is settled
        // too (`docs/specs/multi-repo.md`).
        let linked = match &settled {
            Some(_) => super::repos::settled(core, &worker).await,
            None => None,
        };
        let settled = settled.filter(|_| linked.is_some());
        let linked_kept = match (&settled, linked) {
            (Some(_), Some(linked)) => {
                super::repos::remove_settled(core, &task, &worker, linked).await
            }
            _ => Ok(()),
        };
        let (removed, kept) = match (settled, linked_kept) {
            (None, _) => (false, None),
            (Some(_), Err(kept)) => (false, kept),
            (Some(base), Ok(())) => match remove(core, &root, dir, included).await {
                Ok(()) => {
                    // Its start is a snapshot and its decisions are kept as
                    // snapshots; a branch with more than that stays.
                    let _ = worktrees
                        .delete_branch(root.clone(), worker.branch.clone(), base)
                        .await;
                    (true, None)
                }
                // Git refused (files only the worktree holds); other
                // errors are retried next time without a reason shown.
                Err(err) if err.code == ErrorCode::Conflict => (false, Some(err.message)),
                Err(_) => (false, None),
            },
        };
        let mut guard = state.lock();
        let mut changed = removed;
        if let Some(entry) = guard.tasks.iter_mut().find(|t| t.id == task) {
            if removed {
                // Its ports are free again.
                entry.prep.retain(|p| p.session != worker.session);
            } else {
                entry.cleaned.retain(|s| s != &worker.session);
            }
            if let Some(w) = entry
                .workers
                .iter_mut()
                .find(|w| w.session == worker.session)
                && w.kept != kept
            {
                w.kept = kept;
                changed = true;
            }
        }
        state.save(&guard);
        drop(guard);
        if changed {
            core.emit(OrchestrationEvent::Changed {
                project: project.clone(),
                task,
            });
        }
        if removed {
            // Nothing in it waited (`review::settled`): its open item goes
            // with it, or it waited for a decision on a folder that is gone.
            review::close_removed(core, &worker.session);
            // Tasks that follow it count it as discarded now.
            after::decided(core, &worker.session);
        }
    }
}

/// Why an over task's questions are withdrawn: what the asker hears.
const ASKS_NOTHING_MORE: &str = "the task is over: nothing works on it any more.";

/// Whether the copy at `dir` is gone from disk; on any doubt, no.
async fn copy_gone(core: &Core, dir: &str) -> bool {
    core.worktrees()
        .look(PathBuf::from(dir))
        .await
        .is_err_and(|e| e.code == ErrorCode::NotFound)
}

/// How often [`tidy`] runs while Ovra is open.
const TIDY_EVERY: std::time::Duration = std::time::Duration::from_secs(60 * 60);

/// Every project's [`clean_up`] at `now`, in ms since the Unix epoch: what
/// only time made ready to go (a discard's Undo ran out, a task that
/// stopped by itself was left alone for [`LEFT_ALONE_MS`]) goes without
/// anyone opening its project, at the latest [`TIDY_EVERY`] later.
pub(super) async fn tidy(core: &Core, now: u64) {
    let projects: std::collections::BTreeSet<ProjectId> = core
        .orchestration_state()
        .lock()
        .tasks
        .iter()
        .map(|t| t.project.clone())
        .collect();
    for project in projects {
        clean_up_at(core, &project, None, now).await;
    }
}

/// Runs [`tidy`] now and then every [`TIDY_EVERY`] for as long as the
/// core lives.
pub(super) async fn tidy_from_now_on(core: &Core) {
    tidy(core, agents::now_ms()).await;
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let weak = core.downgrade();
    let every: crate::services::BoxFuture<'static, ()> = Box::pin(async move {
        let mut tick = tokio::time::interval(TIDY_EVERY);
        // The first tick is now, and `tidy` just ran.
        tick.tick().await;
        loop {
            tick.tick().await;
            let Some(core) = weak.upgrade() else {
                return;
            };
            tidy(&core, agents::now_ms()).await;
        }
    });
    runtime.spawn(every);
}

/// Removes the worktree at `dir`, unlocked just before; locked again if it
/// stays.
pub(super) async fn remove(
    core: &Core,
    root: &std::path::Path,
    dir: PathBuf,
    included: Vec<IncludedFile>,
) -> Result<()> {
    let worktrees = core.worktrees();
    let _ = worktrees.unlock(root.to_owned(), dir.clone()).await;
    let removed = worktrees
        .remove(root.to_owned(), dir.clone(), included)
        .await;
    if removed.is_err() {
        let _ = worktrees
            .lock(root.to_owned(), dir, "Ovra: kept".to_owned())
            .await;
    }
    removed
}

/// Marks `worker` of `task` cleaned if it has ended and is not marked yet.
fn mark(core: &Core, task: &TaskId, worker: &SessionId) -> bool {
    let state = core.orchestration_state();
    let mut guard = state.lock();
    let Some(entry) = guard.tasks.iter_mut().find(|t| &t.id == task) else {
        return false;
    };
    // The sessions' lock is taken inside this one, as the lock order allows.
    let ended = core
        .sessions()
        .find(worker, |s| s.status().is_ended())
        .unwrap_or(false);
    if !ended || entry.cleaned.contains(worker) {
        return false;
    }
    entry.cleaned.push(worker.clone());
    true
}

/// Marks `worker` as cleaned up, as an Ovra before keeps held worktrees
/// did right after a keep, for tests of what such saved state does.
#[cfg(test)]
pub(super) fn mark_cleaned(core: &Core, worker: &SessionId) {
    let state = core.orchestration_state();
    let mut guard = state.lock();
    if let Some(t) = guard.tasks.iter_mut().find(|t| t.has_session(worker)) {
        t.cleaned.push(worker.clone());
    }
}

/// Runs `restart` (a resume of `session`) unless `session` is a worker
/// whose worktree is removed or being removed; checked and run under one
/// lock, so the two never cross.
pub(crate) fn unless_cleaned<T>(
    core: &Core,
    session: &SessionId,
    restart: impl FnOnce() -> T,
) -> Result<T> {
    let state = core.orchestration_state();
    let guard = state.lock();
    if guard.tasks.iter().any(|t| t.cleaned.contains(session)) {
        return Err(conflict(
            "this worker's worktree is removed, or being removed, because its task had ended; start a new worker to rework it",
        ));
    }
    let restarted = restart();
    drop(guard);
    Ok(restarted)
}

/// How long a task whose agents all stopped without anyone stopping the
/// task (Ovra quit or crashed, one turn was stopped, an agent failed)
/// waits for the person's Continue before it counts as over: as long as a
/// discard's Undo lasts.
pub(super) const LEFT_ALONE_MS: u64 = review::UNDO_DISCARD_MS;

/// Whether `entry` is over, so that the copies nothing waits in go: someone
/// stopped it, or none of its agents runs, is being set up or waits to go
/// on (`go_on`), and none did anything for [`LEFT_ALONE_MS`] up to `now`.
/// Without the second a task that only stopped by itself kept its copies
/// until the person found Clean up.
pub(super) fn over(core: &Core, go_on: &[SessionId], entry: &Entry, now: u64) -> bool {
    if entry.ended {
        return true;
    }
    if !entry.starting.is_empty() || entry.sessions().any(|s| go_on.contains(s)) {
        return false;
    }
    // A session the core no longer knows runs no more.
    entry.sessions().all(|s| {
        core.sessions()
            .find(s, |s| {
                let since = s.info().active_ms.unwrap_or(0);
                s.status().is_ended() && now.saturating_sub(since) >= LEFT_ALONE_MS
            })
            .unwrap_or(true)
    })
}

/// Keeps whether `coordinator`'s task has ended: someone stopped the
/// coordinator (not a crash, a shutdown or a restart), or it runs again.
pub(super) fn set_ended(core: &Core, coordinator: &SessionId, ended: bool) {
    let state = core.orchestration_state();
    let mut guard = state.lock();
    let Some(entry) = guard
        .tasks
        .iter_mut()
        .find(|t| &t.coordinator == coordinator)
    else {
        return;
    };
    if entry.ended != ended {
        entry.ended = ended;
        let sessions: Vec<SessionId> = entry.sessions().cloned().collect();
        // An ended task's workers change nothing more that overlaps.
        if ended {
            guard.changed.retain(|s, _| !sessions.contains(s));
            guard
                .overlaps
                .retain(|(a, b)| !sessions.contains(a) && !sessions.contains(b));
        }
        state.save(&guard);
    }
}

/// Whether `session` is a worker whose worktree was cleaned up.
pub(super) fn cleaned(core: &Core, session: &SessionId) -> bool {
    core.orchestration_state()
        .lock()
        .tasks
        .iter()
        .any(|t| t.cleaned.contains(session))
}
