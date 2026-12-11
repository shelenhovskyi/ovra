# Architecture

All logic lives in the Rust core. The UI and the OS are replaceable layers
around it, so the same code runs in the Tauri window, in a browser (headless
mode) and in tests.

```
 Tauri window (WKWebView / WebView2 / WebKitGTK)     Browser (headless mode)
        |  Tauri IPC: ovra_call + "ovra://frame"           |  WebSocket /ws?token=
        v                                                  v
   app/ (ovra-app)                                 crates/daemon (ovra-daemon)
        \______________________  ______________________/
                               \/
                     crates/transport  (JSON frames, WS endpoint)
                               |
                         crates/core  (state, events, agents, orchestration)
                               |
                       crates/services  (service traits, fakes, path checks)
                               |
                       crates/protocol  (messages, one module per domain)
                               |
        services wired in by app/daemon: fs-index, store, opener, ...
```

Today the app builds the core in the window's own process. ADR 0040
(`docs/specs/background-core.md`) moves it into a background process of
its own on macOS and Linux: the process exists (`ovra --ovra-core`,
`app/src/core_main.rs`), the window's link to it is not switched on yet.
The window also serves a control socket for the person's maintenance
agents (`just ctl`, `docs/specs/control-socket.md`): a short list of
reads and tidy-ups, passed over the same link.

## Services

The core never touches the OS. Each OS-facing capability is a trait in
`crates/services/src/`, one file per domain (`FsService`, `ProjectStore`,
`Opener`, ...), re-exported by the core as `ovra_core::services`,
implemented in its own crate and wired in by `app` and `daemon` through
`Core::builder()`. Services that are not wired answer `unavailable`. Every
trait has an in-memory fake in `crates/services/src/fakes/` that tests in any
crate can use (the `fakes` feature). The seams that name the core's own
types (agent runtimes, language servers, code mode, the phone companion)
stay in `crates/core/src/services/` until they get seams of their own
(ADR 0043). Client paths are checked
by `RelPath::parse` before they reach a service, so a request cannot leave its
project.

## Frames

Both transports carry identical JSON frames (`crates/transport/src/lib.rs`):

- client to core: `{"id": 1, "method": "fs.list_dir", "params": ...}`
- core to client: `{"id": 1, "result": ...}`, `{"id": 1, "error": ...}`,
  or `{"event": ...}` for pushed events.

The UI's `FrameRouter` (`ui/src/lib/transport.ts`) matches replies to calls and
fans out events; only the wire under it differs.

Things only a desktop window has stay outside the core and the frames: the
system's folder dialog (`ovra_pick_folder`) and dropped paths. They are
optional `Transport` members (`pickFolder`, `onDrop`) that headless mode
lacks, and a path from them goes to `projects.add` like a typed one. A drop
onto the file tree copies into the project by the drop's id
(`importDrop`, `ovra_import_drop`): the app keeps the dropped paths, and
no source path goes from the page back to the app. Every
window command is listed in `app/build.rs` and needs its own entry in
`app/capabilities/`.

## Headless mode

`ovra-daemon` binds to 127.0.0.1 only, generates a token per launch, prints
`OVRA_URL=http://127.0.0.1:<port>/?token=<token>` and serves `ui/dist`.
WebSocket connections need the token and, from browsers, an allowed `Origin`.
This is what lets agents in a Linux cloud container run Playwright e2e tests.

## Agents (phase 2, ADR 0004, ADR 0006)

Each Claude session is a `claude -p` process from the user's own Claude Code
installation, signed in with the user's own account. `crates/agent-runtime`
starts it and speaks stream-json on stdio: messages stream out, tool approvals
arrive as `can_use_tool` control requests and go to the core's approval flow.
Ovra never touches credentials. Other agents (Gemini CLI, Codex) speak ACP
through one generic adapter, `crates/acp-client` (ADR 0011). Claude can also
run in an interactive terminal, off by default
(`docs/specs/claude-terminal-fallback.md`). An Agent SDK sidecar (ADR 0004)
may come later. All of them sit behind one `AgentRuntime` trait in the core.

Sessions run either `isolated` (own git worktree) or `direct` (the main
checkout, at most one per project; review is a diff against a baseline
snapshot taken at session start). See ADR 0005.

Sessions and their transcripts are kept across restarts (`SessionStore`, in
the project database). A session that ran when the core quit shows as
stopped; `agents.resume` continues it with the agent's own conversation id
(`claude --resume`). One that was mid-turn is marked `interrupted`, and
`agents.resume_interrupted` continues those with Ovra's note, coordinators
first. Work an agent left in the background dies with its process: its
next run starts with Ovra's note naming that work, and a session whose
process ended under a running Ovra (not by the person's stop) goes on with
it right away; one idle while that work ran when Ovra quit counts as
interrupted. While a session works, the core watches for a stuck turn (repeats,
failures in a row, silence) and sends a hint (`agents.stuck`); see
`docs/specs/stuck-and-resume.md`.

## Orchestration (phase 3)

A coordinator session plans a task and starts workers, each an isolated
session in its own git worktree, through Ovra's IDE tools: an MCP server
(`crates/mcp-server`) that the `claude` process reaches in-process over its
stream-json pipe. Tasks, limits and review items are core state
(`crates/core/src/orchestration`); git work is behind `Worktrees`
(`crates/worktree`). See `docs/specs/orchestration.md`. A task becomes one
graph of nodes run by a scheduler, with a journal and a living spec
(ADR 0042, `docs/specs/task-graph.md`, built in stages).

## Security (phase 4)

The agent runtime starts every agent process through a `Sandbox`, which
wraps its command line in the platform's sandbox; `crates/sandbox` holds
what all platforms share and picks the one for this OS:

- Linux: bubblewrap, with Landlock and seccomp applied by a helper inside
  it (`crates/sandbox-linux`). On by default.
- macOS: Seatbelt through `sandbox-exec` (`crates/sandbox-macos`). Off
  until the person turns it on in Settings > Access
  (`docs/specs/sandbox-switch.md`).
- Windows: a sandbox user with a write-restricted token
  (`crates/sandbox-windows`, `docs/specs/sandbox-windows.md`), in progress.

Without a sandbox, sessions run as the person and say so. Each task has an
access level, Ask first, Auto or Bypass (ADR 0032, ADR 0024); project
policies decide tool calls before the person is asked
(`crates/core/src/policy/`). Each sandboxed session's network goes through
its own netproxy (`crates/netproxy`), which lets through only the hosts the
agent needs and the project's allowlist, and never loopback or private
addresses. Secret values stay in the OS keychain (`crates/secrets`). See
`docs/specs/security.md`.

## Language servers (ADR 0007)

The editor's LSP client talks to language servers over the same frames
(`lsp.send`, `lsp.message`). Servers start only for trusted projects, run
through the `Sandbox` with the project read-only (`Sandbox::wrap_server`),
and are found on `PATH`, never shipped. `crates/lsp` runs the processes;
the core filters messages both ways (`crates/core/src/lsp/`): it maps the
UI's `ovra:///` URIs to files under the root and answers the server's
requests itself. See `docs/specs/lsp.md`.

## Crate map

Each OS-facing crate implements one or more traits of
`crates/services/src/`. Allowed edges between crates are in
`scripts/crate-graph.json`; `scripts/check_docs.py` fails when a crate is
missing here.

| Crate                    | What it does                                                               |
| ------------------------ | -------------------------------------------------------------------------- |
| `crates/protocol`        | Requests, responses and events, one module per domain                      |
| `crates/services`        | Service traits by domain, their fakes, and the path checks they share      |
| `crates/core`            | State, agents, orchestration, policies                                     |
| `crates/transport`       | JSON frames; the WebSocket endpoint (`ws` feature)                         |
| `crates/daemon`          | Headless mode: the core plus the UI over WebSocket                         |
| `crates/agent-runtime`   | Claude sessions through the user's `claude` CLI (ADR 0006)                 |
| `crates/acp-client`      | Agents that speak ACP, one adapter described by data (ADR 0011)            |
| `crates/mcp-server`      | Ovra's tools for agents (`IdeTools`)                                       |
| `crates/code-mode`       | Agents' Python scripts calling Ovra's tools, in Monty (ADR 0036)           |
| `crates/fs-index`        | File tree, `.gitignore`, git status, watching, content search              |
| `crates/store`           | Project list and agent sessions, persisted                                 |
| `crates/worktree`        | Git worktrees, snapshots and review diffs                                  |
| `crates/forge`           | Pushes and pull requests through the person's `gh` (ADR 0010)              |
| `crates/opener`          | Hands files to other applications                                          |
| `crates/pty`             | Shells in pseudo-terminals and agents' long runs                           |
| `crates/lsp`             | Language servers through the sandbox (ADR 0007)                            |
| `crates/debugger`        | Debug adapters for agents over DAP                                         |
| `crates/servers`         | Dev servers in sandbox pods, compose containers (ADR 0008)                 |
| `crates/tunnel`          | Public links to dev servers through `cloudflared` or `ngrok`               |
| `crates/browser`         | A sandboxed Chromium per agent session over CDP (ADR 0009)                 |
| `crates/simulator`       | The iOS Simulator through Xcode's tools (ADR 0023)                         |
| `crates/db`              | The work dir's databases through the person's own clients                  |
| `crates/ext-host`        | Extensions in Ovra's data folder, grammars fetched on first use (ADR 0031) |
| `crates/sandbox`         | Protected paths every platform shares; the sandbox for this OS             |
| `crates/sandbox-linux`   | bubblewrap, Landlock and seccomp                                           |
| `crates/sandbox-macos`   | Seatbelt through `sandbox-exec`                                            |
| `crates/sandbox-windows` | A sandbox user and a write-restricted token                                |
| `crates/netproxy`        | Per-session HTTP proxies with a host allowlist                             |
| `crates/secrets`         | Secrets in the OS keychain, bound to project, host and header              |
| `crates/ssh`             | Remote machines over the person's OpenSSH (ADR 0016)                       |
| `crates/remote`          | The phone companion over the LAN (ADR 0014)                                |
| `crates/resources`       | Memory and CPU of agents and of the computer                               |
| `crates/power`           | Keeps the computer awake while agents work; battery state                  |
| `crates/ondevice`        | Dictation and a small model on the computer (macOS 26)                     |

Platform code sits behind traits with fake implementations, so everything
except the platform crates builds and tests on Linux.
