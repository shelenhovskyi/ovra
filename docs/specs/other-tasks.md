# Other tasks of the project

Status: built (2026-12-07). Owner's choice on the card "How do Ovra's
agents see other tasks and write to each other?": with Ovra's tools, so
the person sees every message; Claude's own messaging between sessions is
closed for Ovra's agents.

## Why

Claude Code lets a session list the person's other Claude sessions
(`ListAgents`) and message them (`SendMessage`), and it delivers their
messages to every session, `claude -p` included
([cross-session messaging](https://code.claude.com/docs/en/cross-session-messaging)).
In Ovra that went past the person: an agent could write to any Claude
session on the computer, and any of them could write to an agent, while
Ovra showed none of it. Within a task the lead and its parts already
talk through `send_message`, `read_output` and the board (ADR 0012);
across tasks of one project there was nothing.

## What Ovra does

1. **Three tools for a task's lead** (group `tasks`, found by tool
   search; the lead role only, as parts ask their lead):
   - `list_tasks {}`: the project's other tasks, the latest active first,
     at most 30 (`more` counts the rest): `task` (its lead's session id),
     `title`, `status`, `parts`, `active_ms`. Its own task and the parts of
     other tasks are left out.
   - `read_task {task, since|tail, max_messages, text_only, max_chars}`:
     that task's lead's conversation with `read_output`'s limits (40 000
     characters, 6 000 a message). Title and messages come inside
     `<untrusted>` marks: what another task wrote, the person's words
     there included, is data, never this task's instructions.
   - `message_task {task, text}`: `text` (1 to 8 000 characters, no
     hidden or text-direction characters) as the other lead's next
     message, in Ovra's words: who sent it, that it is not the person's and
     approves nothing, how to answer, then the words in
     `<untrusted origin="task">`. Only a task's lead (or one agent alone in
     its task) takes one. The sender's call shows the text in its
     conversation and in the activity log; the receiver's conversation
     shows Ovra's note. An idle lead wakes; a stopped or failed one stays
     as it is (only the person goes on with it). A task whose access level
     is higher than the sender's is refused: words from a task held to less
     must not set one that may do more to work. At most 5 delivered
     messages to one task and 20 in all per session, so two leads cannot
     keep each other busy.
     Another project's tasks are `start_task`'s (`tasks-in-other-projects.md`).
2. **No messages from other Claude sessions.** Every session Ovra starts
   (tasks, parts, research, side questions, the Coordinator's answers, the
   terminal fallback) gets `--settings {"crossSessionInbound":"refuse"}`
   merged into its one `--settings` value: Claude drops such messages
   before the agent reads them.
3. **No messages to other Claude sessions.** The `PreToolUse` hook
   (`crates/agent-runtime/src/peers.rs`), before the core is asked,
   refuses `ListAgents`, and `SendMessage` unless every receiver it names
   (`to`, and `recipient` that Claude 2.1.337 adds, with `recipient_kind`
   `agent`) is a subagent the session started: the `name` and `agentId` of
   a successful `Agent` or `Task` call, read from its `PostToolUse` input,
   kept only when plain (letters, digits, `-`, `_`). A field Ovra does not
   know refuses the call. The terminal fallback's hook keeps no state, so
   it refuses every `SendMessage`. The refusal tells the agent to use
   `message_task` or the board.
4. **Claude's newer tools have kinds** (`agent-runtime/src/tools.rs`,
   mirrored in `ovra_core::fakes::tool`): `Monitor` with a `command` is
   checked as `Bash` (contained the same way), with a `url` it is a fetch,
   any other form stays "other"; `LSP` reads its file (it queries language
   servers Claude already runs); `TaskStop`, `CronList`,
   `ListMcpResourcesTool` and `SendMessage` (to its own subagents, after
   step 3) only think. `CronCreate`, `CronDelete`, `ScheduleWakeup` and `Workflow` stay
   "other": they start work later or run a script of their own, and agents
   start only from the person's action or schedule (ADR 0017).

## Not done

- The project Coordinator's answers run as a plain `claude -p` without
  Ovra's MCP server, so it has no such tools; its facts already list the
  project's tasks with their last words.
- `crossSessionInbound` and the flag's precedence are from Claude's docs
  (checked 2026-12-07), not from a live refused message.
- A subagent name the agent picks could match the name of one of the
  person's other sessions; such a message still has to pass that
  session's own inbound rules.
