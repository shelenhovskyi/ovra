# 0019. Access levels per task, and full access

- Status: accepted. The owner approved the loosenings D1, D2 and D10 on
  2026-12-01; the independent reviewer approved each core change.
- Date: 2026-12-01
- Amended by: ADR 0024 (Bypass: a level where nothing asks), ADR 0026 (the
  task boundary: the sandbox decides, not the command's text), ADR 0032 (Auto:
  Claude's auto mode decides, switches widen it)

> Since 2026-12-08 (ADR 0032, "three levels") the person picks Ask first,
> Auto or Bypass. Full access is read as Auto; Edit files and Work alone
> stay only where a sandbox holds the agents, under Sandbox levels in
> Settings > Access. What follows is the design as it was.

## Context

Access is per project today: two switches (`quiet`, `ask_commands`) shown as
three levels, and one opt-in, `Policy.unsandboxed`, that lets levels, `auto`
rules and "Always allow" count without a sandbox (ADR 0015 and its
amendments). No task has its own level, commands always ask without a
sandbox, and nothing lets a person say "this task may do anything, I only
watch". The redesign (`docs/specs/redesign-board.md`, Appendix C) needs all
three, and the owner approved them with its decisions D1, D2 and D10.

## Decision

- **Four levels, per task.** `AccessLevel` is `ask_first`, `edit_files`,
  `work_alone` or `full_access` (in the UI: Ask first, Edit files, Work
  alone, Full access). A call is decided by its task's level; a coordinator
  and all its parts share one. The project keeps only the default for new
  tasks (`Policy.new_tasks`); making it looser never changes a running
  task, making it stricter lowers running tasks above it to it (a task
  started without a level takes the project's as it starts). The
  first three are stored as today's switches (off; `quiet` with
  `ask_commands`; `quiet`), so old data reads the same. Until AC1 and AC5
  give levels their meaning, a task cannot be started with `full_access`.
- **What asks.** Ask first: every edit and every command that is not a read.
  Edit files: commands, edits outside the task's copy, files that say what
  commands run. Work alone: what it names outside its folders, a site not
  on the list, a key, a push beyond its own branch. Full access: only the
  "Always asks" list.
- **Reads never ask** at any level: the agent's read and search tools and
  read-only commands inside the task's folders, where rules count (a
  trusted sandbox, or the person's opt-in). Keys and passwords always ask.
- **Full access** is drawn apart from the ladder. Every call is allowed
  except the "Always asks" list. The session runs outside the sandbox, as
  the person (see below for a level changed while it runs). Given per task or as the project's default for new
  tasks, by a second press under the risk sentence; per project only.
  Stored as `Policy.full_access` (on Work alone's switches), set only
  through `new_tasks`. The core decides it after the person's deny and ask
  rules, in a task's own copy and in a direct session alike, never across
  repositories (`policy/full.rs`). A full-access Claude session starts (or
  continues) outside the sandbox (`AgentSpec::outside_sandbox`); a
  terminal session, a research session, a side question and an agent
  whose policy Ovra cannot enforce stay in theirs. A level changed while
  the agent's process runs changes its decisions at once and where the
  process runs when the task next starts or continues: one raised to Full
  access stays in its sandbox until then, one lowered from it is decided
  as a session without a sandbox, which asks more. Restarting the process
  between turns is a follow-up.
- **"Always asks", at every level:** keys and passwords (key files, the
  keychain, the first use of a stored key); a push anywhere but the task's
  own branch, and any command that names a forced push (Ovra itself never
  force-pushes); at full access any `git push` and any `gh`, `hub` or
  `glab`, which act with the person's login; Ovra's own rules and data
  (its data folder outside the task's own copy; a coordinator also reads
  its parts' copies unasked, but never changes them), `.ovra/`, and the agent's
  own settings and hooks. A shell glob that may expand to one of these
  counts as naming it, and a `cd` out of the task's folder asks.
- **Loosened by the owner, 2026-12-04** (the "Always asks" list asked
  about everyday work). At Full access:
  1. A session without a sandbox gets a temporary folder of its own
     (`TMPDIR`, removed when it exits). A `cd` (or `-C`, `pushd`) to
     `/tmp`, `/private/tmp` or the per-user `/var/folders/…/T` (where that
     folder is), written out, no longer asks: no `$TMPDIR` (a command may
     set or unset it), and no hidden folder, variable or wildcard after
     it. Once there, nothing in the command may climb out (`..`, a hidden
     glob, an escape) and every further move names a temporary folder or
     a plain folder below; `cd old new` always asks. Never while Ovra's
     data, the project's copies or a stricter folder rule lie in a
     temporary folder or hold one.
  2. Running a program from `~/.claude/bin` (the command's program, not
     a redirect, written as `~`, `$HOME` or `/Users/<name>`, `/home/<name>`,
     `/root`, then exactly `.claude/bin/<name>`) no longer asks. Reading
     or changing it, and the rest of `~/.claude`, still ask.
  3. Reading skills, commands and agents' descriptions
     (`.claude/skills`, `commands`, `agents`, in any project or at home)
     and listing names in an agent folder (`Glob`, `LS`, `ls`) no longer
     ask. Settings files, hooks, logins and any change there still ask,
     and so does an extended glob (`!(x)`) in a command that names
     `.claude`.

  Tightened with it: a file a command writes through a heredoc and then
  runs (`sh`, an interpreter, `make`, `npm` and the like) is checked for
  keys, agents' settings, pushes and forge tools as a command is; a link
  or bind (`ln -s`, `cp -s`, `mount --bind`) of a folder that holds the
  home folder, Ovra's data, the project's copies or an agent's folder
  asks; a `cd` with an escape or two operands asks. The checks stay
  lexical: a link someone else made earlier (in `/tmp`, or in a cloned
  project's `skills/`) is followed unseen, as in the task's own folder.
  The command corpus (`policy/full/corpus/`) holds each case and its
  bypasses.
- **Folder rules survive full access.** A rule the person made stricter
  (Read only; Read, ask before writing) still holds; the full-access box
  lists them, each with Lift. Full access opens only the implicit last row,
  "Everything else on this computer". At full access a change or a
  command that names such a folder asks, unless a "Read and write" folder
  inside it holds the path.
- **A scheduled run gets at most Work alone**, whatever the project's
  default: nobody is there to see it start.
- **Saved answers are their own opt-in (D10).** `Policy.unsandboxed` now
  means only "levels count without a sandbox". A new `Policy.saved_answers`
  gates "Always allow" and `auto` rules without a sandbox; it is turned on
  by a first press that shows the risk. A stored `unsandboxed: true` reads
  as both. "Always allow" is never offered for commands that install,
  change data, reach the network, take code, write git state or delete; a
  prefix rule is built only by the core and named a prefix rule everywhere.
- **Defaults (D1).** A project opened after this change starts new tasks at
  Work alone where a trusted sandbox is on, and at Edit files where there
  is none (levels count there without a further opt-in). Existing projects
  keep their setting.
- **Without a sandbox (D2).** Work alone runs commands without asking,
  after a second press under: "On this Mac nothing contains a command once
  it runs. A wrong or tricked command can reach beyond these folders."
  The press is its own project switch (`Policy.unsandboxed_commands`), not
  the level opt-in that D1 turns on. It covers commands in the task's own
  copy that "Always allow" would offer and that name nothing outside the
  folder (`docs/specs/unsandboxed-rules.md`, item 4).
- **Only the person changes access**, in the desktop UI
  (`agents.set_access`, `policy.set`): never an agent tool, never the phone
  (ADR 0014 already refuses policies), and full access never on a remote
  machine. A change answers no waiting request unless `run_waiting` names
  it. Every change of level is written to the activity log.

What holds: with a trusted sandbox, the OS backs every level below Full
access. Without one, and for every full-access task, the levels, the
"Always asks" list and folder rules are checks on what the agent names:
they stop mistakes, not a tricked command. The UI says which applies in one
grey line that never goes away, and no sentence there says "never" about a
check. Ovra's own acts hold everywhere: Keep, its own pushes, stored keys,
loading a project's agent settings.

## Amends

- **ADR 0015.** "A `quiet` switch per project, off by default" becomes a
  level per task with a project default that is no longer the strictest for
  new projects. "No level allows more than quiet mode did" ends: Full
  access does. "Everything else still asks" and "pushes and keys still need
  the sandbox" hold below Full access only (keys ask at every level).
  "Other commands still ask" without a sandbox ends for Work alone. Edits
  and commands in a direct session still ask, except at Full access.
- **`docs/specs/security.md`.** "Policies never skip a question" for a
  session without a sandbox, and "it does not fall back to running
  unsandboxed", get the full-access exception. Quiet mode is decided by the
  task's level, and reads no longer need it. "Always allow" without a
  sandbox follows `saved_answers`; its Bash scope gains the prefix rule.
- **`docs/specs/unsandboxed-rules.md`.** Item 1 ("one switch, off by
  default; nothing turns it on for them") becomes two switches, the level
  one set by the D1 default. Item 2's "Always allow" moves to
  `saved_answers`. Item 4 ("other commands ask, whatever the level") ends
  for Work alone. Item 5's card text becomes the first-press opt-in.
  "Later" ("a full access level, which this spec does not allow") is
  replaced by this ADR.

## Consequences

- A tricked or mistaken command at Work alone without a sandbox, or any
  call at Full access, runs with the person's whole account before anyone
  sees it, and Discard cannot undo what it changes outside the copy.
- A person can raise one task without loosening the project, and sees every
  loosened task named in the top bar, with Turn off and "Stop all agents".
- Open for the reviewer: (1) the read list of Appendix C.5 is stricter than
  the landed parser (`find`, `;`); this draft keeps the reviewed parser and
  adds C.5's refusals as tests, and no case may get looser. (2) Below Full
  access, Ovra's push of the task's own branch keeps today's `Push` rules.
  (3) A task in the person's own folder offers Ask first and Full access
  only. (4) Which sandboxes count as trusted stays ADR 0015's list.

## Amended by ADR 0032 (2026-12-05)

Auto (`docs/specs/auto-level.md`) is the default level; see ADR 0032 for
what it changes here.

## Amended 2026-12-06: tools Ovra does not know

Under the owner's standing principle (2026-12-05: do not impose security;
allow what Claude's auto mode allows, put the rest behind a choice the
person can make once), at Full access and at Auto before Claude's
classifier decides:

- **Another MCP server's tool that only reads runs unasked.** Its name's
  first verb is a reading one (`get`, `list`, `read`, `search`, `find`,
  `describe`, `show`, `view`, `lookup`, `inspect`, `count`), no word of it
  may change something or hand out a key (`set`, `delete`, `send`,
  `secret`, `token`, ...), and every text in its input, taken as a path,
  passes the "Always asks" path checks (keys, Ovra's data, agents'
  settings, stricter folders); field names count as texts too. The name
  is the server's own claim; a server that lies about it is trusted as
  far as its install was.
- **An MCP tool's input is checked the same way whether or not a rule
  saved it**: a key, Ovra's data or an agent's settings named in it asks
  every time with no "Always allow"; input too large or deep to check
  (over 64 texts or 8 levels) asks every time too.
- **Any other MCP tool offers "Always allow"**: the tool
  (`mcp__xcode__Build`), or every tool of its server (`mcp__xcode`,
  Claude's syntax; never `mcp__ovra`). The rule is the project's, shown
  and removed in Settings > Access > Rules.
- **A Full access (or Auto) task counts the project's saved rules for a
  tool Ovra does not know without saved answers on**, and only after the
  "Always asks" list found nothing else: the person already chose to run
  that task outside any sandbox. A broad saved `Bash` or `Edit` rule still
  never answers a key, a push or a settings file there. Not across
  repositories, nor on a remote machine. Lower levels keep
  `saved_answers` as before; in a task whose sandbox limits the network a
  saved MCP rule counts too, though the MCP server runs outside it: the
  person chose the rule.
- A rule `mcp__a` covers `mcp__a__b__c`, which a server named `a__b`
  would also write; Claude's own names have the same ambiguity.
- **The rest of the "Always asks" list never offers "Always allow"**, and
  its reason on the card says it asks every time and why (keys, a push,
  `gh`/`hub`/`glab`, `git clean -x`, Ovra's rules and agents' settings, a
  command that leaves the folder, Perl's `<>`, shell startup files). A
  folder rule keeps its own offer and points to Settings.

## Amended 2026-12-10: a task's lead reads with commands

The owner asked (2026-12-10) that a task's lead learn the project's
state with commands that only read at every level, not by starting a
part. Below Auto the lead's `Bash` runs only commands `policy/reads.rs`
takes as reads inside its folder, never a search through a whole
folder's contents (`rg`, `grep -r`, `git grep`), a glob the shell
expands nor a `rev:path`, nor `diff` or a folder diff through git (`git
diff --no-index`, `git diff` with two
words). Key files git tracks stay readable
through it (`git diff`, `git log -p`, `git show`), as they are to any
part: the check guards untracked files. Each goes through Ovra's own
check, whatever the person's Claude settings allow, and runs unasked as
a `Read` does, with or without a sandbox: a key file, a path the
person's file rules hold and a link out of the folder still ask.

## Amended by ADR 0032 (2026-12-10)

D1's suggestion no longer reaches a project a clone added: it starts at
Work alone with a trusted sandbox, else Ask first (ADR 0032, "a cloned
project starts below Auto").
