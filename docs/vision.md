# Vision: the person sets the task, agents do the rest

This is Ovra's main goal. Every feature, prompt and screen is measured
against it, and it wins over any other wish when the two meet.

A person writes what they want. The agent asks only what it truly cannot
decide itself, then does everything else: it splits the work into parts,
hands them out, follows them, answers their questions, checks the
results, keeps what is ready and reports how it ended.

## The rules

1. **Ask only what is necessary.** An agent asks the person only for a
   choice that changes the goal, a step that cannot be undone, a
   permission the person alone can give (security loosening, secrets,
   pushing), or a thing only their hands can do (signing in on their own
   account, plugging in a device). Everything else it decides, and says
   what it decided where the person can change it.
2. **One voice.** Parts of a task never talk to the person. They talk to
   the task's coordinator, which answers them, decides, retries and
   merges. When something truly needs the person, the coordinator asks one
   gathered question, in the person's language, with options and its
   recommendation, and keeps the rest of the task going meanwhile.
3. **Do, do not delegate back.** An agent never hands the person a
   command, a prompt or a click it could do itself: running git, a check
   or a project command, opening a project, retrying a failed step,
   bringing in changes, closing an empty review. If a tool it needs is
   missing, that is a gap in Ovra to fix, not a job for the person.
4. **Reversible is not a question.** A step the person can undo happens at
   once, with a line that says what happened and how to undo it
   (`docs/glossary.md`, "Say each thing once").
5. **Settings come to the conversation.** When a task needs a setting
   changed, the agent asks for it in the conversation, on a card the
   person answers with one press, never by sending them to Settings.

## The test

**Every place where the person must do something by hand is a bug.** That
includes typing a command an agent named, answering a part's question
that the coordinator could have answered, pressing a button Ovra could
have pressed, opening another screen to approve something, or repeating
an answer they already gave. Fix it in Ovra, or, when only the person
can do it (rule 1), make it one press in the place they already look.

When you build or change a feature, walk it as the person: list each
moment they must act, and for each one say why only they can. Remove the
rest before you push.

The current list of such places, and what fixes each, is in
`docs/research/manual-steps.md`.
