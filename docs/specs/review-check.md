# Check before review, and starts that wait for a place

Status: both features approved by the owner on 2026-11-25 (from the review
of an agent's ideas); the details below are the agent's, within that
approval. "Honest done" (person's own sessions, saved results, weakened
checks) added 2026-11-27, approved with the owner's improvement list. Builds on `docs/specs/orchestration.md`,
`docs/specs/worktree-setup.md` and `docs/specs/agent-resources.md`.

## 1. Check before review

### Problem

A worker says "done" and asks for review. The person opens the diff
without knowing whether the project still builds and its tests pass, and
finds out only after Keep.

### Behaviour

- The person defines one check in `.ovra/check.json` of the main checkout:

  ```json
  { "command": ["just", "check"], "timeout": 600 }
  ```

  A program and its arguments, without a shell; `timeout` in seconds,
  default 600, at most 3600. `.ovra` is protected, so only the person
  changes it, and the file is read from the main checkout, never from the
  worker's worktree. Without the file Ovra runs the check it finds (below),
  else nothing runs and nothing shows. A
  broken file shows as a failed check whose log says what is wrong.
- When a worker asks for review (`request_review`, its own or its
  coordinator's), Ovra runs the check once in the worker's worktree, as
  soon as the worker's turn ends, so it judges the files the worker
  finished with. A new request starts it again; the earlier run is
  killed. An unfinished run is also killed when the review is decided
  (before Keep or Discard touches files) or the worker ends.
- **Where it runs.** Exactly where worktree setup runs: the pod of the
  worktree (`servers::run_steps`, `DevServers::setup` with one step), the
  agent's sandbox without the agent's state, with the project's package
  caches and a netproxy with the project's allowlist. The check runs the
  worker's code, so it gets no more than the worker has. The same
  environment as a setup step. Where there is no sandbox and pods may run
  without one (macOS with its sandbox off), it runs there with the
  person's rights, as the agent's own commands do at Auto
  (`docs/specs/auto-level.md`, default 2). Each run is an Activity line
  ("Check ran", its command). Agents can write `.ovra/check.json` and what
  it runs, so for a task below Auto the check first `asks`: the review
  shows the whole command ("The check runs on this computer as you, with
  no sandbox") with Run it, which sends `review.run_check` with the
  command seen. That command then runs by itself in that project for the
  rest of this run of Ovra; a changed command asks again, and a command
  with hidden characters cannot be let run (owner 2026-12-06). Not from
  the phone.
- **A person's own agents.** A session the person started (one agent here,
  in the main checkout, or one agent in its own copy) has nobody to ask for
  review: its check runs when a turn ends with changes by the agent that no
  check has judged yet. A direct session's check runs in the main
  checkout's pod, where its dev servers run. Workers of a task with a
  coordinator still run it only when review is asked for.
- **Stale results.** When the agent works again (a comment, a message), an
  unfinished check is killed. A finished result stays with the item, with
  the look of the files it judged; once the files differ it shows as
  "on earlier files", and the person can press Run again
  (`review.run_check`), as for a failed check. A turn that changes nothing
  keeps the result.
- The run does not take one of the agent places: it is short, and the
  worker it belongs to is idle while it runs.
- Its output comes from code an agent wrote: it is shown as plain text
  with terminal escapes, control characters and direction overrides
  removed, and reaches an agent only when the person presses "Ask the
  agent to fix it".
- A check that did not pass shows its output under its row (owner,
  2026-12-14): the earlier lines that name a failure, then the last 20
  lines; Show all and Copy give the whole log. "Ask the agent to fix it"
  sends the same lines with more of the end. A failed check the agent ran
  itself shows its command's output the same way.
- A finished result is saved with the review item and survives a restart.
  Its log stays in memory and keeps the last 2000 lines (each cut at 2000
  characters); a run that did not pass also saves its last 400 lines (at
  most 64 KiB) with the result, so why it failed outlives a restart; a
  passed run has no output after a restart.

### A check Ovra finds (owner, 2026-12-05)

Without `.ovra/check.json` Ovra runs the project's own test entry point,
read from the main checkout, in the same pod: a `test` recipe in a
justfile or Makefile (`just test`, `make test`), else a real `test`
script in package.json (`npm test`), else `cargo test` for Cargo.toml,
`go test ./...` for go.mod, `python3 -m pytest -q` for pytest's config or
test modules. A failure holds Ovra's keep as the person's check does. A
runner that is missing or never started here (exit 127, "command not
found", "No module named pytest", pytest's "no tests ran") is "Not run"
and holds nothing; a run that timed out failed. The person's file always
wins; `{"command": ["true"]}` turns the found check off.

### What the person sees

- Reviews, on the item: one quiet line under the summary, "Check running",
  "Check passed" or "Check failed" (with "timed out" or the exit code),
  never a toast or notification. "Show log" opens the output as plain
  text. Nothing when the project has no check.
- The list row gets no marker: the state line is enough.

### Slower than usual

Ovra keeps the times of each project's last 10 passed checks (saved with
the tasks). Once there are three, their median is the usual time. A run
that went to its end (passed, or failed with an exit code) and took at
least twice the usual time and at least 30 s more says so on its line:
"Passed · 2 min, usually 40 s". Nothing shows otherwise, and a check of a
few seconds never does. Only passed runs count towards the usual time.

### Weakened checks

Agents that cannot make a test pass sometimes edit the test, skip it or
silence the check, then say they are done. Ovra reads the diff, not the
agent's words. `review.warnings { id }` lists what the agent's own changes
do to tests and checks: a deleted test file, edited lines of an existing
test, removed assertions (more removed than added), skipped or `only`
tests, silenced lint, type or compiler checks (`eslint-disable`,
`@ts-ignore`, `#[allow(`, `# noqa`, ...), and changed check config (CI
workflows, `justfile`, lint, type and test runner config). Test files are
found by the usual names. The bare JavaScript runner calls (`fit(`,
`xit(`, `xdescribe(`) count outside a test file only with a name string
first, since a page's own `fit()` takes none; every other skip counts in
any file. At most three line warnings per file and kind.
Reviews shows them as a quiet "Look closer" list under the check line; a
press opens that file's diff. Nothing blocks Keep: changing a test on
purpose is normal work. The lines come from the agent and are shown as
plain text, cut at 160 characters, without hidden characters.

### Protocol

- `ReviewItem::check: Option<ReviewCheck>`: `state` (`running`, `passed`,
  `failed`, `not_run`), `command` (as shown), `detail` (why it failed, in
  words), `stale` (it judged files that changed since), `slow`
  (`took_secs`, `usual_secs`, only when it was slower than usual).
- `review.check_log { id }` answers `review.check_log { lines }`.
- `review.run_check { id }` runs it again for an open item; answers `ok`.
- `review.warnings { id }` answers `review.warnings { warnings }`.
- `review.warnings` also lists added lines of the agent's files that look
  like keys or passwords (kind `key`, `text` names what it looks like,
  never the line): known token prefixes, private key blocks, JWTs and
  `password = "..."` with a random-looking value. The decision bar and
  Upload's dialog show them as one line with Remove from change and
  It's fine; `review.key_fine { id, path, line }` stores a hash of that
  file and line text on the task, so it is not warned about again.
- `review.changed` is sent when a check starts and ends.

### Not now

- Telling the coordinator the result, so it can send the worker back.
  Useful, but it puts command output in front of an agent; a follow-up
  with its own review.

## 2. Starts that wait for a place

### Problem

At the limit (Settings, 1 to 8, default 3), a person's "In this folder"
start is refused, and they have to come back later and type it again.

### Behaviour

- A person's start past the limit waits `queued`, as workers already do,
  and starts on its own when a place frees, oldest first, workers and
  people's starts in one line. Starting it was still the person's action
  (ADR 0006): Ovra only delays it. The shortage gate of
  `docs/specs/agent-resources.md` applies to the whole line.
- A waiting direct session takes the main checkout's writer lock and
  baseline when it is queued, so two waiting direct starts cannot both
  run later; the second is refused as today.
- `AgentCapacity::waiting`: the waiting sessions of the project, in the
  order they start, so the UI shows a position.
- Cancel is Stop on a waiting session: it never starts. Messages to it
  are refused, as for a waiting worker.

### What the person sees

- Start stays enabled at the limit; the hint under the box says "All 3
  agents are busy. This starts when one finishes."
- The row says "Waiting, 2nd in line"; its menu offers "Cancel".

## Tests

Fakes only: queued start of a person's session and its start when a place
frees, its position, cancel; check runs on request with the fake
`DevServers`, passes, fails, times out, broken file, no file, dropped when
the worker works again, log. UI unit tests for the line and the log.
