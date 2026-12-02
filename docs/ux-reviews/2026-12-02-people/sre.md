# Dmytro, the ops / SRE engineer: people (2026-12-02)

Build: `main` 319269d, headless, Playwright Chromium, 1440x900, light.
Scope: give a task, answer requests, follow progress, Stop, the side
(Terminal, Activity), the Activity log, Settings > Access and Keyboard, the
palette, `!` commands in the reply box. Fixtures: `small` (fake agent,
including its `Stream`, `Harsh` and `Sandboxed` scripts).

Ten script runs. Screenshots of the top findings:
`/mnt/project-files/ovra/ux-people/sre/`.

## Summary

Dmytro can do the job. He can have an agent work in his folder, read every
command before it runs (a 400-character command is shown in full, with
"Show all of it"), stop the agent in 65 ms and later find who allowed each
step in the Activity log. What costs him the most is that the screen is
sometimes wrong about where things happen and what state they are in: a split
task says "In your folder" while its parts work in copies, the Terminal tab
says "Running…" for a command that is only waiting for his answer, and the
audit record of his own `!` command says it ran "in the task's sandbox" on a
computer that has none. Overall it feels trustworthy and fast, but for a
person who trusts nothing by default, a few false sentences in exactly the
places he checks undo much of that trust.

## Findings

### SRE-1 major: a split task's header says "In your folder" while its parts work in separate copies

- **Area:** ui/src/centre (`TaskCentre.svelte`, the `task-in-folder` mark)
- **Size:** small fix
- **Steps:** 1. Open `demo-app`. Leave "How it runs" on Coordinator (the
  default). 2. Type "Tidy the project: docs, tests and lint", Ctrl+Enter.
  3. Open the task from the list.
- **Expected:** The header says where the work happens: in separate copies
  (one per part). Nothing says "In your folder", because no part edits his
  folder.
- **Actual:** The header reads "Ready for review · In your folder · Edit
  files" (`sre-1-split-task-in-your-folder.png`). Edit files' own line says
  "Edits files in a separate copy", so one line both says his folder and a
  copy. Each part's header (docs, tests, lint) says nothing about where it
  runs. The mark comes from the coordinating session, which runs with
  `mode: "direct"` (audit `session_started` for s1), not from where the
  work is done.
- **Why it matters for Dmytro:** "Where does this run, copy or real folder?"
  is the first thing he checks. Here the answer on screen is wrong, so he
  would either refuse to review the parts or stop trusting the mark on tasks
  that really do touch his folder.
- **Suggested fix:** Show the mark by where changes land, not by the
  coordinating session's mode: for a task with parts show "Separate copies"
  (or nothing), and keep "In your folder" for a single-agent folder task.
  Optionally give each part's header the same mark.

### SRE-2 major: the side's Terminal tab says "Running…" for a command that waits for approval, and Stop then calls it two different things

- **Area:** ui/src/side (`commands.ts` `firstLine`, `AgentCommands.svelte`);
  ui/src/agents (`Transcript.svelte`, the Denied flag)
- **Size:** small fix
- **Steps:** 1. Start "Sandboxed run the tests" as One agent. 2. While its
  `npm test` request waits, open Activity, then the Terminal tab. 3. Press
  Stop in the header.
- **Expected:** The Terminal row says the command waits for him (for
  example "Waits for your answer"). After Stop, the transcript and the
  terminal use the same word: "Not run: you stopped the task".
- **Actual:** The row reads "$ npm test / Running…" while the request box
  under the conversation still offers Deny and Allow once
  (`sre-2-terminal-running-while-waiting.png`). After Stop, the transcript
  marks the step "Denied" (he never denied it: Stop sent `agents.interrupt`
  and the core resolved the request as `deny`), and the Terminal says
  "Failed: the turn was interrupted".
- **Why it matters for Dmytro:** He opens the Terminal to see what is
  running _now_. "Running…" for a command he has not allowed makes him
  think the request was a formality and the command already runs. The audit
  in his head ("I denied npm test") is then wrong as well.
- **Suggested fix:** `firstLine(null)` shows "Waits for your answer" while a
  `permissions.requested` for that tool use is open, and "Running…" only
  after it is allowed. A step ended by Stop says "Not run: stopped" in both
  places, and "Denied" only after a real Deny.

### SRE-3 major: network access is never shown where he decides

- **Area:** ui/src/approvals (the request's `where` line), ui/src/centre
  (task header)
- **Size:** small fix (the data is there: the session's `SandboxReport.network`)
- **Steps:** 1. Start "Sandboxed run the tests" as One agent. 2. Read the
  request for `npm test` and the task header. 3. Do the same for a task "In
  my folder".
- **Expected:** Beside "in its copy of demo-app" the request says what
  network the command gets, for example "· allowed sites only" or "· full
  network (no sandbox)".
- **Actual:** The request says "Wants to run a command in its copy of
  demo-app" and "Runs whatever this project's scripts say." Nothing about
  network (`sre-3-no-network-at-decision.png`). The header shows only the
  level ("Edit files"). The one place that says it is the Activity log's
  "Agent started" row, opened by hand: "sandbox fake sandbox for tests,
  network proxy". The only hint in a request is indirect: "Always allow is
  not offered for commands that use the network" (on the curl request).
- **Why it matters for Dmytro:** "With what access and what network?" is
  the question behind every Allow he gives. `npm test` with full network
  and `npm test` behind an allowlist are two different decisions.
- **Suggested fix:** Add the network to the request's place line (one or
  three words, from the session's sandbox report), and to the tooltip of the
  access chip. Show the default (allowlist proxy) only where it differs, as
  the minimalism rule asks: full network without a sandbox is the case that
  needs the words.

### SRE-4 major: the Activity log's record of his own command hides the command and says "in the task's sandbox" when there is none

- **Area:** ui/src/audit (`describe.ts`, `person_command`)
- **Size:** small fix
- **Steps:** 1. Start a task "In my folder" (this computer has no sandbox:
  the Coordinator page says "No sandbox on this computer."). 2. In its reply
  box send `!uname -a && pwd`. 3. Open the Activity log (Ctrl+Alt+L) and
  open the row.
- **Expected:** The row shows the command itself in mono, like the agent's
  "Ran ls -la" rows, and the detail says where it ran: "in your folder, no
  sandbox".
- **Actual:** The row reads "You ran a command" with no command
  (`sre-4-log-you-ran-a-command.png`); the agent's rows beside it show
  theirs. Opened, it says "With ! in the task's reply box, in the task's
  sandbox." Both the task (`session_started`, `"sandbox": null`) and the
  computer have no sandbox.
- **Why it matters for Dmytro:** The audit log is his record of what ran.
  An entry he cannot read without opening it, and that states a containment
  that did not exist, is worse than no entry: he would quote it in an
  incident review.
- **Suggested fix:** Title "You ran" with the command as its object (as
  "Ran" rows do). Build the detail from the session's sandbox: "in your
  folder, no sandbox" / "in its copy, in the sandbox".

### SRE-5 minor: the full command in an opened step is in a proportional font ("ls -la" reads "Is -la")

- **Area:** ui/src/agents (`Transcript.svelte`, `tool-detail`)
- **Size:** small fix
- **Steps:** 1. Start a task In my folder. 2. In the conversation open
  "Edited 1 file, ran 1 command", then "Ran ls -la".
- **Expected:** "Command:" shows the command in mono, the same as the
  summary line above it, the request box and the Terminal tab.
- **Actual:** The summary "Ran `ls -la`" is mono, but the detail "Command: ls
  -la" under it is in the text font, where lower-case l and capital I look
  the same (`sre-5-command-proportional-font.png`). Long commands in this
  detail are also only here in full, so this is the one place he reads
  them in the conversation.
- **Why it matters for Dmytro:** He reads commands character by character;
  `rm -rf ./l` and `rm -rf ./I` are different commands.
- **Suggested fix:** Render command and path details in `<code>` (mono),
  wrapping, as the request box does.

### SRE-6 minor: steps that ran without asking look the same as steps he allowed

- **Area:** ui/src/agents (transcript step), ui/src/side (Terminal rows)
- **Size:** small fix
- **Steps:** 1. Start a task In my folder at Ask first. 2. Allow the README
  edit, then reply "Now check git status".
- **Expected:** `ls -la` and `git status`, which ran without a question
  (audit: `allowed: true, by: policy, rule: quiet mode`), carry a small
  "without asking" mark in the conversation and the Terminal tab.
- **Actual:** "Ran ls -la" and "Ran git status" look the same as a command
  he allowed. The header chip says "Ask first", so a reader assumes every
  step was asked. The truth is one click away (Activity: "2 steps it took
  without asking you. Its access level allows this"), which is good, but
  not where he reads the steps.
- **Why it matters for Dmytro:** "Ask first" plus a command in his real
  folder he was never asked about looks like a bypass until he finds the
  Activity tab.
- **Suggested fix:** A quiet "without asking" flag on such steps (the
  transcript already has a `flag` slot for Denied / Not run), with the
  reason in its tooltip ("Reads only; Ask first lets reads run").

### SRE-7 minor: agent commands show no exit status or duration

- **Area:** ui/src/agents, ui/src/side (`commands.ts`)
- **Size:** small fix
- **Steps:** 1. Run any task with commands. 2. Read the step and the
  Terminal tab.
- **Expected:** Each command shows how it ended (exit 0 / exit N, or
  "failed") and how long it ran, as his own `!` commands do ("Done · 0.0 s",
  with the shell).
- **Actual:** An agent command shows its output only; a failure shows
  "failed" with no code, a success shows nothing. Time shows only in the
  Activity log, to the minute.
- **Why it matters for Dmytro:** Exit codes are how he reads a run. "done"
  as output tells him nothing about whether `npm test` passed.
- **Suggested fix:** Show the exit code when the result carries one (the
  CLI's Bash results end with it on failure) and the time between
  `tool_use` and `tool_result`, in the step's meta slot and on the Terminal
  row.

### SRE-8 minor: Stop has no key, and the palette's "Stop the agent" is a different action

- **Area:** ui/src/centre (`agents.interrupt` / `agents.stop` commands),
  ui/src/keys
- **Size:** small fix
- **Steps:** 1. Start "Stream the logs" In my folder. 2. While it streams,
  press Esc in the reply box, Esc on the page, Ctrl+C. 3. Ctrl+K, type
  "stop". 4. Settings > General > Keyboard.
- **Expected:** One key stops the current step (Esc in the reply box while
  the agent works, or Mod+.) and is listed in Settings > Keyboard; the
  palette entry does what the header's Stop does, under the same word.
- **Actual:** None of the keys stops it (the transcript still streams).
  Keyboard settings list no Stop or Interrupt. The palette offers "Stop the
  agent", which runs `agents.stop` (ends the agent), while the header's
  Stop runs `agents.interrupt` ("Stops this step; you can reply"). The
  mouse Stop itself is excellent: 65 ms to stopped, last words kept.
- **Why it matters for Dmytro:** "Stop it fast" means without finding the
  mouse; two different things called Stop is the kind of thing he would
  get wrong under pressure.
- **Suggested fix:** Bind interrupt to a default key and register it with
  its title "Stop (this step)"; call the palette's `agents.stop` "End
  task" as the glossary says.

### SRE-9 minor: there is no way to copy a command

- **Area:** ui/src/approvals, ui/src/side, ui/src/audit
- **Size:** small fix
- **Steps:** 1. Get the `Harsh` curl request (400 characters). 2. Try to
  copy it from the request, the Terminal tab and the Activity log.
- **Expected:** A Copy control beside the command in the request box, the
  Terminal row and the log row (he pastes commands into a terminal or a
  ticket).
- **Actual:** No Copy control anywhere (0 buttons named Copy on the
  Activity log page). In the request box he can select the text by hand
  (it scrolls inside a 104 px box). On the Terminal tab and in the log the
  command is the text of a row button, which opens or closes the row on
  click.
- **Why it matters for Dmytro:** He wants to re-run or check a command
  himself before he allows it.
- **Suggested fix:** One small icon button "Copy command" in the request
  box and in opened Terminal and log rows.

### SRE-10 polish: the Activity log and the conversation use retired and internal words

- **Area:** ui/src/audit (`describe.ts`), ui/src/agents, core notice texts
- **Size:** small fix
- **Steps:** 1. Start a task as One agent and a Coordinator task. 2. Open
  the Activity log rows; read the Coordinator task's conversation.
- **Expected:** The words of the access chip and the glossary.
- **Actual:** The log says "Allowed by the project's policy (quiet mode)"
  and "Policy changed: Safety: Ask before commands, also without a sandbox"
  while the chip says "Edit files"; rows read "Ovra: spawn agent"; the
  conversation says "Workers docs and tests asked for review", "Started
  worker lint" (glossary: "worker" is retired).
- **Why it matters for Dmytro:** When the log and the chip name the same
  level differently he has to work out whether they are the same setting.
- **Suggested fix:** Use the level names from `access/words.ts` in the log,
  "a read it may do without asking" for quiet mode, "Started part lint".

## Notes (not findings)

- With the fake agent, the side's Terminal tab threw `each_key_duplicate`
  and stopped switching tabs (Terminal showed the Activity content) once a
  task had two turns. The fake reuses tool ids (`tool1`) per turn; real
  Claude ids are unique, so this is fake-only. `AgentCommands` keys rows by
  tool id across _all_ sessions of a split task (`task.flatMap`); if an ACP
  agent numbers ids per session, the same crash would hit real users.
  Keying by session plus id would be cheap insurance.
- The concept-c items I touched are fixed: long commands show "Show all of
  it: more follows" (concept-c #7, SEC-8), and Stop keeps the agent's last
  words with no "is done" toast (concept-c #9).

## What worked well

- Stop in the header: 65 ms from click to "Stopped", the partial text kept,
  "You interrupted this turn." Stop while a request waits also withdraws the
  request.
- The request box: "in your folder demo-app" / "in its copy of demo-app",
  the whole command in mono with a clear "more follows", the agent's claim
  marked as its own words ("The agent says: …"), "Not contained: a saved
  rule runs with your access", "Always allow exactly this command", and no
  Always allow for network commands.
- The side's Activity tab: "2 steps it took without asking you", grouped by
  the reason ("Its access level allows this"), with a link to the log.
- The Activity log: filters (Commands, Asked you, Refused), who allowed
  each step and by which rule ("Allowed by the project's policy
  (Bash(npm test))", "Always allowed from an approval, by a person"),
  append-only, and the "Agent started" row that says copy or folder,
  sandbox and network.
- `!` commands in the reply box: the command, output, shell, time, and the
  choice to send it to Claude or leave it out.
- Settings > Access says plainly that this computer has no sandbox and what
  that means for each level.
