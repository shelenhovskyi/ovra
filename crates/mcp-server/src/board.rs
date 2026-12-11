//! The task board's tools (`docs/specs/task-board.md`): every answer that
//! carries agent-written text is escaped, so it cannot pass for a mark of
//! the core's.

use ovra_core::Core;
use ovra_core::protocol::board::{Choices, EntryId, SettingsChange};
use ovra_core::provenance::escaped;
use ovra_core::services::ToolCaller;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::calls::{failed, parse, text};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Claim {
    paths: Vec<String>,
    #[serde(default)]
    note: String,
    worker: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Release {
    paths: Vec<String>,
    worker: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ask {
    to: String,
    question: String,
    #[serde(default)]
    options: Vec<String>,
    recommended: Option<usize>,
    #[serde(default)]
    multiple: bool,
    reason: Option<String>,
    #[serde(default)]
    consequences: Vec<String>,
    meanwhile: Option<String>,
    waits_on: Option<String>,
    #[serde(default)]
    must_answer: bool,
    title: Option<String>,
    done: Option<String>,
    fallback: Option<String>,
    #[serde(default)]
    covers: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RequestSettings {
    changes: Vec<SettingsChange>,
    reason: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProposeAgreement {
    items: Vec<SettingsChange>,
    reason: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Answer {
    question_id: String,
    text: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Post {
    text: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Read {
    #[serde(default)]
    since: usize,
}

/// Runs board tool `name`; `None` if it is not one.
pub(crate) fn call(
    core: &Core,
    caller: &ToolCaller,
    name: &str,
    arguments: Value,
) -> Option<Result<String, String>> {
    let answer = match name {
        "claim" => parse(arguments).and_then(|a: Claim| {
            let claimed = core
                .board_claim(caller, a.worker.as_deref(), &a.paths, &a.note)
                .map_err(failed)?;
            let overlaps: Vec<Value> = claimed
                .overlaps
                .iter()
                .map(|(worker, path)| json!({"worker": worker, "path": path}))
                .collect();
            Ok(json!({"entry": claimed.entry, "overlaps": overlaps}))
        }),
        "release" => parse(arguments).and_then(|a: Release| {
            let entry = core
                .board_release(caller, a.worker.as_deref(), &a.paths)
                .map_err(failed)?;
            Ok(json!({ "entry": entry }))
        }),
        "ask" => parse(arguments).and_then(|a: Ask| {
            let choices = Choices {
                options: a.options,
                recommended: a.recommended,
                multiple: a.multiple,
                reason: a.reason,
                consequences: a.consequences,
                meanwhile: a.meanwhile,
                waits_on: a.waits_on,
                must_answer: a.must_answer,
                title: a.title,
                done: a.done,
                fallback: a.fallback,
                settings: Vec::new(),
                agreement: false,
                covers: a.covers.into_iter().map(EntryId).collect(),
                // Only Ovra sets why a report's question asks.
                context: None,
            };
            let (entry, later) = core
                .board_ask_choosing(caller, &a.to, &a.question, choices)
                .map_err(failed)?;
            Ok(json!({"question_id": entry.id, "note": later}))
        }),
        "request_settings_change" => parse(arguments).and_then(|a: RequestSettings| {
            let entry = core
                .board_request_settings(caller, a.changes, &a.reason)
                .map_err(failed)?;
            Ok(json!({
                "request_id": entry.id,
                "note": "The person decides on a card. Their answer comes as a board entry; \
                         only an answer that starts with \"Applied:\" means the change was made."
            }))
        }),
        "propose_agreement" => parse(arguments).and_then(|a: ProposeAgreement| {
            let entry = core
                .board_propose_agreement(caller, a.items, &a.reason)
                .map_err(failed)?;
            Ok(json!({
                "request_id": entry.id,
                "note": "The person decides on a card. Their answer comes as a board entry; \
                         only an answer that starts with \"Applied:\" means the agreement holds."
            }))
        }),
        "answer" => parse(arguments).and_then(|a: Answer| {
            let entry = core
                .board_answer(caller, &EntryId(a.question_id), &a.text)
                .map_err(failed)?;
            Ok(json!({ "entry": entry }))
        }),
        "post" => parse(arguments).and_then(|a: Post| {
            let entry = core.board_post(caller, &a.text).map_err(failed)?;
            Ok(json!({ "entry": entry }))
        }),
        "read_board" => parse(arguments).and_then(|a: Read| {
            let (entries, next) = core.board_read(caller, a.since).map_err(failed)?;
            Ok(json!({"entries": entries, "next": next}))
        }),
        _ => return None,
    };
    Some(answer.map(|value| escaped(&text(&value))))
}
