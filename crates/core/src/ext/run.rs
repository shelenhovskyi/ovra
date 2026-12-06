//! Level 2 at work (`docs/specs/extensions.md`): `ext.format`, `ext.lint`
//! and the language servers extensions name. Only for a trusted project,
//! only what is on there, and through the sandbox when there is one;
//! without it Ovra's own tools run unsandboxed (as its servers do, ADR
//! 0007) and an extension's only where the person turned on "Run without
//! the sandbox". The [`LanguageServers`](crate::services::LanguageServers)
//! service runs them.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use super::tools::{BUILTIN, Checked, MAX_FINDINGS, builtin, files_match, parse, substitute};
use super::{AcceptedExt, Manifest, handle};
use crate::Core;
use crate::path::RelPath;
use crate::protocol::ext::ExtDiagnostic;
use crate::protocol::projects::ProjectId;
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::{ExtServer, MAX_TOOL_OUTPUT, ToolOutput, ToolRun};

/// When a formatter is cut off.
const FORMAT_TIMEOUT: Duration = Duration::from_secs(5);
/// When a linter is cut off.
const LINT_TIMEOUT: Duration = Duration::from_secs(15);

/// The extensions on in `project` (see [`handle::on_in`]), read off the
/// async threads: it hashes their files.
pub(super) async fn on_in(core: &Core, project: &ProjectId) -> Vec<AcceptedExt> {
    let (core, project) = (core.clone(), project.clone());
    tokio::task::spawn_blocking(move || handle::on_in(&core, &project))
        .await
        .unwrap_or_default()
}

/// The language servers the extensions on in `project` name, for
/// `language` or for every language.
pub(crate) async fn servers(
    core: &Core,
    project: &ProjectId,
    language: Option<&str>,
) -> Vec<ExtServer> {
    on_in(core, project)
        .await
        .into_iter()
        .flat_map(
            |AcceptedExt {
                 manifest: m,
                 unsandboxed,
                 ..
             }| {
                m.languages
                    .into_iter()
                    .enumerate()
                    .map(move |(index, l)| ExtServer {
                        ext: m.id.clone(),
                        index,
                        language: l.language,
                        files: l.files,
                        server: l.server,
                        unsandboxed,
                    })
            },
        )
        .filter(|s| language.is_none_or(|l| s.language == l))
        .collect()
}

/// The extensions on in `project`, by id, each with whether it may run
/// without a sandbox.
pub(crate) async fn on_ids(core: &Core, project: &ProjectId) -> BTreeMap<String, bool> {
    on_in(core, project)
        .await
        .into_iter()
        .map(|e| (e.manifest.id, e.unsandboxed))
        .collect()
}

/// A file of a trusted project, ready to hand to a tool.
struct Target {
    project: ProjectId,
    root: PathBuf,
    rel: RelPath,
    abs: String,
    uri: String,
    name: String,
}

/// The file at `path` in `project`; `None` for an untrusted project.
fn target(core: &Core, project: &ProjectId, path: &str) -> Result<Option<Target>, ProtocolError> {
    let rel = RelPath::parse(path)?;
    let name = rel
        .as_str()
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .to_owned();
    if name.is_empty() {
        return Err(ProtocolError::new(ErrorCode::BadRequest, "not a file"));
    }
    let found = core.project_store().get(project)?;
    if !found.trusted {
        return Ok(None);
    }
    let root = PathBuf::from(&found.root);
    let abs = rel.under(&root);
    Ok(Some(Target {
        project: project.clone(),
        uri: crate::lsp::uris::file_uri(&abs),
        abs: abs.display().to_string(),
        root,
        rel,
        name,
    }))
}

impl Target {
    fn run(&self, cache: String, program: &str, args: &[String], text: &str) -> ToolRun {
        ToolRun {
            project: self.project.clone(),
            root: self.root.clone(),
            cache,
            program: program.to_owned(),
            args: substitute(args, &self.abs),
            input: text.to_owned(),
            timeout: FORMAT_TIMEOUT,
            unsandboxed: false,
        }
    }
}

/// Ovra's own extension first, then each one on in the project, each
/// with whether its tools may run without a sandbox: Ovra's own may, like
/// its servers (ADR 0007); an extension's where the person allowed it.
async fn applying(core: &Core, project: &ProjectId) -> Vec<(Manifest, bool)> {
    let mut all = vec![(builtin().clone(), true)];
    all.extend(
        on_in(core, project)
            .await
            .into_iter()
            .filter(|e| e.manifest.id != BUILTIN)
            .map(|e| (e.manifest, e.unsandboxed)),
    );
    all
}

/// Why an extension's programs do not run here.
fn sandbox_only(name: &str) -> ProtocolError {
    ProtocolError::new(
        ErrorCode::Unavailable,
        format!("{name} runs only with the sandbox or with Run without the sandbox on"),
    )
}

/// `ext.format`: the first formatter installed for the file, or `None`
/// when none is known for it. `not_found` names the first one known but
/// not installed and how to install it.
pub(crate) async fn format(
    core: &Core,
    project: &ProjectId,
    path: &str,
    text: &str,
) -> Result<Option<String>, ProtocolError> {
    let Some(file) = target(core, project, path)? else {
        return Err(ProtocolError::new(
            ErrorCode::Forbidden,
            "formatters load the project's own settings: trust the project first",
        ));
    };
    let service = core.language_servers();
    let no_sandbox = service.sandbox().is_none();
    let mut missing = None;
    for (m, unsandboxed) in applying(core, project).await {
        for (i, f) in m.formatters.iter().enumerate() {
            if !files_match(&f.files, &file.name) {
                continue;
            }
            if no_sandbox && !unsandboxed {
                return Err(sandbox_only(&m.name));
            }
            let mut run = file.run(format!("{}.formatter{i}", m.id), &f.program, &f.args, text);
            run.unsandboxed = unsandboxed;
            let failed = |why: &str| {
                Err(ProtocolError::new(
                    ErrorCode::Unavailable,
                    format!("{} {why}", f.name),
                ))
            };
            return match service.run_tool(run).await {
                Err(e) if e.code == ErrorCode::NotFound => {
                    missing.get_or_insert_with(|| not_installed(&f.name, &f.install));
                    continue;
                }
                Err(e) => failed(&format!("did not run: {}", e.message)),
                Ok(ToolOutput { cut: true, .. }) => {
                    failed(&format!("wrote more than {} MiB", MAX_TOOL_OUTPUT >> 20))
                }
                Ok(ToolOutput { success: false, .. }) => failed("could not format this file"),
                // Saving that would empty the file.
                Ok(out) if out.stdout.is_empty() && !text.is_empty() => {
                    failed("could not format this file")
                }
                Ok(out) => match String::from_utf8(out.stdout) {
                    Ok(formatted) => Ok(Some(formatted)),
                    Err(_) => failed("wrote text that is not UTF-8"),
                },
            };
        }
    }
    missing.map_or(Ok(None), Err)
}

/// Why `name` did not format the file, with the line that installs it.
fn not_installed(name: &str, install: &str) -> ProtocolError {
    let how = match install.trim() {
        "" => String::new(),
        line => format!(". To install it, run: {line}"),
    };
    ProtocolError::new(ErrorCode::NotFound, format!("{name} is not installed{how}"))
}

/// `ext.lint`: what every linter installed for the file reports about it.
/// A linter that fails adds nothing.
pub(crate) async fn lint(
    core: &Core,
    project: &ProjectId,
    path: &str,
    text: &str,
) -> Result<Vec<ExtDiagnostic>, ProtocolError> {
    let Some(file) = target(core, project, path)? else {
        return Ok(Vec::new());
    };
    let service = core.language_servers();
    let no_sandbox = service.sandbox().is_none();
    let checked = Checked {
        rel: file.rel.as_str(),
        abs: &file.abs,
        uri: &file.uri,
    };
    let mut found = Vec::new();
    for (m, unsandboxed) in applying(core, project).await {
        if no_sandbox && !unsandboxed {
            continue;
        }
        for (i, l) in m.linters.iter().enumerate() {
            if !files_match(&l.files, &file.name) {
                continue;
            }
            let mut run = file.run(format!("{}.linter{i}", m.id), &l.program, &l.args, text);
            run.timeout = LINT_TIMEOUT;
            run.unsandboxed = unsandboxed;
            if let Ok(out) = service.run_tool(run).await {
                found.extend(parse(l.output, &out.stdout, out.cut, checked, &l.name));
            }
        }
    }
    found.truncate(MAX_FINDINGS);
    Ok(found)
}

#[cfg(test)]
mod tests;
