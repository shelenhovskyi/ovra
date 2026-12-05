# Bohdan (motion-sensitive): access round 2026-12-05

Build: e988bd8, headless, Chromium 158.0.8127.88, 1440x900, dark and light.
Scope: the main job (tell the Coordinator a task, follow it, answer its
cards, open the side, menus, palette, Settings, read a long transcript, quote
a line, terminal and editor in the side), each with
`reducedMotion: "reduce"` and `"no-preference"`, plus a theme switch.
Fixtures: `small` (seeded), scripted fake agent ("Plan and add Sign in with
Apple", "Long read of the notes", "Stream the notes", Coordinator questions).
Seven walks. Screenshots: `/mnt/project-files/ovra/ux-access-2026-12-05/motion/`.

Method: an init script recorded every `animationstart`, `animationiteration`,
`transitionrun` and `scroll` event and, each frame, every entry of
`document.getAnimations()` (type, name, target, duration, iterations,
keyframes) per phase. Screenshot bursts (15 to 25 frames per second) around
each state change were decoded and compared by relative luminance per pixel
(WCAG flash rule: a change of 0.1 or more where the darker side is under 0.8),
reporting the share of the window that changed between frames and opposing
pairs of large changes.

## Summary

Bohdan can do the whole job with his OS "Reduce motion" on: the motion tokens
drop to 0 ms, and in every phase of the main flow (task start, rows
reordering, Needs you count, approval cards, side open and close, menus,
palette, Settings, streaming) `getAnimations()` held nothing that moved, the
spinners and pulsing dots stood still, and no burst found a flash (largest
change between frames 2.9 % of the window, no opposing pairs). What is left
are a few pieces that ignore the setting. Clicking a quoted line glides the
transcript by smooth scroll, the largest movement left in reduce mode. The
terminal and editor cursors blink forever. A theme switch flips 99.9 % of the
window from light to dark in one frame. Overall it feels calm and was clearly
built with this setting in mind.

## Findings

### MOV-1 major: Clicking a quote glides the transcript by smooth scroll, even with Reduce motion on

- **Area:** ui/src/agents (`quote.ts:66`, used by `Transcript.svelte:243` and
  `coordinator/Page.svelte:399`); same pattern in
  `ui/src/agents/setup/ProjectTrust.svelte:193` (trust card lists).
- **Steps:** 1. Reduce motion on. 2. Start "Long read of the notes" and open
  the task. 3. Press Reply on an earlier message, type "Why twice?", send.
  4. Click the quoted line in the sent message.
- **Expected:** with `prefers-reduced-motion: reduce` the view jumps to the
  passage at once (and the highlight shows where it is).
- **Actual:** the transcript scrolls smoothly: 23 distinct positions over
  about 470 ms for a 500 px move (4526, 4524, 4515, 4495, 4455, 4379 ... 4023).
  The same call (`scrollIntoView({ block: "center", behavior: "smooth" })`)
  on a passage near the top of this 40-message transcript moved 4386 px to 0
  over about 1 s, the whole column of text streaming past.
  `mov-1-quote-glide-frames.png` shows four frames of it (before, 133 ms,
  335 ms, 536 ms). Every other scroll in the app (follow, Jump to latest,
  find, From your message) is already instant.
- **Why it matters for Bohdan:** a full column of text sliding past is the
  movement that gives him vertigo, and it is the one place where his OS
  setting is not honoured. He meets it in the review flow (he quotes the line
  he is asking about, then goes back to it), so it happens more than once an
  hour. A long transcript makes it worse.
- **Suggested fix:** use smooth scroll only when motion is welcome: add a
  helper in `ui/src/kit/motion.ts`, for example
  `scrollBehavior() => duration("--dur-3") === 0 ? "auto" : "smooth"`, and use
  it in `quote.ts` and `ProjectTrust.svelte`. Add a unit test with reduced
  motion that checks for `behavior: "auto"`.
- **WCAG:** 2.3.3 Animation from Interactions (AAA); the project's own rule
  that reduced motion stops movement.
- **Size:** small fix

### MOV-2 minor: The terminal and editor cursors blink forever under Reduce motion

- **Area:** ui/src/terminal (`TerminalView.svelte:121`, `cursorBlink: true`);
  ui/src/editor (`buffers.svelte.ts:568`, `drawSelection()` with
  CodeMirror's default `cursorBlinkRate` 1200).
- **Steps:** 1. Reduce motion on. 2. Open a task, open the side, Terminal tab,
  Project, click into the terminal. 3. In Files (Project), open README.md,
  press Edit, click in the text.
- **Expected:** a steady cursor with Reduce motion on, or a setting to stop
  the blinking.
- **Actual:** `getAnimations()` holds `blink_block_1` on `.xterm-cursor`
  (1 s, `iterations: Infinity`) and `.cm-cursorLayer` has
  `animation: cm-blink 1.2s infinite steps(1)`, in both modes
  (`mov-2-terminal-cursor-blinks-reduce.png`). Settings has no option for it
  (Editor and Accessibility panes checked). The rate is under 3 per second,
  so this is not a seizure risk, but it goes on for as long as he types.
- **Why it matters for Bohdan:** the persona lists blinking cursors in his
  field of view as hard to bear for long. These are the only things on screen
  that keep moving in reduce mode, and they sit next to the text he reads.
- **Suggested fix:** under reduce, `cursorBlink: false` for xterm and
  `drawSelection({ cursorBlinkRate: 0 })` for CodeMirror; follow the media
  query's `change` event so turning the OS setting on mid-session works.
- **WCAG:** 2.2.2 Pause, Stop, Hide (blinking for more than 5 s with no way
  to stop it).
- **Size:** small fix

### MOV-3 minor: A theme switch flips the whole window between light and dark in one frame

- **Area:** ui/src/shell (`theme.css`, colour tokens under
  `prefers-color-scheme`).
- **Steps:** 1. Reduce motion on, Ovra open in light. 2. The OS switches to
  dark (for example macOS "Auto" appearance at sunset, mid-session).
- **Expected:** no large area changes brightness all at once; a short
  cross-fade (a fade is fine for him, even in reduce mode).
- **Actual:** between two frames 99.9 % of the window changed, and mean
  relative luminance fell from 0.872 to 0.013 (`mov-3-theme-flip-one-frame.png`;
  dark to light: 99.7 %, a jump of 0.836). It is one change, not a flash
  (2.3.1 is not failed), and the same in both motion modes. Settings and the
  palette are fine: their scrim changes at most 8 % of the window by 0.03 in
  light.
- **Why it matters for Bohdan:** the persona names exactly this: no large
  area may change brightness suddenly. An automatic switch comes when he is
  not expecting it, often while he is reading.
- **Suggested fix (flow change):** (a) keep the tokens on a `data-scheme`
  attribute set from a `matchMedia("(prefers-color-scheme: light)")` listener,
  and set it inside `document.startViewTransition()` with a 250 to 400 ms
  opacity cross-fade (opacity only, kept in reduce mode); or (b) leave the
  instant switch and add an "Appearance: System / Light / Dark" choice so he
  can pin one theme and not take the OS's automatic switch.
- **Size:** flow change

### MOV-4 polish: Searching Settings for "motion" lands on a pane that says nothing about motion

- **Area:** ui/src/settings (`panes.svelte.ts:263`, `GeneralPane.svelte`).
- **Steps:** 1. Ctrl+, . 2. Type "motion". 3. Open Accessibility.
- **Expected:** a line saying that Ovra sees his setting (only because it
  differs from the default), for example "Motion: reduced, from your system".
- **Actual:** the list line says "Follows your system's settings.", and the
  pane holds only "Read terminal output to a screen reader"
  (`mov-4-accessibility-pane-motion-search.png`). He cannot confirm that his
  setting reached Ovra, for example in a browser tab of headless mode or the
  phone page.
- **Why it matters for Bohdan:** before an hour of work he checks that motion
  is off. Today the only way to know is to wait for something to move.
- **Suggested fix:** in the pane, show one read-only line when
  `prefers-reduced-motion: reduce` matches (none otherwise). Optional later:
  an "On / System" override for browsers that do not pass the OS setting.
- **Size:** small fix

### MOV-5 polish: Two small movements stay in reduce mode

- **Area:** ui/src/settings (`Settings.svelte:882`); ui/src/tree
  (`ProjectList.svelte:533`).
- **Steps:** 1. Reduce motion on. 2. Flip any switch in Settings; or clone a
  project and watch the progress bar.
- **Expected:** reduce mode keeps colour fades of 100 ms or less (the
  `theme.css` comment says so) but nothing that slides.
- **Actual:** the switch knob slides 16 px through
  `background-position var(--dur-1)` (100 ms, kept in reduce mode), and the
  clone bar animates `width 0.2s ease-out` with no guard. Both are small and
  short.
- **Why it matters for Bohdan:** small, but these break the rule "reduce
  stops movement, fades stay" that the rest of the app follows.
- **Suggested fix:** move `background-position` (and the bar's `width`)
  under `@media (prefers-reduced-motion: no-preference)`, as `buttons.css`
  already does.
- **Size:** small fix

## Motion inventory

| Where                                                        | No preference                     | Reduce                       |
| ------------------------------------------------------------ | --------------------------------- | ---------------------------- |
| Buttons, rows: colour on hover/press                         | 100 ms colour transition          | none (guarded)               |
| Coordinator lines (`rise`), centre head/body/dock (`appear`) | 160-240 ms fade + 4-6 px rise     | none                         |
| Task rows reordering (`glide`)                               | 240 ms translate (up to 42 px)    | instant                      |
| Working glyph (list, task header)                            | `spin` 1.1 s, infinite            | still ring                   |
| Coordinator thinking / live line dots                        | `pulse` 1.2 s, infinite           | still                        |
| Approval / settings card (`ask-in`, `ask-ring`)              | 240 ms rise 9 px, ring once       | none                         |
| Needs you count (`roll`, `glow`)                             | 160 ms roll, 600 ms glow          | none                         |
| Side open (`side-in`), side body                             | 240 ms slide 12 px                | none                         |
| Menus, palette, Settings window                              | fade + 6 px drop, scale 0.97-0.98 | none                         |
| Toasts (`toast-in`)                                          | 240 ms                            | none (token)                 |
| Quote highlight (`quoted-flash`)                             | 1.6 s fade-out                    | held 1.6 s, then off at once |
| Quote / trust details scroll                                 | smooth                            | **smooth (MOV-1)**           |
| Terminal / editor cursor                                     | blink 1 s / 1.2 s, infinite       | **blink (MOV-2)**            |
| Settings switch knob                                         | 100 ms slide                      | **100 ms slide (MOV-5)**     |

Loops with no pause control in no-preference mode (spinner, dots) run for as
long as an agent works; they stop with reduce. This does not affect Bohdan.
A person without the OS setting has no in-app way to stop them (2.2.2); worth
weighing together with MOV-4's optional override.

## What worked well

- The motion tokens are the single switch: `--dur-2..4` drop to 0 ms, and the
  script motion (`glide`, `appear`, `reveal`, `rise`, the list's sliding
  fill) reads the tokens, so it switches off with no extra code.
- No flashes anywhere: across task start, opening a task, side, palette,
  Settings and streaming, the largest change between frames was 2.9 % of the
  window, with no opposing pairs.
- Following stops when he scrolls up 60 px (transcript and Coordinator); a
  "Jump to latest" button brings him back, and every follow scroll is an
  instant jump, not a glide.
- In reduce mode, "working" stays readable without motion: a still ring, the
  word "Working" and "Writing · 14s".
- The Settings and palette scrims are mild in light theme (at most 8 % of the
  window, a luminance change of 0.03), so opening them is not a dark flash.
- Within about 2 s of the agents stopping, nothing on screen runs in either
  mode (`getAnimations()` empty while a task waits for him).
