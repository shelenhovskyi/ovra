# 0015. Quiet mode: contained actions run without asking

- Status: accepted (owner, 2026-11-27)
- Date: 2026-11-27
- Amended by: ADR 0019 (access levels per task, and full access), ADR 0026
  (the task boundary: the sandbox decides, not the command's text)

## Context

Every tool call an agent makes asks the person unless a project rule
decides it (`docs/specs/security.md`, "Policies"). People approve almost
all of these questions, learn to click Allow without reading, and then
turn on tools that skip every question. Ovra already runs agents in a
sandbox whose only way out is the netproxy allowlist, so most of what an
agent does could not hurt anything outside its own folder even if it were
a mistake. The owner approved a mode that stops asking about such calls
(2026-11-27), as a security loosening the person turns on.

## Decision

- Each project's policy gets a `quiet` switch, off by default, set in
  Settings > Rules. Only the person sets it, like every other policy
  change.
- With it on, a call that no project rule decides is allowed without a
  question when the sandbox would contain it: the session runs in a
  sandbox Ovra trusts for this (today only the Linux one), with the
  network limited, and the call is one of the kinds the spec lists
  (reads and searches inside the folder; in a worktree, edits outside
  protected paths and commands that change no git state; web requests to
  named hosts). Everything else still asks.
- Deny and ask rules still win, and a file rule holds for every tool
  that names its path (a `Read(.env)` deny keeps `cat .env` asking). Keys
  still ask on first use, Ovra's own
  pushes keep their rules, and the decision is written to the audit log
  like any policy decision.
- Where the sandbox is not verified (macOS until it is checked on a Mac,
  Windows until its network gaps close) or reports an open network,
  quiet mode changes nothing.

## Consequences

- A prompt injection that stays inside the sandbox now runs without a
  person seeing it first; its changes still wait in Reviews. Data can
  leave to any host the allowlist lets through, broad entries included,
  as for any sandboxed command the person allowed.
- Edits and commands in a direct session still ask: they land in the
  person's own checkout, where their own tools may run an edit before any
  review and Discard does not undo a command.
- A platform sandbox joins the trusted list in its own change, after it is
  verified.

## Amendment (2026-11-29): Safety levels

Settings shows this switch as three levels on one Safety page (owner's
UI/UX direction, 2026-11-29): "Ask me first" is quiet mode off, "Work on
its own" is quiet mode on, and "Ask before commands" is quiet mode with a
second switch, `ask_commands`, under which commands and web requests ask
again. The levels only choose among these switches; no level allows more
than quiet mode did.

## Amendment (2026-12-01): without a sandbox, by the person's choice

On a computer without a trusted sandbox (every Mac until the macOS
sandbox is verified) quiet mode, `auto` rules and "Always allow" did
nothing, so agents asked before every read-only command. The owner chose
(2026-12-01, "Everything, commands too") to let a project opt in:
`Policy.unsandboxed`, "Also without a sandbox" in Settings > Safety, off by
default. With it, `auto` rules and "Always allow" count without a sandbox,
and quiet mode allows only reads, searches, read-only commands and edits in
a separate copy that do not change what commands run; other commands and
web requests still ask unless the person's own rule allows them. Commands
that only read (`policy/reads.rs`) are quiet in every mode, with or without
a sandbox. Pushes and keys still need the sandbox. Details:
`docs/specs/unsandboxed-rules.md`.
