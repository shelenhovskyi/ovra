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

The frame rate the app gets, in Web Inspector's **Console**:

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
- **What makes drawing rows on scroll cheap.** `contain: strict` on the box
  that scrolls, so new rows lay out the list and not the window around it;
  and rows filled with plain DOM (`textContent`) instead of a component per
  coloured part, which cost several milliseconds a step. Paint containment
  or `will-change` on rows made WebKit slower.
