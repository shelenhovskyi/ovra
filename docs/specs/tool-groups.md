# Tool groups: Ovra's tools load when an agent needs them

Status: built (2026-12-06). Owner's ask: many new agent tools are coming
(simulator, Android, browser, logs, network, terminals, debugger, data,
extensions); agents must not load them all at start and spend tokens.

## How it works

Claude Code defers MCP tools by default ("tool search"): at start an agent
sees only each tool's name and the server's instructions, and loads a tool's
schema with `ToolSearch` when a step needs it. A tool whose `_meta` has
`"anthropic/alwaysLoad": true` loads at start instead. Checked with Claude
Code 2.1.337 and an `sdk` server like Ovra's (`--mcp-config` + the stream-json
control protocol, `get_context_usage`):

|                                                  | before                                                                   | after                                                                                            |
| ------------------------------------------------ | ------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------ |
| lead (`--tools Read,Grep,Glob`, no `ToolSearch`) | all its 48 tools at start, about 12,000 tokens (all 62: 14,233 measured) | 6 tools at start (its loop and `request_review`), about 2,400 tokens with names and instructions |
| worker                                           | all deferred, nothing but names                                          | `request_review` at start, about 950 tokens                                                      |

`--tools` without `ToolSearch` turns tool search off and loads every MCP tool
at start, so the lead's list now has `ToolSearch`. Tool search is also off
when the person sets `ENABLE_TOOL_SEARCH=false` or
`CLAUDE_CODE_DISABLE_EXPERIMENTAL_BETAS`, on models before Opus 4 / Sonnet 4,
and on Azure Foundry; then every tool loads at start, and the "all" budget
below is what it costs.

- `crates/mcp-server/src/tools.json`: every tool has a `group`, dropped before
  an agent sees the tool. Only tools an agent uses in nearly every task carry
  `_meta` `anthropic/alwaysLoad` (the lead's loop and `request_review`).
- `crates/mcp-server/src/groups.json`: one line per group. The server's
  `initialize` answer gives these lines as its `instructions`, only for groups
  the role has a tool of, so the agent knows what it can search for.
- `crates/mcp-server/src/tool-budget.json`: tokens per role at start and in
  all, a cap per tool and per description. `tests/budget.rs` estimates tokens
  at 2.9 characters a token (measured) and keeps a snapshot table per role and
  group, so every change shows in the diff.

Research sessions, the project Coordinator's answers and side questions get
no Ovra tools.

## Rule for every new tool

1. Put it in a group in `tools.json` (`"group"` right after `"name"`). A new
   domain gets its own group in `groups.json` with one line under 110
   characters that names what an agent would search for; with `"prefix"`, every
   tool of the group starts with it (`db_`, `logs_`, `term_`).
2. It loads on search. `alwaysLoad` only for a tool used in nearly every task,
   with the reason in the commit. `settle_review`, `stop_agent` and `answer`
   load on search: the first needs the person's words, the second is rare,
   and `answer` is shared, so it would load for every worker too.
3. Short description (at most 700 characters, words an agent would search for
   first), short schema, `additionalProperties: false`.
4. Run the mcp-server tests, update the budget snapshot, and raise
   `tool-budget.json` "all" in the same commit with the reason. "at_start"
   goes up only with the coordinator's or owner's yes.
