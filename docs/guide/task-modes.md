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
  only when it must. The side's **Agents** tab lists them, each with what
  it does now, what it asks you or since when it stopped; its button
  counts the agents at work, or shows a warm dot when one waits for you
  (red when a failure is yours to look at).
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
per project:

- **Decides**: how much it settles alone before it checks with you.
- **Pace**: **Lite** (Sonnet, one agent at a time), **Economy** (Opus at
  medium effort, fewer agents, only the tests a change touches),
  **Standard** (Opus, the default), **Max** (Opus at high effort, more
  agents at once, a check before Keep, the full test suite in every agent)
  or **Ultra** (as Max, on Fable; on Opus where your plan has no Fable).
  Max uses your plan about three times faster, Ultra faster still. The
  Coordinator itself always answers on Opus.
- **Computer**: **Light**, **Balanced** or **Most of it**: how many agents
  run at once and how much memory and CPU they may take before new agents
  wait. **Custom…** sets your own number of agents at once.
- **Who does what**: which agent template plans, builds and checks, for
  example "Claude plans, Codex writes the code, Gemini checks it".
- **Agents**: the templates themselves: agent, model and effort, what it
  does, its access (never above the task's), instructions and skills. A
  project's templates live in `.ovra/agents/` and can be committed.
- **More settings**, folded, names what differs from the default:
  **Leave for me** (10, 20 or 30% of your plan's five-hour window that new
  agents leave you), **Check in after** (one line asking whether a long
  task goes on, with Stop), **When Claude hits its limit** (wait for the
  reset, or start new agents on another agent's template), **Reports**
  (also each step, or finished work once a day), **Quiet hours** (only
  what must be answered reaches your phone; one line when they end says
  what came), **After Keep** (commit, push to the task's own branch, or
  open a pull request), **Done means** (lines every task must meet; the
  check before Keep reads against them).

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
