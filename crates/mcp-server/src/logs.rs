//! The `logs_read` tool: the caller's task's log (`Core::logs_read`), its
//! servers, page consoles, long runs and devices in one. The lines are what
//! project code wrote, so they reach the agent wrapped as untrusted data.

use std::time::Duration;

use ovra_core::Core;
use ovra_core::protocol::logs::{LogLevel, LogQuery, LogsPage};
use ovra_core::services::ToolCaller;
use ovra_core::untrusted::untrusted;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::calls::{failed, parse, text};

/// The longest `wait_ms`.
const MAX_WAIT_MS: u64 = 60_000;
/// The most lines one read returns, and how many without a `limit`.
const MAX_LINES: usize = 500;
const DEFAULT_LINES: usize = 100;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Read {
    source: Option<String>,
    level: Option<LogLevel>,
    grep: Option<String>,
    since: Option<u64>,
    limit: Option<usize>,
    #[serde(default)]
    wait_ms: u64,
    #[serde(rename = "filter")]
    condition: Option<String>,
}

/// The names a `filter` sees for each line.
const FIELDS: [&str; 4] = ["n", "level", "source", "text"];

/// Runs the log tool `name`; `None` when there is no such tool.
pub(crate) async fn call(
    core: &Core,
    caller: &ToolCaller,
    name: &str,
    arguments: Value,
) -> Option<Result<String, String>> {
    match name {
        "logs_read" => Some(read(core, caller, arguments).await),
        _ => None,
    }
}

async fn read(core: &Core, caller: &ToolCaller, arguments: Value) -> Result<String, String> {
    let args: Read = parse(arguments)?;
    if args.wait_ms > MAX_WAIT_MS {
        return Err(format!("wait_ms is at most {MAX_WAIT_MS}"));
    }
    if args.limit.is_some_and(|l| !(1..=MAX_LINES).contains(&l)) {
        return Err(format!("limit is 1 to {MAX_LINES}"));
    }
    let limit = args.limit.unwrap_or(DEFAULT_LINES);
    let filtered = args.condition.is_some();
    let query = LogQuery {
        source: args.source,
        level: args.level,
        grep: args.grep,
        since: args.since,
        // A filter reads further and keeps `limit` of what it holds for.
        limit: Some(if filtered {
            crate::filter::SCANNED
        } else {
            limit
        }),
    };
    let mut page = core
        .logs_read(caller, &query, Duration::from_millis(args.wait_ms))
        .await
        .map_err(failed)?;
    if filtered {
        let entries = std::mem::take(&mut page.entries);
        let mut kept = crate::filter::keep(
            core,
            args.condition.as_deref(),
            &FIELDS,
            entries,
            |e| json!({"n": e.n, "level": level(e.level), "source": e.source, "text": e.text}),
        )
        .await?;
        if kept.len() > limit {
            if args.since.is_some() {
                // Oldest first: the next read goes on after the last one kept.
                kept.truncate(limit);
                page.next = kept.last().map_or(page.next, |e| e.n);
            } else {
                kept.drain(..kept.len() - limit);
            }
        }
        page.entries = kept;
    }
    Ok(text(&answer(&page)))
}

/// A level as the agent writes it.
fn level(level: LogLevel) -> &'static str {
    match level {
        LogLevel::Debug => "debug",
        LogLevel::Info => "info",
        LogLevel::Warning => "warning",
        LogLevel::Error => "error",
    }
}

/// The sources (their labels as data), then the lines as data:
/// `n level source: text` each.
fn answer(page: &LogsPage) -> Value {
    let sources: Vec<Value> = page
        .sources
        .iter()
        .map(|s| {
            // A page's title, a server's name: written by project code.
            let mut source = json!({"id": s.id, "label": untrusted("log source", &s.label)});
            if s.ended {
                source["ended"] = json!(true);
            }
            source
        })
        .collect();
    let lines: Vec<String> = page
        .entries
        .iter()
        .map(|e| format!("{} {} {}: {}", e.n, level(e.level), e.source, e.text))
        .collect();
    json!({
        "sources": sources,
        "lines": untrusted("logs", &lines.join("\n")),
        "next": page.next,
    })
}
