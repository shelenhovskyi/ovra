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
- Levels do not change. On Windows Work alone still asks for commands,
  since quiet mode trusts only bubblewrap and Seatbelt (ADR 0015, 0032).

This replaces the first draft (a card "Use the sandbox for this task?" that
restarted the task in the sandbox): with the browser in the sandbox on its
own, nothing needs to ask.

## How

- `Sandbox::browser_status()` (default `status()`): whether it can hold the
  agent browser. Seatbelt answers from its probe alone, ignoring the
  switch, and wraps a `ProfileKind::Browser` profile while off. A system
  without a sandbox refuses to wrap the browser.
- `ChromiumBrowser` judges `browser_status()` at every call.
- The core gives the browser profile to any live session whose network is
  its netproxy; the agent need not run in the sandbox.

## macOS

Works on the owner's Mac (2026-12-04, macOS 27, Chrome 157): the ignored
attack test `the_agent_browser_loads_a_page_in_seatbelt_through_the_netproxy`
loads a page through the netproxy with the switch off. Chrome needs the
window server and `launchservicesd`, which can open programs; the owner
accepted that for the browser alone (`sandbox-macos.md`).

- Chrome or Chromium is found on `PATH`, then in `/Applications` and
  `~/Applications`.
- Seatbelt's browser plan (`sandbox-macos.md`, "The agent browser"): its
  profile folder writable, the app readable, the services Chromium needs
  headless (`--use-mock-keychain`, no crash reporter), and the network
  only through the bridge. Only Google Chrome and Chromium: the profile
  names their processes' rendezvous by the app's bundle id.
- The bridge on a Mac listens on the shared loopback and asks for a
  token, which Chromium cannot put in `--proxy-server`. Each browser makes
  its own token and passes it in `OVRA_PROXY_TOKEN`; the helper takes it
  only for the browser's line (the one whose `--proxy-server` carries the
  port mark), never passes it on, and puts the bridge's port in that one
  argument. The browser's pages answer a challenge from a proxy on
  `127.0.0.1` with it over CDP (`Fetch.authRequired`, documents held
  anyway; Chromium keeps the password for the proxy's other requests). A
  site's own challenge, or any other proxy's, is refused, as before.

## Tests

- `sandbox-macos`: switched off, the browser is held back only by the
  probe while agents stay off; the browser plan writes only its profile
  folder, reads the app, reaches only the bridge, and refuses a profile
  that gives more; the helper takes only a token shaped as Ovra makes
  them.
- `sandbox`: `Unsandboxed` never wraps the browser.
- browser: it follows `browser_status`, not `status`, and starts nothing
  while that is unavailable, whatever `wrap` would do; the bridge gets the
  token, a site never does.
- core: an agent outside the sandbox gets its browser, in a browser
  profile behind its netproxy; a session without a netproxy does not.
