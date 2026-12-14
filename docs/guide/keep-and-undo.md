# Keep, Discard and Undo

Nothing an agent changes in a copy reaches your files until it is kept.
When a task is done, its conversation ends with **Ready to look at**, and
**Look** opens the work over the window: what it did, what it checked and
the before and after pictures, the diff under Changes, and one bar that
waits for one of three answers: **Keep**, **Ask for changes** or
**Discard**. From there it goes on to the next task to look at, tasks Ovra
kept by itself included, so you can look over what it kept and Undo it.

A task the Coordinator split among agents has one bar for all of them:
**Keep all N** keeps the agents' work in order and merges what they both changed;
Discard drops every open agent's work.

## Ovra keeps by itself

By default (Settings > Agents > **Keep changes**: Automatically) Ovra keeps
a finished agent's work as your Keep would, without a commit, when nothing about it
needs you: its agent asked for review, the project's check passed if there
is one, no protected files or git settings changed, no tests were deleted
or weakened, and nothing clashes with your project. Anything else waits for
you, and the bar says why. Undo takes an automatic keep back like your own.
Choose **After I review them** to keep each one yourself.

An optional **check before Keep** runs your project's check
(`.ovra/check.json`) or a checker agent on each ready agent's work. When it fails,
the bar offers **Ask the agent to fix it** first and **Keep anyway**. The
failed check's row in the Summary shows why: the lines that name what failed
and the end of its output, with **Show all** and **Copy**.

When a line the agent added looks like a key or password, the bar says
where ("config.ts:12 looks like an AWS key"; several: "3 places look like
keys", which opens to each), and so does the pull request dialog. **Remove from
change** drops that part of the change (Undo beside it); **It's fine**
stops the warning for that line in this task. Keep still works with one
press. A task's lead hears the same and can have the key taken out first.

## What each answer does

What happens to your files depends on how the task ran
([How a task runs](task-modes.md)):

|                       | In my folder                                                                                        | In a copy (Coordinator, One agent)                          |
| --------------------- | --------------------------------------------------------------------------------------------------- | ----------------------------------------------------------- |
| While the agent works | The changes are already in your files.                                                              | The changes are only in the copy.                           |
| **Keep**              | They stay. Ovra stops tracking them.                                                                | Ovra copies them into your folder.                          |
| **Discard**           | It is **Undo these changes**: the files the agent changed go back to how they were when it started. | The copy's changes are dropped. Your folder is not touched. |
| **Ask for changes**   | The agent works on the same task again, with your note.                                             | The same, in the same copy.                                 |

Changes shows each file's diff inline; **Side by side** in the bar's More
(and on a Git diff's header) puts the old text left of the new, for every
diff from then on, where the pane is at least 720 px wide.

Discard of a copy cannot be undone, so it asks once. Discard puts back
files only: it cannot take back what a command did, such as a package it
installed or a request it sent.

To try a task again, **Start again** (beside Undo after a Discard, and in
the task's menu once it stopped, failed or finished) opens the new-task box
with its first ask, what you attached to it and how it ran; edit it and
press Start for a new task.

## Undo

- **Undo keep**: after a keep the task says it was kept, not committed yet,
  and offers Undo beside the state in its header. For a copy, Undo puts
  your files back as they were before the keep; for In my folder your files
  stay and the review waits again. It is offered until you commit those
  files or an agent works on in that folder.
- **Undo these changes**: a task In my folder ends with what changed in
  your folder and Undo these changes. A file you edited after the task
  stays as it is, and Ovra names it. **Put the changes back** takes the
  undo back.
- **Go back to here**: in the bar over one of your messages, it sets the
  task back to before that message: the agent's changes since then are
  undone (your own edits In my folder are kept; a copy goes back whole) and
  the agent's conversation continues from there, as if the later messages
  had not been sent. A running step stops first. The later messages fold
  into one line with **Undo**, there until your next message. It is offered
  In my folder, for one agent in its own copy and in research, not in a
  task split into parts.
- **Part of a file**: in Changes, a file with several changed parts lets
  you keep, discard or comment on each agent's work on its own.
- **In the editor**: while a task In my folder waits for review, each
  changed part of a file shows a line with **Keep** and **Undo**.
- **Cmd+Z** (Ctrl+Z on Windows and Linux): while an Undo line shows
  (Archived, Skipped, Discarded, Removed and the like) or Undo beside a
  task's state, Cmd+Z outside a text field does what the newest one's Undo
  does. In a text field, the editor and the terminal it undoes typing as
  usual.

## Pull requests

In a private GitHub or GitLab repository with `gh` or `glab` signed in
for its `origin`, a task's work lands on a pull request of its own
rather than in your folder (More > **Tasks end as** changes it; a
project without such an origin keeps as before):

- The first Keep pushes the task's branch `ovra/…` and opens a draft.
  Below Auto that first Keep is yours, and Ovra's own Keeps of the task
  wait for it ("Keep pushes it to a new pull request"); a `Push` rule
  for `origin ovra/*` in Settings > Rules lets them go first. Later
  Keeps add commits.
- When the task is done the draft turns ready and server CI runs. A
  failed check and reviewers' comments go to the task's agent; comments
  from people who may not push wait for you on the line above the reply
  box with **Send to the agent**, and the agent's replies wait for
  **Post** unless More > **Replies to comments** posts them.
- **Merge** on that line merges the head Ovra pushed. The first time,
  Ovra asks how pull requests merge in this project: by your press,
  when checks pass unless risky, or when checks pass (More > **Merges
  pull requests**). Without a network a push waits and goes out by
  itself.

## After a keep

Ovra suggests what comes next, such as **Write tests** for the files you
kept or, for a copy in a project on GitHub, a pull request through your own
`gh` login. Finished tasks fold into one "N done" row at the foot of their
project; **Earlier tasks** keeps the ones you archived.

## Commit, push and merge

Ask a task in your own words: "commit it", "commit and push", "merge
feature into dev". Agents never run git themselves; Ovra does it with
your git, without hooks:

- **Commit**: the bar says **Keep and commit** (or **Keep, commit and
  push**). The Keep commits the task's changes on the branch your folder
  is on with the agent's message, then pushes that branch. Below Auto a
  push to a shared branch such as `main` asks you first, unless a rule
  allows it; at Auto only a branch named as a deploy target (`production`,
  `release/…`) or the task's pull request asks. A branch with commits you lack is not pushed.
- **Merge**: a real merge commit goes on the branch you named, in your
  folder too when it is checked out there (your uncommitted changes stay,
  or nothing moves). On conflicts the agent resolves the files in its own
  copy first. At Ask first and Edit files each merge asks you; the
  activity log keeps where the branch was.

Each commit Ovra makes of a task's changes (a Keep that commits, a pull
request, an agent's push) ends with an `Ovra-Task:` line naming the task.
In the editor, hover the line number of a line it wrote to see
"Written by task: …" and **Open** that task.
