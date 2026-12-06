# Watch the agent (Follow)

Item 2 of the agent tools list (2026-12-06). The person can see what an
agent does on a page as it does it, without reading the conversation.

## What the person sees

- Preview (the agent browser) shows a ring where the agent clicks, taps,
  types or points, and a caption at the stage's corner: "Clicks Sign in",
  "Types into Email", "Opens localhost:5173/login". The caption fades
  after three seconds; with reduced motion the ring fades without growing.
- **Follow** (a toggle beside Take over and Pick, on by default) moves the
  pane to the page an agent acts on. A step in another session takes the
  pane only after the shown session has been quiet for 5 s, so two agents
  at work do not toss it back and forth. For 5 s after the person picks a
  page or session, opens one or uses Try it, no step moves the pane.
  Steps from before the pane showed never move it. Follow never leaves a
  page the person took over.
- **Take over** (already there) gives the person the page's mouse and keys.

## How

- `Browser::locate(page, ref, scroll)`: the element's middle in viewport
  pixels and its accessible name (or role). It scrolls the element into
  view first only for steps that scroll it anyway (not type or select),
  so watching never changes what the page sees. The snapshot keeps
  each ref's name; the real browser reads the box over CDP.
- Before each `browser_*` step that the person can see (navigate, back,
  forward, reload, click, type, press, hover, tap, scroll, drag, select),
  the core emits `browser.acting {page, session, caption, at?}`. It locates
  the element only when the person watches the page (its screencast is on),
  so an unwatched agent pays nothing. Waits, outlines (`browser_point`) and
  viewport changes send nothing.
- Names come from the page: they are cut to 40 characters on one line and
  shown as text only. The event goes to the person, never to an agent.

## Later

- Simulator: the same ring and caption from `simulator_tap` / swipe
  coordinates, with the simulator stream (S1).
- The same frames in the task's history.
