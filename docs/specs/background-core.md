# The core in a background process

Status: accepted 2026-12-10. The owner took item 11 of the
modern-features list ("agents live on while the window restarts and
updates", an architecture change) and accepted the remaining socket
reach under Security (18:16 UTC). ADR 0040. Reviewed once by the
reviewer agent (approve with changes, all taken in this text).

## Why

Today the core lives inside the window's process. When that process ends,
every agent ends with it: a crash in WebKit or a drop handler, a restart
for a new build, and with the updater (item 10) every update. Ovra then
continues the cut-off work at the next start, but each agent loses its
turn, its background commands, its terminals and its long runs.

After this change the window can crash, reload or restart while agents
keep working, and an update never stops a working agent.

## How the person sees it

- Ovra opens as today. A window that crashed opens again by itself with
  every task as it was, agents still working, nothing "cut off".
- Quit (Cmd+Q, closing the last window where that quits) works as today:
  nothing running, it quits at once; agents working, the same question,
  and Quit stops them (they go on at the next start, as now).
- An update installs and restarts Ovra only while no agent works; with
  agents working it waits for them (item 10 owns those words). A working
  agent is never stopped by an update.

Nothing in Settings: no switch, no new word in the UI.

## The pieces

### The core process (`core_if_asked`)

- `main` checks a hidden argument first, as it does for the sandbox
  helper and the pod init: `ovra --core <data dir>` runs the core and
  never opens a window. Same executable, so the keychain, Gatekeeper and
  the sandbox helper treat it as Ovra, and nothing new is shipped.
- The service wiring now in `start` (`app/src/main.rs`) moves into
  `app/src/core_main.rs`, which builds the `Core` as today plus
  `go_on_after_restart`, phone access (its mobile files come from the
  same embedded assets: `tauri::generate_context!` runs once in `main`
  and its assets go to either path), tunnels, and the pods' folder
  cleanup on exit.
- The data-folder lock (`core.lock`, held until the process ends, with
  the holder's pid written in it) makes a second core on the same data
  exit at once with `EXIT_BUSY`. Step 3 makes the window's in-process
  fallback take the same lock.
- Started by the shell: its own process group (as the remote `--core`;
  the core ends on SIGHUP anyway), stdin and stdout on
  `/dev/null`, stderr on `<data>/core.log` (cut to 1 MiB, as remote),
  working folder `$HOME`, the shell's environment.
- **Ending.** On `{"quit":{}}` from the shell (sent only for the
  person's Quit) and on SIGTERM/SIGHUP (logout, shutdown): it closes its
  listener first, then stops as a quit does today (sessions marked
  interrupted, resumable). Also when no shell is attached and nothing
  runs for 15 minutes. "Runs" is `runs_anything` plus long runs; open
  public tunnels and a paired phone do not keep a core alone, and both
  close when it ends.
- **While no shell is attached** (a crashed window): agents, long runs,
  terminals, dev servers, tunnels and phone access go on; schedules pause
  (`set_attended(false)`, as remote). Approvals wait, as they do when the
  person is away, and the core reopens the window (below).

### Where it does not run

The core stays in the app's process, as today, on:

- Windows, until its own step (a named pipe whose DACL allows only the
  user, plus the same checks);
- a macOS app run from a translocated path (`/private/var/folders/...
  /AppTranslocation/`) or a Linux AppImage (`APPIMAGE` set): their
  binary path changes each launch or vanishes when the runtime exits.

### The socket

The remote `--core` code (`crates/daemon/src/attach.rs`) moves into a
module both the daemon and the app use, and gains macOS. Where it lives
(a module of `ovra-transport` or of the daemon reused by the app) is
decided in step 1 by `scripts/crate-graph.json`: if it needs a new edge,
that is asked first.

- `<data>/run/core.sock`: `<data>` and `run/` opened with
  `O_NOFOLLOW|O_DIRECTORY`, owner checked with `fstat`, made 0700 on the
  descriptor; a leftover socket is removed only by the lock holder and
  only when `lstat` says it is a socket; bound with umask 077, then 0600.
  Linux keeps binding through `/proc/self/fd/<n>/core.sock`; macOS, which
  has no `/proc`, binds the full path after the folder checks (a path
  over 104 bytes keeps the core in the app's process).
- Framing, hello, ping (the shell pings, as `IDLE` is 60 s), `quit`,
  `replaced`, the 16 MiB line cap and the in-flight cap are the remote
  `--core`'s (`ovra_transport::stdio`). `Hello` gains `build`: the
  executable the process started from (device, inode, change time),
  taken once at start, so a rebuild or an update is another build even
  on one commit. A remote machine's build id is dropped by the laptop.
- **Who may connect.** The core checks each connection before writing
  its hello; the shell checks the core before writing a line
  (`local::check`):
  - the peer's uid is ours (`peer_cred`);
  - the peer's executable is our own path (a trailing ` (deleted)` after
    an update counts as the same path). macOS reads it through the
    peer's audit token (`LOCAL_PEERTOKEN`, `proc_pidpath_audittoken`)
    and checks the token again after reading the arguments, so an exec
    between the two is refused. Linux reads `/proc/<pid>/exe`;
  - its arguments say what it runs as, read whole with the program's
    name (macOS cannot tell an empty name from padding): the window has
    no flag but its own (`--at-login`); the core has `--ovra-core` as its
    first argument and no other flag. Every helper mode of the binary starts with an `--ovra-*`
    flag, and some of them relay sockets (the MCP bridge, the sandbox
    bridges), so none of them passes as the window;
  - otherwise the connection is closed unread.
- One shell at a time, replaced by a newer one. The core takes `app`
  lines and `quit` only from the client that took over (its first line
  sent). The phone companion and the remote SSH bridge are not clients
  of this socket.

### The shell

- `start` keeps the shell's own state (mailboxes, drops, screens'
  windows, tray, remote windows, notices) and opens a `CoreLink`
  (`app/src/core_link.rs`): connect; on `ENOENT`/`ECONNREFUSED` start
  `ovra --core` and retry for up to 10 s; check the peer; read the hello.
  A lock held by a core the shell cannot check (another path, another
  build that does not answer) is not a dead end: the window says why,
  with one press, "Stop the other Ovra", which ends the lock holder's
  pid after checking its uid, and starts again.
- `ovra_call` sends the page's frame over the link and waits for the
  reply by id, as the remote bridge does (`app/src/remote.rs`); events
  go to the `main` mailbox as today. The page's frame is parsed as a
  request frame and written again by the shell, so a page can never
  write a raw line (`quit`, `app`).
- **App lines.** What the shell itself asks the core goes as
  `{"app": {"id": n, "call": ...}}`, written only by the shell; a page
  frame carrying `app` is refused:
  - `drop` {paths}: the core keeps a drop's paths and answers their id,
    which the page gets; `import_drop` {drop_id, project, target_dir,
    clash} copies it (`FsIndex::import_drop`, `person_changed`,
    `attachments_folder`), so no line names a path to copy from;
  - `project_root` {project}, for `files_out` (dragging files out), so
    the shell never opens the store;
  - `quit_warning`, for the Quit question; `quit_when_idle`, for
    updates (below);
  - the extension screens: `screen_open`, `screen_ready`,
    `screen_writes`, `close_screen`, `screens_gone`, and `serve_screen`
    for each file of a screen (async in the scheme handler, which
    Tauri allows, its body in base64), and `set_screens` after the
    engine check;
  - `security_test` uses the link like the window.
- **SSH.** The core owns the hosts and pins (`ssh.*`, `OpenSsh` in the
  core); the shell's remote windows keep their own `OpenSsh` for the
  links only and read hosts and pins through the link, so one process
  writes those files.
- **The link drops** without a quit: the shell starts a new core and
  attaches again, at most twice in a minute, then says "Ovra's core
  stopped" with Copy report (item 1's words) and quits. Calls in flight
  answer `unavailable`; the page gets `info.resync`.
- **The shell drops** without a quit (a crash): the core starts the app
  again (`open -a` the bundle on macOS, the executable on Linux), at
  most once a minute, so approvals do not wait unseen. A restart for an
  update tells the core first (`app` line `restarting`), so it does not.
- **Quit.** The person's Quit asks as today (`quit_warning` over the
  link); on Quit the shell sends `quit`, waits up to 10 s for the link
  to close, and exits.

### Another build

- Same `build`: attach.
- Another build, core idle (`quit_warning` is none): send `quit`, wait
  for the lock (as `--attach --restart`, up to 30 s), start its own core.
- Another build, core working: this happens only with dev builds,
  because updates install only while nothing runs. Until the line below
  is built (with step 4), the window uses that core as it is and says so
  in its log. The window shows one
  line, "Ovra was rebuilt while agents work", with "Restart when they
  finish" (the core gets `quit_when_idle` and ends once nothing runs; the
  shell then starts its own core and reloads) and "Stop them and
  restart". Until then the page cannot speak to the core and shows
  nothing else.
- **For the updater (item 10):** download any time; install and restart
  only when `CoreLink::idle()` (the core's `quit_warning` is none) and
  the person said yes or chose automatic updates. With agents working,
  the updater asks `quit_when_idle`-style for a wake: the core sends
  `{"app":{"idle":{}}}` once nothing runs, and the updater installs then.
  It restarts with `core_link::restart_for_update(app)`: tells the core
  `restarting` and sends no `quit`; the new shell finds an idle core of
  another build and replaces it. So an old core never runs next to a new
  bundle's helpers (sandbox helper, pod init, code worker, MCP bridge,
  Claude hook), and window commands and mailbox messages need no
  compatibility across builds.

## Security

- The socket is a new door to the core on the person's computer. The
  folder and socket modes keep other users out; the peer check keeps out
  plain clients (`nc`, a script), sandboxed agents (Linux hides `<data>`;
  the macOS profile denies outbound Unix sockets outside the session's
  own; attack tests cover both).
- **Plainly, on both systems:** a script that connects, forks a child
  to keep the socket, then execs Ovra's binary as a window passes the
  check, and so would a reused pid. The check reads the peer process as
  it is when the core looks, not as it was at connect (macOS's audit
  token too, as far as the reviewer could tell). That is the uid trust
  a remote machine's core has (ADR 0016), which the owner's answer
  ("as on remote machines") covers; the owner was told it reaches this
  far. A macOS attack test for it comes with step 3.
- The macOS app needs macOS 11 or later for `proc_pidpath_audittoken`;
  step 3 sets `minimumSystemVersion` to 11.0 when the app links this.
- **What remains, plainly.** An unsandboxed process of the person that
  sets out to pass the check can: on Linux by `LD_PRELOAD` or `ptrace`
  on an Ovra binary it starts, or a user-owned binary it replaces; on
  macOS with today's ad-hoc signed builds by `DYLD_INSERT_LIBRARIES`
  into an Ovra binary it starts. Through the socket it could then answer
  its own approvals, turn on Bypass, start agents or push with the
  person's `gh`. Today such a process can edit Ovra's data folder but
  cannot drive a running core. On a Mac the sandbox is off by default,
  so this covers agents at Auto there. This is the trust ADR 0016's
  2026-12-07 amendment accepted for remote machines; here it needs the
  owner's yes.
- **When releases are signed** (item 10's Developer ID, hardened runtime
  without `allow-dyld-environment-variables`,
  `disable-library-validation` or `get-task-allow`): injection into
  Ovra's binary stops working on macOS, and the core adds a secret per
  core in a keychain item whose access list is Ovra's designated
  requirement. A new shell reads it without a prompt; `security` run by
  an agent gets the system's prompt. That makes the door closed to
  agents on a Mac.
- No TCP, no capability or CSP change: the page's origin stays
  `tauri://localhost`.
- Security code: the socket module, the peer checks, the MCP bridge
  change, `core_link.rs`, `core_main.rs`. Each step that touches them
  needs the reviewer agent's verdict.

## Steps

Each under about 400 changed lines, each landing on its own.

1. **Socket module**: folders, bind, connect, peer checks for Linux and
   macOS, serve one client with replace; the daemon's `--core` and
   `--attach` use it (no behaviour change there). Tests on Linux with
   real sockets; the macOS argument parser is tested everywhere.
2. **Core process, not yet used**: `core_if_asked`, `core_main.rs` (the
   wiring moved out of `start`, still also used in-process), hello
   `build`, SIGTERM as quit, listener closed first.
3. **The link**: `CoreLink`, `ovra_call` and events over it, the link
   dropping (restart the core, resync), another build (idle replace, the
   dev-build line), Quit; macOS and Linux switch over. App lines for the
   quit warning only; drops, screens and files-out still need step 4,
   so this step lands together with it if they are not ready.
4. **App lines**: drops, `files_out`, screens, SSH hosts through the
   core, the core reopening a crashed window.
5. **Updater hooks** for item 10: `idle()`, the idle wake,
   `restart_for_update`.
6. **Keychain secret** once releases are signed.
7. **Windows**: named pipe.

Step 3 switches Linux over first; macOS follows once these are
checked on the owner's Mac (Remote Control) with the real switch: a
`setsid` child survives the app's quit and Force Quit; the keychain
answers the background process without a prompt; TCC still credits
Ovra for the core's agents (files in Documents, notifications).

## Tests

- Socket module: folder and socket made private, a leftover non-socket
  refused, another uid refused, another executable refused, replace,
  `quit` and `app` lines only from the client that took over, a helper
  mode of Ovra's binary refused as the window.
- `ovra-core`: `quit_when_idle` and the idle wake fire only once nothing
  runs, long runs counted (fake agent, fake long runs).
- App: reply matching, resync on reconnect and the build rules with a
  fake core over a socket pair.
- e2e unchanged (headless mode has no shell). Security tests: a plain
  client of the person's uid is refused; the macOS profile denies a
  connect to `core.sock`.

## Not in this

- Agents surviving a crash of the core itself (they stay resumable).
- A core running with no window at login (item 2 keeps the window's
  process in the menu bar instead).
- Several windows of one computer on one core.
- Showing an older build's UI from a working core (asset swap): not
  needed while updates wait for idle.
