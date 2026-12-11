# Control socket: maintenance agents drive the running app

Status: built (owner asked, 2026-12-11). Security code:
`crates/transport/src/local/control.rs`, `app/src/control.rs`.

## Why

The person's own agents (Claude Code in their terminal, or a cloud session
that reaches their Mac by Remote Control) often have to tidy the running
Ovra: archive finished tasks, close a project's block, see what runs, stop
something, restart Ovra after a rebuild. Doing that by screen control is
slow, fragile and asks the person to allow screen access. The control
socket lets them do it with one command, `just ctl`.

## What it is

- The app's window serves `<app data>/run/control.sock` (macOS and Linux;
  none on Windows yet): the same private folder and socket rules as the
  core's socket (ADR 0040: folder 0700, socket 0600, a leftover socket is
  replaced, anything else in its place is refused).
- One JSON line per request (`id`, `method`, `params`), one per answer
  (`result` or `error`), as the page's frames. A connection may send
  several requests; it ends after 30 s of quiet or a line over 64 KiB.
  Four connections at once; more are told Ovra is busy.
- `just ctl` (`scripts/ovra_ctl.py`, Python standard library only) is the
  client: `status`, `archive`, `unarchive`, `close-project`, `stop`,
  `restart`, and `call <method> [json]` for one allowed request.

## What passes

Core requests (`allowed` in `control.rs`, deny by default, new requests
too): `info.get`, `projects.list`, `projects.shown`, `agents.list`,
`agents.stop`, `orchestration.list`, `orchestration.stop`, `review.list`.

Window actions (`control.*`), done by the page as the person's own press
in the list (`ui/src/list/control.ts`), so the same rules hold:

- `control.archive {session}`: the task's Archive; a working task is not
  archived (stop it first). Answered once the window says it hid it
  (`projects.shown`).
- `control.unarchive {session}`: back from Earlier tasks.
- `control.close_project {project}`: the block's Close project. Its files,
  tasks and keys stay. `projects.remove` is not offered: it also deletes
  the project's keys.
- `control.restart {even_if_working}`: quits and starts the build on disk.
  While agents work it refuses with the Quit question's words unless
  `even_if_working`; their work goes on after the restart.

Never: answering approvals or questions, sending to or starting agents,
transcripts, access levels, Bypass or Full access, rules, secrets,
settings, trust, exports, adding or forgetting projects.

## Who may connect

- A process of the same user (peer uid), as the socket's mode already
  says. Sandboxed agents never see the folder (ADR 0040).
- Not a process that runs under Ovra itself (the window's process or the
  core's, `core.lock`): Ovra's own agents working on this repository would
  otherwise read the how-to and restart the Ovra they run in. The check
  walks the peer's parents; a process that left its parent passes, so it
  stops accidents, not an agent that sets out to.

## Why this is not a loosening

Every action is one the same user's process can already bring about
without the socket (stop Ovra's processes, read its database), and none
changes what Ovra guards: approvals, access, secrets, agents' work. Reads
return what the list itself knows, which the data folder and Claude's own
session files already hold for the same user: project folders, and for each
session (`agents.list`) its title (the first line of its first message),
state, the step it runs now with its input (a Bash command, say), the
messages queued for it, its access level and what the person allowed it.
Whole transcripts are not offered.

## Not yet

- Windows (no Unix socket there).
- An MCP form of the same list: a terminal agent already has its shell;
  add it when an agent without one needs it.
