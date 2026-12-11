# 0038. Groups of projects, read only projects, and Home

- Status: accepted (owner, 2026-12-09)
- Date: 2026-12-09
- Amends: ADR 0028 (the Coordinator as a partner)
- Amended by: ADR 0042 (one task graph, run by a scheduler, and a living spec
  per task)

## Context

A Coordinator belongs to one project and reads one folder (ADR 0028).
The owner's products span several repositories (spark: an app, a client
library, a backend), and he had no place to talk about them together,
about everything at once, or about an idea with no folder yet. One
Coordinator for all open projects was dropped on 2026-12-04 because it
would have replaced the projects' own Coordinators. Agents also need to
read a repository (a backend) they must never change. The owner picked
"Home and groups of projects" on 2026-12-09 and approved the prototype.

## Decision

- **Groups** are kept by the core: a name and an ordered list of
  projects; a project is in at most one group. A group has no tasks and
  no shared tasks: each project keeps its own Coordinator and tasks.
- **A group's Coordinator** and **Home** are Coordinators without a
  folder of their own. They read the files of the projects they cover
  (the group's, or every project for Home), read only as a project
  Coordinator does, and hand asks to the projects' Coordinators, which
  start the tasks as if the person had written to them. They keep their
  own conversation, notes and plan in Ovra's data. They start no task
  themselves and never write.
- **Read only** is a project setting inside a group. Ovra keeps a clean
  copy of the default branch, fresh by fetch, for agents to read; at
  every level, Bypass included, nothing writes, commits, merges, pushes
  or starts a task there. The one way in is the person's own press on
  "Start a task in <project>", which starts one task that may write.
  Turning Read only off is the person's switch. This narrows access, so
  it needs no ask.

## Consequences

- Coordinators are keyed by project, group or Home; their protocol
  (`coordinator.*`) gains the group and Home keys.
- The list and the phone draw groups from the core.
- Multi-repository tasks (ADR 0018) stay as they are and are not offered
  inside groups.
- Read only adds refusals to the policy that no level or rule lifts.

## Amendment 2026-12-10: the wall between groups

Owner, 2026-12-10: Home reads every project, so one client's code could
reach another client's task through its context or notes; isolation must
be in code, not in a prompt. This narrows access, so it needs no ask.

- **Each group is a side of a wall** (reads cross it and changes ask since
  the amendment of 2026-12-11 below); the projects in no group share one
  side. An agent never reads or changes a folder of a project on another
  side, at any level, Bypass included. Every tool call passes this check
  in the core before anything else decides it (`agents/walls.rs`), and
  each Claude run gets the same folders as `Read` and `Edit` deny rules
  in its settings, which Claude holds for its file tools whatever path
  they are given. Projects the person joined to a task (ADR 0018) stay
  open to it; a folder that holds the session's own is the sandbox's to
  keep. A shell command that builds a path, or a link, is also the
  sandbox's: without one, the check reads only paths written out in full.
  A terminal session gets the same deny rules, and its policy refuses
  writes there.
  A wildcard pattern (`/w/*/.env`) and a relative path in a command
  (`cat ../tgym/x`) also pass the core's check; Claude's deny rules and
  the sandbox are what hold those.
- **Home** reads only the projects in no group. It knows a group's
  projects by their facts (name, folder, git line, latest tasks) and hands
  questions about their files to them. With every project in a group it
  answers in an empty folder of its own in Ovra's data, so no group's
  `CLAUDE.md` or git state reaches it. A group's Coordinator reads its own
  projects only, as before.
- A walled folder that holds a folder the agent works in or reads (its
  own, one it reads, a project joined to its task) is left to the sandbox, so the
  wall never hides the agent's own work. A command's text and another
  server's tool input are matched for walled folders written out in full;
  a file tool's content (a doc that names a path) is not.
- **`start_task` across the wall** always shows the person's card, with
  the exact text that goes over: no saved rule and no Bypass carries one
  group's text into another's task.
- Groups that cannot be read wall nothing (as they hold no read only
  project either), and say so in the log.

## Amendment 2026-12-11: Home makes personal skills and reads the web

The owner asked why Home could not make a skill for the person's own
Claude, and then said yes to Home reading the web.

- **Skills.** A `SKILL <name>` block in an answer of Home or a group's
  Coordinator (its whole `SKILL.md`) becomes a card with the text and
  Save, held to the `personal_skill` rules of settings requests
  (`docs/specs/settings-requests.md`). Only the person's press
  (`coordinator.apply_settings` on that line) writes
  `skills/<name>/SKILL.md` of the account the answer ran with, and never
  over a skill already there. The Coordinator still writes nothing.
- **The web.** Home's answer gets `WebSearch` and `WebFetch`, as a
  research session does (ADR 0013): `WebFetch` goes through its own proxy
  where a sandbox runs, so a host off Claude's own list is refused there,
  and is open without a sandbox. The residual risk is ADR 0013's: an
  injection in a page or a file could put project text into a URL. Home
  reads only the projects in no group, so no group's files are in reach;
  what its facts say of a group's projects is (names, folders, branches,
  the titles of their latest agents, which can quote a task's words). A
  group's Coordinator has no web: its projects stay behind its wall.
  Unlike a research session, its web calls are not audited one by one and
  project policy rules do not apply to them; the person's own Claude
  settings and the proxy's refusals (audited) still do. A refused page
  goes to a project's task, as before.
- The runtime passes the web only to a one-shot answer whose spec has it:
  `--tools` gains `WebSearch,WebFetch` and `--allowedTools` allows both,
  since `-p` has no one to ask. Every other answer keeps `Read,Grep,Glob`.

## Amendment 2026-12-11 (2): reads cross the wall, changes ask

Owner, 2026-12-11 ("fix this wall", then "reading is allowed by default,
changing on request, but it can be turned on without asking"): a task of one
group could not even read another group's project to copy it and try a
migration on the copy. Claude Code reads anywhere, and that is the default
the owner wants (security principle, 2026-12-05). This loosens the
2026-12-10 wall; the owner decided it.

- **Reads cross the wall.** An agent reads and searches a project of
  another group as any other folder outside its own, and the folder is
  readable in the sandbox. A command that only reads it (a reading command
  of `policy/reads.rs`) or copies out of it (a plain `cp` with options that
  only copy, to a destination outside every walled folder) is no change.
- **Changes ask the person, at every level, Bypass included**
  (`agents/walls.rs`): an edit, delete or move of a path there, a command
  that names the folder (in full, relative to where its `cd`s lead, or
  from the home folder) and is neither of the above, another server's tool
  that names it and does not read by its name. Every walled project a call
  changes counts: one the person allowed does not let another through. The core decides this
  before the levels do; the hook answers `ask`, so the CLI asks whatever
  the person's own Claude settings allow, and each Claude run gets `Edit`
  ask rules (not deny) for those folders, which a terminal session shows
  in its own prompt. A rule of the person that refuses still refuses.
- **The person can let changes run unasked**: the card's "Always allow"
  offers `WriteFolder(<that project's root>)` `auto` ("Read and write" in
  Settings > Access > Folders, where it can be set too). Only a rule for
  that very folder opens it, not one for a folder holding it; it counts as
  any `auto` folder rule does (with saved answers or a sandbox); a
  `WriteFolder` `deny` of the person's there wins, and then nothing is
  offered.
- The check runs after the person's own rules (a deny of theirs still
  refuses) and before every level's own decision. A command's words are
  placed from every folder its `cd`s may lead to, quotes taken out.
- Lexical, as the folder rules are: a path a shell builds (a variable, a
  glob, braces), a link (a copy out may carry links back in), and keys
  typed into a terminal opened unasked are the sandbox's to keep; in a
  sandbox the folder stays read-only, as every folder rule's folder does.
- **Home still never reads a group's project**: it answers without a
  hook, so its runs get those folders as `Read` and `Edit` deny rules
  (`AgentSpec::hidden`), and its sandbox leaves them out.
- Projects the person joined to a task (ADR 0018), and the project that
  the project's own trusted Claude settings add
  (`docs/specs/claude-folders.md`), are not behind the wall at all.
