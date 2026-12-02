# Summary: concept C, the new window (2026-12-02)

Build: `main` d94586a plus the fixes below, headless, Chromium, fake agent,
1280x800, 1440x900 and 1100x700, light and dark. Scope: the new window
(`ListShell`: list, Coordinator page and box, task centre and dock, side,
decision bar, access chip and menu, first run, Settings).

Six personas, one report each: [newcomer](newcomer.md) (NEW),
[ADHD user](adhd-user.md) (ADHD, a new persona: `agents/personas/adhd-user.md`),
[senior developer](senior-dev.md) (DEV, the agent-orchestrator persona),
[security reviewer](security.md) (SEC), [keyboard only](keyboard.md) (KEY),
[accessibility](accessibility.md) (A11Y).

89 findings: 8 blocker, 37 major, 36 minor, 8 polish. After deduplication
about 55 distinct problems. Every persona could start a task; every persona
lost the thread somewhere between "the task is ready" and "I kept it",
mostly because parts shared with the board still opened the board's sheet,
which the new window never draws.

Screenshots of the worst problems:
`/mnt/project-files/ovra/redesign-2026-12/ux-c/` (project files, not in the
repository), one folder per persona, plus `after-fixes/`.

## Fixed in this round (on `main`)

Some rows landed from the parallel parity walk while this round ran
(85eb2f6: the new window opens what shared areas send to a sheet, Earlier
tasks; 573f95e: toasts over the list; 8853387: the start screen; 247052d:
one way to say how long); they are marked "parity walk".

| Finding(s)                                        | Fix                                                                                                      |
| ------------------------------------------------- | -------------------------------------------------------------------------------------------------------- |
| First run (starter)                               | Parity walk: the start screen takes the whole width, not a second grid column                            |
| NEW-1, DEV-2, ADHD-3, KEY-2 (blocker)             | Parity walk: "Review <part>", Show changes, Mod+J, the Needs you list and a toast's Review open the task |
| NEW-2, A11Y-7, KEY-9                              | Parity walk: Earlier tasks opens in the centre                                                           |
| ADHD-1, DEV-1 (blocker)                           | Text typed while the previous task starts is kept as the next task, not cut                              |
| ADHD-2 (blocker)                                  | Each task keeps its own unsent reply; a draft is never sent to another task                              |
| SEC-1 (blocker), SEC-2                            | The access menu opens upward from the dock and scrolls inside; the risk box takes the focus, not its yes |
| SEC-3                                             | After Always allow the dock says the rule was saved, not "Allowed once"                                  |
| NEW-3, ADHD-9 (part)                              | Discarding a copy no longer promises an Undo that does not exist                                         |
| NEW-6, ADHD-7, A11Y-3 (part), DEV-14              | One Needs you count (the top bar's); a part's row in its list reads "Task · part"                        |
| NEW-7, ADHD-6, A11Y-6, SEC-4, DEV-9, KEY-7 (part) | Parity walk: toasts lie over the list, never over the task's header, request box or Keep                 |
| NEW-9, DEV-13                                     | Parity walk: one way to say how long ("under 1 min", not "1 min" a second after the start)               |
| KEY-1, A11Y-11, ADHD-13                           | An opened project puts the focus in the Coordinator box                                                  |
| KEY-3                                             | Mod+Shift+K in a text field no longer keeps the task's changes                                           |
| A11Y-1, KEY-11 (part)                             | Discard's question is read out and takes the focus; Cancel gives it back to Discard                      |
| A11Y-2                                            | Undo says what happened and leaves the focus on the decision bar                                         |

## Still open, ranked

Ranked by how much each costs a person, then by how many personas hit it.

### Must fix before the new window becomes the default (X1)

1. **Options stay on for the next task, folder tasks look like copies**
   (SEC-5, SEC-6, SEC-7, DEV-7). "Work in my folder" stays on after a start
   under a page that says every task works in a copy; a folder task has no
   mark in its header or row, its side says "Task's copy: No changes", and
   requests never say where they run. Area: `ui/src/coordinator`,
   `ui/src/centre`, `ui/src/side`, `ui/src/approvals`. Suggested: the box
   goes back to the Coordinator after each start (or shows the chosen way as
   a chip that stays visible); a "Your folder" mark in the header and row;
   the side opens on Your project for folder tasks.
2. **Deciding a split task part by part** (ADHD-4, NEW-4, NEW-5, DEV-12).
   Eleven clicks for three parts; the parent is a wall of worker/subtask
   jargon; keeping a second part that touches the same file turns into
   "Bring in project changes" with no reason. Area: `ui/src/centre`,
   `ui/src/review`, core notice texts. Needs a UX decision: one decision
   bar for the whole task (Keep all), parts opened only to look.
3. **The decided task jumps while the person is in it, rows move while
   tasks start** (ADHD-5, ADHD-12). "Settle in place" is in the spec but the
   list re-sorts on Keep. Area: `ui/src/list` (`arrange` holds only while
   the pointer is in the list).
4. **The side at Side width is too narrow to read a diff** (DEV-3, A11Y-4,
   KEY-17). About 250 px at 1440, 120 px at 1100; the side is not hidden
   below 1100 as the spec's risk table says; at 200% zoom the conversation
   gets 0 px. Area: `ui/src/side`, `ui/src/shell`. Suggested: open Changes
   at Half by default; below 1100 the side always lies over the centre.
5. **Half and Full are a dialog that is not modal** (A11Y-5). Tab walks into
   rows under the overlay. Area: `ui/src/side`: make the rest inert while
   Half or Full lies over it.
6. **Focus lost after many actions; no key into the task** (KEY-4, KEY-5,
   KEY-12, A11Y-10). Show changes, Look, the Part of link, Esc that closes
   the side and Esc in Ask for changes drop the focus to the page; the dock
   is 12 to 14 Tabs from the list. Area: `ui/src/centre`, `ui/src/side`,
   `ui/src/list`. Suggested: Enter on a row focuses the task's dock; each
   closer returns focus to its opener.
7. **The request box: Tab order and long commands** (KEY-6, SEC-8, SEC-9).
   Tab reaches "Always allow" before Deny and Allow once (a script saved a
   rule by accident); a long command is cut in a 4-line box with no sign
   that more follows; the saved-answers opt-in cuts its own risk sentence.
   Area: `ui/src/approvals` (security-sensitive, reviewer needed).
8. **A half-typed message does not survive a reload** although the row says
   "Draft kept" (ADHD-8). Area: `ui/src/coordinator/thread.svelte.ts`
   (drafts in memory only).
9. **Stop says "Stopped", the toast says "is done", and the agent's last
   words vanish** (DEV-8). Area: `ui/src/centre`, `ui/src/notify`.
10. **The parent's header says "Activity" while its parts have changes**
    (DEV-4). Area: `ui/src/centre/corner.ts` (count the parts' files too).

### Should fix

11. Density: with 10+ tasks only 5 fit at 1440x900; parts unfolded under
    every Ready task; identical "docs Ready" rows with no test ids (DEV-5,
    DEV-6). Fold parts that do not wait; `data-session` on rows.
12. Announcement burst: one Enter gives 4 to 6 live-region messages; Started
    is read twice (A11Y-3). One announcer message per action.
13. Access words disagree: "Ask first" on the parent, "Edit files" on its
    parts; Full access drawn in the same grey as other levels; "No sandbox"
    warm on every task (NEW-8, SEC-11, ADHD-11).
14. The palette lacks the new window's places (tasks, Coordinator, side tabs)
    and shows editor commands that do nothing here; Tab inside it traps or
    closes it (KEY-8, KEY-10, DEV-10).
15. Keep unlocks once the summary is on screen, even at "0 of 37 read"
    (DEV-11); Keep before Show changes is silent (KEY-13).
16. Saved answers: Settings says they are off while one just ran; "What it
    did without asking" offers no way back and uses tool words (SEC-13,
    SEC-14).
17. The side opens with three rows of controls (tabs, Task's copy / Your
    project, Side / Half / Full) a newcomer does not need (NEW-11); its Files
    tab is a second review screen (DEV-15).
18. First run still says "Open the board without a task", and Enter there
    adds a line instead of starting (NEW-10).
19. Forced colours: the open row and the Coordinator row are not marked
    (A11Y-8); `<ol role="log">` fails axe (A11Y-9); Settings landmarks
    (A11Y-13); the top bar overlaps itself at 200% (A11Y-14).
20. Archive acts with no Undo line in the new window (ADHD-9).

### Polish

The "Part of" link's spaced quotes (NEW-12), repeated "Open" button names
(A11Y-15), list arrows at the edges and type-ahead (KEY-14), shortcuts not
shown beside controls (KEY-15), the project chip repeated in the Coordinator
header (SEC-12), a stray key starting a task without a pause (SEC-15), small
header and side slips (DEV-16).

## What worked

- The "While you were away / These wait for you" list on the Coordinator
  page; the draft shared between the Alt+N box and the dock.
- List arrows with roving tabindex and `aria-current`; the Esc order (quick
  box, Half, Side, closed); keys on a Cyrillic layout (`KeyboardEvent.code`).
- Contrast at least 4.5:1 everywhere measured, light and dark; focus rings
  visible, also in forced colours; reduced motion respected; every control
  at least 24x24 px; axe clean on the task, side and quick box screens.
- Keep with Undo; Settings returns the focus where it was.
