# Summary: flows through the eyes of very different people (2026-12-02)

Build: `main` 319269d to 3e00d4e (fixes landed while the round ran),
headless, Chromium, scripted fake agent and two recorded real-Claude
sessions, fixture `small` (and `monorepo` for SB). Sizes from 640x400 at 200%
to 1440x900, light, dark and increased contrast.

Twelve new personas, one report each (persona files in `agents/personas/`):

| ID  | Person                                    | Report                                   |
| --- | ----------------------------------------- | ---------------------------------------- |
| DES | Olena, product designer                   | [designer.md](designer.md)               |
| PM  | Ihor, product manager who does not code   | [product-manager.md](product-manager.md) |
| JUN | Sofia, junior developer, first month      | [junior-dev.md](junior-dev.md)           |
| SRE | Dmytro, ops / SRE                         | [sre.md](sre.md)                         |
| SB  | Andrii, senior backend developer          | [senior-backend.md](senior-backend.md)   |
| LAP | Taras, freelancer on a 13-inch laptop     | [small-laptop.md](small-laptop.md)       |
| DS  | Kateryna, data scientist                  | [data-scientist.md](data-scientist.md)   |
| TCH | Iryna, programming teacher on a projector | [teacher.md](teacher.md)                 |
| LAW | Mykola, lawyer and compliance officer     | [lawyer.md](lawyer.md)                   |
| SR  | Oleh, blind screen reader user            | [screen-reader.md](screen-reader.md)     |
| LV  | Halyna, low vision, 200% zoom             | [low-vision.md](low-vision.md)           |
| ESL | Bohdan, B1 English, Ukrainian layout      | [non-native.md](non-native.md)           |

134 findings: 52 major, 65 minor, 17 polish, no blocker. After merging the
same problem seen by several people, about 70 distinct problems. Every
persona could finish give task, answer, review, Keep. What costs them most is
what happens after the first Keep: split tasks, where the change went, and
the screen when it is small or zoomed. Screenshots:
`/mnt/project-files/ovra/ux-people/<persona>/` (project files).

## Fixed in this round (on `main`)

| Findings                                        | Fix                                                                                                  |
| ----------------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| DES-2, JUN-2, PM-6, SRE-1, TCH-8                | A split task's header no longer says "In your folder" (also fixed in parallel by another thread)     |
| DES-2, PM-5, TCH-2, ESL-6 (part), SRE-10 (part) | Steps and notes of a split task say "part", not worker or subtask; "the Coordinator"                 |
| JUN-9, DES-3 (part), ESL-3 (part)               | A task with changes toasts "is ready for review", not "is done"                                      |
| LAP-3, TCH-5 (part)                             | A request's toast goes once its task opens and the card is in sight                                  |
| SRE-5                                           | Commands and paths in an opened step are in mono                                                     |
| DES-12, TCH-3, LAW-6                            | A step that waits for its answer is "not done yet", never "Edited", and adds no lines                |
| LAP-1                                           | In a narrow window the changes keep Keep, Ask for changes and Discard under them                     |
| JUN-8, PM-10, SB-8, DS-8, ESL-11                | The list's heading says "Nothing needs you" as soon as its settled rows stop waiting                 |
| SB-3                                            | Comment on a diff line from the keyboard; the focus goes back to the line                            |
| DS-1                                            | A long output keeps its end (the error); the Terminal row shows the last line                        |
| DS-3                                            | Tables, plots and PDFs under `out/` or `build/` are not folded away as generated files               |
| LAW-2 (words), SRE-10 (part), LAW-8 (part)      | The activity log says "Access: Edit files" and "by the task's access level", not Safety / quiet mode |
| SR-2                                            | The saved-answers button of Always allow is described by its risk sentence                           |
| SR-1, SB-5                                      | Next (Alt+J) on a part's review lands on its decision, not on the parent's row                       |

## Still open, ranked

Ranked by cost to people, then by how many personas hit it. "Flow" items need
the owner's pick (see the variants page in project files,
`/mnt/project-files/ovra/ux-people/variants.html`); "small" items can be
fixed without a decision.

### Flow changes (owner picks)

1. **Split task: deciding part by part** (JUN-3, PM-3, PM-4, SR-9, SB-1,
   DES-5, concept-c #2). After one part is kept, the next part's main button
   becomes "Bring in project changes" and Keep becomes "Keep anyway", with no
   reason a non-developer can follow. Three parts cost about ten actions.
2. **Where is my change, and Undo that vanishes** (PM-1, PM-2, JUN-4,
   JUN-10, TCH-10). Undo of a Keep goes silently when any other task is
   decided (`end_other_keeps`); nothing says the change is now uncommitted on
   branch `main`; a branch `ovra/t1/agent` stays behind.
3. **Small and zoomed windows: the diff gets one to three lines** (LV-1,
   LV-6, LAP-4, LAP-5, LAP-6, SB-2, concept-c #4). The list never folds, the
   side keeps tabs plus a three-row decision bar, the wide view is mouse-only
   and opens on the summary.
4. **Toasts and announcements repeat what the screen says** (LAP-2, LV-2,
   DES-4, SB-9, TCH-5, SR-4, SR-10, ESL-4, concept-c #12). Up to four tall
   cards over the list; three to six live messages per action.
5. **Seeing the result before Keep** (DES-1, DS-2, DS-6). Preview leads to a
   dev-server form; a plot in a copy shows as "Binary files differ"; file
   names in the conversation do not open.
6. **A finished folder task still holds the folder** (TCH-1). Start stays
   disabled ("One task at a time works there") until the old task is archived.
7. **Access words** (ESL-1, ESL-2, LAW-4, LAW-5, LAW-9, TCH-6, PM-7). Levels
   and run modes share words ("Work alone" vs "Works alone in its own copy");
   the no-sandbox and saved-answers sentences are too hard at the moment of
   decision; Work alone's line contradicts its confirmation. Security wording:
   the reviewer agent must check any change.
8. **A record a lawyer can rely on** (LAW-1, LAW-3, LAW-7, SRE-3, SRE-4,
   SRE-6, SRE-7). Nothing says what data leaves the computer; the log drops a
   denial's reason, Ask for changes and the level in force; network access is
   not shown where a request is decided.
9. **Window zoom** (TCH-4, LV-5). Ctrl+= zooms file text only; fonts are px.

### Small fixes (no decision needed)

- JUN-1 (core): a folder task claims files another task's Keep wrote as its
  own change (`crates/core/src/orchestration`, direct mode baseline). Real
  bug, not the fake agent.
- SRE-2: the Terminal tab says "Running…" for a command that waits for
  approval; Stop then marks it "Denied".
- LV-3, LV-4: at 200% a request's answers and the first two "How it runs"
  choices are below the fold or clipped (`ui/src/approvals`: reviewer).
- SR-3: the request box's name does not say which file or command; the diff
  in it relies on "-" and "+".
- JUN-5, JUN-6, PM-8: "Explain in plain words" hides in "..." and leaves a
  Stopped task in the list.
- JUN-7, ESL-5: the reason typed in "Deny and explain" is never shown.
- DS-4, DS-5: a long command shows no output while it runs; two clocks
  disagree; a command stopped after minutes reads "Not run".
- SB-6: Start is silently disabled while the previous task starts.
- SB-7, PM-12: Settings > Keyboard and the palette list editor commands the
  window does not have (concept-c #14).
- LV-7, LAP-11: a reload lands on the Coordinator, not on the open task.
- SR-5 to SR-8, SR-11, SR-12, LV-8 to LV-11: list structure, headings, focus
  after Undo, names that repeat.
- DES-6 to DES-11, LAP-7 to LAP-12, TCH-9, TCH-11, ESL-7 to ESL-10, LAW-10,
  LAW-11, SB-10 to SB-12: wording, spacing and polish in the reports.

## What worked

- Contrast at least 4.5:1 for text and 3:1 for icons everywhere measured, in
  light, dark and increased contrast; focus rings visible.
- Every shortcut works on a Ukrainian layout; Ukrainian task titles show
  correctly everywhere.
- Long commands are shown whole with "Show all of it"; Stop is instant and
  keeps the agent's last words; the Activity tab says who allowed each step.
- Keep with Undo really restores the folder (`git status` matched).
- "Keep adds these changes to your project. Nothing is uploaded." is clear to
  a person who does not code.
