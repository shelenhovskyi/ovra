//! The worker side: runs one script in Monty, asking the host for every
//! call of a tool. Nothing else leaves the interpreter: a file, an
//! environment variable or a module it does not have is refused here.

use std::time::Duration;

use monty::{MontyRun, RunProgress};
use monty_types::{
    CompileOptions, ExcType, ExtFunctionResult, MontyException, MontyObject, NameLookupResult,
    PrintWriter, ResourceLimits, ResourceTracker,
};
use serde_json::Value;

use crate::convert::{from_json, to_json};
use crate::message::{Answer, Done, Start};

/// The most bytes of printed text kept; more raises `MemoryError`.
const MAX_PRINTED: usize = 256 * 1024;

/// Runs `start`'s script; `ask` takes each call (a function's name and its
/// keyword arguments) to the host.
pub(crate) fn run(start: &Start, ask: &mut dyn FnMut(&str, Value) -> Answer) -> Done {
    let mut printed = String::new();
    let result = steps(start, ask, &mut printed);
    Done { result, printed }
}

fn steps(
    start: &Start,
    ask: &mut dyn FnMut(&str, Value) -> Answer,
    printed: &mut String,
) -> Result<Value, String> {
    let error = |e: MontyException| e.to_string().trim_end().to_owned();
    let runner = MontyRun::new(
        start.code.clone(),
        "script.py",
        start.functions.clone(),
        CompileOptions::default(),
    )
    .map_err(error)?;
    let inputs = start
        .functions
        .iter()
        .map(|name| MontyObject::function(name.clone(), None))
        .collect();
    let limits = ResourceLimits {
        max_feed_duration: Some(Duration::from_millis(start.time_ms)),
        max_suspensions: start.calls,
        ..ResourceLimits::default()
    };
    let mut progress = runner
        .start(inputs, ResourceTracker::new(limits), out(printed))
        .map_err(error)?;
    let mut calls = 0usize;
    loop {
        progress = match progress {
            RunProgress::Complete(value) => return Ok(to_json(&value.as_ref())),
            RunProgress::FunctionCall(call) => {
                calls += 1;
                if calls > start.calls {
                    let stop = refusal(
                        ExcType::RuntimeError,
                        format!("more than {} tool calls in one script", start.calls),
                    );
                    call.abort(stop, out(printed))
                } else if !start.functions.contains(&call.function_name) {
                    // Monty asks for any unknown name that is called.
                    let name = call.function_name.clone();
                    let missing =
                        refusal(ExcType::NameError, format!("name '{name}' is not defined"));
                    call.resume(ExtFunctionResult::Error(missing), out(printed))
                } else if call.args.args().next().is_some() {
                    // Tools take named fields only, as `find_api` shows them.
                    let name = call.function_name.clone();
                    let positional = refusal(
                        ExcType::TypeError,
                        format!("{name}() takes keyword arguments only, e.g. {name}(field=value)"),
                    );
                    call.resume(ExtFunctionResult::Error(positional), out(printed))
                } else {
                    let arguments = arguments(&call.args);
                    let answer = match ask(&call.function_name, arguments) {
                        Answer::Value(value) => ExtFunctionResult::Return(from_json(&value)),
                        Answer::Error(text) => ExtFunctionResult::Error(refusal(
                            ExcType::RuntimeError,
                            format!("ToolError: {text}"),
                        )),
                    };
                    call.resume(answer, out(printed))
                }
            }
            RunProgress::OsCall(call) => {
                let answer = match &call.function_call {
                    monty_types::OsFunctionCall::Import(import) => {
                        ExtFunctionResult::NotFound(import.module.clone())
                    }
                    _ => ExtFunctionResult::Error(refusal(
                        ExcType::PermissionError,
                        "scripts have no files, network or environment; call Ovra's tools instead"
                            .to_owned(),
                    )),
                };
                call.resume(answer, out(printed))
            }
            RunProgress::NameLookup(lookup) => {
                lookup.resume(NameLookupResult::Undefined, out(printed))
            }
            RunProgress::ResolveFutures(wait) => {
                let stop = refusal(
                    ExcType::RuntimeError,
                    "tool calls are not awaitable; call them directly".to_owned(),
                );
                wait.abort(stop, out(printed))
            }
        }
        .map_err(error)?;
    }
}

fn out(printed: &mut String) -> PrintWriter<'_> {
    PrintWriter::CollectString(printed, Some(MAX_PRINTED))
}

fn refusal(kind: ExcType, text: String) -> MontyException {
    MontyException::new(kind, Some(text))
}

/// A call's keyword arguments as one JSON object.
fn arguments(args: &monty_types::CallArgs) -> Value {
    let mut fields = serde_json::Map::new();
    for (key, value) in args.kwargs() {
        let key = key.as_str().map_or_else(|| key.py_repr(), str::to_owned);
        fields.insert(key, to_json(&value));
    }
    Value::Object(fields)
}
