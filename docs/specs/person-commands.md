# Commands with `!` in a task and the Coordinator

Status: approved by the owner (2026-12-02, from the prototype
`/mnt/project-files/ovra/bang-commands/index.html`, a yes to the
recommended scope). In progress.

## Problem

In Claude Code a message that starts with `!` runs as a shell command, and
its output joins the conversation. In Ovra the person has to open the side
panel's Terminal, run the command there, then copy its output into a reply
with `@`. Checking "does the test pass now?" takes four steps.

## What the person sees

- In a task's reply box and in the Coordinator's box (its page and the
  Cmd+N box), `!` as the first character (after spaces) switches the box to
  a command before Enter, as Claude's own box does (owner, 2026-12-08): the
  field takes the `!` itself (it no longer shows), the text turns monospace,
  a small **shell** pill shows by the send button, the placeholder names the
  folder, and the send button runs it (a play icon, named Run); the `/` and
  `@` menus and the task chips step aside. Backspace in an empty command goes
  back to a message. Enter runs it. In a one-line command, Up and Down go
  through the commands run there before, as a shell's history.
- A task's commands run in its folder (its copy, or the project's for a
  task that works in it); the Coordinator's in the project's own folder. A
  phone cannot run commands (`shell.*` is not in the companion list).
- Every task takes them, a research task and one a Coordinator leads too:
  the command is the person's own, as in their terminal, whatever the agent
  may do (owner, 2026-12-06: "`!` must work"; everything works without a
  sandbox).
- The command shows in the conversation as a terminal block: `$` and the
  command, Running (with **Stop**) or how it ended (exit code, stopped,
  timed out, not run and why), how long it took, and the last 12 lines of
  its output, with **Show all N lines** for the rest. Copy and Run again sit
  in its corner. In the Coordinator's conversation the block stays after the
  line that was last when it ran, and says when its output went.
- **Run again in Terminal** (a quiet icon in the corner of a finished
  command) opens a tab in the side's Terminal, in the same folder
  (`terminals.open {project, session}` puts a task's shell in its work dir),
  and runs the same command there, where the person can type to it. A
  command that was stopped or timed out gets a visible **Put in Terminal**
  instead: the command is typed there without Enter, so a half-done
  restart or migration never runs again before the person reads it (round 12 item 6,
  recommended option taken 2026-12-07).
- A finished command's output goes to the agent with the person's next
  message, as Ovra's note, so a command never starts a turn by itself.
  Until then the block says "Goes to the agent with your next message" and
  offers **Leave it out**. Once sent, the transcript shows the note like
  Ovra's other notes.
- Every command is in Activity (the audit log) as the person's, with
  secret-looking words taken out.

## Security

- The command runs in the pod of the task's work dir
  (`servers::run_steps`, as the project's check before review does). With
  a sandbox, that is the agent's sandbox profile for that folder and the
  pod's netproxy with the project's allowlist and no secrets; a command
  the sandbox refuses fails with the sandbox's own message. Where there is
  no sandbox and pods may run without one (macOS with its sandbox off), it
  runs there as the person's own terminal would, in the task's folder
  (`docs/specs/auto-level.md`, default 1). Where pods cannot run at all,
  the command is not run and the block says why.
- A research session and a task's coordinator run the person's commands
  too (until 2026-12-06 they refused them): the person, not the agent,
  chose the command, as in their own terminal. Their output still reaches
  the agent only as data.
- The command line is `/bin/sh -c <text>`; on Windows `cmd.exe /d /s /c
  <text>`, as the terminal's `%ComSpec%` reads it, the text passed on as
  written (2026-12-06). The text is at most 4 KiB.
- What the command printed reaches the agent inside
  `<untrusted origin="command">`, without terminal escapes and characters
  that hide text, as Ovra's note, never as the person's words.
- The pod runs one setup at a time: while a person's command runs, the
  check before review and a worktree's setup in that folder fail with "the
  work dir's setup is running", and the other way round the command is
  not run with that reason.

## How it works

`shell.*` is its own protocol domain:

- Each request names one `session` (a task's) or one `project` (the
  Coordinator's conversation, run in the project's folder); `RunInfo` and
  `shell.output` carry the same field.
- `shell.run {session | project, command}` answers `shell.run` with the new
  run (`RunInfo`). `bad_request` for empty or too long text,
  `not_found` for an unknown session or project, `conflict` while
  another command of the session runs (one at a time: the pod runs one
  setup at a time).
- `shell.stop {session, run}` kills it (`ok`); the run ends as `stopped`.
- `shell.leave_out {session, run}` keeps a finished run's output from the
  agent (`ok`); `conflict` once it went, or while a message carrying it
  is being sent.
- `shell.list {session}` answers `shell.runs` with the session's runs, for
  a window that opens later.
- Events: `shell.output {session, run, lines}` while it runs, and
  `shell.changed` with the whole `RunInfo` when its state changes.

Runs live in the core's memory, at most 10 per session and the last 400
lines of each (1000 characters a line), and are gone after Ovra restarts; what went to the agent
stays in the transcript. Each run carries the transcript's `seq` when it
started, so the UI places it after that message.

A project's runs go with the person's next `coordinator.send`: the note
follows their words in the Coordinator's message (and in the task it may
start), inside `<ovra-note>`; their line in the conversation shows their
words only. Those runs count as sent once the line is written.

When a message of the person goes to the agent (`agents.send`, a queued
message when it is delivered, resuming an ended session), the core adds
the finished runs that wait, oldest first, as one part from Ovra: each
command, how it ended and the last 200 lines, at most 30 000 bytes as the
agent reads them and never more than the message has room for (older
lines go first). They are marked sent once the message went; if it did
not, they wait again. A queued message taken back takes no output with it.

## Not now

- Interactive commands (no keyboard input; **Run again in Terminal** runs them in a Terminal tab).
- Commands from the phone.
- More than one command at a time per task.
