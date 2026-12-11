# Stuck agents and work cut off by a quit

Status: approved 2026-11-27. The owner picked "notice a stuck or looping
agent, and resume a task after a crash or restart" from the list of
improvements and said to take it; the details are the agent's choice.

Long agent turns fail quietly in two ways people complain about: an agent
that goes in circles (the same failing command again and again) or sits
silent, and work that is simply gone after the app closes or crashes.

## Stuck hints

The core watches each working session's current turn
(`crates/core/src/agents/stuck.rs`) and keeps `SessionInfo.stuck`; changes
go out as `agents.stuck { session, stuck }`. Four hints, first match wins:

- **Silent**: nothing from the agent (no message, no streamed text, no
  change of state) for 10 minutes while it works. A long build looks the
  same, so the words say both.
- **Repeating**: among the turn's last 12 finished tool calls, the same call
  (tool and input) got the same result (output and error flag) 3 times.
  A rerun that gets a new result is progress, not a loop.
- **Failing**: the last 5 tool calls in a row failed.
- **Spinning** (owner 2026-12-10, "tokens go, the diff does not grow"):
  a session whose work is to change files (not a research session, not a
  task's lead) made 30 tool calls, its helpers' included, that repeat a
  call (the same tool and input) it made since a file of its last changed,
  or its finished turns that made no new call read and wrote 8 million
  tokens since then. A call that reads or runs something new is progress
  (amended 2026-12-11: a part that only reads a long history was told it
  goes in circles on every step past 60). A file changes when an edit,
  delete or move call succeeds, or, for a worker in its own copy, when the
  copy's watch sees any change (a command that writes too). This count
  goes across turns and a message, so a lead that sends a worker back
  again and again is seen; the person reads "It may be going in circles:
  it repeated N steps and no file changed." and the lead hears it as the
  other hints.

Ovra's own IDE tools (`mcp__ovra__*`, a coordinator asking about its
workers while it waits) and subagents' calls (parallel helpers may run the
same thing) do not count. A message from the person starts the count
again; a turn that ends, or any other state than working or waiting for
approval, clears the hint. The hint is never kept across restarts.

It is only a hint: Ovra never stops or nudges the agent itself.

A task's lead hears each hint of a part once, not each new count
(amended 2026-12-11: a note on every step past 60 woke the lead each
time): the repeating, failing and silent hints once a turn (the repeating
one once per call), spinning once until its steps or tokens double, and
again after a file changed. The note's first line is short ("Worker docs
may be going in circles."), the one the person reads; the counts and what
to do are on the next line, for the lead only. A lead that finds the part
fine ends its turn without a word, and words it writes anyway in a turn
that only such notes started fold under their line.

UI, while the session works (not while it waits for approval, which needs
the person anyway): the row in the task list shows a `Stuck?` pill; the
transcript's live line gets one quiet line under it, such as "It may be
going in circles: it ran make 3 times with the same result. Stop it, or
send it a hint." Stop and the reply box are where they always are.

## Work cut off by a quit

When Ovra loads its sessions, those that still ran when it last quit or
crashed become `stopped` as before. Those that were in the middle of a turn
(`starting`, `working`, `waiting_for_approval`) and whose agent reported its
conversation id also get `SessionInfo.interrupted`. A session that had
finished its turn (`idle`) is not interrupted: it waited for the person
anyway. Any later run clears the flag.

`agents.resume_interrupted { project, session? }` continues `session`, or
every interrupted session of `project`, with Ovra's note as the next
message ("Continued after Ovra closed in the middle of this turn", then
words for the agent to check what is done before going on). Coordinators go
first, so that their resumed workers have someone to report to. Each one is
an ordinary `agents.resume`: the agent limit, accounts and cleaned-up
worktrees apply, and one that cannot continue is answered under `left` with
the reason, while the rest go on. It answers `agents.resumed { resumed,
left }`. The phone cannot call it, like `agents.resume`.

## Going on by itself

Amended 2026-12-06 (owner took item 8 of the 2026-12-06 list, "tasks
survive a restart"): the person no longer presses Continue after a restart.
Once the core is built, the daemon and the app call
`Core::go_on_after_restart`, which continues, with the same note, each
session this load found cut off (`Sessions::take_cut_at_load`). The work
was started by the person, so this is the person's start going on, not a
new one.

- Only what Ovra's last run left mid-work: a session an earlier run cut
  off, which was not continued then, keeps waiting for the person.
- The person's line to the project Coordinator that Ovra closed before
  answering goes to it again, as they sent it (same level, account,
  phone limits), with a note that part of it may be done (2026-12-09).
  Once: a line cut off again says "Ovra closed before the Coordinator
  answered; send it again".
- Coordinators first. A part with no free place under the agent cap waits
  for one, oldest first, ahead of queued parts; it shows as cut off
  meanwhile, and Continue still works.
- A session of a task someone stopped is never continued.
- Each goes on at its own access level, account and copy (`agents.resume`);
  one that cannot (its account was removed, its copy cleaned up) stays cut
  off, and Continue says why.
- A lead that had finished its turn and only waited for its parts
  (`idle_at_quit`) is not woken at start; when one of its parts reports,
  it goes on with that report, as it would have without the restart. A
  part continued this way reports its turn's end to the lead like one its
  lead asked.
- A part whose long run (ADR 0029) or background work the quit cut off is
  cut off too, and goes on the same way.

`agents.resume_interrupted` stays for what could not go on by itself.

UI: over the task list, one line "2 agents stopped when Ovra closed." with
"Continue all"; the row's state reads "Stopped when Ovra closed"; an
interrupted session's detail offers "Continue" above the usual "Resume
with a message".

## Limits

- An agent process that reports its own end before Ovra's process is gone
  (a clean exit while Ovra quits) is saved as ended and is not marked
  interrupted.
- Queued and preparing sessions had no agent yet and are not resumed;
  they show as stopped.
