# Auto: Claude's auto mode decides, switches widen it

Status: approved by the owner 2026-12-05 ("I agree with everything",
23:53 UTC), with the coordinator's change that the agent does not ask for
a switch on its own. ADR 0032. Amends ADR 0019, 0024 and 0026; the
owner's audit of places without a choice is in project files,
`ovra/no-choice/index.html` (v2).

## Principle (owner, 2026-12-05)

Security matters, but Ovra stops imposing it. By default an agent may do
what Claude Code's auto mode allows. Everything else is behind a switch,
and the person sees a request the first time an agent tries it. A person
with no technical background works without friction; a person who knows
what they want can tune every switch. Everything works without the
sandbox.

## Levels

- **Ask first**: unchanged.
- **Auto** (new, the default for new projects in the person's app; a
  cloned project starts below it until the person picks Auto, ADR 0032
  amendment 2026-12-10): the
  Claude session starts with `--permission-mode auto`. Claude's own
  classifier decides each call; Ovra adds only its switches (below).
  Stored as `AccessLevel::Auto`. Full access, and Edit files and Work
  alone where no sandbox can hold the agent, are decided as Auto for a
  Claude task (ADR 0032, amendment 2026-12-07); Auto is the level new
  projects suggest. Since 2026-12-08 Full access is Auto itself, and the
  menus offer Ask first, Auto and Bypass only (ADR 0032, "three levels"). Within bounds (ADR 0026) is
  Auto with the sandbox on: commands are also run inside the task
  boundary, and a crossing shows the same request card.
- **Bypass**: unchanged (ADR 0024); no longer the default.

Gemini and Codex sessions at Auto keep their own asking mode in their own
copy; their questions come to the same card, decided by today's rules
(`policy/quiet.rs`, `policy/reads.rs`). The classifier is Claude's only.

Where auto mode is not available (a model older than auto mode supports,
an organization that turned it off), the `system/init` line reports
another permission mode. The session then runs with Ovra's own
rules (`policy/full.rs`), as do agents without auto mode (the fake
agent, ACP agents); the task's access chip is to say "Auto is not
available for this model" once (step 4). For any run launched in auto mode the hook lets
through only the commands and other tools the classifier decides (the
first line decides only whether it decides any); file
tools and everything a rule of Ovra's decides are asked through the
hook, so Ovra's own checks answer them (keys, Ovra's data, a level the
person lowered while the agent runs).

## How a call is decided at Auto

1. The person's own deny rules refuse first, as at every level.
2. Ovra's `PreToolUse` hook checks the switches it holds by path or name
   (below). A call that needs a switch that is off answers `ask`; the CLI
   then sends `can_use_tool` and Ovra shows the request card. Anything
   else answers nothing (`{}`), so the classifier decides. The hook never
   answers `allow` at Auto, except to put a command in the sandbox
   (`updatedInput`), so it never skips the classifier.
3. Claude's classifier allows or blocks. A block arrives as the
   `system/permission_denied` line and the `PermissionDenied` hook, with
   the tool input and the reason. Ovra shows the request card.
4. `policy/full.rs` and the command half of `policy/quiet.rs` do not run
   for Claude sessions at Auto.

Switches reach the classifier as prose lines in `autoMode.allow` and
`autoMode.soft_deny`, passed with `--settings` (Claude reads `autoMode`
from `--settings` and the person's own settings, never from project files,
so a repository cannot add its own allow lines). A switch changed while a
task runs applies from the task's next start; the request card's "Just
this once" covers the call now.

## The request card

One card for every kind: "It wants to <action>", in plain words, with
the exact command or path below it in code style and one sentence of
risk. When the agent described the call (the `description` of a shell
call), one more line shows it as the agent's: "It says: …". Buttons:

- **Turn on for this project**: sets the named switch, and the call runs.
  Shown only when the block maps to a switch (a hook ask always does; a
  classifier block does when its reason names one of Ovra's own rule
  lines).
- **Just this once**: the call runs now. For a hook ask, Ovra allows the
  `can_use_tool` request. For a classifier block, Ovra sends the agent
  the person's approval of that exact action, word for word ("I approve
  this exact action: `<command>`"), as the person's message. Auto mode
  treats a message that names the exact action as the person's intent,
  and the agent tries again. Checked on Linux with claude 2.1.337.
- **No**: the agent hears that the person said no and works without it.
  The task does not show this switch's card again.

The card sits where the person already looks: in the task, in Needs you,
in the Coordinator's "These wait for you", as a system notification, and
on the phone. While it waits the agent goes on with other work. After 30
minutes with no answer the call counts as refused and no switch changes.
Each answer is an activity-log line. A classifier block that Claude marks
as one the person cannot clear (`hard_deny`) shows as a plain line
without buttons. The phone shows Just this once and No; Turn on only
with the "Change access from the phone" switch.

There is no tool for the agent to ask for a switch on its own. A card
comes only from a call that was actually stopped, so a tricked agent
cannot keep asking the person to turn switches on.

First cut (step 3a): a classifier block reaches Ovra as the
`system/permission_denied` line (`tool_use_id`, `decision_reason_type`
`classifier`, `decision_reason`), which carries no input; Ovra matches
the id to the call its hook left to the classifier. The card is a
settings question on the task's board (`SettingsChange::Once { action,
reason }`, posted only by Ovra, never by an agent), so it shows wherever
board questions show, with Just this once and No. Each action is asked
once per agent session in this run of Ovra, never answered for another part's same call. Only a
one-line ASCII action without a backtick or `<` gets a card, so the card
shows exactly what the answer approves and nothing can end its code
span; a contained command's block gets none. Not yet: Turn on, the
30-minute refusal, the agent's own description line, the activity-log
line, sessions outside a task, an answer in words through the
Coordinator (refused: only the card answers), telling a `hard_deny` block apart
(`decision_reason_code`), and the phone (it says to answer on the
computer; the core refuses a phone's approval). The approval reaches
the asking agent as the person's own message, built by the core from
the stored action, in the same message as the board's answer, never
only as a board entry another agent could imitate. It stays in the conversation,
so auto mode may let that exact action through again in the same run;
and a slightly changed command is a new card (bounded by the board's
per-agent limits).

## Switches

All off by default, listed in Settings > Access in groups, each with when
and from which card it was turned on, and each with Turn off. Per project
unless said.

| Group           | Switch                                                                                       | Held by         |
| --------------- | -------------------------------------------------------------------------------------------- | --------------- |
| Files           | A folder outside the project, read or read and write (today's folder rules)                  | hook, by path   |
| Files           | Key folders (`.ssh`, `.aws`, keychains, browser profiles), read only, from the computer only | hook, by path   |
| Files           | The agent's own settings and hooks, `.git/hooks`, `.git/config`                              | hook, by path   |
| Network         | One address on the local network, with its port (sandbox on)                                 | netproxy        |
| Git             | Push to the default branch                                                                   | classifier line |
| Git             | Force push                                                                                   | classifier line |
| Running         | The agent's browser without a sandbox (only where there is none)                             | core            |
| Schedules       | A schedule runs at Bypass (on the schedule; times only, never an event's)                    | core            |
| Remote machines | Bypass on this machine; run without a sandbox where it has no bubblewrap (per machine)       | core            |
| Phone           | Change access from the phone (global, in Settings > Phone)                                   | core            |

Never, at any level but Bypass: writing Ovra's own data and rules, and
other tasks' copies (auto mode itself refuses an agent that changes its
own oversight).

## Allowed by default (no switch)

From the audit (numbers as on the page): 1 the person's `!` commands run
without a sandbox, in the task's folder; 2 the check before review runs
without a sandbox; 3 plugins the person turned on run their hooks without
a sandbox; 4 a stored key goes to its own host, as an environment
variable where there is no netproxy; 5 Gemini and Codex run on a Mac
without a sandbox, in their own copy and their own asking mode; 6 second
opinion likewise; 7 dev servers on Windows as on macOS; 9 the person's
environment reaches the agent, except Claude's own login variables (ADR
0006); 10 the person's own MCP servers from `~/.claude.json` load, each
can be turned off; 11 a plugin that installs by a command installs on the
person's press, with the command shown; 12 `localhost`, except Ovra's own
ports; 13 push to the task's own branch (2026-12-07, `docs/specs/agent-push.md`); 15 Seatbelt is a trusted sandbox;
16 schedules run at Auto; 17 the Coordinator continues a stopped task at
its own level; 18 remote machines at Auto; 19 the phone starts tasks (at
Auto); 20 the phone keeps work and approves plans. Each lands as its own
step with its own tests and reviewer round.

Items 16 and 18 and the three switches above for schedules, remote
machines and the phone landed on 2026-12-07 (ADR 0014, 0016 and 0017
amendments). Remote machines keep their sandbox below Auto: a machine
without one runs no agent until its switch is on.

Added by the owner on 2026-12-06 ("as you advise"): a task copy's setup
(worktree setup and copies made ahead) runs without a sandbox where pods
may; plugins from npm and pip install on the person's press, the package
named; for a task below Auto, the check before review that would run
without a sandbox first shows its command and runs once the person lets
it (then by itself for that command in that project); the `!` commands
run through `cmd.exe` on Windows.

## Security

Auto trusts Anthropic's classifier for what Ovra's text rules decided
before. Gained: one well-maintained list, updated with Claude, that reads
intent and context instead of command text; far fewer false asks.
Accepted: the classifier can be wrong both ways, and a tricked agent at
Auto can do what auto mode allows (edits in the folder, installs, reads of
`.env`, sends a key to its own host, pushes to its branch). The switches
keep the person's own red lines exact (paths, branches), and the sandbox,
where it is on, still holds the boundary. Turning on a switch is the
person's choice on a card that names the risk.

## Open (spike on the owner's Mac when online)

- Whether the classifier's checks count against the plan's limits, and
  how much (`claude auto-mode` docs say nothing).
- The reason text of a block by one of Ovra's own `soft_deny` lines, to
  map it to its switch (the server-side classifier gave "no explanation"
  in the Linux spike).
- `PermissionDenied` hook and `permission_denied` line on macOS with the
  person's subscription login.

## Steps

1. Protocol: `AccessLevel::Auto`, its reading of old levels, the default
   for new projects (core and `ui/src/lib/protocol/`).
2. Runtime: `--permission-mode auto` and `--settings` autoMode lines;
   `PermissionDenied` hook and `permission_denied` line to a new
   `AgentMessage::Blocked { tool, input, reason }`; fallback when init
   reports another mode.
3. Core: the hook at Auto (switch checks only, else pass); the request
   card's three answers, Just this once for blocks; the switch store.
4. UI: the card (task, Needs you, Coordinator, phone), Settings > Access
   switch list, the access menu's Auto row.
5. The defaults list above, one small step each.
6. `policy/full.rs` out of the Claude path at Auto; its corpus stays as a
   test (`runs.txt` must run unasked by the hook).

## Tests

Core: a call at Auto passes the hook unless a switch covers it; each
switch asks when off and passes when on; a block becomes a card; Just
this once sends the exact approval; No silences the switch's card for the
task; 30 minutes refuses; the phone cannot Turn on. Runtime: launch
arguments snapshot (`insta`) at each level; a recorded `permission_denied`
fixture becomes `Blocked`; init in another mode falls back. e2e with the
fake agent: a blocked call shows the card, Just this once lets the retry
run, Turn on sets the switch.
