# Commands with `!` in a task

Status: approved by the owner (2026-12-02, from the prototype
`/mnt/project-files/ovra/bang-commands/index.html`, a yes to the
recommended scope). In progress.

## Problem

In Claude Code a message that starts with `!` runs as a shell command, and
its output joins the conversation. In Ovra the person has to open the side
panel's Terminal, run the command there, then copy its output into a reply
with `@`. Checking "does the test pass now?" takes four steps.

## What the person sees

- In a task's reply box, `!` as the first character switches the box to a
  command: a **Command** chip before the text, monospace text, and a hint
  line "Runs in this task's folder". Backspace in an empty
  command goes back to a message. Enter runs it.
- Only in a task's reply box. The new-task box and the Coordinator have no
  folder yet, so a leading `!` there stays plain text. A phone cannot run
  commands (`shell.*` is not in the companion list).
- The command shows in the conversation as a **You ran** block: the
  command, Running (with **Stop**) or how it ended (exit code, stopped,
  timed out, not run and why), how long it took, and the last lines of its
  output.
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
- A research session and a task's coordinator change nothing, so they
  refuse commands: in their folder a command would reach further than
  their agent.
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

- `shell.run {session, command}` answers `shell.run` with the new run
  (`RunInfo`). `bad_request` for empty or too long text, `forbidden` for a
  research session, `not_found` for an unknown session, `conflict` while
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

When a message of the person goes to the agent (`agents.send`, a queued
message when it is delivered, resuming an ended session), the core adds
the finished runs that wait, oldest first, as one part from Ovra: each
command, how it ended and the last 200 lines, at most 30 000 bytes as the
agent reads them and never more than the message has room for (older
lines go first). They are marked sent once the message went; if it did
not, they wait again. A queued message taken back takes no output with it.

## Not now

- Interactive commands (no keyboard input; use the Terminal tab).
- Commands in the new-task box, the Coordinator, or from the phone.
- More than one command at a time per task.
