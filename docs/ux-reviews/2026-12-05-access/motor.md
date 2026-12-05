# Andrii (motor: keyboard only, switch scanning, voice control): access round 2026-12-05

Build: e988bd8, headless, Chromium 158.0.8127.88, 1440x900.
Scope: the Coordinator flow (give a task, answer questions and settings cards
on the Coordinator page and in the task, approvals, review, Keep, Discard,
Undo, coming back after a reload). Fixtures: `small`.
Method: 9 scripted runs. Every press was counted and the focused element
logged after each one. Every visible control on six screens was measured:
its bounding box, the WCAG 2.5.8 spacing test (a 24 px circle at the centre of
an undersized target must not touch another target) and its accessible name
from Chromium's accessibility tree, compared with its visible text (2.5.3).
Approvals were run with the project set to "Ask first" through `policy.set`,
the way Andrii would set it in Settings.

## Summary

Andrii can do the whole job from the keyboard. Nothing needs a drag, a double
click or a hover only. Every control except the two splitters is at least
24 px. Drafts survive a stray Escape and a reload. Approvals have a 500 ms
arm delay that stopped every bounced Enter in this round. The costly problems
are the places where one bounced or stray key does something he cannot take
back. Enter, Enter, Enter on a task's "More" discards every part's work for
good. One Enter in an empty, auto-focused field on the Coordinator page sends
an answer he never chose to a different question. The second cost is presses:
the job takes 57 presses at best. Most of them are Tabs around the whole
window after focus drops to `<body>` or lands past the button he needs. For a
switch user that is minutes of scanning. Voice control works for buttons with
text. About a dozen icon-only controls on the task screen can only be named
by hovering for a tooltip, and several tooltips use other words than the name
voice control listens for.

### Press count for the whole job (measured, best path once the layout is known)

| Step                                                              | Presses                | Where they go                                                                                                                |
| ----------------------------------------------------------------- | ---------------------- | ---------------------------------------------------------------------------------------------------------------------------- |
| Open the project from the start screen                            | 1                      | Enter (focus is already on the project row)                                                                                  |
| Dictate the task, start it                                        | 1 + dictation          | Ctrl+Enter                                                                                                                   |
| Settings card "allow appleid.apple.com" on the Coordinator page   | 8 (28 walking forward) | 4 Shift+Tab to the row, Enter, focus lands in the field _after_ Apply, 2 Shift+Tab back, Enter; focus then drops to `<body>` |
| The phone-app question on the Coordinator page                    | 8                      | Tab, Enter, digit, 4 Tabs to Send, Enter; focus drops to `<body>`                                                            |
| Same two answers in the task's dock instead                       | 45                     | Alt+J goes to the list row, 16 Tabs to Apply, then 26 Tabs around the whole window to reach "Website only"                   |
| Review a 2-part task and keep it                                  | 10                     | Alt+J, Enter (Show changes, focus jumps into the side), 6 Tabs to the second part's chip, Enter, Ctrl+Shift+K                |
| **Total, Coordinator-page route**                                 | **~29**                | ideal would be ~8: one Next press and one answer press per item                                                              |
| Same job walking forward with Tab only, as a scanning switch does | 119                    | run 3                                                                                                                        |

### Target sizes (measured, all visible controls)

| Screen                          | Targets | Under 24 px               | Fail 2.5.8         | 24 to 31 px (min side)     | 32 to 43 px | 44 px or more |
| ------------------------------- | ------- | ------------------------- | ------------------ | -------------------------- | ----------- | ------------- |
| Start screen                    | 6       | 0                         | 0                  | 2                          | 3           | 1             |
| Coordinator page with questions | 24      | 1 (list splitter, spaced) | 0                  | 22 under 44 px (not split) |             | 2             |
| Approval in a task              | 26      | 1                         | 1 (list splitter)  | 8                          | 15          | 2             |
| Task with questions             | 34      | 1                         | 1                  | 18                         | 12          | 3             |
| Review with the side open       | 60      | 2                         | 2 (both splitters) | 32                         | 20          | 6             |

Label in name (2.5.3): no control with visible text has a name that leaves
that text out. The only mismatches are tooltips versus names on icon-only
controls (MOT-5) and visible text inside a larger button (MOT-3).

## Findings

### MOT-1 blocker: Enter, Enter, Enter on the task's "More" discards every part's work for good

- **Area:** ui/src/review (DecisionBar.svelte: the `moved` menu at line ~196, `discard()` at lines 253 to 263, the confirm at lines 430 to 435)
- **WCAG:** 2.5.2 Pointer Cancellation (in spirit, for keys), 3.3.4 Error Prevention
- **Size:** small fix
- **Steps:** 1. Start "Fix the typo in README" from the Coordinator. The fake splits it into three parts in separate copies. 2. Open the task when it is Ready for review. 3. Focus the dock's "More" (the icon-only "···") and press Enter. 4. Press Enter. 5. Press Enter once more, as a tremor bounce does.
- **Expected:** Opening a menu does not put focus on its most destructive item. A "cannot be undone" confirm needs a deliberate second action: an arm delay, as approvals have, and focus on Cancel. A key bounce does nothing.
- **Actual:** The menu opens with focus on its first item, "Discard" (the menu holds "Discard | Upload and open a pull request… | Explain in plain words"). Enter opens the confirm and moves focus straight to "Discard for good", with no arm delay. The third Enter sends `review.reject` for r3, r4 and r5 within 150 ms. The task header says "Discarded", the conversation says "You discarded docs, tests and lint", and there is no Undo (screenshot `mot1-discard-after-three-enters.png`). Three presses on the same key, with no movement in between, lose three agents' work.
- **Why it matters for Andrii:** a tremor makes double and triple presses normal. Every other risky answer in Ovra (Allow once, settings Apply) waits 500 ms (`ARM_MS`). This one, the only one that cannot be undone, does not.
- **Suggested fix:** in `discard()`, focus Cancel instead of `forGoodButton`. Give "Discard for good" the same `ARM_MS` arm as `ApprovalBox` (`aria-disabled` until armed). Order the menu so Discard is last and the menu opens on a harmless item. Better still, keep a discarded copy for a while so Undo works for every Discard.

### MOT-2 major: a stray Enter in an auto-focused, empty field sends an answer to a different question

- **Area:** ui/src/coordinator (Questions.svelte: `keydown` at line 103, `focusWhenAlone` at lines 131 and 199)
- **WCAG:** 3.3.4 Error Prevention, 3.2.2 On Input
- **Size:** small fix
- **Steps:** 1. Start "Plan and add Sign in with Apple". The Coordinator page lists two questions: "Network: allow appleid.apple.com" and "Should Apple sign-in show in the phone app too, or only on the website?". The second one shows "Website and phone app" as its answer. 2. Open the Network row (Enter or click). Focus goes into its empty "Answer in your words" field. 3. Press Enter (a stray press, or Dragon's "new line").
- **Expected:** Enter in an empty field does nothing, or at most sends this row's own answer. A question he never touched is not answered.
- **Actual:** `board.answer {question:"b4", text:"Website and phone app"}` is sent. The phone-app question disappears from the page with an answer he never chose. The Network question he was working on stays unanswered. Focus drops to `<body>` (screenshot `mot2-stray-enter-answered-other-question.png`). Nothing on screen says what was sent. The same happens with Ctrl+Enter anywhere in the block.
- **Why it matters for Andrii:** stray Enters are his most common error, and voice dictation types newlines. Here one press answers the Coordinator for him on a decision about scope. He would not notice, because the row just vanishes.
- **Suggested fix:** Enter in a field sends only when that field has text. Send only rows the person opened, picked or typed in; the "Send N answers" button can still send the suggestions. After sending, move focus to the next open row, or to the box when none is left. Related, still open: SEC-9 (the pre-picked answer).

### MOT-3 major: opening a settings row puts focus past its own Apply, and the row shows a second "Apply" that is not a button

- **Area:** ui/src/coordinator (Questions.svelte lines 146 to 200), ui/src/requests/SettingsRequest.svelte
- **WCAG:** 2.4.3 Focus Order, 2.5.3 Label in Name (the visible "Apply" in the row)
- **Size:** small fix
- **Steps:** 1. On the Coordinator page with the Sign in with Apple questions, move to the "Network: allow appleid.apple.com … Apply" row and press Enter. 2. Press Tab to reach Apply.
- **Expected:** Opening a settings row focuses its Apply button (armed after 500 ms), the one thing to do there. Only one "Apply" is visible.
- **Actual:** Focus lands in "Answer in your words", below Apply and Not now. Tab goes on to the next row, Send and the box, then around the top bar and the list: 22 Tabs before the real Apply (run 3, presses #8 to #29). Shift+Tab twice works, but nothing suggests it. With the row open, two "Apply" labels show: the blue one in the row header is text inside the row's toggle button (name "Network: allow appleid.apple.com Apply"), and the grey one below is the real button (screenshot `mot2-focus-past-apply.png`). Saying "click Apply" is ambiguous. The blue text, which looks more like a button, only folds the row.
- **Why it matters for Andrii:** for a scanning switch, 22 steps take about a minute at a normal scan rate. With voice, the label that looks right does the wrong thing.
- **Suggested fix:** do not run `focusWhenAlone` for a settings row; focus the SettingsRequest's Apply instead. In the row header, show the state ("Waits") instead of the verb "Apply", or render the header's Apply as the real button.

### MOT-4 major: answering and reviewing costs 29 presses at best and 119 by Tab, because focus lands where the next action is not

- **Area:** ui/src/needs (Next, `walk.svelte.ts`), ui/src/task (dock cards), ui/src/review (Show changes)
- **WCAG:** 2.4.3 Focus Order, 2.1.1 Keyboard (efficiency)
- **Size:** flow change
- **Steps:** walk the job in the table above, by keyboard only.
- **Expected:** Next (Alt+J / Mod+J) lands on the first answer of the next thing that waits. After an answer, focus goes to the next waiting item. About 8 presses for the whole job.
- **Actual:** (1) On a task page with two cards waiting, Alt+J focuses the task's row in the list, not the card (run 6, press #3). (2) After Apply on the dock's settings card, focus goes to the result line. The second card's "Website only" is 26 Tabs away, around the top bar, list and transcript (run 6, presses #21 to #46). (3) "Show changes · 2" moves focus into the side, onto the icon-only "Changes 2" tab. The next part's chip is 6 Tabs on, and the dock's Keep is 35 Tabs back (run 3). (4) The transcript puts 6 to 9 stops before the dock (`summary` lines and invisible "Reply" buttons, MOT-6).
- **Why it matters for Andrii:** every press costs him effort and accuracy, and with scanning each extra stop is a scan cycle. Today the presses go on getting around, not on deciding.
- **Suggested fix:** make Next a walk over the answers themselves: focus the first button of the next card, approval or decision bar, and move to the next one after each answer. Alternatively, after any answer in the dock, focus the next waiting card's first button, else Keep. Still open, related: KEY-2, KEY-5, SR-1.

### MOT-5 minor: about a dozen icon-only controls on the task screen can be named only through hover tooltips, and some tooltips use other words than the name

- **Area:** ui/src/side (Side.svelte tabs and buttons), ui/src/task (header), ui/src/agents (composer), ui/src/shell
- **WCAG:** 2.5.3 Label in Name (tooltip as the only visible label), 1.4.13
- **Size:** small fix
- **Steps:** open a task in review with the side open. Look for words to say to Voice Control or Dragon.
- **Expected:** each control has a visible word, or at least its tooltip starts with its accessible name so "click <tooltip word>" works.
- **Actual:** icon-only, with only a tooltip: the side's six tabs, all 28 px high (Parts 37x28, Changes 46x28 with only "3" visible, Files, Terminal, Preview, Activity 28x28); "Expand the side" and "Hide the side" (28x28); the task's and the dock's "More" ("···", 34x34 and 38x38, two at once, so "click More" is ambiguous); "Model and effort", "Add context" and "Send" in the composer; the side toggle. Tooltip and name differ on: "Expand the side" (tooltip "Over the whole window (Ctrl+Shift+Enter)"), "Model and effort: Default model" (tooltip "Default model: change"), "Changes 3, side panel" (tooltip "Side panel: changes, files, terminal and more"), "Add context" (tooltip "Add a file, selection, problem or terminal output (@)"). Screenshot `mot5-icon-only-side.png`.
- **Why it matters for Andrii:** voice control needs a word he can see. Hovering to find it means steering a trackball over a 28 px icon. When he says the tooltip's words, nothing happens.
- **Suggested fix:** make every `title` start with the exact accessible name (for example "Expand the side: over the whole window"). Give the two "More" buttons distinct names ("Task actions", "Review actions"). Consider visible words on the side's tabs when the side is wider than about 360 px.

### MOT-6 minor: "Reply" buttons in the transcript are invisible until hovered, yet each one is a Tab stop

- **Area:** ui/src/agents (Transcript.svelte lines 759 to 781)
- **WCAG:** 2.4.7 Focus Visible (shown only on focus), 2.5.3 (no visible label to speak)
- **Size:** small fix
- **Steps:** open the Sign in with Apple task. Leave the pointer elsewhere. Tab through the conversation.
- **Expected:** a control that can be focused can be seen, or it is not in the Tab order.
- **Actual:** three "Reply" buttons (85x28) have `opacity: 0` until the message is hovered or the button has `:focus-visible`. Tab stops on each, so they cost three presses in every pass through the transcript (run 3, presses #65, #70 and #71). With voice he cannot say "Reply" because nothing shows it. The "back" button on his own messages works the same way.
- **Why it matters for Andrii:** hover-only is on his list of blockers. Hidden controls with Tab stops slow every scan.
- **Suggested fix:** show Reply quietly at rest (low contrast, not 0), or take it out of the Tab order and offer "Reply to this" from a key on the focused message.

### MOT-7 minor: decision buttons meet 24 px but are mostly 28 px high with 8 to 10 px gaps

- **Area:** ui/src/kit (button sizes, `--ctl`), ui/src/task (Footer cards), ui/src/approvals, ui/src/coordinator
- **WCAG:** 2.5.5 Target Size (Enhanced, AAA): passes 2.5.8, fails 44 px
- **Size:** small fix
- **Steps:** measure the controls he must hit to decide (run 6).
- **Expected:** the buttons that decide something are at least 44 px high, or there is a "larger targets" setting.
- **Actual:** in the task dock, Apply 63x28, Not now 78x28, Answer 97x28, "Website and phone app" 174x28, "Website only" 106x28, Other 85x28. On the Coordinator page, the Decides radios are 83 to 92 x 28. Approval Deny and Allow once are 32 px high with about 9 px between them. Keep and Show changes are 38 px. On the review screen only 6 of 60 targets reach 44 px.
- **Why it matters for Andrii:** with a trackball and a tremor, a 28 px button next to its opposite ("Apply" beside "Not now", "Deny" beside "Allow once") is a likely miss. The arm delay protects against surprise, not against hitting the neighbour.
- **Suggested fix:** give answer and decision buttons (cards, approvals, the decision bar) a 44 px minimum height and 12 px or more between opposite answers. Alternatively, a Settings > Appearance "Larger targets" switch that raises `--ctl`.

### MOT-8 minor: the list and side splitters are 8 px wide and have no pointer way to set a width without dragging

- **Area:** ui/src/shell (ListShell.svelte `list-handle`, `side-handle`)
- **WCAG:** 2.5.7 Dragging Movements, 2.5.8 Target Size (Minimum)
- **Size:** small fix
- **Steps:** try to resize the task list with the trackball. Then focus the handle and use the arrows.
- **Expected:** a hit area of 24 px or more, and a way to set the width with single clicks (a menu, or click steps).
- **Actual:** both handles are 8x844 and fail the 2.5.8 spacing test. The keyboard works (two ArrowRight presses moved the list from 296 to 328 px) and double click resets it. With a pointer the only way to change the width is a drag on an 8 px strip. A double click is itself on his avoid list.
- **Why it matters for Andrii:** on trackball days dragging an 8 px strip with a tremor rarely lands. He wants the list narrower so the conversation is bigger.
- **Suggested fix:** widen the invisible hit area to 16 to 24 px. Add "Narrower list" and "Wider list" (and the side) to the palette, or offer three fixed widths in View.

### MOT-9 polish: "ready for review" toasts with a Review button vanish after 6 s and do not pause on focus

- **Area:** ui/src/notify (notifier.svelte.ts, `INFO_MS`)
- **WCAG:** 2.2.1 Timing Adjustable
- **Size:** small fix
- **Steps:** let a task finish while working elsewhere, then try to reach the toast's "Review" by scanning.
- **Expected:** a toast with an action stays while it has focus or hover, or stays until dismissed.
- **Actual:** info toasts close after 6000 ms with no pause, and they sit at the end of the Tab order (KEY-7). The same review is also in Needs you, so nothing is lost; the shortcut just cannot be reached by switch.
- **Suggested fix:** pause the timer on `focusin` and `pointerenter`, or keep toasts that have an action until they are dismissed.

### Still open (one line each)

- still open: KEY-4. Focus drops to `<body>` after Apply on the Coordinator page, after "Send 1 answer", and after "Show changes" on a second part (runs 3 and 4). For a switch user each drop restarts the scan at the top bar.
- still open: SR-6. Arrows do nothing in the "How it runs" menu (8 ArrowDowns left focus on "Coordinator"); Tab moves through it instead.
- still open: KEY-13. Undo after Keep is only inside the icon-only "···" menu, with no key.

## What worked well

- Focus is on the project row on the start screen and in the Coordinator box after opening a project: one Enter, then he can dictate (KEY-1 and A11Y-11 are fixed).
- A dictated task survives a stray Escape, the Alt+N box keeps its text after Escape, and the Coordinator box keeps a draft across a reload.
- Approvals: Ctrl+Enter in "Message the agent" while a request waits queues the message ("Send after this step") and does not allow the command. Three bounced Enters on Allow once allowed one command only: focus moved to the result line, then to the next request's group, never to a button. Tab order is Deny and explain, Deny, Allow once, then Always allow (KEY-6 is fixed).
- Settings cards now have the 500 ms arm (SEC-7 is fixed).
- No control on the main path is drag-only, double-click-only or hover-only, except the Reply buttons (MOT-6). Both splitters work with the arrow keys.
- Ctrl+Shift+K keeps a split task once every part was shown, and focus goes to the message box afterwards rather than to `<body>`.
- Every button with text has an accessible name that contains that text, so "click Keep all 2", "click Show changes", "click Allow once" and "click Send 1 answer" all work by voice.
