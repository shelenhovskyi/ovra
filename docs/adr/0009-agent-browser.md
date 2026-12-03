# 0009. The agent browser is a sandboxed Chromium driven over a CDP pipe

- Status: proposed
- Date: 2026-11-25

## Context

The owner wants a browser that agents drive and the person watches, takes
over and picks elements in. Options (research, 2026-11-25):

- A native Tauri webview. Child webviews need Tauri's `unstable` feature,
  work only under X11 on Linux, draw above the UI, and get Tauri's IPC
  scripts injected whatever their URL. There is no screenshot API and no
  automation on macOS, the per-webview proxy can silently stop applying on
  macOS, and headless mode and the e2e tests have no Tauri at all.
- A separate Chromium driven over the Chrome DevTools Protocol. One engine
  everywhere, full automation, it can run in the sandbox behind the
  session's netproxy, and the UI shows it as a screencast in both front
  ends. It costs a browser the user must have installed and some latency.

## Decision

- Each agent session can have a Chromium of the user's own, never
  downloaded (as ADR 0006 does for `claude`), started through the
  `Sandbox` with the session's netproxy as its only way out, a fresh
  profile, and control over `--remote-debugging-pipe` only.
- `crates/browser` implements a `Browser` service with a small CDP client
  of its own over the pipe. `chromiumoxide` speaks CDP only over a
  WebSocket, which needs a debugging port, and brings about 140 crates.
- The UI draws the screencast and Ovra's own pick overlay in a panel; the
  page never runs Ovra code and Ovra's UI never runs in the page.
- Agents get Playwright-style tools (accessibility snapshot with refs) but
  no arbitrary script evaluation in v1. Page content reaches them wrapped
  as untrusted data.

## Consequences

- No native webview and no new Tauri capability.
- The browser works in headless mode and in cloud containers.
- Without an installed Chromium the panel says how to install one.
- Linux first, like the servers (ADR 0008).
- A new crate, `crates/browser`, with no new dependency beyond `base64`.
- Chromium's own sandbox cannot run inside Ovra's (no user namespaces, no
  setuid helper under `no_new_privs`), so it runs with `--no-sandbox` and
  Ovra's sandbox holds all of its processes.

## Amendment (2026-12-03): scripts for agents

The owner approved `browser_eval`: an agent may run a script in the main
world of a page of its own session's browser, which holds none of the
person's state and goes out only through the session's netproxy. On a page
the person typed into (a key in their takeover), the script could read what
they typed, so Ovra asks the person first, once per origin and session, on
the same card as a navigation; a refusal holds for the session. A script
runs 30 seconds at most and is then ended; what it answers or throws reaches
the agent as data from the page. Typing is counted per origin, so another
page of that origin asks too, and the answer of a script that ran while the
person typed there is dropped. A risk remains: a script run before the
person types can leave a listener that keeps what they type later for a
following script. Take over a page for a login only in a fresh page.
