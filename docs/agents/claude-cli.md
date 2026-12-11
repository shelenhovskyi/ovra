# Claude CLI rules (ADR 0006)

Read this before you change how Ovra starts, configures or reads an agent:
`crates/agent-runtime`, `crates/acp-client`, accounts, usage and limits,
sign-in, hooks or settings passed to a session.

- Never bundle, download or install `claude`; the user installs it and signs
  in through Claude Code's own flow. No Claude sign-in UI in Ovra.
- Never read, copy or pass on OAuth tokens or credentials
  (`~/.claude/.credentials.json`, the keychain, `CLAUDE_CODE_OAUTH_TOKEN`),
  never call Anthropic's API with them, never imitate Claude Code's headers.
  Run the binary unmodified: no `--bare`; `CLAUDE_CONFIG_DIR` only for an
  account the user added, set to that account's own folder.
- Never write Ovra's hooks, status line, plugins or keys into the person's
  own settings (`~/.claude/settings.json`); pass them to the session Ovra
  starts.
- Show where usage is billed and warn when `ANTHROPIC_API_KEY` is set.
- Cap parallel agents (by default as many as the computer fits, 3 to 8;
  Settings sets a number); agents start only from a person's action,
  or from a schedule the person made and turned on (ADR 0017, opt-in); work
  a person started that a restart cut off goes on by itself.
- "Claude Code" is never part of a product, feature or panel name; plain
  facts like "Install Claude Code" are fine. No Claude or Anthropic logos.
- Keep the interactive-terminal fallback possible behind `AgentRuntime`, in
  case `claude -p` stops using subscription limits.
