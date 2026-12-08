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
  list: Claude's classifier never judged it as a command.

The person's deny and ask rules decide first at every level, as before.
