# The agent browser in the sandbox, at every level

Owner's decisions (2026-12-04): the macOS sandbox stays off by default
(`sandbox-switch.md`), the agent browser never runs outside it, and a task
at Full access gets its browser in the sandbox while the rest of the task
runs as it does now.

## Behaviour

- The agent browser always runs in the sandbox, whatever the task's level
  and whether the person switched the sandbox on for agents. The switch
  decides only where agents' own commands run.
- So every task gets a browser wherever the sandbox can hold one: no card,
  no sign-in (the browser needs no Claude login) and no restart. An agent
  that runs as the person (sandbox off, or Full access) drives a browser
  that cannot touch the person's files and goes out only through the
  session's netproxy.
- No browser where the sandbox cannot run (the probe fails, or no sandbox
  on this OS): `no_sandbox`, as today. A session without a netproxy gets
  `not_sandboxed`: "This agent has no network of its own, so it gets no
  browser."
- On a remote machine (ADR 0016) everything, the browser too, still runs
  only where the machine's sandbox is on.
- Levels do not change. Work alone still asks for commands, since quiet
  mode trusts only bubblewrap (ADR 0015).

This replaces the first draft (a card "Use the sandbox for this task?" that
restarted the task in the sandbox): with the browser in the sandbox on its
own, nothing needs to ask.

## How

- `Sandbox::browser_status()` (default `status()`): whether it can hold the
  agent browser. Seatbelt will answer from its probe alone, ignoring the
  switch, and wrap a `ProfileKind::Browser` profile while off; until its
  browser profile lands it answers "not yet" without a probe. A system without a sandbox refuses to wrap the browser.
- `ChromiumBrowser` judges `browser_status()` at every call.
- The core gives the browser profile to any live session whose network is
  its netproxy; the agent need not run in the sandbox.

## macOS (next)

Seatbelt does not run the agent browser yet (`sandbox-macos.md`), so on a
Mac it gets `no_sandbox` ("the macOS sandbox cannot run the agent browser
yet") until these land and pass on a Mac:

- Finding Chrome or Chromium in `/Applications` and `~/Applications`
  (done).
- A browser profile: its profile folder writable, the app readable, the
  services Chrome needs headless, and the network only through the bridge.
- The bridge on a Mac asks for a token, which Chrome cannot put in
  `--proxy-server`: the browser answers the proxy's challenge over CDP
  (`Fetch.authRequired`) with a token it chose for that browser.

## Tests

- `sandbox-macos`: switched off, `browser_status` says "not yet" without a
  probe; agents stay off.
- `sandbox`: `Unsandboxed` never wraps the browser.
- browser: it follows `browser_status`, not `status`, and starts nothing
  while that is unavailable, whatever `wrap` would do.
- core: an agent outside the sandbox gets its browser, in a browser
  profile behind its netproxy; a session without a netproxy does not.
