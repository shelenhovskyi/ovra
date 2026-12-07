//! An extension's agent tool written in Python
//! (`docs/specs/ext-python-tools.md`): its script runs in the code worker
//! that runs agents' scripts, and reaches nothing but the functions its
//! `uses` names, each answered here for the calling task.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use serde_json::{Value, json};

use super::AcceptedExt;
use super::manifest::{AgentTool, InputKind, Use};
use crate::Core;
use crate::path::RelPath;
use crate::protocol::agents::SessionId;
use crate::protocol::fs::EntryKind;
use crate::protocol::logs::{LogLevel, LogQuery};
use crate::protocol::projects::ProjectId;
use crate::services::{BoxFuture, CodeHost, CodeLimits, ToolCaller, ToolRole};

/// How far one run may go.
const LIMITS: CodeLimits = CodeLimits {
    time: Duration::from_secs(10),
    calls: 100,
    memory: 256 * 1024 * 1024,
};
/// The largest script read.
const MAX_SCRIPT: usize = 64 * 1024;
/// The most of a page `http_get` returns.
const MAX_BODY: usize = 1024 * 1024;
/// The largest file `read_file` returns.
const MAX_READ: usize = 1024 * 1024;
/// `http_get` calls one run makes at most.
const MAX_FETCHES: usize = 20;
/// The time all of one run's fetches take together, at most.
const NET_TIME: Duration = Duration::from_secs(30);
/// The most of an answer the agent gets.
const MAX_ANSWER: usize = 64 * 1024;
/// The script's inputs; called by the lines Ovra puts before it.
const INPUTS: &str = "ovra_inputs";

/// The host functions behind each use, and the Python that gives the
/// script its plain names with positional arguments (the worker passes
/// keywords only).
fn functions(uses: &[Use]) -> (Vec<String>, String) {
    let mut names = vec![INPUTS.to_owned()];
    let mut lines = String::new();
    for u in uses {
        let (name, def) = match u {
            Use::ReadFiles => {
                names.push("ovra_list_dir".to_owned());
                (
                    "ovra_read_file",
                    "def read_file(path):\n    return ovra_read_file(path=path)\n\
                     def list_dir(path=\".\"):\n    return ovra_list_dir(path=path)\n",
                )
            }
            Use::Logs => (
                "ovra_logs",
                "def logs(source=None, level=None, grep=None, limit=100):\n    \
                 return ovra_logs(source=source, level=level, grep=grep, limit=limit)\n",
            ),
            Use::Settings => (
                "ovra_settings",
                "def settings():\n    return ovra_settings()\n",
            ),
            Use::Http => (
                "ovra_http_get",
                "def http_get(url):\n    return ovra_http_get(url=url)\n",
            ),
        };
        names.push(name.to_owned());
        lines.push_str(def);
    }
    (names, lines)
}

/// The lines before the extension's script: its functions, then each
/// input as a global of its name; and the host functions they call.
pub fn preamble(tool: &AgentTool) -> (Vec<String>, String) {
    let (names, mut lines) = functions(&tool.uses);
    lines.push_str(&format!("ovra_in = {INPUTS}()\n"));
    for input in &tool.inputs {
        lines.push_str(&format!("{0} = ovra_in[{0:?}]\n", input.name));
    }
    (names, lines)
}

/// The inputs as the script sees them: a number input as a number.
fn input_values(tool: &AgentTool, values: &std::collections::BTreeMap<String, String>) -> Value {
    let mut map = serde_json::Map::new();
    for input in &tool.inputs {
        let Some(text) = values.get(&input.name) else {
            continue;
        };
        let value = match input.kind {
            InputKind::Number => text
                .parse::<i64>()
                .map(Value::from)
                .or_else(|_| text.parse::<f64>().map(Value::from))
                .unwrap_or_else(|_| Value::String(text.clone())),
            InputKind::String => Value::String(text.clone()),
        };
        map.insert(input.name.clone(), value);
    }
    Value::Object(map)
}

/// The tool's script: read by Ovra from the extension's folder, never by
/// the script.
async fn script(core: &Core, ext: &AcceptedExt, file: &str) -> Result<String, String> {
    let unreadable = |why: String| format!("Ovra could not read {file}: {why}");
    let rel = RelPath::parse(file).map_err(|e| unreadable(e.message))?;
    let worker = core.clone();
    let id = ext.manifest.id.clone();
    // A draft's folder is the agent's to change: read with no link
    // followed, so a link swapped in after its check is never read.
    let draft = ext.draft.clone();
    let bytes = tokio::task::spawn_blocking(move || match draft {
        Some(d) => worker.ext().service().read_plain(&d.root, &d.folder, &rel),
        None => worker.ext().service().read_file(&id, &rel),
    })
    .await
    .map_err(|_| unreadable("reading stopped".to_owned()))?
    .map_err(|e| unreadable(e.message))?;
    if bytes.len() > MAX_SCRIPT {
        return Err(unreadable("it is over 64 KiB".to_owned()));
    }
    String::from_utf8(bytes).map_err(|_| unreadable("it is not UTF-8".to_owned()))
}

/// Runs Python tool `tool` of `ext` for `session` with `values`: its
/// answer as untrusted text, or why it did not run.
pub(super) async fn call(
    core: &Core,
    session: &SessionId,
    project: &ProjectId,
    ext: &AcceptedExt,
    tool: &AgentTool,
    values: &std::collections::BTreeMap<String, String>,
) -> Result<String, String> {
    let file = tool.python.as_deref().ok_or("the tool has no script")?;
    // A draft's hosts are the agent's own words, never accepted at Add:
    // until a card shows them, a draft's tool reaches no host.
    if ext.draft.is_some() && tool.uses.contains(&Use::Http) {
        return Err("a draft's tool cannot use http yet; add the extension to try it".to_owned());
    }
    let origin = format!("{} {}", ext.manifest.name, tool.name);
    let (cwd, role) = core
        .sessions()
        .find(session, |s| {
            (
                s.launch().map(|l| l.cwd),
                s.spec().and_then(|spec| spec.tools),
            )
        })
        .map_err(|_| "the session is not running".to_owned())?;
    let cwd = cwd.ok_or("the session's folder is not known")?;
    let code = script(core, ext, file).await?;
    let (functions, mut whole) = preamble(tool);
    whole.push_str(&code);
    let host = Host {
        core,
        caller: ToolCaller {
            session: session.clone(),
            project: project.clone(),
            role: role.unwrap_or(ToolRole::Worker),
        },
        cwd,
        ext,
        tool,
        inputs: input_values(tool, values),
        fetches: AtomicUsize::new(0),
        net_until: std::sync::OnceLock::new(),
    };
    let outcome = core
        .code_runner()
        .run(&whole, &functions, LIMITS, &host)
        .await;
    let (failed, answer) = match outcome.result {
        Ok(Value::String(text)) => (false, text),
        Ok(Value::Null) => (false, String::new()),
        Ok(value) => (
            false,
            serde_json::to_string_pretty(&value).unwrap_or_default(),
        ),
        Err(error) => (true, error),
    };
    let mut text = outcome.printed;
    if !text.is_empty() && !answer.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(&answer);
    let cut = text.len() > MAX_ANSWER;
    if cut {
        let mut end = MAX_ANSWER;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
    }
    if ext.draft.is_some() {
        super::drafts::ran(
            core,
            project,
            &ext.manifest.id,
            &format!("tool {}", tool.name),
            &text,
            Some(i32::from(failed)),
        );
    }
    let note = match (failed, cut) {
        (true, _) => "Its script failed.\n",
        (false, true) => "Only the start of its answer is shown.\n",
        (false, false) => "",
    };
    let wrapped = format!("{note}{}", crate::untrusted::untrusted(&origin, &text));
    if failed { Err(wrapped) } else { Ok(wrapped) }
}

/// Answers the script's calls for the calling task.
struct Host<'a> {
    core: &'a Core,
    caller: ToolCaller,
    /// The task's folder: what `read_files` reads.
    cwd: PathBuf,
    ext: &'a AcceptedExt,
    tool: &'a AgentTool,
    inputs: Value,
    fetches: AtomicUsize,
    /// When the run's fetches must be done by, from its first.
    net_until: std::sync::OnceLock<tokio::time::Instant>,
}

impl CodeHost for Host<'_> {
    fn call<'a>(&'a self, name: &'a str, arguments: Value) -> BoxFuture<'a, Result<Value, String>> {
        Box::pin(async move {
            let uses = |u: Use| self.tool.uses.contains(&u);
            match name {
                INPUTS => Ok(self.inputs.clone()),
                "ovra_read_file" if uses(Use::ReadFiles) => self.read_file(&arguments).await,
                "ovra_list_dir" if uses(Use::ReadFiles) => self.list_dir(&arguments).await,
                "ovra_logs" if uses(Use::Logs) => self.logs(&arguments).await,
                "ovra_settings" if uses(Use::Settings) => Ok(Value::Object(
                    super::settings::values(&self.ext.manifest, &self.ext.values),
                )),
                "ovra_http_get" if uses(Use::Http) => self.http_get(&arguments).await,
                _ => Err(format!("{name} is not here")),
            }
        })
    }
}

/// `arguments[key]` as text.
fn text<'a>(arguments: &'a Value, key: &str) -> Result<&'a str, String> {
    arguments[key]
        .as_str()
        .ok_or_else(|| format!("{key} must be text"))
}

/// Whether `path` is one Ovra keeps from extensions' tools: keys, `.env`,
/// Ovra's own data.
fn kept(path: &str) -> bool {
    crate::protected::is_protected(path) || crate::context::names_secret(path)
}

impl Host<'_> {
    /// `raw` as a path in the task's folder that is not [`kept`] and has
    /// no link on the way to it, so the name checked is the file read.
    async fn task_path(&self, raw: &str) -> Result<RelPath, String> {
        let rel = RelPath::parse(raw).map_err(|e| e.message)?;
        if kept(rel.as_str()) {
            return Err(format!("{raw} is kept from extensions' tools"));
        }
        let mut at = RelPath::root();
        for part in rel.as_str().split('/').filter(|p| !p.is_empty()) {
            let listing = self
                .core
                .fs_service()
                .list_dir(self.cwd.clone(), at.clone())
                .await
                .map_err(|e| e.message)?;
            if listing
                .entries
                .iter()
                .any(|e| e.name == part && e.kind == EntryKind::Symlink)
            {
                return Err(format!(
                    "{raw} goes through a link, which tools do not follow"
                ));
            }
            at = at.join(part).map_err(|e| e.message)?;
        }
        Ok(rel)
    }

    async fn read_file(&self, arguments: &Value) -> Result<Value, String> {
        let raw = text(arguments, "path")?;
        let rel = self.task_path(raw).await?;
        // Opened following no link: the name checked is the file read.
        let worker = self.core.clone();
        let cwd = self.cwd.clone();
        let bytes = tokio::task::spawn_blocking(move || {
            worker.ext().service().read_plain(&cwd, &cwd, &rel)
        })
        .await
        .map_err(|_| "reading stopped".to_owned())?
        .map_err(|e| e.message)?;
        if bytes.len() > MAX_READ {
            return Err(format!("{raw} is over 1 MiB"));
        }
        match String::from_utf8(bytes) {
            Ok(text) if !text.contains('\0') => Ok(Value::String(text)),
            _ => Err(format!("{raw} is not text")),
        }
    }

    async fn list_dir(&self, arguments: &Value) -> Result<Value, String> {
        let raw = text(arguments, "path")?;
        let rel = self.task_path(raw).await?;
        let listing = self
            .core
            .fs_service()
            .list_dir(self.cwd.clone(), rel.clone())
            .await
            .map_err(|e| e.message)?;
        let names = listing
            .entries
            .into_iter()
            .filter(|e| rel.join(&e.name).is_ok_and(|p| !kept(p.as_str())))
            .map(|e| match e.kind {
                EntryKind::Dir => Value::String(format!("{}/", e.name)),
                _ => Value::String(e.name),
            })
            .collect();
        Ok(Value::Array(names))
    }

    async fn logs(&self, arguments: &Value) -> Result<Value, String> {
        let optional = |key: &str| arguments[key].as_str().map(ToOwned::to_owned);
        let level = match arguments["level"].as_str() {
            None => None,
            Some(level) => Some(
                serde_json::from_value::<LogLevel>(json!(level))
                    .map_err(|_| "level is debug, info, warning or error".to_owned())?,
            ),
        };
        let limit = arguments["limit"]
            .as_u64()
            .and_then(|n| usize::try_from(n).ok());
        let query = LogQuery {
            source: optional("source"),
            level,
            grep: optional("grep"),
            since: None,
            limit,
        };
        let page = self
            .core
            .logs_read(&self.caller, &query, Duration::ZERO)
            .await
            .map_err(|e| e.message)?;
        serde_json::to_value(page.entries).map_err(|e| e.to_string())
    }

    async fn http_get(&self, arguments: &Value) -> Result<Value, String> {
        let url = text(arguments, "url")?;
        if self.fetches.fetch_add(1, Ordering::Relaxed) >= MAX_FETCHES {
            return Err(format!("at most {MAX_FETCHES} http_get calls a run"));
        }
        let net = self
            .core
            .ext()
            .background
            .netproxy()
            .ok_or("this computer has no netproxy for the tool")?;
        let until = *self
            .net_until
            .get_or_init(|| tokio::time::Instant::now() + NET_TIME);
        let fetch = net.fetch(self.tool.hosts.clone(), url.to_owned(), MAX_BODY);
        let fetched = tokio::time::timeout_at(until, fetch)
            .await
            .map_err(|_| format!("the run's fetches took over {} s", NET_TIME.as_secs()))?
            .map_err(|e| e.message)?;
        Ok(json!({
            "status": fetched.status,
            "body": String::from_utf8_lossy(&fetched.body),
            "cut": fetched.cut,
        }))
    }
}

#[cfg(test)]
#[path = "python_tests.rs"]
mod tests;
