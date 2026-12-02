# Taras, freelancer on a small laptop: people round

Build: `main` 319269d, headless, Chromium 158.0.8127.36, fake agent. Viewports
1280x720, 1100x650, 1024x576 (1280x720 at 125% zoom), 960x700 and 640x720
(Ovra in half of a 1280 screen, beside the browser), light theme.
Scope: first screen, give a task (In my folder, One agent, Coordinator with
parts, the "Harsh", "Long" and "Split" fake scripts), answer requests
(Allow once, Deny and explain), follow progress, review (Show changes, Full,
Keep, Ask for changes, Discard), the side (Changes, Files, Terminal,
Activity), Settings, the palette, a reload and a window resize mid-session.
Fixtures: `small`. Scripts and screenshots: `/tmp/claude-0/ux-small-laptop/`;
the key screenshots are in `/mnt/project-files/ovra/ux-people/small-laptop/`.

The pure overflow sweep (tests/e2e/ux/overflow.ts) is not repeated here.
These findings are about flows that break on a small screen.

## Summary

Taras can do a whole client task at 1280x720 and at 1100x650. In half a
screen (640 to 960 px wide) the review flow breaks: Show changes replaces the
conversation and the Keep / Ask for changes / Discard bar, and only Esc
brings them back. The worst everyday cost is the toasts. They pile up over
the 256 px task list as tall narrow cards: the request toast alone is 300 px
tall, it shows next to the same request's card, and at 1024x576 only 2 of 5
task rows can be seen. Overall the app fits the window but leaves little
room for work: the list never gives up its width, the side gets 320 px for a
diff, and window titles shorten before any button does.

## Findings

### LAP-1 major: in a narrow window Show changes hides Keep, Ask for changes and Discard

- **Area:** ui/src/shell (ListShell, "side takes the centre's place"), ui/src/side, ui/src/review
- **Steps:** 1. Use a 960x700 or 640x720 window (centre under 688 px). 2. Start "One agent" with "Harsh: fetch build artifacts and check" and allow its requests. 3. In the task's dock click Show changes.
- **Expected:** He reads the diff and decides on the same screen: Keep changes, Ask for changes or Discard stay in sight, as they do in Full (`06-full.png`, which has the decision bar at the bottom).
- **Actual:** The side replaces the whole centre, decision bar included (`show-changes-hides-keep-640x720.png`; measured: `centre`, `dock` and `review-decision` are absent after the click, at 960x700 and at 640x720). The side's header has only tabs, expand and ×. Esc or × brings the task back with Keep. Nothing says the decision is one Esc away. At 960x700 the same happens with a 680 px side, which is wide enough for both.
- **Why it matters for Taras:** this is his main loop in half a screen. He reads the diff, can't find Keep, and has to close the diff to decide, so he can't see the changes while deciding.
- **Suggested fix:** when the side has to take the centre's place, open it the way Full is drawn: the decision bar along the bottom and "Back to the task" at the top left. Or let Show changes open Full directly below the 688 px threshold.
- **Size:** small fix

### LAP-2 major: toasts pile up over the task list and hide the rows he needs

- **Area:** ui/src/notify (Notifications.svelte: the stack lies over the list, `width: min(380, list width)`, up to 4)
- **Steps:** 1. At 1024x576 (1280x720 at 125%) start "Harsh: ..." In my folder, then from the Coordinator "Long chat about the invoice page" and "Split the checkout into parts". 2. Look at the list.
- **Expected:** He can still see the list of tasks while being told something finished; notices take one line each, or fold into the Needs you count he already has in the title bar.
- **Actual:** Three toasts, each 256 px wide and 3 to 5 lines tall, cover the list from just under the first row down to Earlier tasks. Only 2 of 5 rows can be seen (measured by hit-testing each row's centre; `toasts-cover-list-1024x576.png`). "Long chat ... is done" covers the "Ready for review" row of another task. At 1100x650 and 640x720, the "N changes to review" toast stays until it is dismissed and covers the bottom 130 px of the list for the whole session.
- **Why it matters for Taras:** at 576 to 650 px of height the list has room for 6 to 8 rows. Losing half of them to notices means he clicks × on toasts before he can pick a task.
- **Suggested fix:** (a) In windows under ~760 px tall, show one toast at a time as a single line (title only, with the action) and count the rest as "+2" on it. (b) Or drop the toast for "is done" and "N to review" when the list row already says Ready for review and the title bar's Needs you counts it, and keep toasts for things that are not on screen.
- **Size:** flow change

### LAP-3 major: the request toast repeats the card that is already on screen, at 300 px tall

- **Area:** ui/src/notify (Notifications.svelte `cardInSight` only runs again on focus or resize)
- **Steps:** 1. At 640x720 or 1024x576 start a task In my folder with "Harsh: fetch build artifacts and check". 2. Open its row. The card "Wants to run a command" is in the dock.
- **Expected:** No toast for a request whose card is in sight (the code says so: "no toast for approvals then").
- **Actual:** The toast "... needs you: Run curl --fail https://artifacts.example.invalid/..." appears next to the card and stays. It holds the whole 400-character command wrapped into 256 px, so it is about 300 px tall and covers most of the list (`approval-toast-beside-card-640x720.png`; also seen at 1100x650 with "Edit README.md", `out-1/04-task-approval.png`). It goes away only when the focus moves (it went once Deny and explain was clicked).
- **Why it matters for Taras:** the screen says the same thing twice, and the copy that is too tall to read hides his list.
- **Suggested fix:** run the in-sight check again when an approval card mounts or comes into view (an IntersectionObserver on `[data-testid=approval-box]`, or bump `looked` from ApprovalBox's mount). Also cut the toast's command to one line ("Run curl …").
- **Size:** small fix

### LAP-4 major: snapping the window to half a screen leaves only the side; the conversation and the Coordinator box are gone

- **Area:** ui/src/shell (ListShell), ui/src/side (open state saved across reloads)
- **Steps:** 1. At 1280x720 open a task and Show changes (the side opens at Side width). 2. Reload, or come back later; the app opens on the Coordinator with the side still open. 3. Make the window 960x700, as when snapping Ovra to one half beside the browser.
- **Expected:** The Coordinator's box or the task's conversation stays, and the side gives way or folds into its button.
- **Actual:** The side, now on Your project's Git changes, fills the centre. The Coordinator box, its "These wait for you" list and the conversation are not on screen, and only × gets them back (`resized-to-960-side-replaces-coordinator.png`). At 1280 after reload, the side kept the 616 px he had dragged, so the Coordinator got 360 px and its title showed as "C" (`out-7/07-reload.png`).
- **Why it matters for Taras:** he resizes Ovra many times a day. Each time the window gets narrow he lands on a git panel he did not open and has to find the way back to where he types.
- **Suggested fix:** (a) When the window shrinks below the threshold, close the side (it can still be reopened), or turn it into Full with "Back to the task". (b) Or don't restore an open side on reload unless it belongs to the task being restored (see LAP-11).
- **Size:** flow change

### LAP-5 major: the task list never folds, so half a screen gives the conversation 360 px

- **Area:** ui/src/shell (ListShell, split.ts: `LIST_MIN = 200`, list 256 px below 1180)
- **Steps:** 1. Use a 640x720 window. 2. Open any task.
- **Expected:** While he reads or answers he can fold the list (or it folds itself in narrow windows) and the conversation uses the width.
- **Actual:** The list keeps 256 px (40% of the window). The conversation gets 360 px: the task title shows as "Harsh: f…", tables break one word per line (`out-9/01-ready.png`), and the decision bar stacks Discard, Ask for changes and Keep on three rows (190 px). Dragging the handle gets the list down to 200 px, no further. There is no button or key to hide the list.
- **Why it matters for Taras:** "panels that push the text away" is exactly his complaint. In half a screen the list he looks at once per task takes the room of the text he reads all the time.
- **Suggested fix:** (a) Below ~900 px wide, show the list as a narrow rail (status glyphs only, names in tooltips), opened as an overlay by a button at the top left or a key. (b) Or add a hide-list toggle (remembered) next to the project chip, and default it to hidden below 760 px.
- **Size:** flow change

### LAP-6 major: diffs in the side show a quarter of each line, and at 125% zoom only two lines; still open (concept-c #4)

- **Area:** ui/src/side, ui/src/git (diff), ui/src/review
- **Steps:** 1. At 1024x576 add a file with ordinary 120-character TypeScript lines to the project. 2. Coordinator > Files > Changes, click the file.
- **Expected:** He can read the changed lines without side-scrolling every line, and can see more than a few lines at once.
- **Actual:** The side is 320 px wide and the diff's content 1235 px: 74% of each line is hidden, even in Full (742 of 1235 px). In the side the file list, the "Changes since the last commit" header (cut by Open file) and "This file is new..." stack above the diff, so it shows 2 lines (`diff-two-lines-1024x576.png`). A task's Show changes at 1100x650 gets the same 320 px (`side-1100x650.png`), and at 1280x720 it gets 424 px.
- **Why it matters for Taras:** the persona's question "can I read the conversation and the diff at the same time" gets a no at every size he uses: either the diff is cut or the conversation is gone (LAP-1).
- **Suggested fix:** (a) Wrap long diff lines by default when the side is under ~600 px (a wrap toggle in the diff header), and collapse the file list into a one-line picker once a file is open in a short window. (b) Or open Changes at a wider default (half of centre plus side), as concept-c suggested.
- **Size:** flow change

### LAP-7 minor: in a narrow window, Deny and explain gives the reason a 130 px field

- **Area:** ui/src/approvals (security-sensitive: an independent reviewer is needed)
- **Steps:** 1. At 640x720 open a task waiting on "Wants to run a command". 2. Click Deny and explain….
- **Expected:** A field wide enough to write why, on its own line, with Cancel and Deny below.
- **Actual:** The reason field sits in one row with Cancel and Deny and is about 130 px wide ("Why not? The a" is the visible placeholder, `out-5/06-deny-explain.png`). In the same card, "The agent says: Fetch the build artifacts fo…" and "Always allow is not offered for commands …" are cut with an ellipsis, so the reason why Always allow is missing cannot be read.
- **Why it matters for Taras:** he denies and explains often (telling the agent to use the client's staging URL), and he types blind in a field that shows 14 characters.
- **Suggested fix:** under ~480 px of card width, put the reason field on a full-width line above the buttons, and let both explanation lines wrap instead of cutting them.
- **Size:** small fix

### LAP-8 minor: the decision bar moves Keep from place to place as the width changes

- **Area:** ui/src/review (decision bar in the centre dock)
- **Steps:** 1. At 1280x720 open a Ready task: Discard on the left, Ask for changes and Keep changes on the right. 2. At 1100x650 open the side (Show changes). 3. At 640x720 close the side.
- **Expected:** Keep changes stays in the same corner (bottom right), and the less used buttons give way first.
- **Actual:** At 1100 with the side open, Keep changes drops to a second row on the left under Discard, while Ask for changes stays on the first row, right (`side-1100x650.png`). At 640 the three buttons stack on three rows with Keep at the bottom left (`out-9/06-needs.png`).
- **Why it matters for Taras:** he decides by position. Moving Keep next to Discard in a narrow layout makes a wrong click more likely.
- **Suggested fix:** keep Keep changes as the last item on the first row. When there is no room, fold Ask for changes into More (…) or shorten it to "Ask…", and let the "Keep adds these changes..." line wrap instead.
- **Size:** small fix

### LAP-9 minor: titles shorten before any button does

- **Area:** ui/src/centre (task header), ui/src/coordinator (Coordinator header)
- **Steps:** 1. At 640x720 open the Coordinator, then a task. 2. At 1280x720 open the side at 616 px and go to the Coordinator.
- **Expected:** He can always see which task he is in. Buttons fold to icons with tooltips first, as the top bar already does under 960 px.
- **Actual:** "Coordinator" shows as "C" at 640x720 (`out-5/08-split-list.png`) and as "Coord…" at 1024x576 with the side open (`diff-two-lines-1024x576.png`). The task title shows as "Harsh: f…" while "Stop", "Activity", "Changes 1", "New tasks: Edit files" and "Files" keep their full labels.
- **Why it matters for Taras:** with several client tasks open, the title is how he knows where his reply goes.
- **Suggested fix:** give the header title a minimum width (about 12 characters) and make the header's buttons fold to icons with tooltips when it would drop below that.
- **Size:** small fix

### LAP-10 minor: the side's close button still wraps to its own line at 1100 px

- **Area:** ui/src/side (Side.svelte header row)
- **Steps:** 1. At 1100x650 open a task part that is Ready. 2. Show changes.
- **Expected:** Tabs, expand and × on one line (87b9d50 fixed this for the Activity tab).
- **Actual:** With "Changes 1" (tab label plus count) selected, × drops to a second line under the tabs and costs about 36 px of a 594 px side (`side-1100x650.png`).
- **Why it matters for Taras:** each row of chrome is a row of diff he loses at 650 px tall.
- **Suggested fix:** let the unselected tabs stay icon-only and drop the count into a dot or tooltip when the row is short of room. The overflow walk could open each tab as the selected one.
- **Size:** small fix

### LAP-11 minor: coming back after a reload loses the task he was in

- **Area:** ui/src/shell (open task not restored)
- **Steps:** 1. Open a Ready task and Show changes. 2. Reload the page (or restart the app after a break).
- **Expected:** He is back on the task he was reviewing, as the project already comes back.
- **Actual:** The app opens on the Coordinator. The side stays open with its width, now on Your project's Git changes (`out-7/07-reload.png`). He has to find the task in the list again (and on a short window the toasts may cover it, LAP-2).
- **Why it matters for Taras:** he works in short bursts between client calls. Getting back to the exact review cheaply matters more on a small screen, where looking for it costs more.
- **Suggested fix:** remember the open task (and its side tab) per project, as `ovra.project` is remembered, and fall back to the Coordinator only when the task is gone.
- **Size:** small fix

### LAP-12 polish: summary cards and tables in a narrow centre break into one word per line

- **Area:** ui/src/coordinator (summary cards), ui/src/centre (markdown tables)
- **Steps:** 1. At 640x720 start "Long chat..." and "Split the checkout into parts" from the Coordinator. 2. Look at the Coordinator page, then at the "Harsh" task's table.
- **Expected:** At narrow widths the status word sits above the summary, and the text uses the card's width.
- **Actual:** The cards keep two columns. The summary gets about 110 px and reads "Wrote / NOTES.md. / Wrote / NOTES.md." one word per line (`out-5/08-split-list.png`). The task's table wraps "x86_64-unknown-linux-gnu" into four lines instead of scrolling as a whole (`out-9/01-ready.png`).
- **Why it matters for Taras:** half a screen of word-per-line text hides the one line he needs.
- **Suggested fix:** use a container query on the card: under ~420 px, stack the state above the summary. Give tables `white-space: nowrap` cells inside their own scroll box.
- **Size:** small fix

## What worked well

- Nothing scrolls the whole page sideways at any size tried. The only side
  scrolling is inside code blocks, tables and diffs (measured `scrollWidth`
  of the document equals the viewport everywhere).
- Full has what a small screen needs: "Back to the task", the file list and
  the decision bar along the bottom (`out-3-960x700/08-after.png`).
- The top bar folds search and Settings to icons below 960 px, and the
  project name stays readable.
- Settings fits at 640x720 and 1024x576, and the dialog scrolls inside
  itself (`out-9/08-settings-agents.png`).
- The How it runs menu, the palette and the Needs you popover stay inside
  the window at every size tried.
- The list handle can be dragged to 200 px, and the width is remembered.
- Esc closes the side and brings back the task with Keep in one press.
