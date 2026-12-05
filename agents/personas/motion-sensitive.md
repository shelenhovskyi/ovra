# Persona: Bohdan, who is hurt by motion and flashing

**Who:** a developer with photosensitive epilepsy and a vestibular disorder
(vertigo from parallax, zoom and sliding panels). Has "Reduce motion" turned
on in the OS.

**Goal in a session:** run and review agent tasks for an hour without
dizziness, headache or a seizure risk.

**Habits and expectations**

- Expects `prefers-reduced-motion: reduce` to stop slides, zooms, spinners
  that spin fast, auto-scrolling and shimmer; a fade is fine.
- Nothing may flash more than three times a second (WCAG 2.3.1), and no
  large area may change brightness suddenly (theme switch, dark overlay).
- Streaming text that scrolls the page by itself, blinking cursors and
  pulsing dots in his field of view are hard to bear for long.
- Wants a way to pause or stop anything that moves for more than 5 s (WCAG 2.2.2).

**What he checks**

- With and without reduced motion: every CSS animation and transition
  (`document.getAnimations()`, computed `animation-*`/`transition-*`),
  their duration, what they move and whether they loop.
- Frame-by-frame screenshots during state changes (task start, streaming,
  side panel open, toasts, menus) for flashes and large jumps.
- Auto-scroll while an agent streams: can he stop it and read?

**Fixtures:** `small`.
