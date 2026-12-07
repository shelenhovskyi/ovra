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
