# Long runs that Ovra owns

Status: accepted 2026-12-04. The owner approved the direction (step 2 of
"background work must not vanish": an Ovra tool that runs long commands
outside the agent's process) and the item list it came from; on main
since 8d9e3bf. ADR 0029.

## Problem

An agent starts a long command (`xcodebuild test`, a full test suite) with
its shell tool's `run_in_background` and ends its turn. That command is a
child of the agent's own process: when the process restarts (a new Ovra
build, an account switch, a crash), the command dies with it. Ovra now
tells the agent what a restart cut (`agents::background`), but the run is
lost and starts over.

## What changes

Ovra gives workers (every agent with Ovra's tools that runs commands; a
coordinator runs none) one tool, `run_long` {command, description}. Ovra runs
the command itself, outside the agent's process, so it survives that
process restarting:

- **Same access as the agent's own command, never more.** The command is
  decided as a shell call of that session would be: the project's policy,
  the task's level, the person's question when one is due, the role and
  plan-first rules. At Auto, with Claude in its auto mode, the classifier
  judged the `run_long` call, command and all, so the command runs
  unasked unless a rule of the person's decides it (ADR 0032, amendment
  2026-12-10); without auto mode it is decided as at Full access, the
  "Always asks" list included. Where the session's commands run in the sandbox (the
  agent itself runs in it, or Within bounds / full access contains each
  command), the long run is wrapped by the same `Sandbox::wrap` with the
  session's profile and none of the agent's own state. A sandbox that
  cannot wrap refuses: a long run never runs unwrapped instead. Outside
  the sandbox (Bypass, or no sandbox here) it runs as the agent's own
  command would, and is refused where the person's own Claude settings
  deny that command (below).
- **Claude's deny rules hold outside the sandbox.** A Claude session's
  own Bash call is refused by the `permissions.deny` rules of the
  account's `settings.json` (`~/.claude` or the account's
  `CLAUDE_CONFIG_DIR` folder) and the project's `.claude/settings.json`
  and `.claude/settings.local.json`; Ovra reads those rules (only those
  files, never the login) and refuses an unwrapped long run they name,
  before the person is asked. Bare `Bash`, `Bash(prefix:*)`,
  `Bash(exact)` and `*` wildcards all match as prefixes wherever a word
  starts in the command, ignoring case, quotes and backslashes: broader
  than Claude, never narrower. A settings file Ovra cannot read or
  understand refuses the run, and says which. Managed (organization)
  settings are not read.
- **In the session's folder**, with its output (stdout and stderr) going
  to a log file in Ovra's data: `long-runs/<session>/<run>.log`.
- **In the background list.** The run shows on the task's background line
  like the agent's own background work: its description, how long it has
  run, its output's end on a press, and Stop. The turn that ended while it
  runs waits for it, as for the agent's own work.
- **Its end wakes the agent** with an Ovra note: the description, the exit
  code, the log's last lines (as untrusted data) and the log's path. A
  running agent gets it as its next message; one whose process ended
  (not by the person) goes on with it.
- **The person's Stop of the task stops its long runs.** Quitting Ovra
  stops them too; the next run of the agent hears that a restart cut them
  (step 1).

The task note for agents says to prefer `run_long` for anything that runs
longer than a minute.

## Service

`LongRuns` (`crates/core/src/services.rs`): start a prepared command line
with its output to a log file and a callback with the exit code; read the
end of a log; stop a run with what it started. The real one lives in
`ovra-pty`: a pseudo-terminal per run, so the run's processes get a hangup
when it is stopped. The fake runs nothing and ends a run when a test says.
The core decides, wraps and keeps the list; the service only runs.

Open for the owner: the layout rule puts a new service in its own crate.
`ovra-pty` already starts commands in pseudo-terminals, so the real
`LongRuns` lives there instead of in a new crate (a new crate boundary
needs the owner); moving it later touches only `ovra-pty` and the wiring.

## Limits

- The network of a sandboxed long run goes through the session's
  netproxy, which ends while the agent's process restarts; a run that
  needs the network then fails like the agent's own command would.
- The log is in Ovra's data, which a sandboxed agent cannot read: the
  note carries the log's end, and the person can open the path.
- Long runs live as long as Ovra; there is no run that outlives a quit.

## Not chosen

- **The work dir's server pod** (`servers::run_steps`, as `!` commands
  run): pods need the sandbox and have a server's profile, so Bypass and
  unsandboxed sessions would get nothing and others a different boundary
  than their own commands.
- **A terminal** (`TerminalService::open_command`): its output is events
  and a kept tail, not a file.
