# Tasks do the person's git

Status: asked for by the owner on 2026-12-07 ("merge into dev and take the
new tasks"; the real-flows run in `tests/agents/flows`, items 1 to 3).
Builds on `docs/specs/agent-push.md`, `docs/specs/auto-keep.md` and
`docs/specs/pr-flow.md`.

## Problem

People ask a task for git steps in their own words: "commit it and push",
"merge feature/x into dev". Today none of these ends where the person
meant:

1. A worker's git folder is read-only in the sandbox (on purpose, see
   `crates/sandbox-linux/src/plan.rs`), so `git merge`, `git add` and
   `git commit` in its copy fail. The agent asks for another access level,
   which does not help, then asks the person to run git by hand.
2. "Merge feature into dev" ends as the merged files copied into the
   folder by Keep: no merge commit, dev's history lacks the feature.
3. "Commit and push to origin" pushes the worker's own branch
   `ovra/<task>/<name>`, not the branch the person is on.

The worker's prompt even promised "Ovra commits, pushes and merges for the
person" with no way to ask for it.

## Goals

The agent never runs these git steps itself and never hands them to the
person: it asks Ovra, which does them with the person's `git` outside the
sandbox, without hooks, as for pull requests and `push`. No sandbox rule
is loosened.

- **Commit**: a new IDE tool `commit` for workers (`summary`, `message`,
  `push`) asks for review like `request_review` and keeps `message` on the
  item. The Keep of that work (Ovra's automatic one, the person's, or the
  lead's on the person's words) commits what it takes in with it, as
  "Keep and commit" does, on the branch the folder is on. A tool of its
  own, not fields of `request_review`, because `request_review` loads at
  start and the start budget (`docs/specs/tool-groups.md`) has no room.
- **Push**: `commit` with `push: true`. Once the Keep committed, Ovra pushes the folder's branch, as it is, to the same
  branch on `origin` (its upstream's remote when it has one). That is a
  push under the usual `Push` rules: a protected branch such as `main`
  asks on the push card unless a rule names it or the task is at Bypass.
  Never forced: when the remote has commits the folder lacks, nothing is
  pushed and the task's coordinator is told, so it can merge them first.
  A branch without an upstream then tracks the branch it went to, as
  `git push -u` would: nobody connects the two by hand.
- **Merge**: a new IDE tool `merge` for workers puts branch `from` into the
  local branch `into` as a real merge commit, with conflicts resolved by
  the agent in its own copy.

Not goals: rebase, cherry-pick, deleting branches, force pushes, tags,
merges into a branch another task's copy has checked out, direct (folder)
sessions.

## `merge`

| Input      | Meaning                                                                  |
| ---------- | ------------------------------------------------------------------------ |
| `from`     | Required. A local branch, or a remote one as last fetched (`origin/x`).  |
| `into`     | Required. A local branch.                                                |
| `message`  | Optional. Default `Merge branch '<from>' into <into>`.                   |
| `resolved` | Optional. `true` once the agent resolved the conflicts of its last call. |

0. Neither may be a task copy's branch (any `ovra` part, in any case,
   local or on a remote): an agent's work reaches the project only
   through review.
1. Ovra reads both heads. `from` already in `into`: nothing to do, said so.
2. `git merge-tree --write-tree` of the two heads (git 2.38 or later).
   Clean: Ovra commits the tree with the two heads as parents, as the
   person, signed when their config says so, and moves `into` (below).
3. Conflicts: Ovra writes the conflicted files, with git's markers, into
   the agent's copy at their paths and answers with the list: "resolve
   them, then call `merge` again with `resolved: true`". The merge waits
   on the agent's review item.
4. `resolved: true`: both heads must be where step 2 read them (else the
   agent starts again). Ovra takes the conflicted paths from a snapshot of
   the copy (a file the agent deleted is deleted), refuses while any still
   holds a `<<<<<<<` or `>>>>>>>` line and refuses a protected path,
   commits the merged tree with those files, moves `into` and puts the
   copy's files back as they were, so the merge leaves the worker no
   changes to review.

**Moving `into`**: when the person's folder has `into` checked out, Ovra
runs `git merge --ff-only` there without hooks: git refuses if that would
overwrite the person's uncommitted changes, and nothing moves. When another
worktree has it checked out, the merge is refused. Otherwise
`git update-ref` with the old head as the expected value.

**Asking**: a merge only changes the person's local branch, and the old
head stays in the audit line and git's reflog, so it is undone without
loss. A clean merge goes ahead without a card at Work alone, Auto, Full
access and Bypass; at Ask first and Edit files the person allows it on a card
("Merge feature/x into dev", with the files a conflict touched). A merge
whose files the agent resolved asks below Auto: those files reach the
branch without review. A merge that changes a protected file
(`crates/core/src/protected.rs`: startup scripts, hooks, tool settings)
asks below Auto too, and lists those files. At Auto and Bypass neither
asks (owner, 2026-12-08, replacing the 2026-12-07 rule): the agent could
run the same `git merge` itself there, as in Claude Code alone. File names with control or text-direction characters are
refused. A resolved file keeps the merged tree's mode, and a link must
keep its target. On a remote machine every merge asks. A project below its repository's top
merges nothing: what a merge changes is read from the project's folder.
A merge's marked files never outlive the worker's turn: when the turn
ends with the conflicts unresolved, Ovra puts the worktree back. Until
then the worker cannot ask for review, push or publish, and the item
cannot be kept.

Every merge is a `branch_merged` line in the audit log, with the branch,
the old and new head.

## Commit and push on Keep

- The message and `push` are kept on the review item (`ReviewItem.commit`,
  `ReviewItem.push`). The decision bar says "Keep and commit" or "Keep,
  commit and push" instead of "Keep".
- A Keep with a message of its own (the person's "Keep and commit")
  uses theirs. A Keep that took in nothing commits nothing.
- The push runs after the Keep's commit, asked through the worker's
  session like `push`; a session that ended pushes nothing and says so.
  What goes out is the folder branch up to the Keep's own commit, and
  only while that is still its head (earlier unpushed commits of the
  person's go with it, as `git push` would send them): a Keep that committed nothing, or a branch that
  moved on since, pushes nothing and says so. The card lists the files
  from the remote's head to it and refuses names with control or
  text-direction characters.

## Prompts

Workers learn, in `agents/roles/worker.md`, that their git folder is
Ovra's: never `git commit`, `merge`, `push`, `rebase` or `checkout`; use
`commit` (with `push`) for "commit"/"push" asks,
`merge` for "merge X into Y", and `push` only for a branch of their own.

## Security

- The agent gets no write access to any git folder; Ovra's git runs
  without hooks (`core.hooksPath` emptied), as for `pick` and snapshots.
- A merge only joins commits that already exist plus the agent's resolved
  files, which are checked like review files: protected paths are refused.
- The push is the existing push path: rules, protected branches, the card
  that says pushed code runs in CI, lease, never forced.
- `tools.json`, the merge code and the push after Keep are security code
  and need an independent reviewer agent's verdict.

## Steps

- TG.1 Worktrees: `merge_branches`, `commit_resolved`, `advance`; fakes.
- TG.2 Core and IDE tool `merge`, audit line, approval at the lower levels.
- TG.3 `commit`, Keep commits, push after Keep,
  decision bar words.
- TG.4 Prompts, user guide, README.
