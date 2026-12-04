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
browser's callback. Ovra opens the browser itself.

## Behaviour

- Agent setup (`agents.setup`) reports `signed_out_in_sandbox` when the
  sandbox is on, keeps the login in a file, and the account's
  `.credentials.json` does not exist. Ovra checks only that the file
  exists; it never opens it (ADR 0006). Agents do not start in that state.
- Where setup shows this state (Settings > Agents and the first-run setup),
  one button: **Sign in**. Pressing it runs `claude auth login` in the
  sign-in profile with the account's folder, as the person's own action.
  `claude`'s `BROWSER` is a script Ovra puts in the sign-in's folder: it
  leaves the sign-in page in a file there, and Ovra opens it in the default
  browser, only an `https` address on `claude.ai`, `claude.com`,
  `platform.claude.com` or `console.anthropic.com`. (The address `claude`
  prints is the one for pasting a code by hand, which Ovra has no place
  for.) Ovra reads nothing of what `claude` prints and passes no code or
  token. (The sandbox lets `claude` open no program:
  Launch Services would start it outside the sandbox.) When `claude`
  exits, setup is checked again.
- A failed or cancelled sign-in leaves the state as it was, with
  `claude`'s own message.

## The sign-in profile

`Sandbox::wrap_sign_in`, a new method whose default answers `unavailable`.
On macOS it is the agent profile for an empty temporary work dir, plus:

- `network-bind` and `network-inbound` on `localhost` only;
- the netproxy with only the login hosts (`claude.ai`,
  `platform.claude.com`, `api.anthropic.com`).

Nothing else of the agent profile is widened: no keychain, and no writes
the agent profile does not already allow, less the package caches. One
sign-in runs at a time.
Only the person starts it, never an agent or a schedule.

## Tests

- `sandbox-macos`: snapshot of the sign-in profile; the agent profile does
  not change.
- `tests/security`: the sign-in profile still denies the keychain, secrets
  and writes outside, and `open`; the agent profile still denies a
  loopback listener and `open`.
- `agent-runtime`: the state with and without the file, with a fake
  sandbox; the button's method runs `auth login` through `wrap_sign_in`
  with a fake `claude`.
- e2e: the button appears for `signed_out_in_sandbox` and setup refreshes
  after it.

## Checks on a Mac

Built and tested on Linux with fakes; these need a Mac, with
`OVRA_MACOS_SANDBOX=try` until the sandbox is verified:

1. Default account: with no `~/.claude/.credentials.json`, Settings >
   Agents and the setup card say "Sign in to Claude for the sandbox".
   Sign in opens the default browser; after signing in there the file
   exists, the card goes, and a task runs in the sandbox.
2. The Work account (`~/.claude-work`): the same from its row in the
   accounts list; the default account's file is untouched.
3. Cancelling in the browser, or closing it and waiting: the button comes
   back with `claude`'s own message (Ovra stops the sign-in after 10
   minutes).
4. If the browser does not open: `claude` printed its page in another
   form, or on another host; `log stream --predicate 'sender == "Sandbox"'`
   shows any refusal. (Found 2026-12-04: `open` inside the sandbox cannot
   reach Launch Services, so Ovra opens the page.)
5. Token refresh: after the login's access token expires (or with its
   `expiresAt` set in the past by hand), a sandboxed task still runs and
   the file has a new `expiresAt`.
6. The agent profile is unchanged: a task cannot listen on loopback
   (`nc -l 127.0.0.1 9999`) or run `open https://example.com`.
7. Once both accounts work, the sandbox goes on by default (`VERIFIED` in
   `crates/sandbox-macos/src/lib.rs`, after the rest of the checklist in
   `sandbox-macos.md`): a tightening, no question for the owner.
