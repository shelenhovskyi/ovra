# Worktree setup

Status: approved by the owner on 2026-11-25 with the recommended option of
every decision below; task 7 of `docs/roadmap-next.md`.
Builds on `docs/specs/orchestration.md`, `docs/specs/security.md` and
`docs/specs/servers-and-browser.md`. Research: improvement report 1.5 and
`research/git-lsp-gaps.md` (setup scripts) in the project files.

## Problem

A worker's worktree today is a bare checkout of a snapshot commit. It has
no `node_modules`, no build output, no `.env`, and its package caches start
empty, so the first thing every worker does is a slow install, or it fails
because a file it needs is ignored by git. Old worktrees are removed safely,
but nobody sees how much disk they use.

## Goals

- A worker starts in a worktree that is ready to build and test.
- What gets copied in and what runs to prepare it is the person's choice,
  in files an agent cannot change.
- Workers of one project do not download the same packages again.
- Two worktrees never fight over a port.
- The person sees the disk each worktree uses, and nothing is lost when
  one is removed.

Not goals: setup for the main checkout (the person already set it up),
run scripts (servers are `.ovra/servers.json`), moving a session between
the main checkout and a worktree. Where no sandbox exists (a Mac with its
sandbox off, Windows), setup runs without one, as the person's own
terminal would, like their `!` commands (owner's choice 2026-12-06,
`docs/specs/auto-level.md`); never on a remote machine, where it fails
closed and the worker's setup says why.

## Copying ignored files: `.worktreeinclude`

The same file Claude Code and Codex read, so one file serves all three.

- At the project root, gitignore syntax. A path is copied when it matches
  a line **and** git ignores it. Tracked files already come from git.
- Ovra copies before the setup command, outside the sandbox, from the main
  checkout into the new worktree. It never follows a symlink (a link is
  skipped and named in the log, except as below), never copies anything under `.git`, and
  never writes outside the worktree.
- A file is copied as a copy-on-write clone where the file system can
  (`clonefile` on APFS, `FICLONE` on btrfs and XFS; block cloning on ReFS
  waits for copying on Windows), else as a plain copy. Plain copies stop
  at 256 MiB in total; the rest is skipped and listed.
- A folder line (`node_modules/`, `target/`) is cloned only with
  copy-on-write, which costs no space until a side changes. Without it the
  folder is skipped with a note, because a plain copy of `node_modules` is
  how other tools fill a disk in minutes. A cloned folder is recorded as
  one entry, its files neither read back nor listed (reading
  `node_modules` or `target` would cost what cloning saved), and its
  files never block removing the worktree, like an ignored folder's.
  Worktrees live in Ovra's data folder, so cloning works only when that
  is on the same volume as the project; otherwise folders are skipped
  and the log says why.
- Without a `.worktreeinclude` (owner, 2026-12-06), Ovra clones the
  ignored folders named `node_modules`, `target`, `.build` and `Pods` at
  any depth, so a copy starts warm without a file the person writes. Only
  whole ignored folders, only as copy-on-write clones, and nothing is
  reported when the volume cannot clone: the person named nothing. With
  a `.worktreeinclude` they are cloned too, just as quietly (2026-12-11,
  from Orca's shared folders: a list naming only `.env`, as Claude
  Code's users write it, turned the warm start off without a word),
  unless a line of the list reaches into one of them or names it: the
  list then decides what of it comes. `.venv` is not on it:
  a virtual environment holds absolute paths of the folder it was made in.
- Links inside a cloned folder are made again, unread, when they are
  relative, their `..` come only at the start and do not climb above the
  worktree, and no part is `.git` (`node_modules/.bin`, pnpm's layout,
  workspace packages). Other links are skipped and named.
- `.worktreeinclude` joins the protected paths (`PROTECTED_IN_WORK_DIR`):
  an agent in the main checkout could otherwise add `.env` to it and
  read the result in its next worker. This only narrows access.
- Copied files are the person's. `.env` copied into a worktree is visible
  to that worker's agent, which is what the person asked for by listing
  it. The setup dialog says so next to each secret-looking name (`.env*`,
  `*.pem`, `*.key`, `credentials*`) and points to project secrets
  (`docs/specs/secrets.md`) for tokens, which never enter the sandbox.

## Setup command: `.ovra/worktree.json`

```json
{
  "setup": [
    { "command": ["pnpm", "install", "--frozen-lockfile"] },
    { "command": ["sh", ".ovra/setup.sh"], "timeout": 900 }
  ]
}
```

- Steps run in order, each a program and its arguments without a shell,
  in the worktree's root. `timeout` is in seconds, default 600, at most
  3600. A script is just a step that runs a file; a script under `.ovra/`
  is protected like the list itself.
- **Suggested steps** (owner, 2026-12-06). While a project has no
  `.ovra/worktree.json`, Settings > General > Copies offers the steps
  Ovra reads from the lockfiles at its root (not ignored ones): one
  JavaScript step (`pnpm install --frozen-lockfile --prefer-offline`,
  `npm ci --prefer-offline --no-audit --no-fund`, `yarn install` or
  `bun install --frozen-lockfile`, first lockfile in that order), then
  `uv sync --frozen` and `pod install`. One press (Use,
  `orchestration.use_setup`, not from the phone) writes them as the file;
  it never writes over one, a broken one included. With the file, the
  copy made ahead (`docs/specs/ready-copy.md`) works too.
- **pnpm's global virtual store.** Where copies cannot clone
  `node_modules` (not on a Mac, whose APFS can), the suggested pnpm step
  adds `--config.enable-global-virtual-store=true`, so each copy's
  `node_modules` is links into one store instead of a copy per task.
  pnpm marks it experimental; a person who finds a tool that breaks
  removes the switch from the file.
- **Where it runs.** Without a sandbox, as above. Otherwise in a server
  pod of the worktree (the agent's sandbox
  without the agent's state: `docs/specs/servers-and-browser.md`), with
  the project's package caches, through a netproxy with the project's
  allowlist. The steps run the project's own code (`postinstall`,
  `build.rs`), and that code may come from an agent's uncommitted work in
  the main checkout, so it gets no more than the worker will. A refused
  host shows in the log with the same "Allow" as for agents.
- **Environment.** The pod's allowlist (`ENV_PERSON` and `ENV_TOOLS`)
  plus:
  - `OVRA_WORKTREE_ROOT`: the worktree's path;
  - `OVRA_MAIN_ROOT`: the main checkout's path, for scripts that print or
    compare it. On sandboxed platforms it is **not readable** from inside;
    use `.worktreeinclude` to bring files over;
  - `OVRA_PORT`: the first of the worktree's ports (below).
- **When.** After the worktree is created and before the worker's first
  turn. The worker shows `preparing` with the current step and its log.
  A preparing worker counts toward the project's agents-at-once limit: it
  uses the machine like one.
- **Failure or timeout.** The worker does not start. The coordinator's
  `spawn_agent` result (or the worker's status, if it was queued) says
  which step failed with the last 50 lines of its log, so the coordinator
  can retry, start it anyway (`spawn_agent` gains `skip_setup`, a
  `tools.json` change that needs an independent security review), or tell the person. The person sees the same in the worker's row, with Retry and
  Start anyway.
- **Allowed by content** (item G4 of the 2026-12-11 Orca comparison).
  Steps run only while their fingerprint is the one the person allowed
  in this project: SHA-256 over the file (read once: the steps that run
  are the bytes hashed) and every path of the copy a step names
  (`sh .ovra/setup.sh`, `./scripts/setup`, the value of
  `--config=conf/a.toml`; `setup::named_paths`, the one rule): a file's
  whole bytes however large (a file that cannot be read whole runs
  nothing),
  a folder or link inside the copy by where it leads in the copy (so
  every copy of a commit agrees), a link out of the copy by its target
  and the target's bytes; each part length-prefixed
  (`prepare::setup_fingerprint`). A cloned repository, a pulled commit
  or an agent's change to a script therefore runs nothing before the
  person saw it. Steps new to the project, or changed since, leave the
  worker preparing with the steps listed, one line each (an argument
  with a space quoted, control and bidi characters escaped), and
  **Allow and run** beside Start anyway (`orchestration.retry_setup`
  with `allow`, the fingerprint the person saw: refused when the copy's
  steps changed since; not from the phone or the control socket). One
  Allow starts every part that waits on the same fingerprint. The
  coordinator hears the steps as data and may only start the worker
  without them (`skip_setup`). Use on suggested steps allows the text it
  wrote, not what stands in the file later. The copy made ahead runs its
  own steps only when they are the allowed ones. One fingerprint per
  project is kept (`Ready.allowed`, in Ovra's data, never the repo):
  allowing new steps replaces the old ones. Not covered: code a step
  reaches without naming its file (`npm run setup` reads `package.json`,
  `pnpm install` runs lifecycle scripts, `make` reads `Makefile`, `sh -c
  "sh x.sh"`), paths outside the copy a step names directly (`../x`,
  `/abs/x`), what a named folder holds (`node scripts` runs
  `scripts/index.js`; the folder counts by its path), and an allowed step that rewrites a later step's script
  between the hash and its run; those run as the project's code does in
  the agent's own commands.
- Without the file nothing runs, as today. A broken file is an error the
  Agents panel shows; the worker starts without setup and its first
  message says so.
- The Servers dialog's new-project flow (roadmap task 5) can offer to
  create the file with a guess from the lockfiles (`pnpm-lock.yaml`,
  `Cargo.lock`, ...); the person saves it.

## Ports: `OVRA_PORT`

- On Linux each pod has its own network namespace, so two worktrees both
  run `web` on 5173 without a clash; `servers.json` ports stay as they are.
- Where loopback is shared (Windows' sandbox, or sessions without a
  sandbox), each work dir gets a block of 10 ports. `OVRA_PORT` is its
  first, the block is `OVRA_PORT` to `OVRA_PORT + 9`. Ovra hands blocks out
  from 41000 to 48999, skips a block it cannot bind at that moment, keeps
  the block in the worktree's record and frees it at clean-up.
- `OVRA_PORT` is set everywhere the work dir runs code (setup, agent,
  pods), on every platform, so a project's scripts can use it whatever
  they run on. Using it is up to the project.

## Caches

- Package caches (`~/.cargo/registry`, `~/.npm`, `~/.cache/pip`,
  `~/.cache/pnpm`) are keyed by the **project**, not by the session's
  folder: every worktree of a project shares the project's copy. This is
  what `docs/specs/security.md` already says ("each project gets its own
  copy"); today's per-folder key is listed there as a gap, and this fixes
  it. Workers of one project could poison each other's cache, but they
  are equally sandboxed and their work is reviewed; other projects and
  the person's own caches stay out of reach as now.
- The key becomes a hash of the project's id, which also fixes two
  projects sharing one (`/a/b-c` and `/a/b_c`).
- pnpm's store sits in that cache and the worktrees in Ovra's data folder,
  usually the same volume, so `pnpm install` hard-links instead of copying.
- No shared build folder (`CARGO_TARGET_DIR`) between worktrees: cargo
  locks it, so parallel workers would wait on each other. Cloning
  `target/` through `.worktreeinclude` gives a warm start instead.

## Disk use

- Where the volume clones (APFS, btrfs, XFS), a new worktree is made with
  `git worktree add --no-checkout`, and each tracked file that is the same
  in the main checkout as in its base is cloned from there (never through
  a link), so it takes no space until one side changes it. Then
  `git update-index --refresh` hashes the clones and `git checkout -f`
  writes only what is missing or differs, so git, not the clone, decides
  what the copy holds; `post-checkout` then runs as after a plain
  `git worktree add`. Elsewhere (ext4, Windows, a project on another
  volume) git checks out every file as before.
- Each worktree reports its size on disk, counted in the background after
  setup and after each turn, at most once a minute, in at most 2 s of
  walking (past that it says "more than N"). Where the volume tells a
  file's own bytes (APFS `ATTR_CMNEXT_PRIVATESIZE`, Linux `FIEMAP` extents
  not marked shared), only those count, so a fresh clone counts nothing
  and the number is what removing the copy frees (`DiskUsage.exact`); a
  hard-linked file (pnpm) or a compressed extent makes it an upper bound.
  Elsewhere cloned blocks count in full, so the number is an upper bound;
  the UI says "up to".
- The Agents panel shows it on each worker, and the project's total next
  to the capacity line.
- A new worktree is not created while the data folder's volume has less
  than 5 GiB free: the worker stays `queued` with that reason.

## Clean-up

The current rules stay (`docs/specs/orchestration.md`, `Worktrees::remove`):
a worktree goes when its task ended and its items are settled, and removal
refuses ignored files outside ignored folders, which no snapshot holds.
Added:

- `git worktree lock --reason "Ovra: <task>/<name>"` when the worktree is
  made, unlocked just before Ovra removes it, so the person's
  `git worktree prune` or `remove` cannot delete it under a running agent.
- Files Ovra copied in through `.worktreeinclude` and unchanged since
  (same size and hash as when copied) do not block removal: the original
  is in the main checkout. A changed one still blocks and is named.
- Ignored folders (`node_modules`, `target`) go with the worktree; they are
  rebuilt by setup.
- A task ends when the person stops or archives it. Archiving a task
  whose agents already stopped (with Ovra, or on their own) ends it too, so
  its copies go once settled (2026-12-04: such copies stayed for days).
  A task whose agents all stopped by themselves (Ovra quit or crashed, a
  turn was stopped, an agent failed), none waiting to go on, also counts
  as over once none of them did anything for a day, as long as a
  discard's Undo: the person's Continue had that day (2026-12-11: eleven
  settled copies of an interrupted task stayed until Clean up).
- Removal does not wait for someone to open the project: Ovra looks at
  every project's tasks when it starts and then hourly (`tasks::tidy`), so
  a discard whose Undo ran out or a task left alone loses its copies
  within the hour. A copy whose folder is gone counts as settled and its
  record goes. A project whose folder is gone (it was itself a worktree of
  another repository) has its copies removed through the repository they
  belong to; their branches then stay in that repository.
- A removed copy's open review item goes with it: removal waits until the
  copy holds nothing undecided, so what stays open holds nothing to keep,
  and a Keep of it could only fail on the missing folder. Nobody decided
  anything, so no record stays (`after` counts such a copy discarded). An
  item an older Ovra left open over a copy that is gone goes the same way
  at the next `tidy` (2026-12-14: a part's Keep all stopped on "The folder
  ... is missing" in Needs you > Look, with nothing the person could
  press).
- A task left alone that long asks the person nothing more: its open
  questions are withdrawn, without waking its lead, so a lead that failed
  is neither retried nor reported again for it. Continue goes on with it
  and it asks anew what it still needs.
- Removing a project from the list (`projects.remove`) takes its sessions,
  and at the next start its tasks, with it, so its copies go first: its
  tasks end, the Undo of its discards ends and every settled copy goes.
  While one of its agents runs, or a copy holds changes nobody kept or
  discarded, the removal is refused and nothing of the project goes.
- Settings > General > Copies says what the project's task copies and the
  copy made ahead take on disk (`orchestration.copies`, at most 3 s of
  walking). Clean up (`orchestration.clean_up`) ends every task whose agents
  all stopped and removes the copies that are settled; a copy whose work
  waits for the person stays, without its build output (below): a build
  makes that again and it is never the work (2026-12-06: one paused copy
  held a 6.5 GB Xcode build). No confirmation: nothing undecided is
  removed. The side's Monitor then says what went ("Freed 6.4 GB") or why
  nothing did.
- An agent does the same with the `clean_up_copies` tool, without asking
  (owner, 2026-12-08: an agent's `git worktree remove --force` on twelve
  finished copies was stopped by Claude's check and became a question).
  It also removes a stopped copy whose review was never decided when
  every file it changed is in the project's folder with the same content
  (`copies::in_project`), and such copies of the stopped workers of the
  caller's own task. A copy with a file found nowhere else stays, and so
  does every copy of another task that still runs.
- Once the person keeps or discards a copy's latest work and nothing runs
  in it, its build output goes in the background (`Worktrees::drop_built`):
  ignored folders named `.build`, `target`, `DerivedData`, `.next`,
  `.nuxt`, `.svelte-kit`, `.turbo`, `.gradle` or `.parcel-cache`, never
  ones a `.worktreeinclude` copied in (the warm clones made without one
  go like any build output) and never through a link. Inside other ignored
  folders (`build/` with an agent's screenshots), Xcode's build folders go
  too, up to two folders down, found by their `info.plist` naming a project
  in the copy (`xcodebuild -derivedDataPath build/DerivedData`); the rest
  of the folder stays.
- Xcode builds a copy's project into a folder of its own under
  `~/Library/Developer/Xcode/DerivedData`, named after the copy's path.
  When build output goes and when the copy is removed, Ovra removes the
  folders there whose `info.plist` names a project inside the copy, and
  no other (owner, 2026-12-06). Dependencies
  (`node_modules`, `.venv`, `Pods`) stay, so the task can go on; a build
  makes the rest again.
- Leftovers: a folder under `<data>/worktrees/<project>` that no task
  knows (a crash, an old version) is listed with its size under "Leftover
  worktrees". The person removes it there; Ovra never does on its own.

Agents stay inside their worktree as today: the sandbox hides the main
checkout and Ovra's data folder, and `GIT_DIR` and `git -C` lead nowhere
they could write.

## Changes by area

| Step | Area                                    | What                                                                                                                                   |
| ---- | --------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------- |
| WS.0 | protocol, `services.rs`, `protected.rs` | `AgentStatus::Preparing`, setup progress and disk fields, `skip_setup`; `Worktrees::include` and `usage`; `.worktreeinclude` protected |
| WS.A | `crates/worktree`                       | include copy (clones, caps, no links), lock and unlock, size walk, removal that accepts unchanged copies                               |
| WS.B | `crates/servers`                        | run setup steps once in the work dir's pod, with timeout and log                                                                       |
| WS.C | `crates/core/src/orchestration`         | read `.ovra/worktree.json`, preparing state, port blocks, low-disk queueing, leftovers list                                            |
| WS.D | `crates/sandbox-linux`                  | cache key by project; `OVRA_PORT` and the two root variables on the sandbox's own line                                                 |
| WS.E | `ui/src/agents`                         | preparing row with log, Retry and Start anyway, sizes, leftovers                                                                       |

WS.0 lands first; WS.A to WS.D can then run in parallel; WS.E last.

## Tests

- Fakes only (`MemoryWorktrees`, fake `DevServers`): include rules (ignored
  only, links skipped, caps, folders without cloning), setup order,
  timeout with a fake clock, failure report, port blocks never overlap and
  are freed, removal with unchanged and changed copies.
- `crates/worktree` against real git in a temporary folder: lock, include
  copy, size walk (nextest group `git`).
- One e2e on fake agents: a worker shows `preparing`, then starts.

## Decisions for the owner

1. **`.worktreeinclude` may copy secret-looking files such as `.env` into
   a worker's worktree**, where its agent can read them, with a warning in
   the setup dialog. Recommended: yes, because the person lists them on
   purpose and it is the convention agents expect. The alternative is to
   refuse `.env*` and require project secrets.
2. **Package caches shared by the worktrees of one project** (fixes the
   documented gap). Recommended: yes.
3. **`OVRA_MAIN_ROOT` names the main checkout but is not readable inside
   the sandbox.** Recommended: yes; giving setup read access to the main
   checkout would also give it the main checkout's ignored secrets.
4. **A failed setup keeps the worker from starting** (the coordinator or
   the person chooses Retry or Start anyway). Recommended: yes; the other
   option is to start the agent with the failure in its first message.
