# Claude in a terminal, the fallback start

Status: the owner chose option 1 on 2026-11-29; built 2026-11-30, off by
default (see "What was built"). ADR 0006 ("Pricing risk") asks for this
path to be kept ready behind `AgentRuntime`.

## Problem

Every Claude session today is `claude -p` over stream-json (ADR 0006).
On 13 May 2026 Anthropic announced a separate credit for `claude -p`, the
Agent SDK and third-party apps, then paused it on 15 June and promised
notice before it returns
(`/mnt/project-files/ovra/research/claude-cli-usage-policy.md`). If it
returns, `-p` sessions stop using subscription limits. The interactive
`claude` in a terminal was not part of that change.

So Ovra needs a second way to run the same session: the interactive
`claude` in a pseudo-terminal, behind the same `AgentRuntime`, off unless
the person turns it on. The main `-p` path does not change.

## What the interactive CLI gives and takes away

Checked against `claude --help` of Claude Code 2.1.332 (2026-11-29):

| Today's `-p` feature                                                                                                                                                                                                          | Interactive `claude`                                                               |
| ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------- |
| `--setting-sources`, `--strict-mcp-config`, `--mcp-config`, `--tools`, `--disallowedTools`, `--append-system-prompt`, `--model`, `--session-id`, `--resume`, `--fork-session`, `--add-dir`, `--settings`, `--permission-mode` | Same flags, not `-p`-only                                                          |
| Approvals as `can_use_tool` control requests                                                                                                                                                                                  | None: no control channel. Claude asks in its own terminal prompt                   |
| `PreToolUse` policy hook as an SDK callback                                                                                                                                                                                   | Only as a `command` hook in `--settings`: a program Claude runs per call           |
| IDE tools as the in-process `sdk` MCP server                                                                                                                                                                                  | None: `type: sdk` needs the control channel. A stdio MCP server process would work |
| Text deltas, `assistant`/`result` events                                                                                                                                                                                      | None: only the screen, plus what hooks report (`PostToolUse`, `Stop`, ...)         |
| Cost, usage, `--max-budget-usd`                                                                                                                                                                                               | None (`--max-budget-usd` is `--print`-only)                                        |
| Billing source from `system/init`                                                                                                                                                                                             | Not reported; `claude auth status` per account still works                         |
| No workspace trust dialog                                                                                                                                                                                                     | Claude Code's own trust dialog shows for each new folder (every worktree)          |
| Interrupt as a control request                                                                                                                                                                                                | Esc typed into the terminal (to verify)                                            |

Sandbox, environment allowlist, netproxy, secrets, accounts
(`CLAUDE_CONFIG_DIR`) and protected paths wrap the process, not the
protocol, so they apply unchanged to a process in a PTY.

## Where the guarantees would break, and how to keep them

1. **Ovra's policy rules.** Today a `PreToolUse` SDK hook asks the core
   about every call. A `command` hook can do the same only if it reaches
   the core (a channel out of the sandbox) or decides alone from a copy of
   the rules. Claude Code can skip hooks from `--settings` when the user's
   or managed settings say `disableAllHooks` or `allowManagedHooksOnly`
   (to verify which),
   and a hook that fails (other than exit 2) or times out lets the call go
   on to Claude's own permission flow, where the user's allow rules can
   pass it. Rules:
   - The hook program fails closed: any error, a rule it cannot read or a
     deadline below the hook timeout ends in exit 2 (blocked).
   - A `SessionStart` hook must check in before Ovra sends the first
     prompt. No check-in within the start timeout: Ovra stops the session
     and says hooks are off in Claude's settings. The prompt is never
     passed on the command line, so nothing runs before the check-in.
   - Hooks go inline in `--settings` JSON, never in a file the agent can
     write; Claude Code reads hooks once at start.
   - `permissions.disableBypassPermissionsMode: "disable"` in the same
     `--settings`,
     and `--permission-mode default` as today.
2. **Typed prompts.** Text typed into the terminal is a person at the
   keyboard: a line starting with `!` runs a shell command without a tool
   call (no hook), and `/` runs a slash command (`/permissions` can add
   allow rules). Ovra sends prompts as bracketed paste with every control
   character and Esc removed, and never lets a prompt start with `!` or
   `/` (an invisible word joiner first, to verify on the real CLI). Prompts built from
   other people's text (issues, CI logs) keep the rules of
   `docs/specs/task-context.md`.
3. **Approvals.** Without a channel, Claude asks in its own prompt in the
   terminal. Ovra shows that terminal in the task view and the person
   answers there. Ovra's auto-allow, Always allow and quiet mode do not
   apply: more prompts, never fewer. The phone companion cannot answer
   them.
4. **Review and direct mode.** Direct mode attributes files through a
   blocking `before_tool` round trip to the core; without a channel it is
   refused, like for agents without `enforced_policy` (ADR 0011). Workers
   and solo tasks run in their own worktree and are reviewed at the end.
5. **Workspace trust dialog.** Claude Code asks it for every new folder.
   Ovra never answers it by typing; the person does, once per worktree.
   This is Claude Code's own consent, separate from Ovra's project trust,
   which still picks `--setting-sources` as today.

## Options

### 1. Terminal with local hooks (recommended)

- `crates/agent-runtime` starts `claude` (no `-p`) in a PTY through the
  same `Sandbox::wrap` (`portable-pty`, MIT, already used by `ovra-pty`).
- Hooks are Ovra's own program in a hook mode (the binary already bound
  into the sandbox as its helper). `PreToolUse` decides from the
  session's rules, which the core passes at start as a read-only file in
  the session's own folder: deny or ask (ask = Claude's own prompt), exit
  2 on deny or any error. `SessionStart`, `PostToolUse`,
  `UserPromptSubmit`, `Stop` and `SessionEnd` append one JSON line each to
  an events file in the same per-session folder (size-capped; the core
  only parses it). Rules added during the session apply from the next
  session.
- The core gets turn ends (`Stop`), tool ends (`PostToolUse`) and the
  check-in from that file, and the screen as the transcript.
- Capabilities: `enforced_policy` true; `approvals`, `ide_tools`,
  `text_deltas`, `usage`, `cost`, `billing`, `interrupt` (until Esc is
  verified) false. So coordinators, direct mode and budgets are refused;
  solo tasks, workers without IDE tools and research sessions run.
- No new path out of the sandbox: the session's folder is the session's
  own, like its worktree.
- UI: Settings > Agents, under Claude: **Start Claude in a terminal**
  (off), one line on why ("Use this if Claude stops counting tasks
  against your plan"). A session started this way shows its terminal in
  place of the transcript, with a note that approvals are answered there.

Cost: about 3 days in small commits: protocol and settings field;
PTY launch and prompt sanitizer; hook mode and events file; core wiring
(rules file, refusals); UI terminal view; tests on a fake interactive
`claude`.

### 2. Terminal with a bridge to the core

Everything in option 1, plus the hooks and a stdio MCP server talk to the
core over a per-session Unix socket, the same design as the ACP MCP
bridge (`docs/specs/more-agents.md`, step 7): a 0700 folder bound
read-only into this session's sandbox, a random 256-bit token, constant
time compare. `PreToolUse` then waits for the core and the person's
answer in Ovra's approval cards, so auto-allow, Always allow, the phone,
IDE tools, coordinators and direct mode keep working.

It needs the owner: Claude sessions get a socket into their sandbox
(today only ACP workers on Linux do), the bridge moves out of
`crates/acp-client` into a crate both runtimes may use (new crate-graph
edges), and macOS still cannot reach the socket. About 5 days.

### 3. Keep the design only

Build nothing until Anthropic announces the `-p` change again; they
promised notice. Then build option 1 or 2.

## What was built

Option 1, with one change from the text above: a terminal session reports
`enforced_policy: false`. Deny rules are still enforced by the hook, but
Ovra's approval cards, auto-allow and Always allow do not run, so the
session counts as isolated (ADR 0011): solo tasks and workers in their own
copy, research only as a second opinion; direct mode, coordinators, plan
first and IDE tools are refused.

- `crates/core/src/agents/terminal.rs`: the setting (`agents.terminal`,
  `agents.set_terminal`) and the swapped capabilities; the screen is
  `agents.screen`, `agents.screen_input`, `agents.screen_resize` and the
  `agents.screen` event. The phone gets none of them.
- `crates/agent-runtime/src/terminal/`: the PTY session, the hook mode
  (`--ovra-claude-hook <folder>`, `policy::decide_in_hook`, which never
  allows), the events file and the paste sanitizer. Not on Windows: hooks
  need a POSIX shell.
- The UI: the switch under Extra features, and the screen (xterm) in place
  of the transcript.

Only the person on the computer writes into a terminal session, because
an Enter there can answer what Claude asks:

- Ovra presses Enter only for the task's own prompt, after the check-in.
  A later message is pasted, after a word joiner so a lone digit is no
  menu's shortcut, and waits for the person's Enter on the screen; one
  sent before the check-in waits for it.
- The phone cannot send to a terminal session, and queued messages, board
  deliveries and side questions (`claude -p`) are refused for one.
- The session's folder is read-only in the sandbox, so the agent cannot
  rename it or put other rules in its place; only the events file in it
  is writable. The hook checks the rules against a SHA-256 on its command
  line, and writes only the events file Ovra made (same device and inode,
  one link), opened without following links or waiting on a pipe; it
  blocks the call otherwise. Ovra reads that file through the handle it
  opened when it made it, capped per read and in size. Prompts from that file never show
  as the person's words: what was typed stays on the screen.

Limits:

- Where the sandbox is off (macOS until it is verified), the agent can
  write its own rules and events files, as it can write anything else.
- The check-in deadline (600 s) is not covered by a test.
- The events file's device and inode check is Unix only; Windows has no
  terminal start.
- On macOS, whether Seatbelt keeps the session folder read-only depends
  on where `TMPDIR` points; the rules digest and the events file check
  hold either way. To verify on a Mac.
- Plan first is refused for a terminal start by the settings that start
  read; only a settings change between a task's check and its worker's
  start reaches that check, so no test covers it.

## Testing

- A fake interactive `claude` (a `fake-claude` mode that draws a prompt,
  runs the hook commands it is given and writes their events) covers the
  check-in, fail-closed hooks, the sanitizer, turn ends and refusals.
- `insta` snapshots for the command line and the `--settings` JSON.
- `tests/security`: a terminal session cannot write the rules file and
  cannot reach another session's folder.
- Done on the fake: check-in before the first prompt, a denied and an
  asked `Bash` call, a session whose hooks never run, the sanitizer, the
  settings snapshot, refusals in the core and the UI switch.
- Needs a real signed-in Claude (owner's Mac or `just agents-live`): the
  check-in on a real start, Esc as interrupt, that the word joiner
  (U+2060) stops `/` and `!` lines, that `matcher: "*"` covers every event,
  `last_assistant_message` in `Stop`, that a paste without Enter answers
  no menu, that no dialog follows the check-in, the trust dialog on a worktree, and that the interactive path
  really bills to the plan.
