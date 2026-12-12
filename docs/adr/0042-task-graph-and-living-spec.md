# 0042. One task graph, run by a scheduler, and a living spec per task

- Status: accepted (owner, 2026-12-10, with the four decisions of the spec's
  section 9 as recommended); amended 2026-12-10 after the owner's review
  (Home narrowed to ungrouped projects, his eight points); amended
  2026-12-11 with the owner's yes to the contracts for parts taken from
  Orca (decision 8)
- Date: 2026-12-10
- Spec: `docs/specs/task-graph.md` (model, scenarios on paper, stages)
- Amends: ADR 0012 and 0027 (board questions become question objects), ADR
  0018 (linked repositories become nodes of one task, inside groups too),
  ADR 0025 (the Coordinator passes the person's words on by message id,
  through a tool), ADR 0028 (the Coordinator acts through tools, not
  labels), ADR 0038 (Home and a group start tasks, Home reads only ungrouped
  projects; read only projects take reading nodes), and the specs
  `task-after-task.md`, `tasks-in-other-projects.md` and
  `coordinator-lead.md`
- Follow-on ADRs, each with its own owner questions: integration and the
  checker (owner's item 4 and the first half of 5), review by risk and one
  inbox (rest of 5), project map (7), learning from results (9)

## Context

A task today is a chain of agents that talk in text. The person's words go
to a Coordinator, which writes a brief into `START_TASK`; a lead reads it
and writes briefs for parts with `spawn_agent`; parts report in text; the
lead retells to the Coordinator, which retells to the person. Each step
squeezes the context, and details are lost. Who waits for whom lives in
several places that do not know each other: `After` (task after task),
`Serves` (`start_task` in another project), `HAND x` of a group Coordinator
("the rest follows once it is done" is a promise in a prompt with nothing
behind it), attempts, and the lead's own judgement of which part to start
next. Questions to the person are parsed from Markdown (`## Needs you`) in
two places, and answers matched by quotes. The Coordinator's report state
(`lead::Inner`: held reports, digests, what was asked and answered) lives in
memory only and is lost on a restart.

The owner's second round (2026-12-10) asks for one task graph with a
scheduler in code, one Coordinator implementation for project, group and
Home, and a living spec that every level reads and adds to, before
integration, risk review, a project map and learning are built on it. The
owner's order: measurements land first and collect a baseline; this ADR
comes before any core code, and must hold three real scenarios on paper: a
task across two repositories, a dependent agent, and recovery after a
restart. The scenarios come from the person's own transcripts.

## Decision

1. **A task is a graph, kept by the core.** A task has nodes and edges. A
   node is one unit of agent work (`work` writes in its own copy, `answer`
   only reads) in one project, or in several linked repositories by one
   agent as ADR 0018 allows. An edge says what a node needs from another:
   `builds_on` (starts from that node's work), `answer` (gets that node's
   answer, as data), `kept` (starts from the project once that node's work
   is kept). Today's `After`, `Serves`, `HAND`, attempts and parts all
   become nodes and edges.

2. **A journal, not memory.** Every change of a task is an entry in an
   append-only journal (compacted by snapshot); every Coordinator (project,
   group, Home) has one too, for its reports, timers and what it asked. A
   side effect (a copy, a session, a merge) is written as an intent before
   and done after. Recovery replays the journals and reconciles each node
   with what exists.

3. **A scheduler in code starts nodes.** It starts a node when its edges
   hold, within the agent limit, the Pace and the computer's room, and only
   in a task that a person's action, their schedule or a restart's carry-on
   started (ADR 0006). Agents change the graph only through tools; no agent
   starts a process. One function of the graph gives a task's phase, used by
   the core, the window, the phone and the reports.

4. **One Coordinator, three scopes.** Project, group and Home Coordinators
   are one implementation with a scope. Any scope starts a task with a tool
   call; a task of one node runs without a lead (the short path), a task of
   two or more nodes has a lead. Each node runs at its own project's rules
   and read only setting, at no more than the level
   `tasks-in-other-projects.md` (item 9) allows across projects; a node an
   agent adds outside the task's first project goes through the `start_task`
   card or rule, as today. A task's projects are ungrouped projects or
   projects of one group: two different groups never meet in one task. A
   project Coordinator's scope stays its own project (ADR 0038). Home reads
   and starts tasks only in ungrouped projects; a group's ask goes, as the
   person's message by id, to that group's Coordinator.

5. **A living spec per task.** One document kept by the core in Ovra's data,
   never in the repository: the goal in the person's words, acceptance
   criteria, contracts between nodes, decisions, open questions. Every agent
   of the task reads it through a tool and its changes beside its turn, not
   as a retold brief, and adds to it only through tools. Each item carries
   its author; only Ovra writes the goal, from the person's messages; text
   agents wrote is marked as theirs and grants nothing. A decision an agent
   took where the person could have chosen is shown with Undo.

6. **Questions are objects.** A question has an id, an asker, whom it is for
   (lead, the task's Coordinator, or person), options, a recommendation and
   a lifecycle (open, answered, skipped, defaulted, withdrawn, moot). The
   lead and the Coordinator never settle an irreversible question, or one
   under a project's `Asks`. Answers carry the id from every place they come
   from. Taking the recommendation after the person's timeout keeps today's
   gates: the person's switch, the project's Coordinator setting, the
   asker's `must_answer`, and the core marks a question irreversible when in
   doubt, never the other way. A default is never the person's words and
   consents to nothing irreversible.

7. **The user turn is only someone's words.** Ovra's facts go in the system
   prompt (fixed: the task's language, role) and beside the turn through the
   prompt hook (per turn: graph events, spec changes, marked and capped). A
   wake nobody wrote is one short Ovra line naming events by id. The
   Coordinator acts with tools (`start_task`, `pass_on`, `stop_task`,
   `resume_task`, `archive_task`, `remember`, `plan`), not labels; `pass_on`
   takes the person's message by id, never text. A lead or a lone node that
   gets a person's message meant for another task hands it, by id, to its
   task's Coordinator (`not_mine`), which alone passes it on.

8. **Contracts for parts** (from Orca, MIT, owner 2026-12-11). A lead
   sleeps until mail: it wakes for a part's report, question, failure or
   stop and for the person's words, never for a turn that ended with
   nothing to say. A part's work is one dispatch at a time: a request for
   review describes the copy it was made for, and a new dispatch (the
   lead's or the person's message) whose turn changes the copy and ends
   without a request voids it until the part asks again, so a stale
   request never keeps work. A part with changes ends each dispatch
   with exactly one `request_review` (`Done:`, `Checked:`, `Left:`); one
   that ends without it gets one finish note from Ovra, not its lead. A
   part that fails three times (a failure Ovra does not retry, or an end
   without its report) is not resumed by its lead or by Ovra; the lead
   hears it once. Tasks that agents start in other projects nest at most
   four deep, a limit no agent can raise. The first answer to a question
   wins: a second, different answer is refused, whoever gives it. If parts
   ever get the built-in `AskUserQuestion` (native first), Ovra routes it
   to the lead as a question `to: Lead`; until then parts ask with `ask`.

## Consequences

- The person's words reach every agent of a task word for word, through the
  spec; Markdown parsing of reports and questions goes away.
- Nothing of the flow lives in memory only: a restart or a laptop's sleep
  replays the journals.
- `SessionStore` grows an append API (a service trait change, its own small
  first step).
- New protocol domain `graph.*`; new and changed tools in `tools.json`
  (graph, spec, questions, the Coordinator's), which is security code: each
  grants no more reach than `spawn_agent`, `start_task` and `ask` do today
  and needs the independent reviewer.
- The label parsers (`START_TASK`, `TASK Tn`, `HAND`, `REMEMBER`, `PLAN`,
  `LESSON`, `RESUME`, `STOP`, `ARCHIVE`) go once the tools replace them.
- It lands in stages, the first ones in shadow mode (the graph computed
  beside today's state and compared), and nothing else rewrites
  orchestration while a stage is open (`task-graph.md`, Stages).
