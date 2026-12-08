# Code mode: agents call Ovra's tools from a short Python script

Status: accepted 2026-12-07 (owner picked "yes, as in the spec"). The owner asked to build our own Code Mode on
Monty after the research (`/mnt/project-files/ovra/research/code-mode.md`).
ADR 0036. Tool group: `shell`.

## Problem

An agent that drives the browser, the simulator, logs or a database makes
one tool call per step. Each result (a page snapshot, a network list,
1,000 rows) goes whole into its context, and each step is a model turn.
Claude Code's own Code Mode does this in one step, but only in an
interactive terminal session; Ovra runs `claude -p` (checked with 2.1.337),
and other providers (Gemini, Codex) have nothing like it.

## What the agent sees

One tool, `run_code`, in group `shell` (with `run_long`), for workers
only (a lead steers workers and rarely chains tools), loaded on search
like the others. One tool and no group of its own keep a worker's tools
at start within their budget (1,599 of 1,600 tokens when it landed).

- `run_code(code)`: runs a Python script in Monty (pydantic's interpreter
  in Rust, MIT). Every Ovra tool the role may call from code is a function
  by its own name, with keyword arguments as in its schema, e.g.
  `browser_click(ref="e12")`. A call returns the tool's answer: parsed
  JSON when the text is JSON, else the text. A failed call raises
  `ToolError`. The value of the last expression is the result; `print`
  output comes back too.
- `find_api(words)`, a function inside the script: Python signatures, one
  line each with the first sentence of the description, of the Ovra tools
  that match `words` (a group's name or words in a tool's name or
  description). Only tools the caller's role may call and that code may
  call. A first script is usually `print(find_api("browser"))`.

Tools take keyword arguments only; a positional one raises `TypeError`.
The script has no files, no network, no environment and no imports beyond
Monty's built-in modules: each `open`, `os.*` or unknown import stops at
Ovra and is refused.

## What the person sees and what is checked

- Each call from code is decided as a direct call would be, before it
  runs: a stopping or ended session's script makes no more calls; the
  research, coordinator and plan-first checks (a planning part may read,
  never start a server or change a database); the role rules
  (`orchestration::decide`). Then it goes through `mcp-server` dispatch
  and the tool's own checks. It is recorded in the activity log as its
  own entry (`mcp__ovra__<tool>`, with the verdict), so the log lists what
  the code did, not only that it ran.
- Not callable from code: `ask`, `push`, `request_review`,
  `request_settings_change`, `start_task` (they wait for the person or
  end the agent's turn) and `run_code` itself. Every other tool is, but
  only as far as it goes without a card at the task's level: a call that
  would ask the person (a command outside the sandbox that no rule
  allows, a change to a database that asks, a tunnel, a desktop app, an
  extension draft's first use) is refused at that point with "make it
  directly", and the refusal is logged. Such a refusal is never kept as
  the person's answer (a database or simulator asks the agent's own call
  as before), and a script's call does not wait behind a card another
  call is showing. The browser refuses a script's `browser_open` or
  `browser_navigate` to an origin the person has not answered for, and a
  script on a page the person typed into; a navigation the page starts
  itself (a click, a redirect, the page's own script, a frame) to a new origin still
  shows its card and waits up to 20 s, then is refused as unanswered. Work a call hands to its own tasks (a long run's process
  asking for a key later) asks as usual.
- Keys (owner, 2026-12-07: "only login on the key's site"). A script
  that may call `browser_type` also gets `secret(name="NAME")`, which
  returns a handle (`<ovra-secret:NAME>`) for the project's key `NAME`,
  never its value. Ovra puts the value in place of the handle only when
  the handle is the whole `text` of a `browser_type` into a password
  field (`<input type=password>`: the browser masks it and does not
  copy it), on a page of the key's own host over HTTPS, and the session may
  use the key without asking (a `UseKey` rule or its earlier Allow);
  else the call is refused. A handle anywhere else is refused before
  the call runs. The call is logged with the handle.
- Then the page's origin counts as typed on by the person (scripts
  there ask, routes end). There, what could read the key back or change
  it past what cleaning recognizes asks as a script there does: every
  picture (a screenshot; `browser_inspect` also drops the element's
  markup, text and value), any key press but Enter, Tab and Escape,
  further typing, dragging and waits for text. Snapshots there show
  fields without their values. Every
  browser tool of the session, a filter over its requests and
  `logs_read` (a page's console, also a lead's read of its workers; its
  search and its wait run on the cleaned lines) answer, and fail,
  without the project's keys' values: also inside JSON inside JSON, as a
  URL or a form body carries them and as HTML text. When the values
  cannot be read just then, those answers fail rather than guess.
- No key is typed on an origin where the agent's own code ran in the
  session (`browser_eval`, routes, storage it set; marked before and
  after the call, as the page may move meanwhile), as it could read it;
  the page's origin is checked again right before typing. Code the agent
  serves itself (a dev server, a deploy) is not counted: a key bound to
  such a host can be read back by it, and so can a key site that writes
  the password to its own console or page in a changed form (also seen
  by a lead reading that log after the worker's session ended). `secret()` itself is not logged:
  it shows only whether a key of that name exists.
- Once a step on a screen fails, the script's later steps on a screen
  are refused, also when it caught the error; looks still run
  (`docs/specs/ui-guards.md`).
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
  ends only that run. The worker holds its own memory to 512 MiB, each
  OS its own way: `RLIMIT_DATA` on Linux; on macOS a thread that ends the
  worker when its footprint goes over (macOS does not count mappings
  against a data limit); on Windows a job of its own with a commit limit
  and no other processes. Best effort: where the OS refuses, time and
  calls still bound the run. (Monty's own `max_memory`, a clean
  `MemoryError` on every OS, needs `monty-alloc` as the binaries' global
  allocator: the likely later path.) The worker starts with an empty environment
  and, on Windows, no console window.
- Ovra reads at most 4 MiB per message from the worker (a call or the
  result); past that the run stops.
- Monty calls the host for any unknown name a script calls; the worker
  answers `NameError` for every name not in the run's list, and the core
  checks the list again before a call goes anywhere.
- One worker per run, started fresh. Once the agent is stopped, the
  script's next call is refused, which ends it; the worker is killed when
  its run ends or is dropped.

## Isolation

The interpreter refuses every file, network, environment and process
call itself, and the worker runs with an empty environment. On Linux the
worker also confines itself before the script's thread starts: Landlock
with no file access, no TCP and its scopes (where the kernel has them),
and a seccomp filter that refuses new programs, new processes, sockets,
reaching other processes and kernel surfaces such as `bpf` and
`io_uring`; files are refused by seccomp too, so a kernel without
Landlock still opens none. On macOS and Windows the containment rests on
the interpreter and the separate process only (owner 2026-12-07:
"enable everywhere"): Monty has no file, network, environment, import or
process calls, each tool call is decided like a direct one, and a crash
ends only the worker. The OS's own confinement there (Seatbelt, a
restricted token) can come later. The worker is only ever Ovra's own
binary: without its path, scripts are refused.

## Filters

`logs_read` and `browser_network` take `filter`, a Python condition on
one row's fields (`n, level, source, text`; `n, method, url, status,
error`), e.g. `status and status >= 400 and "/api" in url`. (Not
`where`: that is a Python keyword, so a script could not pass it.) Ovra
reads up to 500 rows, runs the condition in the same worker as scripts,
with only a `rows()` function, 5 s and one call, and returns up to
`limit` of the rows it holds for; `next` goes on after the last one
returned. A row the condition fails on (a missing field compared, say)
is left out; when it fails on every row, the tool answers the first
failure, wrapped as data (Python's message may quote the row). With
`wait_ms`, the read still ends at the first new line, matched or not;
`next` moves on. The condition is one line of at most 500 characters,
and one expression: its brackets close only what it opens. It
sees only rows the tool returns anyway and calls nothing, so it gives no
new reach. `db_query` has SQL's own `WHERE`.

## Where it lives

- `crates/core/src/services.rs`: `CodeRunner` (run a script, calls go to a
  `CodeHost`), fake in `fakes.rs` (runs `name {json}` lines).
- `crates/code-mode` (new, ADR 0036): `MontyRunner` (host side, tokio
  process, JSON lines) and `worker_if_asked()` (worker side, Monty).
  Depends on `ovra-core`, `monty`, `monty-types`, and on Linux
  `landlock`, `seccompiler`, `libc` (as `ovra-sandbox-linux`). Wired by `daemon` and
  `app`; their `main` calls `worker_if_asked()` first.
- `crates/mcp-server`: the two tools, the dispatch shared with
  `tools/call`, signatures from `tools.json`.
- `deny.toml`: `Python-2.0.1` allowed for `monty` only (CPython stdlib
  parts in the crate), `BlueOak-1.0.0` for `minicbor`/`minicbor-serde`,
  `Unicode-DFS-2016` for the two `unicode_names2` crates; all permissive.

## Not now

- Each call from code as its own row in the task conversation: the
  activity log lists them; the conversation shows the `run_code` row.
- The person's own MCP servers from code (Ovra as their gateway).

## Tests

- core: fake runner, the run reaches dispatch, refused tools, audit
  entries per call with the verdict, plan first, a stopped session.
- mcp-server: `find_api` lines, `run_code` with the fake.
- code-mode: real Monty worker in-process for the step loop; tests that
  spawn the worker binary (calls, memory on every OS, a result over 4 MiB),
  one for a refused `open`, one for the time limit, one that the Linux
  confinement leaves no files, network or programs.
- Token budget snapshot updated; `tool-budget.json` unchanged.
