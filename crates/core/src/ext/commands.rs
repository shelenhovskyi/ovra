//! Level 3's palette commands (`docs/specs/extensions.md`): each one a
//! palette entry that shows its line, and on the person's press its
//! program with its arguments in a new terminal of the project, as a list
//! and with no shell. Only for the extensions on in a trusted project.
//! Terminals are never sandboxed: it runs with the person's rights, as
//! its install sentence says.

use std::ffi::OsString;
use std::path::PathBuf;

use super::run::on_in;
use super::words::line;
use crate::Core;
use crate::protocol::ext::ExtCommand;
use crate::protocol::projects::ProjectId;
use crate::protocol::terminals::{TermSize, TerminalId};
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::CommandLine;

/// `ext.commands`: the palette entries of the extensions on in `project`.
pub(crate) async fn commands(core: &Core, project: &ProjectId) -> Vec<ExtCommand> {
    on_in(core, project)
        .await
        .into_iter()
        .flat_map(|e| {
            let m = e.manifest;
            m.commands
                .into_iter()
                .enumerate()
                .map(move |(index, c)| ExtCommand {
                    ext: m.id.clone(),
                    index,
                    title: format!("{}: {}", m.name, c.title),
                    line: line(&c.run.program, &c.run.args),
                })
        })
        .collect()
}

/// `ext.run`: command `index` of `ext` in a new terminal of `project`,
/// when it is on there and still runs `shown`, the line the person saw.
pub(crate) async fn run(
    core: &Core,
    project: &ProjectId,
    ext: &str,
    index: usize,
    shown: &str,
    size: TermSize,
) -> Result<TerminalId, ProtocolError> {
    let Some(command) = on_in(core, project)
        .await
        .into_iter()
        .find(|e| e.manifest.id == ext)
        .and_then(|e| e.manifest.commands.into_iter().nth(index))
    else {
        return Err(ProtocolError::new(
            ErrorCode::NotFound,
            "that command is not on in this project",
        ));
    };
    let run = command.run;
    if line(&run.program, &run.args) != shown {
        return Err(ProtocolError::new(
            ErrorCode::Conflict,
            "that command changed since it was shown",
        ));
    }
    let command = CommandLine {
        program: PathBuf::from(run.program),
        args: run.args.into_iter().map(OsString::from).collect(),
        env: Vec::new(),
        cwd: core.root(project)?,
    };
    core.terminal_service()
        .open_command(command, size, core.sink())
}

#[cfg(test)]
#[path = "commands/tests.rs"]
mod tests;
