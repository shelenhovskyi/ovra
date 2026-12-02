# Owner decisions from the concept C UX round (2026-12-02)

What the fixes could not settle alone: each needs the owner's choice. Every
option is reversible; the recommended one is marked. If no answer comes in
30 minutes, the recommended option is taken (project rule).

1. **Deciding a split task** (ADHD-4, NEW-4, NEW-5, DEV-12). Today three
   parts take about eleven clicks, each part decided in its own page.
   - A (recommended): one decision bar on the parent, "Keep all" and
     "Discard all"; parts open only to look, with "decide this part only"
     tucked in a menu.
   - B: keep part by part, but after each decision a "Next part" button
     takes the person to the next waiting part.
   - C: leave as is.
2. **The side's width when Changes opens** (DEV-3, A11Y-4, KEY-17). At Side
   width a diff gets about 250 px at 1440 and 120 px at 1100.
   - A (recommended): Changes opens at Half; below 1100 px the side always
     lies over the centre.
   - B: keep Side as the default, only hide the side below 1100 px.
3. **Allow before the whole command was seen** (SEC-8). A cut request now
   fades and says "Show all of it: more follows".
   - A (recommended): leave Allow pressable; the hint is enough and holding
     Allow back slows every long request.
   - B: Allow stays disabled until the command was shown whole or scrolled
     to its end.
4. **When Keep unlocks on big changes** (DEV-11). Today Keep is the primary
   button as soon as the summary is on screen, even at "0 of 37 read".
   - A (recommended): for changes over 10 files, count "shown" only once a
     diff was on screen, and put the read count in the button ("Keep, 3 of
     37 read").
   - B: leave as is.
5. **The side's three rows of controls** (NEW-11, DEV-15): tabs, "Task's
   copy / Your project" and "Side / Half / Full".
   - A (recommended): tabs only; width and scope move to a "…" menu and
     their keys.
   - B: leave as is.
6. **Undo for Discard of a copy** (ADHD-9). Discard of a task's copy asks
   "Discard for good" because nothing can bring it back.
   - A (recommended): keep a discarded copy's branch for 24 hours, so
     Discard acts at once with Undo, like Keep (crates/worktree change; the
     owner's rule "Undo, not confirm").
   - B: leave the question.
7. **List density with many tasks** (DEV-5, DEV-6). With 12 split tasks
   five fit at 1440x900.
   - A (recommended): a task whose parts all say the same shows one line
     ("3 parts ready"); parts unfold only when they differ or wait.
   - B: leave as is.
8. **"One agent" stickiness**. "Work in my folder" and "Read only" now last
   one task (safety). "One agent in a copy" still stays on.
   - A (recommended): leave "One agent" sticky; it still works in a copy,
     so it changes no safety.
   - B: every option lasts one task.
