//! Whether an update brings more than the person accepted
//! (`docs/specs/extensions.md`, "Update"). Only `name`, `version`,
//! `description` and the settings form may change quietly; any other
//! difference counts as more reach unless it only takes something away.

use super::manifest::{AgentTool, Background, Formatter, Language, Linter, Manifest, Viewer};

/// Whether `new` may do anything `accepted` could not: then the person
/// reads the sentences and presses Add again. The caller compares two
/// manifests of the same id.
pub fn adds_reach(accepted: &Manifest, new: &Manifest) -> bool {
    debug_assert_eq!(accepted.id, new.id);
    !new.languages
        .iter()
        .all(|n| accepted.languages.iter().any(|a| language(a, n)))
        || !new
            .formatters
            .iter()
            .all(|n| accepted.formatters.iter().any(|a| formatter(a, n)))
        || !new
            .linters
            .iter()
            .all(|n| accepted.linters.iter().any(|a| linter(a, n)))
        || !new
            .viewers
            .iter()
            .all(|n| accepted.viewers.iter().any(|a| viewer(a, n)))
        || !new.commands.iter().all(|n| accepted.commands.contains(n))
        || background(accepted.background.as_ref(), new.background.as_ref())
        || !new
            .agent_tools
            .iter()
            .all(|n| accepted.agent_tools.iter().any(|a| agent_tool(a, n)))
        || (new.agent_server.is_some() && new.agent_server != accepted.agent_server)
        || !new
            .log_sources
            .iter()
            .all(|n| accepted.log_sources.contains(n))
        || (new.side_tab.is_some() && new.side_tab != accepted.side_tab)
}

/// Only `reads` may change quietly, and only to off, and a Python tool's
/// `uses` and hosts only to fewer: the description reaches agents as the
/// tool's own words, so it is read again. The Python file's content is
/// not reach: whatever it does stays within `uses`.
fn agent_tool(a: &AgentTool, n: &AgentTool) -> bool {
    a.name == n.name
        && a.description == n.description
        && a.run == n.run
        && a.python == n.python
        && n.uses.iter().all(|u| a.uses.contains(u))
        && within(&a.hosts, &n.hosts)
        && a.inputs == n.inputs
        && (a.reads || !n.reads)
}

/// Whether every pattern of `new` was in `accepted`.
fn within(accepted: &[String], new: &[String]) -> bool {
    new.iter().all(|p| accepted.contains(p))
}

fn language(a: &Language, n: &Language) -> bool {
    a.language == n.language && a.server == n.server && within(&a.files, &n.files)
}

fn formatter(a: &Formatter, n: &Formatter) -> bool {
    a.name == n.name
        && a.program == n.program
        && a.args == n.args
        && a.install == n.install
        && within(&a.files, &n.files)
}

fn linter(a: &Linter, n: &Linter) -> bool {
    a.name == n.name
        && a.program == n.program
        && a.args == n.args
        && a.output == n.output
        && a.install == n.install
        && within(&a.files, &n.files)
}

fn viewer(a: &Viewer, n: &Viewer) -> bool {
    a.title == n.title
        && a.entry == n.entry
        && (a.writes || !n.writes)
        && within(&a.files, &n.files)
}

fn background(accepted: Option<&Background>, new: Option<&Background>) -> bool {
    match (accepted, new) {
        (_, None) => false,
        (None, Some(_)) => true,
        (Some(a), Some(n)) => {
            a.run != n.run
                || !n.events.iter().all(|e| a.events.contains(e))
                || !within(&a.hosts, &n.hosts)
        }
    }
}
