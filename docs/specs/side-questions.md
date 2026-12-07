# Side questions

Status: implemented (2026-11-29). Task 14 of the 2026-11-29 list, taken by
the owner.

## Problem

While an agent works, the person wants to ask about the task ("which file
are you in?", "why that approach?") without stopping the turn. A reply
either waits for the turn to end (the queue) or interrupts it (Send now).

## What the person sees

- In a running task's reply box, `/btw <question>` (as in Claude Code). The
  `/` menu offers `/btw` first while the agent works, so it stays out of the
  way otherwise: no new button, nothing in Settings.
- With `/btw …` typed, the reply button reads **Ask now**. The question
  leaves the box, and a small card above the box shows it with
  "Answering… the task goes on", then the answer (Markdown) and **Close**.
- One side question at a time per task. Answers are not kept: they are gone
  after Close or a reload, and never enter the transcript.
- Only while the task is working or waiting for an approval, and only for a
  provider that can branch a conversation (`Capabilities::fork`). Otherwise
  `/btw …` is sent as plain text like any reply.

## How it works

`agents.aside {session, question}` answers `agents.aside {answer}`.

The core keeps what each run's agent was started with (`AgentSpec`, without
its first message). For a side question it takes that spec, the session's
conversation id and the question, and removes everything to act with: no
IDE tools, no project MCP servers, no images, no linked folders; the sandbox
profile becomes read-only for the work dir, with no extra writable paths and
no forwarded ports. It then calls `AgentRuntime::aside`, which other
runtimes refuse (`unavailable`).

The Claude runtime runs one `claude -p` in the session's own sandbox:
`--resume <id> --fork-session --no-session-persistence`,
`--tools Read,Grep,Glob` (last; since 2026-12-07, so the answer can open
the file it is asked about: `-p` has no one to ask, so a read outside the
folder is refused, and the sandbox keeps the work dir read-only; its
reads never reach Ovra's hook, so it gets `--tools ""` again where a
project rule asks about or refuses a read tool, or where the task runs as
the person at Auto, Full access or Bypass, whose reads the "Always asks"
list decides),
`--setting-sources user`, `--strict-mcp-config` with no servers, and a
system prompt line (`agents/roles/aside.md`) that says it must only answer.
The question goes on stdin, the answer is the `result` of
`--output-format json`. It gives up after 3 minutes or 1 MiB of output, and
a stop of the task ends it (`conflict`). The running session never sees the
branch, and nothing is written to Claude's session folder.

On Windows the sandbox keeps the work dir read-only with a SID of the
session's own (`docs/specs/sandbox-windows.md`, "Read-only sessions").

The phone cannot ask side questions (`companion.rs`).

## Assumptions

- `/btw` rather than a button: the owner wants secondary features tucked
  away; Claude Code users know `/btw`.
- @-context and picked elements are not sent with a side question.
- A side question does not count toward the parallel agent limit: it is
  short, only reads and starts only from the person's action.

## Not verified

The real CLI was not run here (no signed-in `claude` in the cloud
container). To check on a computer with Claude Code: start a task, and while
it works ask `/btw what are you doing?`; the answer should come while the
task goes on, and no new session should appear in `claude --resume`.
