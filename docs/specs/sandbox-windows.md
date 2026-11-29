# Windows sandbox (5.A)

Status: the model below was taken on 2026-11-25 (the owner's standing rule
for unanswered, reversible questions); question 2 at the end is still open. Builds on `docs/specs/security.md`, whose
contract (`Sandbox`, profiles, protected paths, environment allowlist,
private package caches, the netproxy as the only way out) this keeps.

## What was tried

Three spikes on GitHub's `windows-latest` runner (2026-11-25, branch
`claude/project-thread-2o3xkq`, `spike/win-sandbox`). Each ran one probe
program: reach the network, read a planted secret in the home folder,
write inside and outside a granted folder, run git, Git Bash, cmd and
PowerShell, and attack a protected folder (write, delete, rename, change
its ACL, take ownership).

| Probe                                | AppContainer | Other local user + firewall rule | Restricted token, same user |
| ------------------------------------ | ------------ | -------------------------------- | --------------------------- |
| Internet (TCP to 1.1.1.1)            | blocked      | blocked                          | open                        |
| DNS                                  | blocked      | open (system resolver)           | open                        |
| A 127.0.0.1 port of another process  | blocked      | open                             | open                        |
| Loopback inside the sandbox          | works        | works                            | works                       |
| AF_UNIX socket in a granted folder   | works        | works                            | works                       |
| Read a secret in the user's home     | denied       | denied                           | denied                      |
| Read a granted folder in the home    | works        | (not tried)                      | works                       |
| Open `NUL`                           | **denied**   | works                            | works                       |
| git                                  | **fails**    | works                            | works                       |
| Git Bash (MSYS)                      | **fails**    | works                            | **fails** (see below)       |
| Deny ACE on a protected folder       | **ignored**  | (not tried)                      | holds                       |
| Change the ACL of a file from inside | denied       | (not tried)                      | denied                      |
| Open the parent process              | (not tried)  | (not tried)                      | denied                      |

What this means:

- **AppContainer** is ruled out. `NUL` cannot be opened, so git dies at
  start (`could not open '/dev/null'`); MSYS cannot create its objects in
  `\BaseNamedObjects`, so Git Bash, which `claude` needs for its Bash tool
  on Windows, never starts; and deny ACEs for the container's SID are not
  applied, so a protected path inside the writable project cannot be kept
  read-only. OpenAI reached the same conclusion for Codex
  (https://openai.com/index/building-codex-windows-sandbox/).
- **A restricted token** keeps writes to granted folders and holds deny
  ACEs, so protected paths work. It needs the logon SID among its
  restricting SIDs and in its default DACL, or no child process starts.
  A fully restricted token (reads too) hides the home folder but breaks
  Git Bash (`couldn't create signal pipe`) and PowerShell (HKCU); a
  write-restricted token, as Codex uses, keeps them working but reads as
  the user, home folder included. It cannot limit the network at all:
  firewall rules cannot match a restricted token.
- **Another local user** hides the user's home folder, keychain
  (Credential Manager) and processes by plain Windows rules, and a
  firewall rule for that user blocks the internet. Loopback and DNS stay
  open: the firewall does not filter loopback, and name lookups go through
  the system's resolver service.
- **WSL2** was not tried: `claude` would have to be installed and signed
  in inside the Linux distribution, the project would sit on the slow
  `/mnt/c` share or inside WSL, and the Linux sandbox would run there. That
  is a different product shape, not a Windows sandbox.

## Proposal

The Codex model: a sandbox user plus a write-restricted token.

**Setup, once, with administrator rights.** The UI offers "Set up the
Windows sandbox"; Ovra starts itself elevated (one UAC prompt) with a setup
flag that:

- creates the local account `OvraSandbox` (member of `Users` only, a long
  random password, hidden from the sign-in screen);
- keeps that password with DPAPI for the person's own account, in Ovra's
  data folder, which the sandbox user cannot read;
- adds one firewall rule that blocks all outbound traffic of that user.

Until setup has run, `status()` is `Unavailable` with the reason "set up
the Windows sandbox (administrator, once)", and sessions run unsandboxed as
they do today. Once it has run (the sealed password is in the data folder)
`status()` is `Available`, and each session checks the rest before it
starts: the account, every firewall profile on and the rule in the active
store (what applies after group policy), and that the sandbox user reaches
neither 1.1.1.1 nor its IPv6 twin. A removal flag deletes the account and
the rule. The ACEs Ovra added stay, naming a SID nobody holds any more;
removing them needs the list of granted folders, a follow-up.

**Each session.**

1. `wrap` returns a line that starts Ovra itself with the helper flag
   (as on Linux) and the plan as its arguments.
2. The helper, as the person, starts a second helper as `OvraSandbox`
   (`CreateProcessWithLogonW`), in a job object that kills everything when
   the session stops.
3. The second helper makes a write-restricted token: restricting SIDs
   Everyone, its logon SID and the project's own SID (a SID made from the
   SHA-256 of the project's folder, used only in ACEs), privileges
   removed, default DACL for the logon SID and the project SID (the
   account itself only reads security, so another project's session cannot
   read this one's memory). It closes its own process, thread and token to
   the account, so the restricted processes cannot write it or take its
   unrestricted token, then starts `claude` with that token and the kept
   environment. The netproxy's 127.0.0.1 port needs no bridge.

Writes then need both the sandbox user's right and the project SID's
right, so one project's agents cannot write another project's folders even
though all of them run as `OvraSandbox`.

**Files.** Grants are ACEs for `OvraSandbox` and the project SID, kept
after the session, so files the person creates later inherit them. For
now every session applies them again, which rewrites the whole tree;
applying them once per project (with progress) is a follow-up. Applying
ACEs must never follow junctions or links (the spike's `icacls /T`
followed a junction to `C:\Users`); a Windows test plants a junction in
the project and checks that its target stays unwritable.

| What                                                       | Right                          |
| ---------------------------------------------------------- | ------------------------------ |
| `work_dir`, `write` folders, the session's temp            | modify (no delete-child)       |
| `read` folders                                             | read                           |
| `claude`'s own folder, toolchains on `PATH`                | read and execute               |
| `~/.claude.json`, `.credentials.json`, history             | modify (the known limit)       |
| `~/.claude` and this project's transcript folder           | read; the transcripts modify   |
| `~/.gitconfig`, `~/.config/git/{config,ignore,attributes}` | read                           |
| The project's package caches in Ovra's data folder         | modify                         |
| Protected paths (the shared list)                          | deny write, delete, ACL, owner |

Everything else in the home folder stays unreadable, because it belongs to
the person only. System folders stay readable, as for every user.

- **Protected paths**: the same list as Linux, with deny ACEs (they hold:
  write, create, delete, rename, `icacls /reset`, `takeown` all failed).
  Missing `.claude/`, `.vscode/`, `.idea/`, `.devcontainer/` are made empty
  first. A protected path that is a junction or link refuses the session.
  The work folder's grant has no delete-child right, so a protected child
  cannot be removed through its parent.
- **`~/.claude` session folders**: Windows has no per-session view of a
  folder. `claude` writes `todos/`, `shell-snapshots/` and the like
  directly in the person's `~/.claude`, which their own sessions read.
  `shell-snapshots/` and `session-env/` (sourced later) are not granted,
  so they stay read-only; if `claude` cannot run without them, this
  becomes a known limit.
- **Package caches**: no bind mounts, so variables point the tools at the
  project's copy: `CARGO_HOME` (registry and git only; `cargo` itself is
  found on `PATH`), `npm_config_cache`, `PIP_CACHE_DIR`,
  `npm_config_store_dir`. The person's own caches are not readable.

**Network.** The netproxy keeps its 127.0.0.1 port. `HTTP_PROXY` and
`HTTPS_PROXY` point at it, `NO_PROXY` is cleared, `NODE_USE_ENV_PROXY=1`.
Known gaps, recorded in `tests/security/README.md`: other 127.0.0.1
services stay reachable, and DNS lookups still leave the machine through
the system resolver (a slow channel for data). The rule also matches only
the sandbox user's own sockets, so traffic Windows sends for it from its
own services leaves too: SMB to `\\host\share` (the kernel's redirector),
WebDAV (`\\host@SSL\x`, the WebClient service) and BITS transfers.
Closing these needs WFP filters for the sandbox user (and stopping
WebClient and BITS for it), a follow-up.

**WFP follow-up (draft).** What Windows Filtering Platform filters can
close, and what they cannot:

- _Loopback, closable at a cost._ The firewall exempts loopback, WFP
  does not. Measured on Windows CI (`wfp_spike.rs` on the spike branch): a
  filter at `ALE_AUTH_CONNECT_V4` on `FWPM_CONDITION_ALE_USER_ID` (the
  sandbox user) and the loopback flag blocks the sandbox's connections to
  the person's 127.0.0.1 services, and a higher-weight permit on the
  remote port keeps the netproxy reachable. But the connect layer cannot
  see who listens, so the same filter also blocks the sandbox's
  connections to its own listeners (`WSAEACCES`): an agent's test that
  starts a local server and calls it fails. Matching the connecting user
  on the accept side (`FWPM_CONDITION_ALE_REMOTE_USER_ID` at
  `ALE_AUTH_RECV_ACCEPT_V4`) does not match loopback connections at all.
  Adding filters needs an administrator, so they would be persistent,
  made at setup, with the netproxy binding in a port range setup reserves.
- _DNS, not closable this way._ Lookups go to the DNS Client service over
  local RPC, and the service sends them as itself, so no filter sees the
  sandbox user. The netproxy resolves names itself, so agents need no DNS;
  what is left is a slow channel out. It stays a listed gap.
- _SMB, WebDAV, BITS, not closable this way._ The kernel's redirector
  and the WebClient and BITS services connect as the system, not as the
  sandbox user. Stopping WebClient and BITS would change the whole
  machine. They stay listed gaps.

Decided (question 3, 2026-11-25, the recommended option after 30 minutes
without an answer): loopback stays open as a listed gap, so agents' own
local servers keep working. The spike's filters stay on the spike branch.

**Read-only sessions.** Research, side questions and second opinions
(ADR 0013) only read their work dir, but the sandbox user may still hold
write grants there from the project's earlier sessions. So a read-only
session's token has a SID of its own instead of the project's: made the
same way from the folder with `read-only` and a NUL in front, so no
grant in the work dir names it (its temp folder and the agent's state
are granted to it). Its writes need that SID, Everyone or the logon
session, and the helper:

1. grants the sandbox user read on the work dir and denies the session's
   SID every change there (the same rights as a protected path, for that
   SID only, so the project's writing sessions are not affected);
2. walks the work dir, reading each entry's own ACL without following
   links, and refuses the session if an entry lets Everyone or the
   session's SID change it before that deny applies (an explicit ACE on
   a file comes before an inherited deny) or has no ACL at all (FAT
   drives), if the parent lets Everyone delete the work dir, or if it
   holds more than 500,000 entries;
3. under the token, tries to create a file in the work dir and starts the
   agent only if that is refused.

A read-only session gets its own temporary folder and no package caches,
and nothing is made in its work dir (no protected folders, as on Linux).
The rest of the plan, the agent's own state in the home folder included,
is that of any session. The setup test on CI checks that such a session
can read the files of a project whose grants the sandbox user holds and
cannot write, create, delete or re-ACL any of them. Places outside the
work dir that Windows lets Everyone change stay writable to every
session, read-only or not. A network folder is refused: the file server
checks the sandbox user alone. Each start applies the two ACEs to the
whole tree and reads every entry's ACL, which takes a while in a very
large project; skipping ACEs already there is a follow-up. The sandbox
user's read grant stays, so other projects' sessions can read the folder
(the gap below).

**What is not isolated.** The token's restricting SIDs are checked only
for what Windows counts as writing, which leaves out reading. So a session
reads every project, cache and temp folder ever granted to the sandbox
user, unlike Linux. It cannot write, create, delete, move or re-ACL files
there, even with a request for `DELETE` alone or on a file the sandbox
user made (the setup test on CI checks each). Protected paths hold, because
their deny ACEs name the sandbox user itself (CI checks both). Processes started through WMI, the Task
Scheduler or COM servers run outside the job and can outlive the session;
ending the sandbox user's processes of a logon session when it ends is a
follow-up. `CreateProcessWithLogonW` takes at most 1024 characters of
command line: `claude`'s own arguments pass through it, so a very long
argument fails the session (it never runs unsandboxed).

Sessions report these gaps in their sandbox status (`GAPS` in
`src/lib.rs`), so the UI never says "fully sandboxed". Server pods
(ADR 0008) have no Windows bridge yet: a pod profile is refused, and an
agent's forwarded ports are left out, so it cannot reach its servers.

**Environment.** `ENV_PERSON` and `ENV_TOOLS` with the agent's own
names as on Linux (`CLAUDE_CODE_GIT_BASH_PATH` too for Claude), plus
`SystemRoot`, `windir`, `ComSpec`, `PATHEXT`, `USERPROFILE`,
`HOMEDRIVE`, `HOMEPATH`, `APPDATA`, `LOCALAPPDATA`, `ProgramData`,
`ProgramFiles`, `ProgramFiles(x86)`, `CommonProgramFiles`,
`NUMBER_OF_PROCESSORS`, `PROCESSOR_ARCHITECTURE`, `OS`, and
`TEMP`/`TMP` set to the session's own folder. `USERPROFILE` stays the
person's, so `claude` finds its login.

**Crates.** `crates/sandbox-windows` (`ovra-sandbox-windows`), picked by
`for_this_os` on Windows. The plan (what to grant, deny, keep) is plain
data built from paths, compiled and unit-tested on every OS; the Win32
calls (`windows-sys`) are `cfg(windows)`.

**Tests.** Plan snapshots on every OS. On the Windows CI job: the token
and ACEs around a probe program (`tests/sandbox.rs`), and, as an
administrator, the setup, a session as the sandbox user and the removal
(`tests/setup.rs`, ignored unless asked for). The 4.F attacks need a
Windows port of their fake agent.

## Questions for the owner

1. The model above (a Windows account and a firewall rule, made with one
   UAC prompt), or no administrator at all: a write-restricted token only,
   which reports the network as `Open`, leaves the home folder and
   Credential Manager readable, and so only stops writes.
2. Whether these ways out are acceptable for a first version, until WFP
   filters close them: DNS through the system resolver, other 127.0.0.1
   services, and SMB, WebDAV and BITS, which Windows sends from its own
   services. Reads across projects are a second known limit.
3. Loopback: close it with WFP filters, at the cost that an agent's own
   local servers (a test that starts one and calls it) stop working on
   Windows, or keep it open as a listed gap. Taken: keep it open for
   now; the sandbox user still cannot write the person's files or reach
   the internet, and a local service is reachable only if it accepts
   unauthenticated loopback callers.
