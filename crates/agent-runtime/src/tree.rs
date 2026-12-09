//! Ending a `claude` process together with the commands it started. Claude
//! Code runs each Bash command in a session of its own (`setsid`), so
//! killing `claude`, or its process group, leaves them running, adopted by
//! the system: a build or server a stopped or timed-out task started went
//! on with nobody to see it. They are found by their parent before
//! `claude` is killed (stopped first, so it starts nothing new and they
//! stay its children meanwhile), and each is killed with its process
//! group, which takes what it started in turn. A command that left
//! `claude`'s tree before the search (a daemon that forked away) is not
//! found.
//!
//! In a sandbox with its own process namespace the tracked process is the
//! sandbox's wrapper, not `claude`: a clean exit there ends the namespace
//! and every command in it, so only a kill searches the tree.
//!
//! The search runs where it is asked, also in `Drop`: done later, `claude`
//! could be reaped and its id reused first.
//!
//! On Windows only `claude` itself is killed (`kill_on_drop`).

use std::process::ExitStatus;

use tokio::process::Child;

/// A started `claude` that, unless it was waited for, is ended with every
/// command it started when dropped (a stop, a timeout or a dropped call).
/// It is not reaped before that, so its id cannot belong to anything else.
pub(crate) struct Owned {
    // Dropped before `child`, whose `kill_on_drop` would orphan the
    // commands before they are found.
    tree: Tree,
    // Private: a wait past [`Owned::wait`] would leave the id armed after
    // the reap.
    child: Child,
    /// It runs a sandbox wrapper with its own process namespace.
    wrapped: bool,
}

impl Owned {
    pub(crate) fn new(child: Child, wrapped: bool) -> Self {
        Self {
            tree: Tree(child.id()),
            child,
            wrapped,
        }
    }

    pub(crate) fn id(&self) -> Option<u32> {
        self.child.id()
    }

    /// Its stdin, stdout and stderr, once.
    pub(crate) fn pipes(
        &mut self,
    ) -> (
        Option<tokio::process::ChildStdin>,
        Option<tokio::process::ChildStdout>,
        Option<tokio::process::ChildStderr>,
    ) {
        (
            self.child.stdin.take(),
            self.child.stdout.take(),
            self.child.stderr.take(),
        )
    }

    /// Waits for it to exit; nothing is killed after that.
    pub(crate) async fn wait(&mut self) -> std::io::Result<ExitStatus> {
        let exit = self.child.wait().await;
        self.tree.0 = None;
        exit
    }

    /// Ends it and every command it started now.
    pub(crate) fn kill(&mut self) {
        if let Some(root) = self.tree.0 {
            end(root, true);
        }
        let _ = self.child.start_kill();
    }

    /// Ends the commands it started that are still its children, but not
    /// itself: it closed its output after a stop and is saving and
    /// exiting by itself. In a sandbox's own namespace nothing is done:
    /// everything below the wrapper, `claude` too, would be found, and the
    /// namespace ends the commands as it ends.
    pub(crate) fn end_commands(&self) {
        if let (Some(root), false) = (self.tree.0, self.wrapped) {
            end(root, false);
        }
    }
}

/// The id of a process not yet waited for.
struct Tree(Option<u32>);

impl Drop for Tree {
    fn drop(&mut self) {
        if let Some(root) = self.0 {
            end(root, true);
        }
    }
}

#[cfg(unix)]
fn end(root: u32, with_root: bool) {
    use rustix::process::{Pid, Signal, kill_process, kill_process_group};
    let pid_of = |pid: u32| i32::try_from(pid).ok().and_then(Pid::from_raw);
    let Some(root_pid) = pid_of(root) else {
        return;
    };
    // Gone already when a kill fails. Everything found is stopped first
    // and the search repeats until it finds nothing new: stopped, none
    // exits (so no id is reused before its kill) or starts anything.
    let _ = kill_process(root_pid, Signal::STOP);
    let mut found: Vec<u32> = Vec::new();
    for _ in 0..8 {
        let now = descendants(&processes(), root);
        let new: Vec<u32> = now.into_iter().filter(|p| !found.contains(p)).collect();
        if new.is_empty() {
            break;
        }
        for pid in new.iter().filter_map(|&p| pid_of(p)) {
            let _ = kill_process(pid, Signal::STOP);
        }
        found.extend(new);
    }
    // Deepest first, each with its own group when it leads one.
    for pid in found.iter().rev().filter_map(|&p| pid_of(p)) {
        let _ = kill_process_group(pid, Signal::KILL);
        let _ = kill_process(pid, Signal::KILL);
    }
    if with_root {
        let _ = kill_process(root_pid, Signal::KILL);
    } else {
        let _ = kill_process(root_pid, Signal::CONT);
    }
}

#[cfg(not(unix))]
fn end(_root: u32, _with_root: bool) {}

/// Every process as `(pid, parent)`, from `/proc`.
#[cfg(target_os = "linux")]
fn processes() -> Vec<(u32, u32)> {
    let Ok(dir) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    dir.filter_map(|entry| {
        let pid: u32 = entry.ok()?.file_name().to_str()?.parse().ok()?;
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        Some((pid, parent_in_stat(&stat)?))
    })
    .collect()
}

/// Every process as `(pid, parent)`, from `ps`.
#[cfg(all(unix, not(target_os = "linux")))]
fn processes() -> Vec<(u32, u32)> {
    let listed = std::process::Command::new("/bin/ps")
        .args(["-A", "-o", "pid=", "-o", "ppid="])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output();
    let Ok(listed) = listed else {
        return Vec::new();
    };
    String::from_utf8_lossy(&listed.stdout)
        .lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            Some((words.next()?.parse().ok()?, words.next()?.parse().ok()?))
        })
        .collect()
}

/// The parent in a `/proc/<pid>/stat` line: the second field after the
/// command name, which is in parentheses and may hold any character.
#[cfg(target_os = "linux")]
fn parent_in_stat(stat: &str) -> Option<u32> {
    let (_, rest) = stat.rsplit_once(") ")?;
    rest.split_whitespace().nth(1)?.parse().ok()
}

/// The processes under `root` in `processes`, children before their own.
#[cfg(unix)]
fn descendants(processes: &[(u32, u32)], root: u32) -> Vec<u32> {
    let mut found = vec![root];
    let mut i = 0;
    while let Some(&parent) = found.get(i) {
        for &(pid, of) in processes {
            if of == parent && pid != root && !found.contains(&pid) {
                found.push(pid);
            }
        }
        i += 1;
    }
    found.remove(0);
    found
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn descendants_are_children_and_theirs_only() {
        let processes = [
            (1, 0),
            (10, 1),
            (11, 10),
            (12, 11),
            (13, 1),
            (14, 12),
            (15, 13),
        ];
        assert_eq!(descendants(&processes, 10), [11, 12, 14]);
        assert_eq!(descendants(&processes, 14), Vec::<u32>::new());
        // A loop in a racy listing ends.
        assert_eq!(descendants(&[(2, 3), (3, 2)], 2), [3]);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_parent_is_read_after_any_command_name() {
        assert_eq!(parent_in_stat("42 (sh) S 7 42 42 0"), Some(7));
        assert_eq!(parent_in_stat("42 (a) b (c) R 9 1"), Some(9));
        assert_eq!(parent_in_stat("42 (sh)"), None);
    }

    /// Whether `pid` is gone or a zombie nobody reaped yet, waiting at
    /// most 2 s for it.
    #[cfg(target_os = "linux")]
    fn ends(pid: &str) -> bool {
        let stat = format!("/proc/{pid}/stat");
        let begun = std::time::Instant::now();
        while begun.elapsed().as_secs() < 2 {
            let state = std::fs::read_to_string(&stat).unwrap_or_default();
            let state = state.rsplit(") ").next().and_then(|s| s.chars().next());
            if matches!(state, None | Some('Z' | 'X')) {
                return true;
            }
            std::thread::yield_now();
        }
        false
    }

    /// A stand-in for `claude` that starts a command in a session of its
    /// own, as Claude Code's Bash tool does, and writes its id to `pid`.
    #[cfg(target_os = "linux")]
    fn started(dir: &std::path::Path) -> (Owned, std::path::PathBuf) {
        let pid = dir.join("pid");
        let script = format!(
            "setsid sleep 600 & echo $! > '{0}.tmp'; mv '{0}.tmp' '{0}'; exec sleep 600",
            pid.display()
        );
        let child = tokio::process::Command::new("/bin/sh")
            .args(["-c", &script])
            .kill_on_drop(true)
            .spawn()
            .unwrap_or_else(|e| panic!("{e}"));
        (Owned::new(child, false), pid)
    }

    #[cfg(target_os = "linux")]
    async fn written(pid: &std::path::Path) -> String {
        while !pid.exists() {
            tokio::task::yield_now().await;
        }
        std::fs::read_to_string(pid)
            .unwrap_or_default()
            .trim()
            .to_owned()
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn a_dropped_claude_ends_the_commands_it_started_in_their_own_session() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let (owned, pid) = started(dir.path());
        let command = written(&pid).await;
        drop(owned);
        assert!(ends(&command), "{command} still runs");
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn a_stop_ends_the_commands_but_lets_claude_exit_by_itself() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let (mut owned, pid) = started(dir.path());
        let command = written(&pid).await;
        let root = owned.id().unwrap_or_default().to_string();
        owned.end_commands();
        assert!(ends(&command), "{command} still runs");
        assert!(!ends_now(&root), "claude was killed");
        owned.kill();
        assert!(owned.wait().await.is_ok_and(|exit| !exit.success()));
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn a_stop_in_a_sandbox_s_own_namespace_kills_nothing() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let pid = dir.path().join("pid");
        // The wrapper, and under it the stand-in for `claude`.
        let inner = format!(
            "echo $$ > '{0}.tmp'; mv '{0}.tmp' '{0}'; exec sleep 600",
            pid.display()
        );
        let child = tokio::process::Command::new("/bin/sh")
            .args(["-c", &format!("/bin/sh -c \"{inner}\"; true")])
            .kill_on_drop(true)
            .spawn()
            .unwrap_or_else(|e| panic!("{e}"));
        let mut owned = Owned::new(child, true);
        let claude = written(&pid).await;
        owned.end_commands();
        assert!(!ends_now(&claude), "claude was killed");
        owned.kill();
        assert!(ends(&claude), "{claude} still runs");
        assert!(owned.wait().await.is_ok());
    }

    /// Whether `pid` is gone or a zombie right now.
    #[cfg(target_os = "linux")]
    fn ends_now(pid: &str) -> bool {
        let state = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
        let state = state.rsplit(") ").next().and_then(|s| s.chars().next());
        matches!(state, None | Some('Z' | 'X'))
    }
}
