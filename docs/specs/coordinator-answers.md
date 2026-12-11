# The Coordinator answers quick asks itself

> Amended 2026-12-07: where a task would run as Auto, the Coordinator
> acts itself (`coordinator-acts.md`); the read-only turn below holds at
> other levels.

Status: built (2026-12-02). Owner's ask: "simple questions the Coordinator
must answer itself, like Claude Projects does".

## Research: how Claude Projects coordinates

Claude Projects (claude.ai/code, public beta since 2026-09-17) has one long
conversation per project where Claude acts as the coordinator, and threads
that do the work, each a full Claude Code session with its own context.

- The coordinator decides what becomes a thread. "A quick question usually
  gets an answer in the conversation"; the person can also say "Answer that
  here instead of starting a thread"
  ([docs](https://code.claude.com/docs/en/claude-projects)).
- When work goes to a thread, the conversation says which thread took it and
  the thread appears there. Results stay in the thread; the coordinator does
  not post each step, and by default speaks up when something finishes or is
  blocked ([docs](https://code.claude.com/docs/en/claude-projects),
  [blog](https://claude.com/blog/projects-redesigned)).
- An overview groups threads by state: ready for review, waiting on you,
  working, idle, resolved.

Ovra already had the second half (each message became a task, "Started …"
lines, Needs you, the "While you were away" list). What was missing is the
first: every message, even "which branch are we on?", became a task.

## What Ovra does now

`coordinator.send {project, text, context?, agent?, model?, access?}` writes
the person's line and answers `ok` at once. In the background the core asks
Claude once whether it can answer:

1. One `claude -p` in the project's main checkout, in a new conversation that
   is not kept (`--no-session-persistence`), with only `Read`, `Grep` and
   `Glob` (`--tools Read,Grep,Glob`), `--permission-mode default` (so `-p`
   refuses anything Claude Code would ask about, such as a file outside the
   folder), the person's own settings only (`--setting-sources user`, never
   the project's hooks), no MCP server. It runs in the read-only research
   sandbox profile; its netproxy allows Claude's own hosts and nothing else,
   with no keys. A task it starts runs at a stricter level the person
   named in their message ("with Work alone"): `START_TASK <level>` is kept
   only when the person's own words (not the output of their `!` commands)
   name that level and it is no looser than the level the task would get
   anyway (the client's, a phone's cap, else the project's for new tasks).
   The Coordinator reads project files, so its choice never loosens a
   task; a looser level stays a press in the task's Access menu. Not yet
   with Decides set to ask first: the proposal starts at the usual level.
   No Bash, no writes, no web. It never tells the person what
   it cannot do: it answers from the facts and what it reads, or starts a
   task.
2. The prompt (`agents/roles/coordinator-answer.md`) carries what Ovra knows:
   the project, its git state (branch, upstream, ahead/behind, changed files;
   the local branches, latest first; and, read through the git service, how
   HEAD stands next to the branch it most likely left, the one of `develop`,
   `development`, `dev`, `main`, `master` or `trunk` it has the fewest own
   commits on: counts, its own commits and the files they changed, so "how
   is this branch different from develop?" needs no command),
   its latest tasks and their states, what each agent said in its latest
   turn and the summary it asked for review with (newest first; 4,000
   characters an agent and 24,000 in all, cut in the middle), the latest 10
   entries of the boards of the 5 latest tasks, the conversation's last 12
   lines, what the person attached with `@`, and the message. Everything but
   the message is marked as data. So "what are the tickets about?" is
   answered from the part that fetched them, not with "open that part".
3. Claude answers in the person's language, or replies `START_TASK`. An
   answer becomes a `reply` line (Markdown); `START_TASK`, an error, a
   timeout, another agent than Claude, or Claude in a terminal all start the
   task that splits into parts as before (`started` / `not_started`), so
   nothing is lost and a signed-out account still shows its fix in the task.
   Under `START_TASK` the Coordinator may write one sentence for the
   person (what the task does and gives them; a `reply` line above the
   `started` one, only when it started) and, below it, what the task needs
   from the conversation ("this flow", answers to its questions): the lead
   gets that as data marked `<untrusted origin="coordinator">`, since a
   task otherwise sees only the message. Asks to make something bigger
   than a short draft (a presentation, a plan) or to find out how others
   do something are not written in the reply: the Coordinator asks back
   with at most three questions, each with its suggested answer, or starts
   the task. A project folder without git gets a local repository
   (`git init`, nothing committed) before the task's copy is made, unless
   it holds keys or an agent's state, as a home folder does.
   The task's Activity then says why it is a task
   (`coordinator_started_task`, with the reason, e.g. "the Coordinator could
   not answer: Failed to authenticate…").
   A message about the Coordinator's own last reply (say it shorter, or an
   answer to a question it asked: "skip that") is answered there, never a
   task. `SAY Q<n>` for a question whose task no longer runs any agent
   leaves the answer on its board, as the person's press on its card would.
   A message Claude cannot tell what to do with ("these", or "in the
   screenshot" with nothing attached) gets a short question back, never a
   task. One word with nothing added with `@` never starts a task, whatever
   the answer: the Coordinator replies "What should be done? Say it in a
   sentence: a task gets only your message, not this conversation."

Answers run one at a time per project, so a follow-up's prompt has the
answer before it and a burst of messages runs one `claude` at a time. The
proxy's refusals are audited under a made-up id (`coordinator-answer-N`). If
Ovra quits before it answers, the next start adds "Ovra closed before the
Coordinator answered; send it again" under that line.

While it works the conversation shows "Thinking…" (`Thread::answering`, not
kept across restarts). The palette's "New task" row and a task's hand-off
always start a task. The box's other ways (one agent in a copy, the folder,
reading only) are explicit choices and still start a task with
`orchestration.start` and `from_coordinator`. The phone cannot send.

## The answer as it is written

The answer runs with `--output-format stream-json --include-partial-messages`
(`AgentRuntime::answer_streaming`). The core sends `coordinator.partial
{project, reply_to, text}` with the text of the message being written once
its first line can no longer be `START_TASK`, `TASK`, `RESUME`, `ANSWER` or
`SAY`; those never show. The page shows that text in place of its live
Thinking line (dots and seconds) until the reply's own line comes. Partials
are not saved.

## Needs you in a status: each item has its press

Found on a Mac (2026-12-11, "I understood nothing here"): a status answer
listed under Needs you "don't press Keep on X and Y, archive them", "a task
in 2.x waits for your review" and "its report has three open questions",
in git words, and the cards on the Coordinator page had no button at all.

- The role text asks for one item per thing the person does or decides,
  each starting with what it is about by the facts' labels: `- A3: …` (a
  task or question to look at or answer; `T` and `Q` labels too) or
  `- archive A1 A4: …`, or a `todo:` step, or the Coordinator's own
  question with its recommended option. The other groups say what each task
  means for the person, never commits, test runs or how.
- The core (`orchestration/needs.rs`) takes the labels out of the words and
  says `needs_acts {reply_to, acts}` after the reply: per item, the
  sessions and whether it archives. A label that names nothing is taken out
  too. An item with no press (no label, no `todo:`, no question, no
  choice) leaves Needs you for a plain list above it, so Needs you never
  holds words that only point elsewhere.
- The page gives such a card one press in place of an answer field: Look
  (changes wait), Answer (it asks), else Open, which opens the task at its
  latest report; Archive archives them all at once and turns into Undo.
  The latest reply's other cards (steps, choices, questions) take answers,
  sent as the person's next message, each under a quote of its card.
- A task title in quotes links to its task in any letter case.
- `agents/evals/routes.jsonl` `status-plain` (`just routes`) fails a status
  that says commits, worktrees or labels.

## Going on with stopped work

Found on a Mac (2026-12-02): after a restart the person wrote "start all the
tasks", and the Coordinator answered that it cannot resume stopped tasks and
asked them to type the first request again. Now the facts label every line of
the project's tasks and agents (`A1`, `A2`, ...; a line cut off when Ovra
closed says so), and the Coordinator may answer `RESUME T1 A4 A6`:

- A session that ended (stopped or failed) continues its own conversation
  (`agents::resume`): same copy, same rules, same access level, same
  account, with Ovra's note "The person asked the Coordinator to go on with
  this work" and the person's words. A task's lead brings its ended parts
  along; leads go first. Nothing working, idle or done is touched, and
  nothing is resumed for a message with `@` items.
- Never above what the box gives new tasks now (the message's `access`, or
  the project's level), and never at Full access, which only the person's
  own press gives (ADR 0019): those stay stopped, and the conversation says
  to open them and continue them there. Task and agent titles in the facts
  are marked as untrusted, so no title can pick what goes on.
- A one-agent task stopped with no changes has no copy any more (Ovra
  removes it): it starts again, once, as one agent in a new copy from the
  person's first message to it, at its own access level and model, and the
  conversation says `Started "…"` with the old task in `again`. The person's
  "go on" is never its prompt; what they attached to the first ask with `@`
  (kept on their line, `Said::You.context`) is read and checked again and
  goes with it, and a file that is gone stops the start with why. The
  `again` line keeps a task from starting again twice, across restarts too,
  and the list sends the old stopped row to Earlier tasks.
- The conversation says `Continued "…"`, and for each named session that
  could not go on (a removed part's copy, all agent places taken, account
  removed, not stopped, ...) why (`Said::Resumed`). An answer that names
  nothing that stopped says so, and never becomes a task.

## Assumptions

- One short run per message, not a lasting Coordinator session: nothing is
  kept, no session or task appears, and the last lines give follow-ups their
  context. A lasting session (resume) can replace it behind the same request.
- The answer counts against no agent limit, like task naming and side
  questions: it is short and only reads.
- The answer, and the task if it comes to one, use the Claude account the
  box shows (`account` on `coordinator.send`; the project's when left out)
  and the box's model. Found on a Mac: the box showed Work while the answer
  ran with the signed-out default account, so every quick ask became a task.
