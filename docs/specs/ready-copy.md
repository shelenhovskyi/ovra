# A copy ready ahead

Status: built 2026-12-02. The owner approved it with the forgotten features
list (item 12, "pre-warmed worktrees").

## Problem

A project with setup steps (`docs/specs/worktree-setup.md`) makes every new
task wait: a new copy, the `.worktreeinclude` files, then `pnpm install` or
`cargo build` before its agent says a word. Most of that wait is the same
every time.

## Design

1. **What.** For each project whose copies run setup steps, Ovra keeps one
   copy made and set up ahead, with no task, at
   `<worktrees>/<project>/ready/<n>` on the branch `ovra/ready/<n>`. Projects
   without setup steps get none: their copy is quick.
2. **Taking it.** A worker that starts from the project as it is now takes
   it instead of making its own: the copy's branch is renamed to the
   worker's, and its branch, index and tracked files are reset to the
   worker's start snapshot (`Worktrees::reuse`; no hook runs). Ignored files
   the setup made (`node_modules`, `target`) stay; the worker's setup is
   skipped. The copy stays where it is, so paths the setup wrote into its
   files stay true; its block of ports goes with it.
   - When anything the setup reads changed since the copy was made
     (`.ovra/`, `.worktreeinclude`, a `.gitignore`, a file the setup steps
     name such as a script, a package manifest or lock file, a toolchain
     file), the copy is removed and the worker makes its
     own, as before.
   - A task that follows another one, a task across several repositories,
     a worker that waits for disk space and a task in the project's folder
     never take it.
3. **When it is made.** Once a task of the project made a copy (or the
   person turned the switch on), Ovra makes the next one after each take
   and whenever an agent of the project stops working, while fewer agents
   work than the limit and the computer is not under pressure
   (`docs/specs/agent-resources.md`). It does not take a place itself, so a
   task the person starts meanwhile goes first. Its setup runs exactly as a
   worker's (the pod of its folder, the project's allowlist and caches, a
   worker's sandbox). A setup that fails leaves no copy; the next task makes
   its own and shows the failure as today.
4. **Keeping it fresh.** The copy is not remade when the project moves:
   taking it moves it to the project of that moment, which costs one
   `git reset`. Only a change to what the setup reads makes it useless.
   Files `.worktreeinclude` copies (such as `.env`) are as they were when
   the copy was made.
5. **On or off.** Settings > General > Copies has "Keep a copy ready" for
   the open project, shown only when its copies run setup steps, with what
   the copy uses on disk once made. It is on unless the project's setup is
   heavy: a copy made ahead whose setup took more than 5 minutes or that is
   over 2 GiB is removed, and none is made until the person turns it on.
   Turning it off removes the copy at once (no question: it holds no one's
   work).
6. **Removing.** The copy is locked like a worker's, so the person's
   `git worktree prune` leaves it, and it is not listed under "Copies left
   behind". A copy that cannot be removed (a file the setup made that git
   ignores, outside an ignored folder) is left there and listed, for the
   person to remove. While a worker takes it, the copy stays on record as
   taken, so it is never listed in between. A copy left half made or half
   taken when Ovra stopped is removed when Ovra starts again, and a removed
   project's copy goes with it.

## Protocol

- `orchestration.ready {project}` answers `ReadyCopy {needed, on, state,
  disk}`; `orchestration.set_ready {project, on}` sets the person's choice
  and answers the same. `state` is `none`, `making` or `ready`. Both are
  refused from the phone.
- `Worktrees::reuse(root, dir, branch, base)`.

A project without `.ovra/worktree.json` gets no copy made ahead; Settings
offers the steps Ovra suggests from its lockfiles with one Use press
(`ReadyCopy.suggested`, `orchestration.use_setup`;
`docs/specs/worktree-setup.md`, "Suggested steps").

## Not done

- More than one copy per project, or one per agent kind.
- Copies ahead for tasks across several repositories and for a task on top
  of another.
- Copying `.worktreeinclude` files again when they change in the main checkout.
