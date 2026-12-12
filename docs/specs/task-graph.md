# Task graph, scheduler and living spec

Status: accepted with ADR 0042 (owner, 2026-12-10, all four decisions of
section 9 as recommended); amended the same day after the owner's review
(decision 2 narrowed for Home, the owner's eight points, a message in the
wrong place); contracts for parts from Orca added 2026-12-11 (owner's yes,
section 6). Code starts with stage 1 once the measurements (thread
"measure every task") have collected their baseline.

## 1. What it replaces

| Today                                                                  | In the graph                                                |
| ---------------------------------------------------------------------- | ----------------------------------------------------------- |
| `START_TASK` text, `start_split` (always a lead)                       | the Coordinator's `start_task` tool; one node needs no lead |
| `spawn_agent` starts a worker at once                                  | adds a node; the scheduler starts it                        |
| `After {on_top, after_keep}` (task after task)                         | edges `builds_on` and `kept`                                |
| `Serves` (an agent's `start_task` in another project)                  | a node in that project with an `answer` edge back           |
| `HAND x` of a group Coordinator, "the rest follows" in a prompt        | nodes in each project, edges between them                   |
| attempts (`attempt_of`)                                                | unchanged, recorded as sibling tasks in the journal         |
| linked repositories of one worker (ADR 0018)                           | one node with `repos`, or one node per repository           |
| board `ask`, `## Needs you` parsing, `Board.from_report`, quote match  | question objects                                            |
| the Coordinator's report state (`lead::Inner`), memory only            | the Coordinator's journal                                   |
| `state::at_work` / `at_work_of` and `kit/status.ts` (one shared table) | one phase function of the graph, sent with the task         |
| briefs retold at each level                                            | the task's spec, read by every agent                        |
| labels in the Coordinator's reply                                      | the Coordinator's tools                                     |

Not replaced: sessions, copies (`Worktrees`), the sandbox and its boundary
(ADR 0026), access levels (ADR 0032), review items, Keep and its checks,
auto-keep with its settings (`review_each`, the Coordinator's `Decides`),
Pace, the agent limit, the per-task cap on workers, notes and lessons (ADR
0034, 0037).

## 2. The model

### Task

```
Task {
  id, started_by: Person | Schedule | Coordinator(scope) | Agent(task),
  title, language,                       // the person's language, set once
  nodes: [Node], edges: [Edge],
  lead: Option<SessionId>,               // present when nodes > 1
  questions: [Question],                 // section 4
  spec,                                  // section 3
  phase: derived, never stored
}
```

- A task lists under its first node's project; its nodes in other projects
  show under it, as `Serves` tasks do today.
- **Projects of a task:** all ungrouped, or all in one group, never a mix: a
  call or card that would add a node across that line (another group, or a
  group project to an ungrouped task, or the reverse) is refused and says
  so. Home reads only ungrouped projects; an ask for a group goes, as the
  person's message by id, to that group's Coordinator (section 6).
- **Who starts the scheduler.** A task's nodes may start, however late, only
  when its origin traces back to a person's action or a schedule they turned
  on (a Coordinator's task from the person's message, an agent's task from a
  task the person started), or to a restart's carry-on of such work (ADR
  0006). The journal records that origin. Stop or Archive of the task drops
  its waiting and queued nodes and withdraws its open questions.

### Node

```
Node {
  id: "n1".., project, repos: [project],      // extra linked repositories (ADR 0018)
  kind: work | answer,
  title, brief: a Parts item of the spec,
  files: claimed paths (as spawn_agent today),
  model, effort,                               // lead's pick, capped by Settings
  level,                                       // see "Access" below
  state, session, copy, branch,
  result: Option<{ answer, commit, cites: [D/C/AC ids] }>,
}
```

- `work` writes in its own copy; `answer` only reads (research, a question
  about another repository) and may run in a read only project's clean copy
  (ADR 0038 amended: reading nodes there, writing nodes never).
- Rework is a new turn of the same node: same session and copy (today's rule
  since 2026-12-08). A new session for a node comes only from a failure
  retry.
- Today's per-task cap on workers over a task's life stays, counted in
  `work` nodes; `answer` nodes have a cap of their own of the same size, so
  reads do not spend the writers' places (cr-tasks 6) and cannot grow
  without end. Measurements decide later whether the caps move.

**Access.** A node in the task's first project runs at the task's level. A
node in another project runs at the level `tasks-in-other-projects.md` item
9 gives (the lowest of the asker's level, Auto and that project's new-task
level; Full access and Bypass never cross by themselves), with that
project's rules and read only setting. A node the lead or a node adds in
another project goes through the `start_task` card or a `StartTask` rule,
with today's two-per-session limit; so does a node the Coordinator adds
because an agent asked for it. Only the Coordinator's own `start_task`,
acting on the person's message, adds nodes in several projects without a
card, and only after the target projects' `Decides` allows starting (a
project that "checks with you" asks first).

### Edge

```
Edge { from: End, to: End, kind: builds_on | answer | kept }
End  = NodeId inside the task, or (TaskId, NodeId) across tasks
```

| kind        | `to` may start when                          | `to` starts from                                |
| ----------- | -------------------------------------------- | ----------------------------------------------- |
| `builds_on` | `from` finished (`request_review` or result) | a snapshot of `from`'s copy (as `on_top` today) |
| `answer`    | `from` ended with an answer                  | the project; the answer arrives as marked data  |
| `kept`      | `from`'s work is kept                        | the project (as `after_keep` today)             |

- Same project for `builds_on` (a copy of one repository cannot start from
  another's); `answer` and `kept` may cross projects.
- **At most one `builds_on` per node** until the integration ADR's task
  branch: a copy starts from one snapshot, so a second `builds_on` edge into
  the same node is refused when added, like a cycle; the lead merges that
  work into one node or chains the nodes instead. Chains (n1 -> n2 -> n3)
  are fine: n3's snapshot of n2's copy holds n1's work. A node with a
  `builds_on` and a `kept` edge starts from its `builds_on` snapshot; the
  `kept` edge only holds its start.
- **Protected changes.** A `builds_on` edge is refused, and a waiting one
  does not start, while `from`'s open changes include protected files or git
  settings (as `on_top` today, `task-after-task.md` item 4): the next agent
  would read them before the person did. Changes that n1 makes after n2
  started reach n2 only as an event, as today for a task on top
  (`task-after-task.md`, "Not done").
- When `from` is reworked after `to` started, `to` hears "n1 changed" as an
  event; bringing the change into `to`'s copy is the integration ADR's (a
  task branch); until then the lead decides, as it does today.
- When `from` fails, is dropped or discarded before `to` started, `to` stays
  `waiting` and the lead gets a question ("n1 failed: retry it or drop
  n2?"); the task's Coordinator gets it while the lead is failed.
- **Today's task-after-task rules, for nodes.** A `builds_on` node's Keep
  waits for its `from`'s Keep ("Keep n1 first"; Keep all keeps them in
  order). When `from` is discarded, dropped or fails after `to` started,
  `to` is held, and so is every node that builds on `to` down the chain
  (they hold `from`'s work too). The lead gets one question with two
  answers: "start n2 again from the project" (a new node with the same
  brief; the edges into and out of the old n2 move to the new one; the old
  one is dropped once the new one started) or "drop n2" (its open work
  discarded, with Undo, and the nodes after it held by the same question). A
  `kept` node whose `from` is discarded gets the same two answers. Without a
  lead the question goes to the person, as `task-after-task.md` does today.
- Edges grant nothing. A cycle is refused when the edge is added.
- An edge may also join the single nodes of two one-node tasks of one
  project (today's task after task). Only the person's action (today's on
  top / after Keep) or the Coordinator acting on the person's message adds
  such an edge, never a lead or a node: it would read another task's
  unreviewed work. Neither task has a lead then, and what would go to a lead
  goes to the person.

### Node states

```
work:    planned -> waiting -> queued -> preparing -> running <-> needs
           -> finished -> review -> kept | discarded
         finished|review -> running        (rework, a clash to resolve)
answer:  planned -> waiting -> queued -> running <-> needs -> answered
any:     -> failed -> queued (retry) | dropped ; -> stopped (the person's Stop)
```

- `waiting`: edges do not hold; no session, no copy, no place taken.
- `needs`: an approval or one of its questions is open.
- `review`: its review item is open (today's item; the integration ADR
  replaces it with the task branch's).
- The task's phase: `working` while a node is queued..running or a check
  runs; `needs you` while a question for the person or an approval is open;
  `review` when items wait for Keep; `done`, `failed`, `stopped`. The core
  sends it with each task; the window, the phone, the notifier and the
  reports stop computing it. `flow-state.cases.json` stays the table it is
  tested against.

### Journals

- **Task journal**: every change of the task (node added, state changed,
  edge added, question asked or answered, spec item written), in order.
- **Coordinator journal**, per scope: held reports and their timer, digests,
  what was reported, retried, asked and answered (today's `lead::Inner`),
  the waiting `HAND` lines of a group.
- Both live in the `SessionStore`, which gains an append-and-read API: a
  change to the service traits, so its own small first step.
- **Versions.** Every entry carries the journal format's version. A newer
  Ovra reads every older version (each format change ships with its reader);
  an older Ovra that meets a newer version leaves that journal untouched and
  shows the task as "made by a newer Ovra", never rewrites or drops it.
- **Size.** A task journal ends with its task (archived tasks keep theirs
  read only). The Coordinator journal has no end, so it compacts: once it
  holds 500 entries, Ovra writes one snapshot entry of what is still live
  (held reports and their timers, digests not yet sent, the reported,
  retried, asked and answered marks, open asks, waiting `HAND` lines,
  unfinished intents) and the entries before it are dropped. A task journal
  compacts the same way if one passes 2 000 entries; its snapshot holds the
  whole spec (every Goal message, criteria, contracts, decisions with their
  Undo state), every node, edge and question with its state, and unfinished
  intents.
- **Updates.** An update restarts the core only while no agent works (ADR
  0040's idle rule), but waiting nodes, open questions, held reports and
  their timers live in the journals and go on after it, as after any
  restart.
- A side effect writes `intent {id, what, target, before, after}` and then
  `done`. `before` and `after` are fingerprints of the files the step
  touches, as Keep already keeps (`reviewed`, the merged fingerprint): most
  of Ovra's steps write files without a commit (a Keep without a message,
  bringing project changes into a copy). A Keep that commits also records
  its commit: one parent, `before`'s head, with an `Ovra-Intent: <id>`
  trailer beside `Ovra-Task`; an agent's own commit message may not carry
  that trailer (refused as `Ovra-Task` is today, `push.rs`). Load reconciles
  every intent without its done by looking first: the files match `before`,
  so the step runs again; they match `after` (and the commit, if one was
  due, is there), so `done` is written; anything else, so nothing changes
  and the lead gets a question (the person, for a one-node task; the task's
  Coordinator, while the lead is failed). Recovery resets only an agent's
  own copy, never the person's checkout or a branch of theirs, and never
  deletes a copy (section 7, C).

## 3. The living spec

Kept by the core in Ovra's data, one per task, written only by Ovra from
tool calls, the person's words and the person's edits.

```
Goal        the person's messages to this task, word for word (Ovra writes)
Criteria    AC1..: what done means, each checkable; met | unmet | open, evidence
Contracts   C1..: what nodes share (an endpoint and its fields, a key, a format)
Parts       a view of the graph: node, project, brief, state
Decisions   D1..: what, why, by whom (person | lead | node | default), Undo state
Questions   open ones, by id
```

- **Authors.** Every item names its author. Criteria, contracts, decisions
  and briefs written by an agent are agent text: escaped as board entries
  are (ADR 0012) and given to other agents inside `<untrusted>` marks with
  the author. No item grants anything; only the person's own words in Goal
  are the person's.
- **Later words win.** Goal lists the person's messages in order. Where a
  later message contradicts an earlier one, the later one stands; the lead
  (or the lone node, in a one-node task) records which earlier words it no
  longer follows as a decision (with Undo), so the change is visible.
- **Criteria checked against Goal.** Criteria are written by the Coordinator
  or the lead, so each names the Goal message it comes from. Whenever
  criteria change, a fresh check runs in the background as today's plan
  check does (`plan_check.rs`: read only, one note to the lead; not a node,
  so it takes no node place). It reads Goal and the criteria only and lists
  what the person asked that no criterion covers, and criteria that ask for
  something the person did not. A gap goes to the lead once as a note; if it
  stays, the criterion list in the spec and the report show it ("not
  covered: no jump on open").
- **Who writes.** The Coordinator's `start_task` creates Goal from the
  person's message by id and may add criteria; the lead adds criteria,
  contracts, parts and decisions with `spec_add` and `spec_change`; a node
  adds decisions inside its own part and proposes changes to a contract. The
  person edits any line on the task's Spec tab; their edit is a decision by
  the person. From the phone the person may answer and Undo, not edit (ADR
  0014's phone limits).
- **Who reads.** Agents read it with `read_spec` (whole, or one section),
  not by path: Ovra's data stays outside every sandbox's boundary (ADR
  0026). A change to an item a node cites, or to its own part, arrives
  beside its next turn as an event.
- **Decisions with Undo.** A decision an agent took where the person could
  have chosen shows as one quiet line with Undo in the task's conversation
  (owner's rule: act, then offer Undo). Undo marks it undone and sends an
  event to the nodes that cite it and to the lead, which decides what to
  redo. Undo never touches git by itself. A decision undone after the task's
  work was kept is a new task's matter: the line offers "Start a task to
  undo it", one press.
- **Size.** One `read_spec` answer and one event carry at most 8 000 bytes
  (as an answer back today, about 4 000 Cyrillic letters). A longer section
  is read in pages: the answer ends with `next: <offset>` and
  `read_spec {section, from}` reads on (offsets fall between characters,
  never inside one); an event that does not fit says which item changed and
  to read it. Goal is never cut or summarised: the person's words are read
  whole, page by page. Only agent-written sections have a size cap, set from
  the measurements; past it, Ovra refuses new items there until the lead
  folds old ones.
- **Not in the repository.** It holds the person's words and decisions
  across projects; in `.ovra/` it would show in git, in every copy and in
  two repositories at once. Export to Markdown is a press on the Spec tab.

## 4. Questions and notes

```
Question {
  id: "q7", task, node: Option<NodeId>, asker,
  to: Lead | Coordinator | Person, text, options, recommended: Option<usize>,
  must_answer: bool,           // the asker's, only ever tightens
  irreversible: bool,          // the core's; true when in doubt
  state: open | answered | skipped | defaulted | withdrawn | moot,
  twins: [QuestionId],         // same settings asked by several parts
  answer, answered_by: person | lead | coordinator | default,
  asked_at, answered_at,
}
```

- A part's question goes to the lead (ADR 0027), which answers or raises one
  gathered question to the person. In a one-node task the node asks the
  person. A lead that cannot answer hands its questions on to the task's
  Coordinator (section 6).
- **The Coordinator answers first.** A question a lead (or a lone node)
  raises for the person goes to the task's Coordinator first. It answers
  when the person's earlier words settle it: the project's notes, the Goal
  and decisions of the task, and the specs and answers of the project's
  other tasks (within its scope, ADR 0038's walls kept). Its answer is
  `answered_by: coordinator`, shown to the person as a decision with Undo,
  and the lead hears which words it rests on. What it cannot settle goes on
  to the person as one gathered question, with its recommendation. Approvals
  (permission cards), Keep and Discard are not questions and still reach the
  person (ADR 0027).
- The lead and the Coordinator never settle a question that is
  `irreversible`, or one where the strictest `Decides` of the task's first
  project and the asking node's project is `Asks`: those go to the person as
  they are.
- Answers carry the id from the card, the task's conversation, the
  Coordinator, Needs you and the phone; the answer wakes the asker, and the
  lead gets a copy (fixes cr-tasks 5).
- `skipped` is the person's Skip (today an answer "Skipped"): answered by
  the person, with no choice made.
- **Twins.** Several parts asking for the very same settings change
  (`settings_twins` today) show as one question; one answer settles them
  all.
- **Words without an id.** Words the person types in the task's reply box
  without quoting a question settle none by themselves, as today
  (`flow-state.md` B, `settle_from_report`): only the lead can tell whether
  they answer one, ask about them ("repeat my questions", owner 2026-12-11)
  or say something else. The lead answers by id what they settled and
  leaves the rest open.
- A part's report items that need someone (today its `## Needs you` sent to
  the lead as text) become questions `to: Lead`.
- `withdrawn` when the asker's node or the task stops, is dropped or
  archived (`flow-state.md` B); `moot` when the asker's newer question
  covers it.
- **Defaults.** Ovra answers with the recommendation only when all of
  today's gates hold (`board.rs` `take_recommended`): the person's switch
  (or the Coordinator's "On its own"), not `Decides::Asks`, not
  `must_answer` (the strictest `Decides` of the task's first project and the
  asking node's project wins: `Asks` in either means no default); and when
  the core finds nothing irreversible about it: a permission card, a
  deletion of data, a push, a security switch, a copyleft dependency, or a
  question it cannot classify are never defaulted. The 30 minutes count
  while the computer is awake, so a person away overnight is not answered
  for at wake by a timer that ran while it slept. A default is a decision
  with Undo and is never the person's words: it settles no review (ADR
  0030), is not `MessageFrom::Person` (ADR 0025), and consents to nothing
  later.
- **Notes channel** (built half on branch `claude/project-thread-t7f2er`,
  9a37900, by the thread "service notes"; checked on Claude Code 2.1.341).
  The user turn holds only words someone wrote: the person's, or a lead's or
  agent's, marked as theirs. Ovra speaks in two other places: fixed facts of
  the task (its language, the node's role and part id) in
  `--append-system-prompt`; per-turn events (a dependency finished, an
  answer arrived, a contract changed, a decision undone, a question
  answered) as marked, capped data in the `UserPromptSubmit` hook's
  `additionalContext`. Providers without the hook (ACP, cloud) get them
  appended, as today.
- **Wakes nobody wrote.** The CLI starts a turn only from a user line, so
  such a wake sends one short Ovra line naming events by id
  (`Ovra: n2 finished; q7 answered.`), with their content beside it. More
  with `read_graph` (nodes, edges, questions, the caller's unread events).
- **The task's language** is set once from the person's first message long
  enough to show it and given to every agent of the task; per-note language
  reminders shrink to a drift check.
- **The Coordinator acts by tools**: `start_task`,
  `pass_on {message_id, to: Task | Coordinator}`, `stop_task`,
  `resume_task`, `archive_task`, `remember`, `plan`. `pass_on` and the Goal
  of `start_task` take the person's message by id: the model chooses, the
  core copies the words (ADR 0025). Its reply text is only words for the
  person.
- **A message in the wrong place.** The person writes in one task words
  meant for another task or project (the owner's case of 2026-12-10). A lead
  or a lone node that sees its person's message is not about its task does
  not act on it: it calls `not_mine {message_id}`, which hands that message
  to the task's Coordinator. It gives agents no new reach: the message must
  be the person's own, in the caller's own task conversation, not handed on
  before; the only target is the task's own Coordinator; no text of the
  agent goes with it. The Coordinator, which already reads the person's
  words, picks where it belongs and uses its own `pass_on` (ADR 0025), or
  answers it, or starts a task.
- In the task it reaches, a passed message is marked "your words, passed on
  from T1", with its origin (computer or phone) kept, so phone limits hold.
  It joins Goal, but answers no open question there, settles no review
  (ADR 0030) and consents to nothing irreversible; "Later words win" counts
  it only once the person writes there themselves or leaves the Undo line
  standing. The person sees one quiet line where they wrote, "Passed on to
  <task>", with Undo: Undo takes it out of that task's Goal and sends that
  task's lead an event, never touching git. Part of the measurements' set of
  typical asks.

## 5. Integration, review by risk, map and learning: room left for them

Not decided here; each gets its own ADR before its stage, with its own owner
questions. The graph only keeps room for them:

- **Integration** (owner's item 4): a task branch per repository, nodes
  merged into it by Ovra, checks on the merged result, `builds_on` from the
  task branch, a checker with a fresh context per repository marking
  criteria met or unmet before review. Open there: check output reaching
  agents (`review-check.md` keeps it from them today), the check command
  read from the main checkout only, the checker's level, Keep of a task
  branch instead of parts (`keep-all-parts.md`).
- **Review by risk and one inbox** (item 5): today's auto-keep, its settings
  and the owner's 2026-12-08 decisions (protected files at Auto, pushes at
  Auto) stay the base; work across repositories stays the person's Keep
  unless the owner changes ADR 0030 there.
- **Project map** (item 7) and **learning** (item 9) read the graph and the
  measurements; nothing in the model depends on them.

## 6. Scheduler and scopes

- **Start rule.** A node starts when its edges hold and a place is free
  (agent limit, Pace, the computer's room, the work-node cap), in a task
  started as section 2 says. A read only project refuses `work` nodes at
  every level.
- **Model.** The lead's pick or the role default, capped by Settings; raised
  one step after a node's second failure (never to Fable by itself, never
  past Settings, never when the person chose).
- **One Coordinator.** `Coordinator { scope: Project | Group | Home }`: one
  implementation, one tool set. Its scope says what it reads and where its
  `start_task` may put nodes. Home reads and starts tasks only in ungrouped
  projects; for a group it passes the person's message on by id (`pass_on`)
  to that group's Coordinator, which starts the task there. An ask that
  spans an ungrouped project and a group is split: Home keeps the ungrouped
  part and passes the same message on for the group's part, telling the
  person in one line. So Home never holds one group's content while writing
  another's task.
- **Short path.** A task of one node starts no lead: the node is the task,
  asks the person, and reports to the Coordinator (today's solo task,
  started by the Coordinator too; short-path notes 2026-12-10). Two nodes or
  more get a lead, which receives the nodes' questions, failures and clashes
  (ADR 0027).
- **The task's Coordinator** is the Coordinator that started it, else the
  Coordinator of its first project. It takes what a lead cannot.
- **A one-node task that grows.** Nodes are added by the Coordinator (on the
  person's words), by a lead, or by a node's own `start_task` in another
  project (card or rule, as today). A lone node that finds more work in its
  own project asks its task's Coordinator (`ask`, `to: Coordinator`), which
  adds the node. When the second node is added, Ovra starts a lead with the
  spec and a digest Ovra builds from the journal (node states, decisions,
  open questions; agent-written items marked as such), not the first node's
  conversation. The first node goes on as the lead's first part, in its own
  session and copy. Its questions already put to the person stay with the
  person; its new ones go to the lead.
- **When the lead cannot answer.** A question `to: Lead` wakes the lead at
  once (a busy lead hears it beside its next turn). If the lead's turn that
  read it ends without an answer, or 10 awake minutes pass, the question
  goes to the task's Coordinator, which answers it or asks the person. A
  lead that failed after its retries (today's three tries of a passing
  error, at 1, 4 and 15 minutes) is `failed`: its nodes keep working, their
  questions and failures go to the task's Coordinator, no new node is added
  until the person or the Coordinator resumes the lead, and the report says
  the lead failed.

### Contracts for parts (from Orca, 2026-12-11)

Taken from Orca's orchestration (stablyai/orca, MIT; owner's yes
2026-12-11, items A1 to A7 of the comparison). Each holds today, before
the scheduler, and carries over to nodes.

- **A lead sleeps until mail** (A1). Mail is a part's report
  (`request_review`, `commit`), its question, its failure or stop, a stuck
  hint, a kept or discarded note, and the person's words. A part's turn
  that ends with none of these wakes nobody: Ovra handles it (the finish
  note below). The lead never polls `list_agents` or sleeps in Bash to
  wait.
- **A report belongs to its dispatch** (A2). A dispatch is one assignment
  of a part: the lead's brief or `send_message`, or the person's message
  to it. A `request_review` records the copy (its tree) it describes. When
  a later dispatched turn changes the copy and ends with no request of its
  own, the earlier request is void (a turn that leaves the copy as it
  found it voids nothing, whatever changed the copy meanwhile; a turn is
  judged from the start of the earliest turn whose end was not read, such
  as one cut off by a relaunch): the item waits for the part's next
  `request_review`, and neither the lead's `settle_review` nor Ovra's Keep
  takes the half-done copy, nor anything while that end is being read. In
  the graph, a node's `result` carries its dispatch number, and only the
  current dispatch's result moves the node to `finished`.
- **One report contract** (A3). A part with changes ends each dispatch
  with exactly one `request_review` (`Done:`, `Checked:`, `Left:`): also
  when what it found is bad news, and also when a long check still runs
  (`Left:` says so). It does not finish only when it cannot go on; then
  `Left:` says what blocks it. A part that reads changes nothing and its
  last message is its report. A part that ends a dispatch with changes, no
  request and no open question of its own gets one finish note from Ovra
  that asks for the request, or for what blocks it; that counts as a
  failed attempt.
- **Three failures stop a part** (A4). A failed attempt is a failure that
  is the part's own: not one Ovra retries by itself (a passing error such
  as a busy service, ADR 0006; a plan without Fable going on on Opus), nor
  one only the person can fix (sign in, limits, billing, access); or an
  end without the report above. After the third, Ovra sends no
  finish note, the lead's `send_message` no longer resumes or reaches it,
  and the lead hears once: plan another way (another part with a new
  brief, within the task's cap) or ask the person. The person's own
  message to the part still reaches it and clears the count; the part's
  own `request_review` ends a run of failures too, its lead's on its
  behalf does not. In the
  graph: the node is `failed`, and a retry is a new node. The count lives
  in memory and starts again after a restart.
- **Nesting depth only the person changes** (A5). A task that an agent
  started with `start_task` is one level deeper than the task of the agent
  that started it; a person's or schedule's task is level 0. `start_task`
  from a task at level 4 is refused with that reason, at every access
  level and by every rule. No agent tool or setting an agent can ask for
  raises it.
- **The first answer wins** (A6). A question has one answer. A second
  answer with other words, from anyone (the person, an agent, Ovra's
  default, a settle from the conversation), is refused as
  `answer_conflict` naming the first; the same words again (a retried
  call, a double press) are refused saying nothing changed, so the answer
  is never delivered twice. A change of mind is a new message or note (the
  person's Change posts one), never a second answer. The rule lives where
  the board adds an entry, so no path can skip it.
- **A part's built-in question goes to its lead** (A7). Parts run without
  Claude's `AskUserQuestion` (ADR 0027): the lead cannot see it. If the
  "native first" approach gives it to parts, Ovra turns each call into a
  question `to: Lead` with its options before the tool answers, so the
  part keeps working; until that routing exists the tool stays off for
  parts.

## 7. Scenarios on paper

From the person's transcripts 2026-12-03..08 (`transcript-review/` and
`real-flows-2026-12-07/` in the project's files). "By hand" marks a step
left to the person, with its justification.

### A. A task across two repositories (CR task, strings.csv)

Ask (2026-12-04, in equip_iOS): "CR-4: show the price per unit; add the row
to strings.csv in product-docs". The lead could not touch product-docs and
asked the person to paste the row by hand; once `start_task` existed, the
product-docs task's answer never came back (real-flows 5).

1. The person writes to the group's Coordinator. It calls `start_task` with
   Goal = that message, AC1 "price per unit on the paywall", AC2 "row
   `paywall.unit_price` in strings.csv for every locale", C1 "key
   `paywall.unit_price`, value `%@ / unit`", n1 `work` in equip_iOS, n2
   `work` in product-docs. Both projects' `Decides` allow starting. n2's
   level is the cross-project minimum.
2. Two nodes, so a lead starts; both nodes start at once (no edge: both cite
   C1). Neither needs the other's code.
3. n2 asks "add it to the deprecated `strings_old.csv` too?" (q1, to the
   lead). The lead answers from the spec ("no: Goal names strings.csv"), q1
   answered by lead; the person hears nothing.
4. Both finish. Review: two items, one per repository, under one task, one
   bar "Keep all 2" (today's multi-repository bar).
5. By hand: Keep all 2, one press. Justified: work across repositories is
   the person's Keep (ADR 0030, `auto-keep.md`) until the owner decides
   otherwise in the review-by-risk ADR. Before: a pasted row, a second task
   opened by hand, an answer that never came back.

If product-docs is **read only**: n2 is refused with that reason; the
Coordinator offers "Start a task in product-docs" (ADR 0038), one press,
justified by the person's own wall. An `answer` node there (read the CSV's
format) is allowed.

Cross-group variant: equip_iOS in group A, product-docs in group B. The call
is refused: "product-docs is in another group". By hand: the person starts a
separate task there, justified by the group wall.

### B. A dependent agent (figma-check after CR-4; iOS after the backend)

Case 1 (transcript 2026-12-08 item 2, cr-tasks 1): parts worked from copies
of the project; figma-check's kept file replaced the person's CR-4 edit, and
"2 parts changed" was raised five times for a part already kept.

1. The lead plans n1 "CR-4 layout" and n2 "match Figma", edge n2 -> n1
   `builds_on`, and writes D1 "Figma wins on spacing" (author lead, Undo
   offered).
2. n2 waits with no copy and no place. n1 finishes; n2's copy is made from a
   snapshot of n1's copy, so CR-4 is inside it.
3. Overlap alarms count only nodes with no path of edges between them: n1
   and n2 never raise one.
4. The person edits CR-4's file in the project while n2 runs. Ovra's Keep
   (Auto) of n2 meets lines both changed: as `keep-all-parts.md` (amended
   2026-12-08) says, Ovra brings the project's change into n2's copy with
   conflict markers and n2's agent combines both; n2 goes
   `review -> running -> review`. The person's edit is never replaced. A
   person's own Keep leaves those files out, as today.
5. The person presses Undo on D1. n2 and the lead get "D1 undone"; the lead
   sends n2 rework; n2 is the same session and copy.

Case 2 (short-path notes, "HAND ios AFTER backend"): n1 `work` in backend,
n2 `work` in spark-ios, edge n2 -> n1 `answer`, C1 "POST /auth/apple {token}
-> {session}". n2 starts when n1 answers; n1's answer reaches n2 as marked
data beside its first turn, C1 through `read_spec`. If n1 fails, n2 stays
waiting and the lead gets q2 "n1 failed: retry or drop n2?"; the person is
asked only if the lead cannot decide. By hand: nothing. Before: "the rest
follows" lived in a prompt and nothing waited.

### C. Recovery after a restart (the 18:02 test run, held reports)

State when Ovra quits (2026-12-04 18:02, flow audit 2026-12-10): n1
`running` mid-turn with a `run_long` test run; n2 `review` with an Ovra Keep
merging the project's change into its copy (intent written, no done); n3
`waiting` on n1; q4 open to the person, recommended option, gates on, 20
awake minutes old; the Coordinator holding a report of another task, its
timer 4 minutes from firing.

On start: replay the Coordinator journals, then each task journal, then
reconcile:

1. n1 `running`: resumed with Ovra's note, as `go_on_after_restart` does
   today; its long run lives on when only the window restarted (ADR 0040),
   or is reported cut off in that note.
2. n2's merge intent without done: the target is n2's own copy and its files
   still match the intent's `before` fingerprint, so bringing the change in
   runs again. Had they matched `after`, `done` would be written; had they
   changed some other way, nothing would change and the lead would get a
   question.
3. n3 `waiting`: edges checked again, still waits.
4. q4: open, 10 awake minutes left; the timer starts again from the
   journal's count. A default then says "taken while you were away" with
   Undo.
5. The held report and its timer are in the Coordinator journal: it is sent
   once, in 4 minutes; reported and answered marks stop doubles.
6. A copy with an intent and no done is attached if it exists, else the step
   runs again; recovery never deletes a copy (it goes to Clean up).

By hand: nothing, unless the agent's account is signed out (the existing
Sign in card).

### D. A message in the wrong place

The owner, 2026-12-10, wrote to one thread what was meant for another, and
that thread passed it on; the owner asked whether Ovra would do the same. In
Ovra: the person writes in task T1 "the paywall copy should say per month,
not per unit" while T2 does the paywall.

1. T1's lead reads the message: it is about T2's work, not T1's. It calls
   `not_mine {message_id}` and does not act on it.
2. The project's Coordinator sees the message, finds T2, and calls
   `pass_on {message_id, to: T2}`. T2's lead gets "your words, passed on
   from T1"; T2's Goal adds them. T1 shows one quiet line "Passed on to
   Paywall copy" with Undo.
3. Had no task fit, the Coordinator would answer or start a task.

By hand: nothing. Undo is there if the lead was wrong.

### E. More cases from the transcripts

| Case (source)                                                      | In the graph                                                          |
| ------------------------------------------------------------------ | --------------------------------------------------------------------- |
| The same Needs you in 9 reports (cr-tasks 3)                       | one question object; reports cite its id; asked once                  |
| A person's board answer did not wake the part (cr-tasks 5)         | an answer wakes q's asker; the lead gets a copy                       |
| The lead answered in English after compaction (2026-12-08, 3)      | the task's language in every agent's system prompt                    |
| A read-only question made a part (real-flows 6)                    | the Coordinator answers itself or starts one `answer` node, no lead   |
| A part asked for review with no changes (cr-tasks 4, read-redmine) | a `work` node with no diff ends without a review item                 |
| 9-worker cap spent on small reads (cr-tasks 6)                     | reads are `answer` nodes, outside the work-node cap                   |
| "Fixed", only an animation turned off (2026-12-08, 7)              | AC "no jump on open" open in the spec; checked in the integration ADR |
| Protected files: Done pressed three times (2026-12-08, 1)          | one question object with the file; settled by today's Auto keep rules |

## 8. Stages

Each stage lands alone, with the scenarios as core tests on the fake agent
once the stage they need is in. Nothing else changes orchestration while a
stage is open. Any stage that changes `tools.json` (stages 4 to 7) needs the
independent reviewer's verdict before it lands.

0. **Baseline** (thread "measure every task"): tokens, time, handoffs,
   Discards and reworks per task, and the set of typical asks. Done when it
   has recorded at least 5 days and 30 tasks of the person's normal work,
   with every metric present on each task.
1. **Journal storage.** `SessionStore` append-and-read API, its fake and its
   store (service trait change, its own push).
2. **Graph in shadow.** Graph types and journals; today's tasks, workers,
   `After`, `Serves` and attempts written into the graph as they change; the
   phase computed from it and compared with today's (`at_work`,
   `flow-state.cases.json`), differences logged. No behaviour change. Done
   when every case of `flow-state.cases.json` agrees and 3 days of the
   person's normal work log no difference that is not explained and fixed.
   Built in `orchestration/graph.rs` (types, journal entries, replay) and
   `orchestration/shadow.rs` (each task change written to `task/<id>`,
   "working" compared with `state::at_work_of`, differences in the journal
   `shadow/differences`). Known, explained difference: a task waiting for
   another's Keep is `waiting` in the graph but at work today.
3. **Notes channel** (finish branch t7f2er) and the task's language field:
   how events will reach agents, before anything sends them.
4. **Question objects** (the question-objects thread's draft, not on dev):
   ids, lifecycle, answers by id, defaults with the gates of section 4, the
   Coordinator answering a lead's question first. Behaviour changes here:
   who wakes on an answer.
5. **Scheduler starts nodes.** `spawn_agent` adds a node; `after_keep` and
   `on_top` become edges; the Coordinator journal replaces `lead::Inner`;
   recovery from journals (scenarios B1, C as tests).
6. **Spec.** `read_spec`, `spec_add`, `spec_change`, the Spec tab, decisions
   with Undo; briefs point to parts.
7. **One Coordinator.** Scopes, Coordinator tools, short path, cross-project
   nodes and edges, the group rule, `pass_on`, and `not_mine` for a person's
   message meant for another task (scenarios A, B2 and D as tests); label
   parsers go.
8. Then the follow-on ADRs of section 5, in the owner's order.

## 9. Owner decisions this needs

1. The model as a whole (ADR 0042): architecture.
2. Home and a group start tasks themselves, with nodes in several projects
   of one group or ungrouped projects (amends ADR 0038; the owner's own item
   2). Recommended: yes. Narrowed 2026-12-10 after the owner's review: Home
   reads and starts tasks only in ungrouped projects, and passes a group's
   ask to its Coordinator.
3. The spec lives in Ovra's data, read through a tool, not in the
   repository. Recommended: yes, with Export.
4. Defaults after 30 minutes keep today's gates and count awake time.
   Recommended: yes (a tightening of today's timer, which counts sleep).

## Assumptions

- Contracts are text items in the spec, not checked types.
- Attempts keep their own model (several solo tasks); the graph only records
  them.
- Two different groups in one task are refused rather than asked.
