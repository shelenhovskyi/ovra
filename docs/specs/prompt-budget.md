# Prompt budget per role

What Ovra puts into an agent's prompt grows with the project: the
Coordinator's journal, notes, plan, rules files, handoff and conversation.
Each source has a limit in code, and `agents/roles/prompt-budget.json`
holds the tokens each role may reach, the way `tool-budget.json` does for
tools (`tool-groups.md`).

## What is counted

- `roles`: each role's fixed instructions as the CLI gets them
  (`agents/roles/*.md`, joined as in `agent-runtime/src/launch.rs`).
- `coordinator_turn`: the Coordinator's turn with every source filled past
  its limit (500 long lines, 60 long notes, a plan with 30 stops, rules
  files over the cut, a long handoff, long replies), per section and in
  all, for a new conversation and for a turn of the kept one. The
  person's own message and attachments are not counted.

Tokens are estimated at four characters a token. The test
(`crates/core/src/orchestration/tests/prompt_budget.rs`) keeps a snapshot
table, so every change shows in review.

## Limits

| Source                                    | Limit                                                       |
| ----------------------------------------- | ----------------------------------------------------------- |
| Journal (new conversation)                | 200 lines of 200 characters                                 |
| Notes                                     | 60 notes of 200 characters                                  |
| Plan                                      | 8 open stops, 20 ideas not taken                            |
| Rules files (`AGENTS.md`, `CLAUDE.md`)    | 8,000 characters each                                       |
| Handoff                                   | 15 lines of 300 characters                                  |
| Conversation (new conversation)           | last 12 lines of 2,000 characters                           |
| Since the last answer (kept conversation) | last 30 lines of 2,000 characters, with a count of the rest |

Before 2026-12-06 the conversation lines, the handoff lines and the lines
since the last answer had no limit: the worst new turn reached about
96,000 tokens and a kept one far more; now about 28,000 and 20,000.

## Changing it

Shorter is free. Raising a number in `prompt-budget.json` goes in the same
commit as the change that needs it, with the reason.
