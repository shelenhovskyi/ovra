# The claude CLI protocol Ovra uses

Status: reference for task 2.C. Observed on Claude Code 2.1.331 (2026-11-24).
Decision: ADR 0006.

Only the flags are documented by Anthropic. The control messages below are the
protocol between the Agent SDK and the CLI, so `crates/agent-runtime` checks
the CLI version at start and has contract tests on recorded sessions.

## Launch

```
claude -p
  --input-format stream-json --output-format stream-json --verbose
  --include-partial-messages
  --permission-prompt-tool stdio
  --permission-mode default
  --setting-sources user            # user,project,local once the project is trusted in Ovra
  --strict-mcp-config --mcp-config <json from Ovra>
  [--disallowedTools mcp__<server>__<tool>,...]  # project servers the person turned on (project-mcp.md)
  [--tools Read,Grep,Glob]           # a coordinator: no built-in tool that writes or runs
  --session-id <uuid>               # new session; or --resume <id> [--fork-session]
                                    # a go-back: --resume <id> --fork-session --session-id <uuid>
                                    #   --resume-session-at <reply uuid> (rewind.md)
  [--model <alias>] [--max-budget-usd <n>]
```

- cwd: the project root (direct mode) or the worktree (isolated mode).
- Environment: the user's own, minus the nested-session markers listed in ADR
  0006 (`CLAUDECODE`, `CLAUDE_CODE_ENTRYPOINT`, ...). Never `--bare` (it ignores the
  subscription login). `CLAUDE_CONFIG_DIR` is set only for an account the
  user added, to that account's own folder (ADR 0006, amended 2026-11-25).
  Ovra never reads or passes credentials.
- `-p` skips Claude Code's workspace trust dialog, hence `--setting-sources
  user` until the person trusts the project in Ovra.
- `--include-partial-messages` (after `--verbose`) adds `stream_event`
  lines; the spike on 2.1.331, the lowest version Ovra runs, saw them, so the
  flag is always passed. `--model` and `--max-budget-usd` are left out until
  a session carries them.
- Before starting, `claude --version` must be at least 2.1.331 and below
  3.0.0 (`crates/agent-runtime/src/launch.rs`).

## stdin (one JSON object per line)

| Message                         | Shape                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| ------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| initialize (first)              | `{"type":"control_request","request_id":"init","request":{"subtype":"initialize","hooks":{"PreToolUse":[{"matcher":null,"hookCallbackIds":["ovra_policy"]}],"PostToolUse":[{"matcher":null,"hookCallbackIds":["ovra_after"]}],"PostToolUseFailure":[{"matcher":null,"hookCallbackIds":["ovra_after"]}]}}}`; user messages wait for its answer                                                                                                 |
| user message                    | `{"type":"user","message":{"role":"user","content":"..."}}`                                                                                                                                                                                                                                                                                                                                                                                   |
| answer to a hook callback       | `{"type":"control_response","response":{"subtype":"success","request_id":"<id>","response":{}}}` (no opinion), or `{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"ask","permissionDecisionReason":"..."}}`, or for a contained command `{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"allow","updatedInput":{...}}}` (`docs/specs/task-boundary.md`; not yet recorded from a real CLI) |
| answer to anything else         | `{"type":"control_response","response":{"subtype":"error","request_id":"<id>","error":"..."}}`                                                                                                                                                                                                                                                                                                                                                |
| answer to a permission request  | `{"type":"control_response","response":{"subtype":"success","request_id":"<id>","response":{"behavior":"allow","updatedInput":{...}}}}`, or `{"behavior":"deny","message":"..."}`                                                                                                                                                                                                                                                             |
| interrupt the turn              | `{"type":"control_request","request_id":"rN","request":{"subtype":"interrupt"}}`                                                                                                                                                                                                                                                                                                                                                              |
| what fills the context (opt-in) | `{"type":"control_request","request_id":"askN","request":{"subtype":"get_context_usage","detail":"summary"}}`; answers `totalTokens`, `maxTokens` and `categories` (`name`, `tokens`, `kind`: used, buffer, free, deferred). Claude Code 2.1.335; older ones answer an error                                                                                                                                                                  |
| plan usage (opt-in)             | `{"type":"control_request","request_id":"askN","request":{"subtype":"get_usage","skip_behaviors":true}}`; answers `rate_limits` (`five_hour`, `seven_day`, ... each `utilization` 0-100 and `resets_at`), `null` for an API key. Claude Code 2.1.335                                                                                                                                                                                          |
| background output               | `{"type":"control_request","request_id":"askN","request":{"subtype":"get_task_output","task_id":"<id>"}}`; answers `output` (the last 8 KiB), `total_bytes`, `truncated`. Claude Code 2.1.336                                                                                                                                                                                                                                                 |
| stop background work            | `{"type":"control_request","request_id":"stopN","request":{"subtype":"stop_task","task_id":"<id>"}}`                                                                                                                                                                                                                                                                                                                                          |

The hook's `ask` never loosens the user's own rules: hook decisions do not
bypass permission rules, so a matching deny rule in their settings still
blocks the call ([permissions](https://code.claude.com/docs/en/permissions),
"Precedence among rules, hooks, and mods").

Closing stdin ends the session after the current turn.

## stdout (one JSON object per line)

| `type`                                        | Use in Ovra                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| --------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `control_response`                            | reply to our `initialize` (lists commands, agents, models)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| `system`, `subtype: init`                     | session id, cwd, tools, MCP servers, model, `claude_code_version`, `slash_commands` minus `terminal_slash_commands`; the passport (`AgentMessage::Started`, when it changes); status `working`; after `/clear` its new session id                                                                                                                                                                                                                                                                                                                                   |
| `system`, `subtype: compact_boundary`         | `compact_metadata` (`trigger` `auto`/`manual`, `pre_tokens`) → `AgentMessage::Compacted`                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| `system`, `subtype: background_tasks_changed` | the whole live set of background work on each change (`task_type` `local_bash` a command, `local_agent` a subagent, `monitor_mcp`/`monitor_ws` a watch; a `local_bash` task its `Monitor` call set is a watch too, known by the call's description or the task id in its result; `ambient` ones left out) → `agents.background`. The CLI starts a turn by itself when one ends; until then the ended turn sets nothing off (`agents::background`). A watch only waits: it keeps nothing at work. Work still running 15 min after the turn ended is asked about once |
| `conversation_reset`                          | `/clear` (or a fresh context after plan mode) started a new conversation → `AgentMessage::Cleared`; the next `init` names its session id, which a resume then continues                                                                                                                                                                                                                                                                                                                                                                                             |
| `stream_event`                                | partial content: a `content_block_delta` with a `text_delta` of the session's own message → `agents.text_delta`, shown until the `assistant` message and never kept; other deltas are ignored                                                                                                                                                                                                                                                                                                                                                                       |
| `assistant`                                   | complete message; `content[]` of `text`, `thinking`, `tool_use` → `AgentMessage::AssistantText` / `ToolUse`                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| `user`                                        | `content[]` of `tool_result` → `AgentMessage::ToolResult`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| `control_request`, `subtype: can_use_tool`    | `tool_name`, `input`, `description`, `permission_suggestions`, `request_id` → `AgentHost::ask`, then answer on stdin                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| `control_request`, `subtype: hook_callback`   | `callback_id`, `input` (`tool_name`, `tool_input`, ...) → the `PreToolUse` policy (`src/policy.rs`), answered at once                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| `control_request`, `subtype: mcp_message`     | `server_name`, `message` (JSON-RPC) for the in-process `ovra` server of a session with IDE tools → `AgentHost::call_ide`, answered with `{"mcp_response": <reply>}` (an empty result for a notification); other servers get an error                                                                                                                                                                                                                                                                                                                                |
| `control_cancel_request`                      | `request_id` of a `can_use_tool` the CLI no longer needs; Ovra stops waiting for it                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| `system`, `subtype: permission_denied`        | a call denied by rules or mode, without asking                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| `rate_limit_event`                            | plan usage and reset time, for the UI                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| `result`                                      | end of turn: `total_cost_usd` (the session's total; Ovra reports the difference per turn), `usage` (this turn), `session_id`, `stop_reason` → `AgentMessage::TurnEnd`, status `idle`                                                                                                                                                                                                                                                                                                                                                                                |

Every message has `session_id`; messages from subagents carry
`parent_tool_use_id` (→ `parent` in `AgentMessage`). Unknown types and fields
are ignored, so new CLI versions add without breaking.

## Fallback

If the stdio control messages change in a way the version check misses,
approvals can go through the documented MCP route:
`--permission-prompt-tool mcp__ovra__approve` with an Ovra MCP server that
answers `{"behavior":"allow"|"deny",...}`.
