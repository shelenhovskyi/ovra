# A switch for the sandbox (macOS)

Owner's decision (2026-12-04): the macOS sandbox stays off by default, since
most people do not need it and it asks for one more sign-in per Claude
account (`sandbox-sign-in.md`). The person turns it on in Settings > Access;
when they give Full access while it is off, Ovra offers it once, in the
same box. Since 2026-12-08 that box is Auto's (Full access is now Auto,
ADR 0032).

## Behaviour

- Settings > Access, where the sandbox can be switched: one row,
  **Sandbox**, with a switch. Off: "Agents' commands run as you." On: what
  the sandbox report already says. Nothing is shown where no switch exists
  (Linux and Windows: their sandbox is on whenever it works).
- The switch changes new sessions at once, without a restart; running
  sessions keep how they started, as with a level change (ADR 0019).
  Turning it on makes Claude accounts without a login file show **Sign in**
  (`sandbox-sign-in.md`); turning it off brings back the keychain login.
- Auto's box, when the sandbox is off and can be switched: one more
  line, "With the sandbox on, agents' commands stay in their folders.", and
  a button **Turn on the sandbox** next to Cancel. It turns the sandbox on
  and closes the box without changing the level. Quiet mode trusts
  Seatbelt as it trusts bubblewrap (owner, 2026-12-05, ADR 0032).
- Only the person at the computer switches it, in the desktop UI: never an
  agent, never the phone (setup requests are refused there already).

## How

- `Sandbox::switch() -> Option<bool>` (default `None`: no switch) and
  `Sandbox::set_on(on)` (default `unavailable`). `Required` (remote
  machines) keeps the defaults.
- Seatbelt keeps the switch as a file in Ovra's data folder
  (`macos-sandbox`), which agents never see, so every service's instance
  reads the same state. `status()` is `unavailable` ("turned off in
  Settings > Access") while it is off, and `wrap` refuses then, so a
  caller that read "on" a moment before runs nothing unsandboxed. The probe
  runs the first time it is on and again whenever the switch file is
  written anew, so turning it off and on retries a failed probe. `OVRA_MACOS_SANDBOX=try` still forces it on (the attack tests
  and the checklist), and the switch cannot turn it off then. `VERIFIED`
  goes: the switch is the opt-in.
- `setup.sandbox { on }` sets it and answers `setup.report`, which carries
  `sandbox_switch: bool | null`. On a remote machine agents, servers and
  the browser go through `Required`, so a switch there can only make them
  refuse; its setup check keeps the machine's own state.
- The switch does not decide the agent browser, which runs only in the
  sandbox, for every task (`browser-in-sandbox.md`).

## Tests

- `sandbox-macos`: off by default; the file turns it on for every
  instance; the variable forces it; the probe runs only when on, or for
  the agent browser.
- core: `setup.sandbox` switches a fake sandbox and reports it; a sandbox
  without a switch refuses; the phone is refused.
- UI: the row appears only with a switch and calls `setup.sandbox`; Full
  access's box offers the sandbox only when it is off and switchable.
