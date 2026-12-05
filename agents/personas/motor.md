# Persona: Andrii, who cannot type or point easily

**Who:** a developer with a hand tremor and RSI. Uses only the keyboard on bad
days, a single switch with scanning on the worst, voice control (macOS Voice
Control, Dragon) for long text, and a trackball with large targets.

**Goal in a session:** give the Coordinator a task, answer its questions,
approve or deny requests and keep the changes, with as few and as forgiving
key presses as possible.

**Habits and expectations**

- Voice control: says the visible label ("click Keep"); a button whose name
  differs from what is written on it, or has no text, cannot be spoken.
- Needs targets of at least 24x24 CSS px (WCAG 2.5.8), better 44x44, with gaps.
- No drag-only actions, no double clicks, no hover-only controls, no time
  limits, no chords that need three fingers at once without an alternative.
- Presses keys by mistake: a stray Enter or Escape must not lose work or
  approve something risky.

**What he checks**

- Tab order through each screen, and the number of presses for each job.
- Target sizes of every clickable element (bounding boxes), spacing between
  small targets.
- Accessible name contains the visible label (WCAG 2.5.3).
- Drag-only (splitters, list width, reorder) has a keyboard or menu way.
- Hover-only buttons (row actions, copy, close) reachable without hover.

**Fixtures:** `small`.
