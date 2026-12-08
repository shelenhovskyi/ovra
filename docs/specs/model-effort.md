# Model, effort and context per task

Status: approved by the owner on 2026-12-02 (variant A of the prototype in
the project files, `redesign-2026-12/model-effort/`).

## Problem

Every Claude session ran on the account's default model and effort, unless
the person picked a model by hand (`docs/specs/task-commands.md`). A quick
look-up does not need Opus at maximum effort, and a hard security change
should not run on Haiku. The Coordinator knows how hard each part is when it
splits a task, but could not say so.

## What Claude Code offers (checked on 2.1.334, `claude -p` stream-json)

- `--model <alias or name>`; `sonnet[1m]` and `opus[1m]` ask for the
  long-context variant.
- `--effort low|medium|high|xhigh|max`.
- `--autocompact <tokens>` (100k at least): the window at which the
  conversation is compacted.
- While a session runs: the control request `set_model` (without `model`:
  the account's default) and `apply_flag_settings` with `effortLevel` and
  `autoCompactWindow` (`null` takes one back).
- Not used: `--max-turns` (not in this version), `--max-budget-usd` (API
  keys only; usage displays stay opt-in), `--fallback-model`, and
  `CLAUDE_CODE_SUBAGENT_MODEL` for the agent's own subagents (left to the
  account).

Gemini CLI and Codex have their own model and reasoning settings; their
adapters do not pass them yet, so a level for them is refused.

## Design

- **Level**: a session's model, effort and context (`protocol/levels.rs`),
  each optional: a missing one is the account's own. Context is `auto`,
  `long` (Fable, Opus or Sonnet; not Haiku) or `compact_early` (200k tokens).
- **Who picked it** (`SessionInfo::pick`): the person, Settings ("Always"),
  the Coordinator with a one-sentence reason, or Settings' ceiling that held
  the Coordinator's choice.
- **Starting a task** (`orchestration.start`, `coordinator.send`,
  `agents.start` take `levels`): a model or level the person picked, or
  Settings' "Always", fixes the task's level: every session gets it and the
  Coordinator's picks are left out. Otherwise Settings' ceiling (`cap`) holds
  the coordinator itself and every part; without one, the coordinator runs
  on the account's default, unless that is Haiku: a lead that starts on
  Haiku goes on on Sonnet, as Haiku leads skip the role's rules (owner,
  2026-12-05).
- **The Coordinator** gives each worker `model`, `effort`, `context` and
  `why` with `spawn_agent` (`tools.json`), following the starting rules in
  `agents/roles/coordinator.md`. Without them a worker takes its
  coordinator's level, as before.
- **The person changes it** with `agents.set_level` (only on the computer):
  every Claude session of the task, running ones from their next message
  through the control requests above; the Coordinator no longer picks for
  the task.

## UI (variant A)

- One quiet word in the task's header line, next to its other facts:
  "Sonnet · medium", "Default model", or "Auto" while the Coordinator picks
  for each part. Claude tasks only. Rows in the list do not change.
- Pressing it opens a menu: who chose it and why, the parts' levels while
  the Coordinator picks, then Model (Default, Fable, Opus, Sonnet, Haiku), Effort
  (Default, Low to Max) and Context (Auto, Long, Compact early). A choice
  applies at once, without confirmation, to the whole task.
- Settings › Agents, "Model and effort": Auto (default), "Auto, at most"
  a model and effort, or "Always" a model and effort. A model picked for one
  task (`/model`, the model picker) wins over the rule.
- No prices or usage in any of it.

## Assumptions

- The coordinator itself stays on the account's default under Auto; the
  prototype's "Opus, medium" for it would change what people pay without
  their asking.
- "Auto" cannot be chosen back in a task's menu once the person set a level;
  a new task starts with the rule again.
- `[1m]` models depend on the account; an account without them gets Claude
  Code's own error at the next start, and a live change it refuses is
  logged and leaves the session as it was.
- The rule lives in the UI's settings: scheduled tasks start on the
  account's defaults.
- A ceiling holds the model and effort, not the context: a long context
  stays under it.
- In a task whose coordinator is Gemini or Codex, a level set from a part
  reaches the Claude parts only.
