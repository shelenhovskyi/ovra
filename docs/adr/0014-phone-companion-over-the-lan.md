# 0014. A phone companion over the LAN

- Status: accepted (owner, 2026-11-25, with the recommended option of every
  decision in `docs/research/mobile-companion.md`)
- Date: 2026-11-25

## Context

The owner wants to follow and steer agents from a phone on the home network:
see what runs, answer approvals, reply, stop, and keep the computer awake.
ADR 0003 keeps the core on loopback only. Vendor products (Claude Code
Remote Control, Codex, Cursor, Happy) relay through their own servers; Ovra
has none and keeps code on the person's computer.

## Decision

- A second listener, `crates/remote` (`ovra-remote`), serves a mobile PWA
  and a WebSocket for paired phones. It is **off by default**; the person
  turns it on in Settings > Phone. The choice is kept across restarts,
  and the listener turns itself off after 7 days with no paired phone
  connecting.
- It binds to **one private address** of this computer (RFC 1918, IPv6
  ULA, or `100.64.0.0/10` for Tailscale), never `0.0.0.0`, and refuses
  every other address. A connection from a public address is closed
  before TLS (2026-12-11; `docs/specs/companion.md`, section 3).
- **TLS only** for everything but the CA download. Ovra makes its own CA
  per install, limited by X.509 name constraints to this computer's
  private addresses, and a short-lived leaf certificate for the bound
  address. The phone installs the CA once. The CA certificate is served
  over plain HTTP on the same port only while a pairing window is open.
- **Pairing** by QR code: a single-use secret valid for 5 minutes, a
  non-extractable WebCrypto P-256 key made on the phone, and a click on
  the computer that sees the same short code. No bearer tokens: each
  WebSocket starts with a challenge the phone signs, and lasts at most
  15 minutes before it must sign again. Forgetting a device closes its
  connections at once. At most 5 devices.
- A phone connection is a **companion client**: the core keeps an explicit
  allowlist of the methods and events it may use and refuses everything
  else. Allowed: reading projects, agents, tasks and approvals; Allow or
  Deny one request; reply; interrupt and stop; the keep-awake mode;
  forgetting itself. Since ADR 0032 (owner, 2026-12-05) also: writing the
  Coordinator, which starts tasks for it never at Bypass; Keep without a
  commit or protected files, and its Undo; Approve plan. Since the
  amendment below also: Discard and its Undo; Always allow with the
  request's own rule, never for a key or with saved answers; what an open
  settings request or agreement on the task's board asks for, never Full
  access or Bypass; how much the Coordinator decides. Never: access
  levels other than so, starting agents any other way, terminals, files,
  policies, network lists, secrets, keys, pairing.
- **Push** (later step) goes through the browser vendor's push service,
  outbound only, with no content in the message.
- **Keep awake** is a `KeepAwake` service (`crates/power`) the core holds
  while agents work, off at every start.

## Consequences

- Ovra listens on the LAN while the companion is on; the desktop says so.
  A person on an untrusted network should leave it off.
- The CA download is the one unauthenticated step; an active attacker on
  the LAN during that minute could swap the certificate. Documented.
- The CA key is kept with Ovra's data in a protected path; agents in the
  sandbox cannot read it and cannot reach LAN addresses (netproxy).
- Transcripts and approvals carry tool inputs and results, so file
  contents an agent read or wrote reach the phone. Stripping them would
  protect little, since a phone may ask the agent to print a file; the
  phone gets no direct way to read files, diffs or terminals.
- Every answer from a phone goes to the audit log with the device name.
  Connects, pairings and forgets are logged by the daemon only for now:
  the audit log is per project, and an Ovra-wide entry needs its own
  protocol change (follow-up).
- `100.64.0.0/10` is also the carrier-grade NAT range. A computer that an
  ISP connects straight into that range would let the ISP's other
  customers reach the listener; the address picker shows the address, and
  pairing still needs the person's Allow.
- Code in `crates/remote`, the companion allowlist and the CA are security
  code: an independent reviewer checks them before they land.

## Amendment 2026-12-07: what is undone at the computer

The owner found the phone too limited for what its pairing already
protects: LAN only, a QR code with the computer's Allow, a signed key per
socket. The one risk left is someone holding the person's unlocked phone.
So the phone now does what the person can see and take back at the
computer: Discard (its copy keeps the work for Undo), Always allow with
the request's own narrow rule (a rule in Settings > Access > Rules; never
a key, never turning saved answers on), Apply or Agree on a settings
request or agreement, limited to exactly the changes an open question on
the task's board names and never Full access or Bypass
(`companion::checked`), and the Coordinator's Decides. Answers keep the
phone's name in the log, rules added included. Face ID / Touch ID as a
step-up for the wide steps would need WebAuthn, whose relying party must
be a domain; the phone talks to an IP address, so Full access, Bypass,
keys, project rules and network lists stay on the computer
(`docs/specs/companion.md`, "More from the phone").

## Amendment 2026-12-07: Change access from the phone

The owner approved (2026-12-07, list item 14, ADR 0032 item 21) one global
switch, **Change access from the phone**, off by default and turned on at
the computer only (Settings > Phone). With it on, a paired phone sets any
task's level, Full access and Bypass included, without an agent asking for
it, and applies a settings question that asks for them; a task the phone
starts through the Coordinator keeps the project's Bypass. Waiting
requests are still answered each on its own card, keys and the
computer's own cards stay on the computer, and a call Claude's check
stopped is still answered there.
