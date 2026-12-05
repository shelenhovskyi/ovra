# Nadia (newcomer) on the phone app: Paper round

Build: b1f1e1c, headless (shared daemon, scripted fake agent, bubblewrap on
PATH so requests reach the phone), Chromium (Playwright), phone 390x844 and
360x740 (`isMobile`, `hasTouch`, DPR 2), computer 1280x800; light and dark.
Scope: phone app (`ui/src/mobile`: unpaired, pairing, Tasks, a task with a
request, a lead task with steps, parts, a question and Ready for review,
Deny and explain, Computer); on the computer the first screen, the
Coordinator page and a task page. Fixtures: `small` (seeded), plus a
temporary folder with a README for a direct agent started at Ask first.
Pairing used the fake phone listener of `tests/e2e/specs/phone-app.spec.ts`.

## Summary

Nadia can pair, find what waits, read a request and answer it on the phone
in both themes; every phone screen names itself (Pair with Ovra, Tasks,
Computer, the task title) and the white Paper sheets make the light theme
calm and readable. The costs are in the small print of the style: the task's
own state line mis-renders the command (`ls` reads "Is") and cuts the
project name twice, four phone buttons are 36 px tall although the phone
stylesheet promises 44, and in dark mode cards and button edges sit at
1.05:1 to 1.28:1 against what is behind them, which disappears outdoors
together with the secondary text. On the computer the only new style damage
she met is a toast that clips away what the task needs.

## Findings

### PHP-1 major: The task's state line shows `ls -la` as "Run Is -la" and the project name twice, both cut off

- **Area:** ui/src/mobile (`Task.svelte:89-93`)
- **Screen / scheme / size:** task with a request; both schemes; 390x844 and 360x740.
- **Steps:** 1. Start a direct agent at Ask first in a second project (the
  phone then sees two projects). 2. On the phone, tap the task under Needs
  you. 3. Read the line under the title.
- **Expected:** "Wants approval · Run `ls -la`" with the command in mono (as the
  Tasks row and the card do), the project name once, and the line fits or wraps.
- **Actual:** 390 px: "Wants approval · Run Is -la · n… · nadia-u…"; 360 px:
  "Wants approval · Run Is -la… · nadia-y…". The first span is 326 px of
  content in 240 px (390) and 328 in 217 (360); the second 120 in 88. The note
  from `tasks.ts` already ends in the project name (`withProject`,
  `tasks.ts:230`) and `Task.svelte:92` adds it again. The command is plain
  sans here, so the "l" of `ls` is the same glyph as a capital I, which
  is exactly what the Home row's `<code>` exists to prevent. The lead task shows
  the same doubled name: "Asks you · 1 question · dem… · demo-…".
  Screenshot: `php1-approval-state-line-light-390.png`.
- **Why it matters for Nadia:** she reads every line literally; "Is -la"
  is not a command she knows, and two half names make her think two projects
  are involved. It is the first line under the title on the screen where she
  decides Allow or Deny.
- **Suggested fix:** drop the second span (line 92), or drop the project from
  `task.note` here; render the note with the same `note` snippet as
  `Home.svelte` (code in mono); let the line wrap to two lines instead of
  ellipsis.
- **WCAG:** 1.4.10 Reflow does not apply (no 2D scroll); 1.3.1 not affected. None formally.
- **Size:** small fix.

### PHP-2 minor: Stop, Close, Change and "Deny and explain…" are 36 px tall on a screen that promises 44

- **Area:** ui/src/mobile (`mobile.css:25-29`, `.btn.sm`)
- **Screen / scheme / size:** task header, approval card, answered question; both; 390 and 360.
- **Steps:** 1. Open a task that works (Stop) or a lead (Close). 2. On a
  request, look at "Deny and explain…". 3. After answering a question, look
  at Change.
- **Expected:** every target at least 44 px tall, as the header comment of
  `mobile.css` says ("every target is at least 44 px tall").
- **Actual:** measured boxes: Stop 91x36, Close 75x36, Deny and explain…
  171x36, Change 90x36. Everything else on the phone measured 44 px or more
  (Back and Computer 44x44, Allow/Deny 157x44 at 390, rows 56 to 60 px; radio
  and switch rows 48 px).
- **Why it matters for Nadia:** Stop is the button she reaches for in a hurry
  in the top corner with her thumb; "Deny and explain…" sits 8 px under Deny
  and Allow, so a near miss answers the request the wrong way.
- **Suggested fix:** in `mobile.css`, keep the 36 px look but give `.sm` a
  44 px hit area (`min-height: 44px` or an `::before` with `inset: -4px 0`),
  or make `.sm` 44 px on the phone.
- **WCAG:** 2.5.5 Target Size (AAA, 44 px); 2.5.8 (AA, 24 px) passes.
- **Size:** small fix.

### PHP-3 minor: Dark mode outdoors: cards vanish into the desk and grey text drops below 4.5:1

- **Area:** ui/src/shell/theme.css (dark `--s1`, `--island-ring` line 62,
  `--text-2` line 28, `--text-3` line 29); or a phone-only override in `ui/src/mobile/mobile.css`
- **Screen / scheme / size:** Tasks, task plan card, Parts, reply box, Computer; dark; 360 and 390.
- **Steps:** 1. Set the phone to dark. 2. Open Tasks and a lead task.
  3. Hold the phone in daylight (simulated: 5% and 20% reflected light added
  to both colours, and a 12% white veil in the screenshot).
- **Expected:** the sheets that group rows (the plan, the question, Parts,
  the reply box) stay visible as sheets; secondary lines (the row's
  "Wants approval · Run…", "Always allow is on your computer.", group titles)
  stay readable.
- **Actual:** dark `--s1` on `--s0` is 1.05:1 and the ring
  (`rgba(255,245,230,.07)`) 1.19:1; with 5% reflection 1.03 and 1.10, with
  20% 1.01 and 1.04, so a card is no longer distinguishable from the desk. `--text-2` on `--s1` is 7.11:1
  indoors but 4.34:1 at 5% reflection and 2.42:1 at 20%; `--text-3` (step
  icons, placeholders) 3.80, 2.53, 1.65. The light theme keeps 5.60:1 and
  3.61:1 for `--text-2` in the same light. The approval card is fine (its warn
  edge is 9.39:1). Screenshots: `php3-approval-dark-390.png`,
  `php3-home-dark-glare-360.png`.
- **Why it matters for Nadia:** the phone is for answering away from the
  desk; outside, the dark Tasks list becomes one dark field with bold titles
  floating in it, and the line that says what a task wants is the first thing
  to fade.
- **Suggested fix:** on the phone (dark only) lift the sheets: `--s1` to
  about `#232220` or the ring to 0.20 alpha (1.82:1), and raise `--text-2` to
  the increased-contrast value already in `theme.css` (`#d2cdc5`, line 241).
  Alternative: follow `prefers-contrast: more` only, and document that the
  phone does not, which leaves the default outdoors case as is.
- **WCAG:** 1.4.3 (met indoors, 7.11:1); 1.4.11 does not strictly apply to
  card edges. This is a field-use finding, not a failing.
- **Size:** small fix (tokens).

### PHP-4 minor: On white, secondary buttons barely have an edge and quiet buttons have none

- **Area:** ui/src/kit/buttons.css (line 37 `background: var(--s3)`, border
  `--separator`); ui/src/mobile (`Task.svelte:82`, `ApprovalCard.svelte`)
- **Screen / scheme / size:** approval card, question card, task header; light mostly; 390 and 360.
- **Steps:** 1. Open a task with a request. 2. Compare Deny with the card
  around it. 3. Look for what is tappable under the two buttons and in the
  lead's header.
- **Expected:** a newcomer sees at a glance what is a button, as the kit
  comment says ("plain text is never a button").
- **Actual:** Deny, "Website only", Back, Computer and Stop: fill 1.15:1
  against the white card, edge 1.24:1 (light); 1.20 and 1.28 (dark). "Deny
  and explain…", Close and Cancel are `.quiet`: no fill and no edge (1.00:1),
  grey words that look like the grey hint next to them ("Always allow is
  on your computer."). `--btn` (`#ebe8e2`), which `theme.css` keeps because
  "--s3 on --s1 does not show there", is not used by the kit button (1.22:1
  with it). On the lead's page "Close" in the top right corner ends the agent,
  but as a bare word next to Back it reads as "close this screen".
- **Why it matters for Nadia:** she does not know "Deny and explain…" is a
  button and misses the way to tell the agent why; or taps Close expecting to
  leave the screen.
- **Suggested fix:** on the phone, give `.btn` a stronger hairline
  (`rgba(40,30,10,.30)` is 1.90:1) and `.quiet` buttons an outline or
  underline; rename the lead's Close to what it does ("End task" or "Stop
  agent") or move it into the plan card.
- **WCAG:** 1.4.11 applies only where the edge is needed to identify the
  control; the label carries it for filled buttons, not for quiet ones.
- **Size:** small fix (style and one word).

### PHP-5 minor: The reply box floats over white sheets with no lift and slices the Parts rows

- **Area:** ui/src/mobile (`Task.svelte:305-325`, `.compose`)
- **Screen / scheme / size:** lead task with plan, question and Parts; light; 360x740.
- **Steps:** 1. Open the lead task on a 360x740 phone. 2. Do not scroll.
- **Expected:** the sticky reply box reads as a layer above the conversation.
- **Actual:** the box is `--s1` white with a 1.19:1 ring, on top of the white
  Parts island; "apple-server" is cut in half under its top edge and the two
  sheets merge, so the reply box looks like the last row of Parts. Its bottom
  ring is also hidden by the `::after` desk patch (the bottom corners lose
  their edge, see the zoom in the screenshot). Screenshot:
  `php5-reply-box-over-parts-light-360.png`.
- **Why it matters for Nadia:** she may think Reply writes to the part
  (apple-server) rather than to the task's lead.
- **Suggested fix:** give `.compose` the lift the style already has
  (`--card-shadow`) while content runs under it, and start the `::after`
  1 px lower or draw the ring as a border.
- **Size:** small fix.

### PHP-6 minor: On the computer, a narrow toast keeps the title and clips what the task needs

- **Area:** ui/src/notify (`Notifications.svelte:593-602`, line clamp at container width under 320 px)
- **Screen / scheme / size:** Coordinator page, toast in the task list; both; 1280x800.
- **Steps:** 1. Have a task with a long title ask for a command in another
  project. 2. Look at the toast at the bottom of the list.
- **Expected:** "<title>… needs you: Run `ls -la`", with the need whole.
- **Actual:** "Fix the typo in the README and tidy up the wording of the…
  needs…". The DOM text ends in "needs you: Run ls -la", but three lines
  of a 380 px clamp at the list width are spent on the title. Screenshot:
  `php6-toast-clipped-dark-1280.png`.
- **Why it matters for Nadia:** "needs…" without the what makes her click
  Show to find out, or ignore it.
- **Suggested fix:** clamp the subject (`.subject`) to one line and never the
  rest; or put the need first ("Run `ls -la`" over the task name).
- **Size:** small fix.
- Still open: LV-8 (toasts land over the list, far from where she looks).

### PHP-7 minor: The phone's Tasks screen hides the Computer screen behind an unlabelled monitor icon

- **Area:** ui/src/mobile (`Home.svelte:30`)
- **Screen / scheme / size:** Tasks; both; 390 and 360.
- **Steps:** 1. Pair. 2. Look for notifications or how to unpair.
- **Expected:** a word she can read, or a hint that settings are there.
- **Actual:** a 44x44 button with a monitor glyph only (label in
  `aria-label`); its fill is 1.06:1 against the desk in light. Notifications
  ("Tell me when a task needs me") and Forget this phone are only there.
- **Why it matters for Nadia:** she installed the phone app for
  notifications and does not guess that a picture of a screen holds them.
- **Suggested fix:** a text button "Computer" (fits next to "Tasks" at 360 px),
  or, once after pairing, the notifications switch on Tasks when they are off.
- **Size:** small fix.

### PHP-8 polish: A finished lead says "Ready for review" twice and still shows its last step as running

- **Area:** ui/src/mobile (`Task.svelte:89-93` and `113`)
- **Screen / scheme / size:** lead task after the question was answered; both; 360.
- **Steps:** 1. Answer the lead's question on the phone ("Website only").
  2. Wait until the task is ready.
- **Expected:** the state said once; the plan agrees with it.
- **Actual:** the state line "Ready for review · demo-app" and the card
  heading "Ready for review" sit 400 px apart on one screen, with the plan
  between them still showing "Test the whole sign-in" with the "now" (dashed,
  working) glyph.
- **Why it matters for Nadia:** two different stories on one screen (done, still working).
- **Suggested fix:** title the card by what it holds ("What it did") or drop
  the word from the state line when the card shows; show the open step as
  stopped (not spinning) once nothing works on it.
- **Size:** small fix.

### PHP-9 polish: The Coordinator page's "Checks with you / Balanced / On its own" has no visible name

- **Area:** ui/src/coordinator (`Page.svelte:506`)
- **Screen / scheme / size:** Coordinator page header; both; 1280x800.
- **Steps:** 1. Open a project for the first time. 2. Read the header.
- **Expected:** she can tell what the three words choose between.
- **Actual:** three chips with no label in sight (the name "Decides" is only
  `aria-label`); the centre has no title of its own; the meanings are in
  tooltips she does not hover.
- **Why it matters for Nadia:** "Balanced" means nothing on its own; she
  leaves it, which is fine, but cannot tell it is the thing to change if the
  Coordinator starts tasks she did not expect.
- **Suggested fix:** a small caption "Decides:" before the chips, or the chosen
  one's meaning as the chip's tooltip-free second line on first visit only.
- **Size:** small fix.

## What worked well

- Every phone screen says what it is in one large title: "Pair this phone
  first", "Pair with Ovra", "Tasks", the task's title (two lines), "Computer".
  Empty and unpaired states tell her the exact next step on the computer.
- Text fits: 16 px body, no horizontal scroll at 360 px, contrast of all
  visible text at least 4.5:1 indoors in both themes (only the disabled Send,
  3.2:1, which is exempt).
- The approval card's warn edge (5.61:1 light, 9.39:1 dark) makes the one
  thing that waits stand out; Allow and Deny are 44 px and side by side; the
  half-second arming worked without her noticing.
- The question card's options are tall buttons with their consequence on a
  second line; after answering she sees "You answered … Website only" with
  Change.
- On the computer, the Paper first screen ("Welcome to Ovra", Claude is
  ready, Choose your project folder) is calm and obvious at 1280x800.
