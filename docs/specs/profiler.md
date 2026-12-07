# One profiler for an agent's commands

Status: accepted 2026-12-06. The owner took item 7 of the agent tools page
(https://claude.ai/artifact/7rvBEDXnWXNK6VpxdJuqag) with the rest of the
list: "profile_run, Ovra picks the profiler by language (samply, py-spy,
node --cpu-prof, go pprof), only ones the person installed; the agent gets
a short top 20, not the raw file; a flame graph in the Monitor tab."

## Problem

An agent asked to make something faster guesses where the time goes, or
runs a profiler whose output (megabytes of JSON or a binary file) it
cannot read in its context. The person never sees what it measured.

## What changes

Workers get one Ovra tool, `profile_run {command, description}`, in a new
tool group `profiler`. Ovra wraps the command in the profiler for its
language and runs it as a long run (`docs/specs/long-runs.md`):

| command starts with                                | profiler | how                                                               |
| -------------------------------------------------- | -------- | ----------------------------------------------------------------- |
| `python...`, `pytest`, `uv run`, `poetry run`, ... | py-spy   | `py-spy record --format speedscope --subprocesses -- sh -c <cmd>` |
| `node`, `npm`, `npx`, `pnpm`, `yarn`               | node     | `NODE_OPTIONS=--cpu-prof --cpu-prof-dir=<dir>` for the command    |
| `go test`                                          | go pprof | `go test -cpuprofile`, then `go tool pprof -traces`               |

`bun` and `deno` take no `--cpu-prof`, and other programs are not
profiled yet: the tool refuses them with a sentence that says what it
takes, before anything is asked.

- **Same access as the command itself.** The whole wrapped line is decided
  as the session's Bash call would be (`Core::agent_command`): the person
  sees and answers for exactly what runs. py-spy exits 0 whatever its
  child did, so the child's exit code is kept in a file and used. In a sandbox it is wrapped
  there. Nothing new is allowed; no switch is needed. The agent's own words
  run in a shell of their own inside the wrapper, so they cannot change
  what it cleans up. A Claude deny rule for a word the wrapper uses
  (`mktemp`, `printf`, `cat`, `rm`) refuses every profiled run: it fails
  closed.
  py-spy reads its child's memory; a sandbox that forbids that makes the
  run fail with py-spy's own message, as the same command typed in Bash
  would.
- **Only profilers the person (or the agent) installed.** When py-spy is
  not on `PATH` the run ends with exit code 127 and says how to install it
  (`pipx install py-spy`), which the agent may do as any other command.
- **The profile travels in the log.** The profiler writes to a folder from
  `mktemp -d` (writable in the sandbox too); after the command the wrapper
  prints a marker line and the profile into the run's log, then removes
  only the files it wrote. Ovra reads the log's last 32 MB and splits it at
  the last marker.
- **Its end wakes the agent** as a long run's does, with the exit code and
  a short summary instead of the log's end: the 20 functions with the most
  time of their own and the 10 with the most with what they call, each
  with file:line where the profiler gives it and its share of the
  samples, then the end of the command's own output. All of it is
  untrusted data; a frame name is cut at 200 characters.
- **The person sees it.** The task's Monitor tab shows the task's last
  profiles (its parts' too, the last 30 in memory, each with its 2,000
  heaviest stacks) as a flame graph (icicle: callers on top, width =
  share of samples) with the description; hover names a frame and its
  share, a press shows only its calls, Whole run goes back. The tab is
  there once a task has a profile, even with Resource usage off.
  Protocol `profiles.list {session}` and the event `profiles.changed`;
  the phone gets neither. A profiled run's Logs source stops at the
  marker, so the profile itself never shows as log lines.

The parsers (py-spy's speedscope JSON, whose names are escaped, Node's `.cpuprofile`
JSON, `go tool pprof -traces` text) live in the core
(`agents/profile.rs`), pure functions with tests; their formats were
checked against py-spy 0.4.4, Node 22 and Go 1.24 on Linux.

## Not now

- Native programs (samply on a Mac, perf on Linux): samply's saved profile
  needs its symbol file to name functions; next, once it is checked on a
  Mac.
- `target: server | pid` (attach to what already runs): py-spy and samply
  need root or a signed helper to attach on macOS.
- py-spy on macOS needs root even for a program it starts itself, so
  `profile_run` with Python works on Linux only for now;
  Python's own cProfile is the likely fallback there. A server is profiled by
  running its start command through `profile_run` instead.
- Memory profiles, and Instruments (item 12) and the browser's own
  profiler (item 23), which have their own tools.
