# One log for a task

Status: accepted 2026-12-06. The owner took items 1, 2, 6 and 29 of the
agent tools page (`/mnt/project-files/ovra/agent-tools-2026-12-06/`):
"one Logs tab for everything, with tools for agents to read it".

## Problem

What a task's code prints is spread over many places: each dev server's
output, each page's console, each long run's log file, the simulator.
The person looks in four tabs to find the one red line; an agent calls a
different tool for each and never sees them side by side.

## What changes

The core keeps one log per task (`crates/core/src/logs/`). Every thing
that writes output while agents work is a **source** of it. Each line gets
a number across all sources (the order Ovra got it), a time, a level and
its source. The person reads it in the side's **Logs** tab; agents read
it with one tool, `logs_read`.

- **Whose lines.** A source belongs to a session (a server in a worker's
  copy, that worker's page, its long run) or to the project (a server in
  the main checkout). A task's Logs tab has the lines of its sessions
  only; the project's own are on the Coordinator page's side, which shows
  the whole project. Agents read the project's own too when they work in
  the main checkout (see Agents below).
- **How much.** A ring of 4 MiB per session (and per project), 48 MiB in
  all; past that, the ring written to least recently loses its oldest
  lines. A line is cut at 16 KiB. Nothing is written to disk: a log is for
  the work at hand, and the sources keep their own (servers keep 1 MiB
  each, a long run its file).
- **Clean text.** Terminal escapes, control and text-hiding characters
  are taken out. The level is the source's own (a console's) or guessed
  from what tools print first (`error:`, `ERROR`, `panicked at`,
  `warning:`), never from a word inside a sentence ("0 errors").
- **Data, not instructions.** The text is what project code wrote. Agents
  get it inside `<untrusted origin="logs">`, as with `server_logs`.

## For agents: `logs_read`

One tool in the `logs` group, for every role, free (reading only):
`{source?, level?, grep?, since?, limit?, wait_ms?}`. It answers the
sources (`id`, `label`, `ended`), the lines as `n level source: text`,
and `next`. Without `since`, the last `limit` lines (100, at most 500);
with it, the lines after it, oldest first. `level` is "this level or
worse". With `wait_ms` (at most 60 s) and nothing to show, it waits for
the first line that matches, so an agent can watch for "ready" or an
error without a loop of calls.

## For the person: the Logs tab

The side's Logs tab, beside Terminal and Preview. It shows only when the
scope has a source, so a task without servers or runs has no extra tab.
One list, newest at the end, following new lines while at the end. A
source menu and an "Errors only" switch sit above it; a red line has
**Ask the agent to fix**, which puts the line in the task's reply box
for the person to send.

## Adding a source (other areas)

A source is core code (the simulator, containers, extensions, traces):

```rust
let id = core.logs().add(
    NewSource { project, session, kind: LogSourceKind::Device, key, label },
    None, // or Some(Arc<dyn Pull>)
);
core.logs().push(&id, None, text); // level None: guessed from the words
core.logs().end(&id);              // writes no more; its lines stay
```

`key` is unique among sources of its kind; adding the same kind and key
again takes the source back up and keeps its lines (a restarted server).
A source whose lines live elsewhere (a page's console in the browser
service, a run's log file) hands over a `Pull` instead of pushing: the
log asks it for new lines right before anyone reads, and every half
second while `logs_read` waits. A `Pull` keeps its own place, so a line
is handed over once.

Sources today: dev servers (push), page consoles (pull), long runs
(pull), simulators (push: one `log stream` a device in use, written to
the log of each session that uses it, or of the project when started
from the Simulator tab; a new crash report as one red line). Next:
emulators, compose containers, extensions'
`log_sources`, OpenTelemetry spans.

## Containers (docker compose)

- `Containers` (core service, real one in `crates/servers`): the person's
  own `docker`, read only. Every 3 s `docker ps -a --filter
  label=com.docker.compose.project` lists the containers whose
  `com.docker.compose.project.working_dir` is the project's root or a
  folder inside it; `docker logs --follow` follows each running one (its
  last 200 lines the first time, `--since` when it comes back). Ovra never
  reads the compose files and never starts, stops or runs anything in a
  container. After a failed list (no docker daemon) it waits 30 s.
- Watching starts the first time anyone (the person or an agent) reads the
  project's log with the project's own sources in scope, and lasts while
  Ovra runs. Without `docker` on `PATH` it is tried again after 5 minutes
  (`docker` is looked up at each try). A project added again with the same
  folder takes the watch over, starting with the current list.
- Each running container is a project source `container:<name>`, labelled
  by its compose service. A stopped one gets a last line "Stopped" and
  ends. Workers in a copy of their own do not see them, as with the
  project's own servers.
- A line is cut at 64 KiB as it is read; docker's own errors ("No such
  container") are left out. A stopped container's last lines still count.
- Agents read container output as they read server output, as untrusted
  data; a container that prints a connection string shows it to them.
- Not yet: projects whose folders nest both match a container, and only the
  first to read gets it; containers in the Monitor tab (CPU, memory) and a container
  that never stops being followed after Ovra closed the project.
