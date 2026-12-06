//! A one-off child (a formatter, a linter, a background command) in a
//! process group of its own, so what it started ends with it: a timeout
//! or a dropped call kills the whole group. On Windows only the child
//! itself is killed; a job object would hold its children too.

use tokio::process::{Child, Command};

/// Makes the child `command` starts lead a process group of its own.
pub(crate) fn own(command: &mut Command) {
    #[cfg(unix)]
    command.process_group(0);
    #[cfg(not(unix))]
    let _ = command;
}

/// A started child that, unless it was waited for, is killed with its
/// process group when dropped. It is not reaped before that, so the group
/// id cannot belong to anything else.
pub(crate) struct Group(pub(crate) Child);

impl Group {
    /// Kills the child's group now, the child with it.
    pub(crate) fn kill(&mut self) {
        #[cfg(unix)]
        if let Some(pid) = self.0.id().and_then(|id| i32::try_from(id).ok())
            && let Some(group) = rustix::process::Pid::from_raw(pid)
        {
            // Gone already when this fails.
            let _ = rustix::process::kill_process_group(group, rustix::process::Signal::KILL);
        }
        // Then the child itself, on every system.
        let _ = self.0.start_kill();
    }
}

impl Drop for Group {
    fn drop(&mut self) {
        self.kill();
    }
}
