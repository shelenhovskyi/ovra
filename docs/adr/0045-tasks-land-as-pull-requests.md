# 0045. Tasks land as pull requests, merged under an agreement

- Status: accepted (owner, 2026-12-11: variant E of the variants page, "with
  GitLab at once")
- Date: 2026-12-11
- Spec: `docs/specs/pr-first.md`
- Amends: ADR 0010 (merging from Ovra, GitLab through `glab`, comments read
  and replied to, pushes and PRs without a click under the project's
  setting)

## Context

A task's work lands in the person's folder by Keep and reaches a server
only if someone pushes it. The owner wants a task's work to live on the
server from the start, so it survives leaving Ovra, and wants the
server's review, branch protection and CI used. The pull request should
be reviewed and merged inside Ovra, agents should do the follow-through,
and merging should be agreed with the person, not set in a switch. GitHub
and GitLab are both needed from the first round.

## Decision

- In a project whose `origin` is on GitHub or GitLab, with that forge's
  CLI signed in, a task lands as one pull request by default
  (`More.lands = auto`). Its branch is pushed, and a draft opened, at
  the first kept change. Later kept changes update it. The person's
  folder is not written by landing. Keep stays for every case where a
  PR can't happen, and says why. In a public repository the PR opens
  only when the task asks for review.
- These pushes and the PR they open follow the Push rules of ADR 0010's
  2026-12-07 amendment: the task's own branch, never forced, no card
  from Auto up, one card per task below it, protected files behind the
  person's tick. Ovra's leak check runs before every push.
- Merging is done by Ovra, never by an agent and no tool merges. It
  happens on the person's press, or by the project's merge agreement
  (`ask`, `unless_risky`, `when_green`), which the Coordinator asks for
  once per project and the person can change in words. The risk rule is
  one rule in the core. A merge names the head commit it saw, never
  bypasses branch protection (`--admin` is never passed), and uses the
  server's auto-merge or merge queue where the repository has one. The
  phone can't merge or change the agreement.
- Comments and failed checks from the server go to the task's agent as
  untrusted data. Comments go by themselves only from people with write
  access. An agent's reply is posted as the person only under the
  agreement's `replies` flag, marked "via Ovra agent", one audit line
  each. The new IDE tool `reply_on_pr` is security code.
- `crates/forge` drives `glab` as it drives `gh`: the person's installed
  CLI, unmodified, never `--show-token`, no credentials read, the
  repository named on every call. The sandbox hides `glab`'s
  configuration as it hides `gh`'s.
- Where CI runs is a project setting. Ovra changes no workflow file
  itself: a CI mode that needs one is set up by a normal task whose PR
  the person sees.

## Consequences

- A merged task can't be undone by restoring files. Undo prepares a
  revert PR under the same agreement.
- Projects without a forge keep today's flow unchanged.
- More `gh` and `glab` calls run on the person's rate limit, so polling
  stays limited to tasks in sight or waiting, and backs off.
- Review by hunk becomes commits on the task branch. A squash merge keeps
  the base's history clean.
