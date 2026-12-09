# Round 13 summary (2026-12-09)

Five personas walked the features landed 2026-12-08 on dev 919fa5d with the fake
agent: newcomer (NEW), ADHD (ADHD), designer (DES), keyboard power user (KEY) and
a phone-only person (PHN). 50 findings, 15 major, no blocker. Brief and walk:
/mnt/project-files/ovra/ux-round-13/.

## Fixed

- Look did nothing on a task with parts (ADHD-1, NEW-2): fixed on dev by a0845dc
  (another thread, same cause: a check several parts ran).
- Settings > Computer number fields (DES-1): fixed on dev by cdf655c.
- A Coordinator edit started a task titled `<ovra-note>` (DES-2, KEY-10, PHN-8):
  e3068ba runs the new words; a task's first title also skips Ovra's notes now.
- Focus fell to the page after Edit (Save or Cancel) and after an answer or Skip
  in Needs you (KEY-3).
- Phone: Skip on question cards (PHN-2) and the part that asks named (PHN-3, the
  naming half; the duplicate card and count are still open).

## For the owner (variants page)

/mnt/project-files/ovra/ux-round-13/variants.html, recommended A everywhere:

1. Agents under tasks crowd the list (NEW-3, ADHD-2, DES-8).
2. The message capsule adds 3 to 4 Tab stops per message (KEY-2).
3. "While you were away" only from the Coordinator page, repeats lines, no reason
   (ADHD-3, ADHD-4, NEW-5, PHN-4).
4. Phone task that asks opens at the end, not at its questions (PHN-1).
5. Skip has no Undo and looks like a chosen answer; first Tab stop (ADHD-7,
   NEW-10, KEY-5).
6. Project videos do not play in Quick Look (DES-4).
7. "Open agents beside / in the middle" is a global choice in one task's menu
   (NEW-6).
8. A folded task's chevron points left (DES-3).

## Left for feature threads

KEY-1 (focus after opening an agent beside), KEY-4 (Left on an agent row,
aria-expanded), KEY-6 (React picker arrows), KEY-7 (Computer level arrows,
palette lands on Search), KEY-8 (Servers Run in), KEY-9 (Quick Look focus and
Space on video), NEW-4 / PHN-3 (question counts disagree, duplicate phone card,
the report's question has no Skip), NEW-7 / DES-6 (edit field spacing), NEW-8
(plan page "No tasks here yet"), NEW-9 (rail dot tooltip), ADHD-5 (counts after a
break), ADHD-6 (ready said twice), ADHD-8 ("Keep a plan" button), ADHD-9 (rows
reorder), ADHD-10 (guide), DES-5, DES-7, DES-9, DES-10, PHN-5, PHN-6, PHN-7,
PHN-9, PHN-10.
