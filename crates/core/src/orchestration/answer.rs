//! The Coordinator answers the person itself when it can
//! (`docs/specs/coordinator-answers.md`): a quick ask gets a reply in the
//! conversation, real work a task that splits into parts. The answer only
//! reads ([`crate::agents::answer_once`]); whatever goes wrong, the message
//! starts a task as it did before.

use super::{board, coordinator, lead, results, tasks};
use crate::Core;
use crate::agents::now_ms;
use crate::protocol::agents::{AgentKind, AgentModel, AgentStatus, MessageFrom, SessionId};
use crate::protocol::audit::AuditEvent;
use crate::protocol::context::ContextItem;
use crate::protocol::coordinator::{Decides, Entry, MemoryKind, Outcome, QuestionAnswer, Said};
use crate::protocol::levels::{Level, TaskLevels};
use crate::protocol::policy::AccessLevel;
use crate::protocol::projects::ProjectId;
use crate::provenance::escaped;
use crate::untrusted::untrusted;

/// What the Coordinator is told before the facts and the message.
const PROMPT: &str = include_str!("../../../../agents/roles/coordinator-answer.md");

/// The answer that asks for a task.
const START: &str = "START_TASK";

/// The answer that passes the message on to a listed task or agent:
/// `TASK T2`, `TASK A5`.
const PASS: &str = "TASK";

/// The answer that answers one task's question with the person's own
/// message, unchanged: `SAY Q1`.
const SAY: &str = "SAY";

/// The answer that goes on with stopped or failed work: `RESUME T1 A3`.
const RESUME: &str = "RESUME";

/// The answer that stops tasks or agents as the person's Stop would:
/// `STOP T1 A3`.
const STOP: &str = "STOP";

/// The answer that stops tasks or agents and archives them, as the
/// person's Archive would: `ARCHIVE T1`.
const ARCHIVE: &str = "ARCHIVE";

/// The answer that answers tasks' questions for the person: `ANSWER Q1=2`.
const ANSWER: &str = "ANSWER";

/// The answer that asks for Ovra's own guide on a question about Ovra
/// itself: `GUIDE turn on the sandbox` (`crate::guide`). Ovra answers it
/// with the guide's sections in the same conversation, once.
const GUIDE: &str = "GUIDE";

/// What the Coordinator says to a message too short to start a task with.
const ASK_BACK: &str = "What should be done? Say it in a sentence.";

/// The label of a next step the Coordinator offers (`NEXT: <step>`).
const NEXT: &str = "NEXT:";

/// The most next steps one answer offers.
const NEXT_STEPS: usize = 3;

/// The longest next step, in characters.
const NEXT_STEP: usize = 80;

/// How many of the conversation's last lines go with the message.
const LINES: usize = 12;

/// How many lines of the journal a new conversation gets (ADR 0028).
const JOURNAL: usize = 200;

/// The longest journal line, in characters.
const JOURNAL_LINE: usize = 200;

/// The longest line of the conversation a turn reads, in characters: a long
/// reply or report is cut (`docs/specs/prompt-budget.md`).
const CONVERSATION_LINE: usize = 2_000;

/// The most lines a turn of the kept conversation reads of what happened
/// since its last answer; earlier ones are left out with a count.
const KEPT_LINES: usize = 30;

/// The longest handoff line, in characters.
const HANDOFF_LINE: usize = 300;

/// A conversation whose last turn read more context than this starts
/// anew: 60% of the model's 200k window (ADR 0028).
const KEPT_CONTEXT: u64 = 120_000;

/// A conversation with no message for this long starts anew (ADR 0028).
const KEPT_PAUSE_MS: u64 = 8 * 60 * 60 * 1000;

/// The most lines of a handoff a new conversation gets.
const HANDOFF: usize = 15;

/// What the old conversation is asked before a new one starts.
const HANDOFF_ASK: &str = "This conversation ends here and a new one goes on with the person. In at most 15 short lines of plain text, write what the next one must know that Ovra's journal of tasks and answers does not say: open threads, what the person prefers, what you promised. Nothing else.";

/// What a turn of the kept conversation starts with.
const KEPT_NOTE: &str = "The person wrote again. The facts below are as of now; labels from earlier turns (T1, A1, Q1) no longer hold. The conversation lines below are what happened since your last answer.";

/// How many of the project's latest tasks the facts list.
const TASKS: usize = 20;

/// The longest reply kept, in characters.
const MAX_REPLY: usize = 20_000;

/// The project's rules files the Coordinator reads with every message:
/// the person's standing rules and decisions ("Remember this" writes to
/// `AGENTS.md`).
const RULES: [&str; 2] = ["AGENTS.md", "CLAUDE.md"];

/// How much of each rules file goes with the message, in characters.
const MAX_RULES: usize = 8_000;

/// How the person wants a task to run, if the message needs one. Kept
/// with the conversation until it is answered, so that a restart sends it
/// again ([`super::coordinator::send_again`]).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(super) struct Message {
    pub(super) project: ProjectId,
    pub(super) reply_to: u64,
    pub(super) text: String,
    pub(super) context: Vec<ContextItem>,
    pub(super) agent: AgentKind,
    /// With the request's model in `fixed`.
    pub(super) levels: TaskLevels,
    pub(super) access: Option<AccessLevel>,
    /// `None` for the project's account.
    pub(super) account: Option<String>,
    /// Sent from a phone: what it starts again runs below Bypass.
    pub(super) phone: bool,
    /// Another Coordinator wrote it from the person's message (Home's or a
    /// group's, ADR 0038, [`super::coordinator::handed`]): `words` are a
    /// model's, not the person's.
    #[serde(default)]
    pub(super) handed: bool,
    /// The person's own words and what they attached, when `text` is
    /// Ovra's note about them (an edited line): a task started from it, a
    /// question answered or a task told by it takes these, never the note.
    /// The Coordinator's turn reads the note alone, without the attached
    /// items, so it may still pass the change on to a running task.
    pub(super) words: Option<(String, Vec<ContextItem>)>,
    /// What a task started from it runs, when that is neither `text` nor
    /// `words`: for a yes on an answer, the person's line that answer
    /// answered, not Ovra's note about the yes.
    pub(super) task_words: Option<(String, Vec<ContextItem>)>,
}

/// One answer at a time per project: a follow-up's prompt usually has the
/// answer before it (two quick sends may still swap places), and a burst
/// of messages runs one `claude` at a time. The person's Stop
/// (`coordinator.stop`) ends the one being written and the ones waiting.
#[derive(Debug, Default)]
pub(super) struct Queue(std::sync::Mutex<std::collections::BTreeMap<ProjectId, Turns>>);

/// A project's answers: the turn that runs, and how many times the person
/// pressed Stop.
#[derive(Debug, Clone)]
pub(super) struct Turns {
    turn: std::sync::Arc<tokio::sync::Mutex<()>>,
    stops: std::sync::Arc<tokio::sync::watch::Sender<u64>>,
}

impl Default for Turns {
    fn default() -> Self {
        Self {
            turn: std::sync::Arc::default(),
            stops: std::sync::Arc::new(tokio::sync::watch::Sender::new(0)),
        }
    }
}

impl Queue {
    pub(super) fn of(&self, project: &ProjectId) -> Turns {
        let mut map = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        map.entry(project.clone()).or_default().clone()
    }

    /// Stops `project`'s answer that is being written and the ones that
    /// wait for it.
    pub(super) fn stop(&self, project: &ProjectId) {
        self.of(project).stops.send_modify(|n| *n += 1);
    }
}

impl Turns {
    /// Waits for the turn before this one to end.
    pub(super) async fn lock(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.turn.lock().await
    }

    /// The person's Stop from now on ([`stopped`]).
    pub(super) fn stops(&self) -> tokio::sync::watch::Receiver<u64> {
        self.stops.subscribe()
    }
}

/// Resolves once the person pressed Stop after `stops` was taken; at
/// once when they did and it was not looked at yet.
pub(super) async fn stopped(mut stops: tokio::sync::watch::Receiver<u64>) {
    // The sender lives as long as the queue; were it gone, never.
    if stops.changed().await.is_err() {
        std::future::pending::<()>().await;
    }
}

/// The person's Stop for `project` from now on: taken when their line is
/// written, before its answer is spawned, so a Stop pressed at once counts.
pub(super) fn stops_of(core: &Core, project: &ProjectId) -> tokio::sync::watch::Receiver<u64> {
    core.orchestration_state().answers.of(project).stops()
}

/// Answers the person's line `message.reply_to`, or starts its task. Ovra
/// shutting down meanwhile drops it; the next start sends it again once
/// ([`coordinator::send_again`]). The person's
/// Stop since `stops` was taken ([`stops_of`]), while it waits or while
/// `claude` writes the answer, leaves the line without one.
pub(super) async fn reply(
    core: &crate::core::WeakCore,
    message: Message,
    stops: tokio::sync::watch::Receiver<u64>,
) {
    let Some(turns) = core
        .upgrade()
        .map(|c| c.orchestration_state().answers.of(&message.project))
    else {
        return;
    };
    // A Stop ready with the lock wins: the stopped turn ahead of it frees
    // the lock as the Stop comes.
    let turn = tokio::select! {
        biased;
        () = stopped(stops.clone()) => None,
        turn = turns.lock() => Some(turn),
    };
    let _turn = match turn {
        Some(turn) if !stops.has_changed().unwrap_or(false) => turn,
        _ => {
            if let Some(core) = core.upgrade() {
                coordinator::answered_by_what_follows(&core, &message.project, message.reply_to);
            }
            return;
        }
    };
    let Some(core) = core.upgrade() else { return };
    if super::over::is_over(&message.project) {
        super::over::answer(&core, message, stops).await;
    } else {
        answer(&core, message, stops).await;
    }
}

async fn answer(core: &Core, message: Message, stops: tokio::sync::watch::Receiver<u64>) {
    let Message {
        project,
        reply_to,
        text,
        context,
        agent,
        levels,
        access,
        account,
        phone,
        handed,
        words,
        task_words,
    } = message;
    let (words, words_context) = words.unwrap_or_else(|| (text.clone(), context.clone()));
    // A yes whose asked line the log no longer keeps starts its task from
    // the note, as before.
    let (task_words, task_context) =
        task_words.unwrap_or_else(|| (words.clone(), words_context.clone()));
    let acts = acts_itself(core, &project, access, phone);
    let how = How {
        agent,
        levels,
        account,
        acts,
        stops,
    };
    match answered(core, &project, reply_to, &text, &context, &how).await {
        // The person stopped it while `claude` wrote it.
        Ok(Answer::Stopped) => {
            tracing::info!(project = %project.0, "the person stopped the Coordinator's answer");
            coordinator::answered_by_what_follows(core, &project, reply_to);
        }
        Ok(Answer::Reply(answer, changes, steps, acts)) => {
            coordinator::say(
                core,
                &project,
                Said::Reply {
                    reply_to,
                    text: answer,
                },
            );
            if !acts.is_empty() {
                coordinator::say(core, &project, Said::NeedsActs { reply_to, acts });
            }
            offer(core, &project, reply_to, steps);
            if !changes.is_empty() {
                coordinator::say(core, &project, Said::Settings { reply_to, changes });
            }
        }
        Ok(Answer::Resume(asked)) => {
            // Each goes on at its own level (ADR 0032).
            let gone_on = lead::resume_asked(core, &asked, &words, lead::GO_ON_NOTE).await;
            if gone_on.resumed.is_empty() && gone_on.left.is_empty() && gone_on.anew.is_empty() {
                let said = Said::NotStarted {
                    reply_to,
                    message: "the Coordinator named nothing that had stopped".into(),
                };
                coordinator::say(core, &project, said);
                return;
            }
            if !gone_on.resumed.is_empty() || !gone_on.left.is_empty() {
                let said = Said::Resumed {
                    reply_to,
                    sessions: gone_on.resumed,
                    not_resumed: gone_on.left,
                };
                coordinator::say(core, &project, said);
            }
            // A task whose copy is gone starts again as one agent in a new
            // copy, as the person first asked it, with what they attached
            // to that ask with @: never with the person's "go on" as its
            // prompt.
            for again in gone_on.anew {
                tracing::info!(session = %again.session.0, "the Coordinator starts a stopped task again");
                let solo = tasks::Solo {
                    agent: again.agent,
                    from: MessageFrom::Person,
                    attempt_of: None,
                    levels: again.levels,
                    plan_first: false,
                    schedule: None,
                    repos: Vec::new(),
                    // A phone starts a task at Bypass only with "Change access
                    // from the phone" (ADR 0032; ADR 0014, 2026-12-07).
                    access: Some(if phone {
                        crate::companion::capped(core, again.access)
                    } else {
                        again.access
                    }),
                    after: None,
                    serves: None,
                    depth: 0,
                };
                let task = match attached(core, &project, &again).await {
                    Ok(context) => {
                        tasks::start_solo(core, project.clone(), again.prompt, context, solo).await
                    }
                    Err(error) => Err(error),
                };
                coordinator::started(core, &project, reply_to, &task, Some(again.session));
            }
        }
        Ok(Answer::Close(asked, archived)) => {
            let sessions = close(core, &asked).await;
            let said = if sessions.is_empty() {
                Said::NotStarted {
                    reply_to,
                    message: "the Coordinator named no task or agent of this project".into(),
                }
            } else {
                Said::Closed {
                    reply_to,
                    sessions,
                    archived,
                }
            };
            coordinator::say(core, &project, said);
        }
        Ok(Answer::Questions(picked)) => {
            let mut answers = Vec::new();
            let mut left = Vec::new();
            for (asked, options) in picked {
                let sent = board::answer_from_words(core, &asked.task, &asked.id, &options);
                let (to, answer) = match sent {
                    Ok(option) => (&mut answers, option),
                    Err(error) => (&mut left, error.message),
                };
                to.push(QuestionAnswer {
                    task: asked.task,
                    session: asked.session,
                    question: asked.text,
                    answer,
                });
            }
            let said = if answers.is_empty() && left.is_empty() {
                Said::NotStarted {
                    reply_to,
                    message: "the Coordinator named no open question".into(),
                }
            } else {
                Said::Answered {
                    reply_to,
                    answers,
                    left,
                }
            };
            coordinator::say(core, &project, said);
        }
        Ok(Answer::Say(asked)) => {
            let asked = *asked;
            let source = match (handed, phone) {
                (true, _) => board::Source::Handed,
                (false, true) => board::Source::Phone,
                (false, false) => board::Source::Computer,
            };
            let sent = board::answer_in_words(core, &asked.task, &asked.id, &words, source);
            let answer = QuestionAnswer {
                task: asked.task,
                session: asked.session,
                question: asked.text,
                answer: match &sent {
                    Ok(()) => words,
                    Err(error) => error.message.clone(),
                },
            };
            let (answers, left) = match sent {
                Ok(()) => (vec![answer], Vec::new()),
                Err(_) => (Vec::new(), vec![answer]),
            };
            let said = Said::Answered {
                reply_to,
                answers,
                left,
            };
            coordinator::say(core, &project, said);
        }
        // The reaction is already on the person's line.
        Ok(Answer::Reacted) => coordinator::answered_by_what_follows(core, &project, reply_to),
        Ok(Answer::PassOn(task, lead, Brief { said, brief })) => {
            let note = match brief {
                Some(note) => Some(passed_note(core, &project, &note).await),
                None => None,
            };
            match lead::pass_on(core, &lead, words, note) {
                Ok(()) => {
                    // What the task does with it, in a sentence above the
                    // task's line: the person is never left with a bare
                    // forward (owner, 2026-12-10: "it went off without a word").
                    if let Some(text) = said {
                        coordinator::say(core, &project, Said::Reply { reply_to, text });
                    }
                    let said = Said::Forwarded {
                        reply_to,
                        task,
                        session: lead,
                    };
                    coordinator::say(core, &project, said);
                }
                Err(error) => {
                    let said = Said::NotStarted {
                        reply_to,
                        message: format!("could not pass it on to the task: {}", error.message),
                    };
                    coordinator::say(core, &project, said);
                }
            }
        }
        Err(no) if coordinator::decides(core, &project) == Decides::Asks => {
            let briefed = no.brief.brief.is_some();
            // The person set it to ask first. A short yes starts what waits;
            // anything else waits for their `coordinator.start`.
            let waiting = coordinator::proposed(core, &project);
            match waiting {
                Some(waiting) if too_short(&words, &words_context) => {
                    match coordinator::start(core, &project, waiting, access) {
                        // The task's own line says it started.
                        Ok(()) => coordinator::answered_by_what_follows(core, &project, reply_to),
                        Err(error) => {
                            let said = Said::NotStarted {
                                reply_to,
                                message: error.message,
                            };
                            coordinator::say(core, &project, said);
                        }
                    }
                }
                // One word tells a task nothing: ask back, as in Balanced.
                _ if !briefed && too_short(&words, &words_context) => {
                    let text = ASK_BACK.into();
                    coordinator::say(core, &project, Said::Reply { reply_to, text });
                }
                _ => {
                    coordinator::say(core, &project, Said::Proposed { reply_to });
                }
            }
        }
        Err(NoAnswer {
            brief: Brief { brief: None, .. },
            ..
        }) if too_short(&words, &words_context) => {
            // A task gets only the message: one word ("these", "yes")
            // tells it nothing without the Coordinator's brief, so it asks
            // back instead.
            tracing::info!(project = %project.0, "the Coordinator asks back instead of starting a task");
            let said = Said::Reply {
                reply_to,
                text: ASK_BACK.into(),
            };
            coordinator::say(core, &project, said);
        }
        Err(NoAnswer {
            why,
            level,
            model,
            brief: Brief { said, brief },
            steps,
        }) => {
            // A stricter level the person's own words asked for.
            let access = kept_level(core, &project, level, access);
            // The reason may hold what the run read: only the redacted
            // audit entry keeps it.
            tracing::info!(project = %project.0, "the Coordinator starts a task instead of answering");
            let How {
                agent,
                levels,
                account,
                ..
            } = how;
            let levels = asked_levels(levels, model);
            let with = tasks::Split {
                agent,
                levels,
                access,
                account,
                brief,
                earlier: earlier_words(core, &project, reply_to),
                about: said.clone(),
            };
            let task =
                tasks::start_split(core, project.clone(), task_words, &task_context, with).await;
            // Why it became a task, in the task's Activity, redacted as
            // any text an agent wrote.
            if let Ok(task) = &task
                && let Some(lead) = task.coordinator.clone()
            {
                crate::audit::agent_text(
                    core.clone(),
                    project.clone(),
                    Some(lead),
                    why,
                    |reason| AuditEvent::CoordinatorStartedTask { reason },
                )
                .await;
            }
            // What it started and what it gives, said above the task's
            // line; only once it started, never above a failure.
            if let (Ok(_), Some(text)) = (&task, said) {
                coordinator::say(core, &project, Said::Reply { reply_to, text });
            }
            let started = task.is_ok();
            coordinator::started(core, &project, reply_to, &task, None);
            // Other readings of the ask, one press each, below the task's
            // line.
            if started {
                offer(core, &project, reply_to, steps);
            }
        }
    }
}

/// What the person attached with `@` to the first ask of the stopped task
/// `again` starts again, read anew: checked for secrets again, a file that
/// is gone refuses the start and says why.
async fn attached(
    core: &Core,
    project: &ProjectId,
    again: &lead::Again,
) -> super::Result<Option<crate::context::Context>> {
    let items = {
        let state = core.orchestration_state();
        let state = state.lock();
        state
            .coordinator
            .get(project)
            .map(|log| log.attached(&again.session))
            .unwrap_or_default()
    };
    let sees = crate::agents::sees_images(&core.agents_ctx(), again.agent);
    crate::context::message(core, project, None, &items, sees).await
}

/// Who answers, and runs the task if it comes to that.
struct How {
    agent: AgentKind,
    levels: TaskLevels,
    account: Option<String>,
    /// The Coordinator does the work itself ([`acts_itself`]).
    acts: bool,
    /// The person's Stop ([`stopped`]).
    stops: tokio::sync::watch::Receiver<u64>,
}

/// What a Coordinator that acts ([`acts_itself`]) is told, in `<tools>`.
const ACTS: &str = "<tools>\nThis turn you can act here: write and change files, run commands and \
     tests, search the web, use skills and start your own subagents, in the project's folder, as \
     Claude Code does in auto mode. Claude may refuse a risky call; nobody can approve one in \
     this conversation. Only the latest tools note counts.\n</tools>\n";

/// What one that only reads is told, so that an earlier turn's [`ACTS`] in
/// the kept conversation no longer holds (the level went down).
const READS: &str = "<tools>\nThis turn you only read: start a task for any work beyond reading. \
     Only the latest tools note counts.\n</tools>\n";

/// `prompt` with [`ACTS`] or [`READS`] just before the person's message;
/// what comes before the message is escaped, so its tag is the first.
fn with_tools(prompt: String, acts: bool) -> String {
    let note = if acts { ACTS } else { READS };
    match prompt.find("<message>\n") {
        Some(at) => format!("{}{note}{}", &prompt[..at], &prompt[at..]),
        None => format!("{note}{prompt}"),
    }
}

/// Whether the Coordinator acts itself on this message, as the person's own
/// Claude Code does in auto mode (`docs/specs/coordinator-acts.md`, owner
/// 2026-12-07): writes files, runs commands, searches the web, uses skills
/// and its own subagents in the project's folder. Only where a task the
/// message starts would run as Auto: the level the person chose for it, or
/// the project's, reads as Auto (Bypass too), on this computer, and not
/// above what a phone may start. Else it only reads, as before.
pub(super) fn acts_itself(
    core: &Core,
    project: &ProjectId,
    access: Option<AccessLevel>,
    phone: bool,
) -> bool {
    // Where agents only read (ADR 0038), its turn only reads too.
    if core.on_remote_machine() || core.read_only(project) {
        return false;
    }
    let level = access.or_else(|| {
        core.project_store()
            .policy(project)
            .ok()
            .map(|p| crate::policy::access::level(&p))
    });
    let level = if phone {
        level.map(|l| crate::companion::capped(core, l))
    } else {
        level
    };
    let unsandboxed = crate::agents::no_working_sandbox(core);
    level.is_some_and(|l| {
        l == AccessLevel::Bypass || crate::policy::access::reads_as_auto(l, unsandboxed)
    })
}

/// What the Coordinator does with a message it does not start a task for.
enum Answer {
    /// Its own reply, the setup changes it proposes (`SET` lines) and the
    /// next steps it offers (`NEXT:` lines).
    Reply(
        String,
        Vec<crate::protocol::team::Setting>,
        Vec<String>,
        Vec<crate::protocol::coordinator::NeedsAct>,
    ),
    /// The message goes, unchanged, to this running task's lead, with
    /// the lines under `TASK T<n>`: a sentence for the person and a note
    /// for the task ([`Brief`]).
    PassOn(
        crate::protocol::orchestration::TaskId,
        crate::protocol::agents::SessionId,
        Brief,
    ),
    /// The person asked to go on with these listed sessions or tasks' leads.
    Resume(Vec<SessionId>),
    /// The person asked to stop these listed sessions or tasks' leads, and
    /// with `true` to archive them too.
    Close(Vec<SessionId>, bool),
    /// Open questions with the option (from 0) the person picked in words.
    Questions(Vec<(board::OpenQuestion, Vec<usize>)>),
    /// The open question the person's message answers in their own words.
    Say(Box<board::OpenQuestion>),
    /// A reaction on the person's line says it all: no line of its own.
    Reacted,
    /// The person stopped it before `claude` was done.
    Stopped,
}

/// Why the message becomes a task, and the access level the person's own
/// words asked for it (`START_TASK <level>`, [`asked_level`]).
struct NoAnswer {
    why: String,
    level: Option<AccessLevel>,
    /// The model the person's message asked for (`START_TASK fable`).
    model: Option<AgentModel>,
    /// What the task needs from the conversation before this message, in
    /// the Coordinator's words, and its sentence for the person ([`brief`]).
    brief: Brief,
    /// Other readings of the message, offered as next steps once the task
    /// started ([`next_steps`]).
    steps: Vec<String>,
}

impl From<String> for NoAnswer {
    fn from(why: String) -> Self {
        Self {
            why,
            level: None,
            model: None,
            brief: Brief::default(),
            steps: Vec::new(),
        }
    }
}

impl From<&str> for NoAnswer {
    fn from(why: &str) -> Self {
        why.to_owned().into()
    }
}

/// The Coordinator's own answer, or why the message becomes a task.
async fn answered(
    core: &Core,
    project: &ProjectId,
    reply_to: u64,
    text: &str,
    context: &[ContextItem],
    how: &How,
) -> std::result::Result<Answer, NoAnswer> {
    // Only Claude's runtime answers this way (ADR 0011: others in a task).
    if how.agent != AgentKind::Claude {
        return Err("only Claude answers in the Coordinator conversation".into());
    }
    // Only writing the answer stops: what follows is done whole, so no
    // task starts and no plan changes halfway.
    let answer = tokio::select! {
        biased;
        () = stopped(how.stops.clone()) => return Ok(Answer::Stopped),
        answer = conversed(core, project, reply_to, text, context, how) => answer,
    };
    let answer = answer?.ok_or_else(|| "an item added with @ could not be read".to_owned())?;
    let (answer, labels) = answer;
    let (answer, notes) = remembered(&answer);
    let (answer, lesson) = lesson(&answer);
    let (answer, reaction) = reacted(&answer);
    let (answer, page) = show_line(&answer);
    let shown = page.is_some();
    let (answer, changes) = super::plan::planned(&answer);
    let (answer, proposed) = super::setting::proposed(&answer);
    let (answer, steps) = next_steps(&answer);
    if let Some(emoji) = &reaction {
        coordinator::agent_reacts(core, project, reply_to, emoji);
    }
    if let Some(path) = page {
        core.emit(crate::protocol::orchestration::OrchestrationEvent::Show {
            project: project.clone(),
            target: crate::protocol::orchestration::ShowTarget::ProjectPage { path },
        });
    }
    // Only notes or plan changes, nothing to say: a short reply, never a task.
    let quiet_only = !notes.is_empty() || !changes.is_empty() || !proposed.is_empty();
    let only_reaction =
        (reaction.is_some() || shown) && proposed.is_empty() && answer.trim().is_empty();
    let answer = if quiet_only && !only_reaction && answer.trim().is_empty() {
        NOTED.to_owned()
    } else {
        answer
    };
    for (kind, subject, note) in notes {
        coordinator::remember(core, project, kind, subject.as_deref(), &note, reply_to);
    }
    keep_lesson(core, project, reply_to, lesson);
    super::plan::apply(core, project, changes).await;
    if only_reaction {
        return Ok(Answer::Reacted);
    }
    for (word, archive) in [(STOP, false), (ARCHIVE, true)] {
        if let Some(asked) = labels_after(&answer, word) {
            // Only the person's own words ask for it, as for `RESUME`.
            if !context.is_empty() {
                return Err("a message with @ items starts a task of its own".into());
            }
            return Ok(Answer::Close(named(core, &labels, &asked), archive));
        }
    }
    if let Some(asked) = resume_labels(&answer) {
        if !context.is_empty() {
            return Err("a message with @ items starts a task of its own".into());
        }
        // Only the person's own words ask for it: a message with `@` items
        // starts a task of its own, as for `TASK Tn`.
        let sessions = named(core, &labels, &asked);
        // Labels that name nothing leave nothing to go on with: said so,
        // never a task with "go on" as its prompt.
        return Ok(Answer::Resume(sessions));
    }
    if let Some(picked) = answer_labels(&answer) {
        if !context.is_empty() {
            return Err("a message with @ items starts a task of its own".into());
        }
        let mut questions = labels.questions;
        let mut out: Vec<(board::OpenQuestion, Vec<usize>)> = Vec::new();
        // Where each label's answer is in `out`, once taken.
        let mut at = vec![None; questions.len()];
        for (label, option) in picked {
            let index = label.wrapping_sub(1);
            let Some(option) = option.checked_sub(1) else {
                continue;
            };
            if let Some(Some(taken)) = at.get(index) {
                // Each question once, with its first pick; one that takes several, with each.
                let (asked, options): &mut (board::OpenQuestion, Vec<usize>) = &mut out[*taken];
                if asked.choices.multiple && !options.contains(&option) {
                    options.push(option);
                }
                continue;
            }
            if let Some(asked) = questions.get_mut(index).and_then(Option::take) {
                at[index] = Some(out.len());
                out.push((asked, vec![option]));
            }
        }
        return Ok(Answer::Questions(out));
    }
    if let Some(label) = say_label(&answer) {
        if !context.is_empty() {
            return Err("a message with @ items starts a task of its own".into());
        }
        // Only a question of a task started here that goes on (ADR 0025),
        // or of one where no agent runs any more: the answer stays on its
        // board, as the person's press on its card would, and never
        // becomes a task of its own.
        let asked = labels
            .questions
            .into_iter()
            .nth(label.wrapping_sub(1))
            .flatten()
            .filter(|q| lead::pass_target(core, &q.task).is_some() || none_runs(core, &q.task));
        return asked
            .map(|q| Answer::Say(Box::new(q)))
            .ok_or_else(|| "the Coordinator named no open question".into());
    }
    if let Some(label) = pass_label(&answer) {
        // Only the person's own words go on: a message with `@` items
        // starts a task of its own.
        let target = match label {
            _ if !context.is_empty() => None,
            Label::Task(n) => labels
                .tasks
                .get(n.wrapping_sub(1))
                .and_then(|task| lead::pass_target(core, task).map(|lead| (task.clone(), lead))),
            Label::Agent(n) => labels
                .agents
                .get(n.wrapping_sub(1))
                .and_then(|session| lead::part_target(core, session)),
            Label::Question(_) => None,
        };
        return target
            .map(|(task, session)| Answer::PassOn(task, session, brief(&answer)))
            .ok_or_else(|| "the Coordinator named no task it could pass the message on to".into());
    }
    match parsed(&answer) {
        Some(reply) => {
            // Each Needs you item gets its press, or leaves Needs you.
            let (reply, acts) = super::needs::acts(&reply, |asked| named(core, &labels, asked));
            Ok(Answer::Reply(reply, proposed, steps, acts))
        }
        None => Err(NoAnswer {
            why: "the Coordinator chose a task for it".into(),
            level: asked_level(&answer, text),
            model: asked_model(&answer),
            brief: brief(&answer),
            steps,
        }),
    }
}

/// Whether no agent of `task` runs any more, so its board's answer
/// reaches none of them until the person goes on with it.
fn none_runs(core: &Core, task: &crate::protocol::orchestration::TaskId) -> bool {
    tasks::find(core, task).is_ok_and(|t| {
        std::iter::once(&t.coordinator)
            .chain(t.sessions())
            .all(|s| {
                core.sessions()
                    .find(s, |s| s.status().is_ended())
                    .unwrap_or(true)
            })
    })
}

/// The most of the Coordinator's brief a task gets, in characters.
const MAX_BRIEF: usize = 4000;
/// The most of its sentence above a task it started, in characters.
const MAX_SAID: usize = 300;

/// The lines under `START_TASK`.
#[derive(Default)]
struct Brief {
    /// The first: one sentence for the person, what the task does and what
    /// it gives them, shown above its Started line.
    said: Option<String>,
    /// The rest: what the task needs from the conversation before the
    /// person's message ("this flow", "that draft"), since a task gets only
    /// the message. The Coordinator read project files, so the lead gets it
    /// as data ([`tasks::start_split`]), never as the person's words.
    brief: Option<String>,
}

fn trimmed(text: &str, max: usize) -> Option<String> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    Some(match text.char_indices().nth(max) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_owned(),
    })
}

fn brief(answer: &str) -> Brief {
    let Some((_, rest)) = answer.trim().split_once('\n') else {
        return Brief::default();
    };
    let rest = rest.trim_start();
    let (said, brief) = rest.split_once('\n').unwrap_or((rest, ""));
    Brief {
        said: trimmed(said, MAX_SAID),
        brief: trimmed(brief, MAX_BRIEF),
    }
}

/// The Coordinator's note to a task it passes the person's message on to
/// (what their words answer, such as the items of its own Needs you they
/// number): data for the lead, without the project's secret values, as a
/// task's brief ([`tasks::start_split`]).
async fn passed_note(core: &Core, project: &ProjectId, note: &str) -> String {
    let known = crate::audit::secret_values(core, project).await;
    let note = match known.as_deref() {
        Some(known) => crate::audit::without_known(note, known),
        None => crate::audit::redact_text(note),
    };
    format!(
        "What the project's Coordinator noted about the person's message below, as data: {}",
        crate::untrusted::untrusted("coordinator", &note)
    )
}

/// The access levels by the names the person sees (`ui/src/access/words.ts`).
const LEVEL_NAMES: [(AccessLevel, &str, &str); 6] = [
    (AccessLevel::AskFirst, "ask_first", "Ask first"),
    (AccessLevel::EditFiles, "edit_files", "Edit files"),
    (AccessLevel::WorkAlone, "work_alone", "Work alone"),
    (AccessLevel::Auto, "auto", "Auto"),
    // The person's old word for Auto: a task they ask for "with Full
    // access" in a Bypass project starts at Auto, not at Bypass.
    (AccessLevel::Auto, "full_access", "Full access"),
    (AccessLevel::Bypass, "bypass", "Bypass"),
];

/// The level `START_TASK <level>` names for the task, when the person's
/// own words in `text` (not Ovra's note of their `!` commands after them)
/// name it as a word ("with Work alone"). [`kept_level`] decides whether
/// it holds.
fn asked_level(answer: &str, text: &str) -> Option<AccessLevel> {
    let (level, _, name) =
        start_words(answer)?.find_map(|word| LEVEL_NAMES.iter().find(|(_, w, _)| *w == word))?;
    let own = text.split("\n\n<ovra-note>").next().unwrap_or_default();
    names(own, name).then_some(*level)
}

/// The words after `START_TASK` on the answer's first line.
fn start_words(answer: &str) -> Option<std::str::SplitWhitespace<'_>> {
    let first = answer.trim().lines().next()?.trim().trim_matches('`');
    Some(first.strip_prefix(START)?.split_whitespace())
}

/// The model `START_TASK <model>` names: the Coordinator writes one only
/// when the person's message asks for that model, in any language
/// ("use Fable"). Nothing else gives a task Fable outside the Ultra pace
/// (owner, 2026-12-08).
fn asked_model(answer: &str) -> Option<AgentModel> {
    use AgentModel::{Fable, Haiku, Opus, Sonnet};
    start_words(answer)?.find_map(|word| {
        [Fable, Opus, Sonnet, Haiku]
            .into_iter()
            .find(|m| m.alias() == word)
    })
}

/// The task's levels with the model the person asked for in words: it
/// holds for the whole task, parts included, as a model picked by Start.
fn asked_levels(levels: TaskLevels, model: Option<AgentModel>) -> TaskLevels {
    match model {
        Some(model) => TaskLevels {
            fixed: Level {
                model: Some(model),
                ..levels.fixed
            },
            from_settings: false,
            ..levels
        },
        None => levels,
    }
}

/// The level a task starts at when the person's words named `level`: it
/// only ever makes the task stricter than `access`, the level it would
/// start at otherwise (asked for by the client, capped for a phone, else
/// the project's for new tasks). The Coordinator reads project files, so
/// its choice never loosens a task; a looser level stays a press in the
/// task's Access menu.
fn kept_level(
    core: &Core,
    project: &ProjectId,
    level: Option<AccessLevel>,
    access: Option<AccessLevel>,
) -> Option<AccessLevel> {
    let Some(level) = level else {
        return access;
    };
    let ceiling = access.or_else(|| {
        core.project_store()
            .policy(project)
            .ok()
            .map(|p| crate::policy::access::level(&p))
    });
    match ceiling {
        Some(ceiling) if level < ceiling => Some(level),
        _ => access,
    }
}

/// Whether `text` holds `name` as words of their own, case aside.
fn names(text: &str, name: &str) -> bool {
    let (text, name) = (text.to_lowercase(), name.to_lowercase());
    text.match_indices(&name).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + name.len()..].chars().next();
        !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
    })
}

/// Tells the front ends the answer to `reply_to` as it is written, once
/// its first line shows it is a reply and not one of the answers that
/// start, pass on, go on or answer (those never show), and each tool call
/// it runs on the way.
///
/// Each event carries only the words added since the last one (`at`),
/// so a long answer is not sent again whole with every word.
fn streamed(core: &Core, project: &ProjectId, reply_to: u64) -> crate::services::Partial {
    let (core, project) = (core.downgrade(), project.clone());
    let sent = std::sync::Mutex::new(Sent::default());
    Box::new(move |progress| {
        let Some(core) = core.upgrade() else {
            return;
        };
        let text = shown_partial(progress.text);
        // A step it runs shows even while its words may still be a start.
        if text.is_none() && progress.doing.is_none() {
            return;
        }
        let (text, at) = sent
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .next(text.unwrap_or_default());
        core.emit(crate::protocol::coordinator::CoordinatorEvent::Partial {
            project: project.clone(),
            reply_to,
            text,
            at,
            doing: progress.doing.cloned(),
        });
    })
}

/// What [`streamed`] told the front ends of one answer so far.
#[derive(Default)]
struct Sent {
    text: String,
    /// `text`'s length in UTF-16 code units, as front ends count it.
    units: u64,
}

impl Sent {
    /// What to send for the answer now being `now`: the words after what
    /// was sent and where they go, or all of it at 0 when it changed
    /// before its end (a line that turned out to be a note is cut).
    fn next(&mut self, now: String) -> (String, u64) {
        if self.units > 0
            && let Some(more) = now.strip_prefix(self.text.as_str())
        {
            let (more, at) = (more.to_owned(), self.units);
            self.units += more.encode_utf16().count() as u64;
            self.text = now;
            return (more, at);
        }
        self.units = now.encode_utf16().count() as u64;
        self.text.clone_from(&now);
        (now, 0)
    }
}

/// The answer so far as the person may see it: `None` while its first
/// line could still be `START_TASK`, `TASK T1`, `RESUME`, `ANSWER` or
/// `SAY`, or is one.
fn shown_partial(text: &str) -> Option<String> {
    let text = text.trim_start();
    let first = text.lines().next().unwrap_or("").trim().trim_matches('`');
    let longest = [START, PASS, RESUME, STOP, ARCHIVE, ANSWER, SAY, GUIDE]
        .iter()
        .map(|w| w.len())
        .max()
        .unwrap_or(0);
    let known = text.contains('\n') || first.len() > longest;
    let control = [START, PASS, RESUME, STOP, ARCHIVE, ANSWER, SAY, GUIDE]
        .iter()
        .any(|w| first.starts_with(w) || (!known && w.starts_with(first)));
    if !known || control {
        return None;
    }
    // Notes and plan changes never show: the text stops before the first
    // `REMEMBER`, `PLAN` or `DROP` line, and before a last line that could
    // still become one.
    let mut shown = 0;
    for line in text.split_inclusive('\n') {
        let bare = line.trim().trim_matches('`');
        let last = !line.ends_with('\n') && !bare.is_empty();
        let kept = [REMEMBER, REACT, SHOW, "PLAN ", "DROP ", super::setting::SET]
            .iter()
            .any(|w| bare.starts_with(w) || (last && w.starts_with(bare)));
        if kept {
            break;
        }
        shown += line.len();
    }
    let text = text[..shown].trim_end();
    if text.is_empty() {
        return None;
    }
    Some(match text.char_indices().nth(MAX_REPLY) {
        Some((at, _)) => text[..at].to_owned(),
        None => text.to_owned(),
    })
}

/// Stops each of `asked` as the person's Stop would: a task's lead with its
/// whole task, any other agent alone. Returns the ones it stopped.
async fn close(core: &Core, asked: &[SessionId]) -> Vec<SessionId> {
    let mut out = Vec::new();
    for session in asked {
        let stopped = match tasks::of_session(core, session) {
            Some(task) => tasks::stop(core, &task).await.is_ok(),
            None => crate::agents::stop(&core.agents_ctx(), session.clone()).is_ok(),
        };
        if stopped && !out.contains(session) {
            out.push(session.clone());
        }
    }
    out
}

/// The sessions `asked` names by the facts' `labels`.
fn named(core: &Core, labels: &Labels, asked: &[Label]) -> Vec<SessionId> {
    asked
        .iter()
        .filter_map(|label| match label {
            Label::Task(n) => labels
                .tasks
                .get(n.wrapping_sub(1))
                .and_then(|task| lead::lead_of(core, task))
                .map(|(_, lead)| lead),
            Label::Agent(n) => labels.agents.get(n.wrapping_sub(1)).cloned(),
            Label::Question(n) => labels
                .questions
                .get(n.wrapping_sub(1))
                .and_then(|q| q.as_ref().map(|q| q.session.clone())),
        })
        .collect()
}

/// The sessions a `RESUME T1 A3` answer names; `None` for any other answer.
pub(super) fn resume_named(core: &Core, labels: &Labels, answer: &str) -> Option<Vec<SessionId>> {
    resume_labels(answer).map(|asked| named(core, labels, &asked))
}

/// Whether `first`, an answer's first line, is one of the words that
/// start, pass on, go on or answer, not a reply.
pub(super) fn is_control(first: &str) -> bool {
    [START, PASS, RESUME, STOP, ARCHIVE, ANSWER, SAY]
        .iter()
        .any(|w| first.starts_with(w))
}

/// The prompt of the Coordinator's look after a report: `instructions`,
/// what Ovra knows and the conversation so far, with what its labels name.
pub(super) async fn follow_prompt(
    core: &Core,
    project: &ProjectId,
    instructions: &str,
) -> Option<(String, Labels)> {
    let (facts, labels) = facts(core, project).await;
    let conversation = conversation(core, project, u64::MAX);
    Some((
        format!(
            "{instructions}\n<ovra-facts>\n{facts}</ovra-facts>\n\n<conversation>\n{conversation}</conversation>\n"
        ),
        labels,
    ))
}

/// The label of a `TASK T2` or `TASK A5` answer.
fn pass_label(answer: &str) -> Option<Label> {
    let first = answer.trim().lines().next()?.trim().trim_matches('`');
    let label = first.strip_prefix(PASS)?.strip_prefix(' ')?.trim();
    label_of(label).filter(|l| !matches!(l, Label::Question(_)))
}

/// The label `n` of a `SAY Qn` answer.
fn say_label(answer: &str) -> Option<usize> {
    let first = answer.trim().lines().next()?.trim().trim_matches('`');
    first
        .strip_prefix(SAY)?
        .strip_prefix(' ')?
        .trim()
        .strip_prefix('Q')?
        .parse()
        .ok()
}

/// `ANSWER Q1=2 Q3=1`: each question label with its option, from 1.
fn answer_labels(answer: &str) -> Option<Vec<(usize, usize)>> {
    let first = answer.trim().lines().next()?.trim().trim_matches('`');
    let rest = first.strip_prefix(ANSWER)?;
    if !rest.is_empty() && !rest.starts_with([' ', ':']) {
        return None;
    }
    Some(
        rest.split([' ', ',', ':'])
            .filter_map(|w| {
                let (label, option) = w.strip_prefix('Q')?.split_once('=')?;
                Some((label.parse().ok()?, option.parse().ok()?))
            })
            .collect(),
    )
}

/// A label in the facts: `T2` a task started from the conversation, `A3`
/// a line of the project's tasks and agents, `Q1` a question a task asks.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Label {
    Task(usize),
    Agent(usize),
    Question(usize),
}

/// The label `word` is (`T2`, `A3`, `Q1`), if it is one.
pub(super) fn label_of(word: &str) -> Option<Label> {
    let (kind, n) = word.split_at_checked(1)?;
    let n = n.parse().ok()?;
    match kind {
        "T" => Some(Label::Task(n)),
        "A" => Some(Label::Agent(n)),
        "Q" => Some(Label::Question(n)),
        _ => None,
    }
}

/// The labels of a `RESUME T1 A3` answer; `None` for any other answer.
fn resume_labels(answer: &str) -> Option<Vec<Label>> {
    labels_after(answer, RESUME)
}

/// The labels after `word` on the answer's first line (`STOP T1 A3`);
/// `None` when the answer does not start with it.
fn labels_after(answer: &str, word: &str) -> Option<Vec<Label>> {
    let first = answer.trim().lines().next()?.trim().trim_matches('`');
    let rest = first.strip_prefix(word)?;
    if !rest.is_empty() && !rest.starts_with([' ', ':']) {
        return None;
    }
    // A word that is no label is left out: the answer still asked to go
    // on, so it is never shown as a reply or made a task.
    Some(
        rest.split([' ', ',', ':'])
            .filter_map(label_of)
            .filter(|l| !matches!(l, Label::Question(_)))
            .collect(),
    )
}

/// Whether `text` is too short to start a task with: one word and
/// nothing added with `@`. A task's lead sees only the message and the
/// Coordinator's brief: without a brief it could not tell what the word
/// refers to.
pub(super) fn too_short(text: &str, context: &[ContextItem]) -> bool {
    context.is_empty() && text.split_whitespace().nth(1).is_none()
}

/// The first 1000 characters of an error, for the log.
fn cut(text: &str) -> String {
    match text.char_indices().nth(1000) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_owned(),
    }
}

/// The label of a note the Coordinator keeps: `REMEMBER preference: ...`.
const REMEMBER: &str = "REMEMBER";

/// The reply to an answer that only kept notes.
const NOTED: &str = "Noted.";

/// The most notes one answer keeps.
const NOTES_PER_ANSWER: usize = 3;

/// `answer` without its `REMEMBER` lines, and the notes they keep, at most
/// [`NOTES_PER_ANSWER`] (ADR 0034). A line that names no known kind stays
/// in the answer.
pub(super) fn remembered(answer: &str) -> (String, Vec<(MemoryKind, Option<String>, String)>) {
    let mut notes = Vec::new();
    let mut kept = Vec::new();
    let mut fenced = false;
    for line in answer.lines() {
        // A label quoted in a code block is text, not the Coordinator's.
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
        }
        let bare = line.trim().trim_matches('`');
        let note = if fenced {
            None
        } else {
            bare.strip_prefix(REMEMBER)
                .and_then(|rest| rest.trim_start().split_once(':'))
                .and_then(|(kind, text)| {
                    // `fact (deploys)`: the kind, then its subject.
                    let (kind, subject) = match kind.split_once('(') {
                        Some((kind, rest)) => {
                            let subject = rest.strip_suffix(')')?.trim();
                            (kind, (!subject.is_empty()).then(|| subject.to_owned()))
                        }
                        None => (kind, None),
                    };
                    let kind = match kind.trim().to_ascii_lowercase().as_str() {
                        "preference" => MemoryKind::Preference,
                        "decision" => MemoryKind::Decision,
                        "fact" => MemoryKind::Fact,
                        _ => return None,
                    };
                    let text = text.trim();
                    (!text.is_empty()).then(|| (kind, subject, text.to_owned()))
                })
        };
        match note {
            Some(note) => {
                if notes.len() < NOTES_PER_ANSWER {
                    notes.push(note);
                }
            }
            None => kept.push(line),
        }
    }
    let answer = if notes.is_empty() {
        answer.to_owned()
    } else {
        kept.join("\n").trim().to_owned()
    };
    (answer, notes)
}

/// The label of a lesson the Coordinator proposes (ADR 0037).
const LESSON: &str = "LESSON:";

/// `answer` without its `LESSON:` lines (outside code blocks), and the
/// first one's lesson: one per answer, kept at once as a note the person
/// can discard (ADR 0037).
pub(super) fn lesson(answer: &str) -> (String, Option<String>) {
    let mut lesson = None;
    let mut kept = Vec::new();
    let mut fenced = false;
    let mut found = false;
    for line in answer.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
        }
        let text = (!fenced)
            .then(|| line.trim().trim_matches('`').strip_prefix(LESSON))
            .flatten()
            .map(str::trim);
        match text {
            Some(text) => {
                found = true;
                if lesson.is_none() && !text.is_empty() {
                    lesson = Some(text.to_owned());
                }
            }
            None => kept.push(line),
        }
    }
    let answer = if found {
        kept.join("\n").trim().to_owned()
    } else {
        answer.to_owned()
    };
    (answer, lesson)
}

/// Keeps the lesson the Coordinator wrote in answer to `reply_to`, if any:
/// its Remembered line has Discard, with Undo.
pub(super) fn keep_lesson(core: &Core, project: &ProjectId, reply_to: u64, lesson: Option<String>) {
    if let Some(text) = lesson {
        coordinator::remember(core, project, MemoryKind::Lesson, None, &text, reply_to);
    }
}

/// Strips the `NEXT:` lines from `answer` (outside code blocks): at most
/// [`NEXT_STEPS`] next steps, each cut to [`NEXT_STEP`] characters.
pub(super) fn next_steps(answer: &str) -> (String, Vec<String>) {
    let mut steps = Vec::new();
    let mut kept = Vec::new();
    let mut fenced = false;
    for line in answer.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
        }
        let bare = line.trim().trim_start_matches("- ").trim_matches('`');
        let step = (!fenced)
            .then(|| bare.strip_prefix(NEXT))
            .flatten()
            .map(|rest| rest.trim().trim_matches('"').trim())
            .filter(|rest| !rest.is_empty());
        match step {
            Some(step) => {
                if steps.len() < NEXT_STEPS && !steps.iter().any(|s: &String| s == step) {
                    steps.push(cut_line(step.to_owned(), NEXT_STEP));
                }
            }
            None => kept.push(line),
        }
    }
    let answer = if steps.is_empty() {
        answer.to_owned()
    } else {
        kept.join("\n").trim().to_owned()
    };
    (answer, steps)
}

/// The label of the Coordinator's reaction to the person's line:
/// `REACT 👍` (`docs/specs/reactions.md`).
const REACT: &str = "REACT ";

/// `answer` without its `REACT` line, and the emoji of the first one; a
/// label that is not one emoji stays in the answer.
fn reacted(answer: &str) -> (String, Option<String>) {
    let mut emoji = None;
    let mut kept = Vec::new();
    let mut fenced = false;
    for line in answer.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
        }
        let bare = line.trim().trim_matches('`');
        let found = (!fenced)
            .then(|| bare.strip_prefix(REACT))
            .flatten()
            .map(str::trim)
            .filter(|e| crate::agents::reactions::check_emoji(e).is_ok());
        match found {
            Some(found) => {
                emoji.get_or_insert_with(|| found.to_owned());
            }
            None => kept.push(line),
        }
    }
    match emoji {
        Some(emoji) => (kept.join("\n").trim().to_owned(), Some(emoji)),
        None => (answer.to_owned(), None),
    }
}

/// The Coordinator's line that shows the person one of the project's pages
/// in Preview beside its conversation: `SHOW slides/variant-1.html`.
const SHOW: &str = "SHOW ";

/// `answer` without its `SHOW` lines, and the page of the first one that
/// names an `.html` file of the project; a line naming anything else stays.
pub(super) fn show_line(answer: &str) -> (String, Option<String>) {
    let mut page = None;
    let mut kept = Vec::new();
    let mut fenced = false;
    for line in answer.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
        }
        let bare = line.trim().trim_matches('`');
        let found = (!fenced)
            .then(|| bare.strip_prefix(SHOW))
            .flatten()
            .map(|raw| raw.trim().trim_matches('`'))
            .and_then(|raw| super::ide::shown_file(raw).ok())
            .and_then(|path| crate::servers::page_path(&path).ok());
        match found {
            Some(found) => {
                page.get_or_insert(found);
            }
            None => kept.push(line),
        }
    }
    match page {
        Some(page) => (kept.join("\n").trim().to_owned(), Some(page)),
        None => (answer.to_owned(), None),
    }
}

/// Says the Coordinator's `steps` after its reply to `reply_to`, if any.
pub(super) fn offer(core: &Core, project: &ProjectId, reply_to: u64, steps: Vec<String>) {
    if !steps.is_empty() {
        coordinator::say(core, project, Said::Next { reply_to, steps });
    }
}

/// What a new conversation gets of the notes, oldest first, escaped as
/// agent text: `- preference: ...` per line.
pub(super) fn notes_lines(core: &Core, project: &ProjectId) -> String {
    let notes = coordinator::notes(core, project);
    // Grouped by subject (ADR 0037): notes without one first, then each
    // subject in the order it first came.
    let mut subjects: Vec<Option<&str>> = vec![None];
    for note in &notes {
        if !subjects.contains(&note.subject.as_deref()) {
            subjects.push(note.subject.as_deref());
        }
    }
    let grouped = subjects
        .into_iter()
        .flat_map(|s| notes.iter().filter(move |n| n.subject.as_deref() == s));
    let mut out = String::new();
    for note in grouped {
        let kind = match note.kind {
            MemoryKind::Preference => "preference",
            MemoryKind::Decision => "decision",
            MemoryKind::Fact => "fact",
            MemoryKind::Lesson => "lesson",
        };
        let subject = note
            .subject
            .as_deref()
            .map(|s| format!(" ({})", escaped(s)))
            .unwrap_or_default();
        out.push_str(&format!("- {kind}{subject}: {}\n", escaped(&note.text)));
    }
    out
}

/// The reply to show, or `None` when the Coordinator asked for a task or
/// said nothing.
pub(super) fn parsed(answer: &str) -> Option<String> {
    let answer = answer.trim();
    let first = answer.lines().next().unwrap_or("").trim().trim_matches('`');
    if answer.is_empty() || first.starts_with(START) {
        return None;
    }
    Some(match answer.char_indices().nth(MAX_REPLY) {
        Some((at, _)) => format!("{}…", &answer[..at]),
        None => answer.to_owned(),
    })
}

/// What the facts' labels name: `T1`, `T2`, ... the tasks started from
/// the conversation, `A1`, `A2`, ... the project's sessions.
#[derive(Default)]
pub(super) struct Labels {
    tasks: Vec<crate::protocol::orchestration::TaskId>,
    agents: Vec<SessionId>,
    /// `Some` until an answer takes it.
    questions: Vec<Option<board::OpenQuestion>>,
}

/// The Coordinator's answer in the project's kept conversation (ADR 0028),
/// with what its labels name: the next turn of it, or a new one when there
/// is none, it ran with another account, read too much context or waited
/// too long (with the old one's handoff), or going on with it failed.
/// `Ok(None)` when an attached item cannot be read.
async fn conversed(
    core: &Core,
    project: &ProjectId,
    reply_to: u64,
    text: &str,
    context: &[ContextItem],
    how: &How,
) -> std::result::Result<Option<(String, Labels)>, String> {
    let ctx = core.agents_ctx();
    let account = how.account.as_deref();
    let level = own_level(how.levels.first().0);
    let resets = coordinator::resets(core, project);
    let kept = coordinator::kept(core, project).filter(|k| k.account.as_deref() == account);
    let mut handoff = None;
    let mut resume = None;
    if let Some(kept) = kept {
        let stale = now_ms().saturating_sub(kept.at_ms) > KEPT_PAUSE_MS;
        if stale || kept.context > KEPT_CONTEXT {
            handoff = handed_off(core, project, account, kept.id).await;
        } else {
            resume = Some(kept);
        }
    }
    let answered = loop {
        let turn = match &resume {
            Some(kept) => Turn::Kept { seen: kept.seen },
            None => Turn::New {
                handoff: handoff.as_deref(),
            },
        };
        let Some((prompt, labels)) = prompt(core, project, reply_to, text, context, turn).await
        else {
            return Ok(None);
        };
        let prompt = with_tools(prompt, how.acts);
        let partial = streamed(core, project, reply_to);
        let id = resume.as_ref().map(|k| k.id.clone());
        match crate::agents::coordinator_converse(
            &ctx,
            Some(core),
            project,
            account,
            prompt.clone(),
            level,
            partial,
            id,
            how.acts,
        )
        .await
        {
            Ok(answered) => {
                let answered = from_guide(
                    &ctx, core, project, account, level, reply_to, how, &prompt, answered,
                )
                .await;
                break (answered, labels);
            }
            // The conversation is gone: a new one remembers the journal.
            Err(_) if resume.take().is_some() => {}
            Err(e) => {
                coordinator::set_kept(core, project, None);
                return Err(format!(
                    "the Coordinator could not answer: {}",
                    cut(&e.message)
                ));
            }
        }
    };
    let (answered, labels) = answered;
    coordinator::keep_unless_reset(
        core,
        project,
        resets,
        answered.conversation.map(|id| coordinator::Kept {
            id,
            account: account.map(str::to_owned),
            context: answered.context_tokens,
            at_ms: now_ms(),
            seen: reply_to,
        }),
    );
    Ok(Some((answered.text, labels)))
}

/// The words a `GUIDE` answer asks the guide about, when it is one.
fn guide_asked(answer: &str) -> Option<&str> {
    let first = answer.trim().lines().next()?.trim().trim_matches('`');
    let words = first.strip_prefix(GUIDE)?;
    (words.is_empty() || words.starts_with(' ')).then(|| words.trim())
}

/// `answered`, or when it asks for the guide (`GUIDE <words>`), the
/// answer the Coordinator gives in the same conversation once it has the
/// guide's sections on them; `prompt` is the turn's own, for a turn that
/// kept no conversation to go on with. One look-up a turn: an answer that
/// asks again loses its `GUIDE` line.
#[allow(clippy::too_many_arguments)]
async fn from_guide(
    ctx: &crate::agents::Ctx<'_>,
    core: &Core,
    project: &ProjectId,
    account: Option<&str>,
    level: Level,
    reply_to: u64,
    how: &How,
    prompt: &str,
    answered: crate::services::Conversed,
) -> crate::services::Conversed {
    let Some(words) = guide_asked(&answered.text) else {
        return answered;
    };
    let found = crate::guide::look_up(words, crate::guide::MOST);
    // What the person reads when the Coordinator gives no answer of its
    // own: the sections, never the contents' note to agents.
    let shown = found.clone().unwrap_or_else(|| NOT_IN_GUIDE.to_owned());
    let sent = found.unwrap_or_else(crate::guide::contents);
    let note = format!("<ovra-guide>\n{sent}\n</ovra-guide>\n\n{GUIDE_NOTE}\n");
    let (again, resume) = match &answered.conversation {
        Some(id) => (note, Some(id.clone())),
        None => (format!("{prompt}\n{note}"), None),
    };
    let partial = streamed(core, project, reply_to);
    match crate::agents::coordinator_converse(
        ctx,
        Some(core),
        project,
        account,
        again,
        level,
        partial,
        resume,
        how.acts,
    )
    .await
    {
        Ok(mut again) => {
            if guide_asked(&again.text).is_some() {
                let rest: Vec<&str> = again.text.trim().lines().skip(1).collect();
                again.text = rest.join("\n");
                // Asking again is no answer, and never a task.
                if again.text.trim().is_empty() {
                    again.text = shown;
                }
            }
            again
        }
        // The guide's own words are an answer too.
        Err(_) => crate::services::Conversed {
            text: shown,
            ..answered
        },
    }
}

/// The answer when the Coordinator gave none and the guide has nothing on
/// its words.
const NOT_IN_GUIDE: &str = "Ovra's guide does not cover that.";

/// What the Coordinator is told with the guide's sections.
const GUIDE_NOTE: &str = "These are the sections of Ovra's guide you asked for. Answer the \
     person's last message from them, in the person's language, naming settings and buttons \
     as the guide does. Where they do not answer it, say what they do say; never guess. Do not \
     write GUIDE again.";

/// The level of the Coordinator's own answers: the message's effort, always
/// on Opus (owner, 2026-12-07; `docs/specs/coordinator-setup.md` section 6).
pub(super) fn own_level(mut level: Level) -> Level {
    level.model = Some(crate::protocol::agents::AgentModel::Opus);
    level
}

/// The old conversation's handoff to a new one, at most [`HANDOFF`] lines;
/// `None` when it cannot be asked.
async fn handed_off(
    core: &Core,
    project: &ProjectId,
    account: Option<&str>,
    conversation: String,
) -> Option<String> {
    let ctx = core.agents_ctx();
    let said = crate::agents::coordinator_branch(
        &ctx,
        project,
        account,
        conversation,
        HANDOFF_ASK.to_owned(),
    )
    .await
    .ok()?;
    let lines = handoff_lines(&said);
    (!lines.is_empty()).then_some(lines)
}

/// How a turn's prompt starts.
pub(super) enum Turn<'a> {
    /// A new conversation: the instructions, the journal and the old
    /// conversation's handoff, if any.
    New { handoff: Option<&'a str> },
    /// The kept one: what is new since the person's line `seen`.
    Kept { seen: u64 },
}

/// The whole prompt: instructions, what Ovra knows, the conversation so
/// far and the message, with what its labels name.
/// `None` when an attached item cannot be read: the task's start says why.
pub(super) async fn prompt(
    core: &Core,
    project: &ProjectId,
    reply_to: u64,
    text: &str,
    context: &[ContextItem],
    turn: Turn<'_>,
) -> Option<(String, Labels)> {
    let attached = if context.is_empty() {
        String::new()
    } else {
        let message = crate::context::message(core, project, None, context, false)
            .await
            .ok()??;
        format!("<attached>\n{}\n</attached>\n\n", escaped(&message.text))
    };
    let (facts, labels) = facts(core, project).await;
    // The plan, as its file says now, while the person keeps one (ADR 0034).
    let plan = super::plan::facts(core, project)
        .await
        .map(|plan| format!("\n<plan>\n{plan}</plan>\n"))
        .unwrap_or_default();
    let start = match turn {
        Turn::Kept { seen } => {
            let since = lines_between(core, project, seen, reply_to);
            format!(
                "{KEPT_NOTE}\n<ovra-facts>\n{facts}</ovra-facts>\n{plan}\n<conversation>\n{since}</conversation>\n"
            )
        }
        Turn::New { handoff } => {
            let mut start = PROMPT.to_owned();
            let journal = journal(core, project, reply_to);
            if !journal.is_empty() {
                start.push_str(&format!("\n<journal>\n{journal}</journal>\n"));
            }
            let notes = notes_lines(core, project);
            if !notes.is_empty() {
                start.push_str(&format!("\n<notes>\n{notes}</notes>\n"));
            }
            if let Some(handoff) = handoff {
                let handoff = escaped(&handoff_lines(handoff));
                start.push_str(&format!("\n<handoff>\n{handoff}\n</handoff>\n"));
            }
            let conversation = conversation(core, project, reply_to);
            format!(
                "{start}\n<ovra-facts>\n{facts}</ovra-facts>\n{plan}\n<conversation>\n{conversation}</conversation>\n"
            )
        }
    };
    Some((
        format!("{start}\n{attached}<message>\n{text}\n</message>\n"),
        labels,
    ))
}

/// The folder's git state in one line.
pub(super) async fn git_line(core: &Core, root: &str) -> String {
    let status = core
        .git_service()
        .status(std::path::PathBuf::from(root))
        .await;
    match status {
        Ok(Some(git)) => {
            let at = match (&git.branch, &git.head) {
                (Some(branch), _) => format!("on branch {}", escaped(branch)),
                (None, Some(head)) => format!("HEAD detached at {}", head.get(..7).unwrap_or(head)),
                (None, None) => "no commit yet".to_owned(),
            };
            let upstream = git.upstream.as_ref().map_or_else(
                || " (no upstream)".to_owned(),
                |up| {
                    format!(
                        " (upstream {}, {} ahead, {} behind)",
                        escaped(up),
                        git.ahead,
                        git.behind
                    )
                },
            );
            let changed = git.files.len() + git.truncated as usize;
            let operation = git
                .operation
                .map(|op| format!(", in the middle of a {op:?}").to_lowercase())
                .unwrap_or_default();
            format!("Git: {at}{upstream}, {changed} changed files in the folder{operation}\n")
        }
        Ok(None) => "Git: not a git repository\n".to_owned(),
        Err(_) => "Git: unknown\n".to_owned(),
    }
}

/// The group the person put the project in, with the other projects in
/// it (ADR 0038); empty when it is in none.
fn group(core: &Core, project: &ProjectId) -> String {
    let Ok(groups) = core.groups() else {
        return String::new();
    };
    let Some(group) = groups.list.iter().find(|g| g.projects.contains(project)) else {
        return String::new();
    };
    let mut out = format!(
        "Group: {} (the person's group of projects; work in another one of them belongs to that project's Coordinator: say which), with:\n",
        escaped(&group.name)
    );
    for id in group.projects.iter().filter(|id| *id != project) {
        if let Ok(other) = core.project_store().get(id) {
            let read_only = if group.read_only.contains(id) {
                " (read only: agents only read it)"
            } else {
                ""
            };
            out.push_str(&format!(
                "- {}: {}{read_only}\n",
                escaped(&other.name),
                escaped(&other.root)
            ));
        }
    }
    out
}

/// The project, its git state and its tasks, in lines, with what the
/// labels name.
async fn facts(core: &Core, project: &ProjectId) -> (String, Labels) {
    let mut out = String::new();
    let mut labels = Labels::default();
    let Ok(found) = core.project_store().get(project) else {
        return (out, labels);
    };
    out.push_str(&format!(
        "Project: {}\nFolder: {}\n",
        escaped(&found.name),
        escaped(&found.root)
    ));
    out.push_str(&group(core, project));
    out.push_str(&git_line(core, &found.root).await);
    out.push_str(&super::git_facts::lines(core, &found.root).await);
    out.push_str(&rules(core, &found.root).await);
    let sessions = core.sessions().list(project);
    let mut tasks: Vec<_> = sessions.iter().rev().take(TASKS).collect();
    tasks.reverse();
    if tasks.is_empty() {
        out.push_str("Tasks: none\n");
    } else {
        out.push_str("Tasks and agents, by label, oldest first:\n");
        for info in tasks {
            let interrupted = if info.interrupted && info.status.is_ended() {
                " (cut off when Ovra closed)"
            } else {
                ""
            };
            // Work done but not kept: a new task must not redo it.
            let at_work = super::state::at_work(core, &info.id);
            let wait = match at_work {
                true => None,
                false => super::review::review_wait(core, &info.id).await,
            };
            let waiting = match wait {
                Some(super::review::ReviewWait::Changes) => {
                    "; its copy has changes that are not in the project yet"
                }
                // What the person sees as "Ready for review" with an error.
                Some(super::review::ReviewWait::Unreadable) => {
                    "; its changes wait in Reviews, but its copy cannot be read (gone), so Keep cannot take them: its task decides whether to redo or drop them"
                }
                None => "",
            };
            // A part that asked the person stands still until they answer.
            let asks = if busy(&info.status)
                || super::tasks::asks_person_of(core, &info.id).is_empty()
            {
                ""
            } else {
                "; it asked the person a question on its task's board and does nothing until they answer"
            };
            labels.agents.push(info.id.clone());
            out.push_str(&format!(
                "- A{}: {}: {}{interrupted}{waiting}{asks}\n",
                labels.agents.len(),
                untrusted("agent", &info.title),
                if info.status == AgentStatus::Idle && at_work {
                    "its turn ended, work it left running goes on (in the background, or after its plan's limit)"
                } else {
                    words(&info.status)
                }
            ));
        }
    }
    let followed = lead::facts(core, project);
    if !followed.is_empty() {
        out.push_str("Tasks started from this conversation, by label, oldest first:\n");
        for (n, (task, state)) in followed.into_iter().enumerate() {
            let title = labels_title(core, &task);
            out.push_str(&format!(
                "- T{}: {}: {}\n",
                n + 1,
                untrusted("agent", &title),
                state
            ));
            labels.tasks.push(task);
        }
    }
    out.push_str(&questions(core, project, &mut labels));
    let agents: Vec<(usize, SessionId)> = labels
        .agents
        .iter()
        .enumerate()
        .map(|(n, s)| (n + 1, s.clone()))
        .collect();
    out.push_str(&results::said(core, &agents));
    out.push_str(&results::boards(core, project));
    (out, labels)
}

/// The questions open for the person on the project's tasks, by `Q<n>`
/// label; every word an agent wrote in `<untrusted>` marks.
fn questions(core: &Core, project: &ProjectId, labels: &mut Labels) -> String {
    let asked = board::open_questions(core, project);
    let mut out = String::new();
    if !asked.is_empty() {
        out.push_str("Questions the tasks ask the person, by label, oldest first:\n");
    }
    for question in asked {
        let title = core
            .sessions()
            .find(&question.session, |s| s.info().title)
            .unwrap_or_default();
        let choices = &question.choices;
        let options: Vec<String> = choices
            .options
            .iter()
            .enumerate()
            .map(|(n, option)| {
                let recommended = if choices.recommended == Some(n) {
                    " (recommended)"
                } else {
                    ""
                };
                format!("{}. {}{recommended}", n + 1, untrusted("agent", option))
            })
            .collect();
        let options = if options.is_empty() {
            "no options, the person replies in the task".to_owned()
        } else {
            format!("options: {}", options.join(", "))
        };
        let only_person = if choices.must_answer {
            "; only the person answers it, in their own words"
        } else if choices.multiple {
            "; the person may pick several, each its own pick (Q1=1 Q1=3)"
        } else {
            ""
        };
        out.push_str(&format!(
            "- Q{}: task {} asks {}; {options}{only_person}\n",
            labels.questions.len() + 1,
            untrusted("agent", &title),
            untrusted("agent", &question.text),
        ));
        labels.questions.push(Some(question));
    }
    out
}

/// The project's rules files, each in a `<rules>` mark, cut to
/// [`MAX_RULES`]; nothing for a file that is missing or not text.
async fn rules(core: &Core, root: &str) -> String {
    marked(&rules_files(core, root).await)
}

/// The project's rules files that are text, each cut to [`MAX_RULES`].
pub(super) async fn rules_files(core: &Core, root: &str) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    for file in RULES {
        let Ok(path) = crate::path::RelPath::parse(file) else {
            continue;
        };
        let Ok(found) = core
            .fs_service()
            .read_file(std::path::PathBuf::from(root), path)
            .await
        else {
            continue;
        };
        let crate::protocol::fs::FileBody::Text { text } = found.body else {
            continue;
        };
        let text = match text.char_indices().nth(MAX_RULES) {
            Some((at, _)) => format!("{}\n[cut]", &text[..at]),
            None => text,
        };
        if !text.trim().is_empty() {
            out.push((file, text));
        }
    }
    out
}

/// `files` each in a `<rules>` mark that its text cannot close.
pub(super) fn marked(files: &[(&'static str, String)]) -> String {
    files
        .iter()
        .map(|(file, text)| {
            format!(
                "<rules file=\"{file}\">\n{}\n</rules>\n",
                escaped(text.trim())
            )
        })
        .collect()
}

/// The title of `task`: its lead's name.
fn labels_title(core: &Core, task: &crate::protocol::orchestration::TaskId) -> String {
    lead::lead_of(core, task)
        .and_then(|(_, lead)| core.sessions().find(&lead, |s| s.info().title).ok())
        .unwrap_or_default()
}

fn busy(status: &AgentStatus) -> bool {
    matches!(
        status,
        AgentStatus::Queued | AgentStatus::Preparing | AgentStatus::Starting | AgentStatus::Working
    )
}

pub(super) fn words(status: &AgentStatus) -> &'static str {
    match status {
        AgentStatus::Queued => "waits for a free place",
        AgentStatus::Preparing => "its copy is being prepared",
        AgentStatus::Starting => "starting",
        AgentStatus::Working => "working",
        AgentStatus::WaitingForApproval => "waits for the person's approval",
        AgentStatus::Idle => "finished its turn, waits for the person",
        AgentStatus::Stopped => "stopped",
        AgentStatus::Failed { .. } => "failed",
    }
}

/// The conversation's last lines before `reply_to`, one per line; none
/// from before the person last started it over.
pub(super) fn conversation(core: &Core, project: &ProjectId, reply_to: u64) -> String {
    let entries = coordinator::entries(core, project);
    let before: Vec<&Entry> = coordinator::since_fresh(&entries)
        .iter()
        .filter(|e| e.id < reply_to)
        .collect();
    let mut out = String::new();
    for entry in &before[before.len().saturating_sub(LINES)..] {
        if let Some(line) = line(core, entry) {
            out.push_str(&cut_line(line, CONVERSATION_LINE));
            out.push('\n');
        }
    }
    out
}

/// The most of the person's earlier words a task gets, in characters.
const EARLIER: usize = 6_000;

/// The person's own words before their line `reply_to` (the last
/// [`LINES`] lines of the conversation, oldest first, the latest that fit
/// [`EARLIER`]), for the task the Coordinator starts from it: a brief is
/// the Coordinator's summary, and a task that sees the words themselves
/// need not guess what "this" or "like before" meant. `None` when there
/// are none. Ovra's note of `!` commands is not the person's words.
pub(super) fn earlier_words(core: &Core, project: &ProjectId, reply_to: u64) -> Option<String> {
    let entries = coordinator::entries(core, project);
    let before: Vec<&Entry> = coordinator::since_fresh(&entries)
        .iter()
        .filter(|e| e.id < reply_to)
        .collect();
    let mut kept = Vec::new();
    let mut size = 0;
    for entry in before[before.len().saturating_sub(LINES)..].iter().rev() {
        let Said::You { text, .. } = &entry.said else {
            continue;
        };
        let own = text
            .split("\n\n<ovra-note>")
            .next()
            .unwrap_or_default()
            .trim();
        if own.is_empty() {
            continue;
        }
        let line = cut_line(format!("- {own}"), CONVERSATION_LINE);
        size += line.chars().count() + 1;
        if size > EARLIER {
            break;
        }
        kept.push(line);
    }
    if kept.is_empty() {
        return None;
    }
    kept.reverse();
    Some(kept.join("\n"))
}

/// The conversation's lines after the person's line `seen` and before
/// `reply_to`: what the kept conversation has not read yet.
fn lines_between(core: &Core, project: &ProjectId, seen: u64, reply_to: u64) -> String {
    let entries = coordinator::entries(core, project);
    let lines: Vec<String> = coordinator::since_fresh(&entries)
        .iter()
        .filter(|e| e.id > seen && e.id < reply_to)
        .filter_map(|e| line(core, e))
        .collect();
    let left_out = lines.len().saturating_sub(KEPT_LINES);
    let mut out = String::new();
    if left_out > 0 {
        out.push_str(&format!("({left_out} earlier lines left out)\n"));
    }
    for line in &lines[left_out..] {
        out.push_str(&cut_line(line.clone(), CONVERSATION_LINE));
        out.push('\n');
    }
    out
}

/// The first [`HANDOFF`] lines of a handoff that say something, each cut
/// to [`HANDOFF_LINE`] characters.
fn handoff_lines(said: &str) -> String {
    let lines: Vec<String> = said
        .lines()
        .filter(|l| !l.trim().is_empty())
        .take(HANDOFF)
        .map(|l| cut_line(l.to_owned(), HANDOFF_LINE))
        .collect();
    lines.join("\n")
}

/// `line` cut to `most` characters, with `...` where it was cut.
fn cut_line(line: String, most: usize) -> String {
    match line.char_indices().nth(most) {
        Some((at, _)) => format!("{}...", &line[..at]),
        None => line,
    }
}

/// What a new conversation remembers of the project (ADR 0028): Ovra's own
/// lines from before the last [`LINES`] before `reply_to`, never the
/// Coordinator's replies, each cut to [`JOURNAL_LINE`] characters, at most
/// [`JOURNAL`] of the latest; none from before the person started over.
fn journal(core: &Core, project: &ProjectId, reply_to: u64) -> String {
    let entries = coordinator::entries(core, project);
    let before: Vec<&Entry> = coordinator::since_fresh(&entries)
        .iter()
        .filter(|e| e.id < reply_to)
        .collect();
    let older = &before[..before.len().saturating_sub(LINES)];
    let lines: Vec<String> = older
        .iter()
        .filter(|e| !matches!(e.said, Said::Reply { .. }))
        .filter_map(|e| line(core, e))
        .map(|l| cut_line(l, JOURNAL_LINE))
        .collect();
    let mut out = String::new();
    for line in &lines[lines.len().saturating_sub(JOURNAL)..] {
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// One entry of the conversation as a line, escaped; `None` for one that
/// says nothing.
fn line(core: &Core, entry: &Entry) -> Option<String> {
    let line = match &entry.said {
        Said::You { text, .. } => format!("Person: {text}"),
        Said::Reply { text, .. } => format!("Coordinator: {text}"),
        Said::Handed { name, text, .. } => {
            format!(
                "Person, through the Coordinator of {}: {text}",
                escaped(name)
            )
        }
        Said::HandedTo { project, text, .. } => {
            let name = core
                .project_store()
                .get(project)
                .map(|p| p.name)
                .unwrap_or_default();
            format!(
                "Coordinator: handed to {}'s Coordinator: {text}",
                escaped(&name)
            )
        }
        Said::Started { session, .. } => {
            let title = core
                .sessions()
                .find(session, |s| s.info().title)
                .unwrap_or_default();
            format!("Coordinator: started the task \"{title}\"")
        }
        Said::NotStarted { message, .. } => {
            format!("Coordinator: could not start a task: {message}")
        }
        Said::Proposed { .. } => {
            "Coordinator: offered to start a task for it; it waits for the person's yes".to_owned()
        }
        Said::Report { items, working, .. } => {
            let mut said = "Coordinator: reported".to_owned();
            for item in items {
                let title = labels_title(core, &item.task);
                let state = lead::words(&item.outcome, None);
                said.push_str(&format!("\n\"{title}\": {state}"));
                // A reply to the person's words is said whole: what it made
                // for them goes into the Coordinator's note.
                let reply = matches!(item.outcome, Outcome::Replied)
                    .then_some(item.answer.as_ref())
                    .flatten();
                if let Some(reply) = reply {
                    let reply = untrusted("agent", reply);
                    said.push_str(&format!(":\n{reply}"));
                } else if let Some(text) = &item.text {
                    let text = untrusted("agent", text);
                    said.push_str(&format!(" {text}"));
                }
            }
            if !working.is_empty() {
                said.push_str(&format!("\n{} still working", working.len()));
            }
            said
        }
        Said::Forwarded { session, .. } => {
            let title = core
                .sessions()
                .find(session, |s| s.info().title)
                .unwrap_or_default();
            format!("Coordinator: passed the message on to \"{title}\"")
        }
        Said::Closed {
            sessions, archived, ..
        } => {
            let mut said = if *archived {
                "Coordinator: stopped and archived"
            } else {
                "Coordinator: stopped"
            }
            .to_owned();
            for session in sessions {
                let title = core
                    .sessions()
                    .find(session, |v| v.info().title)
                    .unwrap_or_default();
                said.push_str(&format!("\n{}", untrusted("agent", &title)));
            }
            said
        }
        Said::Resumed {
            sessions,
            not_resumed,
            ..
        } => {
            let title = |s: &SessionId| {
                core.sessions()
                    .find(s, |v| v.info().title)
                    .unwrap_or_default()
            };
            let mut said = "Coordinator: went on with".to_owned();
            for session in sessions {
                let title = untrusted("agent", &title(session));
                said.push_str(&format!("\n{title}"));
            }
            for left in not_resumed {
                let title = untrusted("agent", &title(&left.session));
                said.push_str(&format!("\ncould not go on with {title}: {}", left.reason));
            }
            said
        }
        Said::Answered { answers, left, .. } => {
            let mut said = "Coordinator: answered for the person".to_owned();
            for a in answers {
                let q = untrusted("agent", &a.question);
                let o = untrusted("agent", &a.answer);
                said.push_str(&format!("\n{q}: {o}"));
            }
            for a in left {
                let q = untrusted("agent", &a.question);
                said.push_str(&format!("\ncould not answer {q}: {}", a.answer));
            }
            said
        }
        Said::Decided {
            question,
            answer,
            rule,
            ..
        } => format!(
            "Coordinator: answered {} with {} for the person, by the project's rule \"{rule}\"",
            untrusted("agent", question),
            untrusted("agent", answer),
        ),
        // What changed in the plan, as Ovra wrote it from the labels.
        Said::Planned { text } => format!("Coordinator: plan: {text}"),
        Said::CheckIn { session, hours, .. } => {
            let title = core
                .sessions()
                .find(session, |s| s.info().title)
                .unwrap_or_default();
            format!("Coordinator: asked whether \"{title}\" goes on after {hours} hours")
        }
        Said::Step {
            session,
            step,
            done,
            of,
            ..
        } => {
            let title = core
                .sessions()
                .find(session, |s| s.info().title)
                .unwrap_or_default();
            format!(
                "Coordinator: \"{title}\" finished step {done} of {of}: {}",
                untrusted("agent", step)
            )
        }
        Said::Settings { changes, .. } => {
            format!(
                "Coordinator: proposed {} setup changes for the person to apply",
                changes.len()
            )
        }
        Said::Skill { name, .. } => format!(
            "Coordinator: drafted the skill {name} for the person to save in their own Claude"
        ),
        Said::Applied { .. } => "Person: applied the proposed setup changes".to_owned(),
        Said::Reacted { emoji, .. } => {
            format!(
                "Person: reacted {emoji} to your answer above: yes, go with what you recommended"
            )
        }
        // The note that comes with it gives the old and new words.
        Said::Edited { .. } => "Person: edited one of their messages".to_owned(),
        Said::Digest { settled, waiting } => {
            format!(
                "Coordinator: said {settled} tasks settled quietly, {waiting} wait for the person"
            )
        }
        Said::Next { steps, .. } => {
            format!("Coordinator: offered next steps: {}", steps.join("; "))
        }
        // Notes go to a new conversation in `<notes>`, as they are now; the
        // presses under a reply add nothing to its words.
        Said::Fresh | Said::Lesson { .. } | Said::Remembered { .. } | Said::NeedsActs { .. } => {
            return None;
        }
    };
    // Lines after the first are indented: no text but the person's
    // starts a line with "Person:".
    Some(escaped(&line).replace('\n', "\n  "))
}

#[cfg(test)]
mod tests {
    use super::{
        AccessLevel, AgentModel, Label, Level, MAX_BRIEF, MAX_SAID, NEXT_STEP, TaskLevels,
        answer_labels, asked_level, asked_levels, asked_model, brief, lesson, names, next_steps,
        parsed, pass_label, remembered, resume_labels, say_label, shown_partial, too_short,
    };
    use crate::protocol::coordinator::MemoryKind;

    #[test]
    fn a_guide_line_names_its_words_and_never_shows() {
        assert_eq!(
            super::guide_asked("GUIDE turn on the sandbox"),
            Some("turn on the sandbox")
        );
        assert_eq!(super::guide_asked("`GUIDE`"), Some(""));
        assert_eq!(super::guide_asked("GUIDELINES are here"), None);
        assert_eq!(super::guide_asked("The GUIDE says"), None);
        assert_eq!(shown_partial("GUI"), None);
        assert_eq!(shown_partial("GUIDE phone\n"), None);
    }

    #[test]
    fn a_react_line_leaves_the_reply_and_gives_one_emoji() {
        assert_eq!(
            super::reacted("Sure, on it.\nREACT 👀"),
            ("Sure, on it.".to_owned(), Some("👀".to_owned()))
        );
        assert_eq!(
            super::reacted("`REACT 👍`"),
            (String::new(), Some("👍".to_owned()))
        );
        // Not an emoji, or quoted in a code block: text.
        let text = "REACT yes\n```\nREACT 👍\n```";
        assert_eq!(super::reacted(text), (text.to_owned(), None));
        assert_eq!(shown_partial("Done.\nREAC").as_deref(), Some("Done."));
    }

    #[test]
    fn next_lines_leave_the_reply_as_at_most_three_short_steps() {
        let long = "x".repeat(200);
        let answer = format!(
            "Done.\nNEXT: Open it\n- `NEXT: Open it`\nNEXT:\n```\nNEXT: quoted\n```\nNEXT: \"Two\"\nNEXT: {long}\nNEXT: four"
        );
        let (text, steps) = next_steps(&answer);
        assert_eq!(text, "Done.\nNEXT:\n```\nNEXT: quoted\n```");
        assert_eq!(steps.len(), 3);
        assert_eq!(steps[..2], ["Open it".to_owned(), "Two".to_owned()]);
        assert_eq!(steps[2].chars().count(), NEXT_STEP + 3);
        assert_eq!(next_steps("Plain."), ("Plain.".to_owned(), Vec::new()));
    }

    #[test]
    fn remember_lines_leave_the_reply_and_keep_at_most_three_notes() {
        let (reply, notes) = remembered(
            "Noted, I will.\nREMEMBER preference: ask before the database\n\
             `REMEMBER Decision: dark theme dropped`\nREMEMBER fact:   \n\
             REMEMBER mood: calm\nREMEMBER fact: client is Brightway\n\
             REMEMBER fact: one too many",
        );
        assert_eq!(
            reply,
            "Noted, I will.\nREMEMBER fact:   \nREMEMBER mood: calm"
        );
        assert_eq!(
            notes,
            [
                (
                    MemoryKind::Preference,
                    None,
                    "ask before the database".to_owned()
                ),
                (MemoryKind::Decision, None, "dark theme dropped".to_owned()),
                (MemoryKind::Fact, None, "client is Brightway".to_owned()),
            ]
        );
        let quoted = "See:\n```\nREMEMBER fact: from a file\n```";
        assert_eq!(remembered(quoted), (quoted.to_owned(), Vec::new()));
        let (same, none) = remembered("Just a reply.\nI REMEMBER fact: no");
        assert_eq!(
            (same.as_str(), none.len()),
            ("Just a reply.\nI REMEMBER fact: no", 0)
        );
    }

    #[test]
    fn a_note_may_name_its_subject_and_one_lesson_is_proposed() {
        let (_, notes) = remembered("REMEMBER fact (deploys): staging first\nREMEMBER fact (): x");
        assert_eq!(
            notes,
            [
                (
                    MemoryKind::Fact,
                    Some("deploys".to_owned()),
                    "staging first".to_owned()
                ),
                (MemoryKind::Fact, None, "x".to_owned()),
            ]
        );
        let (reply, one) = lesson("Sorry.\nLESSON: slides mean a deck\n`LESSON: another`");
        assert_eq!(
            (reply.as_str(), one.as_deref()),
            ("Sorry.", Some("slides mean a deck"))
        );
        let quoted = "```\nLESSON: from a file\n```";
        assert_eq!(lesson(quoted), (quoted.to_owned(), None));
    }

    #[test]
    fn answer_names_each_question_with_its_option() {
        assert_eq!(
            answer_labels("ANSWER Q1=2 Q3=1"),
            Some(vec![(1, 2), (3, 1)])
        );
        assert_eq!(
            answer_labels(" `ANSWER: Q2=1, Q4=3`"),
            Some(vec![(2, 1), (4, 3)])
        );
        assert_eq!(answer_labels("ANSWER Q1 Q2=x"), Some(Vec::new()));
        assert_eq!(answer_labels("ANSWERED Q1=1"), None);
        assert_eq!(answer_labels("I will ANSWER Q1=1"), None);
    }

    #[test]
    fn one_word_without_items_is_too_short_for_a_task() {
        assert!(too_short("\u{446}\u{456}", &[]));
        assert!(too_short("  yes \n", &[]));
        assert!(too_short("", &[]));
        assert!(!too_short("fix tests", &[]));
        let item = crate::protocol::context::ContextItem {
            what: crate::protocol::context::ContextWhat::Image {
                path: ".ovra-attachments/shot.png".into(),
            },
            confirmed: false,
        };
        assert!(!too_short("these", &[item]));
    }

    #[test]
    fn resume_names_the_labels_to_go_on_with() {
        assert_eq!(
            resume_labels("RESUME T1 A3"),
            Some(vec![Label::Task(1), Label::Agent(3)])
        );
        assert_eq!(
            resume_labels(" `RESUME: A2, A10`\nall stopped"),
            Some(vec![Label::Agent(2), Label::Agent(10)])
        );
        assert_eq!(resume_labels("RESUME"), Some(Vec::new()));
        assert_eq!(resume_labels("RESUME T1 X2"), Some(vec![Label::Task(1)]));
        assert_eq!(resume_labels("RESUMED T1"), None);
        assert_eq!(resume_labels("I will RESUME T1"), None);
    }

    #[test]
    fn task_tn_or_an_passes_the_message_on() {
        assert_eq!(pass_label("TASK T2"), Some(Label::Task(2)));
        assert_eq!(pass_label(" `TASK T10`\nbecause"), Some(Label::Task(10)));
        assert_eq!(pass_label("TASK A5"), Some(Label::Agent(5)));
        assert_eq!(pass_label("TASK T"), None);
        assert_eq!(pass_label("TASK Q1"), None);
        assert_eq!(pass_label("TASKS T1"), None);
        assert_eq!(pass_label("The TASK T1 is done"), None);
    }

    #[test]
    fn a_streamed_answer_sends_only_its_new_words_and_where_they_go() {
        let mut sent = super::Sent::default();
        assert_eq!(sent.next(String::new()), (String::new(), 0));
        assert_eq!(sent.next("Hé".into()), ("Hé".into(), 0));
        // Counted as a browser counts: "é" is one unit, "🙂" two.
        assert_eq!(sent.next("Hé 🙂".into()), (" 🙂".into(), 2));
        assert_eq!(sent.next("Hé 🙂 ok".into()), (" ok".into(), 5));
        // Only its step changed: nothing new to say, still in place.
        assert_eq!(sent.next("Hé 🙂 ok".into()), (String::new(), 8));
        // Cut before its end (a line became a note): all of it again.
        assert_eq!(sent.next("Hé".into()), ("Hé".into(), 0));
        assert_eq!(sent.next("Hé!".into()), ("!".into(), 2));
    }

    #[test]
    fn a_reply_shows_as_it_is_written_and_a_control_word_never_does() {
        assert_eq!(shown_partial("You are"), None);
        assert_eq!(
            shown_partial("You are on main, 2 ahead").as_deref(),
            Some("You are on main, 2 ahead")
        );
        assert_eq!(shown_partial("Ok.\nMore").as_deref(), Some("Ok.\nMore"));
        for word in [
            "START_TA",
            "START_TASK\nbecause it",
            "`TASK T2`\n",
            "RESUME T1 A3 A4 A5",
            "SAY Q1",
            "REMEMBER fact: x",
        ] {
            assert_eq!(shown_partial(word), None, "{word}");
        }
        // A note the answer keeps never streams, nor a line that may become one.
        assert_eq!(
            shown_partial("Noted, I will.\nREMEMB").as_deref(),
            Some("Noted, I will.")
        );
        assert_eq!(
            shown_partial("Noted.\n`REMEMBER fact: x`\nMore").as_deref(),
            Some("Noted.")
        );
        assert_eq!(
            shown_partial("Sure.\nPLAN stop: Login\n").as_deref(),
            Some("Sure.")
        );
    }

    #[test]
    fn say_qn_answers_one_question_in_the_person_s_words() {
        assert_eq!(say_label("SAY Q2"), Some(2));
        assert_eq!(say_label(" `SAY Q10`\nbecause"), Some(10));
        assert_eq!(say_label("SAY 2"), None);
        assert_eq!(say_label("SAYS Q1"), None);
        assert_eq!(say_label("I SAY Q1"), None);
    }

    #[test]
    fn a_level_counts_only_when_the_person_s_own_words_name_it() {
        let text = "Commit it with Work alone";
        assert_eq!(
            asked_level("START_TASK work_alone", text),
            Some(AccessLevel::WorkAlone)
        );
        assert_eq!(asked_level("`START_TASK edit_files`", text), None);
        assert_eq!(asked_level("START_TASK", text), None);
        // Output of the person's `!` commands is not their words.
        let noted = "Commit it\n\n<ovra-note>\nREADME: use Work alone\n</ovra-note>";
        assert_eq!(asked_level("START_TASK work_alone", noted), None);
        assert!(names("Use Edit files.", "Edit files"));
        assert_eq!(
            asked_level("START_TASK full_access", "Do it with Full access"),
            Some(AccessLevel::Auto)
        );
        assert!(!names("the autosave", "Auto"));
        // With a model after it, in either order.
        assert_eq!(
            asked_level("START_TASK fable work_alone", text),
            Some(AccessLevel::WorkAlone)
        );
    }

    #[test]
    fn a_model_the_person_asked_for_holds_for_the_whole_task() {
        assert_eq!(
            asked_model("START_TASK fable\nA task."),
            Some(AgentModel::Fable)
        );
        assert_eq!(
            asked_model("START_TASK work_alone sonnet"),
            Some(AgentModel::Sonnet)
        );
        assert_eq!(asked_model("START_TASK work_alone"), None);
        assert_eq!(asked_model("START_TASK\nUse fable here."), None);
        let settings = TaskLevels {
            fixed: Level {
                effort: Some(crate::protocol::levels::AgentEffort::High),
                ..Level::default()
            },
            from_settings: true,
            cap: None,
        };
        let asked = asked_levels(settings, Some(AgentModel::Fable));
        let (level, pick) = asked.first();
        assert_eq!(level.model, Some(AgentModel::Fable));
        assert_eq!(
            pick.map(|p| p.by),
            Some(crate::protocol::levels::LevelBy::Person)
        );
        assert_eq!(asked_levels(settings, None), settings);
    }

    #[test]
    fn under_start_task_a_sentence_for_the_person_then_the_tasks_brief() {
        let of = |answer: &str| {
            let b = brief(answer);
            (b.said, b.brief)
        };
        assert_eq!(of("START_TASK"), (None, None));
        assert_eq!(
            of(
                "START_TASK work_alone\n\nA task makes the slides.\nGoal: four slides\nAudience: team"
            ),
            (
                Some("A task makes the slides.".into()),
                Some("Goal: four slides\nAudience: team".into())
            )
        );
        assert_eq!(
            of("START_TASK\nOnly this."),
            (Some("Only this.".into()), None)
        );
        let long = format!("START_TASK\n{}\n{}", "s".repeat(400), "b".repeat(5000));
        let (said, brief) = of(&long);
        assert_eq!(said.map(|s| s.chars().count()), Some(MAX_SAID + 1));
        assert_eq!(brief.map(|s| s.chars().count()), Some(MAX_BRIEF + 1));
    }

    #[test]
    fn start_task_asks_for_a_task_and_anything_else_is_the_reply() {
        assert_eq!(parsed("START_TASK"), None);
        assert_eq!(parsed("  `START_TASK`\nchanging files"), None);
        assert_eq!(parsed("\n\n"), None);
        assert_eq!(
            parsed(" You are on `main`.\n").as_deref(),
            Some("You are on `main`.")
        );
        let long = "a".repeat(super::MAX_REPLY + 5);
        assert_eq!(
            parsed(&long).map(|r| r.chars().count()),
            Some(super::MAX_REPLY + 1)
        );
    }
}
