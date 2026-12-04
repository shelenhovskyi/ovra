# 0029. Long runs owned by Ovra

- Status: proposed. The owner approved the direction on 2026-12-04, after
  a test run died with its agent's process at 18:02.
- Date: 2026-12-04

## Context

Agents run long commands in the background of their own process. That
process restarts more often than a long run lasts (a new Ovra build, an
account switch, a crash), and the command dies with it. Telling the agent
afterwards (`agents::background`) saves the task but not the run.
Details: `docs/specs/long-runs.md`.

## Decision

- Ovra's MCP tools get `run_long` {command, description}. The core runs
  the command, not the agent: it outlives the agent's process.
- The command passes the same decision as the session's own shell call
  (policy, level, the person's question, role and plan-first rules) and,
  where the session's commands are contained, the same `Sandbox::wrap`
  with the session's profile and no agent state. It never gets more
  access than the agent's own command.
- A new service trait, `LongRuns`, runs it with its output to a log file
  in Ovra's data; `ovra-pty` implements it. The run joins the session's
  background list, and its end wakes the agent with an Ovra note: exit
  code, the log's end, the log's path.

## Consequences

- A long test run survives restarts of the agent; only quitting Ovra or
  the person's Stop ends it.
- `tools.json` grows by one tool that runs commands: security code, no
  more reach than Bash, reviewed as such.
- The core holds the list of runs in memory; Ovra's quit cuts them like
  the agent's own background work.
