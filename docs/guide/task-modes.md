# Ways to run a task

The button under the task field picks how Claude works on the task. Ovra
remembers your last choice for each project.

| Mode                 | What Claude does                                                     | Where the changes go                                         |
| -------------------- | -------------------------------------------------------------------- | ------------------------------------------------------------ |
| **In this folder**   | Works in your project folder and asks before each edit and command.  | Straight into your files. You review them afterwards.        |
| **Separate copy**    | Works on its own copy of the project (a git worktree).               | Into the copy. Your folder changes only when you press Keep. |
| **Split into parts** | Plans the task, then hands up to 3 parts to helpers, each in a copy. | Into their copies. You review each part.                     |
| **Research**         | Reads the code and searches the web. It cannot change anything.      | Nowhere. You get an answer.                                  |

## Which one to pick

- **In this folder** for small, quick changes you want to watch. Only one
  task at a time works in the folder itself; a finished one that left
  nothing for you to decide makes room for the next. In a folder that is
  not a git repository it still works, but Ovra cannot show or discard its
  changes.
- **Separate copy** for anything larger, or when you want to keep working
  while Claude works. Several tasks can each have their own copy. The
  project must be a git repository.
- **Split into parts** for a task with pieces that do not depend on each
  other, such as "add the setting, its docs and its test".
- **Research** for questions: "where do we check paths?", "what do other
  editors do here?". It changes nothing, so it is a good first task in a
  project you do not know yet.

You can also write a follow-up to a running task. If it is busy, **Send
later** keeps your message until Claude finishes the current step.

## Things to know

- Every task, in every mode, uses your Claude subscription limits. Up to 3
  tasks run at once (Settings > Agents changes the number); the rest wait
  their turn.
- A copy starts from your folder as it is when the task starts, changes
  you have not committed included.
- Settings > Agents > **Extra features** has more, all off until you turn
  them on: several attempts at one task (keep the best), tasks that span
  several repositories, tasks on a schedule, and a second opinion from
  another agent in Reviews.
- Other agents (Gemini CLI, Codex) can be added in Settings > Agents. Some
  modes are only offered for Claude.
