# The Coordinator acts itself

Owner decision 2026-12-07 (thread "Find what Ovra does to the agent"):
by default Ovra's agents get what the person's own Claude Code gets in
auto mode, plus Ovra's extras. This amends the 2026-11-24 decision that
the coordinator never writes or runs anything, and the read-only answers
of `coordinator-answers.md`.

## Why

A live A/B on the same two messages (a 4-slide draft, then "drop the
before-AI part and start an agent to research it"): plain `claude`
spawned its own research subagent and rewrote the slides in the same
conversation. Ovra's Coordinator, with `Read,Grep,Glob` only, could only
answer `START_TASK`; the task then got the last message alone, and even
plain Opus given only that message answered "I don't know which flow you
mean". In a folder without git the task also failed to start.

## What changes

1. **The project Coordinator acts** where a task its message starts would
   run as Auto: the level the person chose for it, or the project's,
   reads as Auto (`policy::access::reads_as_auto`), or is Bypass; on this
   computer (never on a remote machine); a phone's message is capped as
   its tasks are (`companion::capped`). Then its kept turn
   (`agents::coordinator_converse`) runs in the project's folder outside
   the sandbox, in Claude's own `--permission-mode auto`, with
   `Read,Grep,Glob,Write,Edit,NotebookEdit,Bash,WebSearch,WebFetch,Skill,
   Agent,TodoWrite,ToolSearch` (no `AskUserQuestion`: nobody answers in
   `-p`), the person's environment without keys
   (`requests::person_env`), and the MCP servers a task there gets (the
   project's turned on, the person's own). The turn may take 20 minutes.
   Its prompt holds a `<tools>` block just before the message (at other
   levels one that says it only reads, so an earlier turn's note no longer
   holds in the kept conversation); the
   instructions tell it to do small work itself and start a task for big,
   parallel or review-worthy work, or when the person asks for one.
   At other levels nothing changes: it reads, in the read-only sandbox.
2. **A task's lead gets the person's skills and servers**: `Skill` joins
   its tools, and the project's servers, the person's own servers and the
   project's plugins load for it as for its workers.

3. **A task's lead acts at Auto too** (owner 2026-12-08: a part only to
   commit eight files and install a build cost a whole new agent's
   instructions and context). Where its task runs in Claude's auto mode
   (`agents::requests::runs_as`), the lead gets `Read,Grep,Glob,Write,
   Edit,NotebookEdit,Bash,WebSearch,WebFetch,Skill,TodoWrite,ToolSearch`
   (`launch::LEAD_ACTING_TOOLS`: no `AskUserQuestion`, it asks with
   Ovra's `ask`; no `Agent`, parts stay Ovra's), runs in
   `--permission-mode auto` with the person's environment without keys,
   and Ovra's hook decides each call as for a worker at Auto. Its role
   tells it to do short or sequential steps itself (a command, a build,
   an install, a commit, a small edit) and to start parts only for big or
   parallel work or changes the person should review. What it changes
   lands in the main checkout at once, unreviewed, like the Coordinator's
   own work; it takes no direct-writer lock. Once the person sets the task
   below Auto, the core refuses it everything but reading at once (files,
   and commands that only read, owner 2026-12-10)
   (`AgentHost::outside_coordinator`): a lead is never started again for
   a new level, as its stop would end its parts. Raised to Auto while it
   runs, it gets its hands at its next start.

## Not changed

- Ovra's own hook does not run in the Coordinator's turn (there is no
  control channel in `-p`): Claude's auto-mode classifier decides each
  call, as in the person's own sessions. Keys are never given.
- Research sessions, side questions and the Coordinator's handoff keep
  their tools.
- What the Coordinator writes lands in the person's folder at once, as
  their own Claude Code would; it is not a reviewed task copy. Work that
  should be reviewed still goes to a task.

## Follow-ups

- Done: Stop on the Coordinator's Thinking line (`coordinator.stop`) ends
  the turn being written (its `claude` is killed; commands it started may
  run on) and the messages that wait for it, which stay without an answer.
- The lead as a fork of the Coordinator's conversation (thread "Make the
  Coordinator smarter", step S2b).
- No `git init` error for tasks: start one agent in the folder instead.
- Show the Coordinator's own commands and edits in Activity.
