# Ovra keeps a task's changes

Owner's decision (2026-12-03): by default the Coordinator keeps a finished
task's changes, and a setting switches back to the person's own Keep.

## Behaviour

Settings > Agents, "Keep changes": **Automatically** (default) or **After I
review them**. The core keeps the choice (`AgentSettings::review_each`,
`review.auto_keep`, `review.set_auto_keep`; the phone cannot change it).

With Automatically, Ovra keeps an item as the person's Keep would, without a
commit, so Undo works until a commit takes the files in
(`orchestration/auto_keep.rs`). It looks when the worker's turn ends, when a
worker asks for review while idle, when the project's check
(`.ovra/check.json`) passes, and when the setting is turned on. It keeps only
when all of these hold:

- the item is a worker's, in its own copy, open, and its agent asked for
  review; the agent is idle;
- no check of it is running; when the project defines a check, a saved
  run passed on these very files (a failed, stale, not-run or dropped
  check waits, and so does a check file that cannot be read);
- it has changes, none of them protected (at Auto and above protected
  files are kept with the rest, owner 2026-12-08) or waiting for the
  folder task, and no change to git hooks or config (or one that could
  not be compared; at Auto and above only for an agent a sandbox held);
- no file clashes with the project, except a part of a split task whose
  files merge cleanly (Keep merges them, as Keep all does). A clean merge
  never holds it, whatever else the part holds (protected files at Auto
  and above too) and whether or not the merge brings anything new (a
  part that already holds the project's changes); only lines both sides
  changed (which go to the part's agent to combine first), a file one
  side deleted or a binary file, or a pushed part do. The task's lead
  keeping a part on its own follows the same rule (2026-12-11);
- `review.warnings` finds nothing but edited tests that lost no assertion
  (a deleted or skipped test, a removed assertion, a silenced check or
  changed check config hold it; owner, 2026-12-05; so does an added line
  that looks like a key or password, until the person calls it fine);
- the task has no open question to the person, is not one of several
  attempts at one prompt, does not span repositories, and was not stopped;
- the person has not taken the item in hand: asked for changes, discarded
  a part, brought the project in, or undone a keep or discard. New work
  after a discard, or after an item the person took in hand, waits too;
- nobody else is keeping it: the person's Keep and Ovra's take turns, and
  Ovra reads the item again just before it copies anything.

Before it keeps, Ovra reads the agent's `Checked:` line. When it says the
work was not checked ("Not checked", "Not reproduced", "None"), Ovra sends
the work back to its agent once, asking it to check (for a bug: see it
before the fix and not after) and ask for review again; it keeps the
work after that, checked or not, so nothing new waits on the person. The
lead and the Coordinator call a bug fixed only when such a check passed:
kept is not fixed (owner, 2026-12-08, transcript review item 7).

Anything else waits for the person exactly as before. When the item itself
is the reason (protected files, git settings, a check that has not passed,
a weakened test, files the project changed too that do not merge), the
core says which in `ReviewItem::held`, and the decision bar's line names it:
"Not kept automatically: cart.js changed in your project too." A weakened
test or check names the file, line and rule: "Not kept automatically:
tests/a_test.rs:1 skips a test." The
person's Keep needs no look at the changes first (owner, 2026-12-03):
"Show changes" stands beside it, and Undo takes it back. Keep and commit,
which cannot be undone, still waits until the changes were on screen. A task in the
person's folder always waits: its changes are already there.

A part whose every change is already in the project's folder (the lead,
the person or another part copied it there) closes by itself when a turn
of its task ends, whatever the setting: nothing is left to decide, so no
card waits for the person. Only a part that asked for review and that the
person did not take in hand; one that changed git hooks or config (unless
it acted as the person) or holds files Ovra never copies still waits.
Ovra records it as kept without copying or committing anything and the
lead hears so; with nothing copied there is no Undo for it, and the
person's Undo stays with their own last Keep (2026-12-11).

Ovra's keep is recorded as `auto_kept` in the audit log, the item carries
`ReviewItem::auto_kept`, the decided bar says "Kept automatically.", and the
task's coordinator hears that Ovra kept it. Pushes and commits still ask.

## Assumptions

- No check file means nothing to wait for: the worker's own "Checked:" line
  is what the person reads. A project that wants a gate adds a check.
- A "ready for review" notification can still show for a moment before the
  keep; it goes once the item is decided.
