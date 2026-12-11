# 0010. Pull requests through the user's installed `gh`

- Status: accepted
- Date: 2026-11-25
- Amended by: ADR 0045 (tasks land as pull requests, merged in Ovra under
  an agreement; GitLab through `glab`)

## Context

People want a worker's reviewed result to become a pull request, with its
CI checks visible in Ovra (`docs/specs/pr-flow.md`). That needs pushes and
GitHub API calls with the person's GitHub account. Ovra could ship its own
OAuth app and keep tokens, or drive the GitHub CLI the person already
installed and signed in to, as ADR 0006 does for `claude`.

## Decision

- Ovra runs the person's installed `gh` and `git` unmodified, outside the
  sandbox, only after a person's click in a dialog that shows what is sent.
  It never bundles, downloads or installs `gh`, and has no GitHub sign-in
  UI. Amended 2026-11-26 on the owner's request ("git checks the server
  itself"): while the git panel is open, Ovra fetches the current branch's
  upstream without a click (`git.fetch`: nothing is sent, only the
  tracking ref moves), and stops trying for a while after a failure, so a
  sign-in prompt does not come back every few minutes. Amended
  2026-11-26 on the owner's request (`docs/specs/task-context.md`, "GitHub
  issues and failed checks"): when the person types `@#` in a message box,
  Ovra reads `origin`'s open issues and the current branch's pull request
  checks with `gh issue list/view`, `gh pr list/view` and
  `gh run view --log-failed`. Nothing is sent and no click dialog is
  shown; the text goes to the agent only as context the person chose.
  Amended 2026-12-02 on the owner's request ("Clone from URL" on the
  start screen, `projects.clone`): after the person presses Clone, Ovra
  runs their `git clone` outside the sandbox into a new folder it makes,
  over https or ssh only (`protocol.allow`, `GIT_ALLOW_PROTOCOL`), with
  no hook, no submodule and no user part in an https address. The new
  project opens untrusted; phones and agents cannot clone.
  Amended 2026-12-02 on the owner's choice (ADR 0017, event schedules):
  while scheduled tasks are on and an event schedule is on, Ovra runs
  `gh pr list --author @me` and `gh issue list --label <label>` for
  `origin`'s repository without a click, every 5 minutes per schedule and
  less often after failures, and for an event it starts a run for,
  `gh issue view` or `gh run view --log-failed`. Only reads; the text goes
  to the agent as untrusted context the person's schedule asked for.
- Ovra never reads, copies or passes on GitHub credentials (`gh`'s hosts
  file, the keychain, `GH_TOKEN`, `GITHUB_TOKEN`, git credential stores),
  never calls GitHub's API itself and never passes `--show-token`. The
  processes inherit the person's environment; `gh` and git find the login.
- Agents get no tool for opening pull requests, and their sandbox keeps
  hiding `gh`'s configuration and token variables. Amended 2026-11-26 on
  the owner's request (`docs/specs/agent-push.md`): a worker may ask Ovra
  to push its changes with the IDE tool `push`. Ovra builds the commit and
  runs the push as the person, after the person's Allow on an approval
  card or a `Push(<remote> <branch>)` rule the person added; never forced,
  never with protected files, and protected branches ask unless a rule
  names them exactly. Amended 2026-12-07 on the owner's approval
  ("security off" list, item 2): a push to the task's own branch goes out
  without a card from Auto up; `Push` rules, "Always allow" and the
  `push_branch` agreement count without a sandbox too (rules on a remote
  machine as well; the level and the agreement still ask there);
  "Always allow" on a push to a shared branch such as `main` offers the
  rule for that branch alone (its switch). Force push still does not
  exist for agents.
- A new crate, `crates/forge`, implements the `Forge` service trait. It is
  the only place that starts processes using the person's GitHub login;
  it is security code and needs an independent reviewer agent's verdict.
- The pull request's commit is built from the reviewed snapshot on top of
  the fetched base branch, as the person, without hooks, and pushed with
  `--no-verify` and never with `--force`, so the agent's code does not run
  outside the sandbox and the person's uncommitted work is not published.

## Consequences

- No Ovra GitHub app, client secret or token storage to protect.
- People without `gh` see how to install it and sign in; nothing else.
- Other forges (GitLab through `glab`) can implement `Forge` later.
- Checks are polled with `gh`, within the person's own rate limit, so
  polling backs off.
