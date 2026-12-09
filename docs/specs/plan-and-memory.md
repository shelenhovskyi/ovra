# Plan and memory

Status: approved by the owner on 2026-12-06 ("let us do it so" to the
final proposal, `/mnt/project-files/ovra/plan-dashboard/final-proposal.html`).
ADR 0034. Builds on ADR 0028 (the Coordinator's journal) and
`coordinator-partner.md`.

## Goal

The person sees what the Coordinator remembers and can correct it, and,
when they want it, sees where a long piece of work stands: the goal, the
stops on the way, what is done, what was dropped and why, and what waits
for their hands. Ovra and the Coordinator keep all of it from what
happened; the person only corrects. Nothing new shows until there is
something to show.

## 1. Memory: notes the Coordinator keeps

- A note is one short line the Coordinator should know in every later
  conversation: a **preference** of the person ("pick designs from a page
  of variants"), a **decision** ("the Mac sandbox stays off by default") or
  a **fact** about the project ("CI runs on three systems"). At most 200
  characters; at most 60 notes per project, the oldest dropped first.
- The Coordinator writes a note with a label on a line of its own
  anywhere in its answer: `REMEMBER preference: <text>` (or `decision:`,
  `fact:`). Ovra removes the label lines from the answer, keeps the note
  and adds a line to the conversation: "Remembered: <text>" with
  **Forget**. It writes notes only for what the person said or decided,
  never for what a task did (the journal already has that).
- Every new Coordinator session gets the notes in `<notes>` marks after
  the journal, as data, each with its kind. A note's text is escaped as
  agent text is.
- **What it remembers** (Coordinator ⋯ menu and the palette) opens a page
  in place of the conversation: the notes, newest first, each with its
  kind, where it came from ("you said · Dec 4", a link to that line), and
  **Edit**, **Make it a rule**, **Forget**. A last row opens `AGENTS.md`.
- **Forget** removes the note at once and shows an Undo line (owner rule:
  no confirmation for reversible steps). **Edit** saves the person's
  words. Both end the kept session (ADR 0028), so the next message starts
  a new one that gets the notes as they are now and no handoff that might
  hold the old text.
- **Make it a rule** adds the note's text under `## Rules` in `AGENTS.md`,
  as Remember this does, then forgets the note. Rules stay the person's
  file; notes stay Ovra's.
- "Start over" forgets the notes with the journal (the person asked to
  forget); its Undo brings them back.
- Protocol: `coordinator.notes {project}` → `coordinator.notes {notes}`,
  `coordinator.note_edit {project, id, text}`,
  `coordinator.forget {project, id}`, `coordinator.unforget {project,
  note}`; event `coordinator.notes` with the whole list; conversation line
  `Said::Remembered {note, text}`.

## 2. Since you left

- When the person opens the Coordinator after a break since they last
  read it (Ovra's window was not open since then; time on other pages of
  the window is no break), the conversation says what came meanwhile in the line the
  window already shows after a break (a clock, "9 h", and the lines of the
  tasks done or failed meanwhile), above what came during the break. Built by the UI from
  the reports since then (no agent, no tokens); with a plan, the next
  stop is named too. One line rather than a second card: the screen says
  it once, and what waits is listed right under it.
- `Thread` gains `read_at_ms`: when the person last read the conversation.

## 3. Goal and stops (opt-in)

- Off until the person turns on **Keep a plan** (Set up the Coordinator,
  More settings), or says yes when the Coordinator offers it once, the
  first time they describe a goal bigger than one task.
- The plan lives in `.ovra/plan.md` in the project, Markdown a person can
  read and edit: a `Goal:` line, a `Done means:` line, one `## Stop (state)` heading per
  stop with its state and, under it, lines for what was not taken and why.
  Agents never write the file; Ovra writes it from the Coordinator's labels
  and the person's edits, and reads it again when it changes on disk.
- Labels: `PLAN goal: <text>`, `PLAN stop: <title>` (add), `PLAN done:
  <title>`, `PLAN now: <title>` (`next:` reads the same), `DROP <idea>:
  <why>` (an idea or stop not taken), at most six per answer. Each becomes
  a "Plan: ..." line with **Change**, which opens the file until the Plan
  page exists. Changes apply at once, at every Decides level, with Change
  (owner rule 2026-12-01: no confirmation for reversible steps; the
  person's yes to the plan came first).
- A `PLAN goal:` line starts a plan only when the person never set "Keep a
  plan" (they said yes to the offer); once they turned it off, labels
  change nothing and the Coordinator is told not to offer again.
- Ovra reads and writes only a plain `.ovra/plan.md` in a plain `.ovra`
  folder, never through a link, one change at a time, and again from the
  file when the person saved it meanwhile. A task's lead gets the goal and
  stop marked as data from the project.
- A task the Coordinator starts belongs to the current stop; the facts
  list the open stops and dropped ideas, so when a new ask matches one
  dropped, the Coordinator says so in one line, with the reason, before
  it acts.
- A task's lead gets the goal and its stop once, in two lines, at its
  start. Parts get nothing.
- Token cost: goal ≈ 30, a stop ≈ 25, a dropped line ≈ 30, a note ≈ 40.
  The Coordinator gets the goal, open stops (at most 8), the latest 20
  dropped lines and the notes; this is shown only in the tooltip of "What
  agents get", as usage is opt-in in Ovra.

## 4. The line

- With a plan, the page is **Plan** with two switches, **Plan** and
  **Memory**. Plan shows the goal and Done means (Edit), the plan as one
  metro line, a **Needs your hands** strip when something waits for the
  person, and under the line the picked stop: its tasks with their state
  and what was not taken there.
- The line: travelled part solid, ahead dashed, "you are here" ringed,
  the goal as the last stop. A stop that waits for the person is warm.
  Options not taken branch off as thin dead ends; work built then closed
  as a thick grey branch. Changed decisions run as dashed lanes under the
  line, labelled "old → new". Older stretches fold into one stop with
  counts ("Foundations · 7 · 3 changed · 4 tried") that opens on press.
- Narrow windows and the phone draw the same line top to bottom.
- Built first (2026-12-06): goal and Done means with Edit (opens the
  file), Needs your hands, the line with done stops folded past three,
  ideas not taken as a count on their stop, the picked stop's tasks and
  ideas. Changed decisions as lanes wait for a label that records them.
- While the plan is on, the Coordinator page's header shows a quiet
  **Plan** button (the stop it is at in its tooltip) that opens Plan. The
  list shows no plan mark: a ring and "2/5" there read as a task's
  progress (owner, 2026-12-08). Plan and Memory switch on the page's
  title row; every stop, the goal too, is one equal column on the line. An empty Plan page and Set up offer "Plan it together", which
  tells the Coordinator to draft one. When the person never set "Keep a
  plan" and the Coordinator starts its second task, the conversation
  offers once: Keep a plan (on, opens Plan) or Not now (off).
- Not built: dates, estimates, percentages, dragging, a separate decisions
  view, a text view (the file opens in the editor), a Plan tab in tasks.

## Order

1. Memory (1) and Since you left (2).
2. Goal, stops, labels, the dropped-idea reminder (3).
3. The line and the ring (4).
