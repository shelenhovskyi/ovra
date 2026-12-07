# A debugger for agents (DAP)

Status: accepted 2026-12-07 (the owner said yes on a decision card,
with the new crate). The owner took item 5 of the agent tools page
(https://claude.ai/artifact/7rvBEDXnWXNK6VpxdJuqag) with the rest of the
list: "debug_start, debug_break {file, line, cond}, debug_stack,
debug_eval, debug_continue; the agent's breakpoints show in the editor;
the history says `Stopped at Cart.swift:42`; one Debug Adapter Protocol
client for lldb-dap, debugpy, js-debug, delve."

## Problem

An agent that hunts a bug adds print lines, runs, reads, removes them and
runs again. It cannot stop the program where the bug is and look at the
values, as a person does in a debugger. The prints also end up in its
changes when it forgets one.

## What changes

Workers get six Ovra tools in a new group `debugger` (prefix `debug_`,
loaded on search like every worker group, `docs/specs/tool-groups.md`):

| tool             | input                                                  | answer                                                                                             |
| ---------------- | ------------------------------------------------------ | -------------------------------------------------------------------------------------------------- |
| `debug_start`    | `command`, `description`, `breakpoints?`               | where it stopped first, or how it ended (waits up to 60 s)                                         |
| `debug_break`    | `file`, `line`, `condition?`, `remove?`                | whether the debugger could place it (the line it moved to)                                         |
| `debug_continue` | `step?` = `over`, `into`, `out`, `stop` (none: run on) | where it stopped next, or how it ended (waits up to 60 s); `stop` ends the program and the adapter |
| `debug_stack`    | `thread?`                                              | the stopped thread's frames, the top frame's locals, one level                                     |
| `debug_eval`     | `expression`, `frame?`                                 | the value, cut at 2,000 characters                                                                 |

Stopping is a step of `debug_continue`, not a tool of its own, to keep
the worker's tool list within its token budget.

One debug session per agent session at a time; `debug_start` while one
runs ends it first. A wait that runs out says "still running" and the
agent calls `debug_continue` again, or with step `stop`. The session ends with
the agent's turn being stopped or the task ending, like its long runs.

Ovra picks the adapter by how the command starts, as `profile_run` picks
its profiler (only ones the person installed; a missing one is named in
the answer with how to get it, never installed by Ovra):

| command starts with                                             | adapter                                                 | speaks over |
| --------------------------------------------------------------- | ------------------------------------------------------- | ----------- |
| `python script.py ...`, `python -m module ...` (pytest too)     | debugpy (its adapter, without the folder on `sys.path`) | stdio       |
| a built program (`./target/debug/app`, `.build/debug/App`, ...) | `lldb-dap` (C, C++, Rust, Swift, Zig)                   | stdio       |

The command is split into words (leading `NAME=value` words become the
environment); a pipe, `&&`, `;` or redirection is refused with a sentence,
because a debugger launches one program.

Not in v1 (see "Not now"): delve (`dlv dap` speaks only over TCP) and
js-debug (a TCP server the person rarely has).

### Safety

- The program the agent debugs is decided exactly as `run_long` decides a
  command (`Core::agent_command`): the same rules, Bash allow lines,
  access level and asking. Debugging runs nothing the agent could not run.
- The adapter is started with the decided command's sandbox: in a
  sandboxed session the adapter and the program run inside it; without a
  sandbox they run as the agent's Bash would (owner's principle, works
  without the sandbox).
- `debug_eval` and breakpoint conditions run code inside the program the
  agent itself launched, and are not asked again. In a sandbox that code
  stays in the sandbox. Outside one no rule would see it, so there only
  the task's own code is debugged: a script or built program inside the
  session's folder by a relative path, or `python -m pytest`; `/usr/bin/...`
  or `python -m <module>` is refused, before the person is asked on a
  computer without a sandbox. A bare `pytest` is refused for
  `python -m pytest`, so the debugged Python is the one named.
- lldb-dap reads LLDB commands (`platform shell`, `script`) in the `repl`
  context, so its expressions go in the `watch` context, which only
  evaluates in the program; debugpy's go in `repl`.
- The adapter gets the environment an agent's long run gets
  (`child_path::KEPT_ENV`, the login `PATH`, the sandbox's own), never
  Ovra's own variables.
- Attaching to a process Ovra did not start (`attach`, a pid) is not
  offered: it could reach the person's own programs, and needs root on a
  Mac.
- Reverse requests from the adapter: `runInTerminal` and
  `startDebugging` are refused (the program's output goes to the debug
  console; child processes are not followed, `subProcess: false`).
- Values, frame names and the program's output are untrusted data in the
  answers, cut to size.

### The person sees it

- The agent's breakpoints show in the editor for the files of its task
  (by the same path in the project), as an accent edge on the line with
  the tooltip "Agent's breakpoint"; the line where the program stopped is
  tinted while it is stopped (`ui/src/editor/debug-marks.ts`).
- Next, after the first real use: one line per stop in the task's
  conversation ("Stopped at Cart.swift:42", a link that opens the line)
  and "Debugging ended"; the program's output as a source in the task's
  Logs tab; the running-now popover listing a debug session with Stop.
  Until then the tool rows of the conversation say what the agent did.

## How it is built

- New crate `crates/debugger` (`ovra-debugger`): the `Debuggers` service.
  It starts the adapter from a decided `CommandLine` with piped stdio,
  frames DAP messages (`Content-Length` headers), matches responses to
  requests and hands events on. It knows no adapter and no tool: the core
  sends `initialize`, `launch`, `setBreakpoints`, `configurationDone`,
  `continue`, `next`, `stepIn`, `stepOut`, `stackTrace`, `scopes`,
  `variables`, `evaluate`, `disconnect` as JSON.
  Allowed edges: `debugger -> core` only (like `pty`).
- `crates/core/src/services.rs`: trait `Debuggers` (`start(line) -> id`,
  `request(id, command, arguments) -> body`, `events(id)`, `stop(id)`),
  a scripted fake adapter in `fakes.rs`.
- `crates/core/src/agents/debug.rs`: the tools, adapter choice and launch
  arguments per adapter, the one-session-per-agent state, the waits and
  the answers' text.
- Protocol domain `debug`: request `debug.marks {project}` and event
  `debug.changed {project}`: each
  breakpoint (file relative to the agent's folder, line) and where a
  program stands stopped. The phone gets neither.
- UI: `ui/src/editor/debug-marks.ts` draws the marks from `debug.marks`
  for the open file.
- `tools.json` gets the six tools (security code: an independent reviewer
  before it lands); about 800 tokens against the worker budget.

Order: the stub crate and `crate-graph.json` edge land first; then core
and tools with the fake adapter; then the editor marks; then checks
against real debugpy and lldb-dap on Linux.

## Not now

- delve and js-debug (TCP adapters): a sandboxed session has its own
  network namespace, so Ovra would need a bridge from the sandbox's
  loopback; next, after v1 is checked.
- Attaching to running processes, the person's own debugging (Run and
  Debug for people), data breakpoints, and following child processes.
- iOS apps: Xcode's own MCP already gives lldb for those (item 12).
