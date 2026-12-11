# Phone companion

Status: approved by the owner on 2026-11-25 (recommended options of
`docs/research/mobile-companion.md`, section 6). Architecture: ADR 0014.
Security code: every step that touches the listener, pairing, the CA or the
companion allowlist gets an independent security review before it lands.

## Steps

Each lands on its own, in this order.

1. **Keep awake** (`power.*`, `crates/power`): done first, no network.
2. **Companion clients in the core**: a client role and the allowlist.
3. **`crates/remote`**: listener, CA and leaf certificates, pairing,
   device keys, revoke; `remote.*` methods for the desktop.
4. **Settings > Phone** in the desktop UI: switch, QR code, pairing
   prompt, devices.
5. **`ui/src/mobile`**: the PWA.
6. **Web Push** without content.

## 1. Keep awake

`power.get`, `power.set_mode { mode }` (`off`, `while_agents_work`,
`always`), event `power.changed`. Every start is `off`. The core holds the
`KeepAwake` service while the mode is `always`, or while any session is
queued, preparing, starting, working or waiting for approval in
`while_agents_work`. Only idle system sleep is held off. A system that
cannot hold reports `problem` and keeps the mode. UI: a switch in the
Agents panel header (`off` and `while_agents_work`), all three modes in
Settings > Claude.

## 2. Companion clients

- `Core::connect_phone(device)` returns a `Client` whose requests go
  through `companion::allows(&Request)`; its transport skips events for
  which `Client::shows` (`companion::shows`) is false. Anything not listed
  answers `forbidden` ("this is not available from a phone"). `device` is
  the name kept at pairing, never one the phone sends later.
- The matches name every method of the domains a phone may use, so a new
  method there does not compile until someone decides; other domains are
  refused whole.
- Allowed requests: `info.get`, `projects.list`, `projects.shown`, `agents.list`,
  `agents.transcript`, `agents.capacity`, `agents.limit`,
  `permissions.pending`, `permissions.answer` (allow or deny, never with
  `always`), `agents.send`, `agents.interrupt`, `agents.stop`,
  `orchestration.list`, `review.list`, `power.get`, `power.set_mode`,
  `board.list` and `board.answer` (questions for the person, a reply;
  `docs/specs/deferred-questions.md`). Never `board.post` or the
  30-minute switch.
- Shown events: `info.ready`, `info.resync`, `agents.status`,
  `agents.message`, `agents.limit_changed`, `agents.billing`,
  `agents.sandbox`, `permissions.requested`, `permissions.resolved`,
  `orchestration.changed`, `review.changed`, `board.changed`,
  `power.changed`, `projects.shown`. Never
  `terminals.*`, `fs.*`, `lsp.*`, `search.*`, `secrets.*`, `browser.*`,
  `remote.*`, text deltas, `orchestration.show`.
- Answers from a phone, and what its interrupts refuse, go to the audit
  log as `DecidedBy::Phone { device }`; a board answer's entry carries
  `phone: device`.

## 3. `crates/remote`

**Listener.** `RemoteAccess` service (trait in `services.rs`, fake in
`fakes.rs`), started by the core when the person turns it on. Binds to the
chosen private address and a port kept in the data directory (picked once
from 49152 to 65535). Each connection's first byte decides: TLS
(`0x16`) goes to rustls, anything else gets plain HTTP that only answers
`GET /ca.crt` (and `/ca.mobileconfig` for iOS) while a pairing window is
open, and otherwise redirects to `https://`.

**Where a connection comes from** (2026-12-11). One table in `crates/remote/src/net.rs` says which kind of
network an address is on: this computer, the local network (RFC 1918,
IPv6 unique-local), the same link (`169.254/16`, `fe80::/10`), the
person's tailnet (`100.64/10`, `fd7a:115c:a1e0::/48`) or the public
internet (anything else; IPv4 carried in IPv6 counts as itself). The
listener binds only a local-network or tailnet address, the CA's name
constraints are those same ranges, and a connection whose source address
is public is closed at once, before TLS. This goes by the source address
only: a router that rewrites it on a forwarded port, or a tunnel run on
this computer (ssh -R, a tunnel app), looks local and gets in; pairing and
the signed handshake still guard those. `100.64/10` is also the range
providers use for carrier-grade NAT, so on a computer with such an
address and no Tailscale, other customers of that provider count as the
tailnet (known limit).

**Certificates.** `rcgen`: an EC P-256 CA, 10 years, name-constrained to
`iPAddress` ranges of private networks and to `<host>.local`. Its key is
kept in the keychain through `Secrets` when available, else in
`<data>/remote/ca.key` with mode 0600; `<data>/remote` is a protected
path. Leaf: 30 days, SAN = bound address and `<host>.local`, renewed when
it has under 10 days or the address changes.

**HTTPS routes.**

- `GET /` and assets: the mobile build (`ui/dist/mobile`), strict CSP
  (`default-src 'self'; connect-src 'self' wss://<host>:<port>`).
- `POST /pair` `{secret, key, name}`: `key` is the phone's P-256 public
  key (SPKI, base64url). Checks the secret in constant time, spends it,
  emits `remote.pairing` with a 4-digit code
  (`SHA-256(secret || key)` mod 10000) and waits up to 2 minutes for the
  person. Answers `{device, code}` or `403`.
- `GET /ws`: `Origin` must be `https://<host>:<port>`, `Host` must match.
  The server sends `{"challenge": <32 random bytes, base64url>}`; the
  phone answers `{"device", "signature"}`, an ECDSA P-256 / SHA-256
  signature over `ovra-companion-v1\n<origin>\n<challenge>`. Then frames
  as in `crates/transport`, through a companion client. The server closes
  the socket after 15 minutes; the phone reconnects and signs again.
- Never stuck reconnecting (2026-12-11, from Orca's findings: a phone's
  socket stays "open" for about half a minute after its network went
  away). The phone checks its link whenever the app comes back on screen
  or from the back-forward cache, the network returns, and every 25 s
  while shown: a link that is not open is replaced at once, with the
  retry delay reset; an open one must answer `phone.ping` within 4 s, or
  it is dropped and replaced (`Link.restart`, `ui/src/lib/transport.ts`;
  the dropped socket is never heard from again). After the new socket
  opens the app reads everything again. "Not connected. Tap to try now"
  and Try again do the same check by hand.
- Rate limits: 10 pairing attempts and 30 handshakes a minute per address.

**Desktop methods (`remote.*`).** `remote.status`, `remote.enable
{address?}`, `remote.disable`, `remote.start_pairing` (returns the URL for
the QR code; 5 minutes), `remote.answer_pairing {id, allow}`,
`remote.devices`, `remote.forget {device}`; events `remote.changed`,
`remote.pairing_request`, `remote.pairing_closed` and
`remote.certificate_trusted` (the certificate page reached HTTPS during
the window, so that phone trusts it; once per window). Devices: id, name, public key, paired at, last seen; at
most 5; not seen for 30 days are forgotten.

## 4. Settings > Phone

A switch ("Phone access on this network"), the address it listens on,
**Pair a phone**: first a QR code for the certificate page
(`http://<address>/phone`, plain HTTP, only while a code is open). The
page offers the download, says how to trust it (on an iPhone: install the
profile, then General > About > Certificate Trust Settings) and asks
`https://<address>/api/trusted` every two seconds; once that answers, the
phone trusts Ovra, the page says to scan the next code, and the pane
moves on to the pairing QR code by itself (`remote.certificate_trusted`).
A phone that already trusts Ovra moves it on at once. Any device that
reaches HTTPS moves it on, which only changes this pane; "Already set up"
moves on by hand and "New phone?" goes back. the pairing prompt ("iPhone wants to control Ovra. Code
4821. Allow / Deny"), the device list with Forget. While the listener is
on, the title bar shows a small "Phone access on" item.

## 5. Mobile PWA

`ui/src/mobile/` is its own Vite entry with its own manifest and service
worker, reusing `lib/transport.ts`, `lib/protocol/` and Focus's view model
(`ui/src/focus/model.ts`, `away.svelte.ts`; `docs/specs/focus-mode.md`). Screens: Home
(Needs you, Ready for review, Working, keep-awake switch), Approval (Allow, Deny with
reasons, armed after 500 ms), Agent (compact transcript, reply, Stop),
Task (workers, Keep and its Undo, Approve plan), Coordinator (the
project's conversation, a box to tell it something, Start or Not now on a
task it proposed; a task it starts from the phone runs at the project's
level, but never at Bypass: Auto then, unless the person turned on
Change access from the phone; ADR 0032), Computer (keep awake, agents against the cap, Stop all tasks,
notifications and quiet hours, Forget this phone).
From the phone the Coordinator box takes plain text only: the task gets
the project's level (capped as above) and account. The phone may ask for a
level (its "Ask first" button asks for Ask first); the task gets the lower
of that and the capped level, so a phone can make a task ask more, never
less (`companion::lower`). Start on a proposal takes the capped level, as
on the computer, where the box's choices are not kept for a proposal
either. Stop all tasks is `agents.stop` for each session that works or
waits, which the phone could already do one by one. A phone message that asks the Coordinator to go on with stopped
work continues each session at its own level, Bypass included, as on the
computer (ADR 0032, item 17): the person gave that level at the computer,
and going on raises nothing. The Coordinator's own follow-up after a
report does the same. A one-agent task whose copy is gone starts again
from a phone message capped like any other phone task. e2e on a phone viewport against
headless mode with a fake device key.

Done (2026-11-26): `mobile.html` and `ui/src/mobile`, `ui/public/sw.js`
and `mobile.webmanifest`. The phone's own requests are answered by the
listener and never reach the core, so they live in `crates/remote`
(`src/phone.rs`) and `ui/src/mobile/phone.svelte.ts`, not in the protocol:
`phone.forget` (this device only, then the socket closes), `phone.ping`
(`null` at once: the liveness check), `phone.push_key`
(`{key}`, the VAPID public key), `phone.push_subscribe {subscription |
null}` and `phone.quiet {quiet?}` (quiet hours, section 6). After an answer the phone shows the same agent's next request,
never another agent's. Home does not use Focus's view model yet
(follow-up).

With the computer off (owner, 2026-12-10): the app registers its service
worker on every load, which keeps the app's own static files (the page,
`/assets/`, icons, manifest; never `/api` or the socket). A page load waits
3 s for the computer, then opens the kept copy; files the new page no
longer names are dropped. Until the computer answers once, the app shows
"Can't reach your computer", when it was last reached and Try again; the
transport keeps trying underneath and the app opens by itself once it
answers.

The phone lists what the computer's window lists (owner, 2026-12-07): the
window tells the core its project blocks and the tasks it archived
(`projects.set_shown`, sent after its blocks come back, on each change and
after a reconnect; kept in memory only), and the phone reads them
(`projects.shown`, request and event). Tasks shows only those projects, in
the window's order, without archived tasks; an agent that waits for a
permission shows wherever it is, as the window asks for those from every
project. Rows carry no state word (the glyph says it, the label names it),
a line only when there is something to add, and finished tasks that wait
for nothing fold into each project's "N done". Before a window said
anything every project shows. One value for the whole core: with two
windows open (the app and a headless tab) the last to change wins, and a
closed window's value stays until the core restarts; the app has one
window.

## 6. Web Push

VAPID keys per install; subscriptions stored per device; messages carry
only a kind ("approval", "review", "failed", "question"), an opaque id and
the kinds already handled, encrypted per RFC 8291. Opt-in from a tap on the phone.

Done (2026-11-26): `crates/remote/src/push`. Endpoints only on
`fcm.googleapis.com`, `*.push.apple.com`, `*.push.services.mozilla.com`
and `*.notify.windows.com`, https on the default port. Only to paired
phones that are not connected; one push per kind per 30 s and 30 an hour
per phone. `approval` comes from `permissions.requested`, `failed` from
a session that failed, `question` from a board question to the person,
and `review` from `review.requested`, which the core emits once per
`request_review` (never from `review.changed`, which comes for every file
change, Keep and Discard too). Home lists that work
under Ready for review; its task screen has Keep.

Only while the person is away (2026-12-11, from Orca): nothing pushes
while the person uses the computer (a key press or pointer move in the
last 2 minutes, and the screen not locked; `Presence`, implemented in
`ovra-power` with `ioreg` on macOS, `GetLastInputInfo` on Windows and
logind's idle and lock hints for a local graphical session on Linux; read
every 15 s off the push loop). A request or question that comes then is
owed and pushed once they are away, if it still waits; a review or a
failure they saw there is not pushed later. Quiet hours owe everything
the same way, so what a night held goes only once the person is away
too, and nothing answered meanwhile. A phone opened since is owed
nothing. Where the system cannot tell (an ssh or text session, an
unknown system), every push goes. What waits is read from the core at
the start and after missed events (`info.resync`), so a request from
before keeps its notification. Each push also names the kinds with nothing left
waiting (`handled`: approvals once every request was answered, questions
once no board lists one for the person), and the service worker closes
their notifications before it shows the new one; the app, once on screen,
closes them all. A browser must show every push, so a handled request
cannot take its notification back by itself: it goes with the next push
or when the app opens.

Quiet hours (2026-12-06): a phone keeps a nightly window without pushes
on the computer, per device, with `phone.quiet {quiet: {from, to, offset}
| null}` (minutes after the phone's midnight, and its minutes east of
UTC; without `quiet` it answers the window kept). The computer holds
them because a browser must show every push it gets, so silence has to
start at the sender. The phone sends its offset again whenever it loads,
so the window follows a new time zone or summer time. In the window no
push goes; once it ends, one push says what came first, unless the phone
was opened since or is open now.

Home Screen: on an iPhone, push works only in the Home Screen app, and
that app keeps its own storage, apart from Safari's, so a pairing made in
Safari does not carry over, and iOS does not reliably copy cookies
into it either (the owner's iPhone did not, 2026-12-10). So Safari on an
iPhone leaves the secret on the computer (`POST /api/handoff`, only the
current secret of an open window) for its own address, and says to add
Ovra to the Home Screen; the app, when it has no key, asks
`GET /api/handoff` once and gets the secret only from that same address,
once. Then the normal pairing runs: same single-use secret, same four
digits and Allow on the computer. Pairing spends the hand-off; a GET
another site sends (`Sec-Fetch-Site` not `same-origin`) is refused, so it
cannot use it up. What is left: anyone who reaches the computer from the
phone's address in those minutes can take the secret (another device
behind the same NAT, a host spoofing the address on the LAN, a native app
on the phone with Local Network access); the four-digit compare and Allow
on the computer remain the guard. A fallback:
the app takes a pasted link of the code, and says why one is refused (not a link, another address, no code). Android shares one storage between Chrome and the
installed app.

More from the phone (2026-12-07, owner): the protections above (LAN
only, QR pairing with the computer's Allow, a signed key per socket) leave
one real risk, someone with the person's unlocked phone, so the phone now
does what is undone at the computer and keeps on the computer only what
is wide and hard to take back:

- **Discard** and its Undo (`review.reject`, `review.undo_reject`): a copy
  keeps the dropped work for its Undo.
- **Always allow** with the request's own narrow rule (`permissions.answer`
  with `always`, `prefix` too), recorded as the phone's in the log. Never
  for a key (`UseKey`), never with `saved_answers` (it changes what every
  rule of the project means), never for a draft extension's card.
- **A settings request or an agreement**, Apply or Agree, but only the
  changes an open question for the person on the task's board names
  (`companion::checked`, `board::person_asked`): the task's level up to
  Auto (never Bypass, nor Auto where `capped` lowers it), a
  folder (`agents.grant`, reading where reading was asked), a site in the
  task's browser alone (`browser.allow_site`), an agreed Ovra tool or push
  (`agents.agree`), model, effort, agents at once. A request that holds
  anything else (a project rule, the level of new tasks, the project's
  network list, a dev server, a call Claude's check stopped)
  waits for the computer as before. `agents.revoke` only narrows a task.
- **Decides** for the Coordinator (`coordinator.set_decides`), a select
  beside the project's name: it never changes access (ADR 0028).

Face ID / Touch ID before the wide steps was considered and is not built:
a passkey's relying party must be a domain, and the phone reaches the
computer at a private IP address (the owner chose the certificate and one
QR over an Ovra DNS name, 2026-12-06). Bypass, keys and Keep
with protected files or a commit stay on the computer.

**Change access from the phone** (owner, 2026-12-07; ADR 0014 amendment):
one global switch, off by default, turned on only at the computer in
Settings > Phone. With it on, a task's screen on the phone has an access
select (`agents.set_access`, any level the machine gives, asked for or
not, never with waiting requests), Apply works on a settings question
that asks for Bypass, and a task the Coordinator starts
from the phone keeps the project's Bypass. Keys, the computer's own
cards, a call Claude's check stopped, project rules and the switch itself
stay on the computer. The phone reads the switch with
`agents.access_switches`.

## Not in this spec

Access levels other than through an agent's settings request, starting
agents other than through the Coordinator, the Coordinator's other
settings, Keep with a commit or protected files, use away from home other
than through the person's own Tailscale.
