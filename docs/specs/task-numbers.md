# Task numbers

Status: built (owner's architecture round, 2026-12-10, item 1: "measure first").

Changes to how tasks run (a task graph, a living spec, a checker) are judged
against numbers, not impressions. Every task keeps what it spent and how it
went; a script turns them, and Ovra's history, into a baseline.

## What each task keeps

`stats.tasks` (`TaskNumbers`, `crates/core/src/protocol/stats.rs`), counted
afresh each time the task's lead ends a turn or stops, and kept after Ovra
forgets the task's sessions (it keeps the last 50 ended sessions per
project), up to 2,000 tasks:

- tokens in and out, Claude's subagents' tokens (`helper_tokens`, from the
  CLI's `model_usage_since_last_result`) and cost, over the lead and its
  agents;
- time: first to latest message, and how long turns ran (`busy_ms`, the
  CLI's `duration_ms`; older turns from message times);
- handoffs: messages the lead sent its agents, Ovra's notes to the lead
  about them;
- rework: turns the lead (or the person, for one agent alone) started an
  agent on after its first turn ended; the script adds "Ask for changes";
- the person's own messages to the task.

Keep and Discard, who decided them, and the tool calls the person allowed
by hand are in the activity log by session, which Ovra never prunes; the
script joins them by the task's `sessions`.

Nothing is shown in the window: usage and cost displays are opt-in
(owner, 2026-11-25), so a view comes later behind a Settings switch.

## The baseline script

`scripts/task_numbers.py STORE [--claude SUMMARY] [--out DIR]` reads a copy
of `projects.sqlite3` (made with sqlite3 `.backup`, which takes the WAL
too), read only. Per task it writes `tasks.jsonl` and `tasks.csv`, per
Coordinator line what it became (answer, task, passed on, asked back) in
`routes.jsonl`, and medians by kind in `summary.json`. Tasks Ovra still
keeps are counted from their transcripts; older ones from the numbers it
kept. `--claude` adds subagent tokens from a summary of Claude's own
transcripts, one line per CLI session (`usage.main` / `usage.subagents` by
model).

## Typical asks

Lines that a person had to correct (asked again, repeated, reworded within
minutes, "that's not what I meant") are the cases the role prompts are
checked against after each change: "this should become a task, this an
answer" (`agents/evals/routes.jsonl`, `just routes`).
