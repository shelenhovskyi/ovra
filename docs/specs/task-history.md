# Agent history

Status: proposed 2026-11-26. The owner picked "history and search of past
tasks, with a way to continue any of them" from the list of improvements.

People ask "what did the agent do yesterday in this project?" and want to
pick an old task up again. Today the Agents panel lists only the open
project's sessions, a closed one is gone from sight, and nothing can be
searched.

## Behaviour

- **History** is a view in the main area, like Reviews and the Audit log.
  It opens from the Agents panel's header (a clock button, "History") and
  the palette ("Agent history").
- It lists the agent sessions of **every project**, newest activity first,
  grouped by day: Today, Yesterday, then the date. A row shows the task's
  title, the project's name, its status in words and the time.
- One **search field** at the top filters as the person types. Every word
  must appear in the task's title, in what the person or the agent wrote,
  or in the project's name; case does not matter. A row found in the
  conversation shows the matching line under the title, the words marked.
- A **project** menu next to the field narrows the list to one project; it
  starts at "All projects".
- Pressing a row opens that session in the Agents panel, switching project
  first when it belongs to another one. A session the person had closed
  comes back to the panel's list. There the person reads it and, when the
  agent can continue it, types the next message as for any ended session
  (`agents.resume`). Sessions that cannot be continued say so in the panel
  as they do today.
- Nothing in History starts an agent: an agent starts only from the
  person's message in the panel.

## The archive

- **Archive** on a task hides it from the list and ends it; the core then
  removes its separate copies once nothing in them waits for the person
  (`docs/specs/orchestration.md`, "Cleaning up worktrees and branches").
  It asks nothing: a line under the list names the task, says it is under
  "Archived tasks", and has **Undo**, which puts the task (with its parts)
  back on the list and opens it, as opening it from History does. Only a
  split task whose parts still work asks first, since stopping them is not
  something Undo takes back.
- A task whose work the person **kept or discarded** goes to the archive on
  its own once it is not on screen (`ui/src/agents/archive.svelte.ts`): a
  task in one folder or one separate copy when its newest review is kept or
  discarded, a split task when every part's is and none failed to start.
  One that works, waits, is partly kept or was never reviewed stays.
- It comes back to the list when it needs the person again: its keep was
  undone and the same changes wait, or the core kept its copy (git would
  not remove it, for example because of an ignored `.env`); the row then
  says "Folder kept". A task the person archived stays archived.
- Undo keep still works after archiving, until the kept files are
  committed; the copy and its branch go with the archive, so the undo then
  puts the person's files back and the review counts as discarded.
- "Archived tasks" under the list opens History, where every archived task
  can be read and continued.
- In the list (`ui/src/list/groups.ts`, `toEarlier`) every finished task
  that needs nothing from the person goes to Earlier tasks on its own after
  it has been finished for a while (a day by default; never, an hour or a
  week): kept, discarded, no changes and stopped (owner, 2026-12-07: they
  piled up; Earlier tasks still continues a stopped one), and a failed one
  once the person has seen its last reply. A task with replies the person
  has not seen stays. The oldest finished tasks go when Finished holds more than the
  person keeps (20 by default; 10, 50 or all). Both are in Settings >
  Agents. The open task and a card drawn outside its column stay. **Archive
  all** in the Finished column archives every finished task at once, with
  one Undo. A task archived on its own comes back as above.

## Core

- `SessionInfo` gains `started_ms` and `active_ms` (ms since the Unix
  epoch; `null` for sessions saved before them). `active_ms` moves with
  every message and status change.
- `agents.history { query, project? }` answers `agents.history`: at most
  200 entries `{ session, snippet }`, newest `active_ms` first, across all
  projects or one. `snippet` is a line of the conversation around the first
  match, at most 160 characters, with the match's UTF-16 range; `null` when
  the title or project name matched, or the query is empty. The search
  reads a session's texts (the person's and the agent's, without tool
  output) from the store, one session at a time, and only when its title
  and project name lack a word; no index. The core keeps only each
  transcript's end in memory.
- Ended sessions kept per project go up from 20 to 50: history is only
  useful if it reaches back a few days. The oldest ended ones still go
  first.
- The phone companion cannot call it (`companion.rs`): history stays on the
  computer.

## Out of scope

- Full-text search inside tool output and diffs.
- Deleting history entries from the view (a later step; deleting is the
  owner's call).
- Keeping sessions beyond the per-project limit, or a separate archive.
