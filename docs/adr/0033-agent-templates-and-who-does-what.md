# 0033. Agent templates and who does what

- Status: accepted (owner, 2026-12-06: variant A of the Coordinator setup
  research, its other questions as recommended)
- Date: 2026-12-06
- Extends: ADR 0011 (providers), ADR 0028 (the Coordinator as a partner)

## Context

Ovra runs Claude, Gemini and Codex (ADR 0011), but a task's lead starts
every part on Claude: `spawn_agent` takes a model and an effort, not an
agent. Other agents work only as a solo task or a second opinion. The owner
asked for one place to set up the Coordinator, with rules such as "Claude
plans, Codex writes the code, Gemini checks it", agent templates the
Coordinator builds parts from, a pace for how much it spends and a ceiling
for how much of the computer it uses. Details:
`docs/specs/coordinator-setup.md`.

## Decision

- **Templates** are data: agent, Claude's model and effort, what it does
  (plans, builds, checks, researches), an access level no higher than the
  task's, when to use it, instructions, skills and a fallback. A project's
  templates live in `.ovra/agents/*.md` (protected, loaded only in a
  trusted project); the person's own live with Ovra's settings. The project's
  wins on a name.
- **Who does what** is the person's per-project rule: the lead's template
  (Claude only for now), the parts' default template with exceptions, and
  an optional check before Keep. The core applies the default when the lead
  names no template, so the rule holds without the model's help.
- `spawn_agent` gains `template`. A part's provider, level, access and
  extra instructions come from it; a provider that is not ready falls back
  and says so. A part never gets more access than its task.
- **Pace** (Lite, Economy, Standard, Max, Ultra) per project sets parts' models, effort
  and parts at once in the core, and tells the lead how widely to split.
  **Computer** (Light, Balanced, Most of it) sets agents at once and the
  memory and CPU thresholds at which queued parts wait. Neither changes
  access; Decides stays as ADR 0028 says.
- The check before Keep runs the checker as a second opinion on each ready
  part, sends its findings to the lead and holds Keep until it finished.

## Consequences

- A part may run on another vendor's agent, with that agent's own asking
  mode and billing (ADR 0011, auto-level item 5); the part's row names the
  agent and the template's sheet names the plan it uses.
- Templates from a repository are instructions to agents: they load only
  when the person trusts the project, and agents cannot write them.
- A non-Claude lead needs Ovra's tools through the MCP bridge on every OS;
  until that is checked on a Mac, only Claude plans.
- `tools.json` changes (security code): an independent reviewer decides.
