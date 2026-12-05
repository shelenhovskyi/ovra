# Accessibility persona round: summary (2026-12-05)

Seven personas with different needs walked the whole flow on main (e988bd8)
with the fake agent; the dyslexia persona also read a real Coordinator
(`--claude real`). 55 findings, 3 blockers (LV-1, LV-2, MOT-1).

| Persona                      | Report           | Could finish                                             |
| ---------------------------- | ---------------- | -------------------------------------------------------- |
| ADHD (Marta)                 | adhd.md          | yes                                                      |
| Colour vision (Taras)        | color-vision.md  | yes                                                      |
| Screen reader (Oleh)         | screen-reader.md | with workarounds                                         |
| Low vision (Halyna)          | low-vision.md    | not at 200% on the Coordinator page (fixed), not at 400% |
| Motor (Andrii)               | motor.md         | yes, 29 to 119 presses                                   |
| Dyslexia (Olena)             | dyslexia.md      | yes                                                      |
| Motion and flashing (Bohdan) | motion.md        | yes                                                      |

## Fixed in this round

- MOT-1, ADHD-1: the Discard question focuses Cancel (`review/DecisionBar.svelte`).
- CV-1, LV-3: pressed toggles keep an accent edge; in forced colours pressed
  and checked ones use Highlight (`kit/buttons.css`, `shell/theme.css`).
- LV-1: the short-window rule applies only with an approval in the dock
  (`centre/Centre.svelte`); e2e check at 640x400 in `a11y-list.spec.ts`.
- LV-4: under 520 px of height the steps take at most a third of the body.
- CV-4: the step count uses `--text-2`.
- MOT-9: an info toast stays while the pointer or the focus is on it.
- DYS-2 (wording part): the failed-turn note reads "The last turn failed (...). It goes on from where it stopped."
- MOV-1, MOV-2, MOV-5: scrolls from script, cursor blink, Settings switch
  knob and the clone bar follow reduced motion.

## Handed on

- To the Coordinator flow thread (its files): SR-1, SR-2, SR-3, SR-4, MOT-2,
  MOT-3, ADHD-2, ADHD-3, ADHD-4, DYS-1, DYS-3, LV-6.
- To the visual style thread: CV-3, CV-5, CV-6 (state colours by lightness).

## Waiting for the owner

Variant page: /mnt/project-files/ovra/ux-access-2026-12-05/variants.html:
narrow window drawer (LV-2), a Failed state (CV-2, DYS-2), one announcer
(SR-5), Discard with Undo (ADHD-1 A), rem type (LV-7), prose width and theme
fade (DYS-5, MOV-3).

## Left open (small, not done here)

MOT-5 (icon-only names vs tooltips), MOT-6 (hidden Reply tab stops), MOT-7,
MOT-8 (splitters without a non-drag way), SR-6 to SR-9, DYS-4, DYS-6 to
DYS-10, LV-5, LV-8, CV-7, MOV-4, ADHD-5, ADHD-6.
