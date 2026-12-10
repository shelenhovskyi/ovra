# Rules without a sandbox, and read-only commands

> Amended by ADR 0019 (access levels per task, and full access).

Status: approved by the owner (2026-12-01, decision card "What may agents
do without a sandbox?": "Everything, commands too"). Amends ADR 0015 and
the "Policies" and "Always allow" sections of `docs/specs/security.md`.

## Problem

On a computer without a trusted sandbox (today: every Mac, until the
macOS sandbox is verified) Ovra skips no question at all. Project rules
with `auto`, "Always allow" and quiet mode count only in a sandbox whose
network is limited. So an agent asks before every `grep`, `sed -n` or
`ls`, the card never offers "Always allow", and the Safety levels change
nothing. The owner: "it is impossible to work, the agent asks about
every sneeze".

## Design

1. **One switch, off by default.** Settings > Safety gets "Also without a
   sandbox" (`Policy.unsandboxed`, per project) under the levels, with the
   risk in one line: "Agents here are not contained: what you allow runs
   with your access to this computer." Turning it on is the person's
   choice; nothing turns it on for them. The phone cannot change it.
2. **With the switch on**, a session without a sandbox, or with an open
   network, counts as contained for:
   - project `auto` rules, including those "Always allow" added
     (`policy::decide`, `decide_across`);
   - "Always allow" itself: the card offers the same narrow rules as in a
     sandbox (exact command, exact file, one host), with a note that the
     agent is not contained;
   - quiet mode, narrowed (item 4).
     Deny and ask rules, protected paths, plan first and the phone's limits
     stay as they are. Pushes and keys (`decide_push`, `UseKey`) still need
     the sandbox: their rules guard the person's GitHub login and secrets.
3. **Read-only commands.** Quiet mode (levels "Ask before commands" and
   "Work on its own") also allows, in every session mode, a command that
   only reads inside the work dir (`policy/reads.rs`):
   - parts joined by `;`, `&&`, `||`, `|` or new lines, each one of
     `cat`, `head`, `tail`, `wc`, `ls`, `pwd`, `echo`, `file`, `stat`,
     `du`, `tree`, `which`, `basename`, `dirname`, `realpath`, `readlink`,
     `cut`, `tr`, `nl`, `sort`, `diff`, `cmp`, `grep`, `egrep`, `fgrep`,
     `rg`, `find`, `sed`, `git` with a reading subcommand, `true`, and
     `cd` to the work dir itself;
   - by bare name only (no folder), so a program the agent wrote cannot
     pass as one;
   - no output redirection but `2>/dev/null`, `>/dev/null` and `2>&1`;
     no input redirection, background `&`, backquotes, `$(`, process
     substitution, and no `$` outside single quotes except `$PWD`;
   - each program takes only the options listed for it in `reads.rs`,
     spelled out in full (GNU and git accept shortened long options, so a
     list of refused ones would miss `--compress-prog`); `sed` only prints
     lines (`-n` with `N,Mp`, `Np`, `$p`, or `Nq`); `find` takes only tests
     that look (`-name`, `-type`, `-maxdepth`, ...), no actions but
     `-print`, no `-L`; `git` refuses `-O`, `-c` and any start of
     `--output`, `--open-files-in-pager`, `--ext-diff`, `--textconv`,
     `--exec`; `cd` only to `.` (or `$PWD`);
   - every word that may be a path (operands and option values, also after
     `=`) must stay inside the work dir, and none may name a protected
     path, git's folder or an agent login; a glob in a name that starts
     with `.` is refused (older bash, the Mac's own, matches `..` with it);
   - the person's deny and ask rules on files hold for every resolved word,
     for a folder a command searches, and for any glob when such a rule
     exists.
     Inside a trusted sandbox this adds reads the sandbox would contain
     anyway; it is a recognition improvement, not a new reach.
4. **Quiet mode without a sandbox** (switch on) allows only what cannot
   reach past the work dir or the network on its own: reads and searches
   inside the work dir, read-only commands, and edits in a separate copy
   that do not change what commands run (`package.json`, `Makefile`, CI,
   as "Always allow" never covers). Other commands and web requests ask,
   whatever the level; a person's exact "Always allow" rule may still allow
   one. "Work on its own" without a sandbox therefore equals "Ask before
   commands" plus the person's own rules, until the person's second press
   (ADR 0019, D2, `Policy.unsandboxed_commands`): then Work alone runs, in
   the task's own copy, commands "Always allow" would offer (never one
   that installs, reaches the network, runs an interpreter, deletes,
   writes git state or names a secret) and that name no path outside the
   work dir. What such a command reaches through links is not checked:
   the press accepts it. Web requests still ask.
5. **What the card says.** Without a sandbox and with the switch off, the
   Details line says "Always allow needs a sandbox, or "Also without a
   sandbox" in Settings > Safety." With it on, "Always allow" carries the
   note "Not contained: it runs with your access."
6. **Audit.** The policy change is recorded as today (`policy_changed`);
   its line names "also without a sandbox".

## Links inside the project

Rules check paths by their text. Outside a trusted sandbox, a call quiet
mode allows is then checked on disk (`FsService::stay_inside`): every path
it reaches, followed through links (for a new file, its deepest existing
folder), must stay inside the session's folder, or it asks. A glob the
shell may expand (any word but the value of a `--name=value` option, so
`--include=*.rs` stays quiet and `find -name '*.rs'` asks) and a `..` in
any word ask there too: after a link, `..` climbs from where it leads. Inside a trusted sandbox the
sandbox contains it, as before.

## Assumption: the shell's folder

Relative paths are read from the session's folder. Claude keeps its
shell's folder between commands while it stays inside the session's
folder and moves it back when it leaves. After a command the person
allowed moved it into a subfolder (`cd config`), a quiet `cat secrets.yml`
reads `config/secrets.yml`, which a rule for that exact path would not
hold; a rule for a folder (`config/**`) or a name in any folder
(`**/secrets.yml`) still does. Commands that only read never `cd` anywhere
but `.`.

## Folders outside the project

The owner's agents read a sibling folder (`spark-docs`) and asked on every
file. A project may name folders outside it, each at one of three levels
(Settings > Safety > Folders), kept as rules of two pseudo-tools whose
match is the folder's full path (`policy/folders.rs`):

| Level                    | Rules                                 |
| ------------------------ | ------------------------------------- |
| Read only                | `ReadFolder` auto, `WriteFolder` deny |
| Read, ask before writing | `ReadFolder` auto                     |
| Read and write           | `ReadFolder` auto, `WriteFolder` auto |

- Reads and searches whose every path is inside the folder are allowed;
  edits where `WriteFolder` is auto too. A folder rule never covers a
  hidden name (`.ssh`, `.vscode`, `.git`) or an apps' settings folder
  (`Library`, `AppData`) at any depth, nor, for writes, a protected file,
  a short Windows name or a file that says what commands run at any depth
  (a folder may hold whole repositories). `deny` always holds, also for
  a worker across repositories; `auto` counts only where other `auto`
  rules do (a limited sandbox, or "Also without a sandbox"), and the
  person's ask rules come first.
- A folder rule names a plain folder by its full path, below a home
  folder (never `/`, `/Users/name`, `/var/home/name`, a hidden folder such
  as `~/.ssh`, `Library` or `AppData`), without patterns or `.`/`..`
  parts, and never one of the system's top folders (`/run`, whose sockets
  lead out of a sandbox, `/proc`, `/dev`, `/tmp`, `/etc`, `/usr`, `/var`
  but `/var/home`, `/private`, `C:\Windows`, ...).
- A read or search outside the project offers "Always allow reading
  <folder>", with the full path on the card: a file's own folder, or the
  folder a search names before any pattern. Never a folder that holds the
  project, and only a rule that would allow that very call.
- Without a trusted sandbox, each such call is checked on disk through
  links from the folder (`stay_inside`), and a path with `..` or a pattern
  asks. In a sandbox the session's profile shows the folder read-only, at
  either level: writing there is for sessions without a sandbox for now
  (an extra work dir fails the session when the folder is gone or
  overlaps a copy, and would make a deny folder inside it writable).
- Commands that read such a folder still ask (exact "Always allow" works).

## Later (same thread)

- The redesign's access levels (up to "full access, I only watch") map onto
  the level plus this switch; a "full access" level would be the switch
  plus quiet commands without a sandbox, which this spec does not allow.

## Tests

- core: `decide`, `decide_across`, `always_rule` and quiet with the switch
  on and off, with and without a sandbox; `reads.rs` table of allowed and
  refused commands (every refusal above has a case).
- UI: Safety switch saves `unsandboxed`, shows the risk line; card notes.
