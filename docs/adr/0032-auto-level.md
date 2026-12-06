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
