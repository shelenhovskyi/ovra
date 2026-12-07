# 0036. Code mode: agent scripts call Ovra's tools through Monty

- Status: accepted (owner, 2026-12-07: "take our own code mode on Monty into
  work", then "yes, as in the spec")
- Date: 2026-12-07
- Extends: ADR 0007 (MCP tools), tool groups (`docs/specs/tool-groups.md`)

## Context

Agents spend tokens and turns on long chains of Ovra tool calls whose
results they only filter. Claude Code's Code Mode is interactive-terminal
only and Claude-only. Research (`research/code-mode.md`) compared
Cloudflare's `@cloudflare/codemode` (TypeScript, Workers), `pctx_code_mode`
(Deno/V8), QuickJS and Monty; Monty (Python subset in Rust, MIT, 1.x) has
a pause-on-host-call API that fits Ovra's async dispatch, and models write
Python well.

## Decision

- A new crate `crates/code-mode` runs agent scripts in Monty inside a
  worker process (Ovra's own binary, `--ovra-code-worker`). The core gets
  a `CodeRunner` service trait; `mcp-server` adds `run_code` (group
  `shell`), with `find_api` as a function inside scripts.
- Every call a script makes goes through the same dispatch and checks as a
  direct call and is recorded in the activity log as its own entry. Tools
  that wait for the person or steer the task are not callable from code.
- The script gets no files, network or environment.

## Consequences

- About 11 MB more in the app and daemon binaries, about 50 s more for a
  clean build (measured 2026-12-07), 57 new crates.
- `deny.toml` allows `Python-2.0.1` for `monty` (permissive).
- A new attack surface (an interpreter running agent-written code) that
  gives no new reach: a script can do only what the agent could do with
  direct calls. Security reviewer verdict before it lands.

## Amendment (2026-12-07): every OS

The owner chose "enable everywhere": scripts run on macOS and Windows
too, contained by the interpreter (no file, network, environment, import
or process calls; only the functions the core lets the script call, each
decided like a direct call) and by the worker being its own process. On
Linux the worker still confines itself with Landlock and seccomp. The
OS's own confinement on macOS and Windows (Seatbelt, a restricted token)
can follow; until then a flaw in the interpreter would run with the
person's rights there, not in a sandbox.
The worker holds its memory on every OS (`crates/code-mode/src/memory.rs`),
the one module of that crate allowed unsafe code.

## Amendment (2026-12-07): what a script may call

The owner chose to let scripts make every call that would pass without a
card at the task's level (long runs, local database changes, the
profiler, agent terminals, the debugger). Not callable from code: `ask`,
`push`, `request_review`, `request_settings_change`, `start_task` and
`run_code` (and `propose_agreement`, which shows a card like `ask`). Any
other call that would put a card to the person is
refused when it comes to that (`code::from_code`, checked in
`AgentHost::ask_person_by`), so a script never waits for the person and
never gets more than the agent's own call would unasked; only a
navigation a page starts itself (a click, a redirect, the page's own script, a frame)
to a new origin can still wait up to 20 s for the browser's own card.

## Amendment (2026-12-07): keys

The owner chose that a script may type a project key only to log in on
the key's own site: `secret("NAME")` gives a handle, and Ovra swaps it for
the value only as the whole text of `browser_type` on an HTTPS page of
that key's host, when the session may use the key without asking. The
page then counts as typed on by the person, and the session's browser
tools answer without the keys' values.
