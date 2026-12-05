//! The commands of a full-access session that a sandbox works for
//! (`docs/specs/task-boundary.md`): Claude runs as the person, and each
//! command it runs goes into the sandbox through the `PreToolUse` hook's
//! `updatedInput`, with the session's profile and none of the agent's own
//! state. The command's text is never read: the sandbox holds the line.

use std::ffi::{OsStr, OsString};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use ovra_core::protocol::agents::BoundaryGrant;
use ovra_core::services::{AgentSpec, CommandLine, Sandbox, SandboxProfile};
use serde_json::Value;

/// The shell a contained command runs in.
const SHELL: &str = "/bin/sh";

/// The folders of the agent's own state a command may read: what it
/// installs to run (`bin`) and what the person gave it (skills, commands).
/// Its settings and login stay out.
const AGENT_READS: [&str; 3] = ["bin", "skills", "commands"];

pub(crate) struct Container {
    sandbox: Arc<dyn Sandbox>,
    profile: SandboxProfile,
    cwd: PathBuf,
    home: Option<PathBuf>,
}

impl Container {
    /// The container of `spec`'s commands; `None` when they run as the
    /// session does (a session in the sandbox has its commands there). Only on Unix, where the hook's command is a shell's.
    pub(crate) fn new(
        sandbox: Arc<dyn Sandbox>,
        spec: &AgentSpec,
        home: Option<&Path>,
    ) -> Option<Self> {
        if !(spec.outside_sandbox && spec.contain_commands) || !cfg!(unix) {
            return None;
        }
        let state = spec
            .config_dir
            .clone()
            .or_else(|| home.map(|h| h.join(".claude")));
        let mut profile = SandboxProfile {
            agent_state: None,
            ..spec.sandbox.clone()
        };
        if let Some(state) = state {
            profile.read.extend(
                AGENT_READS
                    .iter()
                    .map(|name| state.join(name))
                    .filter(|dir| dir.is_dir()),
            );
        }
        Some(Self {
            sandbox,
            profile,
            cwd: spec.cwd.clone(),
            home: home.map(Path::to_path_buf),
        })
    }

    /// What its commands already reach, for the folders to ask for.
    pub(crate) fn boundary(&self) -> crate::crossing::Boundary<'_> {
        crate::crossing::Boundary {
            cwd: &self.cwd,
            home: self.home.as_deref(),
            read: &self.profile.read,
            write: &self.profile.write,
        }
    }

    /// The hook's `tool_input` with its `command` run in the sandbox, with
    /// the task's `grants` added to the profile, in the folder the hook
    /// names (`cwd`) when that is the session's or one in it. Why not, when
    /// the sandbox cannot take it.
    pub(crate) fn wrap(&self, hook: &Value, grants: &[BoundaryGrant]) -> Result<Value, String> {
        let mut input = hook.get("tool_input").cloned().unwrap_or(Value::Null);
        let Some(command) = input.get("command").and_then(Value::as_str) else {
            return Err("Ovra found no command to run in the sandbox.".to_owned());
        };
        let cwd = hook
            .get("cwd")
            .and_then(Value::as_str)
            .map(PathBuf::from)
            .filter(|dir| within(&self.cwd, dir))
            .unwrap_or_else(|| self.cwd.clone());
        let line = CommandLine {
            program: PathBuf::from(SHELL),
            args: vec!["-c".into(), command.into()],
            env: Vec::new(),
            cwd,
        };
        // The sandbox checks each grant itself.
        let profile = SandboxProfile {
            grants: grants.to_vec(),
            ..self.profile.clone()
        };
        let wrapped = self.sandbox.wrap(&profile, line).map_err(|e| {
            format!(
                "Ovra could not run this command in the sandbox: {}",
                e.message
            )
        })?;
        input["command"] = Value::String(shell_line(&wrapped));
        Ok(input)
    }
}

/// What the hook answers for a command the core says to contain: allowed
/// with the wrapped command, or refused. Never as the agent sent it.
pub(crate) fn verdict(
    container: Option<&Container>,
    hook: &Value,
    grants: &[BoundaryGrant],
) -> crate::policy::Verdict {
    use crate::policy::Verdict;
    match container {
        Some(container) => match container.wrap(hook, grants) {
            Ok(input) => Verdict::Allow(input),
            Err(why) => Verdict::Deny(why),
        },
        None => Verdict::Deny("Ovra cannot run this command in the sandbox here.".to_owned()),
    }
}

/// Whether `dir`, absolute, is `root` or a folder in it, as written.
fn within(root: &Path, dir: &Path) -> bool {
    dir.is_absolute()
        && !dir.components().any(|c| c == Component::ParentDir)
        && dir.starts_with(root)
}

/// `line` as one POSIX shell command: into its folder, then the program
/// with its variables set and removed through `env`.
fn shell_line(line: &CommandLine) -> String {
    let mut words = vec![
        "cd".to_owned(),
        quote(line.cwd.as_os_str()),
        "&&".to_owned(),
    ];
    words.push("exec".to_owned());
    if !line.env.is_empty() {
        words.push("/usr/bin/env".to_owned());
        // `env` takes its options before the variables it sets.
        for (name, _) in line.env.iter().filter(|(_, v)| v.is_none()) {
            words.extend(["-u".to_owned(), quote(name)]);
        }
        for (name, value) in &line.env {
            if let Some(value) = value {
                let mut pair = OsString::from(name);
                pair.push("=");
                pair.push(value);
                words.push(quote(&pair));
            }
        }
    }
    words.push(quote(line.program.as_os_str()));
    words.extend(line.args.iter().map(|a| quote(a)));
    words.join(" ")
}

/// `text` in single quotes, each `'` in it closed, escaped and reopened.
fn quote(text: &OsStr) -> String {
    format!("'{}'", text.to_string_lossy().replace('\'', r"'\''"))
}

// Commands are contained only on unix (`Container::new`).
#[cfg(all(test, unix))]
mod tests;
