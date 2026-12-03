# Signing in for sandboxed agents (macOS)

Owner's decision (2026-12-03): sandboxed `claude` keeps its own login, and
the person signs it in once per account from a button Ovra shows. The
person's own `claude` outside the sandbox keeps its keychain login.

## Why

The macOS sandbox never lets an agent reach the keychain
(`sandbox-macos.md`), so sandboxed `claude` keeps its login in
`<config>/.credentials.json`. It saves and refreshes that file itself
(through `platform.claude.com`, which the netproxy already allows). Signing
in needs what the agent profile forbids: a listener on loopback for the
browser's callback, and Launch Services to open the browser.

## Behaviour

- Agent setup (`agents.setup`) reports `signed_out_in_sandbox` when the
  sandbox is on, keeps the login in a file, and the account's
  `.credentials.json` does not exist. Ovra checks only that the file
  exists; it never opens it (ADR 0006). Agents do not start in that state.
- Where setup shows this state (Settings > Agents and the first-run setup),
  one button: **Sign in**. Pressing it runs `claude auth login` in the
  sign-in profile with the account's folder, as the person's own action.
  `claude` opens the browser itself; Ovra shows nothing of the exchange and
  passes no code or token. When `claude` exits, setup is checked again.
- A failed or cancelled sign-in leaves the state as it was, with
  `claude`'s own message.

## The sign-in profile

`Sandbox::wrap_sign_in`, a new method whose default answers `unavailable`.
On macOS it is the agent profile for an empty temporary work dir, plus:

- `network-bind` and `network-inbound` on `localhost` only;
- `lsopen` and the Launch Services services (`launchservicesd`, `lsd`), so
  `claude` can open the sign-in page in the default browser;
- the netproxy with only the login hosts (`claude.ai`,
  `platform.claude.com`, `api.anthropic.com`).

Nothing else of the agent profile is widened: no keychain, no writes
outside the account's login file, its sibling and lock, and the work dir.
Only the person starts it, never an agent or a schedule.

## Tests

- `sandbox-macos`: snapshot of the sign-in profile; the agent profile does
  not change.
- `tests/security`: the sign-in profile still denies the keychain, secrets
  and writes outside; the agent profile still denies a loopback listener
  and `open`.
- `agent-runtime`: the state with and without the file, with a fake
  sandbox; the button's method runs `auth login` through `wrap_sign_in`
  with a fake `claude`.
- e2e: the button appears for `signed_out_in_sandbox` and setup refreshes
  after it.
