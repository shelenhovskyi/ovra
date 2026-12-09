# Agents answer questions about Ovra itself

Status: built (2026-12-09). Owner's ask: when the person asks an agent about
Ovra ("where do I turn on the sandbox?", "what does Keep do?"), it answers
exactly, from what Ovra says about itself, not from a guess.

## Source

The user guide in `docs/guide/` is the one source. The core builds it in
(`crates/core/src/guide.rs`, `include_str!`), so it ships with every build
and is never older than the code it came with. Two pages exist mainly for
this: `window.md` (where things are in the window) and `settings.md` (every
Settings page). `ui/src/settings/guide.test.ts` fails when Settings gains,
loses or moves a page that `settings.md` does not show the same way.

## Look-up

`guide::look_up(words)` splits the pages into `##` sections and ranks them
by the words: a word in a section's heading or page title counts three,
one in its text one. Sections at least half as good as the best come back,
best first, within 8,000 characters (about 2,000 tokens). No words give the
contents: every page and section heading.

## Who reads it

- Leads and workers: the `about_ovra` tool (group `ovra`, loads on search,
  both roles). Its answer adds what holds now: the task's level, the
  project's level for new tasks, and whether a sandbox works here. It reads
  only Ovra's own text and settings the agent could already see, and
  changes nothing.
- The project Coordinator has no Ovra tools. Its role says to answer a
  question about Ovra with only `GUIDE <English words>`; Ovra then sends
  the sections in the same conversation (`orchestration/answer.rs`,
  `from_guide`) and shows only the answer to that. The words are English
  whatever language the person writes in, so the look-up works for every
  person. One look-up a turn; if the turn fails, the sections themselves
  are the answer.

## Keeping it current

`CLAUDE.md` already asks every user-visible change to update `docs/guide/`.
A Settings pane is checked by the test above; other places (the window,
menus) by that rule.
