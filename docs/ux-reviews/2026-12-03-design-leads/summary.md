# Summary: the main flows through the eyes of design leads (2026-12-03)

Build: `main` 2f4e442, headless, Chromium, fake agent, fake servers, fake
browser and a fake Mac with one iPhone simulator. One scripted walk of 51
screens at 1440x900 (one at 1024x720), each in dark and light: first run,
the Coordinator (empty, with tasks, a question), Needs you, approvals in a
folder task and in a split task's part, Show changes, Keep, Undo, the list,
every side tab (Changes, Files, Terminal, Preview, Simulator, Activity),
Earlier tasks, the palette, menus, Activity log, Skills and tools, This week,
Servers and every Settings pane. Keep changes was set to "Each task" so the
review flow could be seen; the default keeps by itself.

Three reviewers, two personas each, each with that company's known
principles (72 findings, 12 per persona):

| Prefix | Persona                                                    | Report                               |
| ------ | ---------------------------------------------------------- | ------------------------------------ |
| APL    | Apple HIG: clarity, deference, depth                       | [apple-google.md](apple-google.md)   |
| GOO    | Google Material 3: states, colour roles, elevation         | [apple-google.md](apple-google.md)   |
| ABB    | Airbnb: warmth, trust, plain words at decision moments     | [airbnb-stripe.md](airbnb-stripe.md) |
| STR    | Stripe: exact copy, data, settings structure, risk wording | [airbnb-stripe.md](airbnb-stripe.md) |
| LIN    | Linear: density, keyboard first, quiet chrome              | [linear-figma.md](linear-figma.md)   |
| FIG    | Figma: one system, the same thing looks the same           | [linear-figma.md](linear-figma.md)   |

## What most of them said

1. Amber means four things: waiting for you, Ready (good news), "In your
   folder" and log rows (APL-1, GOO-1, ABB-8, LIN-2, LIN-9, STR-10).
2. The split task's note line contradicts its button and reads as Ovra's
   notes to an agent: "You can keep one version" over "Keep all 3", "ended
   its turn" for several parts, the auto-keep sentence written for the
   Coordinator (APL-7, ABB-2, STR-3, LIN-5).
3. Counts disagree: the banner's "1 approval waits" beside "Needs you · 6"
   (GOO-2, STR-1, LIN-6).
4. One thing, several components: four diff renderers (FIG-1, GOO-6,
   STR-7), three on/off controls and switches on both sides (FIG-2, APL-10,
   STR-11), several empty states (GOO-11, FIG-7), selection styles (GOO-4,
   FIG-4), "No sandbox" in five looks (GOO-7, STR-4).
5. Repetition: "Wants approval" two to four times on one screen, "waiting
   under 1 min" against the glossary's hour rule, "Coordinator" four times
   on its page (APL-2, APL-8, ABB-7, LIN-11).
6. Keyboard and palette: the palette is not yet the hub (no tasks, no
   verbs of the open task), and only Keep has a key (LIN-3, LIN-4).

## Fixed in this round

| Finding                     | Change                                                                                                                                |
| --------------------------- | ------------------------------------------------------------------------------------------------------------------------------------- |
| GOO-1, ABB-8, LIN-2 (part)  | Ready and Ready for review take the accent (their glyph's colour) in the list and the task header, not the amber.                     |
| APL-2 (part)                | The task header shows no wait under an hour ("Wants approval", not "Wants approval · waiting under 1 min").                           |
| APL-7, STR-3 (part), LIN-5  | Note line: "3 parts changed NOTES.md" (Keep all stops at a real conflict), "Parts tests and lint asked for review", "Ovra kept docs". |
| GOO-2, STR-1, LIN-6 (part)  | The banner over a modal has no number: "An approval waits · Show"; the title bar keeps the only count.                                |
| FIG-3, ABB-10               | "Or answer in your words" is the kit's field, as in a task's own answer.                                                              |
| FIG-2, APL-10, STR-2 (part) | Settings switches sit at the end of the row wherever a pane puts them in the label (Access had them on the left).                     |
| ABB-1                       | In a narrow window the decision bar keeps Show changes beside Keep; Keep is never the only way on.                                    |
| GOO-8 (part)                | Activity log: the agent and time columns use text-2 (over 4.5:1), not text-3.                                                         |
| APL-3                       | A Markdown file's h1 and h2 use the title2 and title3 roles, so a document never outranks its page.                                   |
| GOO-12, FIG-11 (part)       | The note line's folding uses the drawn chevron, not "▸" and "▾".                                                                      |

## For the owner (variants page)

Flow choices, with a recommendation each:
`/mnt/project-files/ovra/design-leads/variants.html`.

## Left for later (no choice needed, more than a small fix)

- One diff component in two densities for requests, the side summary,
  after Keep and the git panel (FIG-1, GOO-6, STR-7).
- One empty-state component and one loading state (GOO-11, FIG-7), a
  starting simulator shows a progress line, not a blank frame.
- One "No sandbox" notice component at one severity (GOO-7, STR-4).
- One selected-row treatment across the Coordinator row, task rows and
  other lists (GOO-4, FIG-4); one disclosure everywhere (GOO-12, FIG-11).
- Activity log as fixed columns with a time on every row, repeated
  "started without a sandbox" said once per task (STR-5, LIN-8).
- Row context menu with the open task's verbs by state, not Stop on a
  ready task (LIN-7); split-task note line built from current state, not
  history, so "You kept docs" does not stay after Undo (STR-3).
- Pages that are not the task view on the task column's grid (APL-5);
  side-toggle badge drawn inside its circle (GOO-9); This week without
  Streak (ABB-12).
