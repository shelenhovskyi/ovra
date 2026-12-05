# Paper style persona round: summary (2026-12-05)

Four personas walked the whole app in the new Paper style (light and dark,
1440x900 to 740x700, the phone app at 390x844 and 360x740) with the fake
agent, and a script measured the contrast of every visible text, icon and
control edge on 12 screens in both schemes. 35 findings, no blocker.

| Persona                       | Report            | Could finish |
| ----------------------------- | ----------------- | ------------ |
| Colour vision (Taras)         | color-vision.md   | yes          |
| Low vision (Halyna)           | low-vision.md     | yes          |
| Designer (Olena)              | designer.md       | yes          |
| Newcomer on the phone (Nadia) | phone-newcomer.md | yes          |

The contrast script found every text at 4.5:1 or more and every icon at 3:1
or more in both schemes. What fails is what tells a control or a choice
apart: field and button edges (1.02 to 1.3:1) and the chosen tab, segment,
Settings page and Decides level (1.03 to 1.27:1).

## Fixed in this round

- DSP-1: the root font is the person's own size again (`html { font-size: 100% }`);
  the rem tokens were measured against 15 px, so all text was 6% small.
- LVP-1, CVP-3, CVP-4 (in part), DSP-2: a chosen segment, side tab, Decides
  level and Settings page get a 1 px `--ctl-edge` ring (3:1 on every surface,
  tested in `theme.test.ts`); Model/Effort/Context use the kit's pressed look.
- LVP-3: `prefers-contrast: more` strengthens island rings, card and popover
  rings, `--sel`, and draws an edge on every field and button.
- CVP-1: the project diff has a solid bar for added and a dashed bar for
  removed lines, and the sign in its own column.
- CVP-2: a failed task reads "Failed" in Needs you, not "Stopped".
- LVP-6: Activity times use `--text-2`.
- DSP-3, DSP-4: old pill radii, the old cyan terminal fallback, black shadows
  and 10 px fields in the Access panes follow the Paper tokens; context menus
  use the popover surface.
- PHP-1, PHP-2, PHP-4, PHP-5, LVP-4, DSP-10: on the phone the state line shows
  the command in mono and the project once, every target is 44 px or more,
  buttons have edges, the reply box lifts off the list, text follows the
  system size, own messages are tinted.
- PHP-6: a narrow toast keeps the task name on one line and wraps what it needs.
- The e2e contrast check in `reading-width.spec.ts` passes on main (fixed by cfec2e2).

## Waiting for the owner

/mnt/project-files/ovra/ux-paper-2026-12-05/variants.html

## Left open

DSP-5 to DSP-9, LVP-5, LVP-7 to LVP-10, CVP-6, PHP-3, PHP-7 to PHP-9 (see the
variant page for the ones that need a choice); still open from earlier rounds:
CV-6, CV-7, LV-4, LV-5, LV-8.
