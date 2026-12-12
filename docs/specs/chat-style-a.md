# Chat style A: the mockup's structure in Ovra's look

Status: approved by the owner (2026-12-12, "take it into work") from the
variants page (variant A plus the kinds it lacked; not in the repo:
`/mnt/project-files/ovra/chat-style-v2-2026-12-11/index.html`).

## Problem

The owner's chat mockup (six message families, hooks instead of separate
lines, one block for what was answered for the person) reads more easily
than Ovra's conversations, where one hand-off takes three lines
(the person's words, "Passed on to …", the task's reply), and three kinds of
"answered for you" lines (Answered, Answered by your rule, Decided for you)
each look different. Look and palette stay Ovra's (style E, Paper).

## What changes

1. **Hooks, not hand-off lines (Coordinator).** A task the Coordinator
   started, passed the person's words to, or continued for them hangs as a
   hook under the person's bubble it answers ("went to Dark mode",
   "started Flaky e2e", with the task's state at the end). No separate
   Started / Passed on / Continued row follows. A task's report the
   Coordinator speaks about hangs as a "from <task>" hook over its words.
2. **One "Answered for you" block.** Every answer given for the person
   (the Coordinator from their words, a rule, or Ovra after 30 minutes)
   is one row in one block: the question, the answer, a quiet reason
   ("your words", "your rule: …", "after 30 min") and Change. Rows that
   come together stand in one block.
3. **Approval cards keep a short button.** "Always allow" is always the
   button's words; what it covers ("gh run view in this project", "pushes
   to ovra/* on origin") is a quiet line over the buttons, which wraps. A
   long command or branch name never widens a button.
4. **The lead marks that it looked.** When a lead takes the person's
   message into work it puts 👀 on it (the `react` tool), then answers.
   Reactions in a conversation never name who put them: only the one the
   person talks to reacts there.

What the page shows that Ovra already has stays as built: plan bar, While
you were away, proposal card, settings card, Remembered/Forget, Still
working, From the … Coordinator, digest, next steps, Thought it over, all
step kinds, overlap note, answered question bubble, Read all on long
answers, service-busy retry, plan limit, live line, queued messages. A step
that waits for the person's yes is already the approval card (task footer,
AskCards, WaitRow), never a bare row of buttons inside a step list.

## Order

Each item lands on `dev` on its own: 3 first (small), then 1, 2, 4.
