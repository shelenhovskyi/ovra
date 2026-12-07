# The person's environment, keys and MCP servers for agents

Status: approved by the owner 2026-12-05 as part of the Auto level
(`docs/specs/auto-level.md`, "Allowed by default", items 4, 9 and 10;
ADR 0032). Owner-approved security loosening; each step lands after an
independent reviewer's verdict.

## What changes

Claude Code, run by the person in a terminal, gets their whole
environment, their own MCP servers and whatever keys they exported. Ovra
gave less: an allowlist of variables even without a sandbox, keys only
through a sandbox's netproxy, and none of the person's own servers. By
default it now gives what Claude Code would, and keeps the stricter ways
behind switches.

### The environment (item 9)

A Claude session that runs without a sandbox (no sandbox on this
computer, the sandbox switched off, Auto, Full access or Bypass) keeps the
environment Ovra runs with, except:

- Everything of Claude Code's own: every name that starts with `CLAUDE`
  (its login, a parent session's tokens, ids and remote markers, ADR 0006;
  `CLAUDE_CONFIG_DIR`, as a session's account folder comes on its own
  line), but those Ovra keeps on purpose (`CLAUDE_CODE_USE_BEDROCK` and the
  other provider switches, `CLAUDE_CODE_GIT_BASH_PATH`). `ANTHROPIC_*` is
  kept as before: it says where usage is billed. The person's own
  `CLAUDE_CODE_*` settings (`CLAUDE_CODE_MAX_OUTPUT_TOKENS`, client
  certificates) stay out too, as in a sandbox; one a gateway needs is
  added to the provider's list by its whole name.
- Ovra's own variables, every name that starts with `OVRA_` (its bridge
  tokens, its test switches), but the fake agent's fixture.
- The markers of a Claude Code session Ovra may run inside
  (`NESTED_SESSION_VARS`), as before.

On Windows names match whatever their case. Sending a token somewhere is
left to auto mode's classifier, as in Claude Code.

Switch, off by default, in Settings > Access > Your environment: **Hide my
environment from agents**. On, a session without a sandbox keeps only the
allowlist the sandboxes apply, as before. A sandbox keeps its own
allowlist whatever the switch says: turning the sandbox on is the
person's choice of a boundary.

### Keys (item 4)

A Claude session that runs without a sandbox, and whose commands no
sandbox holds (`contain_commands`), gets each of the project's keys that
has a variable name as that variable, set to the key's value. Not:

- a key the person turned off (`UseKey` deny rule, "Off" in Settings >
  Keys);
- a simulator password, which has no variable;
- any key with the switch **Keys only through the proxy** on (Settings >
  Access > Your environment, off by default);
- a session of another provider, a research session, a coordinator, or
  the Coordinator's quick answers.

The session's own commands that run outside the sandbox (a long run, an
agent terminal, the debugger) get the keys its agent got as variables,
and only those (owner, 2026-12-07): the names are kept with the session
when it starts, the values read again for each command, so a key turned
off since, or one added or rebound since, is left out. A session whose
agent got none (in a sandbox, or with its commands contained) gives none
to a command the person lets out of the sandbox. In a sandbox they go
through the netproxy as the agent's do.

A key with an explicit `UseKey` ask rule goes as a variable too: without
a netproxy nothing can ask per request.

The value is read from the keychain when the session starts and is set
before the line's own variables, which a key's name can never be (the
variable check refuses `CLAUDE_`, `ANTHROPIC_`, `OVRA_` and the other
login prefixes). A side question's copy of the session holds no values.
In a sandbox nothing changes: placeholders and the netproxy's consent
card.

### The person's own MCP servers (item 10)

See "Servers" below (its own step).

## Servers

A task session (not the Coordinator, not a research session) gets the
servers of the account's state file (`~/.claude.json`, or
`.claude.json` in an account's own folder): its user servers
(`mcpServers`) and the project's local ones
(`projects["<project root>"].mcpServers`), next to Ovra's own and the
project's servers the person turned on. A project server with the same
name wins. Each can be turned off per project in Skills and instructions,
Personal. Ovra reads only `mcpServers` of that file, never its login.
In a sandbox an HTTP server reaches only hosts on the project's
allowlist. Unlike a project server, one of the person's own may name
variables of their environment (`${GITHUB_TOKEN}`): Claude fills them in
from the session's, as in their own sessions, so with "Hide my
environment from agents" such a server may not start. The list shows a
server's command or url only, never its variables or headers.

Limit: the definitions reach `claude` in its `--mcp-config` argument, as
the project's do, so a literal key written in a definition is visible to
other processes of the same user on this computer, as the file itself
is.

Where this computer has a working sandbox, the person's own servers wait
for one press per project: a sandboxed session may write Claude's state
file (Linux), and a server it wrote there must not load in later tasks,
which may run outside the sandbox. "On" keeps the server's definition as
it is then; a server that changes afterwards, by anyone, is off again and
marked in Personal ("This server changed in your Claude settings since
you turned it on..."), on again with one press. Without a working
sandbox, agents already run as the person, and own servers load as in
Claude Code.

Accepted: the person's own `claude` sessions outside Ovra load whatever a
sandboxed task writes into the state file, as they do today; and once the
sandbox is off (switched off, or its check fails at a start), own servers
load without a press again, a planted one too. Only servers of the
account a project starts with are listed and can be turned on; a session
with another account gets one only where its definition there is the
same.

Later: name what changed in a changed server (its arguments, variables)
and refuse a press whose definition differs from what the list showed;
stop sandboxed sessions writing `mcpServers` into the state file (sandbox
crates).

## Tests

Runtime: the environment kept by default, hidden, on Windows; keys set
before the line's own variables. Core: keys without a sandbox, none in a
sandbox, none when off or kept to the proxy; the switches round-trip and
the phone cannot reach them. UI: the two switches.
