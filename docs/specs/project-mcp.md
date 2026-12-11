# A project's MCP servers, turned on per project

> Amended by ADR 0041 (Ovra hosts MCP Apps and holds the project's stdio
> servers).

Status: approved by the owner 2026-11-27. It gives agents more reach (a
security loosening), which the owner accepted as described here.

Today every Claude session gets `--strict-mcp-config` and only Ovra's own
`ovra` server. A project's `.mcp.json` never loads, and "Skills and
instructions" shows its servers as "Not used in Ovra". People who rely on a
database, docs or issue-tracker server have no way to use it, and no way to
keep one server or one tool off (claude-code#6915).

## Behaviour

- **Off by default.** Nothing changes for a project until the person
  trusts it or turns a server on. Agents never turn one on, and a cloned
  project's `.mcp.json` alone does nothing.
- **Trust covers it** (owner, 2026-12-11: pressing Trust is consent to
  everything the project brings, so nothing asks again after it). The
  trust card lists `.mcp.json`'s servers with the project's other
  settings, each with what it runs or reaches, and names them in a warning
  line ("agents get the tool servers xcode and docs"); its fingerprint
  covers the file. Trust turns on every listed server Ovra can give agents,
  pinned as reviewed, as its own switch would. A server turned off by hand
  stays off while the trust holds; a change to `.mcp.json` brings the
  trust card back ("Project settings changed"), and trusting the change
  turns the listed servers on again. Stop trusting turns every server of
  the file off. There is no second card ("Turn on all", 2026-12-07..11,
  removed).
- **Skills and instructions > Tool servers.** Each server of `.mcp.json`
  gets a switch "Use in Ovra" with what it runs (the command and
  arguments, or the URL) and which variable names it needs. Turning one on
  shows, once, what it can do: "This server runs `npx -y @x/server` inside
  the agent's sandbox. Every tool call still asks you first."
- **Per tool.** Once a session started with the server, its tools are
  listed (from the session's `system/init`) with a switch each; a tool
  that is off is passed as `--disallowedTools mcp__<server>__<tool>`.
- **Pinned definition.** Ovra keeps the server's definition as it was
  when it was turned on (a hash of its JSON). When `.mcp.json` changes
  that server, it is off again until the person looks at it and turns it
  on again, like project trust today.
- **Every MCP tool call asks**, as any tool does (`can_use_tool`). "Always
  allow" works per tool as it does for others. Ovra's own policies still
  apply to the call's input. In a trusted project, a `permissions.allow`
  entry in `.claude/settings.json` skips the question for MCP tools as it
  does for built-in ones.
- **Who gets it.** Direct sessions and workers, and since 2026-12-07 a
  task's lead too (owner; `launch::with_servers`); research sessions get
  none (they are read-only, ADR 0013).

## Security

- **stdio servers** are started by Ovra inside the session's sandbox, as
  `claude`'s children were until 2026-12-10, so they get its file rules,
  its protected paths and its netproxy, but not Claude's own login files
  or provider keys. `claude` reaches them through Ovra as `sdk` servers
  (`docs/specs/mcp-apps.md`, ADR 0041); servers over HTTP are still
  `claude`'s. A
  server fetched with `npx`/`uvx` needs its registry host; the per-session
  package cache applies.
- **HTTP/SSE servers**: turning one on adds its URL's host and port to that
  project's netproxy allowlist, shown under Network like any other host,
  unless the list has that entry already. Ovra removes only an entry it
  added, when the last turned-on server that reaches it is turned off. The
  list is the project's, so every session of the project (coordinators and
  research sessions too) can reach that host with its other tools, and a
  host without a port allows 80 as well as 443. A server that `.mcp.json`
  changed or removed keeps its entry until the person turns it off or on
  again; sessions no longer get the server meanwhile.
- **Names**: only letters, digits, `-` and single `_` (`__` splits
  `mcp__<server>__<tool>`), and nothing that starts with `ovra`, so no
  server's tools look like Ovra's own. Only `https://` URLs without a name
  and password.
  OAuth servers are out of v1 (Claude keeps their tokens in its home
  state, which the sandbox keeps read-only).
- **Variables** (`${VAR}` in `command`, `args`, `env`, `headers`) are not
  passed: the sandbox env allowlist stays as it is. A server that needs
  one says "Needs SECRET_NAME" and waits for the secrets work
  (`docs/specs/secrets-consent.md`).
- Ovra passes the pinned JSON itself (`--mcp-config`), still with
  `--strict-mcp-config`, so user-level servers from `~/.claude.json` stay
  out and nothing in `.mcp.json` loads that the person did not turn on.
  A session that runs as the person drops the flag for claude.ai
  connectors and names the rest in `deniedMcpServers` instead, to the
  same effect (`docs/specs/claude-ai-reach.md`).
- Needs the independent reviewer (agent-runtime launch arguments,
  netproxy allowlist).

## Not in v1

User-level servers (`~/.claude.json`), Gemini and Codex servers (ACP
passes `mcpServers` per session; with ADR 0011's adapter), OAuth, servers
that need variables.

## Shape

- Protocol `catalog`: `catalog.set_server {project, path, name, on}` and
  `catalog.set_tool {project, server, tool, on}`; `CatalogItem` gains
  `use: {on, changed, tools}` for MCP servers.
- Store: per project, `{name -> {hash, definition, tools_off}}` in
  `ProjectStore`.
- agent-runtime: `args()` takes the pinned servers and merges them into the
  `--mcp-config` JSON next to `ovra`, plus `--disallowedTools`.
