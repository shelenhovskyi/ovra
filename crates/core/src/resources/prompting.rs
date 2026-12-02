//! Programs in an agent's tree that wait for keys at a terminal nobody has
//! (`docs/specs/stuck-commands.md`, variant C): an editor or a
//! password prompt that used no CPU for [`WAITS`] while its agent works is
//! stopped, only that process, and the agent is told why. Such a program
//! can never finish on its own, so nothing is lost.

use std::collections::BTreeMap;
use std::time::Duration;

use tokio::time::Instant;

use crate::Core;
use crate::agents::{AgentHost, Running};
use crate::protocol::agents::{AgentMessage, SessionId};
use crate::services::Prompting;

/// How long a prompt program may sit idle before Ovra stops it.
pub(crate) const WAITS: Duration = Duration::from_secs(20);
/// CPU (100 is one core) at or below which a program counts as idle.
const IDLE_CPU: u32 = 1;

/// Since when each (session, pid) has sat idle.
pub(super) type Idle = BTreeMap<(SessionId, u32), Instant>;

/// One program to stop: whose, in which tree, and how long it waited.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Due {
    session: SessionId,
    project: crate::protocol::projects::ProjectId,
    root: u32,
    program: Prompting,
    waited: Duration,
}

/// Updates `idle` from one sample (`trees[i]` is what `roots[i]` runs, and
/// `agents` names the working session each agent root belongs to) and
/// returns what has waited long enough, taking it out of `idle`.
pub(super) fn due(
    idle: &mut Idle,
    agents: &[(Running, u32)],
    prompting: &BTreeMap<u32, &[Prompting]>,
    now: Instant,
) -> Vec<Due> {
    let mut seen = Vec::new();
    let mut out = Vec::new();
    for (session, root) in agents.iter().filter(|(s, _)| s.working) {
        let programs = prompting.get(root).copied().unwrap_or_default();
        for program in programs.iter().filter(|p| p.cpu_percent <= IDLE_CPU) {
            let key = (session.id.clone(), program.pid);
            let since = *idle.entry(key.clone()).or_insert(now);
            let waited = now.saturating_duration_since(since);
            if waited >= WAITS {
                idle.remove(&key);
                out.push(Due {
                    session: session.id.clone(),
                    project: session.project.clone(),
                    root: *root,
                    program: program.clone(),
                    waited,
                });
            } else {
                seen.push(key);
            }
        }
    }
    // A program that ended, used CPU, or whose agent stopped working
    // starts again from zero.
    idle.retain(|key, _| seen.contains(key));
    out
}

/// Stops each program that is due and tells its session.
pub(super) async fn stop(
    core: &Core,
    monitor: std::sync::Arc<dyn crate::services::ResourceMonitor>,
    due: Vec<Due>,
) {
    for d in due {
        let (root, pid, name) = (d.root, d.program.pid, d.program.name.clone());
        let monitor = monitor.clone();
        let stopped = tokio::task::spawn_blocking(move || monitor.stop(root, pid, &name))
            .await
            .unwrap_or(false);
        if !stopped {
            continue;
        }
        let ctx = core.agents_ctx();
        let host = AgentHost::new(d.session, d.project, ctx.sessions.clone(), ctx.sink.clone());
        let seconds = u32::try_from(d.waited.as_secs()).unwrap_or(u32::MAX);
        let program = d.program.name;
        host.stopped(note(&program, seconds));
        host.message(AgentMessage::CommandStopped { program, seconds });
    }
}

/// What the agent reads after the call whose program Ovra stopped.
fn note(program: &str, seconds: u32) -> String {
    format!(
        "Ovra stopped {program}, which your last command started, after it waited {seconds} s \
         for keys: commands here have no terminal, so nobody could answer it. Run the command \
         another way that needs no input (for git: pass -m \"message\", or --no-edit)."
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::agents::SessionMode;
    use crate::protocol::projects::ProjectId;

    fn running(id: &str, working: bool) -> Running {
        Running {
            id: SessionId(id.into()),
            project: ProjectId("p1".into()),
            mode: SessionMode::Direct,
            cwd: None,
            pid: Some(100),
            queued: false,
            working,
        }
    }

    fn vim(pid: u32, cpu_percent: u32) -> Prompting {
        Prompting {
            pid,
            name: "vim".into(),
            cpu_percent,
        }
    }

    #[test]
    fn an_idle_editor_is_due_after_it_waited_long_enough() {
        let start = Instant::now();
        let mut idle = Idle::new();
        let agents = [(running("s1", true), 100)];
        let list = [vim(7, 0)];
        let programs = BTreeMap::from([(100, &list[..])]);
        assert_eq!(due(&mut idle, &agents, &programs, start), []);
        let half = start + WAITS / 2;
        assert_eq!(due(&mut idle, &agents, &programs, half), []);
        let found = due(&mut idle, &agents, &programs, start + WAITS);
        assert_eq!(found.len(), 1);
        assert_eq!(
            (found[0].root, found[0].program.pid, found[0].waited),
            (100, 7, WAITS)
        );
        assert!(idle.is_empty());
    }

    #[test]
    fn cpu_a_gone_program_or_an_agent_not_working_starts_the_wait_again() {
        let start = Instant::now();
        let mut idle = Idle::new();
        let working = [(running("s1", true), 100)];
        let idle_vim = [vim(7, 0)];
        let busy_vim = [vim(7, 30)];
        let _ = due(&mut idle, &working, &BTreeMap::new(), start);
        let _ = due(
            &mut idle,
            &working,
            &BTreeMap::from([(100, &idle_vim[..])]),
            start,
        );
        // Busy for a moment: not idle any more.
        let _ = due(
            &mut idle,
            &working,
            &BTreeMap::from([(100, &busy_vim[..])]),
            start + WAITS / 2,
        );
        let later = start + WAITS;
        assert_eq!(
            due(
                &mut idle,
                &working,
                &BTreeMap::from([(100, &idle_vim[..])]),
                later
            ),
            []
        );
        // An agent waiting for an approval, or in a terminal: never.
        let waiting = [(running("s1", false), 100)];
        let much_later = later + WAITS * 3;
        assert_eq!(
            due(
                &mut idle,
                &waiting,
                &BTreeMap::from([(100, &idle_vim[..])]),
                much_later
            ),
            []
        );
        assert!(idle.is_empty());
    }

    #[tokio::test]
    async fn a_program_that_could_not_be_stopped_is_not_reported() {
        let resources = std::sync::Arc::new(crate::fakes::FakeResources::default());
        let core = crate::Core::builder("test")
            .resources(resources.clone())
            .build();
        // Gone already: the fake lists nothing under the root.
        let gone = Due {
            session: SessionId("s1".into()),
            project: ProjectId("p1".into()),
            root: 100,
            program: vim(7, 0),
            waited: WAITS,
        };
        stop(&core, resources.clone(), vec![gone]).await;
        assert!(resources.stopped().is_empty());
        let host = AgentHost::new(
            SessionId("s1".into()),
            ProjectId("p1".into()),
            core.inner_sessions(),
            core.sink(),
        );
        assert_eq!(host.after_tool(), None);
    }

    #[test]
    fn the_note_tells_the_agent_what_to_do_instead() {
        let note = note("vim", 20);
        assert!(note.contains("Ovra stopped vim"), "{note}");
        assert!(note.contains("no terminal"), "{note}");
    }
}
