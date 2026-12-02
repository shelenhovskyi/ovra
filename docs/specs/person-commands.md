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
  line "Runs in this task's folder, in its sandbox". Backspace in an empty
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

- The command runs where the agent's own commands would, never as the
  person: in the pod of the task's work dir (`servers::run_steps`, as the
  project's check before review does), with the agent's sandbox profile
  for that folder and the pod's netproxy with the project's allowlist and
  no secrets. Nothing is loosened because the person typed it; a command
  the sandbox refuses fails with the sandbox's own message.
- Where pods are unavailable (no sandbox: Windows today, macOS until its
  sandbox is verified) the command is not run and the block says why. It
  never falls back to running outside a sandbox.
- A research session changes nothing, so it refuses commands.
- The command line is `/bin/sh -c <text>` inside the sandbox. The text is
  at most 4 KiB.

## How it works

`shell.*` is its own protocol domain:

- `shell.run {session, command}` answers `shell.run` with the new run
  (`RunInfo`). `bad_request` for empty or too long text, `forbidden` for a
  research session, `not_found` for an unknown session, `conflict` while
  another command of the session runs (one at a time: the pod runs one
  setup at a time).
- `shell.stop {session, run}` kills it (`ok`); the run ends as `stopped`.
- `shell.leave_out {session, run}` keeps a finished run's output from the
  agent (`ok`).
- `shell.list {session}` answers `shell.runs` with the session's runs, for
  a window that opens later.
- Events: `shell.output {session, run, lines}` while it runs, and
  `shell.changed` with the whole `RunInfo` when its state changes.

Runs live in the core's memory, at most 20 per session and the last 400
lines of each, and are gone after Ovra restarts; what went to the agent
stays in the transcript. Each run carries the transcript's `seq` when it
started, so the UI places it after that message.

When the person sends (`agents.send`, `agents.queue`, resuming an ended
session), the core adds the finished runs that wait, oldest first, as one
part from Ovra: each command, how it ended and the last 200 lines (at most
30 000 characters), and marks them sent.

## Not now

- Interactive commands (no keyboard input; use the Terminal tab).
- Commands in the new-task box, the Coordinator, or from the phone.
- More than one command at a time per task.
