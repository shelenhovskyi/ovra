# Dmytro, ops / SRE: round 12

Build: 27e13895, headless, Playwright Chromium, 1440x900 and 1280x800.
Scope: side Logs tab (task vs project, following, finding an error), Data tab
(no database, then a SQLite file with history), Monitor tab (Settings opt-in),
`!` commands in the message box and Continue in Terminal, Copy / Copy as
Markdown, the Activity tab, a failed ("Broken ...") task, the rail's
right-click menu. Fixtures: `small` (plus, per script, `.ovra/servers.json`
with fake servers and `db/app.sqlite` made with Python's sqlite3).

Eight script runs (`/tmp/ux-sre/walk1.ts` to `walk7.ts`, one re-run).
Fake pods print `fake /bin/sh` for every `!` command and always exit 0, so
exit codes of `!` runs were read from the code (`endLine` in
`ui/src/task/commands.svelte.ts`: "Failed, exit N"), not from the screen.

## Summary

Dmytro could do every job: run a command from the box, read server logs, run
SQL against the project's SQLite file and see the history, and turn on
Monitor. The costly problems are about _whose_ and _what exactly_: a task's
Logs tab shows the project's own server lines with nothing saying they are not
the task's, "Continue in Terminal" quietly runs the command a second time,
and every copy path (the run's Copy button, Copy as Markdown, the Commands
tab) drops either the exit status or the commands themselves. The new side
reads calm and monospaced where it matters; it now needs to say where things
come from.

## Findings

### SRE-1 major: a task's Logs tab shows the project's server lines as if they were the task's

- **Area:** ui/src/side (Logs.svelte, Side.svelte); core rule in crates/core/src/logs
- **Window:** 1280x800 and 1440x900
- **Steps:** 1. Project with `.ovra/servers.json` (`api`, preset `broken`).
  2. Settings > Servers > Start api (02:17:07). 3. Coordinator box: "Update the
  deploy config", Enter; open the task. 4. Rail, Task group > Logs.
- **Expected:** the Task group's Logs show what this task's sessions started,
  or, if the project's own lines are included (docs/specs/logs.md: "and the
  project's own when one of them works in the main checkout"), each such line
  or the tab says "Project: api, started by you".
- **Actual:** the task's Logs show `error: no such preset` and `Exited with
  code 1` from the server Dmytro started by hand before the task existed, each
  with "Ask the agent to fix". With one source there is no source name at all,
  so nothing tells him it is not the task's server
  (`sre-1-task-logs-project-server.png`). The tab header is just "Logs"; the
  Coordinator page shows the same lines. The frames confirm the same entries
  for `logs.read {project}` and `logs.read {project, session: "s1"}`.
- **Why it matters for Dmytro:** he reads a red line in a task's log as "this
  agent broke the api" and either stops a healthy task or hands it a fix for
  something it never touched.
- **Suggested fix:** **Size:** flow change. A: keep the task's log to the
  task's sessions only; the project's lines stay on the Coordinator page
  (one place each). B: keep them, but always show the source column when any
  source is the project's, labelled "api (project)", and drop "Ask the agent
  to fix" on project lines.

### SRE-2 major: "Continue in Terminal" runs the command again instead of continuing it

- **Area:** ui/src/task/CommandRuns.svelte, ui/src/terminal/open-in.ts
- **Window:** 1440x900
- **Steps:** 1. Coordinator box: `! ls -la && false`, Enter; the block shows
  "Done · 0.0 s". 2. Press the block's terminal icon ("Continue in Terminal").
- **Expected:** a word that says what happens: the command is typed and run a
  second time in a new shell. For a stopped or timed-out run (where this is the
  block's main button) the command is put on the prompt, not executed, so the
  person decides.
- **Actual:** the side opens Terminal 1 and the full `ls -la` listing appears
  again (`sre-2-continue-in-terminal-reruns.png`): the command ran a second
  time, at once, without a key press. The tooltip says "Run it in a terminal,
  where it can read the keyboard and keep running"; the label says Continue.
- **Why it matters for Dmytro:** `! systemctl restart api` or `! ./migrate.sh`
  stopped half way, then "Continue in Terminal", restarts or migrates again
  from the start. He reads every command before it runs; this one runs
  without him reading it.
- **Suggested fix:** **Size:** small fix for the word plus a flow choice. A:
  rename to "Run again in Terminal" and keep the behaviour for finished runs;
  for stopped/timed-out runs type the command without Enter. B: always type
  without Enter ("Open in Terminal"), one Enter left to the person, which is
  the one press he wants to keep.

### SRE-3 major: no copy path keeps both the command and how it ended

- **Area:** ui/src/task/CommandRuns.svelte (`copy`), ui/src/agents/export.ts,
  ui/src/side/AgentCommands.svelte
- **Window:** 1440x900
- **Steps:** 1. In a task, `! cat config/deploy.yaml`, Enter. 2. Press the
  block's Copy. 3. Right-click the block. 4. Task ⋯ > Copy as Markdown (with a
  Harsh task whose agent commands failed). 5. Commands tab: open a row,
  right-click it.
- **Expected:** for an incident note: the command, its output and its end
  ("exit 2", "Stopped", duration) in a fenced block; the same in Copy as
  Markdown; a Copy on agent commands.
- **Actual:** 2: clipboard gets `$ cat config/deploy.yaml\nfake /bin/sh`, no
  exit status, no fence. 3: no context menu on a run block (messages get "Copy
  message / Copy message as Markdown"). 4: the export has
  `_Edited 1 file, ran 1 command, 3 failed_` and nothing else: neither the
  agent's `curl ...` command nor why it failed, and the person's own `!` run
  and its "Output of your 2 commands sent" note are missing entirely. 5: no
  copy button and no menu on agent commands (still open: SRE-9 for agent
  commands).
- **Why it matters for Dmytro:** the record of what ran is the thing he pastes
  into a ticket; today he retypes it from the screen.
- **Suggested fix:** **Size:** small fix. Copy writes
  ` ```console\n$ cmd\n<output>\n```\nexit 2 · 0.4 s `; the run block
  gets the same right-click menu as messages; the Markdown export writes each
  command as a `$ ...` line under the step summary (output stays out, as the
  file's comment wants) and includes the person's `!` runs.

### SRE-4 minor: a failed task says the same failure four ways and promises it "goes on"

- **Area:** ui/src/agents/steps.ts (line 145), task header, toast, Needs you
- **Window:** 1280x800
- **Steps:** 1. Coordinator box: "Broken restart script for the api", Enter.
  2. Open the task. 3. Open Needs you.
- **Expected:** one plain line: "Failed: Claude's servers are busy (API 529).
  Ovra retried once at 02:12:46. Resume when you want to try again."
- **Actual:** header "Failed"; note "The last turn failed (API Error: 529
  Overloaded). It goes on from where it stopped" (no full stop); toast "Failed.
  Claude's servers are busy right now."; Needs you "Failed: Claude's servers
  are busy right now."; box "Resume with a message" (`sre-4-broken-task.png`).
  "It goes on" reads as "it will continue by itself" while the state is Failed
  and the box waits for him. Nothing says Ovra already resumed it once and it
  failed again (the fake recipe fails both times; the log shows two starts),
  nor when.
- **Why it matters for Dmytro:** he wants to know if something is still
  retrying before he touches it; "goes on" plus "Failed" leaves him watching
  a task that will never move.
- **Suggested fix:** **Size:** small fix. Note: "The last turn failed (API
  529, servers busy). Ovra tried again once at hh:mm. Resume to try again.";
  keep the raw API text in the tooltip.

### SRE-5 minor: an error line in a narrow side gets about 96 px; the fix button eats the line

- **Area:** ui/src/side/Logs.svelte
- **Window:** 1280x800 (side 352 px wide)
- **Steps:** Task Logs with the `api` error lines (as in SRE-1).
- **Expected:** the error text gets the line; the action sits on hover/focus
  or at the line's end below it.
- **Actual:** measured: error text box 96 px wide, so `error: no such preset`
  wraps to two lines of 12 characters, while "Ask the agent to fix" (in mono:
  computed `font-family` is the mono stack, the `.fix { font-family:
  var(--font) }` rule does not win over `.btn`) takes ~170 px on every error
  line. The text it puts in the reply box names an internal tool: "Fix this
  error from api (log line 2, logs_read):".
- **Why it matters for Dmytro:** error lines are the ones he reads closest,
  and they are the ones cut into fragments.
- **Suggested fix:** **Size:** small fix. Show the button only on the hovered
  or focused line (or as an icon with that label), fix the font rule, and drop
  "logs_read" from `askText` (ui/src/side/logs.ts).

### SRE-6 minor: Logs cannot be searched, and Ctrl+F there searches the conversation

- **Area:** ui/src/side/Logs.svelte
- **Window:** 1280x800
- **Steps:** 1. 32 fake servers (the cap; 33 is refused), 26 started: 72
  lines, 16 errors, 27 entries in the source menu. 2. Click a log line, press
  Ctrl+F.
- **Expected:** a filter field on the Logs bar (text match), Ctrl+F focusing
  it while the Logs tab has focus.
- **Actual:** the only ways to narrow are a 27-entry source menu and
  All/Errors. Ctrl+F focuses "Find in conversation" in the centre. Scrolled
  up, new lines arrive with no sign (scrollTop stays 0 with 13 more lines
  below; no "new lines" or "Follow" control), which is fine for reading but
  leaves no one-press way back to following; the list is not focusable
  (`tabIndex -1`), so End works only by luck of focus.
- **Why it matters for Dmytro:** "find the line with `ECONNREFUSED`" is the
  first thing he does in any log.
- **Suggested fix:** **Size:** small fix. A text filter next to Errors; a
  "Jump to latest" chip when not at the end; `tabindex="0"` on the list.

### SRE-7 minor: Monitor says "Nothing runs" while the top bar says "24 running"

- **Area:** ui/src/side/Monitor.svelte, ui/src/running
- **Window:** 1280x800
- **Steps:** 1. 26 servers started (top bar: "24 running"). 2. Settings >
  Extras > Resource usage on. 3. Rail > Monitor on the Coordinator page.
- **Expected:** Monitor lists what runs: the dev servers' pods with memory and
  CPU, or says "Tasks only; 24 servers are in Running".
- **Actual:** "Nothing runs and no copies are on disk."
  (`sre-6-monitor-nothing-runs.png`). Also the palette finds nothing for
  ">resource usage" or ">monitor", so the opt-in is only reachable through
  Settings > Extras; the rail's right-click menu does not offer Monitor
  either.
- **Why it matters for Dmytro:** two screens disagree about what runs on his
  machine; he trusts neither.
- **Suggested fix:** **Size:** small fix for the words ("No task runs");
  flow change for listing servers. A: Monitor lists servers as rows. B: Monitor
  stays tasks only and links to Running. Either way add "Resource usage" to the
  palette.

### SRE-8 minor: Activity rows do not say which part did it, or where

- **Area:** ui/src/access/did-alone.ts, ui/src/side (Activity)
- **Window:** 1440x900
- **Steps:** 1. Coordinator: "Update the deploy config" (three parts). 2. Task
  > Activity.
- **Expected:** each row names the part (docs, tests, lint) and whether it
  wrote in its copy or the real folder; the reason matches the access the task
  shows.
- **Actual:** three identical rows "Wrote NOTES.md 02:11" under "Allowed by
  Full access", while the task's ⋯ menu says "Access: Auto…" (the audit frames
  show sessions s2, s3, s4 writing). Nothing says those were three different
  copies.
- **Why it matters for Dmytro:** an audit row without an actor and a place is
  not an audit row; the access mismatch makes him think the level he chose was
  ignored.
- **Suggested fix:** **Size:** small fix. Add the part's name to each row and
  "in its copy" when the session is isolated; say "Allowed by the part's Full
  access in its copy" when the part's level differs from the task's.

### SRE-9 minor: the Data tab runs the person's DELETE on the real file with no snapshot and no word on where

- **Area:** ui/src/side/Data.svelte
- **Window:** 1440x900, 1280x800
- **Steps:** 1. `db/app.sqlite` with 40 rows. 2. Coordinator page > Data:
  `select * from users`, Ctrl+Enter. 3. `delete from users where id < 5`.
  4. `selec oops`. 5. Open a task's Data tab.
- **Expected:** before a changing statement, a one-press "Snapshot first" (or
  an automatic one, as agents get), so the person's own change also has Undo;
  the tab says which file (real folder or the task's copy); one error message.
- **Actual:** the delete runs at once, "4 rows changed", no snapshot, no
  Undo. The task's Data tab and the project's both say "SQL for
  db/app.sqlite" with no hint of which copy. The typo shows its error twice:
  "Bad_request: near "selec": syntax error ... offset 0." above, and the same
  without the code in the history. The select shows 10 rows in a 20rem scroll
  box, then "20 more rows" (40 rows: 20 kept, 10 visible), which reads as 30.
  The empty state without a database is right: no Data tab at all.
- **Why it matters for Dmytro:** he would never run a DELETE on prod without a
  backup; here the tool that keeps snapshots for agents keeps none for him.
- **Suggested fix:** **Size:** small fix for the double error (drop the
  banner when the history line shows it) and "20 more rows (40 in all)"; flow
  change for snapshots: A: a "Snapshot" button by Run; B: an automatic
  snapshot before any non-SELECT from the person, with Undo like agents get.

### SRE-10 polish: the rail's right-click menu runs off the window's right edge

- **Area:** ui/src/side/Side.svelte (rail menu placement)
- **Window:** 1280x800, 1440x900
- **Steps:** Right-click the rail.
- **Expected:** the menu stays inside the window.
- **Actual:** menu box x 1082, width 200: right edge at 1282 in a 1280 window;
  at 1440 its right border is cut too. It has no title, so "✓ Files ✓ Git"
  does not say it chooses which tabs show.
- **Suggested fix:** **Size:** small fix. Open the menu to the left of the
  pointer near the edge; add a "Show on the rail" header.

Still open from 2026-12-02 (checked this round): SRE-3 (access and network not
shown where he decides: access sits only in the task's ⋯ menu), SRE-7 (agent
commands in the Commands tab show "Failed:" but no exit code or duration),
SRE-9 (no copy on agent commands).

## What worked well

- `!` mode is clear before Enter: the box shows a command chip and Run, the
  run block shows `$ command` in mono, the full command, state and duration,
  and the result waits with "Goes to Claude with your next message / Leave it
  out", so nothing reaches the agent without him.
- Logs are mono, 12 px, timestamped, errors in red, follow the end on first
  open (scrollTop at the end with 59 lines), and keep his place when he
  scrolls up; Errors narrows 72 lines to 16 in one press.
- Data: the tab appears only when the folder has a database; results are a
  real table with NULL shown as NULL; statements are in mono with who ran them
  and when.
- Monitor is truly opt-in and appears on the rail the moment the switch is on.
