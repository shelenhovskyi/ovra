# Persona round 12: summary (2026-12-07)

Four personas walked what changed on 2026-12-06/07 (side rail and parts list,
layout buttons and the full side, Quick look, `!` commands, Copy, unread
marks, the Coordinator setup page, Logs, Data and Monitor tabs, the plan
line) on main 27e13895 with the fake agent, at 1440x900, 1280x800 and
1024x700. 39 findings: 1 blocker, 13 major, 20 minor, 5 polish.

| Persona                    | Report      | Could finish                          |
| -------------------------- | ----------- | ------------------------------------- |
| Newcomer (Nadia)           | newcomer.md | yes, with guessing on the rail        |
| ADHD (Marta)               | adhd.md     | no, until the list came back (ADHD-1) |
| Keyboard power user (Oleh) | keyboard.md | yes, with 11 to 17 Tabs to the side   |
| SRE (Dmytro)               | sre.md      | yes                                   |

What worked: nothing animated while two big tasks ran, rows held their
place, drafts survived the full side and task switches, the plan's metro line
reads well, the Coordinator's New line after a break was in view on arrival,
the Data tab is absent without a database.

## Fixed in this round

- ADHD-1, KEY-1 (blocker): hiding the list with the side closed left the
  conversation 0 px wide; the centre now keeps the list's room
  (`ListShell.svelte`, e2e in `layout.spec.ts`).
- ADHD-3: the plan note at the top of every task reads "Part of the plan:
  <stop>" instead of the lead's `<untrusted>` wrapper (`agents/steps.ts`).
- KEY-2: arrows along the side rail move focus only; Enter or Space opens a
  tab, so Terminal no longer takes the keys mid-walk (`side/Side.svelte`,
  e2e in `a11y-list.spec.ts`).
- ADHD-4 (and ADHD-3 of 2026-12-05 for task rows): the person's own answer
  that the board delivers to a lead, and a turn that says nothing, are not
  unread replies (`agents/unread.svelte.ts`).
- ADHD-2: the plan page counts waiting tasks as Needs you does ("2 tasks
  wait for you"), on a quiet line with the warm dot instead of a solid
  orange bar at 3.9:1.
- SRE-2 (word only): "Continue in Terminal" is "Run again in Terminal"; what
  it does for a stopped run waits for the owner (variants page, item 6).
- NEW-9: the `!` hint is one short line ("Runs in the project's folder."),
  "Up for earlier commands" in its tooltip.
- SRE-7: Monitor says "No task runs and no task copies are on disk."

## Waits for the owner (variants page)

`/mnt/project-files/ovra/ux-round-12/variants.html`: side rail words
(NEW-2), side tabs by key (KEY-3), the word for an in-folder task that
changed files (NEW-1), the two "agents at once" controls (NEW-3), project
lines in a task's Logs (SRE-1), Run again in Terminal for a stopped run
(SRE-2), the person's own changes in the Data tab (SRE-9).

No answer in 30 minutes: the recommended A taken for all seven (2026-12-07).
Built here: 1A words under the rail's icons, Commands with its own icon, the
project's group at the rail's foot; 2A every side tab in the palette ("Logs
in the side"; no digit keys, Mod+Alt+1/2 are the editor's in headless mode);
6A a stopped or timed-out run is only typed into Terminal ("Put in
Terminal"). Handed to other threads: 3A with the NEW-1 bug, 4A, 5A, 7A.

## Left for feature threads (small, clear)

- NEW-1 bug part: starting a second in-folder task marks the first one
  Stopped though the person did not stop it (core).
- KEY-4: focus drops to `<body>` on Set up, Save, Plan and memory, All
  parts, a part row, Mod+Shift+C.
- SRE-3: run block Copy without exit status or fence; Copy as Markdown
  leaves out `!` runs; no copy in Commands.
- NEW-5: "Parts in the cloud" turns on without a GitHub `origin` (spec says
  it stays off), its sentence only after the click.
- NEW-4: setup page words; NEW-6, NEW-7, NEW-10; ADHD-5 to ADHD-9; KEY-5 to
  KEY-10; SRE-4 to SRE-6, SRE-8, SRE-10.
- NEW-8 not changed: Space closes Quick look as on macOS, and focus starts in
  the text, so Space cannot both scroll and close; "Open beside" wording
  waits with the rest of NEW-8.

## Still open from earlier rounds

ADHD-8 (2026-12-04, Keep only after Show changes per part), NEW-6
(2026-12-04, plumbing text in a split task's step row), SRE-3, SRE-7, SRE-9
(2026-12-02), MOT-6 (2026-12-05).
