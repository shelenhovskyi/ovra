# 0016. Remote machines over the person's own SSH

- Status: accepted (owner, 2026-11-27, spec approved as written with a
  limit of agents per machine; staying on and installing approved
  2026-11-28)
- Date: 2026-11-27
- Amends: ADR 0003 (a second, tokenless entry, `ovra-daemon --stdio`,
  whose authentication is the remote machine's sshd)
- Amended by: ADR 0040 (the core runs in a background process of its own)

## Context

The owner wants agents to run on another machine, such as a powerful
server, while Ovra on the laptop shows and steers them. ADR 0002 keeps all
logic in the core and makes the UI a replaceable layer over one frame
protocol; headless mode (ADR 0003) already runs a whole core without a
window. ADR 0006 keeps Claude credentials in Claude Code's own flow, and
ADR 0010 uses the person's own `gh` for GitHub. The sandbox (phase 4) and
the netproxy are built for Linux first.

Two shapes were considered:

- **Agent only on the remote machine**: the local core starts
  `ssh host claude -p …`. Files, git, worktrees, the sandbox and the
  netproxy would be on the laptop while the agent edits files elsewhere, so
  every service would need a remote twin. Rejected.
- **The whole core on the remote machine** (the model of VS Code Remote
  SSH): the laptop is only a window. Every service, the sandbox and the
  netproxy run next to the files. Chosen.

## Decision

- The remote machine runs `ovra-daemon --stdio`: one client, frames as JSON
  lines over stdin and stdout, no listener, no served UI, no phone
  companion, no opener. Remote agents require the sandbox to be available.
- The laptop reaches it only through the person's own OpenSSH `ssh`, with a
  fixed command line that turns off agent, X11, port and tunnel forwarding,
  shared masters and local commands, checked again with `ssh -G` before
  each connection. Host key checks cannot be widened by the person's config
  (`KnownHostsCommand`, SSHFP and GSSAPI key exchange are off). SSH
  authentication is the only authentication. Ovra never sees passwords,
  passphrases or private keys, and never forwards the SSH agent or
  Kerberos tickets.
- Host keys are pinned per machine in Ovra's own `known_hosts` file. First
  trust stays with OpenSSH: Ovra copies keys the person's own
  `known_hosts` already has, after showing their fingerprints, and never
  accepts a key itself. A changed key refuses the connection.
- Every frame from a remote machine is untrusted. Each remote machine
  opens in its own window with Ovra's local UI assets, its own webview
  storage, a capability that reaches no local files, and an "on <name>"
  bar the app draws. The app routes calls and events by window label, and
  checks links and notifications itself. A frame bridge in `crates/ssh`
  checks and caps every frame.
- The headless daemon gets the bridge only in e2e builds, so the headless
  token gives no reach to the person's machines.
- Claude, `gh` and keys are signed in or set up on the remote machine
  itself. Nothing of the laptop's credentials, keys (secrets) or Claude
  login goes there.
- Both sides run the same Ovra build. The person installs `ovra-daemon`
  on the remote machine, or asks the laptop to copy its own build there
  over the same SSH line, checked against a hash fixed at build time
  (amended 2026-11-28, owner approved).
- The remote core outlives the connection (amended 2026-11-28, owner
  approved): `ssh` runs `ovra-daemon --attach`, which relays to a
  `--core` process on a Unix socket in the 0700 data directory, checked
  by peer uid. One client at a time; a new one replaces the old. Agents
  keep running while the laptop is away, but nothing new starts there
  (schedules run only while a client is attached), and the core ends when
  the person stops it or after a quiet while with nothing running.

## Consequences

- One new crate, `crates/ssh` (security code), a `RemoteHosts` service
  trait and an `ssh.*` protocol domain on the laptop's core only.
- Remote machines must be Linux with a working sandbox in v1.
- When the connection drops, or no frame arrives for 60 s, the laptop
  detaches and the remote agents keep working; a machine that ends a
  user's processes at logout stops them instead (they stay resumable).
- The remote machine has a long-running process with a local socket, so
  the sandbox must keep agents away from Ovra's data directory there too.
- Agent limits, billing and the `ANTHROPIC_API_KEY` warning are per
  machine, so with several machines the person can run one limit's worth
  on each.
- The person's `~/.ssh/config` still applies for host names, users, ports,
  identities and jump hosts; a `ProxyCommand` there runs as they set it.
- Whoever controls the remote account controls the agents there, as with
  any SSH login. A machine trusted at first use is trusted.
- The threat model is in `docs/specs/ssh-remotes.md`.

## Amendment 2026-12-07: Auto on a remote machine

The owner approved (2026-12-07, list item 4, ADR 0032 item 18) giving a
remote machine what the person's own computer gives by default:

- Tasks there run up to **Auto** (`Core::level_cap`): Claude's auto mode
  outside the sandbox, Ovra's switches and exact path checks still asking,
  as on the computer. Full access and Bypass need the machine's own
  **Bypass on this machine** switch (Settings > Access in its window,
  kept in that machine's settings). Turning it off brings each task above
  Auto down to Auto at once, and every Bypass shortcut reads the switch
  at each use.
- A machine without a working sandbox still runs no agent, at any level,
  until its **Run without a sandbox** switch is on; then Edit files and
  Work alone read as Auto there, as on a Mac with the sandbox off.
  Research sessions, language servers and dev servers still need the
  sandbox.
- What this accepts: an agent at Auto runs as the person on that machine,
  outside the sandbox, so the core's socket (`run/core.sock`, checked by
  uid only) is within its reach, as the person's own terminals are. Only
  Claude's classifier and Ovra's path checks stand between it and its own
  oversight, the same as at Auto on the person's computer. So "Bypass on
  this machine" holds against the phone and other clients, not against
  an Auto agent on that machine: through the socket it could turn the
  switch on itself.
- "Run without a sandbox" turned off stops every agent running there.
