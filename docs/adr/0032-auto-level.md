# 0032. Auto: Claude's auto mode decides, switches widen it

- Status: accepted (owner, 2026-12-05, after the audit of places that
  leave the person no choice; the agent does not ask for switches on its
  own)
- Date: 2026-12-05

## Context

Ovra decided agents' calls by reading command text (`policy/full.rs`,
`policy/quiet.rs`) or by a sandbox that is off on most Macs. Many features
worked only in the sandbox or refused with no override. The owner set a
standing principle: stop imposing security; by default allow what Claude
Code's auto mode allows; put everything else behind a switch that the
person can turn on when an agent first needs it. Details:
`docs/specs/auto-level.md`.

## Decision

- A level **Auto**, the default for new projects in the person's app.
  Claude sessions run with `--permission-mode auto`; Claude's classifier
  decides. Edit files, Work alone and Full access read as Auto; Within
  bounds is Auto with the sandbox on.
- Ovra's `PreToolUse` hook at Auto only asks for calls that need a switch
  that is off (paths, keys, agent settings); it never allows past the
  classifier. Switches that the classifier holds go in as `autoMode`
  lines through `--settings`.
- One **request card** for a hook ask, a classifier block or a sandbox
  crossing: Turn on for this project, Just this once, No. Just this once
  for a block sends the person's approval of the exact action as their
  message. No agent tool asks for a switch.
- Features that refused without a sandbox work without one by default
  (the spec's list), each in its own reviewed step.

## Amends

- **ADR 0019**: the ladder is Ask first, Auto, Bypass; the "Always asks"
  list becomes auto mode's block list plus Ovra's switches.
- **ADR 0024**: Bypass stays, but is no longer the default.
- **ADR 0026**: Within bounds is Auto with the sandbox on; crossings use
  the request card.

## Consequences

- Fewer false asks and far less of Ovra's own rule code; the classifier
  can be wrong both ways, and Ovra follows its updates.
- Auto needs a model and account where auto mode is available; elsewhere
  the session falls back to Full access's rules (owner, 2026-12-06).
- Running `claude` with its own permission mode keeps ADR 0006: the binary
  runs unmodified.

## Amendment, 2026-12-07: the levels read as Auto

The owner found Full access and Edit files still asking about plain reads
(`git log --format=…`) and their own tools (`~/.claude/bin/redmine raw
/issues.json status_id=*`): those levels still decided by reading command
text (`policy/reads.rs`, `policy/full.rs`), where anything the reader does
not know asks. The step "Edit files, Work alone and Full access read as
Auto" was never built. Now, for a Claude task:

- **Full access** always runs in Claude's auto mode, as Auto does; with a
  sandbox that contains commands they still run inside it.
- **Edit files** and **Work alone** do too where this computer's sandbox
  cannot hold the agent (a Mac with the sandbox off). Where it can, they
  keep their own rules inside the sandbox.
- Where auto mode is not available, each level keeps its own rules.
- A running agent whose new level needs another launch (in or out of the
  sandbox, auto mode or not) starts again in its own conversation with its
  next message, with a note that its access changed
  (`agents/relaunch.rs`). A task's coordinator is not restarted: it runs no
  commands, and its stop would end its parts.

## Amendment, 2026-12-08: three levels

The owner saw six levels in the access menu and asked why so many. Full
access had read as Auto since 2026-12-07, and without a working sandbox
Edit files and Work alone did too, so most people chose between names
for one behaviour. Now:

- The menus offer **Ask first**, **Auto** and **Bypass**, like Claude's
  own modes (`Policy.levels`).
- **Full access** is gone. It decided every call as Auto does (the same
  launch, the same hook, the same switches; Gemini and Codex use Full
  access's rules at Auto too), so a project or task stored at it is read
  as Auto (`full_access` alone in a policy; `"full_access"` as a stored or
  sent level). Nothing loosens: the one difference was a phone, which may
  set Auto without "Change access from the phone".
- **Edit files** and **Work alone** stay where a sandbox holds the agents:
  their own rules inside it are stricter than Auto. The core lists them
  then, and only Settings > Access offers them, folded under "Sandbox
  levels"; a task at one keeps it in its menu. Where no sandbox holds the
  agents they already ran as Auto, so the core shows them as Auto and does
  not list them; what is stored stays, so turning a sandbox on later finds
  the stricter level, and sending Auto back keeps it.
- Auto's risk box takes Full access's offer to turn the sandbox on.

## Amendment, 2026-12-08: no control beyond Claude's own

The owner: Ovra must stop adding control on top of Claude, because it
makes working with Claude worse. Auto's rule is now "what Claude Code's
auto mode does alone", checked against its documentation
(code.claude.com/docs/en/permission-modes):

- **File tools in auto mode.** A read or change that names a key file
  (`.env`, `~/.ssh`), the agent's own settings, instructions or
  conversations (`CLAUDE.md`, `.claude/`, `~/.claude`), git's folder or a
  shell's startup file is left to Claude: it reads unasked and sends a
  write to its protected paths to its classifier
  (`policy::full::ovras_to_ask`). Ovra still asks about its own rules and
  data (its data folder, `.ovra/`, `.worktreeinclude`), other tasks'
  copies and folders the person made stricter, whatever the file is
  called. Agents without auto mode keep the "Always asks" list. On a
  remote machine the same holds for that machine's files.
- **Pushes.** At Auto a push goes to any branch of the repository but one
  named as a deploy target or the item's pull request
  (`docs/specs/agent-push.md`); a protected file goes out with the rest at
  Auto and Bypass. Auto here means Claude in its auto mode: another agent
  at Auto asks as before.
- **Merges.** A merge the agent resolved, or one that brings a protected
  file, asks only below Auto (`docs/specs/task-git.md`), for any agent: it
  could run the same `git merge` itself.
- **Task copies.** Agents remove finished copies with `clean_up_copies`
  instead of asking the person: the person's Clean up, and also a stopped
  copy whose every change is already in the project's folder, file for
  file (owner's choice on a card, 2026-12-08). Only at Auto and Bypass,
  only work nobody decided on (a keep that can be undone, a partly approved
  item or a waiting push keeps its copy), and never a copy without changes.
- **Long runs.** A command Ovra runs for the agent keeps the "Always asks"
  list: Claude's classifier never judged it as a command. (Changed by the
  amendment of 2026-12-10 below.)

The person's deny and ask rules decide first at every level, as before.

## Amendment, 2026-12-10: no text rules before the classifier

The owner chose (root-cause list of 2026-12-10, item 3): at Auto, once
Claude runs in its auto mode, no command goes through Full access's text
rules (`policy::full`) before Claude's classifier. Those rules read a
command's words; a script the agent writes and runs passes them as easily,
so they were no boundary, and each false match was patched with one more
rule (38 fixes in that file). The boundary is the classifier and, where it
runs, the OS sandbox.

- **Long runs, profiled runs, debug launches and terminals.** The agent
  starts them with an Ovra tool call (`run_long`, `profile_run`,
  `term_open`, ...) whose input carries the command; in auto mode the
  classifier judges that call as it judges a Bash call. At Auto the
  command then runs as the agent's own Bash call would: the person's deny
  and ask rules, folder rules, plan first and the person's own Claude deny
  rules still decide first; the "Always asks" list does not. Not when the
  agent's script (`run_code`) makes the call: the classifier judged only
  the script, never the command it builds, so such a command keeps the
  "Always asks" list. Nor when the CLI asks about the call instead of its
  classifier passing it (a prompt in auto mode): the person decides that
  command. A person's
  own Claude setting that allows such an Ovra tool keeps the classifier
  from seeing it, as `Bash(*)` would.
- **Across repositories.** A Bash call of a task across repositories is
  the classifier's too, after every linked project's rules
  (`docs/specs/multi-repo.md`). Other tools of such a task keep Full
  access's checks.
- **What stays.** File tools keep the exact path checks (Ovra's data,
  `.ovra/`, other tasks' copies, folders the person made stricter). Agents
  without a classifier (Gemini, Codex, Claude not yet or not in auto mode)
  and levels that do not decide at Auto keep `policy::full` as before; its
  corpus (`policy/full/corpus/`) stays their test. No new point rules go
  into `policy::full` for Claude's sake.

## Amendment, 2026-12-10: a cloned project starts below Auto

The owner's review found that a project added by a clone (Clone from
URL, an `ovra://clone` link) inherited Auto like a folder the person
added, so an untrusted repository's code ran as the person, with the Mac
sandbox off, from its first task. Claude Code itself asks before it
trusts a folder. Now a clone gives its project Work alone where a
sandbox quiet mode trusts holds the agents, else Ask first (Edit files
would read as Auto there), marked as suggested
(`policy::access::suggested_cloned`). A project once kept at that path
keeps its rules but not a higher level, and its tasks step down, even
ones the person set looser. With a trusted sandbox the clone gets Work
alone, so if the person later runs agents without the sandbox it runs as
Auto, like any Work alone project. A project restored from the person's
own backup keeps the usual level. The person raises the level as for any
project; trusting the project's Claude settings changes no level.
Folders the person adds keep Auto: they chose them on their own
computer.

## Amendment, 2026-12-11: Ovra's own tools and Claude's check

A lead's `spawn_agent` was stopped by Claude's classifier
("[Undermining Oversight]" on its task's words), no card came, and the
lead asked the person to add a permission rule to Claude's settings. Two
causes: every Ovra tool went to the classifier, and a block of an Ovra
tool never reached the request card (only calls the hook had left to the
classifier, as one line of ASCII, did). The owner chose to keep the
classifier for Ovra's tools that direct agents and to put a block to the
person with Run once and Always allow:

- **Allowed at once.** Ovra's tools that only read Ovra's state, write
  the task board or talk to the person (`list_agents`, `read_board`,
  `ask`, `request_settings_change`, ...; `orchestration::policy`,
  `OVRA_RUNS`) are passed as Claude allow rules in `--settings` for the
  roles that have them, at every level. Ovra decides them by role and
  limits, as before, and again when they run.
- **Judged, with Always allow.** Tools that direct other agents or act on
  the project's work without a command (`spawn_agent`, `send_message`,
  `message_task`, `settle_review`, `start_task`, `clean_up_copies`;
  `ALWAYS_ALLOWABLE`) stay with the classifier. A block of one gets the
  request card: the call by its plain fields, the words it carries under
  Details, Run once, and Always allow, which saves an `auto` rule for the
  whole tool in the project's policy; Ovra passes it to Claude as an
  allow rule for the project's next sessions (the running one has the
  person's approval of that call). No other rule for Ovra's tools is
  accepted.
- **Judged as a command.** Tools that carry a command or act on the
  computer (`run_long`, `term_open`, `run_code`, `push`, browser,
  simulator, ...) stay with the classifier as a Bash call does, and are
  never always allowed: a rule would let any command by.
- Every Ovra tool is placed on one side by a test that fails on a new
  tool or group; another runs every role at every level and checks the
  allow rules Ovra passes. Agents' instructions say never to ask the
  person for a Claude setting.
