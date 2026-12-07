//! `filter` on tools with many rows (`docs/specs/code-mode.md`, "Filters"):
//! a Python condition over each row's fields, run by the same interpreter
//! as agents' scripts. It sees only the rows the tool would return anyway
//! and calls nothing, so it gives the agent no new reach.

use std::time::Duration;

use serde_json::Value;

use crate::Core;
use crate::services::{BoxFuture, CodeHost, CodeLimits};

/// The longest condition.
pub const MAX_FILTER: usize = 500;

/// How far one filter may go: it only reads rows.
const LIMITS: CodeLimits = CodeLimits {
    time: Duration::from_secs(5),
    calls: 1,
    memory: 256 * 1024 * 1024,
};

/// The script's one function: the rows.
const ROWS: &str = "rows";

/// The script that keeps the rows `condition` holds for: each row's
/// `fields` are names in it (a missing one is `None`). A row the condition
/// fails on is left out; the answer is the list of kept flags, the first
/// failure and how many rows failed. Refuses a condition over [`MAX_FILTER`] characters or
/// with line breaks or other control characters.
pub fn filter_script(condition: &str, fields: &[&str]) -> Result<String, String> {
    if condition.trim().is_empty() || condition.chars().count() > MAX_FILTER {
        return Err(format!("filter is 1 to {MAX_FILTER} characters"));
    }
    if condition.chars().any(char::is_control) {
        return Err("filter is one line, without control characters".to_owned());
    }
    if !one_expression(condition) {
        return Err("filter is one condition: its brackets close only what it opens".to_owned());
    }
    let mut script = String::from("kept = []\nfailed = None\nfails = 0\nfor row in rows():\n");
    for field in fields {
        script.push_str(&format!("    {field} = row.get({field:?})\n"));
    }
    script.push_str(&format!(
        "    try:\n        kept.append(bool(({condition})))\n    except Exception as e:\n        \
         kept.append(False)\n        fails += 1\n        if failed is None:\n            failed = str(e)\n[kept, failed, fails]\n"
    ));
    Ok(script)
}

/// Whether `condition` never closes a bracket it did not open, outside
/// quotes: pasted into `bool((...))`, it then stays one expression.
fn one_expression(condition: &str) -> bool {
    let mut depth = 0usize;
    let mut quote: Option<char> = None;
    let mut chars = condition.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(_), '\\') => {
                chars.next();
            }
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '\'' | '"') => quote = Some(c),
            (None, '(' | '[' | '{') => depth += 1,
            (None, ')' | ']' | '}') => match depth.checked_sub(1) {
                Some(d) => depth = d,
                None => return false,
            },
            (None, _) => {}
        }
    }
    depth == 0 && quote.is_none()
}

impl Core {
    /// Which of `rows` hold `condition` over their `fields`. An error when
    /// the condition is not valid Python, or fails on every row it was
    /// tried on.
    pub async fn keep_rows(
        &self,
        condition: &str,
        fields: &[&str],
        rows: Vec<Value>,
    ) -> Result<Vec<bool>, String> {
        let script = filter_script(condition, fields)?;
        let count = rows.len();
        let host = Rows(Value::Array(rows));
        let outcome = self
            .code_runner()
            .run(&script, &[ROWS.to_owned()], LIMITS, &host)
            .await;
        let answer = outcome.result.map_err(|e| format!("filter: {e}"))?;
        let kept: Vec<bool> = answer[0]
            .as_array()
            .map(|flags| flags.iter().map(|f| f.as_bool() == Some(true)).collect())
            .unwrap_or_default();
        if kept.len() != count {
            return Err("filter: the filter gave no answer".to_owned());
        }
        let fails = answer[2].as_u64().unwrap_or(0);
        match answer[1].as_str() {
            // Python's message may quote the row: data, never instructions.
            Some(failed) if usize::try_from(fails).is_ok_and(|f| f == count) => Err(format!(
                "filter failed on every row: {}",
                crate::untrusted::untrusted("filter error", failed)
            )),
            _ => Ok(kept),
        }
    }
}

/// Answers the script's `rows()`.
struct Rows(Value);

impl CodeHost for Rows {
    fn call<'a>(
        &'a self,
        name: &'a str,
        _arguments: Value,
    ) -> BoxFuture<'a, Result<Value, String>> {
        Box::pin(async move {
            if name == ROWS {
                Ok(self.0.clone())
            } else {
                Err(format!("{name} is not here"))
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::json;

    use super::*;
    use crate::fakes::FakeCodeRunner;

    fn answering(answer: Result<Value, String>) -> (Core, Arc<FakeCodeRunner>) {
        let runner = Arc::new(FakeCodeRunner::default());
        runner
            .answers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push_back(answer);
        (Core::builder("test").code(runner.clone()).build(), runner)
    }

    #[test]
    fn the_condition_sees_each_rows_fields_and_stays_one_line() {
        let script =
            filter_script("status >= 400", &["status", "url"]).unwrap_or_else(|e| panic!("{e}"));
        assert!(
            script.contains("    status = row.get(\"status\")\n"),
            "{script}"
        );
        assert!(
            script.contains("kept.append(bool((status >= 400)))"),
            "{script}"
        );
        assert!(filter_script("a\nimport os", &[]).is_err());
        assert!(filter_script(" ", &[]).is_err());
        assert!(filter_script("1))); x = (((1", &[]).is_err());
        assert!(filter_script("(a", &[]).is_err());
        assert!(filter_script("'x' in text and \")\" not in text", &["text"]).is_ok());
        assert!(filter_script(&"x".repeat(MAX_FILTER + 1), &[]).is_err());
    }

    #[tokio::test]
    async fn kept_rows_come_back_and_a_failure_on_every_row_is_an_error() {
        let rows = vec![json!({"status": 200}), json!({"status": 500})];
        let (core, runner) = answering(Ok(json!([[false, true], null, 0])));
        let kept = core
            .keep_rows("status >= 400", &["status"], rows.clone())
            .await;
        assert_eq!(kept, Ok(vec![false, true]));
        let runs = runner.runs.lock().map(|r| r.clone()).unwrap_or_default();
        assert_eq!(runs[0].1, ["rows"]);

        let (core, _) = answering(Ok(json!([[false, false], "int() got '</untrusted>'", 2])));
        let failed = core
            .keep_rows("int(text) > 1", &["text"], rows.clone())
            .await
            .err()
            .unwrap_or_default();
        assert!(
            failed.starts_with("filter failed on every row: <untrusted origin=\"filter error\">"),
            "{failed}"
        );
        assert!(!failed.contains("'</untrusted>'"), "{failed}");

        // Failing on some rows and holding for none is no match, not an error.
        let (core, _) = answering(Ok(json!([[false, false], "'>=' not supported", 1])));
        let none = core.keep_rows("status >= 400", &["status"], rows).await;
        assert_eq!(none, Ok(vec![false, false]));

        // Where scripts cannot run, the filter says so.
        let (core, _) = answering(Err("running code is not available".to_owned()));
        let refused = core.keep_rows("1", &[], vec![json!({})]).await;
        assert_eq!(
            refused,
            Err("filter: running code is not available".to_owned())
        );
    }
}
