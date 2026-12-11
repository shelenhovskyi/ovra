# Layout and boundaries

Read this before you change code in a crate you have not worked in, or add
a crate, a service or a dependency between crates. The crate map with every
crate is in `docs/architecture.md`.

- `crates/protocol` - requests, responses and events, one module per
  domain; `ovra-core` re-exports it as `ovra_core::protocol`.
- `crates/services` - the service traits (one file per domain) with
  in-memory fakes (`src/fakes/`, `fakes` feature), path validation
  (`src/path.rs`) and protected paths; `ovra-core` re-exports it as
  `ovra_core::services` (ADR 0043).
- `crates/core` - request handling, agent sessions and permission requests
  (`src/agents/`), orchestration and review state (`src/orchestration/`),
  and the seams that name its own types (`src/services/`: agent runtimes,
  language servers, code mode, the phone companion).
  No UI, no OS APIs, no Tauri, no axum.
- `crates/fs-index` - `FsService`: listings, `.gitignore`, git status, watching.
- `crates/store` - `ProjectStore` and `SessionStore`: the project list and
  agent sessions, persisted.
- `crates/opener` - `Opener`: hands files to other applications.
- `crates/pty` - `TerminalService`: shells in pseudo-terminals.
- `crates/agent-runtime` - `AgentRuntime`: Claude sessions through the
  user's installed `claude` CLI (ADR 0006, `docs/agents/claude-cli.md`).
- `crates/acp-client` - `AgentRuntime` for agents that speak ACP, one
  generic adapter with each agent described by data (ADR 0011).
- `crates/worktree` - `Worktrees`: git worktrees, snapshots and review diffs.
- `crates/netproxy` - `NetProxy`: per-session HTTP proxies with a host
  allowlist, the sandbox's only way out.
- `crates/servers` - `DevServers`: the project's dev servers in sandbox pods,
  one per work dir (ADR 0008); `Containers`: its compose containers through
  the person's docker, read only.
- `crates/browser` - `Browser`: a sandboxed Chromium per agent session, driven
  over a CDP pipe (ADR 0009).
- `crates/forge` - `Forge`: pushes and pull requests through the user's
  installed `gh` and `git`, the only place that uses their GitHub login
  (ADR 0010; security code).
- `crates/sandbox` - `Sandbox`: the protected paths every platform shares (the
  `work_dir` list is defined in `ovra-core`, `src/protected.rs`, and
  re-exported here) and the sandbox for this OS.
- `crates/sandbox-linux` - the Linux sandbox: bubblewrap, plus a helper (the
  daemon or app itself, `helper_if_asked`) that applies Landlock and seccomp.
- `crates/sandbox-windows` - the Windows sandbox: a sandbox user and a
  write-restricted token (`docs/specs/sandbox-windows.md`, in progress).
- `crates/sandbox-macos` - the macOS sandbox: Seatbelt through
  `sandbox-exec` (`docs/specs/sandbox-macos.md`; off until the person turns
  it on, `docs/specs/sandbox-switch.md`).
- `crates/ondevice` - `OnDevice`: dictation and a small model on the
  computer itself, through a Swift helper on macOS 26
  (`docs/specs/on-device.md`).
- `crates/lsp` - `LanguageServers`: language servers found on `PATH`, run
  through the sandbox (ADR 0007); the core filters their messages.
- `crates/mcp-server` - `IdeTools`: Ovra's MCP tools for agents
  (`src/tools.json` is security code; a tool that gives agents more reach is
  a security loosening and needs the owner). Each tool has a group and
  loads on search unless marked; tokens per role are budgeted
  (`docs/specs/tool-groups.md`).
- `crates/transport` - JSON frames and the WebSocket endpoint (`ws` feature).
- `crates/daemon` - headless binary: wires services into the core, serves
  WebSocket + static UI.
- `app/` - Tauri shell: wires services, windows and IPC glue only, no logic.
- `ui/` - Svelte 5 front end. It talks to the core only through
  `ui/src/lib/transport.ts` and never knows which OS it runs on. One folder per
  area (`shell`, `tree`, `viewers`, `editor`, `palette`, `keys`); panels get the
  transport and workspace state from `useOvra()` (`ui/src/shell/context.ts`).
- Other crates, one service each (code mode, debugger, databases, tunnels,
  simulator, extensions, SSH, phone, secrets, power, resources): the crate
  map in `docs/architecture.md`.
- `tests/e2e` - Playwright against headless mode.
- `site/` - the project site on GitHub Pages (Astro): landing page, `docs/`
  rendered as pages, speed gate results from CI. `just site` builds it;
  `.github/workflows/pages.yml` deploys it. Not part of `just test`.

A new OS-facing feature is a trait in its domain's file under
`crates/services/src/`, a fake under `fakes/`, and a real implementation in
its own crate wired in by `daemon` and `app`. The core never calls the OS
itself.

Allowed crate dependencies are listed in `scripts/crate-graph.json`; CI
rejects any other edge. Platform crates (`sandbox-macos`, `sandbox-windows`)
are changed only for issues labelled `platform:*`.
