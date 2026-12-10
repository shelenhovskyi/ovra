# 0024. Bypass: a level where nothing asks

- Status: accepted. The owner asked for it and made it the default for new
  projects on 2026-12-04; it is a security loosening the owner chose.
- Date: 2026-12-04
- Amended by: ADR 0026 (the task boundary: the sandbox decides, not the
  command's text), ADR 0032 (Auto: Claude's auto mode decides, switches widen
  it)

## Context

Full access (ADR 0019) still asks before keys and passwords, pushes, `gh`,
Ovra's own rules and data, the agent's settings, a `cd` out of the task's
folder and folders whose rules the person made stricter. The owner found
it still asks too often and wants a level where the person lets the agent
do anything they can, with no question at all, and wants it as the level
new projects start with.

## Decision

- **A fifth level, `bypass`** (in the UI: Bypass), after Full access and
  drawn apart from the ladder with it. It is Full access without the
  "Always asks" list: every call runs unasked, as the person, outside the
  sandbox (`AgentSpec::outside_sandbox`, as Full access). Only the
  person's own **deny** rules still refuse; their ask rules, folder rules
  and the "Always asks" list do not ask. Plan first still holds a task's
  commands until the plan is approved: that is the person's own choice for
  the task, not a permission. Ovra's own push tool runs without asking too.
  It reaches across repositories, since it checks no path.
- **Stored** as `Policy.bypass` on top of `Policy.full_access` (which keeps
  Work alone's switches), set and ended only by naming a level in
  `new_tasks`, as `full_access` is. A client that does not know the field
  keeps it.
- **The default for new projects.** A project added in the person's own
  app (desktop or headless) starts at Bypass, marked as suggested; Settings
  > Access, the Coordinator's More menu and a task's access menu change
  it. Projects that exist keep their level. A core built for tests keeps
  ADR 0019's suggestion so tests start from a level that asks.
- **What does not change.** Never on a remote machine (refused as Full
  access is); never from the phone or an agent tool; a scheduled run gets
  at most Work alone; the Coordinator does not continue a stopped Bypass
  task on its own; a terminal session, a research session and an agent
  whose calls Ovra cannot decide stay in their sandbox; the agent's
  browser always runs in its sandbox (ADR 0009).
- **Seen and logged.** A task at Bypass shows a red "Bypass" in its header,
  which opens its access menu; the chip is red. Every call Ovra decides is
  written to the activity log as allowed by `bypass`, and shows in "What it
  did without asking" as "Allowed by Bypass". Calls the agent's own program
  allows by itself (reads, the person's own allow list) never reach Ovra
  and are not logged, as at every level. An unreadable policy decides
  nothing: the hook refuses the call and Ovra's own push asks, as at
  every level.
- Parts take their task's level as for every level (ADR 0019).

## Amends

- **ADR 0019.** "Always asks, at every level" holds at every level but
  Bypass. "Defaults (D1)" holds for a core on a remote machine; in the
  person's app new projects start at Bypass.

## Consequences

- A tricked or mistaken call at Bypass can use the person's keys, push
  anywhere, act with their GitHub login, and change Ovra's own rules and
  log, before anyone sees it. The activity log records each call but
  cannot undo it; Discard undoes only what is in the task's copy.
- Questions before a push or a forced push can come back as their own
  opt-in if the owner asks for them.

## Amended by ADR 0032 (2026-12-05)

Auto (`docs/specs/auto-level.md`) is the default level; see ADR 0032 for
what it changes here.

## Amendment 2026-12-10: a browser that read the web

Owner, 2026-12-10: an agent with a browser reads untrusted text, so it
gets fewer rights. Once a session's browser loads a page from outside this
computer (anything but `about:blank` and its own granted local servers),
for the rest of that session Bypass decides as Full access did: the
"Always asks" list (keys, settings, pushes, leaving its folder) asks
again, and `start_task` shows the card. The person's own rules still
decide first. This narrows access, so it needs no ask.

Limits: the mark lives with the session's browser in memory, so a session
that Ovra starts again after a restart gets Bypass back; and Claude's own
web tools (`WebFetch`, `WebSearch`) and other servers' fetch tools do not
set it yet. Both are follow-ups.
