//! `filter` on tools with many rows (`docs/specs/code-mode.md`, "Filters"):
//! the core keeps the rows a Python condition holds for.

use ovra_core::Core;
use serde_json::Value;

/// The rows a `filter` reads through, before `limit` picks from those kept.
pub(crate) const SCANNED: usize = 500;

/// `items` whose row (`row`, with `fields` as names) holds `condition`;
/// all of them without one.
pub(crate) async fn keep<T>(
    core: &Core,
    condition: Option<&str>,
    fields: &[&str],
    items: Vec<T>,
    row: impl Fn(&T) -> Value,
) -> Result<Vec<T>, String> {
    let Some(condition) = condition else {
        return Ok(items);
    };
    if items.is_empty() {
        return Ok(items);
    }
    let rows = items.iter().map(row).collect();
    let kept = core.keep_rows(condition, fields, rows).await?;
    Ok(items
        .into_iter()
        .zip(kept)
        .filter_map(|(item, keep)| keep.then_some(item))
        .collect())
}
