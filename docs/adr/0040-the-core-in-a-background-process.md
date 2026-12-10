# 0040. The core runs in a background process of its own

- Status: accepted (owner, 2026-12-10: item 11 of the
  modern-features list; 18:16 UTC accepted the remaining socket reach)
- Date: 2026-12-10
- Amends: ADR 0002 (the app no longer holds the core in its own process
  on macOS and Linux), ADR 0003 (a third entry to a core, the app's
  local socket, with its own access check), ADR 0016 (the remote
  `--core` socket code becomes shared)
- Spec: `docs/specs/background-core.md`

## Context

The Tauri app builds the core in its own process (`app/src/main.rs`,
`start`). Anything that ends that process ends every agent: a crash in
the window's code (WebKit, AppKit, a drop handler), a restart to load a
new build, and soon an update (item 10 of the same list). Work cut off
this way goes on at the next start (`go_on_after_restart`), but each
agent loses its turn, its background commands and its terminals, and a
long build starts over.

Ovra already runs a core without a window: headless mode (ADR 0003), and
on a remote machine a `--core` process that outlives its SSH client on a
Unix socket checked by peer uid (ADR 0016, `ssh-remotes.md` section 6).
The UI already talks to a core only through frames (ADR 0002).

## Decision

- On macOS and Linux the app's own executable, started with a hidden
  argument (`core_if_asked`, like the other helpers in `main`), runs the
  core in a detached process: its own session, stdin and stdout on
  `/dev/null`, stderr on `<app data>/core.log`. The same signed binary,
  so the keychain, notarization and the sandbox helper treat it as Ovra.
  The window process (the shell) keeps windows, menus, dialogs, drops,
  the tray and the SSH links, and nothing of the core.
- The shell reaches its core on one Unix socket, `<app data>/run/core.sock`
  (folder 0700, socket 0600), with the framing, hello, ping, quit and
  replace rules of the remote `--core`. One shell at a time; a new one
  replaces the old.
- Each side checks the other before reading a line: the peer's uid is
  ours, the peer runs our own executable path (Linux `/proc/<pid>/exe`,
  macOS through its audit token), and its arguments say it is the window
  or the core, not one of the binary's helper modes, some of which relay
  sockets. A process that connects and then execs Ovra's binary can
  still pass (the spec's residual risk). Sandboxed agents never reach
  the socket.
- Frames from the page pass through the shell as today (`ovra_call`);
  what the shell itself asks the core (copy a drop, the quit warning,
  extension screens) goes as `app` lines that only the shell writes and
  the page can never send.
- The core ends when the person quits Ovra (after the quit question as
  today), on logout or shutdown, or when no shell is attached and nothing
  runs for 15 minutes. A window that crashes is started again by the
  core; a window that restarts or reloads attaches again and finds every
  agent still working.
- Updates install only while no agent works, so an old core never runs
  next to a new bundle. A shell of another build replaces an idle core
  at once; a working one (dev builds only) waits for the person's press.
- Windows, a translocated macOS app and a Linux AppImage keep the core in
  the app's process.
- The owner accepts that an unsandboxed process of the person
  that sets out to pass the check (library injection into an Ovra binary
  it starts) can drive the core, as ADR 0016's 2026-12-07 amendment
  accepted on remote machines. Signed releases close this on macOS with
  a keychain secret per core.

## Consequences

- A restart or crash of the window no longer stops agents, and an
  update waits for them; only the person's Quit (after the question as
  today) or a crash of the core itself stops them.
- A new long-running process holds the project database and the agents;
  the second launch's single-instance rule now also has to hold for the
  core (the data-folder lock `--core` takes).
- The app gains a socket. Today an unsandboxed agent can edit Ovra's
  data folder but cannot drive a running core; through the socket, after
  passing the check by injection, it could answer its own approvals or
  turn on Bypass. On a Mac with the sandbox off (the default) that is
  every agent at Auto. Until signed releases add the keychain secret,
  only Claude's own classifier stands in the way, as on remote machines.
- The app's service wiring moves from `start` into the core process
  code; `start` keeps only the shell's own state.
- The crash report (item 1) covers two processes: the core writes its
  own report next to `core.log`.
