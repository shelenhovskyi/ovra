# Round 11 (2026-11-29): the new design, from a project to Keep

Build: f20c108 plus the disabled-button fix, headless, Chromium. Personas:
newcomer, agent orchestrator, accessibility user. Scope: the new design of
2026-11-29 (Tasks | Code switch, grouped task list, the task in the centre,
the compact approval card, the summary and Keep/Discard bar inside the task,
Settings with three groups and Safety levels, start screen and New project).
Journey: add a project, describe a task, start it, answer an approval, see it
finish, review what changed, Keep (and Discard).

47 findings: 14 major, 24 minor, 9 polish. All three personas finished the
journey. The compact approval card and the in-task Keep/Discard bar work
well: the first card shows about 150 ms after Start, six approvals clear from
the keyboard in about 7 s, and most text keeps 4.5:1 in both themes.

The owner's question about extra space on the right of the buttons (NEW-4,
A11Y-9) was the hidden Y and N caps inside Deny and Allow; it was fixed on
main in 5d04beb while this round ran. The disabled "Send later" floated in
its padding for a second reason: a disabled capsule had the same colour as
the card. Fixed here.

## Fixed in this round

- Disabled buttons show a grey capsule on cards and the composer
  (`ui/src/kit/buttons.css`; A11Y-8 asked for more contrast, the capsule is
  now the field grey, --s3).
- Safety levels save on Space, Enter or a click, not as the arrows pass over
  them; the risk warning is a status (A11Y-2).
- Safety's Trust row says "None" when the project brings no Claude settings
  (NEW-12).
- The pressed Tasks or Code view has a bold label and a forced-colours
  outline (A11Y-7).
- "‹ Tasks" is named "All tasks" and puts focus back on the task's row
  (A11Y-6, back-button part).
- A solo task in its own copy is no longer indented like a worker (ORCH-1,
  NEW-16 part).
- Two reviews changing the same file no longer break the Changes column with
  duplicate keys (ORCH-2, the errors; the "Changes 1" count vs "3 changes
  wait" is open).

## Open, for new threads (ranked)

1. **Default mode has nothing to review** (NEW-1, major, ui/src/agents). "In
   this folder", the default, ends at "Done" with no summary, diff, Keep or
   undo; the promised "you approve the result" only exists in Separate copy.
   Options: a summary card with "Undo these changes" (checkpoint) after a
   direct task, or Separate copy by default. Needs the owner: it changes the
   main flow.
2. **Safety levels do not do what they say** (NEW-2, ORCH-5, major,
   ui/src/settings + crates/core `policy/quiet.rs`). Quiet mode only applies
   under bubblewrap, so on a Mac (Seatbelt) or without a sandbox the two
   upper levels change nothing and the pane does not say so; "Ask before
   commands · Edits a separate copy without asking" also does not make new
   tasks use a separate copy. Say "needs the sandbox" and disable, and either
   let the level choose the default mode or reword it.
3. **After Keep or Discard nothing says what happened** (NEW-3, ORCH-3,
   A11Y-1, major; owned by the "buttons after review" thread). The bar
   vanishes, the header still says "Done", focus falls to the body, and the
   "… is done · Review" toast stays.
4. **Keep hidden at 200% zoom** (A11Y-3, major, ui/src/agents task view):
   the sticky header and transcript cover the focused Keep and its diff.
5. **New approval not announced while its card is on screen** (A11Y-4,
   major, ui/src/notify `cardInSight`): a screen reader hears only "Needs
   you". Plus A11Y-5: an assertive "needs approval" flashes after each answer.
6. **New-task box with a waiting request jumps the list 268 px** (ORCH-4,
   major, ui/src/agents).
7. **A failed task sits under "Done"** (ORCH-6, major, ui/src/agents
   `rows.ts`); also ORCH-8, a split task with working workers shows the done
   glyph.
8. **Opening a project leaves focus on the body** (A11Y-6, rest): focus
   "Describe a task" and announce "Opened <name>" (ui/src/shell, start
   screen).
9. **Keys and focus around the card**: NEW-5 (Y typed into the reply box
   when focus is there), ORCH-13 ("Deny and explain…" does not send on
   Enter, Allow stays live beside it).
10. **Settings has no button in Tasks** (NEW-13, ORCH-12, ui/src/shell): put
    the gear in the title bar on both screens; the panel is titled "Agents"
    under a "Tasks" switch (also A11Y-10's headings).
11. **Counter and list disagree** (NEW-9 "2 of 3" counts finished copies;
    ORCH-7, A11Y-11 "N needs you" counts reviews; owned by the duplicate
    signals thread for the counters).
12. **Split tasks never get the in-task Keep/Discard** (ORCH-9), and direct
    edits never show in the Changes pane (ORCH-10).
13. Smaller: NEW-10 a finished direct task holds the folder; NEW-11 the setup
    badge does not name its problem; NEW-14 "In the agent's folder" and an
    "agent" eyebrow on a solo copy's card; NEW-15 summary repeated in the
    reply; NEW-17, ORCH-15 "+2" vs "+1 −0" for one line; NEW-18 `~` not
    expanded in typed paths; ORCH-11 names for automation; A11Y-12 the done
    toast covers Send; A11Y-13 first-run focus.

## For the parallel threads

- Duplicate signals: NEW-6, NEW-7, NEW-15, ORCH-7, ORCH-14, A11Y-11, A11Y-5.
- Buttons after review: NEW-3, NEW-8, ORCH-3, A11Y-1, A11Y-12.
- First run without Claude: A11Y-13 ("Check again" drops focus).
- Code screen: ORCH-16 (empty space and repeats).

Reports: `newcomer.md`, `agent-orchestrator.md`, `accessibility-user.md` in
this folder.
