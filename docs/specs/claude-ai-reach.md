# claude.ai connectors and Artifacts for agents

Status: built 2026-12-08 on the owner's ask ("check this and add it to
us"), under the standing rule "default = what Claude's own auto mode
allows" (2026-12-05). Amends ADR 0006 (`--strict-mcp-config`).

## Why

The person's own Claude Code session in a folder gets their claude.ai
connectors (Docs, Drive, Gmail, Figma, ...) and Claude's Artifacts server.
Ovra's agents got neither: checked with claude 2.1.339 on a Mac signed in
with claude.ai, in a clean environment like Ovra's:

- `--strict-mcp-config` keeps both out. The debug log says "Artifacts MCP
  server not added: managed_or_strict_mcp_config (strict_mcp_config)"; the
  connectors are fetched but never connected. `ENABLE_CLAUDEAI_MCP_SERVERS=1`
  does not undo it.
- Without it, connectors connect, but in `-p` Artifacts stay off: "not
  added: artifact_tool_off (sdk_default_off)". `CLAUDE_CODE_ARTIFACT=1`
  turns them on. The variable is not documented; Claude names it itself
  ("not `claude -p` or the SDK, unless CLAUDE_CODE_ARTIFACT=1 is set"). If
  it is renamed, sessions lose Artifacts and nothing else.
- Connectors join 0.3 to 1.3 s after start. They are in the first turn's
  tools when that turn starts after they connect, and Claude's ToolSearch
  waits for servers still connecting otherwise; a first turn that called
  a Docs tool worked without any wait from Ovra. `system/init` may list a
  connector as `pending`.

## Behaviour

- **Who gets them.** A session that runs as the person: outside any
  sandbox, its commands not held in one (`contain_commands`), and not a
  research session (it reads text others wrote) or a terminal one
  (`crates/agent-runtime/src/claude_ai.rs`, `reaches`). That is a task's
  agents at Auto, Full access or Bypass where no sandbox works, its lead
  too (it gets the person's own servers since 2026-12-07; Ovra's approval
  decides each of its calls, as it runs outside Claude's auto mode), and
  the Coordinator's turns that act. Research, Second opinion, side
  questions, answers, lookups and every sandboxed session keep
  `--strict-mcp-config`.
- **What they get.** No `--strict-mcp-config`, `Artifact` added to a
  `--tools` list where the session has one (the Coordinator's turn, a lead:
  without it Claude says "artifact_tool_denied (tools_list)" and loads no
  Artifacts; found 2026-12-09 when the Coordinator told the person to
  publish by hand), and `CLAUDE_CODE_ARTIFACT=1`
  unless Ovra itself was started with that variable, whatever its value
  (`0` keeps Artifacts off). Claude's own rules then decide: its auto mode
  or Ovra's approval for each call, the person's connector settings on
  claude.ai and their Artifacts switch in `/config`.
- **The person's own servers stay as Ovra decides.** Without the flag
  Claude would also load the person's servers from the account's state
  file and a `.mcp.json` the person approved. `--settings` names each of
  them that Ovra did not pass in `deniedMcpServers` (by name, which Claude
  honours from `--settings`; checked live; name patterns do not work):
  every user and local server of the state file (all projects' entries)
  and every `.mcp.json` from the session's folder up. Servers Ovra passes
  (`ovra`, the project's ones turned on, the person's own ones on here)
  are never denied; a same-named server of the person's files loses to
  them (`--mcp-config` wins, checked live). So "Use in Ovra" and the
  person's own-server switches keep working. Where one of those files is
  there but cannot be read (Claude may be rewriting it), nothing could be
  denied, so that run keeps `--strict-mcp-config`.
- **Plugins' servers load** for the plugins that are on, as in the
  person's own Claude Code: a plugin turned off here is off for the session
  (`docs/specs/plugins.md`).
- **No switch.** As in the person's own Claude Code; they turn connectors
  and Artifacts off in Claude's settings.

## Limits

- A name added to those files between Ovra reading them and Claude
  starting is not denied. Agents with a shell could run such a server
  anyway; a task's lead has none, and Ovra's approval of each MCP call
  holds it.
- The files are read on the session's start path without a blocking
  thread: a state file of a few MB costs milliseconds, once per start.
- A task's agents whose commands a working sandbox holds get no
  connectors or Artifacts: they do not run as the person.
