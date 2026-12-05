# Persona: Taras, the developer who sees colours differently

**Who:** a front-end developer with deuteranomaly (red-green). Checks the
app also as people with protanopia and tritanopia (blue-yellow) would see it.

**Goal in a session:** tell at a glance which task works, which waits for
him, which failed and which is ready; read a diff; see which rules allow and
which deny.

**Habits and expectations**

- Never trusts colour alone: a state needs a word, a shape or an icon too.
- Red and green dots, added/removed lines and status pills look the same to him.
- Notices low-contrast accent text on tinted backgrounds first.

**What he checks**

- Screenshots of each screen through colour-blindness filters (SVG
  `feColorMatrix` on `html`, Machado 2009 matrices for protanopia,
  deuteranopia, tritanopia, plus full greyscale), light and dark.
- Every state glyph, badge, diff line, chip and focus ring: is there a
  non-colour cue? Is contrast at least 3:1 for non-text marks and 4.5:1 for text?
- Charts or meters (usage, context, resources) if any are shown.

**Fixtures:** `small`.
