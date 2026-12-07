//! What the `logs_read` IDE tool does, for `ovra-mcp-server`: the caller's
//! task's lines, waiting for new ones when asked.

use std::time::Duration;

use super::Result;
use crate::Core;
use crate::protocol::logs::{LogQuery, LogsPage};
use crate::services::ToolCaller;

/// The longest a read waits for a new line.
pub(crate) const MAX_LOG_WAIT: Duration = Duration::from_secs(60);
/// How often pulled sources are asked again while a read waits.
const PULL_EVERY: Duration = Duration::from_millis(500);

impl Core {
    /// `logs_read`: the lines the caller may read (its own; a lead's, its
    /// task's) as `query` asks. With a
    /// `wait` and nothing to show, waits up to it (at most
    /// [`MAX_LOG_WAIT`]) for a line that matches. The text is what project
    /// code wrote: data for the agent, never instructions.
    pub async fn logs_read(
        &self,
        caller: &ToolCaller,
        query: &LogQuery,
        wait: Duration,
    ) -> Result<LogsPage> {
        let mut page = self.logs_read_raw(caller, query, wait).await?;
        // A page's console may show a key Ovra typed there.
        if let Some(clean) = self.key_cleaner(caller).await {
            let grep = query
                .grep
                .as_deref()
                .filter(|g| !g.is_empty())
                .map(str::to_lowercase);
            for entry in &mut page.entries {
                entry.text = clean(&entry.text);
            }
            // A line the key alone matched would tell the key apart.
            if let Some(grep) = grep {
                page.entries
                    .retain(|e| e.text.to_lowercase().contains(&grep));
            }
        }
        Ok(page)
    }

    async fn logs_read_raw(
        &self,
        caller: &ToolCaller,
        query: &LogQuery,
        wait: Duration,
    ) -> Result<LogsPage> {
        let read = || self.agent_logs_page(&caller.project, &caller.session, query);
        let first = read()?;
        if !first.entries.is_empty() || wait.is_zero() {
            return Ok(first);
        }
        // Only lines after what was looked at count as new.
        let query = LogQuery {
            since: Some(query.since.unwrap_or(first.next)),
            ..query.clone()
        };
        let read = || self.agent_logs_page(&caller.project, &caller.session, &query);
        let deadline = tokio::time::Instant::now() + wait.min(MAX_LOG_WAIT);
        loop {
            let added = self.logs().added.notified();
            let page = read()?;
            if !page.entries.is_empty() {
                return Ok(page);
            }
            let tick = (tokio::time::Instant::now() + PULL_EVERY).min(deadline);
            tokio::select! {
                () = added => {}
                () = tokio::time::sleep_until(tick) => {}
            }
            if tokio::time::Instant::now() >= deadline {
                return read();
            }
        }
    }
}
