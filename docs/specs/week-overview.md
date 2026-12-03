# This week and Look back

Status: approved 2026-12-03. The owner took ideas 4 and 5 of the dev
panels list (`/mnt/project-files/ovra/dev-panels/index.html`) with the
recommended variants: a page opened by hand, and a look back that runs only
from the person's press.

## This week

A small view in the sheet, like the Activity log. It opens from the
project menu (the project's name in the top bar, "This week") and from the
palette ("This week"). Nothing shows it on its own, so it takes no space
until the person asks.

- A **Week / Month** switch (the last 7 or 30 days, Week first).
- One line: "38 commits, 214 files" and "+6,120 −2,870 lines".
- Three numbers: **Kept**, **Discarded** and **Streak** (days in a row with
  a commit or a kept task, ending today or yesterday).
- A **heatmap** of the last 12 weeks, one cell per day, four shades by the
  day's commits plus kept tasks; each cell's tooltip says the date and the
  count.
- **Changed most**: the five files the most commits touched in the range,
  with the count; pressing one opens it.
- **Look back with an agent** (below).

No cost, tokens or time: those are opt-in elsewhere (Resource usage). No
share of accepted lines: it measures the agent, not what helps the person.
A project outside git shows only the task numbers.

## Look back

"Look back with an agent" (on the page and in the palette) looks at the
last 14 days of the project and proposes a few lines that would save the
person time. It never starts on its own (CLAUDE.md, agents start only from
a person's action).

Two kinds of suggestion, each with **Add** and **Skip**:

1. **Always allow** for a command the person allowed by hand at least three
   times and no rule decides now ("You allowed `pnpm vitest run` 12 times").
   The core finds these in the activity log itself; no agent is needed.
   Add goes the same way as "Always allow" on an approval: the same
   narrowest rule (`policy::offer`), the same refusals (commands that
   install, delete, push or reach the network are never offered), refused
   when a project rule now asks about or refuses the command, recorded in
   the activity log as a rule the person added. A command that would count
   only with saved answers on is not suggested: turning those on stays in
   Settings > Access.
2. **AGENTS.md** lines from what the person kept telling agents: their
   words with "Ask for changes" and "Deny and explain", and the tasks they
   discarded. The UI gives these to a **research** session (read-only, no
   web search, hidden from the task list, as the git panel's agent actions
   do), which may read the project and answers with at most five short
   rules as one fenced `json` block. Add writes the line under "## Rules"
   in `AGENTS.md`, as "Remember this" does (`rememberRule`), after showing
   it. A line `AGENTS.md` already has is not shown.

While the agent works the page says "Looking back…" with Stop. Skip hides
a suggestion until the next look back. An answer that is not usable says
so with Try again.

## Core

New domain `stats` (`protocol/stats.rs`, `ui/src/lib/protocol/stats.ts`):

- `stats.week { project, days, offset_min }` answers `stats.week`: the
  range's `commits`, `files`, `added`, `removed`, `kept`, `discarded`,
  `most_changed` (`[{ path, commits }]`, at most 5), and over the last 84
  days `days` (`[{ day, count }]`, `day` counted from 1970-01-01 in the
  person's time, `offset_min` east of UTC) and `streak`. `days` is 7 or 30.
  Git numbers come from `GitService::activity` (the project's main
  checkout, merges left out); task numbers from the activity log's review
  decisions, the last decision of each review counting (Keep, Ovra's keep,
  Keep some, Replace: kept; Discard: discarded; an undo: neither).
- `stats.look_back { project }` answers `stats.look_back`: `allow`
  (`[{ command, times, rule }]`, at most 3, most allowed first) and `notes`
  (`[{ kind, text }]`, at most 40, newest first; `kind` is `changes`,
  `denied` or `discarded`), from the last 14 days of the activity log.
- `stats.allow { project, command }` adds the rule `stats.look_back`
  offers for `command` and answers `ok`; `bad_request` when it offers none
  now (fewer than three allows, a rule decides it, or it needs saved
  answers).
