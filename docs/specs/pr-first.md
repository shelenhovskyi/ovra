# Tasks land as pull requests

Status: the owner picked variant E of the variants page on 2026-12-11
("do E, with GitLab at once"). The
page is `pr-in-app-2026-12-11/index.html` in the project files. ADR 0045
holds the decisions and amends ADR 0010. Builds on `docs/specs/pr-flow.md`,
`docs/specs/agent-push.md`, `docs/specs/task-git.md` and
`docs/specs/auto-keep.md`.

## Problem

A task's work lands in the person's folder by Keep. Nothing is on a
server until someone commits and pushes. Work is lost if the computer
breaks or the person stops using Ovra, and teams can't use GitHub's or
GitLab's review, branch protection and CI on it. Ovra can already open a
pull request, but that path is hidden in More, ends on GitHub's site for
review and merge, and has no GitLab.

## Goals

- In a project whose `origin` is on GitHub or GitLab, and whose `gh` or
  `glab` is signed in, a task lands as a pull request ("merge request"
  on GitLab; the UI says MR there). The task gets one PR. Its branch is
  pushed and the draft PR opened at the task's first kept change. Every
  later kept change updates it.
- Everything the person would do on the server happens in the task.
  Diff in the review view, checks, review comments shown as line notes,
  Ask for changes, Merge.
- Agents do the follow-through: a failed check, a comment from someone
  with write access, or a conflict with the base goes to the task's agent.
- Merging is the Coordinator's, under an agreement the person makes once
  per project ("how should I merge here?"). Without one, merging asks.
- Keep stays where a PR can't happen, and says why in one line.
- Where CI runs is a per-project choice. It uses the server's own
  mechanisms; the recommended mode runs checks locally while the PR is a
  draft, and on the server before merge and on the base branch.

Not goals: reviewing other people's PRs in Ovra (variant C), forks,
forges other than GitHub and GitLab (Gitea, Bitbucket: same trait,
later), direct (folder) tasks, multi-repository tasks in the first round
(step P8), a GitHub App or bot account for agents (later, ADR 0010's
note).

## Where a task lands

`More.lands` per project (Coordinator setup, More), one of:

| Value            | Meaning                                                            |
| ---------------- | ------------------------------------------------------------------ |
| `auto` (default) | `pull_request` when the forge check below passes, otherwise `keep` |
| `pull_request`   | always a PR; a task waits with one line when the check fails       |
| `keep`           | today's Keep (and today's `after_keep`)                            |

The forge check: `origin` exists, its host is GitHub or GitLab (below),
and that CLI is installed and signed in for the host. It is read at
the task's first Keep and kept on the task (`Task.lands`); a
`pull_request` project whose check fails refuses that Keep with the
reason and decides nothing, so the next Keep after a sign-in lands. A PR is not
opened in the middle of a task that started as Keep. The person's words
for one task ("just keep it here", "open a PR") win over the setting, as
for `after_keep` today; the Coordinator's START_TASK line carries it.

Keep for one task, without a line: a folder (direct) task, a
multi-repository task (until P8), a remote machine without the CLI. With
the line "Kept here: <reason>": the forge check failed under `auto`, and
the reason has one press ("Sign in to GitHub" opens a terminal with
`gh auth login`, the way `pr-flow.md` does today).

Until step P6 puts the task's PR bar in the window and holds the
first push below Auto for the person's Keep, Ovra's default is `keep`;
P6 makes it `auto`. Until step P4 opens a public repository's PR when the task is ready, `auto` keeps the
work here of a repository the forge does not call private, and
`pull_request` refuses its Keep with that reason. A task that another
task starts after (`task-after-task.md`) keeps in the folder until P4
counts a merge as kept.

`after_keep` stays for `keep` projects. Under `auto` and `pull_request`,
Settings hides it.

## The task's branch and PR

- Branch: the task's own branch name, on `origin`: the branch of the
  first part whose work lands (`ovra/<task>/<part>`). It is made from the fetched base:
  the branch `origin/HEAD` names, or the branch the project's checkout
  tracks when that differs and is not a task branch.
- **First kept change.** Where a solo worker or the lead's own work
  would be kept today (the person's Keep, auto-keep, the lead's
  `settle_review`), Ovra instead picks it onto the task branch (`pick`
  of `pr-flow.md`: worker's start snapshot as merge base, the kept
  snapshot as theirs, the branch head as ours). It commits as the
  person, without hooks, and pushes, never forced. Then it opens the PR
  as a draft, with the title and body the agent drafted. A part's Keep
  by the lead goes the same way: parts land on the task branch, not in
  the person's folder. One PR per task.
- **Later kept changes** update the branch the same way (`pr.update`
  today), against the head Ovra last pushed. That head is kept in one
  place, on the review item whose work landed last; the task names that
  item, and `pr.update` and the agent's approved push move it there. A
  PR the person opened for an item before its Keep becomes the task's. If someone else pushed to
  the branch, the update stops. The task's agent is told to bring that
  commit in, as `pr.ask_update` does today.
- **Discard a hunk** after it was pushed: Ovra commits the reverse of
  that hunk on the branch at once, without an agent turn. A squash merge
  hides these commits from the base.
- **The person's folder is not written** by landing. The top bar's
  "N to get" brings the base in after a merge (`docs/specs/main-moved.md`).
  When the person's checkout is on the base branch and clean, Ovra
  fast-forwards it by itself after a merge.
- **Public repositories.** The forge says whether the repository is
  private (or internal); a visibility it does not name counts as
  public. In a public repository the branch is pushed and the PR opened
  only when the task first asks for review (all parts kept and checks
  passed), not at the first kept change. Until then the task branch
  exists only on this computer, or on `More.backup_remote` if the person
  named one (a private remote, such as a private fork). Pushes to the
  backup remote follow the usual Push rules.
- **Before every push**, Ovra's leak check (`leaks.rs`) runs on the
  diff. A found key stops the push with one line, as it stops a Keep.
- **Offline.** A push that fails for the network is kept as pending and
  tried again with backoff (1, 4, 15 minutes, then when the project
  opens). The task says "Waiting for the network to push", and nothing
  is lost.
- **Labels.** The PR gets the label `ovra` when the repository has it.
  Ovra never creates labels. A draft PR requests no reviewers. When it
  turns ready, it requests the reviewers the merge agreement names, if
  any.

Pushing the task branch is a push to the task's own branch under
`agent-push.md`, by the same rule an agent's push to it goes by:

- A project `Push` rule for the branch decides first: Auto lets Ovra
  push; Deny or Ask holds it for the person's Keep. An unreadable policy
  holds it too.
- Without a rule, Ovra's own Keep (auto-keep, the lead settling alone, a
  Keep that waited for the network) pushes on the person's own machine
  from Auto up, or once the person's Keep opened the task's PR; on a
  remote machine, whose git pushes with that machine's login, never.
  Below Auto the first push waits for the person's own Keep: the item
  says "Keep pushes it to a new pull request", and
  once that Keep opens the PR, the task's other parts held for it go on
  by themselves. (Built this way instead of a separate Push card: the
  Keep bar already waits in the task, so the person presses once where
  they look.)

Protected files keep their tick: a kept change with protected files
waits for it, as `pr.create` does today (`include_protected`).

## Ready for review

When the task asks for review (the lead's report, or a solo worker's
`request_review`) and the project's checks passed in the copy, Ovra marks
the PR ready (`gh pr ready`, GitLab: drop `Draft:`). That starts server
CI in the recommended CI mode. Ovra does it once, when the task settles as done
with its work on the PR (no part open), and says so on the task's
board; a failure is a board line too.

## Follow-through by agents

All of it goes to the task's lead (the solo worker in a solo task) as an
Ovra message. All server text is framed as untrusted data, as issue text
and CI logs are today.

- **Failed check**: the end of its log (as `pr.send_log`, 200 lines,
  32 KiB). It goes by itself the first and second time a check fails on
  a new head. After that the task stops with one Needs you line: "Checks
  still fail on #212 after two fixes".
- **Comments**: review comments and review bodies since the last batch,
  in the line-note format of the review view (file, lines, the line's
  text, author, comment). They go by themselves only from authors with write access
  (GitHub `authorAssociation` OWNER, MEMBER or COLLABORATOR; GitLab
  access level Developer and up). Other comments show in the task with a
  "Send to agent" press. Comments from the person's own login count as
  theirs.
- **Conflict with the base**: as `pr.ask_update` today, sent by itself
  when the forge says the PR can't merge for a conflict.
- **Replies on the server**: a new IDE tool `reply_on_pr` (lead and
  worker; group `git`; loads on search) takes `comment` (the id from the
  batch) and `text`. Ovra posts it only when the merge agreement says
  "reply on the server". Otherwise it is kept as a draft on the comment
  in the task, with a Post press. Every posted reply ends with the line
  "— via Ovra agent". It is posted as the person, and each one is a line
  in the audit log.

## Merging: the agreement

`More.merge` per project, set by the person's answer or a Coordinator
SET line they applied:

| Value          | Ovra merges by itself when                     |
| -------------- | ---------------------------------------------- |
| `ask` (unset)  | never: Merge waits for the person's press      |
| `unless_risky` | ready, green, mergeable, and not risky (below) |
| `when_green`   | ready, green and mergeable                     |

With a flag `replies` (post agents' replies on the server).

**The question.** The first time a PR of a project is ready, green and
mergeable while `More.merge` is unset, the Coordinator asks one
`must_answer` question: "How should I merge pull requests here?". The
options are "Merge when checks pass, ask me only for big or risky ones
(recommended)", "Always ask me before merging", "Merge everything that
passes", and the person's own words. The answer sets `More.merge`;
own words (in its card or in the Coordinator conversation) and Skip,
which Ovra does not read as a rule, set `ask`, so nothing merges
unasked and the question does not come again. Ovra asks it on
the task's board, at most one waiting per project; a setting chosen
elsewhere meanwhile (More, a SET line) answers it at once, and either way the
project's green pull requests are looked at again at once. Only the
computer answers it. Later words ("merge these yourself", "stop
merging") come back as a SET line, as other More settings do today.

**Risky** is one rule in the core, shown in the Merge card when it
holds. It holds when any of these is true: a protected file; a
dependency manifest or lockfile (`warnings.rs` already knows them); more
than 30 files or 1,000 changed lines; a `review.warnings` entry that
would hold Ovra's own keep (a weakened test, a silenced check, a key; an
edited test line that is not an assertion only shows); a commit on the
branch that Ovra did not push. It is read from the pull request's own
diff, from where its first commit was built to the head Ovra pushed,
whoever's push put the change there. The agreement merges only after a
run of checks was seen on that head since the PR turned ready or took a
push, every check passed (skipped or none count only after ten quiet
minutes), and the server calls it mergeable. A ready PR is followed
until it merges, so a merge made on the server closes the task's work
too.

**How it merges.** The method is the repository's: the one it allows,
in the order squash, merge, rebase, unless the repository says
otherwise. The branch is deleted after a merge when the repository
deletes branches on merge, and otherwise by Ovra for its own `ovra/`
branch. Merging:

- `head` must equal the commit the person or the agreement looked at
  (`gh pr merge --match-head-commit`, GitLab `sha`), so a newer push is
  never merged unseen.
- Never `--admin` and never any bypass. Branch protection, required
  reviews and required checks always decide; Ovra waits on them.
- If the repository allows auto-merge (GitHub) or "merge when pipeline
  succeeds" (GitLab), Ovra turns that on instead of polling to the end.
  A repository with a merge queue gets the PR queued. When a check fails
  or someone else pushes, Ovra stops that merge: auto-merge goes off,
  and a PR already in the merge queue is taken out of it
  (`dequeuePullRequest`; `--disable-auto` alone leaves it queued).
- The person's Merge press works at any level. The phone has no Merge
  (as it has no Keep), and can't change `More.merge`.
- An agent never merges. Only Ovra does, on the person's press or by
  `More.merge`; no tool merges.

**After a merge**: the task is "Merged #212" and done. Its copies are
cleaned up and the PR's branch deleted (as above). The person's checkout
fast-forwards when clean and on the base. Undo on a merged task prepares
a revert PR (`git revert` of the merge commit, picked onto the fetched
base, pushed as `ovra/revert-<n>`) and merges it under the same
agreement. Under `ask`, Undo leaves the revert PR waiting for the
person's Merge.

## Where CI runs

`More.ci` per project. Ovra never edits workflow files itself: they are
protected. A mode that needs a line in them starts a normal task, "Run
CI only for ready pull requests", whose PR the person sees and merges.

| Mode                  | Task branch                   | Ready PR and base          | How                                                                                                                                                       |
| --------------------- | ----------------------------- | -------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `ready` (recommended) | the project's checks, locally | server CI                  | GitHub: `if: github.event.pull_request.draft == false` and the `ready_for_review` event; GitLab: a rule on `ovra/` branches with `CI_MERGE_REQUEST_DRAFT` |
| `base`                | locally                       | server CI only after merge | GitHub `branches-ignore: ['ovra/**']`; GitLab: a rule on the branch name                                                                                  |
| `all`                 | server CI on every push       | server CI                  | nothing (today)                                                                                                                                           |
| `agent`               | locally for small changes     | server CI                  | small pushes carry `[skip ci]` (GitHub) or `-o ci.skip` (GitLab); the agreement's risky rule decides what is small                                        |

The setup task also proposes `concurrency: cancel-in-progress` (GitHub)
or `interruptible: true` (GitLab) when the workflow has none. Required
checks on the base are never turned off.

## The forge for each host

The `Forge` trait (`crates/services/src/forge.rs`) gains a kind and the
calls below. `crates/forge` picks the CLI by the remote's host. It uses
`gh` for `github.com` and hosts `gh auth status` knows, and `glab` for
`gitlab.com` and hosts `glab auth status` knows. Neither known: no
forge, so Keep.

New calls (both CLIs; GitLab through `glab api` with fields as `-f
key=value`, never a token, never `--show-token`):

| Call            | GitHub                                                                                                                                          | GitLab                                                                                                  |
| --------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------- |
| `repo`          | `gh repo view --json visibility,squashMergeAllowed,mergeCommitAllowed,rebaseMergeAllowed,autoMergeAllowed,deleteBranchOnMerge,viewerPermission` | `projects/:id` (visibility, merge_method, squash_option, remove_source_branch_after_merge, permissions) |
| `ready`         | `gh pr ready`                                                                                                                                   | `PUT merge_requests/:iid` title without `Draft:`                                                        |
| `merge`         | `gh pr merge --squash/--merge/--rebase --match-head-commit [--auto] [--delete-branch]`                                                          | `PUT merge_requests/:iid/merge` with `sha`, `squash`, `auto_merge`                                      |
| `comments`      | `gh api` review comments, reviews, issue comments of the PR                                                                                     | `merge_requests/:iid/discussions`                                                                       |
| `reply`         | `gh api` reply to a review comment, or a PR comment                                                                                             | a note on the discussion                                                                                |
| `delete_branch` | `git push origin --delete ovra/...` (own branches only)                                                                                         | the same                                                                                                |

Existing calls get a GitLab twin: `status` (`glab auth status
--hostname`, login and state only), `create`, `find`, `view` (pipeline
and jobs as checks), `failed_log` (job trace, the same caps). Issues and
event schedules on GitLab are not in this round.

The sandbox hides `glab`'s configuration as it hides `gh`'s:
`.config/glab-cli` and `Library/Application Support/glab-cli` join
`KEYS_IN_HOME`. `GITLAB_TOKEN` is not on the environment allowlist (it
never was). This is a tightening and goes first.

## Shape

- Protocol `pr` (Rust and TS): `ForgeKind { github, gitlab }` on
  `GhStatus` (renamed `ForgeStatus`, alias kept for the UI until it
  moves) and on `PullRequest`. `PullRequest` gains `ready`, `merged`,
  `merge_agreement_risks: Vec<Risk>`, `comments: Vec<PrComment>`.
  New requests: `pr.merge { task, head }`, `pr.send_comments { task, ids }`,
  `pr.post_reply { task, comment, body }` (posts only while the waiting
  draft still says `body`, the words the person saw; else a conflict),
  `pr.task { task }`, `pr.undo_merge { task }`. The
  task, not a review item, owns the PR: `Task.pull_request`.
- Team `More`: `lands`, `merge`, `replies`, `ci`, `backup_remote`.
- Core: `orchestration/land.rs` (where a Keep goes, the branch, the
  first push and PR, updates, hunk reverse commits, pending pushes),
  `orchestration/follow.rs` grows the server follow-through, and
  `orchestration/merge_pr.rs` (agreement, risk rule, question, after
  merge, revert). `publish.rs` keeps the dialog path for `keep`
  projects.
- Audit lines: `pr_opened`, `pr_updated`, `pr_ready`, `pr_merged` (who:
  person or agreement), `pr_reply_posted`, `pr_reverted`.

## Steps

Each step lands on `dev` by itself, with tests on fakes (`MemoryForge`,
fake `gh` and `glab` scripts on `PATH`, a bare local remote). Steps
marked R need an independent reviewer's verdict.

| Step | Area                  | What                                                                                                                    |
| ---- | --------------------- | ----------------------------------------------------------------------------------------------------------------------- |
| P0   | services, protocol    | ADR 0045, this spec, `glab` paths hidden (R), trait calls + fakes, protocol                                             |
| P1   | `crates/forge` (gh)   | `repo`, `ready`, `merge`, `comments`, `reply`, `delete_branch` (R)                                                      |
| P2   | `crates/forge` (glab) | the GitLab twin of every call, host detection (R)                                                                       |
| P3   | core                  | landing: `More.lands`, task branch, first push + draft PR, updates, hunk reverse, public rule, pending pushes           |
| P4   | core                  | follow-through, ready, merge agreement + question, risk rule, after merge, revert (R for merge)                         |
| P5   | `tools.json`, core    | `reply_on_pr` and posting under `replies` (R)                                                                           |
| P6   | `ui/src`              | PR bar in the task (Ask for changes, Merge), comments in the diff, Needs you rows, setup More rows, phone without Merge |
| P7   | core, prompts         | CI modes and their setup task; README, guide, site                                                                      |
| P8   | core                  | multi-repository tasks: one PR per repository, merged together                                                          |

## Walk as the person

1. Start a task in a GitHub project. Nothing to press: the first kept
   change opens a draft PR (below Auto the task's first Keep is the
   person's press; none from Auto up).
2. The task finishes. Its checks passed locally, the PR turns ready and
   server CI runs. A failure goes to the agent, which fixes it.
3. The first time: one question card, "How should I merge pull requests
   here?". This is a choice of the person's goal and risk, so it is
   theirs. One press, and then it never comes again.
4. Under `unless_risky`, Ovra merges and the Coordinator says "Merged
   #212". A risky PR shows the Merge press with its reasons. That press
   is the person's on purpose: it is the only irreversible step.
5. Comments from a reviewer go to the agent by themselves. The person
   presses only to send comments from people without write access, which
   is untrusted text.
6. Signing in to `gh` or `glab` is the only step only the person's hands
   can do. It is one press that opens a terminal with the command.
