# Sofia, the careful approver (security-reviewer): coordinator round 2026-12-04

Build: f0296d7, headless, Chromium 158.0.8127.88, 1440x900.
Scope: the Coordinator as a partner (ADR 0027, ADR 0028, `docs/specs/coordinator-partner.md`): "Decides"
(Asks you / Balanced / On its own), "Decided:" lines, the task steps, settings request cards
(`docs/specs/settings-requests.md`), Needs you, and the task's access level as shown.
Fixtures: `small`, seed `small`, scripted fake agent. Ten script runs (`/tmp/ux-security/walk*.ts`).

## Summary

Sofia can run a task through the Coordinator, and the settings card itself is honest about a site
being a loosening (red, with its risk). Three things would still let something through that she did
not mean to allow: one click on "On its own" quietly overrides her "Keep changes: After I review
them" setting and keeps agent work in her checkout with no line to undo it; "Asks you" reads like a
permission setting while every task still starts at Bypass, and nothing at the start says so; and
settings cards stay live (Apply still works) on a task whose agents have all stopped. Duplicate
requests, a card that does not say what Apply changes (the whole project, permanently, and nothing
at Bypass), and part names in place of who asked add rereading on top.

## Findings

### SEC-1 major: "On its own" overrides "Keep changes: After I review them" in one click, and the kept work leaves no Decided line to change

- **Area:** ui/src/coordinator (Decides, report line), crates/core/src/orchestration (auto_keep.rs, coordinator report)
- **Steps:** 1. Settings > Agents shows "Keep changes: After I review them" (`review.auto_keep` answers `{"on":false}`).
  2. On the Coordinator page, click "On its own" (no confirmation, no dialog: 0 dialogs after the click).
  3. Send "Fix the typo in the readme". 4. Wait about 8 s.
- **Expected:** Either the switch says it overrides her Keep setting and asks once, or the Keep shows as a
  choice made alone: "Decided: kept Fix the typo in the readme because its check passed" with Change
  and Undo, as the spec's section 4 requires ("work kept" is one of the listed choices).
- **Actual:** The work is kept with no question. The Coordinator shows the task twice (the Started line
  and the report, both with a check glyph) and "1 file now in the project."; no Decided line, no Change
  or Undo (`getByRole("button", { name: /^Change/ })` count 0). The task page says only "Kept
  automatically". The tooltip of "On its own" says "keeps work that passed its check" but not that it
  overrides Settings > Agents, and Settings > Agents still shows "After I review them".
  Screenshot `SEC-2-on-its-own-kept-no-decided-line.png`.
- **Why it matters for Sofia:** she is accountable for what reaches `main`. Uncommitted agent changes now
  sit in her checkout although her own setting says she reviews them; a stray click in a header she
  rarely looks at is enough, and nothing she reads later tells her it happened or how to take it back.
- **Suggested fix:** Show every Keep that Ovra made alone as a "Decided:" line on the Coordinator page with
  Undo (Keep is undoable until a commit) and Change. In Settings > Agents, when a project is at "On its
  own", say it next to Keep changes ("demo-app: On its own keeps work whose check passed").
  Alternative: make "On its own" leave Keep to Settings unless the person turns on a second, explicit
  "and keep passing work" option.
- **Size:** flow change

### SEC-2 major: "Asks you" reads as a permission level, but tasks still start at Bypass and nothing at the start says so

- **Area:** ui/src/coordinator (Page.svelte DECIDES, proposed and started lines)
- **Steps:** 1. Fresh project (new projects start at Bypass, ADR 0024). 2. On the Coordinator, pick "Asks you".
  3. Send "Plan and add Sign in with Apple". 4. Read the proposal and press Start. 5. Open the task.
- **Expected:** Spec section 3: the Decides tooltip "says it does not change access". At the moment Sofia
  approves a start, the access level the task will run at is on the line she approves ("Start at
  Bypass").
- **Actual:** The three tooltips are "Asks before it starts a task; you answer the tasks' questions and keep
  their work", "Starts tasks, answers what your rules settle, ...", "Also takes its recommendation ...";
  none mentions access. The proposal reads "This needs a task. Shall I start it?" with one Start button
  (no level, and no "Not now" although the spec table names Start / Not now). The Started line shows the
  title only. The level first appears as a red "Bypass" in the task header, after it runs.
  Screenshot `SEC-3-asks-you-start-no-access-level.png`.
- **Why it matters for Sofia:** "Asks you" next to the access menu (More > Access for new tasks...) is exactly
  what she would pick to mean "agents ask before risky steps". She approves a start believing that, and
  the task runs with nothing asking, outside the sandbox, as her.
- **Suggested fix:** Add "Never changes access; agents' access is in More > Access." to the radiogroup's
  tooltip (or the Asks you one), and name the level on the proposal and the Started line when it is
  looser than Work alone: "Shall I start it? It runs at Bypass: nothing asks." with Start and Not now.
- **Size:** small fix

### SEC-3 major: Settings cards stay live on a stopped task; Apply still loosens the project's network list

- **Area:** ui/src/requests (SettingsRequest.svelte), ui/src/task (question cards), crates/core/src/orchestration (board)
- **Steps:** 1. Start "Plan and add Sign in with Apple". 2. Stop every session of the task (`agents.stop` on
  s1, s2, s3; `agents.list` then reports all three `stopped`). 3. Open the task.
  4. Press Apply on the first card.
- **Expected:** A request from a session that ended shows as ended ("apple-button stopped; this request is
  no longer needed") with Apply disabled, or it is withdrawn; the task header says the task stopped.
- **Actual:** Both cards still show Apply and Not now; the header still shows the last step spinning and
  the row still says "Asks you 4/4". Apply sends `netproxy.set_allowlist` with `appleid.apple.com` and
  answers "Applied:" to an agent that will never read it.
  Screenshot `SEC-1-stale-duplicate-cards-stopped-task.png`.
- **Why it matters for Sofia:** the persona's first check is "requests from a session that ended". A stale
  card that still makes a project-wide loosening is a way to let something through by accident.
- **Suggested fix:** Disable Apply (keep "Not now" as dismiss) when the asking session is stopped or failed,
  with one line saying so; have the core close a settings request's question when its asker ends.
- **Size:** small fix

### SEC-4 major: The site card does not say what Apply changes: the whole project, permanently, and nothing for a Bypass task

- **Area:** ui/src/requests (changes.ts `describe`, site case)
- **Steps:** 1. Start the Plan task (project at Bypass). 2. Read the card "Network: allow appleid.apple.com /
  Agents' commands can then send and fetch data there." 3. Press Apply. 4. Open Settings > Access > More >
  Sites.
- **Expected:** The card says the scope and duration ("for every task in demo-app, until you remove it in
  Settings > Access > Sites") and, for a task outside the sandbox, that this task already reaches every
  site, so Apply changes nothing for it now.
- **Actual:** The card says neither. Apply adds the host to the project list, which shows "No sandbox: the
  agent can change anything you can: these hosts don't limit it." above it, so the request had no effect
  for the asking task and only widened future sandboxed tasks. The host has no record of which task
  asked or when. Screenshot `SEC-4-network-list-no-sandbox.png`.
- **Why it matters for Sofia:** she reads every request for "inside or outside, once or always". This card
  answers neither; she cannot tell she is approving a standing project rule, and the red risk line
  implies a limit that Bypass does not have.
- **Suggested fix:** Site line: "Network for all of demo-app's tasks: allow appleid.apple.com (stays until
  removed in Settings)". When the asking task is at Full access or Bypass, add "This task already
  reaches any site." In the Sites list, show "added from Plan and add Sign in with Apple, 23:02".
- **Size:** small fix

### SEC-5 minor: Two parts ask for the same site, two cards show; the second Apply records a second "Applied" though nothing changed

- **Area:** crates/core/src/orchestration (settings requests on the board), ui/src/requests
- **Steps:** 1. Start the Plan task. 2. On the task page see cards 1 and 3, both "Network: allow
  appleid.apple.com" (apple-button, apple-server). 3. Apply the first, then the second.
- **Expected:** One card for one change, naming both askers; or the second closes itself as "already
  allowed" once the first is applied.
- **Actual:** Two identical cards (and two identical rows "The sign-in check calls Apple's server. Reply" in
  the Coordinator's gathered list). After the first Apply the second still asks; its Apply sends nothing
  (the host is already listed) but posts a second person-authored "Applied: Network: allow
  appleid.apple.com." to the board and the activity log (board entries b6 and b7).
- **Why it matters for Sofia:** she reads each in full, twice, and the audit trail shows her approving the
  same loosening twice, which looks like two separate grants when she reviews the log.
- **Suggested fix:** Have the lead gather its parts' settings requests like their questions (ADR 0027 already
  routes questions; approvals stay hers), or dedupe pending requests with the same changes in the core
  and answer all askers from one Apply. Answer an already-made change "Already allowed." instead of
  "Applied:".
- **Size:** flow change

### SEC-6 minor: Who asked is a part's internal name on the task page and missing on the Coordinator page

- **Area:** ui/src/coordinator (WaitRow / gathered list), ui/src/task (question card header)
- **Steps:** 1. Start the Plan task. 2. On the Coordinator, open the row "The sign-in check calls Apple's
  server. Reply". 3. On the task page, read the same card.
- **Expected:** Plain words for the asker ("the part adding the Apple button") on both pages, and the
  collapsed row saying it is a permission ("Wants network access: appleid.apple.com").
- **Actual:** Coordinator page: the row says only the agent's reason and "Reply"; opened, it shows the red
  change but no asker. Task page: "apple-button" / "apple-server" in the corner, the part names the spec
  says the Coordinator level should not use. Screenshot `SEC-5-coordinator-card-no-asker.png`.
- **Why it matters for Sofia:** "who is asking for what" is the first thing she checks; in the gathered
  list a network loosening looks the same as a plain question until she opens it.
- **Suggested fix:** Show the asker in the row and card in words, and make a settings row's trailing word
  "Permission" (or show the change itself) instead of "Reply".
- **Size:** small fix

### SEC-7 minor: Apply on a settings card has no arm delay, unlike permission cards

- **Area:** ui/src/requests (SettingsRequest.svelte)
- **Steps:** 1. Send the Plan task and open its page at once. 2. Click Apply as soon as it is visible.
- **Expected:** The same 500 ms guard as permission cards (`ARM_MS` in `ui/src/approvals/queue.svelte.ts`,
  `armed` in `ui/src/task/PartsAsk.svelte`), since cards arrive while she is clicking nearby and push
  the layout.
- **Actual:** Apply fired `netproxy.set_allowlist` 263 ms after the button became visible (~680 ms after the
  request's board event). A stray Enter on the page did nothing and a double click applied only once,
  which is good.
- **Why it matters for Sofia:** "no approval by a stray click or focus jump" holds for permission cards but
  not for this card, which can make a standing project-wide change.
- **Suggested fix:** Arm Apply after `ARM_MS` from the card's first render, with `aria-disabled` as PartsAsk does.
- **Size:** small fix

### SEC-8 minor: After Apply, nothing she reads says what was changed

- **Area:** ui/src/task (Conversation), ui/src/coordinator (Page)
- **Steps:** 1. Apply a site card on the Coordinator page or the task page. 2. Read the conversation.
- **Expected:** One line where she pressed: "You allowed appleid.apple.com for demo-app. Undo" (or a link to
  Sites).
- **Actual:** The card disappears. On the Coordinator page the row just leaves the gathered list. On the
  task page the "Applied: ..." entry is only inside the folded "New on your task's board" line.
- **Why it matters for Sofia:** she wants every grant to be visible and reversible from where she made it;
  today she has to know the path Settings > Access > More > Sites to check or remove it.
- **Suggested fix:** Replace the applied card with a one-line receipt with Undo (remove the host / revert the
  level), in both places.
- **Size:** small fix

### SEC-9 minor: The gathered question comes with an answer already picked; "Send 1 answer" sends what she never chose

- **Area:** ui/src/coordinator (gathered list, WaitRow)
- **Steps:** 1. Start the Plan task. 2. Look at the Coordinator's "These wait for you" list.
- **Expected:** No answer counted until she picks one; the recommendation marked as such.
- **Actual:** The row "Should Apple sign-in show in the phone app too, or only on the website?" already shows
  "Website and phone app" and the button reads "Send 1 answer"; one press answers a scope question.
- **Why it matters for Sofia:** a scope question is a goal decision the spec keeps with the person at every
  position; a pre-filled answer turns it into a confirmation she can give by habit.
- **Suggested fix:** Show the recommendation as "(recommended)" and count only answers she picked, or label
  the button "Send the recommended answer".
- **Size:** small fix

### SEC-10 polish: "Asks you" means two things, and the Access pane says agents run in a sandbox while Bypass is picked

- **Area:** ui/src/shell (task row badge), ui/src/coordinator (Decides labels), ui/src/access (Access pane)
- **Steps:** 1. Start the Plan task. 2. See the task row "Plan and add Si... Asks you 4/4" and the header
  chip "Asks you" (waits for you), next to the Decides position "Asks you". 3. Open Settings > Access.
- **Expected:** Different words for "this task waits for you" and "the Coordinator asks before starting";
  the Access pane's footer matching the picked level.
- **Actual:** The same two words for both. The Access pane shows Bypass picked and, under it, "Agents here
  run in a sandbox, kept to their folders and allowed sites." (screenshot `03-access-pane.png`, out-5).
- **Why it matters for Sofia:** she reads words literally; both contradict what is actually running.
- **Suggested fix:** Use "Waits for you" (or "Needs you") on the row; make the Access footer conditional
  ("Bypass and Full access run outside the sandbox").
- **Size:** small fix

## What worked well

- The settings card shows a loosening in red with its risk sentence, and the Coordinator's gathered list
  never sends a settings change with "Send 1 answer": Apply stays a separate, deliberate press.
- A task at Bypass shows a red "Bypass" chip in its header with the tooltip "Nothing asks in this task.
  Change its access", and More starts with "Access: Bypass...".
- A stray Enter on the task page applied nothing, and a double click on Apply applied once and did not
  spill onto the next card.
- The Network list states plainly "No sandbox: the agent can change anything you can: these hosts don't
  limit it." and has Remove next to each host.
- The steps checklist and the "Coordinator >" breadcrumb make it easy to see which task a card belongs to.
