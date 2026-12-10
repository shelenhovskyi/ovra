# Scheduled tasks

Status: approved by the owner on 2026-11-27 (project chat, "all useful,
take them"), as opt-in. Decision record: ADR 0017.

## Problem

Some jobs repeat: look for bugs every night, summarize yesterday's changes
every morning. Today the person must start each run themselves.

## What the person sees

- Settings > Agents: a switch **Scheduled tasks**, off. Its hint: "Agents
  start by themselves at the times you set, only while Ovra is open. Each
  run uses your plan like a task you start."
- With the switch on, the project's Settings get a **Schedules** pane.
  Empty, it says what a schedule is and has **Add schedule**.
- The form: Name; What to do (the prompt); Kind: **Research** ("Reads and
  reports, changes nothing", the default) or **Separate copy**
  ("Changes wait in Reviews"); Agent (only when more than one can start);
  Days (Mon to Sun, every day by default) and Time (24-hour `HH:MM`).
- Add schedule has a template, **Add morning summary** (also in the empty
  pane, offered until the project has a schedule of that name): it fills
  the form with a Research schedule, every day at 08:00, and a prompt kept
  in `ui/src/schedules/templates.ts` that summarizes the last 24 hours of
  commits and uncommitted work and names at most five things for today.
  The person saves it as any other schedule and may change any field.
- Each schedule's row: name, "Every day at 03:00" or "Mon, Wed at 09:30",
  the next run, the last run's outcome ("Started", "Skipped: the last run's
  changes still wait in Reviews", "Missed: Ovra was not running"), and
  **Run now**, **Pause**/**Resume**, **Edit**, **Remove**.
- A scheduled session's row in the agents list and History says
  "Scheduled · <name>".

- The form's **Starts**: "At set times" (days and time), "When a check
  fails on my pull requests" or "When an issue gets a label" (with a Label
  field; Separate copy is off there: "Not for issues: anyone can write
  one."). An event's row says "When an issue has the label “bug”" (no next
  run line unless paused), and has no Run now. A look that
  failed shows as "Could not start …: Could not read GitHub: …".

## Core

- Protocol domain `schedules.*` (`protocol/schedules.rs`):
  - `schedules.enabled` / `schedules.set_enabled { enabled }` answer
    `schedules.enabled`; setting sends `schedules.changed { project: null }`.
  - `schedules.list { project }` answers the project's schedules, oldest
    first, each with `next_ms` (`None` while paused or switched off).
  - `schedules.save { project, id?, draft }` makes or replaces one and
    answers it; the draft is checked (name and prompt not empty, prompt
    within the usual size, at least one day, `HH:MM`, a known time zone).
  - `schedules.set_paused { id, paused }`, `schedules.remove { id }`,
    `schedules.run_now { id }` (the person's action: runs even while the
    switch is off or the schedule is paused, with the same skip rules).
  - Event `schedules.changed { project }` after any change or run.
- Kept in `AgentSettings` (`schedules_enabled`, `schedules`), so the store
  needs no change.
- The clock: one task wakes every 30 seconds (tokio time, so tests pause it)
  and fires every schedule whose due time has come and is at most an hour
  old. A due time older than that is recorded as missed and the next one
  computed. Starting a run that cannot get a research place leaves it due,
  so it is tried again on the next tick within the hour.
- Firing reuses the person's paths: `agents.start` with `research` mode, or
  `orchestration.start` with `solo`, with the schedule's agent and prompt.
  The new session gets `SessionInfo::schedule` (the schedule's name).
- Skips: the last run's session is starting, preparing, queued, working or
  waiting for approval; or, for an own-copy run, its review item is open.

- Event schedules (ADR 0017, amended 2026-12-02): a draft has `when:
  null` and `on: {event: "checks_failed"}` or `{event: "issue_labeled",
  label}` (one label, at most 50 characters, no comma or quote, not
  starting with `-`; research only). The clock looks at a due event schedule through
  `Forge::my_pulls` or `Forge::issues(label)` and sets the next look 5
  minutes on (10, 20, 40, 60 after failures in a row). `Schedule::seen`
  keeps the latest 200 handled events (`pr#N@commit`, `issue#N`); `None`
  makes the next look only note what is there, and is set on save,
  resume and switching on. The oldest unseen event starts one run with
  `context::event` (the issue or log as an untrusted item after the
  prompt). It stays unseen while the last run still works or waits in
  Reviews, while research places are full, and while its text cannot be
  read (failed after three looks); a pull request with a check still
  running is not an event yet (one whose required status never
  reports stays pending, so it never starts a run). Events a run started for are also kept in
  memory, so a record that failed to save does not start them again.

## Tests

- Next run: every day, chosen days, a time already passed today, a DST
  change (the local time stays), a bad time zone refused.
- Firing: a due schedule starts a research session marked with its name;
  switched off or paused fires nothing; an old due time is missed and not
  started; a full research cap leaves it due, then skipped after the hour;
  a working last run skips; an own-copy run with an open review skips.
- Requests: drafts are checked; a phone may not use `schedules.*`.
- UI: the switch shows the pane; the form saves a schedule; Run now.
- e2e: turn the switch on, add a research schedule, Run now, and see
  "Scheduled" on the fake agent's session.

## Not done

- Runs while the computer sleeps or Ovra has quit. (Settings > General >
  Open at login and Keep running when closed keep Ovra running with its
  window closed.)
- Other repeat rules (every N hours, monthly).
- Other events (a review asked of me, a release); other remotes than
  `origin`; an own-copy run that starts from the failed pull request's
  branch (after "task after task" lands).
- A coordinator ("Split among agents") or a direct session on a schedule.
- `@` context in a scheduled prompt.
