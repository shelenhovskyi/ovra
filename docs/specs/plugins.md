# Plugins from the agents' own stores

Status: approved by the owner 2026-12-03 (idea 3 of the dev panels list,
with the recommended terms). Installing from Ovra gives agents more reach, a
security loosening the owner accepted as described here.

Claude Code has plugin marketplaces (`claude plugin install name@market`),
Gemini CLI has extensions (`gemini extensions install`) and Codex has
plugins (`/plugins`). A plugin brings skills, commands, subagents, hooks and
MCP servers: other people's code that runs as the agent.

## Step 1: see what is installed

- **Skills and instructions > Plugins.** One row per plugin the person
  installed for Claude (`<config dir>/plugins/installed_plugins.json`),
  Gemini (`~/.gemini/extensions/*/gemini-extension.json`) and Codex
  (`~/.codex/plugins/cache/<market>/<plugin>/<version>/`): its name, store
  and what it brings into the project: skills, commands, subagents, each
  hook with its command, each MCP server with what it runs or the host it
  reaches. Read from files only; Ovra runs nothing to list them. Claude's
  come from the account the project uses.
- **Off here.** A Claude plugin that is on in the person's own settings has
  a switch that turns it off for Ovra's agents in this project only
  (`--settings {"enabledPlugins":{"id":false}}`, which beats every
  settings file but managed ones). That only narrows. Gemini and Codex rows
  have no switch yet.

## Step 2: install from Ovra

- **Browse** lists plugins of the official marketplaces
  (`claude-plugins-official`, `anthropic-plugin-directory`) and of the
  marketplaces the project names in `.claude/settings.json`
  (`extraKnownMarketplaces`), the latter only once the person trusts the
  project. Other marketplaces only through the person's own `claude plugin
  marketplace add`. A project's marketplace is added (`claude plugin
  marketplace add <source>`) only by a press on "Add", and only from a
  GitHub, git or https source.
- **Install** runs the person's own `claude plugin install <id> --scope
  user` from its configuration folder, as they would; Ovra downloads
  nothing itself and never passes `-y`. Then `claude plugin disable <id>
  --scope user`, so it is on for nobody but Ovra's agents in this project.
  A plugin that runs a command to install (`command` source) shows that
  command in the Install confirm; the press passes `--accept-command` with
  the hash `claude` reports for that command, only while it is the command
  the person saw (`docs/specs/auto-level.md`, default 11). Package sources
  (`npm`, `pip`) install too, on the person's press with the package
  named: their own install scripts run as the person (owner's choice,
  2026-12-06). Kinds Ovra does not know stay refused.
- **On here.** An installed plugin that is off in the person's own
  settings can be turned on for Ovra's agents per project
  (`--settings {"enabledPlugins":{"id":true}}`); Install does that for the
  project it was pressed in. Coordinators and research sessions do not get
  plugins Ovra turns on.
- **Hooks run where the agent runs.** A plugin the person turned on runs
  what it runs by itself (hooks, also in skill, command or subagent
  frontmatter; language servers; monitors; commands in `bin/` on the
  agent's `PATH`) in the agent's sandbox where there is one, and with the
  person's rights where there is none, at every level
  (`docs/specs/auto-level.md`, default 3). The confirm line says so for a
  plugin that runs code. Research and coordinator sessions and the
  terminal fallback still do not get plugins Ovra turns on.
- **Explicitly off elsewhere.** Every installed plugin the person keeps off
  in their own settings gets `false` in each session's `--settings` unless
  it is on for that session, so no project settings turn one on.
- **MCP servers by a separate press.** `--strict-mcp-config` keeps every
  plugin server out (checked with claude 2.1.335), so a plugin's servers
  stay off when the plugin is on; the detail lists them and says so. A
  session that runs as the person goes without the flag and loads them, as
  Claude Code does (`docs/specs/claude-ai-reach.md`). Next
  step: each server gets its own "Use in Ovra" switch, with the same pin,
  name rules and netproxy allowlist entry as a server of `.mcp.json`
  (`docs/specs/project-mcp.md`), `${CLAUDE_PLUGIN_ROOT}` and
  `${CLAUDE_PLUGIN_DATA}` filled in before the pin.

## Not in v1

Installing Gemini extensions and Codex plugins (Codex has no
non-interactive install), per-project switches for them, updates and
uninstall (the person's own CLI does those), what a plugin brings before it
is installed (marketplaces list only names and descriptions).
