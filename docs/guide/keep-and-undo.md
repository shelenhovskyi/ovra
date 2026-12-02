# Keep, Discard and Undo

Nothing Claude changes is final until you say so. When a task is done it
moves to **Ready for review**, and its changes wait for one of three
answers: **Keep changes**, **Discard…** or **Ask for changes**. You give
it in the task itself or in **Reviews** (the tray icon at the top right,
Ctrl+Shift+R or Cmd+Shift+R), which lists everything that waits.

**Keep changes** waits until you have opened the diff of each file, so
nothing lands unseen.

## What each answer does

What happens to your files depends on how the task ran
([Ways to run a task](task-modes.md)):

|                     | In this folder                                                                                               | Separate copy                                               |
| ------------------- | ------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------- |
| While Claude works  | The changes are already in your files.                                                                       | The changes are only in the copy.                           |
| **Keep changes**    | They stay. Ovra stops tracking them.                                                                         | Ovra copies them into your folder.                          |
| **Discard…**        | In the task it is **Undo these changes**: the files Claude changed go back to how they were when it started. | The copy's changes are dropped. Your folder is not touched. |
| **Ask for changes** | Claude works on the same task again, with your note.                                                         | The same, in the same copy.                                 |

Discard puts back files only. It cannot take back what a command did, such
as a package it installed or a request it sent. That is why commands ask
first.

## Undo

- **Undo these changes**: a task In this folder ends with a card that
  says what changed "in your folder", each file's diff, and Undo these
  changes. One press puts the files Claude changed back as they were before
  the task; a file that changed after the task (you edited it) stays as it
  is, and the card names it. **Put the changes back** takes the undo back.
- **Undo keep**: after a keep the task says "Kept. In your folder on main,
  not committed yet." and offers Undo beside "Kept" (also in the task row's
  menu) and Commit…, which opens your project's Git. For a separate copy
  Undo puts your files back as they were before the keep; for In this
  folder your files stay and the review waits again, so you can still
  discard. It is offered until you commit those files or Claude works on in
  that folder; deciding other tasks does not end it.
- **Go back to here**: in a task, hover one of your earlier messages and
  press Go back to here to undo Claude's changes since that message. Your
  own edits are kept; ignored files such as `node_modules` are not
  restored. **Undo go back** takes it back.
- **Part of a file**: in Reviews, a file with several changed parts lets
  you Keep, Discard or Comment on each part on its own, and Undo discard
  brings a part back.
- **In the editor**: while a task In this folder waits for review, a file
  it changed shows a line above each changed part, such as "Claude: 1 line
  added", with **Keep** and **Undo**. Undo puts back that part only; Keep
  marks it, as in Reviews. An unsaved edit hides the lines until you save.

## After a keep

Ovra suggests what to do next: a **New task**, **Write tests** for the
files you kept, or, for a separate copy in a project on GitHub, a pull
request (**Open pull request…**) through your own `gh` login. The task
then goes to **Done**; **Archive** takes it off the list.
