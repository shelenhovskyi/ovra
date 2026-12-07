# 0013. Research sessions: read-only agents with their own cap

- Status: accepted (owner, 2026-11-25)
- Date: 2026-11-25

## Context

Many questions need an agent that only reads: "how does the review flow
work", "which crates call the sandbox", "what do other editors do here".
Today such a question takes a direct session (which holds the project's
direct-writer lock and records a baseline) or a worker (which makes a
worktree). Both count against the cap of 3 working agents, although a
reader uses no disk and runs no builds. ADR 0005 knows only two modes,
`direct` and `isolated`.

## Decision

- A third session mode, `research`. The session runs in the project's main
  checkout, which its sandbox shows read-only (`SandboxProfile::
  work_dir_read_only`). No worktree, no baseline, no review item, no
  direct-writer lock, no dev-server ports.
- Its tools are Claude Code's `Read`, `Grep`, `Glob`, `WebSearch` and
  `WebFetch` (`--tools`). No `Write`, `Edit`, `Bash`, subagents or IDE
  tools. The core refuses any other tool a research session asks for
  (`DecidedBy::Role`), so the rule holds even where no sandbox runs.
- `WebSearch` runs on Anthropic's side. `WebFetch` (amended 2026-12-07,
  owner's choice: a report should be able to read the docs page it found)
  reads a page through the session's own network: its netproxy where a
  sandbox runs, so a host off the list is refused and shown as for any
  agent; open where none runs. Both are allowed without asking unless a project
  policy rule asks or denies. Residual risk: a prompt injection in a file,
  a search result or a page could put project text into a query or a URL,
  which reaches the search provider's or that host's logs (the transcript
  reaches Anthropic anyway). Every call is in the audit log; a `deny`
  rule turns either off. A start with `no_web` drops both for one
  session: Ovra's own features whose prompts carry other people's text
  (the git panel's commit bodies and diffs) use it, since that text could
  steer a page read to a URL that carries the project out. The core sets
  it by itself for text from GitHub: a start or a message with an `Issue`
  or `Check` context item (the session loses the web from then on), and
  an event schedule's run.
- Only the user's own Claude settings load (`--setting-sources user`), even
  in a trusted project: a project hook would run outside the tool list,
  and research has no review that would show what it changed.
- Research sessions have their own cap per project, 2 by default, set in
  Settings (`agents.set_research_limit`, kept in `AgentSettings`). They do not
  count against the worker cap of 3, nor workers against theirs. A start
  beyond the cap is refused, like a person's direct start.
- The answer is a report in the transcript. The person may save it under
  `docs/research/` ("Save as doc", written by the UI through `fs.*`, never by
  the agent) or hand it to a new task ("Turn into task", which fills the
  task form; the person starts it).

## Consequences

- Every place that switches on `SessionMode` handles `research`; most only
  check for `direct` or `isolated` and leave it out naturally.
- The Linux sandbox binds the work dir read-only and makes nothing in it.
  The Windows sandbox gives a read-only session a SID of its own, which no
  grant names, and denies that SID every change to the work dir, so an
  earlier direct session's grants do not reach it (amended 2026-11-29;
  `docs/specs/sandbox-windows.md`, "Read-only sessions"). Without a sandbox
  (macOS today) the tool list and the core's refusal are what keep it
  read-only.
- Research still spends the user's subscription limits; the cap and
  Settings say so. Resource balancing counts research sessions as light.
- Amended 2026-11-29 (`docs/specs/second-opinion.md`): a research session
  started with `review` reads that open review item's own folder (a
  worker's worktree, with the main git folder read-only) instead of the main
  checkout. Gemini and Codex run research only this way, in a worker's
  worktree; their asked calls are refused unless they read, search or think.
