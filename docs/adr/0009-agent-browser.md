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

## Amendment (2026-12-06): requests, conditions and storage

The owner approved (agent tools list, items 20 to 22): `browser_request`
answers one request with its headers and bodies, `browser_har` lists them as
HAR without bodies, `browser_conditions` makes a page believe a slow or no
network, a slower CPU, a theme, reduced motion, a language, a time zone or a
place (the person sees a mark on Preview while they hold), and
`browser_storage` reads, sets and clears the page origin's cookies, web
storage, IndexedDB and service workers. The browser's profile is its own, so
none of this reaches the person's state. Header values that are
credentials are hidden in every answer: any header whose name holds auth,
token, key, secret, session, csrf, xsrf, cookie or password (so
`Proxy-Authorization`, the sandbox bridge's token, too), and cookie values
read through `browser_storage`, which could otherwise reach HttpOnly
cookies a script cannot. A body or storage can hold what the person typed
in a takeover, so `browser_request` and `browser_storage` ask as
`browser_eval` does on an origin the person typed on, and drop an answer
read while they typed there. For a request that is the page's origin, the
origin of the document that sent it and the one it went to, since the page
may have moved on after a login.

## Amendment (2026-12-06): stacks in the original sources

Errors and warnings a page logs keep their stack (ten calls), and each call
is looked up in its script's source map, so an agent and the person see
`src/cart.ts:41` instead of a bundle's line; the console strip under Preview
opens that file in the editor. For this the page's `Debugger` domain is on,
with every pause skipped (`Debugger.setSkipAllPauses`), so a page's
`debugger` statement never stops it. Maps are read through the browser
itself (`Network.loadNetworkResource`, without credentials), so through the
session's network rules, at most 16 MiB each; a page keeps about 128 MiB of
read maps and 64 MiB of map URLs (inline maps included), so a session's
cost grows with its pages, and maps one stack at a time, with 16 waiting.

## Amendment (2026-12-06): profiles

`browser_profile` runs V8's sampling CPU profiler (1 ms) or its sampling
heap profiler (32 KiB, then a collection, so what it lists is still alive)
for 1 to 30 seconds and answers the 15 functions with the largest own share,
mapped to the original sources as stacks are, plus the heap size. It reads
only what the page's own scripts are, gives the agent no way to run code,
and turns the profiler off again whether it succeeded or not.

## Amendment (2026-12-06): component trees

`browser_components` reads the page's React, Vue (2 and 3) or Svelte (dev
builds) component tree: names, props in short and source files where the
framework keeps them. Frameworks keep their trees on DOM nodes in the page's
own world, which the isolated world cannot see, so it runs a fixed script
there and is guarded exactly as `browser_eval` (asks on an origin the person
typed on). It gives no reach `browser_eval` does not have. Workers only: a
lead does not inspect pages, and its tool budget stays as it is.
