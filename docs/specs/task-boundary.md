# The task boundary: asks only when a call crosses it

Status: proposed 2026-12-04. The owner chose model B of the permission
rethink ("agreement plus boundaries", 2026-12-04 16:21 UTC) after days of
point fixes to the full-access classifier. Needs ADR 0026 (amends 0015,
0019, 0024). Built in steps (below); each lands on its own.

## Problem

Below Bypass, Ovra decides a call before it runs by reading its text.
`policy/full.rs` (about 2,200 lines) parses shell: heredocs, `sed`, `perl`,
globs, variables, plus a backstop over every token. To stay safe it must be
conservative: a word that starts with a variable "may be anywhere", an
option word with `pass` or `token` in it is a secret, any path that may
reach a folder holding Ovra's data is Ovra's data. Each security review
finds new bypasses, each fix widens a rule, each wider rule asks about more
everyday commands. On a Mac without the sandbox the text is all there is.
A person's answer is one request's, not the task's, so parts, retries and
the Coordinator's relays ask again. Five levels, folder rules, saved
answers and three opt-ins make it hard to tell what will ask.

## The idea

Every task has a boundary. Inside it everything runs unasked, and the OS
sandbox holds the line, so Ovra never needs to read a command to know what
it may do. A question comes only when a call actually crosses the
boundary, and it names the real path, host or tool. The person's answer
widens the boundary of the task (or the project), so it holds for every
part and every retry. An agreement (`docs/specs/agreements.md`) is the
same widening, asked for in plain words before the work starts.

## Levels

Three, replacing five:

- **Ask first**: reads and read-only commands run; every edit and every
  other command asks (today's Ask first).
- **Within bounds** (new default where a sandbox works): the boundary
  below. Replaces Edit files, Work alone and Full access; stored tasks and
  project defaults at those levels read as Within bounds.
- **Bypass**: unchanged (ADR 0024). No boundary, nothing asks, only the
  person's deny rules refuse. Stays the default for new projects in the
  person's app until the owner says otherwise.

Without a sandbox that works (Windows until its sandbox lands, a Mac with
the sandbox switched off), Within bounds cannot be held for commands: file
tools keep the exact checks below, and a command asks unless it is a
read-only command (`policy/reads.rs`) or an agreed prefix. The access menu
says so in its one grey line.

## What is inside

The boundary of a task is computed by the core from the task and its
grants, never from a command:

- **Write and read:** the task's copy and the copies of its parts (each
  part writes only its own copy, reads the others'); the task's own
  temporary folder (`TMPDIR`, a fresh folder per task under Ovra's data,
  not `/tmp`); build caches (`~/.cache`, `~/.npm`, `~/.cargo/registry`,
  `~/.gradle`, `~/Library/Caches`, and the others the platform sandbox
  already lists for toolchains). Not Xcode's `DerivedData`, SwiftPM's
  folders or the person's module cache: their own builds run what is
  there, so a task writes there only through a grant.
- **Read only:** the project's main folder (not its `.ovra-copies` of
  other tasks), toolchains and `PATH` folders, the agent's own skills,
  commands and `bin` (not its settings or login), git's own settings.
- **Never inside, whatever a grant says:** key and password files
  (`~/.ssh`, `~/.aws`, `~/.gnupg`, `~/.netrc`, `~/.config/gh`, keychains,
  `.env` outside the copy), Ovra's data and rules, other tasks' copies,
  the agent's settings and hooks, `.git/hooks` and `.git/config` of any
  repository. A push or `gh` fails inside by construction (no login
  there); Ovra's own push tool and its rules handle those.
- **A task in the person's own folder** (direct, ADR 0005), or a part
  the person let work there: that folder is its copy for writing.
- **Network:** as the project's netproxy list says today; a host not on it
  asks once, with the host, where the network is limited.

## How a call is decided

- **File tools** (Read, Edit, Write, Glob, Grep, NotebookEdit): the path is
  structured input, so the core checks it exactly against the boundary,
  after resolving links (`FsService::stay_inside`). No shell parsing.
- **Commands** (Bash and every agent's shell tool): not read at all. The
  core answers the hook with `updatedInput`: the same command, run through
  Ovra's sandbox helper with the task's current boundary as its profile
  (Seatbelt on macOS, bubblewrap with Landlock on Linux). The agent's own
  process stays outside the sandbox, so it keeps its own login: no extra
  sign-in per account. Each command gets the boundary as it is at that
  moment, so a grant counts from the next command on.
- **Web fetches** by host; **Ovra's tools** and **MCP tools** by name, as
  today. MCP servers Ovra starts run in the same sandbox as commands.
- **Deny rules** of the person still refuse first, at every level.

## Crossing the boundary

1. The sandbox refuses the operation; the command fails with the OS's own
   error ("Operation not permitted").
2. Ovra learns what was refused, tied to the tool call. macOS: the
   profile tags every refusal (`(deny default (with message "ovra-<call>"))`)
   and the sandbox service follows `log stream --predicate 'sender ==
   "Sandbox"'` as the person (no sudo; about 80 ms late), keeping the
   lines with the call's tag: `deny(1) file-write-create <path>`. Linux:
   the helper reports Landlock's refusals. Both also read the command's
   own "Operation not permitted: <path>", since a tool may refuse after an
   `access()` check without a refusal line.
3. When the command ends, the person sees one question in the task: "It
   tried to write `~/Library/Application Support/X`. Allow for this task /
   for this project / Not now." The agent gets the failure plus one line:
   "Ovra asked the person about <path>; wait for the answer, then run it
   again." Several refusals of one command make one question.
4. Allow adds a grant (read or write, a folder or a file) and tells the
   agent to run the command again. Not now tells the agent to work without
   it.

A grant can never cover the "never inside" list; asking for one of those
says that the person must do it themselves (or use Bypass).

As built (step 3b): the runtime keeps the tool use ids of contained calls
(until the turn ends); when one ends, it reads the command's own words (its
result, or the failure's `error`) for "Operation not permitted",
"Permission denied", "Read-only file system" and, since Linux hides what
is outside the boundary, "No such file or directory" for a path that is
there on the computer (`crates/agent-runtime/src/crossing.rs`). The agent
writes those words, so they only propose:

- each path becomes its real folder (links followed; a path not made yet,
  its parent), never the whole disk, a folder holding the home folder, the
  session's folder, one in it or one holding it, nor what the profile
  already writes, or for reading already reads;
- write only inside the home folder and away from the profile's read-only
  folders (toolchains); a refused write elsewhere asks to read;
- the agent hears one fixed note whenever a refused path outside its
  folder is named, whatever the lookup found, so it learns nothing about
  the computer from it.
  The core (`AgentHost::after_contained`) takes three per command; skips one
  a written grant covers (the sandbox's own line inside it), a path with a
  hiding or control character or over 200 characters, any task copies, and
  what `agents::grants::checked` refuses; asks to write one refused again
  under a read grant. The rest is a settings request with a `folder`
  change, asked once per session (kept only once posted, so a question the
  board's limits refused is asked again) as the session that hit it, so the
  person's "Applied:" answer reaches it; Apply calls `agents.grant`. Agents
  cannot ask for a folder themselves (`request_settings_change` refuses it).
  Not built yet: the sandbox's own refusal log (step 2 above), several paths
  in one question, and Allow for the project.

## Grants

- Stored on the task (`SessionInfo::grants`, shared by its coordinator and
  parts as the level is) or on the project (folder rules, the netproxy
  list). Listed in the task's access menu under "Allowed for this task",
  each with Remove; logged in the activity log as the person's.
- Only the person makes one: an answer on the crossing question, an
  agreement they accepted, Settings. The Coordinator never makes one by
  saying the person agreed; it proposes an agreement change instead, which
  is one press.
- As built (step 3a): `agents.grant` and `agents.revoke`, the person's
  only, on the computer; each change is an activity-log line, and a part
  set up later takes the task's grants. The core refuses by the path:
  keys, logins and browser profiles (`KEYS_IN_HOME`, secret names), an
  agent's state, a `.git` folder, Ovra's data, and to write, what runs as
  the person (`RUNS_AS_PERSON_IN_HOME`), the project folder and task
  copies. Each sandbox checks the real path again
  (`SandboxProfile::grants`), and the lists both as named and where a
  link there leads (dotfile managers): never the home folder whole, Ovra's
  data or an agent's state; Linux refuses a grant that holds or is in a
  key's place, macOS keeps keys out by pattern. A written grant is never
  in or holding a git repository (its hooks would run as the person); in
  it task copies and protected names stay read-only. Windows refuses
  grants until it contains commands.
- A grant the person read as one folder never leads to another: Linux
  refuses a grant whose path goes through a link made in the task's own
  folders (work dir, copies of linked repositories, the main checkout,
  written folders and grants), so neither the agent nor a repository can
  point "Read <copy>/assets" at another project, before the agreement or
  after it. The person's own links elsewhere still work. Open: macOS and
  Windows follow such a link (platform tasks); the check runs when a
  command starts, so another command of the task could swap a folder in
  its own folders for a link before bubblewrap binds it (binding by
  descriptor would close that).
- Open: a written grant is walked on each command (at most 50,000 entries
  on macOS, the work dir's limit on Linux), and a refusal then reaches
  only the agent; checking once at grant time needs the home folder in
  the core. On Linux a protected name missing when the command starts
  (`.mcp.json`, `.vscode`, a `.git` from `git init`, refused from the next command on) can be made in a written grant; macOS patterns
  cover names made later.
- Agreement items (`propose_agreement`, `docs/specs/agreements.md`, built
  as step 4) are grants: `folder` (path and read or write), `site` (the
  task's browser), `ovra_tool`, `push_branch` (the parts' own branches
  through Ovra's push). The kinds `commands` and `edit` are dropped:
  inside the boundary every command and edit runs.

## What goes away

`policy/full.rs` and the command half of `policy/quiet.rs` leave the path
of decisions; `policy/reads.rs` stays for Ask first and for computers
without a sandbox. `Policy.unsandboxed`, `unsandboxed_commands` and
`saved_answers` become unused below Bypass. The full-access corpus
(`full/corpus/runs.txt`, `asks.txt`) is kept as a test: every line of
`runs.txt` must run unasked inside the boundary, every line of `asks.txt`
must be refused by the sandbox or the file check, or be harmless there.

## Security

Stronger than Full access: a tricked command at Within bounds stays in the
copy, the temporary folder and the caches, and cannot read keys, whatever
its text; today Full access trusts the text. Weaker than Work alone with a
sandbox in one way: commands that the old rules asked about now run when
they stay inside. Trusting Seatbelt for this is a loosening the owner
accepted with model B (ADR 0015 trusted only bubblewrap). What stays: a
sandbox bug is a hole; data inside the copy can leave to any host the
network list allows.

## Steps

0. Spike on a Mac: done 2026-12-04, works (Platform notes).
1. `Boundary` in the core (computed, with tests); exact file-tool checks
   against it at Within bounds; the level and its migration (ADR 0026).
2. Commands through the sandbox helper per call (`updatedInput`), with the
   boundary as profile; Linux first (bubblewrap), then Seatbelt.
3. Refusal reports, the crossing question, task grants, the access menu
   list.
4. Agreements as grants (`docs/specs/agreements.md` updated).
5. Remove the lexical classifier from the path of decisions; corpus as
   test; independent security review of each step.

## Tests

Core: boundary from a task (copies, parts, temp, caches, never-list wins
over grants); file tools inside, outside, through a link; a grant counts
for a part and for the next call; the Coordinator cannot make a grant; the
corpus. Sandbox crates: a command writing outside is refused and the
refusal reported with its path (fake sandbox in core tests, the real one
only in the platform's own checks). e2e: a fake agent's write outside the
copy shows the crossing question; Allow for this task, then the retry runs.
