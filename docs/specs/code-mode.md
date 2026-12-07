# Code mode: agents call Ovra's tools from a short Python script

Status: proposed 2026-12-07. The owner asked to build our own Code Mode on
Monty after the research (`/mnt/project-files/ovra/research/code-mode.md`).
ADR 0036. Tool group: `code`.

## Problem

An agent that drives the browser, the simulator, logs or a database makes
one tool call per step. Each result (a page snapshot, a network list,
1,000 rows) goes whole into its context, and each step is a model turn.
Claude Code's own Code Mode does this in one step, but only in an
interactive terminal session; Ovra runs `claude -p` (checked with 2.1.337),
and other providers (Gemini, Codex) have nothing like it.

## What the agent sees

Two tools in group `code`, loaded on search like the others:

- `find_api(words)`: Python signatures, one line each with the first
  sentence of the description, of the Ovra tools that match `words` (a
  group's name or words in a tool's name or description). Only tools the
  caller's role may call and that code may call.
- `run_code(code)`: runs a Python script in Monty (pydantic's interpreter
  in Rust, MIT). Every Ovra tool the role may call from code is a function
  by its own name, with keyword arguments as in its schema, e.g.
  `browser_click(ref="e12")`. A call returns the tool's answer: parsed
  JSON when the text is JSON, else the text. A failed call raises
  `ToolError`. The value of the last expression is the result; `print`
  output comes back too.

The script has no files, no network, no environment and no imports beyond
Monty's built-in modules: each `open`, `os.*` or unknown import stops at
Ovra and is refused.

## What the person sees and what is checked

- Each call from code goes through the same path as a direct call:
  `mcp-server` dispatch, the core's role and task checks. It is recorded in
  the activity log as its own entry (`mcp__ovra__<tool>`, decided by role),
  so the log lists what the code did, not only that it ran.
- Not callable from code: tools that wait for the person or change the
  task's course (`ask`, `answer`, `push`, `request_review`,
  `request_settings_change`, `start_task`, `spawn_agent`, `stop_agent`,
  `send_message`, `settle_review`, `set_steps`), the agent terminals
  (`term_*`, which ask outside a sandbox), and `run_code`/`find_api`
  themselves. The agent calls those directly.
- Images (screenshots) a call returns are kept and sent with the result;
  the script sees a short placeholder for each.
- The result and printed text are cut to 20,000 characters and the
  project's known secret values are replaced before they reach the agent.

## Limits

- 60 s of script time per run, not counting time inside tool calls; at most
  200 tool calls; recursion limit Monty's default. Over a limit the run
  stops with a plain error and the calls made so far stand.
- The interpreter runs in its own process (Ovra's own binary with
  `--ovra-code-worker`), so a crash in it (stack overflow, allocator abort)
  ends only that run. On Linux and macOS the worker limits its own memory
  (512 MiB, `RLIMIT_AS`/`RLIMIT_DATA`); on Windows only time is limited.
- One worker per run, started fresh; stopping the agent's turn kills it.

## Where it lives

- `crates/core/src/services.rs`: `CodeRunner` (run a script, calls go to a
  `CodeHost`), fake in `fakes.rs` (runs `name {json}` lines).
- `crates/code-mode` (new, ADR 0036): `MontyRunner` (host side, tokio
  process, JSON lines) and `worker_if_asked()` (worker side, Monty).
  Depends on `ovra-core`, `monty`, `monty-types`. Wired by `daemon` and
  `app`; their `main` calls `worker_if_asked()` first.
- `crates/mcp-server`: the two tools, the dispatch shared with
  `tools/call`, signatures from `tools.json`.
- `deny.toml`: `Python-2.0.1` allowed for `monty` only (CPython stdlib
  parts in the crate; permissive).

## Not now

- Secret handles (`secret("NAME")` substituted by Ovra in a call's
  arguments, never seen by the script): next step, after the first
  measurements.
- Each call from code as its own row in the task conversation: the
  `run_code` row lists the calls for now.
- The person's own MCP servers from code (Ovra as their gateway).

## Tests

- core: fake runner, the run reaches dispatch, refused tools, audit
  entries per call.
- mcp-server: signatures snapshot, `find_api`, `run_code` with the fake.
- code-mode: real Monty worker in-process for the step loop; one test
  that spawns the worker binary, one for a refused `open`, one for the
  time limit (fake clock where Monty allows, else a small limit).
- Token budget snapshot updated (`tool-budget.json`).
