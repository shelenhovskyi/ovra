# The Coordinator leads the work

> Amended by ADR 0042 (one task graph, run by a scheduler, and a living spec
> per task).

Status: built (2026-12-02). Owner's ask: "the Coordinator only starts tasks;
it never says what state they are in, where I am needed, or keeps the work
moving. I like how the Claude Projects coordinator works with me."

Builds on `coordinator-answers.md` (quick asks answered in the conversation)
and `redesign-list.md` (the Coordinator page).

## The model: Claude Projects

Its coordinator acknowledges a start in one line, then stays quiet while the
work runs. When work finishes, is blocked or fails, it says so in the
conversation: the outcome in a sentence or three, with a link to the thread,
and only what the person must do. When several threads run, it does not post
each one: it holds results and writes once. Asked "what's going on?", it
answers from the threads' live state, what waits for the person first. A
message about running work goes to that thread instead of starting a new one.

## What Ovra does

Only tasks the Coordinator started (`started` lines) are followed; a task
started from a folder, the git panel or a schedule stays quiet here, as
before.

1. **Ack.** `Started "<title>".` with Open. No promise line.
2. **Report.** When a followed task settles (none of its sessions is queued,
   being prepared, starting or working, and no part is still being set up)
   and stays settled for 1.5 s (so a lead between a part's start and its
   own next turn is not reported), the core classifies it, the same
   way for every agent:
   - _Needs you_: a session waits for an approval; a question to the person
     is open on its board; its changes wait for Keep or Discard.
   - _Failed_: its lead failed (a person's Stop is not reported).
   - _Done_: it ended its turn with nothing to decide.

   Each item carries the lead's last words, cut to three sentences (an
   open question's own text for a question). A task that changed nothing
   (a question, a look-up) also carries `answer`, the lead's whole last
   message (Markdown, up to 6,000 characters), which the Coordinator's note
   retells. The conversation never shows a lead's report itself (owner,
   2026-12-09): each task of a report hangs as a line under the Coordinator's
   words that follow it, and that line opens the task's conversation at the
   report, flashed at the top. A task the Coordinator's words name in quotes
   that no line under them shows yet (one that waits for the person, say)
   gets a line there too, opening its latest report (owner, 2026-12-10).
   A row's word is the task
   list's (`docs/glossary.md`): a failed task is Stopped, retried or not, and
   the sentence says it failed; a done one is Kept, Discarded or No changes
   by what the person did with its changes (`decided`). A part that asked
   for review without changing anything has nothing to review: No changes
   in the list too. A task reported once is not
   reported again until it works again.
   - _Replied_ (owner, 2026-12-09): the person's own words reached the lead
     (an answer on a question's card, a line passed on) and the lead ended
     the turn they started while its parts still work. It is said at once,
     with `answer` (the lead's whole reply) and the tasks still working,
     without waiting for the parts or a hold: what the lead made for the
     person (a message to send, a text) is in the Coordinator's note, whole.
3. **Batching.** A settled item is held while another followed task of the
   project still works. All held items go out as one `report` line when the
   last one settles, or ten minutes after the first was held, with the
   tasks still working listed last. One task alone reports at once. What
   needs the person (Keep or Discard, an approval, a question) never waits:
   it goes at once, with whatever else was held (owner, 2026-12-10).
4. **Unblocking.** A lead that fails with a passing error (overload, a
   5xx, a timeout, a dropped connection: an allow-list, never one that also
   names a limit, signing in, billing or access) is resumed by Ovra with a note ("the last turn
   failed: … go on from where it stopped", the error marked untrusted), up
   to three times in a row, after 1, 4 and 15 minutes; a person's Stop or
   message meanwhile cancels the try. Any other failure, and a fourth one,
   is reported, saying whether it was retried; a task that settles another
   way gets its tries back. The owner approved one retry on 2026-12-02 and
   several with pauses on 2026-12-10 (ADR 0006 amended). Answers between parts of one task already go over the task
   board (ADR 0012).
   4a. **The lead goes on.** A part that ends a turn the person or the lead
   started tells the lead so: "Worker X asked for review and ended its
   turn" or "... ended its turn without asking for review". The note waits
   for the turn's end: a part that asks for review mid-turn is still
   writing, and a lead told at once would find it busy and stop. Turns
   started only by Ovra's own notes send none, so leads and parts do not
   ping-pong; what counts is every message of the turn, so a board entry
   that reaches the part mid-turn hides nobody's message. Two exceptions
   always tell the lead: an answer to the part's question woke it (also
   one that came while it worked), or its last message asks something
   under `## Needs you` ("... ended its turn with 2 requests for the
   person under Needs you, which come to you"): a part never asks the
   person itself (ADR 0027). The part's conversation shows that Needs you
   quietly as "Sent to the lead" (folded, not warm, no dot), still
   answerable if the person wants to answer early. The role files say who leads: the lead acts in the same turn
   after each such note (hands out next parts, asks the person with options
   and a recommendation, or finishes); a part never sends the person to
   "the coordinator".
5. **Status questions.** The quick answer's facts now list each task with a
   label (`T1`, `T2`, …), its state in the words above and its last words,
   and what waits for the person. The prompt asks to answer status
   questions from them, what needs the person first.
6. **Follow-ups.** When the message adds to or changes the work of one
   listed task, the answer replies `TASK T<n>`; Ovra passes the person's
   message unchanged to that task's lead (sent now if it is idle, after its
   turn if it works, resumed if it ended) and writes a `forwarded` line
   ("Passed on to "<title>"."). The line under `TASK T<n>` is one sentence
   for the person, shown above it, saying what the task does with the
   message (owner, 2026-12-10: a bare forward read as being ignored); lines
   below it are a note for the lead (what the words answer, such as the
   numbered items of the Coordinator's own Needs you), redacted and sent
   before the message as data in Ovra's words. Work on a task's result
   (release, commit, build, its copy) goes to the task this way, never done
   by the Coordinator. A message with `@` items is never passed on.
   A message that answers or allows what one part asked goes to that part
   instead (`TASK A<n>`), and one that answers a question in the person's
   own words answers it on the board unchanged (`SAY Q<n>`, ADR 0025).
7. **Catch-up.** Back after a real break of ten minutes or more (the
   window hidden, or Ovra's window not open since the person last read the
   conversation), the page's "While you were away" line lists the tasks
   that settled during the break, by their lines, failed ones with why,
   above what came meanwhile. Time spent on other pages of the window is
   no break, and what settled after the person came back stays in place.
   An agent's last sentence is not repeated there: the Coordinator's own
   note (8) says what came of each task (owner, 2026-12-09).

8. **On its own.** After a report in which a task came to something other
   than a wait, the Coordinator looks once more, read-only
   (`orchestration/follow.rs`, `agents/roles/coordinator-follow.md`): when
   the person's own lines asked it to take the work on, it goes on with
   what failed (`RESUME`, never what the person stopped, each at its own
   access level (ADR 0032), once per session, the person's latest
   line passed on as theirs after Ovra's note); otherwise it writes a short
   short, friendly note in their language, one or two sentences in all on
   the tasks that settled (the tasks of one report in one note): what came
   of them in general words; the details (packages, test counts, steps)
   stay in the task, a line away (owner, 2026-12-10). It stays quiet only when its last word
   already said it. The owner asked for this on 2026-12-04; since
   2026-12-09 the note is the default, not only on "keep me posted": the
   person is kept informed as each task ends.

The Coordinator stays read-only: the answer run keeps `Read`, `Grep` and
`Glob` only; reports, retries and passing a message on are Ovra's own code,
not the model's tools. The model can only pick a label from the facts, and
only the person's own text goes to the task.

## Protocol

`Said` gains two kinds (core `protocol/coordinator.rs`, UI twin):

- `report {items: [{task, session, outcome, text?}], working: [session]}`,
  `outcome` = `{state: "done" | "review" | "approval" | "question"}` or
  `{state: "failed", message, retried}`.
- `forwarded {reply_to, task, session}`.

Held items and the retry marks live in memory only: after a restart a task
that settles again is reported again.

## Assumptions

- Review counts as _Needs you_ (as in the Needs you list, ADR 0022): the
  person must Keep or Discard.
- The ten-minute hold also holds Needs you items; the page's live list of
  what waits shows them at once anyway.
- The "Needs you" heading and counter in the list count the same cards: a
  mouse click no longer holds the list's order (only keyboard focus does).
- A retry is the person's task going on, not a new agent: it uses the
  task's own session, access level and account, and counts against the
  agent limit as any resume does.
