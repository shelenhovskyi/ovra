//! The `db_*` tools (`docs/specs/databases.md`): the work dir's databases
//! through the person's own clients (`Core::db_*` checks each statement
//! and asks the person before remote work). Rows and names come from the
//! database, so they reach the agent wrapped as untrusted data.

use ovra_core::Core;
use ovra_core::protocol::db::{DbId, DbRows, DbSnapshot, SnapshotId};
use ovra_core::services::ToolCaller;
use ovra_core::untrusted::untrusted;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::calls::{Nothing, failed, parse, text};

/// Rows a query answers with unless asked for another number.
const DEFAULT_ROWS: usize = 100;
/// The most text of rows an answer carries.
const MAX_BYTES: usize = 64 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Schema {
    db: String,
    table: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Query {
    db: String,
    sql: String,
    limit: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Exec {
    db: String,
    sql: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    db: String,
    label: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Restore {
    db: String,
    snapshot: String,
}

/// Runs the database tool `name`; `None` when there is no such tool.
pub(crate) async fn call(
    core: &Core,
    caller: &ToolCaller,
    name: &str,
    arguments: Value,
) -> Option<Result<String, String>> {
    Some(match name {
        "db_list" => list(core, caller, arguments).await,
        "db_schema" => schema(core, caller, arguments).await,
        "db_query" => query(core, caller, arguments).await,
        "db_exec" => exec(core, caller, arguments).await,
        "db_snapshot" => snapshot(core, caller, arguments).await,
        "db_restore" => restore(core, caller, arguments).await,
        _ => return None,
    })
}

fn db(id: &str) -> Result<DbId, String> {
    DbId::parse(id).map_err(|e| e.message)
}

async fn list(core: &Core, caller: &ToolCaller, arguments: Value) -> Result<String, String> {
    let Nothing {} = parse(arguments)?;
    let (found, snapshots) = core.db_list(caller).await.map_err(failed)?;
    let databases: Vec<Value> = found
        .iter()
        .map(|f| {
            let mut one = json!({"db": f.id, "kind": f.kind, "where": f.display, "local": f.local});
            if let Some(missing) = &f.missing {
                one["missing"] = json!(format!("{missing} is not installed"));
            }
            one
        })
        .collect();
    let snapshots: Vec<Value> = snapshots.iter().map(snapshot_json).collect();
    Ok(text(
        &json!({"databases": databases, "snapshots": snapshots}),
    ))
}

async fn schema(core: &Core, caller: &ToolCaller, arguments: Value) -> Result<String, String> {
    let Schema { db: id, table } = parse(arguments)?;
    let schema = core
        .db_schema(caller, &db(&id)?, table.as_deref())
        .await
        .map_err(failed)?;
    let lines: Vec<String> = schema
        .tables
        .iter()
        .flat_map(|t| {
            let columns: Vec<String> = t
                .columns
                .iter()
                .map(|c| {
                    let mut line = format!("{} {}", c.name, c.ty);
                    if !c.nullable {
                        line.push_str(" not null");
                    }
                    if c.key {
                        line.push_str(" key");
                    }
                    line
                })
                .collect();
            std::iter::once(format!("{}({})", t.name, columns.join(", ")))
                .chain(t.notes.iter().map(|n| format!("  {n}")))
        })
        .collect();
    Ok(untrusted(&format!("db:{id}"), &lines.join("\n")))
}

async fn query(core: &Core, caller: &ToolCaller, arguments: Value) -> Result<String, String> {
    let Query { db: id, sql, limit } = parse(arguments)?;
    let limit = limit.unwrap_or(DEFAULT_ROWS);
    if !(1..=500).contains(&limit) {
        return Err("limit is 1 to 500".to_owned());
    }
    let rows = core
        .db_query(caller, &db(&id)?, &sql, limit)
        .await
        .map_err(failed)?;
    Ok(rows_text(&id, &rows))
}

async fn exec(core: &Core, caller: &ToolCaller, arguments: Value) -> Result<String, String> {
    let Exec { db: id, sql } = parse(arguments)?;
    let (rows, snapshot) = core
        .db_exec(caller, &db(&id)?, &sql)
        .await
        .map_err(failed)?;
    let mut answer = rows_text(&id, &rows);
    if let Some(snapshot) = snapshot {
        answer = format!(
            "Snapshot {} taken first (db_restore puts it back).\n{answer}",
            snapshot.id.0
        );
    }
    Ok(answer)
}

async fn snapshot(core: &Core, caller: &ToolCaller, arguments: Value) -> Result<String, String> {
    let Snapshot { db: id, label } = parse(arguments)?;
    let snapshot = core
        .db_snapshot(caller, &db(&id)?, label)
        .await
        .map_err(failed)?;
    Ok(text(&snapshot_json(&snapshot)))
}

async fn restore(core: &Core, caller: &ToolCaller, arguments: Value) -> Result<String, String> {
    let Restore { db: id, snapshot } = parse(arguments)?;
    core.db_restore(caller, &db(&id)?, &SnapshotId(snapshot))
        .await
        .map_err(failed)?;
    Ok("Restored.".to_owned())
}

fn snapshot_json(s: &DbSnapshot) -> Value {
    json!({"snapshot": s.id.0, "db": s.db, "label": s.label, "bytes": s.bytes})
}

/// Rows as tab-separated lines under their column names, `\N` for NULL,
/// cut at [`MAX_BYTES`]; or how many rows a change changed.
fn rows_text(id: &str, rows: &DbRows) -> String {
    let mut out = String::new();
    let mut cut = rows.truncated;
    if !rows.columns.is_empty() {
        out.push_str(&rows.columns.join("\t"));
        for row in &rows.rows {
            let line: Vec<&str> = row.iter().map(|v| v.as_deref().unwrap_or("\\N")).collect();
            let line = line.join("\t");
            if out.len() + line.len() + 1 > MAX_BYTES {
                cut = true;
                break;
            }
            out.push('\n');
            out.push_str(&line);
        }
    }
    let mut answer = untrusted(&format!("db:{id}"), &out);
    if let Some(changed) = rows.changed {
        answer = format!("{changed} rows changed.\n{answer}");
    }
    if cut {
        answer.push_str("\n(cut: ask for fewer rows or columns)");
    }
    answer
}
