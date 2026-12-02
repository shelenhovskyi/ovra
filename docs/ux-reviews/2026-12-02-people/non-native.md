# Bohdan, the non-native English speaker: people round

Build: `main` 3e00d4e, headless, Playwright's bundled Chromium, 1440x900 (and
1100x700 for one check), light theme, scripted fake agent.
Scope: first screen, giving tasks (in Ukrainian), requests (Allow once, Deny,
Always allow, Deny and explain), review (Show changes, Keep, Undo, Ask for
changes, Discard), a split task with parts, the Coordinator page, the side,
Settings (General, Agents, Access, Devices, Extras, Copies, Keyboard), the
palette, a reload. Fixtures: `small`.

Shortcuts were tested with Ukrainian-layout key events: the physical `code`
of the US key and the Cyrillic `key` (for example `code: "KeyK"` and the Cyrillic letter on that key as `key`).
Screenshots: `/mnt/project-files/ovra/ux-people/non-native/`.

## Summary

Bohdan can do the whole job: Ukrainian task text shows correctly everywhere
(list, heading, conversation, palette search, toasts) and every shortcut he
tried works on the Ukrainian layout. What costs him most is the English at
the moments that matter: the no-sandbox and "saved answers" sentences in the
request box are too hard for B1 exactly when he must decide about safety, and
the access levels and run modes share words ("Edit files", "Work alone",
"Ask first") in a way that makes a state look like a button. On top of that,
one state has many names ("done", "ready", "to review", "wait"; "agent",
"Claude", "worker", "part"), so he keeps translating words that mean the same
thing.

## Findings

### ESL-1 major: The no-sandbox and "saved answers" sentences cannot be read at B1, at a safety decision

- **Area:** `ui/src/approvals` (`box.ts`), `ui/src/access` (`words.ts`), `ui/src/settings` (Access pane). Security wording: needs the reviewer agent.
- **Steps:** 1. Start a task "In my folder" on a computer without a sandbox. 2. The request "Wants to change a file" appears. 3. Read the line under the diff. 4. Click "Always allow README.md in this project". 5. Open the access chip, then Settings > Access.
- **Expected:** Short sentences with common words: what happens if I click, and what the risk is.
- **Actual:** Under the diff: "Not contained: a saved rule runs with your access." After Always allow: "Nothing contains it on this computer. Saved answers also let this project's other auto and folder rules count here, for every task, without asking." with the button "Turn on saved answers on this computer and allow" (`esl1-always-allow-text.png`). Access menu: "This computer has no sandbox yet (a fence the system puts around an agent). Ovra checks what the agent names, but cannot contain what a command does once it runs." Settings > Access: "Levels on this computer: On. Edit files and Work alone count on this computer. Nothing contains what an allowed command then does." A B1 reader knows "contain" as "have inside", so "Nothing contains it" reads as "it is empty"; "auto and folder rules count here", "what the agent names" and "a fence the system puts around" need a translator.
- **Why it matters for Bohdan:** This is the one place where not understanding costs him something real: he either clicks through a risk he did not read or stops and pastes the text into a translator every time.
- **Suggested fix:** One idea per sentence, subject first, common verbs. For example: under the diff "No sandbox. If you allow this, it runs with your rights."; after Always allow "No sandbox on this computer. If you turn this on, Ovra runs saved commands without asking, in every task of this project. Nothing stops what they do." and the button "Turn on and allow"; the access menu "No sandbox on this computer. Ovra checks each request, but it cannot stop a command after it starts."; Settings "Without a sandbox, these levels still work. Allowed commands run with your rights." Add these screens to `words.spec.ts` with a word budget.
- **Size:** small fix

### ESL-2 major: Access levels and run modes share words; "Edit files" looks like a button

- **Area:** `ui/src/access` (level names), `ui/src/coordinator` (`Box.svelte`, "How it runs" menu), `ui/src/centre` (task header chip), `docs/glossary.md`.
- **Steps:** 1. Open the project: the Coordinator header says "New tasks: Edit files". 2. Open "How it runs": "One agent - Works alone in its own copy", "In my folder - Changes your files; asks first" (`esl2-how-it-runs-menu.png`). 3. Open a task: its header shows a shield and "Edit files" (or "Ask first"). 4. Click it: the levels are "Ask first", "Edit files", "Work alone", "Full access" (`esl2-access-levels.png`).
- **Expected:** A state reads like a state, and one word means one thing.
- **Actual:** "Edit files" is a verb phrase, so the chip in the task header reads as an action ("open the files to edit"), not as "this task may edit files without asking". "Work alone" (a level: runs read-only commands without asking) and "Works alone" (a mode: one agent instead of the Coordinator) are the same words for two different ideas on two menus. "Ask first" is a level, and "asks first" is also the description of the "In my folder" mode. Bohdan reads keywords, not whole sentences, so he matches these as the same setting.
- **Why it matters for Bohdan:** He sets the wrong control: he changes the level when he wanted a different mode, or tries to "Edit files" from the header.
- **Suggested fix:** Needs a decision on the names. Option A: name levels by what still asks, as states: "Asks before every change", "Asks before commands", "Asks before risky commands", "Full access", and the chip "Access: Asks before commands". Option B: keep the four names but prefix the chip with "Access:" everywhere (as "New tasks:" already does) and change the One agent line to "One Claude, in a separate copy" so "alone" is used only once.
- **Size:** flow change

### ESL-3 minor: One state has many words: done, ready, to review, wait, approval

- **Area:** `ui/src/notify` (toasts), `ui/src/coordinator` ("These wait for you"), `ui/src/list`, `ui/src/centre`, `ui/src/needs`.
- **Steps:** 1. Start a One agent task and let it finish. 2. Start a Coordinator task with three parts. 3. Read the list, the toasts, the Coordinator page and the task.
- **Expected:** The status word from the glossary, the same word in the toast, the row and the header.
- **Actual:** For one task in review: header "Ready for review", toast "<title> is done: 1 file changed." (`esl3-toasts-mixed-words.png`). For the split task: row "Ready for review", its parts "Ready", list line "3 parts ready", toast "3 changes to review", dock "3 parts wait for review.", Coordinator page "These wait for you:". For a request: row "Wants approval", the pill over the palette "1 approval waits", top bar "Needs you". For a task whose only edit he denied: row "No changes", toast "is done." Concept-c #9 (toast "is done") is still open.
- **Why it matters for Bohdan:** "Done" means finished to him; he does not expect to review something that is "done". Each new word sends him to check whether it is a new state.
- **Suggested fix:** Toasts say the status word first, then the title: "Ready for review: <title>", "Wants approval: <title>", "No changes: <title>". Use "Ready for review" for parts too, and "Needs you" instead of "These wait for you" and "1 approval waits". Extend `words.spec.ts` to the toasts.
- **Size:** small fix

### ESL-4 minor: Toasts put a Ukrainian title inside an English sentence

- **Area:** `ui/src/notify`.
- **Steps:** 1. Start a folder task a Ukrainian task ("Fix the error in README: the word teh must be the"). 2. Wait for its request toast.
- **Expected:** He can see where his title ends and Ovra's message begins.
- **Actual:** "<the Ukrainian title, with its own colon> needs you: Edit README.md", wrapped over five lines in a 260 px toast (`esl3-toasts-mixed-words.png`, bottom left). The title has its own colon, so there are two colons and two languages in one sentence. Same with "<a Ukrainian title meaning: Explain what this project does>: 3 changes to review".
- **Why it matters for Bohdan:** Mixed-language sentences are the hardest to read for him; the English grammar wraps around his own words.
- **Suggested fix:** Two lines: the title alone in bold (one line, cut with an ellipsis), then the English status line ("Wants approval: Edit README.md"). The same layout fits ESL-3's wording.
- **Size:** small fix

### ESL-5 minor: After "Deny and explain" his reason is gone; the denied edit shows tool field names

- **Area:** `ui/src/centre` (transcript tool lines), `ui/src/approvals`.
- **Steps:** 1. A request "Wants to change a file" appears. 2. Click "Deny and explain…", type "<a Ukrainian sentence: do not change this file, create a new NOTES.md>", press Enter. 3. Unfold "Ran 1 command, 1 denied", then the Edit line.
- **Expected:** His reason is visible next to "Denied", so he knows it was sent and what he said.
- **Actual:** The reason is sent correctly (`permissions.answer` with `"message":"<a Ukrainian sentence: do not change this file, create a new NOTES.md>"` in `session.log`) but appears nowhere on screen. The unfolded line says "Edit README.md Denied" and "File: README.md / Old string: teh / New string: the" (`esl5-denied-reason-missing.png`). "Old string" and "New string" are the tool's input names, which the glossary says not to show as text.
- **Why it matters for Bohdan:** Writing the reason in English or Ukrainian takes him effort; when it disappears he cannot tell if it arrived and writes it again in a message.
- **Suggested fix:** Show "Denied: <reason>" on the tool line, or as his own message in the conversation. Show the edit as the same small diff the request used ("- teh / + the") instead of "Old string / New string".
- **Size:** small fix

### ESL-6 minor: Words outside the glossary are still on screen (own copy, session, worker, agent)

- **Area:** `ui/src/coordinator/Box.svelte` (lines 77 and 384), `ui/src/settings/PassportField.svelte`, `crates/core/src/orchestration/tasks.rs` (line 746), `ui/src/task/Composer.svelte`, `ui/src/review`, `ui/src/palette`.
- **Steps:** 1. Open "How it runs". 2. Open Settings > Extras. 3. Start a Coordinator task and read its conversation. 4. Look at the task's message box and Ask for changes. 5. Open the palette and type text.
- **Expected:** The glossary's words: "Separate copy", "task", "Claude".
- **Actual:** "Works alone in its own copy" and "Attempts, each in its own copy" (`own copy` is retired); Settings > Extras "What each session ran with" (`session` is retired); the split task's conversation "Part docs asked for review and ended its turn" and "Parts tests and lint asked for review and ended its turn" (retired "asked for review", "ended its turn" is an idiom, and "Parts … its" is wrong grammar, `esl6-split-task-words.png`). The one doing the work is "Claude" in the conversation, in the label "Message to Claude" and in "Claude is ready", but "the agent" in the placeholder "Message the agent, or ! to run a command", in "Send to the agent", "What should the agent change?" and in the palette group "Ask agent", and "agents" in "Splits it among agents" and "Stop all agents".
- **Why it matters for Bohdan:** Three names for one helper means three dictionary look-ups and a doubt whether "the agent" is someone other than Claude.
- **Suggested fix:** "One agent: Works alone in a separate copy" (or ESL-2's wording); "What each task ran with"; the core note "Part docs is ready for review" / "Parts tests and lint are ready for review"; "Message Claude, or type ! and a command"; "Send to Claude"; palette group "Ask Claude". Let `words.spec.ts` open the How it runs menu, Settings > Extras and a split task's conversation.
- **Size:** small fix

### ESL-7 minor: Idioms and rare words a B1 reader stops at

- **Area:** `ui/src/review/DecisionBar.svelte`, `ui/src/settings` (several panes), `ui/src/centre`, `ui/src/access`.
- **Steps:** Walk the review, Settings and the task header, reading each label.
- **Expected:** Common words, no idioms.
- **Actual and suggested replacements:**

  | On screen                                     | Where                                         | Plain English                                                |
  | --------------------------------------------- | --------------------------------------------- | ------------------------------------------------------------ |
  | Discard for good                              | Discard's question                            | Discard forever (or "Yes, discard")                          |
  | If tasks stop counting against your plan.     | Settings > Extras, Start Claude in a terminal | If tasks stop using your plan's limits.                      |
  | What a task's copy runs first, and leftovers. | Settings > General > Copies                   | Setup steps for copies, and old copies.                      |
  | Extra tasks wait their turn.                  | Settings > Agents                             | Other tasks wait in a queue.                                 |
  | a fence the system puts around an agent       | access menu                                   | (see ESL-1)                                                  |
  | Go back to here                               | under his first message                       | Undo to this point                                           |
  | waiting under 1 min                           | task header                                   | waiting less than 1 min                                      |
  | Asks only about 3 things.                     | Full access                                   | Asks only before 3 risky actions. (name them in the tooltip) |
  | Take the recommended answer after 30 minutes  | Settings > Extras                             | Use the suggested answer after 30 minutes                    |
  | Look                                          | Settings > General                            | Appearance (or Theme)                                        |
  | Message the agent, or ! to run a command      | message box                                   | Message Claude, or type ! and a command                      |

- **Why it matters for Bohdan:** Each one is small, but together they are why he keeps a translator open next to Ovra. "Discard for good" is the worst: "for good" can read as "for a good reason" on a button that cannot be undone.
- **Suggested fix:** Replace as in the table; add a short "plain words" check to the copy review (no phrasal verbs or idioms in buttons and status lines).
- **Size:** small fix

### ESL-8 minor: Parts of a Ukrainian task get English-only names

- **Area:** `crates/mcp-server/src/tools.json` (`spawn_agent.name`, security code: reviewer needed; it gives no new reach), `crates/core/src/orchestration`, `ui/src/list`, `ui/src/side`.
- **Steps:** 1. Give the Coordinator a Ukrainian task meaning "Tidy the project: docs, tests and linter". 2. Look at the parts in the list, the side's part buttons and the dock's "Review …" button.
- **Expected:** Parts named in the language of the request, as the task itself is (the naming prompt in `crates/core/src/agents/naming.rs` asks for "the language the request is written in").
- **Actual:** Parts show their `name`, which the tool schema limits to `^[a-z0-9][a-z0-9-]{0,39}$` because it is also the branch name. So a Ukrainian task always gets English (or transliterated) slugs like "docs", "tests", "lint", or "fix-config-parser" with a real Claude; the dock says "Review lint" (`esl6-split-task-words.png`). The fake agent's English part names are not the finding; the ASCII-only label is.
- **Why it matters for Bohdan:** His own task comes back to him as a list of English slugs he has to translate back to match against what he asked.
- **Suggested fix:** Needs a decision. Option A: add an optional `title` (any language, "in the language of the request") to `spawn_agent` and show it in the UI; the `name` stays for the branch. Option B: show the first line of the part's task text (already its "What was done" summary source) in the row, and the slug only in the tooltip.
- **Size:** flow change

### ESL-9 polish: A long unnamed task is cut in the heading and in its tooltip

- **Area:** `crates/core/src/agents` (fallback title), `ui/src/list/Row.svelte`, `ui/src/centre` header.
- **Steps:** 1. Start a 150-character Ukrainian task ("Add input checks to the config parser and write tests for an empty file, ...") (150 characters). 2. The agent does not name it (in this run, naming had no answer). 3. Hover the row and the heading.
- **Expected:** The tooltip shows the whole text.
- **Actual:** The title is cut to about 48 characters with "…" in the row, the heading, the Coordinator's "Started" line and the `title` tooltip too (`rows` in `out-2/session.log`: the `"title"` field cut after about 48 characters). The full text is only in his first message.
- **Why it matters for Bohdan:** Ukrainian words are long; two tasks that start the same way look the same.
- **Suggested fix:** Keep the cut title, but put the full request in the row's and heading's tooltip.
- **Size:** small fix

### ESL-10 polish: Search does not find a task typed on the wrong layout

- **Area:** `ui/src/palette` (`search.ts`).
- **Steps:** 1. Have a task a Ukrainian title ("Fix the bug ..."). 2. Press Ctrl+K and type its first four letters in Cyrillic: the task is found and highlighted. 3. Type the same keys on the Latin layout by mistake: "dbghfd".
- **Expected:** The task is still found (many Ukrainian tools and browsers do this).
- **Actual:** Only "New task dbghfd" and "Send dbghfd to …" (`out-2/06-palette-wrong-layout.png`), so Enter starts a task named "dbghfd".
- **Why it matters for Bohdan:** He switches layouts all day; typing a query on the wrong one is his most common typo.
- **Suggested fix:** When a query finds no task, also match it mapped through the other layout (Latin to Ukrainian and back, a fixed 33-key table), and show the found task first.
- **Size:** small fix

### ESL-11 polish: Under the "Needs you" heading sits a task that does not need him

- **Area:** `ui/src/list/List.svelte`.
- **Steps:** 1. Have one task in review and one with "No changes". 2. Look at the list.
- **Expected:** Rows under "Needs you" need him.
- **Actual:** The "No changes" row comes right after the "Needs you" rows; only a gap separates them (`esl2-access-levels.png`, left). When nothing waits, the heading says "Nothing needs you", which works well.
- **Why it matters for Bohdan:** He reads headings literally and opens the "No changes" task to find what it wants.
- **Suggested fix:** A thin divider, or a quiet "Other tasks" heading, between the groups while both exist.
- **Size:** small fix

## What worked well

- Every shortcut he tried works on the Ukrainian layout (Cyrillic `key`, US `code`): Ctrl+K opens the palette, Ctrl+N moves in it, Alt+N focuses the Coordinator box, Alt+J goes to the next thing that needs him (twice, part by part), Ctrl+Enter and Ctrl+Backspace answer the request from anywhere on the page, Ctrl+Shift+K keeps changes, Ctrl+, opens Settings, Ctrl+Shift+P shows commands, Alt+P goes to a file, and N/P in a diff match on `code`.
- Ukrainian text shows correctly everywhere: list rows (cut with an ellipsis), the heading, his messages, «» quotes, the Coordinator page, toasts, Earlier tasks, and palette search with the match highlighted. His reason for a denial reaches the agent byte for byte.
- The naming prompt asks for a title in the request's language, so with a real Claude his tasks keep Ukrainian names.
- The review words are short and clear: "Show changes", "Keep changes", "Ask for changes", "Discard", "Undo", "Stop"; "Keep adds these changes to your project. Nothing is uploaded." is exactly the right sentence. "Explain in plain words" in the review's More menu is the feature he would use most.
- Settings rows have one-line tooltips in plain words ("Text, tabs and saving.", "Which Ovra this is."), and Settings > Keyboard lists every key in one place.
