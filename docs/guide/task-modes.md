# How a task runs

The **How it runs** chip under the Coordinator's box picks how the next
task works. Ovra remembers your last choice for each project.

| Choice            | What happens                                                                     | Where the changes go                                       |
| ----------------- | -------------------------------------------------------------------------------- | ---------------------------------------------------------- |
| **Coordinator**   | The Coordinator plans the task and splits it among agents, each in its own copy. | Into the agents' copies. Your folder changes only on Keep. |
| **One agent**     | One agent works on its own copy of the project.                                  | Into the copy. Your folder changes only on Keep.           |
| **In my folder**  | One agent works in your project folder itself.                                   | Straight into your files. You review them afterwards.      |
| **Research only** | An agent reads the code and the web. It changes nothing.                         | Nowhere. You get an answer.                                |

## Which one to pick

- **Coordinator**, the default, for almost everything. It answers a quick
  question itself, runs a small task as one agent and splits a bigger one
  among agents that work at the same time. Agents ask the Coordinator, not
  you; it answers, retries and merges, and asks you one gathered question
  only when it must. A question that no longer matters goes with **Skip**
  on its card; **Undo** brings it back for ten seconds. In the task list the agents hang under their task
  until you fold them with the chevron at the task row's end (the fold is
  kept per task); folded, the task's glyph still says when one waits. Their glyphs say how
  each one is doing; finished ones step back as small names, the latest three
  with **+N more** for the rest. A press opens
  the agent beside its task, or in the middle if you pick **In the middle**
  for **A task's agents open** in Settings > General or in an agent's own
  menu, which marks the choice and keeps it for every agent. The side's **Agents** tab shows one
  agent: the one you opened, else the one that waits for you, else one at
  work; its name in the tab's header switches to another. The tab's button
  counts the agents at work, or shows a warm dot when one waits for you
  (red when a failure is yours to look at). The task's conversation hangs each agent it
  starts under the line that started it. The side's other buttons mark
  quietly what is going on behind them: a small grey dot at the window's
  edge while something runs there (an agent's command, a dev server, a
  command in your terminal, a simulator), a blue dot at the corner of
  **Changes** for changes you have not opened yet, and a warm one on
  **Git** while a merge or rebase waits to be finished.
- **One agent** when you want exactly one agent on the task, or another
  agent than Claude (Gemini CLI, Codex).
- **In my folder** for small changes you want to watch. Only one task at
  a time works in the folder. A folder that is not a git repository gets
  a local one when a task needs its own copy (not your home folder).
  Gemini CLI and Codex work there on a Mac without the sandbox once you
  press **Allow in this project**: only their own asking holds them there.
- **Research only** for questions: "where do we check paths?", "what do
  other editors do here?". It is a good first task in a project you do not
  know yet.

You can also write to a running task. If it is busy, **Send after this
step** keeps your message until the agent finishes the current step.

## Copies

A copy is a git worktree in the project's `.ovra-copies/` folder, one per
agent, on its own branch. It starts from your folder as it is, changes you
have not committed included. Settings > General > **Copies** shows how much
space they take and cleans up the ones that are done.

## Setting up the Coordinator

The Coordinator's **More** menu opens **Set up the Coordinator…**, one page
per project, in four groups:

- **Plan**: **Keep a plan** has the Coordinator write down the goal and
  the steps on the way (`.ovra/plan.md`); **Plan it together** asks it to
  draft one. While a plan is kept, **Plan** shows in the
  Coordinator's header. If you never set it, the
  Coordinator offers it once, when it starts its second task.
- **Working with you**: **How much it decides alone** (**Asks me**,
  **Balanced**, **On its own**), **Access for new tasks**, **Tell me**
  (each step, when a task ends, or once a day) and **Quiet hours** (only
  what must be answered reaches your phone; one line when they end says
  what came).
- **Speed and your plan**: **Speed**: **Lightest** (Sonnet, one agent at a
  time), **Saver** (Opus at medium effort, fewer agents, only the tests a
  change touches), **Standard** (Opus, the default), **Fast** (Opus at high
  effort, split into more parallel agents, a check before Keep, the full
  test suite in every agent) or **Fastest** (as Fast, on Fable; on Opus where your plan
  has no Fable). Fast uses your plan about three times faster, Fastest
  faster still. The Coordinator itself always answers on Opus. **Agents at
  once**: 2, **Auto** (as many as your computer fits, the default) or **Up
  to 8**, and how much memory and CPU they may take before new agents wait;
  **Your own number…** sets another.
- **Team**: which agent plans the work and which does it, for example
  "Claude plans, Codex writes the code, Gemini checks it", agents in the
  cloud, and **Your agents**. **Add agent** asks what it will do (Plans,
  Builds, Checks, Researches), which agent, what to use it for and its
  name; model, effort, access (never above the task's), instructions and
  what to use when it is not available are folded under More. A
  project's agents live in `.ovra/agents/` and can be committed.
- **More**, folded, names what differs from the default: **After Keep**
  (commit, push to the task's own branch, or open a pull request), **Ask
  about long tasks after** (one line asking whether a long task goes on,
  with Stop), **Keep some of my plan** (10, 20 or 30% of your plan's
  five-hour window that new agents leave you), **When Claude hits its
  limit** (wait for the reset, or start new agents on another agent) and
  **Done means** (lines every task must meet; the check before Keep reads
  against them).

You can also ask the Coordinator in words ("go faster", "quiet after
10 pm", "let Codex write the code"): it answers with the change on a card,
and nothing changes until you press Apply.

While a check before Keep reads an agent's changes, Keep says so and waits.

The Coordinator also keeps short notes of your preferences, decisions and
facts about the project, and, when you want it, a plan of a long piece of
work. Both are on its More menu, and you can correct them.

## Things to know

- When a task needs work in another repository (a backend, a shared docs
  repository), its agent starts a task there itself: it opens the folder
  as a project after your Allow (none at Bypass). That task shows under
  the one that started it, and its answer goes back to it.
- Every agent uses your own plan with its provider. Usage and limits are
  shown only when you turn them on in Settings.
- Settings > **Extras** has more, all off until you turn them on: several
  attempts at one task (keep the best), tasks across several repositories,
  schedules, agents in Claude's cloud,
  extensions, projects on other machines over SSH, and the window's Web
  Inspector (macOS). A one-off second
  opinion from another agent is in a review's **More** menu.
