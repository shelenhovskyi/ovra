use std::sync::Mutex;

use crate::services::{BoxFuture, CodeHost, CodeLimits, CodeOutcome, CodeRunner};

use super::lock;

/// Plays a script of lines instead of Python: `name {json}` calls the host
/// (stopping at the first failed call, as an uncaught `ToolError`),
/// `print text` prints, `fail text` ends in an error, and the result is the
/// last call's answer. Python it does not play (a `def`, its `return`, an
/// assignment) is skipped. A function not in the run's list is a `NameError`;
/// more calls than the limit end the run. Each run is recorded with its
/// functions. A run takes the first of `answers` instead, when there is
/// one (for Python the fake cannot play).
#[derive(Debug, Default)]
pub struct FakeCodeRunner {
    pub runs: Mutex<Vec<(String, Vec<String>)>>,
    pub answers: Mutex<std::collections::VecDeque<Result<serde_json::Value, String>>>,
}

impl CodeRunner for FakeCodeRunner {
    fn run<'a>(
        &'a self,
        code: &'a str,
        functions: &'a [String],
        limits: CodeLimits,
        host: &'a dyn CodeHost,
    ) -> BoxFuture<'a, CodeOutcome> {
        lock(&self.runs).push((code.to_owned(), functions.to_vec()));
        let answer = lock(&self.answers).pop_front();
        Box::pin(async move {
            if let Some(result) = answer {
                return CodeOutcome {
                    result,
                    printed: String::new(),
                };
            }
            let mut printed = String::new();
            let mut last = serde_json::Value::Null;
            let mut calls = 0;
            for line in code.lines().map(str::trim).filter(|l| !l.is_empty()) {
                if line.starts_with("def ") || line.starts_with("return ") || line.contains(" = ") {
                    continue;
                }
                let (head, rest) = line.split_once(' ').unwrap_or((line, ""));
                let end = |error: String| CodeOutcome {
                    result: Err(error),
                    printed: printed.clone(),
                };
                match head {
                    "print" => {
                        printed.push_str(rest);
                        printed.push('\n');
                    }
                    "fail" => return end(rest.to_owned()),
                    // `try name {json}`: the call's error is caught, as a
                    // script's `try`/`except` would.
                    "try" => {
                        let (name, args) = rest.split_once(' ').unwrap_or((rest, ""));
                        calls += 1;
                        let arguments = serde_json::from_str(args).unwrap_or_default();
                        if let Ok(answer) = host.call(name, arguments).await {
                            last = answer;
                        }
                    }
                    name if !functions.iter().any(|f| f == name) => {
                        return end(format!("NameError: name '{name}' is not defined"));
                    }
                    name => {
                        calls += 1;
                        if calls > limits.calls {
                            return end("too many calls".to_owned());
                        }
                        let arguments = serde_json::from_str(rest).unwrap_or_default();
                        match host.call(name, arguments).await {
                            Ok(answer) => last = answer,
                            Err(error) => return end(format!("ToolError: {error}")),
                        }
                    }
                }
            }
            CodeOutcome {
                result: Ok(last),
                printed,
            }
        })
    }
}
