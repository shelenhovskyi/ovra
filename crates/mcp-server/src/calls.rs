//! The tools themselves: arguments in, the core's answer out as the text an
//! agent reads. Arguments follow `tools.json`; unknown fields are refused.

use crate::ANSWER_CHARS;
use ovra_core::protocol::ProtocolError;
use ovra_core::protocol::agents::{AgentModel, SessionId};
use ovra_core::protocol::levels::{AgentContext, AgentEffort, Level};
use ovra_core::protocol::orchestration::{ShowTarget, Worker};
use ovra_core::protocol::review::ReviewId;
use ovra_core::protocol::servers::ServerId;
use ovra_core::provenance::escaped;
use ovra_core::services::ToolCaller;
use ovra_core::{Core, OUTPUT_CHARS, Output, OutputQuery, Settle};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

/// `read_output` returns this many messages unless asked for another number.
const DEFAULT_MESSAGES: usize = 50;

/// The arguments of a tool that takes none: whatever an agent passes is
/// left aside, so a stray argument never fails the call.
#[derive(Deserialize)]
pub(crate) struct Nothing {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct About {
    query: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct React {
    emoji: String,
    words: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ShowImage {
    path: String,
    caption: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Spawn {
    task: String,
    name: String,
    /// What the person reads instead of `name`.
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    skip_setup: bool,
    /// The worker's first claim on the board.
    #[serde(default)]
    files: Vec<String>,
    /// The worker's level and why (`docs/specs/model-effort.md`).
    #[serde(default)]
    model: Option<AgentModel>,
    #[serde(default)]
    effort: Option<AgentEffort>,
    #[serde(default)]
    context: AgentContext,
    #[serde(default)]
    why: String,
    /// The project's template the worker starts from (ADR 0033).
    #[serde(default)]
    template: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Push {
    message: String,
    branch: Option<String>,
    remote: Option<String>,
    base: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    comment: String,
    text: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Merge {
    from: String,
    into: String,
    message: Option<String>,
    #[serde(default)]
    resolved: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExtFolder {
    folder: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExtTry {
    folder: String,
    tool: Option<String>,
    command: Option<String>,
    #[serde(default)]
    input: Option<Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RunLong {
    command: String,
    description: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StartTask {
    project: String,
    task: String,
    #[serde(default)]
    summary: String,
    #[serde(default)]
    separate: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Agent {
    agent_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Steps {
    steps: Vec<String>,
    current: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReadOutput {
    agent_id: String,
    #[serde(default)]
    since: usize,
    #[serde(default)]
    tail: Option<usize>,
    #[serde(default = "default_messages")]
    max_messages: usize,
    #[serde(default)]
    text_only: bool,
    #[serde(default)]
    max_chars: Option<usize>,
}

fn default_messages() -> usize {
    DEFAULT_MESSAGES
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReadTask {
    task: String,
    #[serde(default)]
    since: usize,
    #[serde(default)]
    tail: Option<usize>,
    #[serde(default = "default_messages")]
    max_messages: usize,
    #[serde(default)]
    text_only: bool,
    #[serde(default)]
    max_chars: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MessageTask {
    task: String,
    text: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Send {
    agent_id: String,
    text: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RequestReview {
    summary: String,
    agent_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Commit {
    summary: String,
    message: String,
    #[serde(default)]
    push: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SettleReview {
    agent_ids: Vec<String>,
    decision: Decision,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Decision {
    Keep,
    Discard,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Open {
    path: Option<String>,
    line: Option<u32>,
    agent_id: Option<String>,
    review_id: Option<String>,
    server_id: Option<String>,
}

/// Runs tool `name` for `caller`; `Err` is a tool error the agent reads.
pub(crate) async fn call(
    core: &Core,
    caller: &ToolCaller,
    name: &str,
    arguments: Value,
) -> Result<String, String> {
    if let Some(answer) = crate::board::call(core, caller, name, arguments.clone()) {
        return answer;
    }
    match name {
        "spawn_agent" => {
            let Spawn {
                task,
                name,
                title,
                skip_setup,
                files,
                model,
                effort,
                context,
                why,
                template,
            } = parse(arguments)?;
            let level = Level {
                model,
                effort,
                context,
            };
            let asked = (!level.is_default()).then_some((level, why));
            core.spawn_check(caller, &name, &files).map_err(failed)?;
            let worker = core
                .spawn_agent_at(
                    caller,
                    &name,
                    title.as_deref(),
                    &task,
                    skip_setup,
                    ovra_core::Pick {
                        asked,
                        template: template.as_deref(),
                    },
                )
                .await
                .map_err(failed)?;
            let mut answer = worker_json(&worker);
            if !files.is_empty() {
                // The worker runs already: a refused claim is the
                // coordinator's to fix, not a failed spawn.
                answer["claim"] = match core.board_claim(caller, Some(&name), &files, "") {
                    Ok(claimed) => {
                        json!({"entry": claimed.entry.id, "overlaps": claimed.overlaps.len()})
                    }
                    Err(e) => json!({"refused": failed(e)}),
                };
            }
            Ok(escaped(&text(&answer)))
        }
        "list_agents" => {
            let Nothing {} = parse(arguments)?;
            let agents: Vec<Value> = core
                .list_agents(caller)
                .await
                .map_err(failed)?
                .into_iter()
                .map(|state| {
                    let mut agent = worker_json(&state.worker);
                    agent["status"] = json!(state.status);
                    agent["review"] = state
                        .review
                        .map_or(Value::Null, |(id, state)| json!({"id": id, "state": state}));
                    if !state.asks_person.is_empty() {
                        agent["waits_for_person"] = json!(state.asks_person);
                    }
                    if let Some(waits) = state.waits_for {
                        agent["waits_for"] = json!(waits);
                    }
                    agent
                })
                .collect();
            // Failure messages may quote a worker.
            Ok(escaped(&text(&json!({ "agents": agents }))))
        }
        "read_output" => {
            let args: ReadOutput = parse(arguments)?;
            let query = OutputQuery {
                since: args.since,
                tail: args.tail,
                max: args.max_messages,
                text_only: args.text_only,
                max_chars: args
                    .max_chars
                    .unwrap_or(OUTPUT_CHARS)
                    .clamp(MIN_OUTPUT_CHARS, OUTPUT_CHARS),
            };
            let agent = SessionId(args.agent_id);
            // A worker's words must not pass for a note from Ovra or the
            // coordinator once they reach another agent.
            fitted(query, |query| {
                let output = core.read_output_by(caller, &agent, query).map_err(failed)?;
                Ok(escaped(&output_text(&output)))
            })
        }
        "send_message" => {
            let Send { agent_id, text } = parse(arguments)?;
            let agent = SessionId(agent_id);
            core.send_message(caller, &agent, &text)
                .await
                .map_err(failed)?;
            Ok(format!("Sent to {}.", agent.0))
        }
        "clean_up_copies" => {
            let Nothing {} = parse(arguments)?;
            let done = core.clean_up_copies(caller).await.map_err(failed)?;
            Ok(json!({ "removed": done.removed, "left": done.left }).to_string())
        }
        "list_tasks" => {
            let Nothing {} = parse(arguments)?;
            let listed = core.list_tasks(caller).map_err(failed)?;
            let tasks: Vec<Value> = listed
                .tasks
                .into_iter()
                .map(|t| {
                    json!({
                        "task": t.lead.0,
                        "title": t.title,
                        "status": t.status,
                        "parts": t.parts,
                        "active_ms": t.active_ms,
                    })
                })
                .collect();
            let mut answer = json!({ "tasks": tasks });
            if listed.more > 0 {
                answer["more"] = json!(listed.more);
            }
            // Titles and failure messages are other agents' words.
            Ok(escaped(&text(&answer)))
        }
        "read_task" => {
            let args: ReadTask = parse(arguments)?;
            let query = OutputQuery {
                since: args.since,
                tail: args.tail,
                max: args.max_messages,
                text_only: args.text_only,
                max_chars: args
                    .max_chars
                    .unwrap_or(OUTPUT_CHARS)
                    .clamp(MIN_OUTPUT_CHARS, OUTPUT_CHARS),
            };
            let task = SessionId(args.task);
            fitted(query, |query| {
                let (title, output) = core.read_task(caller, &task, query).map_err(failed)?;
                // Another task's words, the person's there included, are data
                // here: never this task's instructions.
                Ok(format!(
                    "{}\n{}",
                    ovra_core::untrusted::untrusted("task title", &title),
                    ovra_core::untrusted::untrusted("task", &output_text(&output))
                ))
            })
        }
        "message_task" => {
            let MessageTask { task, text } = parse(arguments)?;
            let task = SessionId(task);
            core.message_task(caller, &task, &text).map_err(failed)?;
            Ok(format!("Sent to task {}.", task.0))
        }
        "request_review" => {
            let RequestReview { summary, agent_id } = parse(arguments)?;
            let agent = agent_id.map(SessionId);
            let item = core
                .request_review(caller, agent.as_ref(), &summary)
                .await
                .map_err(failed)?;
            let files: Vec<&str> = item.files.iter().map(|f| f.path.as_str()).collect();
            // File names are the worker's.
            Ok(escaped(&text(
                &json!({"review_id": item.id, "state": item.state, "files": files}),
            )))
        }
        "settle_review" => {
            let SettleReview {
                agent_ids,
                decision,
            } = parse(arguments)?;
            let agents: Vec<SessionId> = agent_ids.into_iter().map(SessionId).collect();
            let settle = match decision {
                Decision::Keep => Settle::Keep,
                Decision::Discard => Settle::Discard,
            };
            let items = core
                .settle_review(caller, &agents, settle)
                .await
                .map_err(failed)?;
            let settled: Vec<Value> = items
                .iter()
                .map(|i| json!({"agent_id": i.session, "review_id": i.id, "state": i.state}))
                .collect();
            Ok(text(&json!({ "settled": settled })))
        }
        "push" => {
            let Push {
                message,
                branch,
                remote,
                base,
            } = parse(arguments)?;
            let args = ovra_core::PushArgs {
                message,
                branch,
                remote,
                base,
            };
            let pushed = core.push_work(caller, args).await.map_err(failed)?;
            let short: String = pushed.commit.chars().take(12).collect();
            let from = match &pushed.base {
                Some(base) => format!(" (a new branch from {}/{base})", pushed.remote),
                None => String::new(),
            };
            Ok(format!(
                "Pushed commit {short} to {}/{}{from}.",
                pushed.remote, pushed.branch
            ))
        }
        "commit" => {
            let Commit {
                summary,
                message,
                push,
            } = parse(arguments)?;
            let git = ovra_core::ReviewGit {
                commit: message,
                push,
            };
            let item = core
                .request_review_with(caller, None, &summary, Some(git))
                .await
                .map_err(failed)?;
            let files: Vec<&str> = item.files.iter().map(|f| f.path.as_str()).collect();
            // File names are the worker's.
            Ok(escaped(&text(
                &json!({"review_id": item.id, "state": item.state, "files": files}),
            )))
        }
        "reply_on_pr" => {
            let Reply { comment, text } = parse(arguments)?;
            let done = core
                .reply_on_pr(caller, &comment, &text)
                .await
                .map_err(failed)?;
            Ok(match done {
                ovra_core::ReplyDone::Posted => "Posted on the pull request.".to_owned(),
                ovra_core::ReplyDone::Waits => {
                    "Kept on the task: the person posts it when they choose.".to_owned()
                }
            })
        }
        "merge" => {
            let Merge {
                from,
                into,
                message,
                resolved,
            } = parse(arguments)?;
            let args = ovra_core::MergeArgs {
                from: from.clone(),
                into: into.clone(),
                message,
                resolved,
            };
            let done = core.merge_branches(caller, args).await.map_err(failed)?;
            Ok(match &done {
                ovra_core::MergeDone::UpToDate => {
                    format!("{from} is in {into} already: nothing to merge.")
                }
                ovra_core::MergeDone::Merged { commit } => {
                    let short: String = commit.chars().take(12).collect();
                    format!(
                        "Merged {from} into {into}: commit {short}. Nothing of yours to review."
                    )
                }
                // File names come from the repository.
                ovra_core::MergeDone::Conflicts { .. } => {
                    escaped(&done.conflicts_note(&from, &into).unwrap_or_default())
                }
            })
        }
        "run_long" => {
            let RunLong {
                command,
                description,
            } = parse(arguments)?;
            core.run_long(caller, &command, &description)
                .await
                .map_err(failed)
        }
        "ext_check" => {
            let ExtFolder { folder } = parse(arguments)?;
            core.ext_check(caller, &folder).await.map_err(failed)
        }
        "ext_try" => {
            let ExtTry {
                folder,
                tool,
                command,
                input,
            } = parse(arguments)?;
            let input = input.unwrap_or_else(|| Value::Object(serde_json::Map::new()));
            core.ext_try(caller, &folder, tool.as_deref(), command.as_deref(), input)
                .await
                .map_err(failed)
        }
        "ext_logs" => {
            let ExtFolder { folder } = parse(arguments)?;
            core.ext_logs(caller, &folder).await.map_err(failed)
        }
        "profile_run" => {
            let RunLong {
                command,
                description,
            } = parse(arguments)?;
            core.profile_run(caller, &command, &description)
                .await
                .map_err(failed)
        }
        "start_task" => {
            let StartTask {
                project,
                task,
                summary,
                separate,
            } = parse(arguments)?;
            let started = core
                .start_task_elsewhere(caller, &project, &task, &summary, separate)
                .await
                .map_err(failed)?;
            let told = if separate {
                ""
            } else {
                " When its agent ends its turn, Ovra sends you its answer: go on with your \
                 work, or wait for it if you need it."
            };
            // The first line names the started agent's session, so the
            // person's conversation links the step to that task.
            let session = started.task.workers.first().map(|w| w.session.0.clone());
            Ok(format!(
                "{}\nStarted task {} in {}. It works in its own copy of that project; the person \
                 reviews and keeps its changes there.{told}",
                text(&json!({ "agent_id": session })),
                started.task.id.0,
                started.project
            ))
        }
        "show_image" => {
            let ShowImage { path, caption } = parse(arguments)?;
            let id = core
                .show_image(caller, &path, &caption)
                .await
                .map_err(failed)?;
            // The id lets the person's conversation show the same picture.
            Ok(format!(
                "{}\nThe person sees it in your conversation and in Reviews.",
                text(&json!({ "shot": id }))
            ))
        }
        "about_ovra" => {
            let About { query } = parse(arguments)?;
            core.about_ovra(caller, query.as_deref()).map_err(failed)
        }
        "react" => {
            let React { emoji, words } = parse(arguments)?;
            core.react(caller, &emoji, words.as_deref())
                .map_err(failed)?;
            Ok("Reacted.".to_owned())
        }
        "open_in_ui" => {
            let target = target(parse(arguments)?)?;
            core.open_in_ui(caller, target).map_err(failed)?;
            Ok("Shown in Ovra.".to_owned())
        }
        "set_steps" => {
            let Steps { steps, current } = parse(arguments)?;
            core.set_steps(caller, &steps, current).map_err(failed)?;
            Ok("Shown to the person.".to_owned())
        }
        "stop_agent" => {
            let Agent { agent_id } = parse(arguments)?;
            let agent = SessionId(agent_id);
            core.stop_agent(caller, &agent).map_err(failed)?;
            Ok(format!("Stopped {}.", agent.0))
        }
        _ => crate::servers::call(core, caller, name, arguments)
            .await
            .unwrap_or_else(|| Err(format!("unknown tool: {name}"))),
    }
}

/// The one thing `open_in_ui` names.
fn target(open: Open) -> Result<ShowTarget, String> {
    match open {
        Open {
            path: Some(path),
            line,
            agent_id: None,
            review_id: None,
            server_id: None,
        } => Ok(ShowTarget::File { path, line }),
        Open {
            path: None,
            line: None,
            agent_id: Some(agent),
            review_id: None,
            server_id: None,
        } => Ok(ShowTarget::Agent {
            session: SessionId(agent),
        }),
        Open {
            path: None,
            line: None,
            agent_id: None,
            review_id: Some(id),
            server_id: None,
        } => Ok(ShowTarget::Review { id: ReviewId(id) }),
        Open {
            path: None,
            line: None,
            agent_id: None,
            review_id: None,
            server_id: Some(id),
        } => Ok(ShowTarget::Server {
            id: ServerId(id),
            // The core puts the caller's own session here.
            session: SessionId(String::new()),
        }),
        _ => Err(
            "name exactly one of path (with an optional line), agent_id, review_id or server_id"
                .to_owned(),
        ),
    }
}

fn worker_json(worker: &Worker) -> Value {
    json!({
        "agent_id": worker.session,
        "name": worker.name,
        "branch": worker.branch,
        "worktree": worker.worktree,
    })
}

/// How a failure to read a call's arguments starts.
pub(crate) const INVALID_ARGUMENTS: &str = "invalid arguments: ";

/// Missing arguments are an empty object, as for a tool without parameters.
pub(crate) fn parse<T: DeserializeOwned>(arguments: Value) -> Result<T, String> {
    let arguments = if arguments.is_null() {
        json!({})
    } else {
        arguments
    };
    serde_json::from_value(arguments).map_err(|e| format!("{INVALID_ARGUMENTS}{e}"))
}

pub(crate) fn failed(error: ProtocolError) -> String {
    error.to_string()
}

/// `answer` for `query`, with fewer characters of messages each time its
/// text runs over [`ANSWER_CHARS`] (escaping `<` and the marks can make a
/// window of [`OUTPUT_CHARS`] longer than that, as in a log full of
/// markup), so that a reader never loses the
/// whole answer to its own size limit; `next` then says where to go on.
fn fitted(
    mut query: OutputQuery,
    answer: impl Fn(&OutputQuery) -> Result<String, String>,
) -> Result<String, String> {
    loop {
        let text = answer(&query)?;
        if text.chars().count() <= ANSWER_CHARS || query.max_chars <= MIN_OUTPUT_CHARS {
            return Ok(text);
        }
        query.max_chars = (query.max_chars / 2).max(MIN_OUTPUT_CHARS);
    }
}

/// The fewest characters of messages a transcript answer asks for.
const MIN_OUTPUT_CHARS: usize = 1_000;

/// `read_output`'s answer as JSON with one message a line, so that a
/// reader that saves it to a file can search it line by line.
fn output_text(output: &Output) -> String {
    let lines: Vec<String> = output
        .messages
        .iter()
        .map(|m| serde_json::to_string(m).unwrap_or_default())
        .collect();
    format!(
        "{{\"next\":{},\"total\":{},\"messages\":[\n{}\n]}}",
        output.next,
        output.total,
        lines.join(",\n")
    )
}

pub(crate) fn text(value: &Value) -> String {
    value.to_string()
}

#[cfg(test)]
mod fit_tests {
    use super::*;

    #[test]
    fn a_transcript_answer_asks_for_less_until_it_fits() {
        let asked = std::cell::RefCell::new(Vec::new());
        // Escaping makes each character of a message four here.
        let text = fitted(OutputQuery::from(0, 50), |query| {
            asked.borrow_mut().push(query.max_chars);
            Ok("&lt;".repeat(query.max_chars))
        });
        assert_eq!(asked.into_inner(), [40_000, 20_000, 10_000]);
        assert_eq!(text.map(|t| t.len()), Ok(40_000));
        let mut small = OutputQuery::from(0, 1);
        small.max_chars = MIN_OUTPUT_CHARS;
        assert_eq!(
            fitted(small, |_| Ok("x".repeat(70_000))).map(|t| t.len()),
            Ok(70_000)
        );
    }
}
