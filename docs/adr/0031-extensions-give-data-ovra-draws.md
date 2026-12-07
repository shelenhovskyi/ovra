# 0031. Extensions give data; Ovra draws it, and their own code runs only isolated

- Status: accepted (owner, 2026-12-05; the model was approved 2026-12-01)
- Date: 2026-12-05

## Context

People want what editor extensions give: more languages, formatters and
linters, screens for files that are not text, small helpers that react to
events. VS Code's extensions run as Node.js with the person's full rights
and may add panels, tabs, status items and notifications anywhere. That
bypasses the sandbox, the netproxy and the access levels, and it is the
clutter the redesign removed. Agent-side extensions already exist as
Claude plugins (`docs/specs/plugins.md`) and project MCP servers.

## Decision

- An extension is a folder with `ovra-extension.json`. What it may do is
  read from what it brings; there is no separate permission list.
- **Level 1** (agent side) stays with Claude plugins and MCP servers;
  Ovra extensions bring none of it.
- **Level 2** (languages and tools) is data: language servers, formatters
  and linters are programs found on `PATH`, run as ADR 0007 runs
  language servers. Extensions never ship them, and those an extension
  names run only through the sandbox; only the language servers of Ovra's
  built-in table keep ADR 0007's unsandboxed fallback.
- **Level 3** (inserts) is data Ovra draws: palette commands that run a
  program with arguments (no shell) in a new terminal, the line shown
  before the press and run with the person's rights, and a settings form.
  No CSS or places of their own.
- **Level 4** (screens) runs the extension's HTML and JavaScript only in
  a child webview of its own (a separate web process with a
  non-persistent data store), never in a frame of Ovra's page. Tauri
  capabilities are scoped by webview label (not window), and the screens'
  capability grants only the bridge commands, tied to the one opened
  file; downloads, new windows and permission requests are refused; its navigation is pinned to the extension's served
  path, which has a strict CSP; WebRTC and direct lookups are cut per
  engine, and where they cannot be, screens are not offered. No screens
  in headless mode, remote windows or the phone in v1. Ovra's own page
  CSP is unchanged.
- **Background** extensions run their own command only in the platform
  sandbox, never without one, with a cleared environment and their own
  netproxy limited to the hosts the person accepted (443, no secrets).
- No marketplace, no downloads, no install scripts, no VS Code or Open VSX
  compatibility. Agents cannot install or change extensions.
- An extension adds no place, top-bar item, tab, badge or count; what it
  needs from the person goes through the Needs you list (ADR 0022).

## Consequences

- The gaps of the top-20 research close: formatters, linters, `.csv`,
  `.ipynb` (without a kernel) and drawing files. A debugger and notebook
  kernels need their own specs.
- On a Mac with the sandbox off (the default), an extension's language
  servers, formatters, linters and background command run only by the
  person's per-extension "Run without the sandbox" (amendment below);
  its page offers it with the risk and links to the sandbox switch.
  Palette commands work there; screens work where the security tests
  pass on that OS's webview.
- Extension folders are hashed at Add and checked before each use; a
  folder changed behind Ovra's back stays off.
- The screen webview, its capability and bridge, the served path's policy, the manifest checks and
  the background profile are security code and go past the reviewer agent
  in every step.
- A new crate `ovra-ext-host` and a new protocol domain `ext.*`. The
  crate only stores and copies extension folders; formatters, linters
  and extension language servers run through `LanguageServers` in
  `crates/lsp`, which reuses the language servers' sandbox profile,
  cache folders and `forget`.

## Amendment (2026-12-05)

Owner 2026-12-05: extension programs may run without a sandbox by the
person's per-extension choice; Ovra's own built-in tools run unsandboxed
like ADR 0007 servers.

- Where there is no sandbox, an extension's language servers,
  formatters, linters and background command run only when the person
  turned on "Run without the sandbox" for it, on its page or at Add,
  with the risk said at that moment. It is off by default and cleared by
  an update that adds reach. Where the sandbox is on but cannot hold a
  background run (macOS, Windows for now), the choice applies to the
  background command as where there is none. Everywhere the sandbox can
  hold a program, it is always used, whatever the choice.
- The formatters and linters of the built-in `ovra.languages` run
  unsandboxed where there is no sandbox, as its language servers do.
- An unsandboxed run keeps every other rule (trusted project, bare name
  on `PATH`, no batch files, the unsandboxed servers' environment list,
  timeouts and caps). The core allows each unsandboxed run explicitly,
  and `crates/lsp` refuses one it did not allow.
- The Decision's "only through the sandbox" and "only in the platform
  sandbox, never without one" read with this amendment.

## Amendment (2026-12-06): agent side and live drafts

Owner 2026-12-06 took items 34–39 of the agent tools page, with the two
loosenings they hold (`docs/specs/extensions.md`, "Agent tools, log
sources and a side tab" and "Live extensions").

- **Level 1 opens to extensions.** An extension may bring
  `agent_tools` (a program with arguments, no shell, run like the
  calling agent's own commands: in the sandbox where those are, else
  with the person's rights), an `agent_server` (its own MCP server, with
  the agent's rights), `log_sources` (commands whose output the Logs tab
  shows) and one `side_tab` (a screen with no file, under level 4's
  rules). Agents get them as the MCP server `ext_<publisher>_<name>`,
  which Ovra answers itself, and `ext_<publisher>_<name>_mcp`;
  `tools.json` is unchanged by them. A tool marked `reads` runs unasked,
  since the person allowed its exact line; every other one is decided by
  the task's access like any MCP tool. They reach workers and task
  agents only, in trusted projects where the extension is on.
- **Agents change their own draft.** "Agents cannot install or change
  extensions" now reads: agents never press Add or Allow, never turn an
  extension on and never change one the person added; a worker changes
  the draft in its own task copy (`.ovra/extensions/<id>/`). The draft
  runs only after the person's Allow on a card with its sentences; a
  later change that adds reach turns it off until a card with the new
  sentences is allowed, and one that adds none is taken at once without
  a restart.
- "An extension adds no place" gains one exception: its `side_tab`.
- New worker tools `ext_check`, `ext_try` and `ext_logs` go in
  `tools.json` (security code, reviewer).

## Amendment (2026-12-07): agent tools in Python

Owner 2026-12-07 ("yes, with http_get"; `docs/specs/ext-python-tools.md`).

- An agent tool may be a Python file of the extension run in the code
  mode worker (ADR 0036) instead of a program. It reaches only what its
  `uses` names: the task's files (read only, protected paths refused),
  the task's log, the extension's settings, and `http_get` to the hosts
  the tool names, accepted at Add like a background extension's hosts:
  one GET over `https://` on 443 through the netproxy's checks, nothing
  of the person's sent.
- Such a tool that fetches nothing runs without asking at every level,
  with or without a sandbox, and in a live draft too: what it can reach
  is fixed by the manifest, not by its script. One with `http` is
  decided by the task's access. A new use or host is reach; the
  script's content is not.
