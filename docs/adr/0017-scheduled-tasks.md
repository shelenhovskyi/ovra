# 0017. Scheduled tasks: agents that start at times the person set

- Status: accepted (owner, 2026-11-27); amended 2026-12-02 (event
  schedules, owner's choice A)
- Date: 2026-11-27

## Context

ADR 0006 says agents start only from a person's action. People ask for
jobs that repeat while they are away: a nightly look for bugs, a morning
summary of what changed, a weekly check of dependencies. Other agent apps
offer this. Today the person must be at the computer and press Start each
time.

## Decision

- A **schedule** is a prompt, a kind, an agent and a time (days of the week
  and a local time of day, in the time zone the person's computer had when
  they saved it). Only the person makes, changes, pauses or removes one, in
  Settings on the computer. Agents have no tool for schedules and a paired
  phone may not use `schedules.*` (ADR 0014).
- **Off by default.** Settings > Agents has "Scheduled tasks". While it is
  off, no schedule starts anything and the Schedules pane is hidden; the
  schedules stay.
- **Two kinds only.** `research` (the default) starts a research session
  (ADR 0013): read-only, changes nothing. `own_copy` starts one agent in its
  own worktree (a solo task): its changes wait in Reviews, where only the
  person keeps them. A schedule never starts a direct session (it would
  change the main checkout unwatched) or a coordinator.
- **Same limits as a person's start.** A research run takes a research
  place and an own-copy run waits in line past the agent limit, exactly as
  the person's own start would. Approvals, policies, the sandbox and the
  netproxy are unchanged: a run that needs an approval waits for the person.
- **No pile-up.** A run is skipped while the schedule's last run is still
  working, or while an own-copy run's changes still wait in Reviews.
- **Only while Ovra runs.** Ovra does not install a system timer or keep the
  computer awake for a schedule. A run may start up to an hour late (the
  computer slept, the research places were full); later than that it is
  recorded as missed, and Ovra never starts missed runs on launch.
- The prompt is the person's own text, written when they saved the
  schedule, and is sent as theirs. Sessions a schedule started carry its
  name (`SessionInfo::schedule`) so lists say "Scheduled".

- **Event schedules** (amended 2026-12-02 on the owner's choice A). A
  schedule may start on an event instead of a time, behind the same
  switch and with the same limits, skips and kinds:
  - **A check fails on my pull requests**: an open pull request of
    `origin`'s repository that the signed-in person opened has a failed
    GitHub Actions check and no check still running (its log is read
    only then). One run per pull request and head commit. Research or own
    copy.
  - **An issue gets a label**: an open issue of `origin`'s repository has
    the label the person named. One run per issue. **Research only**,
    because anyone may write an issue's text.
  - Ovra looks with the person's `gh`, only reading (`gh pr list --author
    @me`, `gh issue list --label`, then `gh issue view` or `gh run view
    --log-failed` for the one event it starts), every 5 minutes per
    schedule while scheduled tasks are on, waiting up to an hour after
    looks that failed. Nothing is sent to GitHub.
  - The first look after a schedule is saved, changed, resumed or switched
    on only notes what is there: events from before start nothing.
  - The prompt is still the person's own. What Ovra read (the issue's text
    or the failed log's end) follows it as Ovra's note inside `untrusted`,
    saying the person did not write or see it. A text that may hold one of
    the project's secrets is not sent and the run fails instead, as nobody
    is there to choose Include.
  - One run per look at most. An event waits for the next look while the
    last run still works or its changes wait in Reviews, while the research
    places are full, and while its text cannot be read (given up after
    three looks). Event schedules have no Run now.
  - An own-copy run on a failed check starts from the main checkout's
    branch, like any solo task; the failed log says which branch failed.

## Consequences

- ADR 0006's rule reads: agents start from a person's action, or from a
  schedule the person made and turned on.
- A scheduled run spends the user's plan limits without the person watching;
  Settings says so next to the switch.
- The core needs local time: schedules keep an IANA time-zone name and the
  core computes the next run with a bundled time-zone database (`jiff`), so
  it reads nothing from the OS for it.
- Runs are not caught up after the computer was off; people who need that
  use a server's own scheduler.
- Event schedules use the person's GitHub login in the background (ADR
  0010, amended the same day): only reads, only `origin`'s repository,
  within their rate limit (at most a few calls per schedule every 5
  minutes). Text from GitHub reaches an agent no person watched start;
  the sandbox, netproxy, approvals and Reviews stay as they are, and an
  issue, which anyone can write, only starts read-only research.

## Amendment 2026-12-07: scheduled runs up to Auto

The owner approved (2026-12-07, list item 5, ADR 0032 item 16): a run
starts at the project's level held at **Auto**, no longer at Work alone.
A schedule at set times has its own **Run at Bypass** switch, off by
default; its runs then start at Bypass. An event schedule never does:
its event's text comes from GitHub, where anyone may write. Neither goes
above what the machine gives (ADR 0016, amendment 2026-12-07).

This changes the consequence above for event schedules: an own-copy run
on a failed check of the person's own pull request now starts at Auto,
outside the sandbox, with the failed log's end as untrusted context, so
Claude's classifier and Ovra's switches, not the sandbox, hold it. An
issue still starts read-only research only. Bypass is refused for a
research schedule, which only reads.
