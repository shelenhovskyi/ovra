# Folders Claude's settings add to a project

Status: built (owner's ask, 2026-12-11).

## Problem

The person's Claude settings for a project can name more folders Claude
works in (`permissions.additionalDirectories`, the same as `--add-dir`).
The owner's process template names its desktop app that way. Ovra ignored
this setting in three places, so its agents and Coordinator treated the app
as another project and asked for "a separate task in the app's project":

1. The Coordinator's answers load only the account's settings
   (`--setting-sources user`), never the project's local file.
2. A task's copy is a git worktree, and the untracked
   `.claude/settings.local.json` is only in the main checkout. Claude reads
   that file from the main checkout for every worktree (Claude Code 2.1.211
   and later). Ovra fingerprinted the copy's own (missing) file, so the
   copy's settings never matched what the person trusted, and the copy ran
   with the account's settings alone: no project settings, hooks or extra
   folders.
3. The role prompts said that work in any other folder goes through
   `start_task`.

## What Ovra does

- `agent-runtime/src/project.rs`: in a git worktree,
  `.claude/settings.local.json` is read and fingerprinted from the main
  checkout, as Claude reads it (not on Windows, where Claude keeps it with
  the worktree). A copy of a trusted project is trusted with the same
  settings. The main checkout counts only when git's own links agree: the
  worktree folder's `gitdir` names the copy and its `commondir` names the
  main checkout's `.git`. Otherwise a `.git` file that an agent rewrote
  could choose which settings load.
- `core/src/agents/claude_dirs.rs`: reads `additionalDirectories` from the
  account's `settings.json` and, once the person trusts the project, from
  its `.claude/settings.json` and `.claude/settings.local.json`. `~/` and
  relative entries are resolved. A folder Ovra would not keep as a folder
  rule is left out: a hidden or system folder, the home folder itself, a
  pattern. So is a folder that holds the project or is inside it.
- Every Claude session of the project gets these folders: tasks and their
  parts (in their copies), the Coordinator's answers and its own turns.
  Each folder is passed as `--add-dir` and can be read in the sandbox.
- Ovra decides there as Claude does in its working folders. Reads run
  unasked. An edit runs unasked only where the task's level edits its own
  files unasked (Edit files and above); at Ask first it asks. The person's
  own `deny` for a folder inside, and a project set to read only, still
  hold.
- The wall between groups (ADR 0038) opens only for a whole walled project
  that the project's own trusted settings name. A folder that only the
  account's settings name, which apply to every project, never opens a
  wall. A folder inside a walled project, or one that holds a walled
  project, is left out. Home's answers never read past Home's own wall.
- The role prompts say that Claude's additional working directories are part
  of the project. Agents work there directly, and `start_task` is only for
  other folders.

## Assumptions

- Agents change an added folder in place, not in a copy of it, as Claude
  Code itself does. Those changes do not come up in the task's review. The
  owner asked for this: the agent may work in the app the settings name.

## Limits

- Inside a sandbox, a session can read these folders but not write to them,
  as with any folder rule. Writing there needs a session that runs without
  a sandbox, which is the default on a Mac.
- At Full access, a shell command that first `cd`s into such a folder still
  asks, as for any folder outside the task's own. At Auto, Claude decides
  this itself.
