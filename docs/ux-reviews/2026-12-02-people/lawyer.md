# Mykola, in-house lawyer and compliance officer: people (2026-12-02)

Build: d7a54d2, headless, Chromium (Playwright), 1440x900, scripted fake agent.
Scope: first run, Settings (General, Access with every fold open, Network, Keys,
Trust, Rules, Agents, Extras, Devices, About, settings search), the access menu
(Work alone and Full access confirmations), a task "In my folder" (Allow, Always
allow with the saved-answers opt-in, Deny and explain), a Coordinator task with
three parts (Keep, Discard, Ask for changes), "What it did without asking",
task Details, the Activity log (all filters, every row opened), reload.
Fixtures: `small`. 8 script runs.

Screenshots: `/mnt/project-files/ovra/ux-people/lawyer/`.

## Summary

Mykola could answer "what may an agent do without asking" and "can a person
stop it" (the level lines, the Full access box, Stop all agents and the
"Always asks" list are clear and mostly precise), but he could not answer
"what leaves this computer" at all, and the record of decisions does not
stand up as a record: it does not say who chose the default policy, logs
denials without the reason the person gave, and uses internal words (quiet
mode, workers, review r1, Entry b2 of task t1, Safety: Ask before commands)
that match nothing in Settings. Several consent texts contradict each other
in ways a literal reader catches immediately (Work alone "other commands still
ask" vs "commands then run without asking"; "3 things" listed as four;
"Edited 1 file" before the edit was allowed). Overall: well-meant and unusually
honest about the missing sandbox, but not yet something he can sign off on.

## Findings

### LAW-1 major: Nothing says what data leaves the computer or where it goes

- **Area:** ui/src/access (Access pane, Network page), ui/src/start (first run), ui/src/settings (search index)
- **Steps:** 1. Fresh start, read the first screen. 2. Settings, search "privacy",
  "data", "Anthropic", "telemetry", "sent". 3. Access > More > Sites (Network).
- **Expected:** One plain statement, in Settings and at first run, of what is sent
  out: the prompt, files the agent reads and command output go to the agent's
  provider (Anthropic, or the cloud provider named by the setup), from this
  computer; Ovra itself sends nothing else (or says what it does send). The
  Network page says what applies when there is no sandbox.
- **Actual:** Every search returns "No settings match". The first screen says
  only "Billed to your own account." The Network page says "Sandboxed agents
  reach only these; the rest is refused and logged." on a computer that the
  same window says has no sandbox; a literal reader concludes unsandboxed
  agents reach any host, which nothing confirms or denies. The 11 hosts
  "Always allowed for the agent itself" are folded away
  (`law-network-sandbox-only.png`).
- **Why it matters for Mykola:** data flow is the first question of any
  approval; with no statement he must refuse or read source code.
- **Suggested fix:** a short "What leaves this computer" row at the top of
  Access (searchable: data, privacy, network, Anthropic), naming the provider
  from the agent setup; on the Network page without a sandbox, one line:
  "No sandbox here: this list is not enforced; agents reach any site your
  account can."
- **Size:** flow change (needs an owner-approved sentence and a place). Alternatives:
  (a) a row in Access above the levels; (b) a line in the first-run step 1 plus
  a docs page linked from Access.

### LAW-2 major: The log does not say who set the default policy; the first entry reads as if someone changed it

- **Area:** ui/src/audit (`describe.ts`), crates/core (policy_changed carries no author)
- **Steps:** 1. Fresh start, open the project. 2. Settings > Access > Activity log.
- **Expected:** "Ovra set the suggested access for this project: Edit files,
  levels count without a sandbox, saved answers off." and, for later changes,
  "Changed by you".
- **Actual:** The only entry, under "Project": "Policy changed", opened:
  "Safety: Ask before commands, also without a sandbox. No rules."
  (`law-log-who-and-jargon.png`, bottom). Nobody changed anything; "Safety"
  and "Ask before commands" are retired words that appear nowhere in Settings,
  whose level is called "Edit files". Meanwhile Settings > Access shows
  "Levels on this computer: On" (`law-access-defaults-on.png`), a switch whose
  own sentence says "Nothing contains what an allowed command then does",
  which he never turned on.
- **Why it matters for Mykola:** an approval record must separate decisions by
  a person from defaults. Today a default that loosens checks without a
  sandbox looks like an unattributed change.
- **Suggested fix:** record the author in `policy_changed` (person, phone,
  Ovra's suggestion) and describe it with the board's level names
  (`access/words.ts` `LEVEL_NAMES`); title the first one "Suggested access
  set". In Settings, mark the opt-in row "Set by Ovra" while it is still the
  suggestion, as the level already says "Suggested on this computer".
- **Size:** small fix for the wording; flow change for the author field (protocol).

### LAW-3 major: A denial's reason, the level in force and the person's words are not in the log

- **Area:** crates/core (audit events), ui/src/audit
- **Steps:** 1. Task "In my folder", request "Wants to change a file README.md".
  2. Deny and explain: "Not without legal review", Enter. 3. On a part, Ask for
  changes: "Say what lint checks." 4. Activity log, open the rows.
- **Expected:** "Refused README.md, by you: Not without legal review." Kept,
  discarded and sent-back reviews list the files and the person's words.
  An entry allowed without asking names the level that allowed it.
- **Actual:** "Refused README.md. Refused by a person." "Review kept: Review r1,
  decided by a person." "Review discarded: Review r2, decided by a person."
  Ask for changes leaves no entry at all. "Ran ls -la: Allowed by the project's
  policy (quiet mode)" while the task's header says "Ask first" and the parts'
  writes were at "Edit files": the log never names a level.
- **Why it matters for Mykola:** the point of a record is to reconstruct why;
  "a person" and internal ids (r1, r2) cannot be matched to anything on screen.
- **Suggested fix:** add `reason` to `tool_decided` when the person explained a
  Deny; record Ask for changes; name the task and files instead of "Review r1";
  write "by you" (or the phone's name); replace "(quiet mode)" with "at Edit
  files" / "at Ask first".
- **Size:** flow change (protocol fields). Alternative: keep the event as is and
  put the reason in the task transcript only, with a link from the log row.

### LAW-4 major: Work alone's line and its confirmation contradict each other

- **Area:** ui/src/access (`words.ts`: `levelLine`, `commandsReach`)
- **Steps:** 1. Coordinator page, chip "New tasks: Edit files". 2. Pick Work alone.
- **Expected:** The yes describes exactly what the level line will then say.
- **Actual:** The level line: "Edits in a separate copy and runs commands that
  only read. Other commands still ask." The box: "Commands then run without
  asking for every task at Work alone in demo-app on this computer, running
  ones too." After the yes the line becomes "runs plain commands ...
  Installs, network and deletes still ask", a third version. Also "running
  ones too" here, while Full access's box says "Tasks that are already running
  keep their level." (`law-work-alone-contradiction.png`)
- **Why it matters for Mykola:** he reads the consent literally; "commands run
  without asking" is broader than what happens, and the running-tasks rule
  flips between two boxes in the same menu.
- **Suggested fix:** box text: "Plain commands then run without asking in a
  separate copy, for every task at Work alone in demo-app, including running
  ones. Installs, network and deletes still ask." Keep one sentence about
  running tasks per box, worded in parallel.
- **Size:** small fix.

### LAW-5 minor: "Asks only about 3 things" is vague, and the three things differ between screens

- **Area:** ui/src/access (`words.ts`: `levelLine`, `STILL_ASKS`, `ALWAYS_ASKS`)
- **Steps:** 1. Access menu, Full access (`law-full-access-three-things.png`).
  2. Settings > Access > "Always asks, even with full access".
- **Expected:** One list, identical wording in both places, exactly three items.
- **Actual:** "Asks only about 3 things" reads as "approximately 3". The box
  lists "keys and passwords, a git push or gh command, Ovra's own rules and
  folders you made stricter" (four items to a literal reader). Settings lists
  "A git push command and any gh, hub or glab command" and "Ovra's own rules and
  the agent's own settings ... and folders you made stricter".
- **Why it matters for Mykola:** "about" and a list that changes between screens
  are exactly the red flags he looks for in a permission text.
- **Suggested fix:** "Still asks before 3 kinds of step: ..." and build the box
  sentence from `ALWAYS_ASKS` titles so both screens cannot drift.
- **Size:** small fix.

### LAW-6 minor: The transcript says "Edited 1 file" while the edit still waits for approval

- **Area:** ui/src/agents (`steps.ts` burst summary), ui/src/centre
- **Steps:** 1. Task "In my folder". 2. Look above the request card
  "Wants to change a file README.md" before answering.
- **Expected:** "Wants to edit README.md" (or the step hidden until decided).
- **Actual:** "Edited 1 file, ran 1 command +1 −1", with "Edit README.md +1 −1"
  beneath, above an undecided request (`law-edited-before-allowed.png`). After
  Deny it turns into "Ran 1 command, 1 denied".
- **Why it matters for Mykola:** it looks as if the change happened before the
  person said yes, the opposite of "a person stays in control".
- **Suggested fix:** count a step as done only once allowed; a waiting step reads
  "waits for you" in the summary.
- **Size:** small fix.

### LAW-7 minor: The record cannot be found from Settings search and cannot be exported

- **Area:** ui/src/settings (search index), ui/src/audit
- **Steps:** 1. Settings search "log", "audit". 2. Open the Activity log, look
  for a way to save or copy it.
- **Expected:** The search finds Access > Activity log; the log can be saved
  (CSV or Markdown) for a compliance file.
- **Actual:** "No settings match" for both. The log is reachable from Access >
  More (after scrolling), the palette, a task's More > What it did without
  asking > Open the activity log, or the side's Activity tab. No export.
- **Why it matters for Mykola:** he must hand the record to an auditor; he did
  not find it from where he looked first.
- **Suggested fix:** add keywords to the settings index (the palette already has
  "audit", "history"); a "Save as…" in the log's header, the same as a task's
  "Save as Markdown…".
- **Size:** small fix for search; flow change for export (one export format to choose).

### LAW-8 minor: The log speaks internal language

- **Area:** ui/src/audit (`describe.ts`)
- **Steps:** Run a Coordinator task with three parts; open the Activity log.
- **Expected:** The words of the board: task, part, Coordinator, separate copy.
- **Actual:** "Used Ovra: spawn agent", "Used Ovra: request review: Wrote
  NOTES.md.", "Ovra noted on a task board: Entry b2 of task t1. Workers lint
  and docs both changed NOTES.md.", "The Coordinator started a task instead of
  answering. Why: the Coordinator chose a task for it." Retired words ("worker",
  "Safety", "quiet mode") appear here because the words test does not open the log.
- **Why it matters for Mykola:** a record written in jargon cannot be read by the
  person who must sign it.
- **Suggested fix:** "Started part docs", "Asked for review", "Parts lint and docs
  both changed NOTES.md"; drop the circular "Why" line; add the Activity log to
  `words.spec.ts`.
- **Size:** small fix.

### LAW-9 minor: One click on a request turns on a computer-wide switch, in vague words

- **Area:** ui/src/approvals
- **Steps:** 1. Task "In my folder", request to edit README.md. 2. Always allow
  README.md in this project.
- **Expected:** The scope said precisely: which rules start to count, for which
  projects.
- **Actual:** "Nothing contains it on this computer. Saved answers also let this
  project's other auto and folder rules count here, for every task, without
  asking." with "Turn on saved answers on this computer and allow". "Other auto
  and folder rules" is undefined on this screen (there were none), and the
  switch is per computer while the sentence says "this project".
- **Why it matters for Mykola:** a broad switch flipped from a task card should
  state its whole reach; he could not tell whether other projects are affected.
- **Suggested fix:** "This also turns on saved answers for every project on this
  computer: N saved answers and folder rules will then run without asking."
  with the real count.
- **Size:** small fix.

### LAW-10 minor: Billing is stated only when Ovra can detect it; otherwise vague or silent

- **Area:** ui/src/settings (`AgentsPane.svelte`), ui/src/start (`FirstRun.svelte`), ui/src/task (Details)
- **Steps:** 1. First screen. 2. Settings > Agents. 3. A task's More > Details.
- **Expected:** Always a statement: who pays, or "Ovra could not tell who pays:
  check `claude` login" when unknown.
- **Actual:** With the fake agent (billing unknown) the first screen says
  "Billed to your own account." (which account?), Settings > Agents and task
  Details say nothing about billing. Real setups usually report billing
  (`detect.rs`), so this hits only when detection fails, which is the case a
  lawyer most needs flagged.
- **Why it matters for Mykola:** "who is billed" is on his checklist; silence is
  not an answer.
- **Suggested fix:** a fallback sentence in `billingText` for `billing: null`,
  shown in Agents and Details.
- **Size:** small fix.

### LAW-11 polish: "Reads freely" does not say what it may read

- **Area:** ui/src/access (`levelLine`)
- **Steps:** Access, Ask first.
- **Expected:** "Reads the project freely (not keys or passwords)."
- **Actual:** "Reads freely. Asks before every change." Only the Folders fold
  says files outside the project ask; also running `ls -la` counted as a read
  and ran without asking, which a lawyer would not infer from "reads".
- **Suggested fix:** "Reads and lists files in its folders. Asks before every change."
- **Size:** small fix.

## What worked well

- The access levels each have one concrete line, and the missing sandbox is
  said plainly and repeatedly ("cannot contain what a command does once it
  runs"), never glossed over.
- Full access needs a second, explicit press whose button names the scope
  ("Give full access for every new task in demo-app") and says Discard cannot
  undo outside changes.
- Risky Extras are all off by default (scheduled tasks, taking the recommended
  answer after 30 minutes, several attempts, second opinion).
- "Stop all agents" sits in the access menu, one click from anywhere.
- "What it did without asking" per task is exactly the view he wanted, and the
  log is append-only, without file contents or tokens, and filterable by
  "Asked you" and "Refused".
- The phone pane states precisely what a phone may and may not do, and when
  pairing expires; phone decisions are logged with the device name.
