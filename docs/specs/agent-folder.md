# Files, Git and Terminal follow the agent

Status: approved by the owner on 2026-12-11 (variant A of the variants
page, thread "Show the files and git of the chosen agent's copy").

## Goal

The person wants to see everything an agent has: the whole file tree of the
folder it works in, git there, and a shell in it. Before, the side's
Files, Git and Terminal always showed the project's main folder; only
Changes, Commands, Preview and Logs followed the agent.

## What the person sees

- Beside a task, the project's **Files**, **Git** and **Terminal** show the
  folder of the agent the person looks at, when that agent works in a
  folder of its own: the agent picked in the side (Agents, or the switch on
  Changes or Commands), else the task itself when it works in its own copy.
  An agent in the project folder shows the project, as before.
- The side's head names whose folder it is: a capsule with "Project" or the
  agent's name, blue while it shows an agent's folder. Its menu lists
  Project and every agent of the task with a folder of its own; Project
  holds for that task until the person picks an agent again.
- Files, Git and Terminal carry a small blue dot on the rail while they
  show an agent's folder, so it is never taken for the project.
- **Files**: the agent's tree, folders opened in place, a pressed file read
  only in the tree's place (Back or Esc returns).
- **Git**: the agent's branch, the files it has not committed (a pressed
  one shows its diff) and its latest commits. Read only: the agent commits.
- **Terminal**: a tab of the project's terminal opened in the agent's
  folder, named after the agent, opened once and shown again after. That
  shell is the person's.
- Files and Git are read again as the agent works (each new transcript
  line).
- The Coordinator page and tasks whose agents all work in the project
  folder show no capsule and nothing changes.

## Core

`fs.list_dir`, `fs.read_file`, `fs.list_files` and the read-only
`git.status`, `git.branches`, `git.diff`, `git.show`, `git.blame` and
`git.log` take an optional `session`: the request reads the folder where
that agent of the project works (`Core::folder`, the same place servers and
`terminals.open` use: its copy, or the project's for one in the project
folder). An agent of another project answers `not_found`. Writes keep
naming the project only, so nothing the person does here changes an
agent's folder.

## Security

Only the person's window reads more; no agent gains any reach. The paths
are checked under the agent's folder as under the project's.

## Later

When agents make their own worktrees (Claude's native worktrees, if the
owner approves "native first"), `Core::folder` follows the folder each
step's hook reports (`cwd`) when it is a worktree of the project's
repository; the window needs no change.
