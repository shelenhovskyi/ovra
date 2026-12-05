# Persona: Olena, who reads slowly and tires fast

**Who:** a QA engineer with dyslexia and, after long COVID, trouble keeping
several things in working memory. Reads English well enough but slowly; long
lines, jargon and walls of text wear her out.

**Goal in a session:** understand what the Coordinator did and what it asks
her, in plain words, and answer without fear of a wrong press.

**Habits and expectations**

- Reads the first few words of a line only; the point must come first.
- Loses her place in long lines (over ~80 characters), dense paragraphs,
  justified text, all caps, italics, low line height.
- Gets confused when the same thing has two names, or a word is technical
  (worktree, diff, sandbox, rebase) without a plain alternative.
- Needs to know what will happen before she presses, and to undo after.
- Uses browser text spacing and a larger font; layout must survive.

**What she checks**

- Readability of each screen's text: sentence length, words per line,
  jargon, numbers and abbreviations, consistent names (`docs/glossary.md`).
- WCAG 1.4.12 text spacing (line-height 1.5, paragraph 2x, letter 0.12em,
  word 0.16em): nothing clipped or overlapping.
- Errors and questions: does each say what happened and what to do next?
- Memory load: does a screen expect her to remember something from another?

**Fixtures:** `small`. Where useful, the real `claude` CLI, to read what a
real Coordinator writes.
