# Smooth scrolling

Scrolling must never stutter or jerk. Two kinds of fault feel alike to a
person:

- **Freezes**: a frame takes longer than 16.7 ms (60 Hz) or 8.3 ms (120 Hz),
  so the page stops for a moment.
- **Shifts**: frames come on time, but what is on screen moves against the
  scroll or leaps, because something above it changed size.

## Measuring it in headless mode

```
just build-headless
just ux tests/e2e/ux/smooth.ts --fixtures harsh                  # Chromium
just ux tests/e2e/ux/smooth.ts --fixtures harsh --browser webkit # WebKit, the engine of the macOS app
```

The script seeds a long Coordinator conversation with wide tables, a task
conversation of 360 entries and a 3,000-line diff. Then it scrolls each with
the mouse wheel and with trackpad flicks, and writes `smooth.md` (a table of
frame times, dropped frames, freezes and shifts) and `smooth.json` to the
output folder. `--only coordinator,diff` measures just those places, `--runs 3`
keeps each place's median run, and `--trace` saves Chromium traces to open in
Chrome DevTools' Performance panel. WebKit needs
`pnpm --filter @ovra/e2e exec playwright install webkit` once.

Frame times depend on the machine: compare runs on one machine, before and
after a change. It is not part of `just e2e` or its budget.

## Switching between conversations

A press on a list row shows its conversation at the end within a frame or
two: a long conversation (task or Coordinator) draws its last 15 entries,
about a screen, before its first frame, and the rest of its last 60 a step
after each frame (`ui/src/kit/frames.ts`). Older ones come as the person
scrolls up. To measure:

```
just ux tests/e2e/ux/switch.ts --fixtures small --runs 3 [--browser webkit] [--profile]
```

It seeds three tasks of 360 entries, a task of eight agents and a
Coordinator conversation of forty long lines, then presses rows: each once,
then round and round. `switch.md` has, per row, the milliseconds until the
frame that shows the conversation at its end is drawn ("shown") and until
nothing changes for 300 ms ("settled"); the session log has what the window
asked the core for. `--profile` saves a Chromium CPU profile. The e2e spec
`switch-speed.spec.ts` keeps the budget: at most 15 entries before the first
frame, and a median switch under 250 ms.

## Measuring it in the app on a Mac

The release app (`just build-app`) cannot be inspected; a development build can.

1. Run `just dev`.
2. In Safari, turn on Settings > Advanced > "Show features for web developers".
3. In Safari's Develop menu, choose your Mac's name, then the Ovra page.
   Web Inspector opens for the app's webview. (Right-click > Inspect Element
   in the app opens the same thing.)
4. Open **Timelines**, press record, scroll the place that feels jerky for a
   few seconds, stop.
5. In **Rendering Frames**, each bar is a frame. Bars over the 16.7 ms line
   (or 8.3 ms on a 120 Hz display) are freezes; the colour says why: blue
   script, purple layout, green paint. Click a tall bar to see what ran.
   **Layout & Rendering** lists each layout and paint: many large paints
   while scrolling mean the content is repainted instead of moved.

The release app has no Web Inspector. There, turn on Settings > Extras >
**Frame rate**: the window's bottom right corner shows frames a second and the
slowest frame of the last second (for example `120 fps · 9 ms`). Scroll the
place that feels jerky and watch the slowest frame: over 17 ms (60 Hz) or
8.3 ms (120 Hz) is a freeze.

The same frame rate in Web Inspector's **Console**:

```js
{
  let n = 0;
  const t0 = performance.now();
  const f = () =>
    performance.now() - t0 < 1000 ? (n++, requestAnimationFrame(f)) : console.log(`${n} frames a second`);
  requestAnimationFrame(f);
}
```

On a 120 Hz (ProMotion) display it says about 120 when `app/src/frame_rate.rs`
unlocked WebKit's 60 fps cap, and about 60 if the cap is back.

## What made it jerk, and the rules learned

- **A guessed height for lines that skip layout.** `content-visibility: auto`
  with `contain-intrinsic-size: auto 80px` gave every Coordinator line never
  laid out a height of 80 px; scrolled into view, a table answer grew to its
  real 700 px and the text under the person's eyes jumped. WebKit has no
  scroll anchoring to hide it, and it repainted more as lines came in and out
  of skipping. A conversation of normal length needs neither: leave
  `content-visibility` to rows of one fixed height (the task list).
- **A mask on the box that scrolls.** `mask-image` on a scroller makes WebKit
  repaint all of it at every scrolled pixel. Fade edges with a band of the
  background colour over the scroller instead (`agents/Transcript.svelte`).
- **Thousands of elements in view of one scroller.** A git diff that drew
  2,000 lines at once, each with sticky line numbers, took WebKit about 60 ms
  a frame to scroll. Long lists draw only the rows near the screen
  (`viewers/Lines.svelte`, and `git/diff-window.ts` for the git diff: p95
  96 ms to about 22 ms in WebKit in the cloud container, where an idle
  scroll is 17 ms). What a windowed list keeps working: a selection's ends
  stay drawn while it scrolls, and copying a selection over lines that are
  not drawn takes them from the data.
- **Rows of no fixed height.** The review diff's lines wrap and carry
  comments, so it draws chunks of 40 lines near the screen
  (`inbox/chunks.ts`, an IntersectionObserver on the box that scrolls); a
  chunk far away is an empty box of its last drawn or estimated height. A
  chunk drawn above the screen moves the scroll by how much it grew, so the
  diff opts out of the browser's scroll anchoring. WebKit p95 80 to 20 ms.
- **A reload that redraws everything.** Any file change in the project
  bumped the review's version and rebuilt its diff from scratch; a prop
  read like `path={file.file.path}` also re-runs an effect whenever `file`
  changes, even to the same path. Keep the last result while reloading,
  reuse what parses the same, and put such props behind a `$derived`.
- **What makes drawing rows on scroll cheap.** `contain: strict` on the box
  that scrolls, so new rows lay out the list and not the window around it;
  and rows filled with plain DOM (`textContent`) instead of a component per
  coloured part, which cost several milliseconds a step. Paint containment
  or `will-change` on rows made WebKit slower.

## Conversations keep their end

A conversation (a task's, the Coordinator's, the phone's) scrolls in a box
laid out from its end (`ui/src/kit/end-box.ts`, `flex-direction:
column-reverse`): its scroll position is 0 at the end and negative above
it. Text arriving at the end, a step folding or an answer replacing its
streamed text keeps the end in view with no script and no guess about who
scrolled, in WebKit too, which has no scroll anchoring (Playwright's WebKit
build turns anchoring on; the e2e harness turns it off to match the Mac).
Away from the end the box holds the first line in view where it was when
content changes below it, and leaves the place alone for 200 ms after a
wheel, key or touch, as setting the scroll position would cut WebKit's
scroll short. A wheel down past the end, End, or a scroll that stops within
16 px of the end lands on the end. Never scroll a conversation with a raw
`scrollTop = scrollHeight` in product code; use the box's `toEnd`,
`showAtTop` or `stop`, and in tests count the gap from the end as
`-scrollTop` when the box's `flexDirection` is `column-reverse`.

A conversation is drawn whole: the Coordinator page waits for what its lines
read (the project's tasks and their boards) before it draws them. Drawn
first, a line that reads a task (the task an answer names, hung under it; a
card of what waits) came under the last line a moment later and pushed the
end up, a jump on every opening (owner's Mac, 2026-12-11).

## Lines never lie over each other, and hold no empty room

A message's time and actions take no room: they show in one capsule over the
message's top right corner, half in the room above it, on hover or focus
(its time first; owner, 2026-12-11). The time stood under the message
before, in the gap between lines, and lines hung close under a message (a
task's line, what was decided, reactions) either lay over it or, kept clear
of it, stood under an empty strip while it hid. The e2e harness checks every
conversation a test leaves on screen (`tests/e2e/rows.ts`): no two lines
cross, also with one line of each kind set under one of each other kind,
nothing hidden until hover keeps room in the lines' flow, and things of one
kind stacked one under another (task lines hung under an answer, even from
different lines) stand at one gap.
