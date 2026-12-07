# Nadia, the newcomer: round 12 (2026-12-07)

Build: 27e13895, headless, Playwright Chromium, 1440x900 and 1280x800, one run at 1024x700.
Scope: side icon rail, layout switcher, Quick look, "!" commands, Copy, unread dot and "New" line,
Coordinator setup page, task header and row icons. Fixtures: `small` (seeded). Ten script runs with the
scripted fake agent. Screenshots: `/mnt/project-files/ovra/ux-round-12/newcomer/`.

## Summary

Nadia could open her project, read files (Quick look is the nicest new part), run a command with "!" and
find the setup page. The worst problems are words that disagree with what she just saw. A task that said
"Done." and edited README reads "Stopped" or "No changes". The setup page has two "agents at once"
controls that disagree. The right rail is eight unlabelled icons, two of them identical, and they move
when she opens a task. The window feels calm, but it often makes her guess and hover to learn what
something is or means.

## Findings

### NEW-1 major: A finished task reads "Stopped" or "No changes" after it edited her file

- **Area:** ui/src/kit/status.ts (`word`), ui/src/task (header row 2), ui/src/list/Row.svelte; why the older in-folder task is stopped is in crates/core (agents)
- **Screen / size:** task page and task list, 1280x800 and 1024x700
- **Steps:** 1. In the Coordinator box choose How it runs > In my folder and send "Tidy up the readme". 2. Do the same with "Tidy up the guide". 3. Open the first task.
- **Expected:** the first task says it is done and changed README.md, because its conversation says "Edited README.md +1 -1" and "Done.".
- **Actual:** the first task reads "Stopped" in the header, in the row tooltip ("Tidy up the readme · Stopped · 1 new reply") and in the list text. The box offers "Resume with a message" (`new-2-stopped-after-done.png`). Nadia did not stop it. `status.ts` itself says "Stopped is what the person did". Before the second task started, the same task read "No changes" with a check icon, right above "Edited 1 file ... +1 -1" (out-3 `05-step.png`). Its Changes tab says "No changes to review." and also "Nothing to review." in the footer (out-9 `03-side-1024.png`).
- **Why it matters for Nadia:** she reads words literally. "Stopped" sounds like an error, and "No changes" suggests the agent did nothing. She would re-run the task or ask what went wrong, and she cannot tell where the edit went.
- **Suggested fix:** an in-folder task whose turn ended reads "Done" (or "Changed your files") and never "Stopped" unless the person pressed Stop. Say only once in the Changes tab that its edits are already in her folder.
- **Size:** flow change. Option A: a new word for in-folder tasks that changed files ("Done · changed 1 file"), with Changes linking to the project's Git tab. Option B: keep "No changes" only when nothing was edited, and use the plain "Done" otherwise. Either way, find out why starting a second in-folder task marks the first one Stopped.

### NEW-2 major: The side rail is eight unlabelled icons, two identical, and they move between pages

- **Area:** ui/src/side/Side.svelte (`railButton`, `railBar`), ui/src/side/model.ts (`ITEM`, `railItems`)
- **Screen / size:** any page, 1440x900 and 1280x800
- **Steps:** 1. Open the project: the rail shows four icons. 2. Open a task: it shows "Task" and five icons, then "Project" and three more. 3. Try to tell, without hovering, which icon is what.
- **Expected:** she can tell Files, Terminal and Preview apart at a glance, and the folder icon stays where she found it.
- **Actual:** the rail is 40 px wide with 32x32 icon buttons. The only visible words are the 10 px captions "Task" and "Project" (`new-1-rail-task.png`). The names exist only in the native `title`, which shows after about a second of hovering. "Commands" (task) and "Terminal" (project) use the same `terminal` icon. Parts is a CPU chip, Preview is a monitor, Activity is a pulse line, and Changes is a page with +/-. The Files folder is the first icon on the Coordinator page and the sixth on a task page, and the Parts icon appears only on tasks that have parts, so the rest shift down.
- **Why it matters for Nadia:** she clicked through all four icons on the first page to learn them, then met a different rail on her first task. She cannot tell "Commands" from "Terminal" at all.
- **Suggested fix:** give Commands its own icon (for example a list with a prompt mark). Keep the project group in the same place on every page.
- **Size:** flow change. Option A: a small word under each icon (rail about 56 px, like a phone tab bar). Option B: keep icons only, but show the project group first and fixed on every page, and show the name at once in a styled tooltip on hover or focus instead of the delayed native `title`.

### NEW-3 major: Setup has two "agents at once" controls, and they disagree

- **Area:** ui/src/coordinator/setup/SetupPage.svelte (Computer, More settings), ui/src/settings/AgentLimitField.svelte
- **Screen / size:** Coordinator > ... > Set up the Coordinator, 1440x900
- **Steps:** 1. Open Set up. 2. Choose Computer > Light: it says "2 agents at once". 3. Open More settings: "Agents at once" shows 2. 4. Type 5 there and Tab away.
- **Expected:** one number. Either Computer turns to "Custom: 5" (which the page's own code offers), or the field is not there.
- **Actual:** Computer still reads "Light · 2 agents at once; they wait while the computer is busy", while the field below says 5 (`new-3-agents-at-once-conflict.png`). The field is the app-wide Settings > Agents control placed inside the project page. Its label and help run together on one line: "Agents at once More finish sooner but use more of your Claude limits. Extra tasks wait their turn." The input sits after the full stop.
- **Why it matters for Nadia:** she cannot tell how many agents will run. She also cannot tell which of the two numbers is for this project.
- **Suggested fix:** do not show the global field on the project page.
- **Size:** flow change. Option A: drop `AgentLimitField` from More settings, and let Computer get a "Custom…" choice with its own number. Option B: keep the field, wire it to the project's `custom` value so Computer shows "Custom: 5", and put the help text on its own line under the label.

### NEW-4 minor: The setup page assumes the words of the Coordinator spec

- **Area:** ui/src/coordinator/setup/SetupPage.svelte, docs/glossary.md
- **Screen / size:** Set up, 1440x900 and 1024x700 (`out-4/02-setup.png`, `out-5/06-more-settings-scrolled.png`)
- **Steps:** 1. Open Set up as someone who has never started a split task. 2. Read the page top to bottom.
- **Expected:** each group says in her words what it changes.
- **Actual:** the page has 77 words before More settings and no line saying what the page is for. Some examples:
  - Decides: "Balanced: Starts tasks, answers what your rules settle, keeps work as Settings say. Access does not change." She has no "rules", does not know which "Settings", and "Access does not change" is repeated in all three tooltips.
  - "Balanced" appears twice on one page (Decides and Computer).
  - Pace reads like speed, but it is about plan use and models ("Splits work as the task needs").
  - "Plans and splits" / "Does the parts", "Parts in the cloud", "Leave for me", "Its own model" and "Done means" all use words of the system.
  - "Agents" with "Add agent…" sits right under two "Claude" dropdowns, so it is unclear whether Claude is an agent.
- **Why it matters for Nadia:** she leaves everything on the defaults out of fear. That is fine, but then the page has cost her a minute and taught her nothing.
- **Suggested fix:** use words she already knows. Examples:
  - one line under "Set up": "How the Coordinator splits and runs your tasks in demo-app";
  - Decides "Balanced": "Starts tasks and answers routine questions itself; asks you before keeping work";
  - rename Computer "Balanced" to "Normal";
  - add "(how fast it uses your plan)" to Pace's line;
  - "Done means" becomes "A task is done when…";
  - "Its own model" becomes "Coordinator's model".
- **Size:** small fix.

### NEW-5 minor: "Parts in the cloud" turns on without GitHub and warns only after the click

- **Area:** ui/src/coordinator/setup/SetupPage.svelte (cloud row), core `teams.setCloud`
- **Screen / size:** Set up, 1024x700
- **Steps:** 1. Open Set up in the `small` fixture, which has no `origin` remote. 2. Tick "Parts in the cloud".
- **Expected (docs/specs/cloud-parts.md):** "On only when the project's `origin` is on github.com; otherwise the row says why and stays off." The consequence should be readable before she turns it on.
- **Actual:** the box ticks. Only then does "Parts you send to the cloud take this project's code to GitHub and to Anthropic's cloud." appear (`new-4-cloud-on-no-github.png`). Nothing else changes: no part goes to the cloud until a template uses "Claude in the cloud", and the page does not say that. The control is `role="switch"` but looks like a checkbox.
- **Why it matters for Nadia:** she ticked something that sends her code out and only then learned what it does. She also does not know that it has no effect yet.
- **Suggested fix:** check `origin` and keep the switch off with "Needs a GitHub remote". Show the sentence as the row's help before the click, and after turning it on add "Used by agents set to Claude in the cloud".
- **Size:** small fix.

### NEW-6 minor: The full side forgets which tab it shows, and the layout buttons look like rail icons

- **Area:** ui/src/side/Side.svelte (full header, line ~797), ui/src/shell/LayoutButtons.svelte
- **Screen / size:** Coordinator, 1440x900
- **Steps:** 1. Open Preview from the rail. 2. In the top bar, press the conversation button, then the task list button.
- **Expected:** the side fills the window and still says "Preview".
- **Actual:**
  - After step 1 the header says "Preview". After hiding only the conversation it still says "Preview" and keeps an "Expand" button, even though it already fills the space (`out-1/06-hide-centre.png`).
  - After hiding the list too, it switches to another mode: the header says "Your project" with "Back to the Coordinator", and the tab name is gone (`new-5-full-side-your-project.png`).
  - On a task, the full header shows the task name, again without the tab name (`out-9/03-side-1024.png`).
  - The three layout buttons are 16 px outline icons next to the 16 px outline rail icons. The only difference between on and off is a white fill with a thin ring versus grey.
- **Why it matters for Nadia:** two ways to make the side wide give two different screens. In one of them she has to look at the rail to know whether she is on Files or Preview.
- **Suggested fix:** keep the tab name in the full header ("Your project · Preview"). Hide "Expand" when the side already fills the window.
- **Size:** small fix.

### NEW-7 minor: The unread dot covers the status icon, and the "New" line appears on a task's first open

- **Area:** ui/src/list/Row.svelte / KindIcon.svelte (dot position), ui/src/agents/Transcript.svelte (`newFrom`)
- **Screen / size:** task list and task page, 1280x800
- **Steps:** 1. From the Coordinator, start three in-folder tasks and stay on the Coordinator. 2. Look at the list. 3. Open a task you just started.
- **Expected:** a dot beside the row tells her "something new here". The state stays readable. A task she opens for the first time shows no "New" divider, because all of it is new.
- **Actual:** a blue dot sits on the top-right corner of the state icon. On "Stopped" rows it cuts into the 8 px grey square. On "No changes" rows it merges with the circle (`out-8/04-list-unread.png`). The row shows no state word, only the icon, and the word is in the tooltip. In every task she opened, a "New" line separated her own first message from the first reply, even when she opened the task 0.2 s after starting it and watched the reply arrive (`out-6/04-opened-early.png`).
- **Why it matters for Nadia:** two tiny shapes on top of each other are hard to read, and "Stopped" is not visible at all. The "New" line on her own fresh task looks like something she missed.
- **Suggested fix:** move the dot to the row's right end (where Needs you counts go) or beside the title. Skip the "New" line when nothing in the conversation was seen before, or when the reply arrived while the task was open.
- **Size:** small fix.

### NEW-8 minor: Quick look closes on Space even when she clicked into the text to scroll

- **Area:** ui/src/viewers/QuickLook.svelte
- **Screen / size:** Coordinator, 1280x800
- **Steps:** 1. Ask the Coordinator a question that links `src/main.rs` and `data/huge.txt`. 2. Click the link: the file opens over the chat (`out-8/02-ql-main.png`). 3. Click into the file text and press Space to scroll, as on any web page. 4. Open the large file.
- **Expected:** Space scrolls the text once she has clicked into it. A file too large to show offers a next step.
- **Actual:** Space closes Quick look every time. The huge file says only "Too large to show (6.0 MB)." with "Open beside", which leads to the same message. Quick look is read only, and "Open beside" does not say that it is also the way to edit.
- **Why it matters for Nadia:** she loses the file while trying to read it. "Beside" is not a word she connects with editing.
- **Suggested fix:** Space closes only while the frame (not the text) has focus. A too-large file offers "Open in another app" (Opener). Rename the button to "Open to edit", or put an Edit button next to it that opens beside in edit mode.
- **Size:** small fix.

### NEW-9 polish: The "!" command explains itself three times

- **Area:** ui/src/task/Composer.svelte, the Coordinator box (ui/src/coordinator), the command result card
- **Screen / size:** Coordinator, 1280x800
- **Steps:** 1. Type `!ls` in the Coordinator box and press Ctrl+Enter.
- **Expected:** one short hint. The orange "Command" chip and the Run button already say a lot.
- **Actual:**
  1. The placeholder says "Or ! to run a command".
  2. In command mode a standing line says "Runs in the project's folder; the Coordinator sees the output with your next message. Up for earlier commands."
  3. The result card repeats "Goes to the Coordinator with your next message" (`out-6/03-bang-empty.png`).

  The command runs inline in the conversation, not in the side Terminal, but the card's terminal icon opens it there. This works for her. Typing "!" alone and Enter does nothing, without a word, which is acceptable.
- **Why it matters for Nadia:** three sentences about one thing make the box feel heavy, and "Up for earlier commands" is a key hint she will not use.
- **Suggested fix:** keep the result card's line and "Leave it out". Make the box line "Runs in demo-app", and move "Up for earlier commands" into a tooltip.
- **Size:** small fix.

### NEW-10 polish: "These wait for you" sits outside the conversation column; the Access menu is cut off at 1024x700

- **Area:** ui/src/coordinator/Page.svelte (waits block), the Access picker in SetupPage.svelte
- **Screen / size:** Coordinator 1280x800; Set up 1024x700
- **Steps:** 1. Start a task that becomes Ready for review and stay on the Coordinator. 2. At 1024x700 open Set up > Access for new tasks.
- **Expected:** the block lines up with the messages. The menu fits the window.
- **Actual:** "These wait for you:" starts at x=288, flush with the panel edge, while the messages start at x=372 (`out-2/01-after-start.png`). The Access menu's last line, "Agents here run in a sandbox, kept to their folders", is cut off at the window's bottom (`out-5/04-access-menu.png`).
- **Suggested fix:** give the block the conversation column's max-width and margin. Flip the menu upward or let it scroll when there is no room below.
- **Size:** small fix.

## Earlier findings

- Still open: NEW-6 (2026-12-04). An expanded step row on a split task shows "Message sent to Claude: For the coordinator: its agent_id is s2. Check with list_agents or read_output, then go on with the task." (out-2 `08-bang-ran.png`).
- NEW-7 (2026-12-04) is fixed on the setup page: "Decides" now has a visible label, and "Asks you" became "Checks with you" there.

## What worked well

- Quick look is fast, quiet and clear: the file name and folder in the title, Esc closes it, focus goes back to the link, and "Open beside" lands in Files with the file selected.
- "!" turns the box orange with a "Command" chip and a Run button. The mode is impossible to miss, and "Leave it out" is a kind way to keep output from the agent.
- Right-click on a message gives "Copy message" and "Copy message as Markdown", as she expects.
- The rail's right-click menu is a plain checklist, and the last item cannot be hidden.
- The Access menu explains each level in one line, and "Suggested on this computer" is reassuring.
- Without More settings, the setup page fits on one screen at 1440x900.
